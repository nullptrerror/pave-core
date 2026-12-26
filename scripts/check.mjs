#!/usr/bin/env node
// Copyright 2026 Matias Miranda Noriega (NullPtrError)
// SPDX-License-Identifier: MPL-2.0

// Prepares a change for a pull request with one command: writes all generated files, runs the checks
// that GitHub runs, and shows what users will notice.
//
//   node scripts/check.mjs                    without the public test files, which are a download
//   node scripts/check.mjs --accuracy         also compares with the public test files
//   node scripts/check.mjs --what "..."       the same, and records new figures under this name

import { spawnSync } from 'node:child_process';
import { join } from 'node:path';
import { fileURLToPath } from 'node:url';
import { baseOfBranch, describe, reportsSince } from './changed-reports.mjs';

const root = fileURLToPath(new URL('..', import.meta.url));
const node = (script, ...args) => [process.execPath, join(root, 'scripts', script), ...args];
const cargo = (...args) => ['cargo', ...args];

const options = {};
const args = process.argv.slice(2);
while (args.length) {
  const name = args.shift();
  if (name === '--accuracy') options.accuracy = true;
  else if (name === '--what' && args.length) options.what = args.shift();
  else throw new Error(`Unknown or incomplete option: ${name}`);
}

const pave = join(root, 'target/release', process.platform === 'win32' ? 'pave.exe' : 'pave');
const accuracy = options.what ? ['--write', '--what', options.what] : ['--check'];
const REPORTS = 'Write the test documents and their reports';
const steps = [
  ['Format the code', cargo('fmt')],
  [REPORTS, cargo('run', '--quiet', '-p', 'pave-core', '--example', 'fixture_gen'), 'needed'],
  ['Write docs/findings.md and docs/findings.json', node('findings.mjs')],
  ['Write docs/coverage.md', node('coverage.mjs')],
  ['Write docs/speed.md', node('speed.mjs')],
  ['Look for mistakes with Clippy', cargo('clippy', '--quiet', '--workspace', '--all-targets', '--', '-D', 'warnings')],
  ['Run all tests', cargo('test', '--quiet', '--workspace')],
  ...(options.accuracy || options.what ? [
    ['Build the program', cargo('build', '--quiet', '--release', '-p', 'pave-cli'), 'needed'],
    ['Compare with the public test files', node('accuracy.mjs', '--pave', pave, ...accuracy), 'show'],
  ] : []),
];

const failed = [];
for (const [title, [program, ...rest], kind] of steps) {
  process.stdout.write(`${title} ... `);
  const start = performance.now();
  const run = spawnSync(program, rest, { cwd: root, encoding: 'utf8', maxBuffer: 1 << 28 });
  const seconds = ((performance.now() - start) / 1000).toFixed(1);
  const isRight = run.status === 0;
  console.log(`${isRight ? 'ok' : 'FAILED'} (${seconds} s)`);
  if (!isRight) failed.push(title);
  if (run.error) console.log(run.error.code === 'ENOENT' ? `${program} was not found. CONTRIBUTING.md says what you need.` : run.error.message);
  const output = `${run.stdout ?? ''}${isRight ? '' : run.stderr ?? ''}`.trim();
  if (output && (!isRight || kind === 'show')) console.log(`\n${output.split('\n').slice(-80).join('\n')}\n`);
  if (!isRight && kind === 'needed') {
    console.log('The next steps need this one, so they were left out.');
    break;
  }
}

console.log();
if (!failed.includes(REPORTS)) {
  const base = baseOfBranch();
  const reports = reportsSince(base);
  console.log(`${describe(reports)}\n`);
  const changelog = spawnSync('git', ['diff', '--quiet', base, '--', 'CHANGELOG.md'], { cwd: root }).status;
  if (reports.length && changelog === 0) console.log('Users will see this. Please add a line under "Unreleased" in CHANGELOG.md.\n');
}
if (failed.length) {
  console.log(`Not ready yet: ${failed.join(', ')}.`);
  process.exitCode = 1;
} else {
  console.log(`Everything is right. Commit all changed files, also those that this command wrote.${options.accuracy || options.what ? '' : ' If a rule changed, run it with --accuracy as well.'}`);
}
