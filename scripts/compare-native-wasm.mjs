#!/usr/bin/env node
// Copyright 2026 Matias Miranda Noriega (NullPtrError)
// SPDX-License-Identifier: MPL-2.0

// Checks that the native programs and all exports of the WebAssembly package give the same results:
// for every fixture, which must also match its golden report, and for the files in the arguments.
//
//   node scripts/compare-native-wasm.mjs [file.pdf ...]
//
// Build the programs and the package first, as .github/workflows/ci.yml does.

import { execFileSync } from 'node:child_process';
import { readFileSync, readdirSync } from 'node:fs';
import { createRequire } from 'node:module';
import { basename, join } from 'node:path';
import { fileURLToPath } from 'node:url';

const root = fileURLToPath(new URL('..', import.meta.url));
const wasm = createRequire(import.meta.url)(join(root, 'crates/pave-wasm/pkg/pave_wasm.js'));
const suffix = process.platform === 'win32' ? '.exe' : '';
const PAVE = join(root, 'target/release', `pave${suffix}`);
const PAGE_LEAVES = join(root, 'target/release/examples', `page_leaves${suffix}`);

const run = (program, args) =>
  execFileSync(program, args, { encoding: 'utf8', maxBuffer: 1 << 30 }).trimEnd();

/** A report without the two fields that can differ (docs/report.md, "Comparing reports"). */
const comparable = (json) =>
  json
    .replace(/"durationSeconds":[^,}]+/, '"durationSeconds":0')
    .replace(/("document":\{)"path":"(?:[^"\\]|\\.)*",/, '$1');

/** The same values as JavaScript writes them. */
const rewritten = (json) => JSON.stringify(JSON.parse(json));

let failures = 0;
let comparisons = 0;

/** Compares two texts, and shows where they start to differ. */
function same(what, expected, actual) {
  comparisons += 1;
  if (expected === actual) return;
  failures += 1;
  let at = 0;
  while (at < expected.length && expected[at] === actual[at]) at += 1;
  const part = (text) => JSON.stringify(text.slice(Math.max(0, at - 80), at + 80));
  console.error(`${what}: different from character ${at} on`);
  console.error(`  expected ${part(expected)}\n  actual   ${part(actual)}`);
}

function compare(path, golden) {
  const file = basename(path);
  const pdf = new Uint8Array(readFileSync(path));

  const native = comparable(run(PAVE, [path, '--minify']));
  if (golden !== undefined) {
    same(`${file}, golden and native`, rewritten(golden), rewritten(native));
  }
  same(`${file}, native and scan_pdf_json`, native, comparable(wasm.scan_pdf_json(pdf, file)));
  const report = comparable(JSON.stringify(wasm.scan_pdf(pdf, file)));
  same(`${file}, native and scan_pdf`, rewritten(native), report);

  // All pages, one page, and some of the pages
  for (const [args, page, max] of [
    [[]],
    [['--page', '1'], 1],
    [['--max', '2'], undefined, 2],
  ]) {
    const leaves = run(PAGE_LEAVES, [path, ...args]);
    const name = `${file} ${args.join(' ')}, native and`;
    const json = wasm.extract_page_leaves_json(pdf, page, max);
    same(`${name} extract_page_leaves_json`, leaves, json);
    const object = JSON.stringify(wasm.extract_page_leaves(pdf, page, max));
    same(`${name} extract_page_leaves`, rewritten(leaves), object);
  }
}

const pdfs = join(root, 'fixtures/pdfs');
const fixtures = readdirSync(pdfs).filter((name) => name.endsWith('.pdf')).sort();
if (fixtures.length === 0) throw new Error('No fixture PDFs found');
for (const name of fixtures) {
  const golden = join(root, 'fixtures/golden', name.replace(/\.pdf$/, '.json'));
  compare(join(pdfs, name), readFileSync(golden, 'utf8'));
}
const others = process.argv.slice(2);
for (const path of others) compare(path);

const files = `${fixtures.length} fixtures and ${others.length} other files`;
if (failures > 0) {
  console.error(`${failures} of ${comparisons} comparisons differ (${files}).`);
  process.exit(1);
}
console.log(`The native programs and WebAssembly agree: ${comparisons} comparisons, ${files}.`);
