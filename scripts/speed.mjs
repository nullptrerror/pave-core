#!/usr/bin/env node
// Copyright 2026 Matias Miranda Noriega (NullPtrError)
// SPDX-License-Identifier: MPL-2.0

// Measures the time and memory of each released version, and compares the newest one with veraPDF,
// for docs/speed.md. All programs scan the same documents on the same computer.
//
//   node scripts/speed.mjs                writes docs/speed.md from docs/speed.json
//   node scripts/speed.mjs --check        fails if docs/speed.md is old
//   node scripts/speed.mjs --measure <folder> [--runs <n>]
//                                         measures, and writes both files
//
// <folder> has `programs/<version>/pave` for each version, `programs/<version>/pave-musl` for the one
// that is compared with veraPDF, and gets the documents of docs/accuracy.md in `sets`. Measuring needs
// Linux with GNU time, and Docker. .github/workflows/speed.yml does all of it.

import { execFileSync, spawnSync } from 'node:child_process';
import { copyFileSync, existsSync, mkdirSync, mkdtempSync, readFileSync, readdirSync, rmSync, statSync, writeFileSync } from 'node:fs';
import { cpus } from 'node:os';
import { join, relative, resolve } from 'node:path';
import { fileURLToPath, pathToFileURL } from 'node:url';
import { fetchDocuments } from './accuracy-documents.mjs';

const root = fileURLToPath(new URL('..', import.meta.url));
const RESULTS = join(root, 'docs/speed.json');
const PAGE = join(root, 'docs/speed.md');
const VERAPDF = { version: '1.30.4', image: 'verapdf/cli@sha256:63368707c56282f201d51c04b6697e0f25ba80fae48a855955cecb31512f2d88' };
/** How many documents get a process of their own. veraPDF needs over a second to start. */
const SINGLE = 36;
/** Seconds until veraPDF is stopped that starts several processes, if it does not end by itself. */
const LIMIT = 300;
/** Elapsed seconds, seconds of the processors, and the most memory in kilobytes. */
const FORMAT = '%e %U %S %M';
const MB = 1024 * 1024;

/** The last line that `time` writes. */
export function measured(text) {
  const [elapsed, user, system, kilobytes] = text.trim().split('\n').at(-1).split(' ').map(Number);
  if (!(kilobytes > 0)) throw new Error(text);
  return { time: elapsed, processor: Math.round(100 * (user + system)) / 100, memory: Math.round(kilobytes / 1024) };
}

export function median(values) {
  const sorted = [...values].sort((a, b) => a - b);
  const middle = sorted.length >> 1;
  return sorted.length % 2 ? sorted[middle] : (sorted[middle - 1] + sorted[middle]) / 2;
}

/** `count` of the documents, from the smallest to the largest. */
export function spread(documents, count, sizeOf) {
  const sorted = documents.toSorted((a, b) => sizeOf(a) - sizeOf(b));
  if (sorted.length <= count) return sorted;
  return Array.from({ length: count }, (_, i) => sorted[Math.round((i * (sorted.length - 1)) / (count - 1))]);
}

/** 0.1.1 before 0.2.0, and what has no number, such as main, at the end. */
export function byVersion(a, b) {
  const isNumber = (name) => /^\d/.test(name);
  return isNumber(b) - isNumber(a) || a.localeCompare(b, 'en', { numeric: true });
}

/** Runs all of `programs` `runs` times. They take turns, and every second time in the other order. */
export function takeTurns(programs, runs, run) {
  const results = programs.map(() => ({ time: [], processor: [], memory: [] }));
  // The first turn fills the caches of the computer and does not count.
  for (let turn = 0; turn <= runs; turn += 1) {
    const order = programs.map((_, i) => i);
    if (turn % 2) order.reverse();
    for (const i of order) {
      const result = run(programs[i]);
      if (turn > 0) for (const [name, value] of Object.entries(result)) results[i][name].push(value);
    }
  }
  return results;
}

const list = (paths, output) => paths.map((path, i) => `${path}\t${output(i)}\n`).join('');

/** One process of a version for all documents, or an error if it leaves one out. */
function scanAll(program, paths, folder) {
  const output = (i) => join(folder, `${i}.json`);
  const run = spawnSync('/usr/bin/time', ['-f', FORMAT, program, '--batch', '--minify'], {
    input: list(paths, output), encoding: 'utf8', maxBuffer: 1 << 28,
  });
  if (run.error) throw run.error;
  const missing = paths.filter((_, i) => !existsSync(output(i)));
  if (missing.length) throw new Error(`${program} has no report for ${missing[0]}`);
  paths.forEach((_, i) => rmSync(output(i)));
  return measured(run.stderr);
}

/** Whether a version writes a report for a document. */
function reads(program, path, folder) {
  const output = join(folder, 'one.json');
  spawnSync(program, ['--batch', '--minify'], { input: `${path}\t${output}\n`, timeout: 60_000 });
  const isThere = existsSync(output) && statSync(output).size > 0;
  rmSync(output, { force: true });
  return isThere;
}

/**
 * What each program does in the container of veraPDF: `all` scans the documents of /work/all with one
 * start, `processes` does the same and tells veraPDF to use $2 processes, and `single` scans those of
 * /work/single with one start for each. The last two lines have the number of results and what `time`
 * says. The processes of veraPDF need a `--savefolder` that exists, or they stop with an error.
 */
const SCRIPT = `
mkdir /tmp/out /tmp/save
processes=$2
case $1 in
  pave-all|pave-processes) time -f '${FORMAT}' -o /tmp/time /work/pave --batch --minify < /work/all.pave > /dev/null; count=$(ls /tmp/out | wc -l) ;;
  pave-single) time -f '${FORMAT}' -o /tmp/time sh -c 'i=0; while IFS= read -r f; do i=$((i+1)); /work/pave "$f" --minify -o /tmp/out/$i.json; done < /work/single'; count=$(ls /tmp/out | wc -l) ;;
  verapdf-all) set --; while IFS= read -r f; do set -- "$@" "$f"; done < /work/all
    time -f '${FORMAT}' -o /tmp/time /opt/verapdf/verapdf -f ua1 --format json "$@" > /tmp/out/all.json 2> /dev/null; count=$(cat /tmp/out/*.json | grep -o '"validationResult"' | wc -l) ;;
  verapdf-processes) set --; while IFS= read -r f; do set -- "$@" "$f"; done < /work/all
    time -f '${FORMAT}' -o /tmp/time timeout ${LIMIT} /opt/verapdf/verapdf -f ua1 --format json --processes "$processes" --savefolder /tmp/save "$@" > /tmp/out/all.json 2> /dev/null; count=$(cat /tmp/out/*.json | grep -o '"validationResult"' | wc -l) ;;
  verapdf-single) time -f '${FORMAT}' -o /tmp/time sh -c 'i=0; while IFS= read -r f; do i=$((i+1)); /opt/verapdf/verapdf -f ua1 --format json "$f" > /tmp/out/$i.json 2> /dev/null; done < /work/single'; count=$(cat /tmp/out/*.json | grep -o '"validationResult"' | wc -l) ;;
esac
echo "$count"
tail -n 1 /tmp/time
`;

/** The number of results, and what `time` says. Without a network, veraPDF takes ten times as long. */
function inContainer(task, processors, sets, work) {
  const args = ['run', '--rm', '--cpuset-cpus', `0-${processors - 1}`, '-v', `${sets}:/data:ro`, '-v', `${work}:/work:ro`, '--tmpfs', '/tmp:exec,mode=1777', '--entrypoint', 'sh', VERAPDF.image, '/work/run.sh', task, String(processors)];
  const lines = execFileSync('docker', args, { encoding: 'utf8' }).trim().split('\n');
  return [Number(lines.at(-2)), measured(lines.at(-1))];
}

/** Keep full PAVE readability counts, then time only files with results from every participant. */
export function commonDocuments({ veraPDF, sources }, all, read) {
  if (veraPDF !== VERAPDF.version) throw new Error('The accuracy manifest uses a different veraPDF version');
  // fetchDocuments returns paths in source order and, within each source, in Object.keys(files) order.
  const files = sources.flatMap(({ files }) => Object.values(files));
  if (files.length !== all.length) throw new Error('Document paths do not match the accuracy manifest');
  const readable = read.map((paths) => new Set(paths));
  const documents = all.filter((path, i) => !files[i].unread && readable.every((paths) => paths.has(path)));
  if (!documents.length) throw new Error('No common documents to measure');
  return { documents, unreadByVeraPDF: files.filter((file) => file.unread).length };
}

function measure(folder, runs) {
  const git = (...args) => execFileSync('git', ['-C', root, ...args], { encoding: 'utf8' }).trim();
  // A pull request is checked out as merged, in a commit that nobody can find later. Its first parent is on main.
  const measured = process.env.GITHUB_EVENT_NAME === 'pull_request' ? 'HEAD^1' : 'HEAD';
  const sets = join(folder, 'sets');
  const manifest = JSON.parse(readFileSync(join(root, 'accuracy/documents.json'), 'utf8'));
  const all = fetchDocuments(sets, manifest).flat();
  const versions = readdirSync(join(folder, 'programs')).sort(byVersion);
  const programOf = (version) => resolve(folder, 'programs', version, 'pave');
  // In memory, so that no disk is measured.
  const work = mkdtempSync('/dev/shm/pave-speed-');
  try {
    const read = versions.map((version) => {
      const own = all.filter((path) => reads(programOf(version), path, work));
      console.error(`${version} reads ${own.length} of ${all.length} documents`);
      return own;
    });
    const { documents, unreadByVeraPDF } = commonDocuments(manifest, all, read);
    const turns = takeTurns(versions, runs, (version) => scanAll(programOf(version), documents, work));
    const about = versions.map((version, i) => ({
      version,
      date: git('log', '-1', '--format=%cs', /^\d/.test(version) ? `v${version}` : measured),
      ...(!/^\d/.test(version) && { commit: git('rev-parse', '--short=7', measured) }),
      read: read[i].length,
      ...turns[i],
    }));

    const compared = versions.findLast((version) => existsSync(join(folder, 'programs', version, 'pave-musl')));
    const single = spread(documents, SINGLE, (path) => statSync(path).size);
    const inside = (path) => `/data/${relative(sets, path)}`;
    writeFileSync(join(work, 'run.sh'), SCRIPT);
    writeFileSync(join(work, 'all'), documents.map((path) => `${inside(path)}\n`).join(''));
    writeFileSync(join(work, 'all.pave'), list(documents.map(inside), (i) => `/tmp/out/${i}.json`));
    writeFileSync(join(work, 'single'), single.map((path) => `${inside(path)}\n`).join(''));
    copyFileSync(join(folder, 'programs', compared, 'pave-musl'), join(work, 'pave'));
    execFileSync('chmod', ['-R', 'a+rX', work]);
    const most = Math.min(4, cpus().length);
    // This mode of veraPDF does not end on every computer.
    const [results, { time }] = inContainer('verapdf-processes', most, sets, work);
    const processes = { processes: most, results, time };
    const works = results === documents.length && time < LIMIT;
    console.error(`veraPDF with ${most} processes: ${results} results in ${time} seconds`);
    const tasks = [['all', 1], ['all', most], ...(works ? [['processes', most]] : []), ['single', 1]];
    const scenarios = tasks.map(([task, processors]) => {
      const count = (task === 'single' ? single : documents).length;
      const [pave, verapdf] = takeTurns(['pave', 'verapdf'], runs, (program) => {
        const [found, result] = inContainer(`${program}-${task}`, processors, sets, work);
        if (found !== count) throw new Error(`${program}-${task} has ${found} results instead of ${count}`);
        return result;
      });
      console.error(`${task} with ${processors} processors: ${median(pave.time)} and ${median(verapdf.time)} seconds`);
      return { task, processors, documents: count, pave, verapdf };
    });

    const { GITHUB_SERVER_URL: server, GITHUB_REPOSITORY: repository, GITHUB_RUN_ID: id } = process.env;
    return {
      date: new Date().toISOString().slice(0, 10),
      ...(id && { run: `${server}/${repository}/actions/runs/${id}` }),
      computer: { processor: cpus()[0].model.trim(), processors: cpus().length },
      runs,
      documents: { all: all.length, scanned: documents.length, unreadByVeraPDF, megabytes: Math.round(documents.reduce((sum, path) => sum + statSync(path).size, 0) / MB) },
      versions: about,
      comparison: { pave: compared, verapdf: VERAPDF.version, processes, scenarios },
    };
  } finally {
    rmSync(work, { recursive: true, force: true });
  }
}

/** One line for each version and each scenario. */
export function written({ versions, comparison, ...head }) {
  const lines = (items) => items.map((item) => `      ${JSON.stringify(item)}`).join(',\n');
  const entries = Object.entries(head).map(([key, value]) => `  ${JSON.stringify(key)}: ${JSON.stringify(value)},\n`).join('');
  const { scenarios, ...about } = comparison;
  return `{\n${entries}  "versions": [\n${lines(versions)}\n  ],\n  "comparison": {\n    "about": ${JSON.stringify(about)},\n    "scenarios": [\n${lines(scenarios)}\n    ]\n  }\n}\n`;
}

const table = (head, rows) => [`| ${head.join(' | ')} |`, `|${' --- |'.repeat(head.length)}`, ...rows.map((row) => `| ${row.join(' | ')} |`)];
const number = (value) => value.toLocaleString('en', value < 100 ? { minimumFractionDigits: 1, maximumFractionDigits: 1 } : { maximumFractionDigits: 0 });
/** The median, and the least and the most in brackets. */
const shown = (values) => `${number(median(values))} (${number(Math.min(...values))} to ${number(Math.max(...values))})`;
const memory = (values) => `${Math.round(median(values)).toLocaleString('en')} MB`;

export function pageWith({ date, run, computer, runs, documents, versions, comparison }) {
  const { about, scenarios } = comparison;
  const nameOf = ({ task, processors, documents: count }) => {
    const with_ = processors === 1 ? '1 processor' : `${processors} processors`;
    if (task === 'single') return `One start for each of ${count} documents, ${with_}`;
    return `One start for ${count} documents, ${with_}${task === 'processes' ? `, veraPDF with ${processors} processes` : ''}`;
  };
  const { processes } = about;
  const hasProcesses = scenarios.some(({ task }) => task === 'processes');
  const selection = [
    `The documents are the ${documents.all} real ones of [Accuracy](accuracy.md).`,
    ...(documents.unreadByVeraPDF
      ? [`veraPDF returned no result for ${documents.unreadByVeraPDF} of the ${documents.all} documents in [the reference data](../accuracy/documents.json).`]
      : []),
    ...(documents.scanned < documents.all
      ? [`The timings use the same ${documents.scanned} documents that every program can read.`]
      : []),
    'Each program has to write a result for each document, or the measurement fails.',
  ].join(' ');
  return `${[
    '# Speed',
    '',
    '<!-- Written by scripts/speed.mjs from docs/speed.json. -->',
    '',
    `How long the versions of PAVE take, and veraPDF, for the same documents on the same computer. Measured on ${date}${run ? ` by [this run](${run})` : ''}.`,
    '',
    '## The versions of PAVE',
    '',
    `Each version scans ${documents.scanned} real documents (${documents.megabytes} MB) with one start and ${computer.processors} processors.`,
    '',
    ...table(
      ['Version', 'Date', 'Seconds', 'Seconds of the processors', 'Most memory', 'Documents it can read'],
      versions.toReversed().map((v) => [v.commit ? `${v.version} (${v.commit})` : v.version, v.date, shown(v.time), shown(v.processor), memory(v.memory), `${v.read} of ${documents.all}`]),
    ),
    '',
    'Later versions check more, so a version that takes as long as the one before does more in this time. [Coverage](coverage.md) and [Accuracy](accuracy.md) have what they find.',
    '',
    '## PAVE and veraPDF',
    '',
    `PAVE ${about.pave} and veraPDF ${about.verapdf} scan the same documents in the same container, with the same number of processors.`,
    '',
    ...table(
      ['', 'PAVE, seconds', 'veraPDF, seconds', 'PAVE, most memory', 'veraPDF, most memory'],
      scenarios.map((s) => [nameOf(s), shown(s.pave.time), shown(s.verapdf.time), memory(s.pave.memory), `${memory(s.verapdf.memory)}${s.task === 'processes' ? ' in one of them' : ''}`]),
    ),
    '',
    'What is not the same:',
    '',
    '- veraPDF only checks PDF/UA-1 here. PAVE always checks WCAG 2.2 as well, such as the contrast of the text.',
    '- veraPDF runs in Java, which needs time to start. With one start for many documents, this hardly counts. With one for each, it is most of the time.',
    hasProcesses
      ? '- veraPDF only uses several processes if it is told to. PAVE uses several processors for a part of its work without being told.'
      : `- veraPDF can also use several processes. With ${processes.processes} of them, it had ${processes.results} of ${documents.scanned} results ${processes.time < LIMIT ? 'when it ended' : `after ${LIMIT} seconds and was stopped`}, so this is not in the table.`,
    '- Both find mistakes that the other one does not. [Accuracy](accuracy.md) compares what they find in the same documents.',
    '',
    '## How it is measured',
    '',
    `- ${selection}`,
    `- The computer has ${computer.processors} processors (${computer.processor}). The programs take turns ${runs} times, so that a slow moment meets all of them. One more turn at the start does not count.`,
    '- The table has the median, and the least and the most in brackets. The times include the start of the program. The results are written to memory and not to a disk.',
    '- The numbers of two runs of this measurement are not comparable, because the computers can differ. So each run measures all versions again.',
    '',
    'The workflow `Speed` does all of this, and anyone can start it in a fork. Its summary has this page with the new numbers. [Benchmark](benchmark.md) says how each pull request is compared with the version before it.',
  ].join('\n')}\n`;
}

function main() {
  const args = process.argv.slice(2);
  const valueOf = (name) => (args.includes(name) ? args[args.indexOf(name) + 1] : undefined);
  const folder = valueOf('--measure');
  if (folder) {
    const results = written(measure(resolve(folder), Number(valueOf('--runs') ?? 5)));
    writeFileSync(RESULTS, results);
    console.log(results);
  } else if (args.length && args[0] !== '--check') {
    throw new Error(`Unknown option: ${args[0]}`);
  }
  const page = pageWith(JSON.parse(readFileSync(RESULTS, 'utf8')));
  if (args[0] !== '--check') {
    mkdirSync(join(root, 'docs'), { recursive: true });
    writeFileSync(PAGE, page);
  } else if (readFileSync(PAGE, 'utf8').replaceAll('\r\n', '\n') !== page) {
    console.error('docs/speed.md is old. Run: node scripts/speed.mjs');
    process.exit(1);
  }
}

if (process.argv[1] && import.meta.url === pathToFileURL(process.argv[1]).href) main();
