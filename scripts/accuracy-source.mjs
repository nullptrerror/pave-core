#!/usr/bin/env node
// Copyright 2026 Matias Miranda Noriega (NullPtrError)
// SPDX-License-Identifier: MPL-2.0

// Adds real documents to accuracy/documents.json: PDFs with tags from repositories on GitHub in which
// somebody publishes documents, such as a public agency.
//
//   cargo build --release -p pave-core --example page_tags
//   node scripts/accuracy-source.mjs GSA/CFO.gov italia/ansc
//
// --sets <folder>  where the documents are, or are downloaded to (target/accuracy)
//
// Nobody chooses a document: a hash of the names gives the order, and the first ones with tags are
// taken. Look at each one afterwards, and delete the line of a document that is about private persons.
// Then run scripts/accuracy-verapdf.mjs, which measures veraPDF with them.

import { execFileSync, spawnSync } from 'node:child_process';
import { createHash } from 'node:crypto';
import { readFileSync, writeFileSync } from 'node:fs';
import { join, resolve } from 'node:path';
import { fileURLToPath, pathToFileURL } from 'node:url';
import { fetchDocuments, writtenDocuments } from './accuracy-documents.mjs';
import { treeOf } from './accuracy-draw.mjs';
import { nameOf, orderOf } from './accuracy-judged.mjs';

const root = fileURLToPath(new URL('..', import.meta.url));
/** So many documents of a repository are taken, and so many are looked at to find them. */
const WANTED = 6;
const TRIES = 30;
/** With fewer, a repository is not worth its download. */
const FEWEST = 3;
const [SMALLEST, LARGEST] = [5_000, 3_000_000];
/** Folders with files for tests, or of other projects. */
const OTHERS = /(^|[/_-])(tests?|specs?|fixtures?|testdata|vendor|third[_-]?party|node_modules|examples?|samples?)(?=[/_-])[^/]*\//i;
/** Windows cannot have such names. If a repository has a single one, git cannot use it there. */
const IMPOSSIBLE = /[<>:"\\|?*\p{Cc}]|[. ](\/|$)/u;

/** A name in a repository that keeps it from being used on Windows. */
export const impossibleIn = (files) => files.find(({ path }) => IMPOSSIBLE.test(path))?.path;

/** The PDFs of a repository that can be taken, in the order of their hashes. `files` are entries of a tree of git. */
export function candidatesOf(source, files) {
  return files
    .filter(({ type, path, size }) => type === 'blob' && /\.pdf$/i.test(path) && size >= SMALLEST && size <= LARGEST && !OTHERS.test(path))
    .map((file) => [orderOf(nameOf(source, file.path)), file])
    .sort(([a], [b]) => (a < b ? -1 : 1))
    .map(([, file]) => file);
}

/**
 * The first candidates with tags. `known` has the hashes of all documents so far, because a copy says
 * nothing new. `areTagged` gets some paths and says for each one whether it has tags.
 */
export function chooseDocuments(candidates, known, areTagged) {
  const different = candidates.filter(({ sha }) => !known.has(sha) && known.add(sha)).slice(0, TRIES);
  const chosen = [];
  while (different.length && chosen.length < WANTED) {
    const next = different.splice(0, WANTED).map(({ path }) => path);
    const tagged = areTagged(next);
    chosen.push(...next.filter((_, i) => tagged[i]));
  }
  return chosen.length < FEWEST ? [] : chosen.slice(0, WANTED);
}

/** The name that git has for the content of a file. */
const hashOf = (bytes) => createHash('sha1').update(`blob ${bytes.length}\0`).update(bytes).digest('hex');

async function filesOf(repository, commit) {
  const answer = await fetch(`https://api.github.com/repos/${repository}/git/trees/${commit}?recursive=1`);
  if (!answer.ok) throw new Error(`${repository}: GitHub answers ${answer.status}`);
  return (await answer.json()).tree;
}

async function main() {
  const repositories = process.argv.slice(2);
  const at = repositories.indexOf('--sets');
  const sets = resolve(at < 0 ? join(root, 'target/accuracy') : repositories.splice(at, 2)[1]);
  const wrong = repositories.find((one) => !/^[\w.-]+\/[\w.-]+$/.test(one));
  if (wrong || !repositories.length) throw new Error(`Name repositories as owner/name${wrong ? `, not ${wrong}` : ''}`);
  const program = join(root, `target/release/examples/page_tags${process.platform === 'win32' ? '.exe' : ''}`);
  const isTagged = (path) => {
    const { stdout, error } = spawnSync(program, [path, '1'], { encoding: 'utf8', maxBuffer: 1 << 28, timeout: 60_000 });
    if (error?.code === 'ENOENT') throw new Error('Build it first: cargo build --release -p pave-core --example page_tags');
    return treeOf(stdout ?? '').includes('"');
  };
  const file = join(root, 'accuracy/documents.json');
  const documents = JSON.parse(readFileSync(file, 'utf8'));
  const known = new Set(fetchDocuments(sets, documents).flat().map((path) => hashOf(readFileSync(path))));
  for (const [i, repository] of repositories.entries()) {
    const source = `https://github.com/${repository}`;
    const count = `${i + 1} of ${repositories.length}: ${repository}`;
    if (documents.sources.some((one) => one.source === source)) {
      console.log(`${count} is there already`);
      continue;
    }
    const [commit] = execFileSync('git', ['ls-remote', source, 'HEAD'], { encoding: 'utf8' }).split('\t');
    const empty = (paths) => Object.fromEntries(paths.map((path) => [path, { both: [], verapdf: [], pave: [] }]));
    const files = await filesOf(repository, commit);
    if (impossibleIn(files)) {
      console.log(`${count} is left out, because Windows cannot have the name ${impossibleIn(files)}`);
      continue;
    }
    const candidates = candidatesOf(source, files);
    const chosen = chooseDocuments(candidates, known, (paths) => fetchDocuments(sets, { sources: [{ source, commit, files: empty(paths) }] })[0].map(isTagged));
    console.log(`${count}: ${chosen.length} of ${candidates.length} PDFs`);
    if (!chosen.length) continue;
    documents.sources.push({ source, commit, files: empty(chosen) });
    writeFileSync(file, writtenDocuments(documents));
  }
}

if (process.argv[1] && import.meta.url === pathToFileURL(process.argv[1]).href) await main();
