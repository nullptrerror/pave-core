// Copyright 2026 Matias Miranda Noriega (NullPtrError)
// SPDX-License-Identifier: MPL-2.0

import assert from 'node:assert/strict';
import { test } from 'node:test';
import { candidatesOf, chooseDocuments, impossibleIn } from './accuracy-source.mjs';

const source = 'https://github.com/o/r';
const pdf = (path, more = {}) => ({ type: 'blob', path, size: 10_000, sha: path, ...more });

test('only published PDFs of a usual size are candidates', () => {
  const files = [
    pdf('docs/plan.pdf'), pdf('docs/Protest letter.PDF'), pdf('docs/plan.docx'), pdf('docs/folder.pdf', { type: 'tree' }),
    pdf('small.pdf', { size: 400 }), pdf('large.pdf', { size: 9_000_000 }),
    pdf('tests/a.pdf'), pdf('src/functional-tests/upload/a.pdf'), pdf('web/node_modules/x/a.pdf'), pdf('test_files/a.pdf'),
  ];
  assert.deepEqual(candidatesOf(source, files).map(({ path }) => path).sort(), ['docs/Protest letter.PDF', 'docs/plan.pdf']);
});

test('a name that Windows cannot have is noticed in any file', () => {
  for (const name of ['who?.pdf', 'a: b.md', 'folder /a.pdf', 'folder./a.pdf']) assert.equal(impossibleIn([pdf('a.pdf'), pdf(name)]), name);
  assert.equal(impossibleIn([pdf('Plan (1) – été v1.2.pdf'), pdf('.github/a.yml')]), undefined);
});

test('the order of the candidates does not depend on the order of the files', () => {
  const files = Array.from({ length: 9 }, (_, i) => pdf(`${i}.pdf`));
  const ordered = candidatesOf(source, files);
  assert.deepEqual(candidatesOf(source, files.toReversed()), ordered);
  assert.notDeepEqual(ordered, files);
});

test('the first six documents with tags are taken, and no copy', () => {
  const candidates = Array.from({ length: 20 }, (_, i) => pdf(`${i}.pdf`));
  candidates[4].sha = candidates[2].sha;
  const known = new Set(['0.pdf']);
  const chosen = chooseDocuments(candidates, known, (paths) => paths.map((path) => path !== '3.pdf'));
  assert.deepEqual(chosen, ['1.pdf', '2.pdf', '5.pdf', '6.pdf', '7.pdf', '8.pdf']);
});

test('a repository with fewer than three documents with tags is left out, and nobody looks at all of its files', () => {
  const candidates = Array.from({ length: 99 }, (_, i) => pdf(`${i}.pdf`));
  const seen = [];
  const chosen = chooseDocuments(candidates, new Set(), (paths) => paths.map((path) => seen.push(path) <= 2));
  assert.deepEqual([chosen, seen.length], [[], 30]);
});
