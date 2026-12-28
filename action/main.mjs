// Copyright 2026 Matias Miranda Noriega (NullPtrError)
// SPDX-License-Identifier: MPL-2.0

// The GitHub Action of `action.yml`: installs a released program `pave`, and checks PDFs with it.
// It has no dependencies, so that the runner can start it without a build.

import { execFileSync, spawnSync } from 'node:child_process';
import { createHash, randomUUID } from 'node:crypto';
import {
  appendFileSync,
  existsSync,
  globSync,
  mkdtempSync,
  readFileSync,
  statSync,
  writeFileSync,
} from 'node:fs';
import { tmpdir } from 'node:os';
import { join, sep } from 'node:path';

const RELEASES = 'https://github.com/nullptrerror/pave-core/releases/download';

/** The archives that run on a system, the best one first. */
const TARGETS = {
  'linux-x64': ['x86_64-unknown-linux-gnu'],
  'linux-arm64': ['aarch64-unknown-linux-gnu'],
  'musl-x64': ['x86_64-unknown-linux-musl'],
  'musl-arm64': ['aarch64-unknown-linux-musl'],
  'darwin-x64': ['x86_64-apple-darwin'],
  'darwin-arm64': ['aarch64-apple-darwin'],
  'win32-x64': ['x86_64-pc-windows-msvc'],
  'win32-arm64': ['aarch64-pc-windows-msvc', 'x86_64-pc-windows-msvc'],
};

const STANDARDS = { pdfua: 'PDF/UA', wcag: 'WCAG', quality: 'Quality' };

const windows = process.platform === 'win32';
const input = (name) => (process.env[`INPUT_${name.toUpperCase()}`] ?? '').trim();
const lines = (text) => text.split(/\r?\n/).map((line) => line.trim()).filter(Boolean);

/** The version of this action, whose tag also has the programs. */
function ownVersion() {
  const manifest = readFileSync(new URL('../Cargo.toml', import.meta.url), 'utf8');
  return manifest.match(/^version = "(.+)"$/m)[1];
}

/** A file of the release. The tests of a release take it from a folder, before it is published. */
async function download(version, name) {
  const folder = process.env.PAVE_ARCHIVES;
  if (folder) return readFileSync(join(folder, name));
  const url = `${RELEASES}/v${version}/${name}`;
  for (let attempt = 1; ; attempt += 1) {
    let problem;
    try {
      const response = await fetch(url);
      if (response.ok) return Buffer.from(await response.arrayBuffer());
      problem = `${response.status} ${response.statusText}`;
      if (response.status === 404) attempt = Infinity;
    } catch (error) {
      problem = error.cause?.message ?? error.message;
    }
    if (attempt >= 4) throw new Error(`Cannot download ${url}: ${problem}`);
    await new Promise((resolve) => setTimeout(resolve, 2000 * attempt));
  }
}

/** Unpacks the program for this system and returns its path. */
async function install(version) {
  // Alpine and similar systems do not have glibc, which the other programs for Linux need.
  const musl = process.platform === 'linux' && !process.report.getReport().header.glibcVersionRuntime;
  const system = `${musl ? 'musl' : process.platform}-${process.arch}`;
  const sums = lines((await download(version, 'SHA256SUMS.txt')).toString());
  const archives = sums.map((line) => line.split(/\s+\*?/, 2));
  const found = (TARGETS[system] ?? [])
    .map((target) => archives.find(([, name]) => name.includes(target)))
    .find(Boolean);
  if (!found) throw new Error(`PAVE ${version} has no program for ${system}`);
  const [sum, name] = found;

  const bytes = await download(version, name);
  const actual = createHash('sha256').update(bytes).digest('hex');
  if (actual !== sum) throw new Error(`${name} has the checksum ${actual} instead of ${sum}`);

  const folder = mkdtempSync(join(process.env.RUNNER_TEMP ?? tmpdir(), 'pave-'));
  const archive = join(folder, name);
  writeFileSync(archive, bytes);
  // The tar of Windows can read zip files. The one of Git, which may come first in PATH, cannot.
  const tar = windows ? join(process.env.SystemRoot, 'System32', 'tar.exe') : 'tar';
  execFileSync(tar, ['-xf', archive, '-C', folder], { stdio: 'inherit' });

  const inside = join(folder, name.replace(/\.(zip|tar\.gz)$/, ''));
  const home = existsSync(inside) ? inside : folder;
  const program = join(home, windows ? 'pave.exe' : 'pave');
  console.log(execFileSync(program, ['--version'], { encoding: 'utf8' }).trim());
  if (process.env.GITHUB_PATH) appendFileSync(process.env.GITHUB_PATH, `${home}\n`);
  return program;
}

/** All PDFs in a folder and below. */
const pdfsIn = (folder) =>
  globSync('**/*', { cwd: folder })
    .filter((file) => /\.pdf$/i.test(file))
    .map((file) => join(folder, file))
    .filter((file) => !statSync(file).isDirectory());

/** The files of a pattern, or of a folder. GitHub only knows names with `/`. */
const glob = (pattern) =>
  globSync(pattern)
    .flatMap((file) => (statSync(file).isDirectory() ? pdfsIn(file) : [file]))
    .map((file) => file.replaceAll(sep, '/'));

/** The files of the patterns, without those of the patterns that start with `!`. */
function matching(patterns) {
  const without = patterns.filter((p) => p.startsWith('!')).map((p) => p.slice(1));
  const left = new Set(without.flatMap(glob));
  const files = new Set();
  for (const pattern of patterns.filter((p) => !p.startsWith('!'))) {
    const found = glob(pattern);
    if (!found.length) throw new Error(`No file matches ${pattern}`);
    for (const file of found) if (!left.has(file)) files.add(file);
  }
  // A name such as `-o` would be read as an option.
  return [...files].sort().map((file) => (file.startsWith('-') ? `./${file}` : file));
}

/** Parts of the list that are short enough for one command line. */
function parts(files) {
  const all = [];
  let length = Infinity;
  for (const file of files) {
    length += file.length + 3;
    if (length > 20_000) {
      all.push([]);
      length = file.length;
    }
    all.at(-1).push(file);
  }
  return all;
}

/** What `pave` says about each file, as `{ result, file, detail }`. */
function check(program, files, standards, baseline) {
  const options = standards.flatMap((standard) => ['--check', standard]);
  if (baseline) options.push('--baseline', baseline);
  const results = [];
  const hints = new Set();
  for (const part of parts(files)) {
    // Without a baseline, `pave` only writes a line for each file if there are several.
    const names = part.length === 1 && !baseline ? [part[0], part[0]] : part;
    const { stdout, stderr, status, error } = spawnSync(program, [...names, ...options], {
      encoding: 'utf8',
      maxBuffer: 1 << 30,
    });
    if (error) throw error;
    const found = lines(stdout).map((line) => line.split('\t'));
    if (found.length !== names.length) throw new Error(`pave stopped (${status}): ${stderr}`);
    for (const [result, file, detail = '', added = ''] of found.slice(0, part.length)) {
      // `pdfua: failed, wcag: not-checked`, or the message of an error
      const text = detail.replace(/(pdfua|wcag|quality)(?=: )/g, (name) => STANDARDS[name]);
      const all = added ? `${text}. New: ${added}` : text;
      results.push({ result, file, detail: result === 'error' ? detail : all });
    }
    // The first line has the numbers of this part. The others are about the baseline.
    if (baseline) for (const hint of lines(stderr).slice(1)) hints.add(hint);
  }
  for (const hint of hints) console.log(hint);
  return results;
}

const forCommand = (text) =>
  text.replace(/%/g, '%25').replace(/\r/g, '%0D').replace(/\n/g, '%0A');
const forProperty = (text) => forCommand(text).replace(/:/g, '%3A').replace(/,/g, '%2C');
const forTable = (text) => text.replace(/[\\|`*_<>[\]]/g, '\\$&');

/** Shows the results in the log, as annotations, and as the summary of the job. */
function show(program, results) {
  const passed = results.filter(({ result }) => result === 'passed');
  const known = results.filter(({ result }) => result === 'known');
  const wrong = results.filter(({ result }) => result !== 'passed' && result !== 'known');
  for (const { result, file, detail } of results) {
    console.log(`${result}  ${file}${detail && `  (${detail})`}`);
  }
  for (const { result, file, detail } of wrong) {
    console.log(`::error file=${forProperty(file)},title=PDF accessibility::${forCommand(detail)}`);
    if (result === 'error') continue;
    // The text comes from the document, so it must not be able to give commands to the runner.
    const token = `pave-${randomUUID()}`;
    console.log(`::group::${forCommand(file)}\n::stop-commands::${token}`);
    const report = spawnSync(program, [file, '--text'], { encoding: 'utf8', maxBuffer: 1 << 30 });
    console.log(`${report.stdout.trimEnd()}\n::${token}::\n::endgroup::`);
  }
  if (process.env.GITHUB_OUTPUT) {
    const counts = `passed=${passed.length}\nknown=${known.length}\nfailed=${wrong.length}\n`;
    appendFileSync(process.env.GITHUB_OUTPUT, counts);
  }
  const allowed = known.length ? ` ${known.length} only have known findings.` : '';
  const total = `${passed.length} of ${results.length} files passed.${allowed}`;
  console.log(total);
  if (process.env.GITHUB_STEP_SUMMARY) {
    // A summary has room for 1 MiB. The files with problems come first.
    const shown = [...wrong, ...known, ...passed].slice(0, 1000);
    const rows = shown.map(
      ({ result, file, detail }) => `| ${forTable(file)} | ${result} | ${forTable(detail)} |`,
    );
    const table = ['| File | Result | |', '| --- | --- | --- |', ...rows];
    if (shown.length < results.length) table.push('', `The table has ${shown.length} files.`);
    const summary = ['### Accessibility of PDFs', '', total, '', ...table, '', ''].join('\n');
    appendFileSync(process.env.GITHUB_STEP_SUMMARY, summary);
  }
  return wrong.length === 0;
}

try {
  const version = (input('version') || ownVersion()).replace(/^v/, '');
  if (!/^\d+\.\d+\.\d+$/.test(version)) throw new Error(`"${version}" is not a version`);
  const standards = input('standards').split(/[\s,]+/).filter(Boolean);
  const unknown = standards.find((standard) => !Object.hasOwn(STANDARDS, standard));
  if (unknown) throw new Error(`"${unknown}" is not one of ${Object.keys(STANDARDS).join(', ')}`);
  const patterns = lines(input('files'));
  // Before the download, so that a wrong pattern shows at once.
  const files = matching(patterns);
  const baseline = input('baseline');
  if (baseline && !existsSync(baseline)) throw new Error(`There is no baseline ${baseline}`);
  if (patterns.length && !files.length) throw new Error('All files are left out');
  if (files.length && !standards.length) throw new Error('No standards are given');

  const program = await install(version);
  if (files.length && !show(program, check(program, files, standards, baseline))) {
    process.exitCode = 1;
  }
} catch (error) {
  console.log(`::error title=PAVE::${forCommand(error.message)}`);
  process.exitCode = 1;
}
