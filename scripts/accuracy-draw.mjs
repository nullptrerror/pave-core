#!/usr/bin/env node
// Copyright 2026 Matias Miranda Noriega (NullPtrError)
// SPDX-License-Identifier: MPL-2.0

// Draws the next set of pages for accuracy/pages.json, and writes the tags of each one.
//
//   cargo build --release -p pave-core --example page_tags
//   node scripts/accuracy-draw.mjs
//
// --count <number>  how many pages (30)
// --sets <folder>   where the test files are, or are downloaded to (target/accuracy)
// --out <folder>    where the tags and the empty set are written to (target/pages)
//
// Nobody chooses a page: a hash of the names gives the order, so everybody draws the same ones. Look
// at each page in a PDF viewer and at its tags, and write down everything that is wrong before PAVE
// scans it.

import { spawnSync } from 'node:child_process';
import { mkdirSync, readFileSync, writeFileSync } from 'node:fs';
import { join, resolve } from 'node:path';
import { fileURLToPath, pathToFileURL } from 'node:url';
import { fetchDocuments } from './accuracy-documents.mjs';
import { namesOf, orderOf } from './accuracy-judged.mjs';
import { readPages } from './accuracy-pages.mjs';

const root = fileURLToPath(new URL('..', import.meta.url));
/** At most this many documents of a set come from one project. */
const OF_PROJECT = 4;
/** A page with fewer words says little about its tags. */
const WORDS = 40;

/** The part of the output of `page_tags` that has the tags. */
export const treeOf = (tags) => tags.split('\nTags\n\n')[1]?.split('\nArtifacts\n')[0].trim() ?? '';

function wordsOf(tree) {
  const texts = [...tree.matchAll(/"((?:[^"\\]|\\.)*)"/g)].map(([, text]) => text);
  return (texts.join(' ').match(/[\p{L}]{2,}/gu) ?? []).length;
}

const firstBy = (list, order) => list.map((one) => [order(one), one]).sort(([a], [b]) => (a < b ? -1 : 1)).map(([, one]) => one);

/**
 * One page of each of the next documents. `files` has their names as in accuracy/pages.json, `drawn`
 * the pages of the sets before, and `tagsOf` returns what `page_tags` prints for a page, or null.
 */
export function drawPages(files, drawn, count, tagsOf) {
  const used = new Set(drawn.map(({ file }) => file));
  const seen = new Set(drawn.map(({ file, page }) => treeOf(tagsOf(file, page) ?? '')));
  const ofProject = new Map();
  const pages = [];
  for (const file of firstBy(files.filter((one) => !used.has(one)), (one) => orderOf(one))) {
    if (pages.length === count) break;
    const project = file.split('/', 2).join('/');
    if ((ofProject.get(project) ?? 0) === OF_PROJECT) continue;
    const first = tagsOf(file, 1);
    if (!first) continue;
    const numbers = Array.from({ length: Number(/^Page 1 of (\d+)/.exec(first)[1]) }, (_, i) => i + 1);
    const [page] = firstBy(numbers, (number) => orderOf(file, number));
    const tags = page === 1 ? first : tagsOf(file, page);
    const tree = treeOf(tags ?? '');
    if (wordsOf(tree) < WORDS || seen.has(tree)) continue;
    seen.add(tree);
    ofProject.set(project, (ofProject.get(project) ?? 0) + 1);
    pages.push({ file, page, tags });
  }
  return pages;
}

function main() {
  const options = { count: '30', sets: join(root, 'target/accuracy'), out: join(root, 'target/pages') };
  const args = process.argv.slice(2);
  while (args.length) {
    const name = args.shift().replace(/^--/, '');
    if (!(name in options) || !args.length) throw new Error(`Unknown or incomplete option: ${name}`);
    options[name] = args.shift();
  }
  const documents = JSON.parse(readFileSync(join(root, 'accuracy/documents.json'), 'utf8'));
  const local = fetchDocuments(resolve(options.sets), documents).flat();
  const paths = new Map(namesOf(documents.sources).map((name, i) => [name, local[i]]));
  const program = join(root, `target/release/examples/page_tags${process.platform === 'win32' ? '.exe' : ''}`);
  const tagsOf = (file, page) => {
    const { status, stdout, error } = spawnSync(program, [paths.get(file), String(page)], { encoding: 'utf8', maxBuffer: 1 << 28 });
    if (error) throw new Error(`${error.message}\nBuild it first: cargo build --release -p pave-core --example page_tags`);
    return status === 0 ? stdout : null;
  };
  const drawn = `${new Date().toISOString().slice(0, 16)}Z`;
  const pages = drawPages([...paths.keys()], readPages().sets.flatMap((set) => set.pages), Number(options.count), tagsOf);
  mkdirSync(options.out, { recursive: true });
  const lines = pages.map(({ file, page, tags }, i) => {
    const name = `${String(i + 1).padStart(2, '0')}.txt`;
    writeFileSync(join(options.out, name), tags);
    console.log(`${name}: page ${page} of ${paths.get(file)}`);
    return `    {"file":${JSON.stringify(file)},"page":${page},"mistakes":[\n    ]}`;
  });
  writeFileSync(join(options.out, 'set.json'), `   {"drawn":"${drawn}","pages":[\n${lines.join(',\n')}\n   ]}\n`);
  console.log(`Written: ${resolve(options.out)}. Add the mistakes to set.json, and set.json to accuracy/pages.json.`);
}

if (process.argv[1] && import.meta.url === pathToFileURL(process.argv[1]).href) main();
