#!/usr/bin/env node
// Copyright 2026 Matias Miranda Noriega (NullPtrError)
// SPDX-License-Identifier: MPL-2.0

// Measures veraPDF with the same files and the same count as PAVE, for docs/accuracy.md.
//
//   node scripts/accuracy-verapdf.mjs [--sets <folder>]
//
// Writes accuracy/verapdf.json and what veraPDF says in accuracy/documents.json, and needs Docker. Run
// it for a new version of veraPDF, of the sets or of the documents, and then scripts/accuracy.mjs with
// --write.

import { spawnSync } from 'node:child_process';
import { readFileSync, writeFileSync } from 'node:fs';
import { join, relative, resolve } from 'node:path';
import { fileURLToPath, pathToFileURL } from 'node:url';
import { clausesOfVeraPdf, compareClauses, fetchDocuments, writtenDocuments } from './accuracy-documents.mjs';
import { nameOf } from './accuracy-judged.mjs';
import { fetchSet, measure, writtenResults } from './accuracy.mjs';

const root = fileURLToPath(new URL('..', import.meta.url));
const read = (path) => JSON.parse(readFileSync(path, 'utf8'));
const VERSION = '1.30.4';
const IMAGE = 'verapdf/cli@sha256:63368707c56282f201d51c04b6697e0f25ba80fae48a855955cecb31512f2d88';
/** Files for one process. */
const BATCH = 25;
const TRIES = 20;

/** The failed rules of a result in the form of PAVE's findings. veraPDF has failures only. */
export function issuesOf({ details }) {
  return details.ruleSummaries.map(({ specification, clause, testNumber }) => ({
    id: `${clause}/${testNumber}`,
    status: 'failed',
    standards: ['pdfua'],
    references: [`${specification}, ${clause}`],
  }));
}

/**
 * For the techniques, each failure counts for veraPDF, apart from clause 5: that is the entry that
 * says that a file is PDF/UA, which all wrong files lack and which none of them is about.
 */
export function isAboutMore(expected) {
  const rules = { includes: (clause) => clause !== '5' };
  return Object.fromEntries(Object.entries(expected).map(([id, about]) => [id, { ...about, rules }]));
}

/** veraPDF lists the rules in another order each time. */
const byNumber = (a, b) => a.localeCompare(b, 'en', { numeric: true });

/**
 * What `read` makes of the result for each file, of which `shown` failures are listed for a rule, or
 * null if veraPDF cannot read the file.
 */
function scanAll(folder, paths, read, shown) {
  const names = paths.map((path) => `/data/${relative(folder, path).replaceAll('\\', '/')}`);
  const found = new Map();
  const partOf = (name) => (name.includes('/PDF_UA-2/') ? 'ua2' : 'ua1');
  const open = new Set(names);
  for (let failures = 0; open.size; ) {
    const part = partOf([...open][0]);
    const batch = [...open].filter((name) => partOf(name) === part).slice(0, BATCH);
    const args = ['run', '--rm', '-v', `${folder}:/data:ro`, IMAGE, '-f', part, '--format', 'json', '--maxfailuresdisplayed', String(shown), ...batch];
    const run = spawnSync('docker', args, { encoding: 'utf8', maxBuffer: 1 << 28 });
    if (run.error) throw run.error;
    let jobs = [];
    try {
      jobs = JSON.parse(run.stdout).report.jobs;
    } catch {
      // veraPDF stops if the clock is set back, which Docker does on some computers.
      failures += 1;
      if (failures > TRIES) throw new Error(run.stderr);
    }
    for (const { itemDetails, validationResult, taskException } of jobs) {
      const result = validationResult?.[0];
      if (!result && taskException?.type !== 'PARSE') throw new Error(`No result for ${itemDetails.name}: ${taskException?.exceptionMessage}`);
      if (!result) console.error(`veraPDF cannot read ${itemDetails.name}: ${taskException.exceptionMessage}`);
      found.set(itemDetails.name, result ? read(result) : null);
      open.delete(itemDetails.name);
    }
    console.error(`${names.length - open.size} of ${names.length}`);
  }
  return names.map((name) => found.get(name));
}

function main() {
  const [option, value] = process.argv.slice(2);
  if (option && (option !== '--sets' || !value)) throw new Error(`Unknown or incomplete option: ${option}`);
  const folder = resolve(value ?? join(root, 'target/accuracy'));
  const sets = read(join(root, 'accuracy/sets.json'));
  for (const [set, about] of Object.entries(sets)) fetchSet(join(folder, set), about);
  const expected = isAboutMore(read(join(root, 'accuracy/techniques.json')));
  const results = measure(sets, folder, (paths) => scanAll(folder, paths, issuesOf, 1), expected);
  const head = `{\n  "version": "${VERSION}",\n  "image": "${IMAGE}",\n`;
  const documents = { ...read(join(root, 'accuracy/documents.json')), veraPDF: VERSION };
  // Whether all failures of a rule are about links is only known if all of them are listed.
  const found = scanAll(folder, fetchDocuments(folder, documents).flat(), (result) => [clausesOfVeraPdf(result), issuesOf(result)], 100000);
  const rules = [];
  for (const { source, files } of documents.sources) {
    for (const path of Object.keys(files)) {
      const [clauses, issues] = found[rules.length] ?? [null, null];
      files[path] = compareClauses(clauses, []);
      rules.push(`    ${JSON.stringify(nameOf(source, path))}: ${JSON.stringify(issues?.map(({ id }) => id).sort(byNumber) ?? null)}`);
    }
  }
  const tail = `,\n  "documents": {\n${rules.join(',\n')}\n  }\n}\n`;
  writeFileSync(join(root, 'accuracy/verapdf.json'), head + writtenResults(results).slice(2, -3) + tail);
  writeFileSync(join(root, 'accuracy/documents.json'), writtenDocuments(documents));
}

if (process.argv[1] && import.meta.url === pathToFileURL(process.argv[1]).href) main();
