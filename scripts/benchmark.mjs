#!/usr/bin/env node
// Copyright 2026 Matias Miranda Noriega (NullPtrError)
// SPDX-License-Identifier: MPL-2.0

// Measures the time and memory of scans, native and in WebAssembly, and compares two builds.
//
//   node scripts/benchmark.mjs --documents <folder> --head <build> [--base <build>] [--runs <n>]
//
// A build is a folder with the program `pave` and the package `pkg` for Node.js. The runs of both
// builds take turns, so that a slower moment of the computer meets both. With --base, the exit code
// is 1 if the build in --head is beyond one of the LIMITS. Needs Linux with GNU time.
// .github/workflows/benchmark.yml shows how to make the builds and the documents.

import { execFileSync, spawnSync } from 'node:child_process';
import { appendFileSync, readFileSync, readdirSync, statSync } from 'node:fs';
import { createRequire } from 'node:module';
import { join, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';

/** How much more the new build may take: this many times as much, if that is also `least` more. */
const LIMITS = {
  time: { times: 1.5, least: 50 },
  memory: { times: 1.25, least: 16 },
};

const MEASURES = [
  { name: 'Native, processor time', unit: 'ms', limit: LIMITS.time, of: (run) => run.native.cpu },
  { name: 'Native, time', unit: 'ms', of: (run) => run.native.wall },
  { name: 'Native, memory', unit: 'MB', limit: LIMITS.memory, of: (run) => run.native.memory },
  { name: 'WebAssembly, time', unit: 'ms', limit: LIMITS.time, of: (run) => run.wasm.scan },
  { name: 'WebAssembly, time to load', unit: 'ms', of: (run) => run.wasm.load },
  { name: 'WebAssembly, memory', unit: 'MB', limit: LIMITS.memory, of: (run) => run.wasm.memory },
];

const MB = 1024 * 1024;

/** Scans a file in this process. A new process for each scan starts with new memory. */
function scanInWasm(pkg, path) {
  let memory;
  const Instance = WebAssembly.Instance;
  WebAssembly.Instance = function (...args) {
    const instance = new Instance(...args);
    memory = instance.exports.memory;
    return instance;
  };
  const wasm = createRequire(import.meta.url)(join(pkg, 'pave_wasm.js'));
  const pdf = new Uint8Array(readFileSync(path));
  const start = performance.now();
  wasm.scan_pdf_json(pdf, 'document.pdf');
  const scan = performance.now() - start;
  // The memory never gets smaller.
  const bytes = memory.buffer.byteLength;
  // Loads the document and reads one page.
  const second = performance.now();
  wasm.extract_page_leaves_json(pdf, 0);
  const load = performance.now() - second;
  console.log(JSON.stringify({ scan, load, memory: bytes / MB }));
}

function measure(build, path) {
  const format = '%e %U %S %M';
  const native = spawnSync(
    '/usr/bin/time',
    ['-f', format, join(build, 'pave'), path, '--minify', '-o', '/dev/null'],
    { encoding: 'utf8' },
  );
  if (native.error) throw native.error;
  const [wall, user, system, kilobytes] = native.stderr.trim().split('\n').at(-1).split(' ').map(Number);
  if (native.status !== 0 || Number.isNaN(kilobytes)) throw new Error(native.stderr);
  const self = fileURLToPath(import.meta.url);
  const wasm = execFileSync(process.execPath, [self, '--scan-in-wasm', join(build, 'pkg'), path], {
    encoding: 'utf8',
  });
  return {
    native: { wall: wall * 1000, cpu: (user + system) * 1000, memory: kilobytes / 1024 },
    wasm: JSON.parse(wasm),
  };
}

function median(values) {
  const sorted = [...values].sort((a, b) => a - b);
  const middle = sorted.length >> 1;
  return sorted.length % 2 ? sorted[middle] : (sorted[middle - 1] + sorted[middle]) / 2;
}

const number = (value) => Math.round(value).toLocaleString('en');

/** The median, and the least and the most in brackets. */
const shown = (values) =>
  `${number(median(values))} (${number(Math.min(...values))} to ${number(Math.max(...values))})`;

function options(args) {
  const found = { runs: '5' };
  for (let i = 0; i < args.length; i += 2) {
    const name = args[i].replace(/^--/, '');
    if (!['documents', 'head', 'base', 'runs'].includes(name) || args[i + 1] === undefined) {
      throw new Error(`Unknown or incomplete option: ${args[i]}`);
    }
    found[name] = args[i + 1];
  }
  if (!found.documents || !found.head) throw new Error('--documents and --head are needed.');
  return found;
}

function main() {
  const { documents, head, base, runs } = options(process.argv.slice(2));
  const builds = base ? [resolve(base), resolve(head)] : [resolve(head)];
  const programs = builds.map((build) =>
    ['pave', 'pkg/pave_wasm_bg.wasm'].map((name) => readFileSync(join(build, name))),
  );
  const isSame = base && programs[0].every((program, i) => program.equals(programs[1][i]));
  const files = readdirSync(documents).filter((name) => name.endsWith('.pdf')).sort();
  if (files.length === 0) throw new Error('No documents found');
  const beyond = [];
  const rows = [];
  for (const file of files) {
    const path = resolve(documents, file);
    const results = builds.map(() => []);
    for (let run = 0; run < Number(runs); run += 1) {
      // Every second time the other build is first.
      const turns = builds.map((build, i) => [build, i]);
      if (run % 2) turns.reverse();
      for (const [build, i] of turns) results[i].push(measure(build, path));
    }
    const size = statSync(path).size / MB;
    for (const { name, unit, limit, of } of MEASURES) {
      const values = results.map((result) => result.map(of));
      const medians = values.map(median);
      const [before, after] = [medians[0], medians.at(-1)];
      const times = base && before > 0 ? after / before : undefined;
      const isBeyond = limit && times > limit.times && after - before > limit.least;
      if (isBeyond) beyond.push(`${file}: ${name} is ${times.toFixed(2)} times as much`);
      rows.push(
        [
          `${file} (${size.toFixed(1)} MB)`,
          `${name} (${unit})`,
          ...values.map(shown),
          ...(base ? [times === undefined ? '' : `${times.toFixed(2)}${isBeyond ? ' ⚠️' : ''}`] : []),
        ].join(' | '),
      );
    }
    console.error(`${file}: done`);
  }
  const columns = ['Document', 'Measure', ...(base ? ['Before', 'After', 'Times'] : ['Result'])];
  const report = [
    '## Benchmark',
    '',
    `The median of ${runs} runs, with the least and the most in brackets.`,
    ...(isSame ? ['', 'Both builds are the same, byte for byte.'] : []),
    '',
    `| ${columns.join(' | ')} |`,
    `|${' --- |'.repeat(columns.length)}`,
    ...rows.map((row) => `| ${row} |`),
    '',
    ...(base
      ? [
          beyond.length
            ? `**Beyond the limits:**\n\n${beyond.map((line) => `- ${line}`).join('\n')}`
            : 'Nothing is beyond the limits: '
              + `${LIMITS.time.times} times the time, or ${LIMITS.memory.times} times the memory.`,
        ]
      : []),
  ].join('\n');
  console.log(report);
  if (process.env.GITHUB_STEP_SUMMARY) appendFileSync(process.env.GITHUB_STEP_SUMMARY, `${report}\n`);
  process.exitCode = beyond.length ? 1 : 0;
}

if (process.argv[2] === '--scan-in-wasm') scanInWasm(resolve(process.argv[3]), process.argv[4]);
else main();
