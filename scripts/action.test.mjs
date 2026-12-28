// Copyright 2026 Matias Miranda Noriega (NullPtrError)
// SPDX-License-Identifier: MPL-2.0

// Runs the GitHub Action with the program of this checkout, packed like a release:
//
//   cargo build --release -p pave-cli
//   node --test scripts/action.test.mjs

import assert from 'node:assert/strict';
import { execFileSync, spawnSync } from 'node:child_process';
import { createHash } from 'node:crypto';
import { copyFileSync, mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { after, before, test } from 'node:test';
import { fileURLToPath } from 'node:url';

const root = fileURLToPath(new URL('..', import.meta.url));
const windows = process.platform === 'win32';
const program = join(root, 'target/release', windows ? 'pave.exe' : 'pave');
const version = readFileSync(join(root, 'Cargo.toml'), 'utf8').match(/^version = "(.+)"$/m)[1];
const arch = { x64: 'x86_64', arm64: 'aarch64' }[process.arch];
const system = { win32: 'pc-windows-msvc', darwin: 'apple-darwin', linux: 'unknown-linux-gnu' };

const work = mkdtempSync(join(tmpdir(), 'pave-action-'));
const archives = join(work, 'archives');
const fixture = (name, file) =>
  copyFileSync(join(root, 'fixtures/pdfs', `${name}.pdf`), join(work, file));

before(() => {
  mkdirSync(archives);
  mkdirSync(join(work, 'docs'));
  const name = `pave-v${version}-${arch}-${system[process.platform]}`;
  const folder = join(work, name);
  mkdirSync(folder);
  copyFileSync(program, join(folder, windows ? 'pave.exe' : 'pave'));
  // The tar of Windows writes zip files.
  const file = `${name}.${windows ? 'zip' : 'tar.gz'}`;
  const tar = windows ? join(process.env.SystemRoot, 'System32', 'tar.exe') : 'tar';
  execFileSync(tar, ['-a', '-cf', join(archives, file), '-C', work, name]);
  const sum = createHash('sha256').update(readFileSync(join(archives, file))).digest('hex');
  writeFileSync(join(archives, 'SHA256SUMS.txt'), `${sum}  ${file}\n`);

  fixture('content-path-not-tagged', 'docs/old.pdf');
  fixture('clean', 'docs/right.pdf');
  const files = ['docs/old.pdf', 'docs/right.pdf'];
  const options = ['--check', 'pdfua', '--write-baseline', 'known.json'];
  execFileSync(program, [...files, ...options], { cwd: work, stdio: 'ignore' });
});
after(() => rmSync(work, { recursive: true }));

/** Runs the action, and returns its exit code, its log, its outputs and the summary. */
function action(inputs) {
  const [output, summary] = ['output', 'summary'].map((name) => join(work, name));
  writeFileSync(output, '');
  writeFileSync(summary, '');
  const given = Object.entries({ standards: 'pdfua', ...inputs });
  const { status, stdout } = spawnSync(process.execPath, [join(root, 'action/main.mjs')], {
    cwd: work,
    encoding: 'utf8',
    env: {
      ...process.env,
      ...Object.fromEntries(given.map(([name, value]) => [`INPUT_${name.toUpperCase()}`, value])),
      PAVE_ARCHIVES: archives,
      RUNNER_TEMP: work,
      GITHUB_PATH: '',
      GITHUB_OUTPUT: output,
      GITHUB_STEP_SUMMARY: summary,
    },
  });
  const [outputs, table] = [output, summary].map((file) => readFileSync(file, 'utf8'));
  return { status, stdout, outputs: outputs.trim().split('\n').join(' '), table };
}

test('without a baseline, a file with findings fails', () => {
  const { status, stdout, outputs } = action({ files: 'docs/*.pdf' });
  assert.equal(status, 1, stdout);
  assert.equal(outputs, 'passed=1 known=0 failed=1');
  assert.match(stdout, /::error file=docs\/old\.pdf,title=PDF accessibility::PDF\/UA: failed\n/);
});

test('a folder stands for its PDFs, and can be left out', () => {
  mkdirSync(join(work, 'more/deep'), { recursive: true });
  fixture('clean', 'more/deep/a.PDF');
  writeFileSync(join(work, 'more/notes.txt'), 'no PDF');
  const one = action({ files: 'more' });
  assert.equal(one.outputs, 'passed=1 known=0 failed=0', one.stdout);
  assert.match(one.stdout, /passed {2}more\/deep\/a\.PDF/);
  assert.equal(action({ files: '.\n!docs\n!more/deep' }).status, 1);
  assert.equal(action({ files: 'docs\nmore\n!docs/old.pdf' }).outputs, 'passed=2 known=0 failed=0');
  const none = action({ files: 'archives' });
  assert.equal(none.status, 1);
  assert.match(none.stdout, /No file matches archives/);
});

test('with a baseline, only new findings fail', () => {
  const inputs = { files: 'docs/*.pdf', baseline: 'known.json' };
  const same = action(inputs);
  assert.equal(same.status, 0, same.stdout);
  assert.equal(same.outputs, 'passed=1 known=1 failed=0');
  assert.doesNotMatch(same.stdout, /::error/);
  assert.match(same.table, /1 of 2 files passed\. 1 only have known findings\./);
  assert.match(same.table, /\| docs\/old\.pdf \| known \| PDF\/UA: failed \|/);

  // One file alone
  assert.equal(action({ ...inputs, files: 'docs/old.pdf' }).outputs, 'passed=0 known=1 failed=0');

  fixture('content-unmatched-q-emc', 'docs/old.pdf');
  const worse = action(inputs);
  assert.equal(worse.status, 1);
  assert.equal(worse.outputs, 'passed=1 known=0 failed=1');
  assert.match(worse.stdout, /New: content-tagging\/untagged-path: 3 \(1 known\)/);

  fixture('clean', 'docs/old.pdf');
  const better = action(inputs);
  assert.equal(better.status, 0, better.stdout);
  assert.match(better.stdout, /Files with fewer findings than the baseline allows: 1\./);
});

test('a baseline that is missing or for other standards is an error', () => {
  const missing = action({ files: 'docs/*.pdf', baseline: 'none.json' });
  assert.equal(missing.status, 1);
  assert.match(missing.stdout, /There is no baseline none\.json/);
  const other = action({ files: 'docs/*.pdf', baseline: 'known.json', standards: 'wcag' });
  assert.equal(other.status, 1);
  assert.match(other.stdout, /known\.json is for pdfua, and this check is for wcag/);
});
