#!/usr/bin/env node
// Copyright 2026 Matias Miranda Noriega (NullPtrError)
// SPDX-License-Identifier: MPL-2.0

// Measures each version in accuracy/history.jsonl again, so that all lines count the same files, and
// the same judgements in the same way. This is needed after a change of what is counted.
//
//   node scripts/accuracy-history.mjs
//
// --sets <folder>  where the test files are, or are downloaded to (target/accuracy)
// --jobs <number>  how many versions to build at the same time (2)
//
// This builds every version, which takes a while. The programs and what they found are kept in
// target/history, so it goes on where it was stopped, and it is fast the next time. Then run
// scripts/accuracy.mjs --write for the page.

import { spawn } from 'node:child_process';
import { createHash } from 'node:crypto';
import { copyFileSync, existsSync, mkdirSync, readFileSync, writeFileSync } from 'node:fs';
import { join, resolve } from 'node:path';
import { fileURLToPath, pathToFileURL } from 'node:url';
import { HISTORY, commitOnMain, figuresOfLine, measureAll, readHistory, withCommits, writtenHistory } from './accuracy.mjs';
import { idOf } from './accuracy-documents.mjs';

const root = fileURLToPath(new URL('..', import.meta.url));

/** Without clauses in the reports, a version cannot be measured in the same way. Its line stays. */
export const canBeMeasured = (line) => Boolean(line.commit) && line.verapdf?.found !== null;

/** Replaces the figures of a line. */
export function withFigures({ date, commit, what }, figures) {
  return { date, ...(commit && { commit }), ...(what && { what }), ...figures };
}

/** The parts of a line whose figures for the same files are other ones than before. */
export function changedParts(before, after) {
  return Object.keys(after).filter((part) => before[part]?.set === after[part].set && JSON.stringify(before[part]) !== JSON.stringify(after[part]));
}

/** Changes with everything that has a part in the counting. */
function idOfCounting() {
  const files = [
    ...['accuracy', 'accuracy-documents', 'accuracy-judged', 'accuracy-pages'].map((name) => `scripts/${name}.mjs`),
    ...['sets', 'techniques', 'judged', 'pages'].map((name) => `accuracy/${name}.json`),
  ];
  // Only the documents themselves: accuracy/documents.json also has what the newest version finds in them.
  const documents = idOf(JSON.parse(readFileSync(join(root, 'accuracy/documents.json'), 'utf8')));
  const hash = createHash('sha1').update(documents);
  for (const file of files) hash.update(readFileSync(join(root, file)));
  return hash.digest('hex').slice(0, 12);
}

/** Builds a version in a clone, unless it is there. Without the slow optimizations, the reports are the same. */
async function build(work, folder, commit) {
  const end = process.platform === 'win32' ? '.exe' : '';
  const program = join(work, `pave-${commit}${end}`);
  if (existsSync(program)) return program;
  const run = async (program, args, options) => {
    const child = spawn(program, args, { ...options, stdio: ['ignore', 'ignore', 'pipe'] });
    let errors = '';
    child.stderr.on('data', (data) => (errors = `${errors}${data}`.slice(-4000)));
    const status = await new Promise((done, failed) => child.on('close', done).on('error', failed));
    if (status) throw new Error(`${program} ${args[0]} failed for ${commit}:\n${errors}`);
  };
  if (!existsSync(join(folder, '.git'))) await run('git', ['clone', '--quiet', '--shared', '--no-checkout', root, folder]);
  await run('git', ['-C', folder, '-c', 'advice.detachedHead=false', 'checkout', '--quiet', '--force', commit]);
  const env = { ...process.env, CARGO_PROFILE_RELEASE_LTO: 'false', CARGO_PROFILE_RELEASE_CODEGEN_UNITS: '16', CARGO_TARGET_DIR: join(folder, 'target') };
  await run('cargo', ['build', '--release', '-p', 'pave-cli'], { cwd: folder, env });
  copyFileSync(join(folder, `target/release/pave${end}`), program);
  return program;
}

async function main() {
  const options = { sets: join(root, 'target/accuracy'), jobs: '2' };
  const args = process.argv.slice(2);
  while (args.length) {
    const name = args.shift().replace(/^--/, '');
    if (!['sets', 'jobs'].includes(name) || !args.length) throw new Error(`Unknown or incomplete option: ${name}`);
    options[name] = args.shift();
  }
  const work = join(root, 'target/history');
  const done = join(work, idOfCounting());
  mkdirSync(done, { recursive: true });
  const history = withCommits(readHistory(), commitOnMain);
  const fileOf = ({ commit }) => join(done, `${commit}.json`);
  const open = history.filter((line) => canBeMeasured(line) && !existsSync(fileOf(line)));
  const all = open.length;
  console.log(`${all} versions to measure`);
  const failed = [];
  const worker = async (folder) => {
    for (let line = open.shift(); line; line = open.shift()) {
      try {
        const { figures } = measureAll(await build(work, folder, line.commit), resolve(options.sets));
        writeFileSync(fileOf(line), JSON.stringify(figuresOfLine(figures)));
        console.log(`${line.commit} is measured. ${open.length} of ${all} are left.`);
      } catch (error) {
        failed.push(line.commit);
        console.error(error.message);
      }
    }
  };
  await Promise.all(Array.from({ length: Number(options.jobs) }, (_, i) => worker(join(work, `clone-${i + 1}`))));
  if (failed.length) {
    console.error(`Nothing is written, because these versions could not be measured: ${failed.join(', ')}`);
    process.exitCode = 1;
    return;
  }
  const lines = history.map((line) => {
    if (!canBeMeasured(line)) return line;
    const figures = JSON.parse(readFileSync(fileOf(line), 'utf8'));
    for (const part of changedParts(line, figures)) console.log(`${line.commit}: ${part} had other figures: ${JSON.stringify(line[part])}, now ${JSON.stringify(figures[part])}`);
    return withFigures(line, figures);
  });
  writeFileSync(HISTORY, writtenHistory(lines));
  console.log(`Written: ${HISTORY}. Now run scripts/accuracy.mjs --write.`);
}

if (process.argv[1] && import.meta.url === pathToFileURL(process.argv[1]).href) await main();
