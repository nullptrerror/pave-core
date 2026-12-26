// Copyright 2026 Matias Miranda Noriega (NullPtrError)
// SPDX-License-Identifier: MPL-2.0

import { test } from 'node:test';
import assert from 'node:assert/strict';
import { differencesTable, keptFiles, openFiles } from './accuracy-page.mjs';
import { reasonsOfDocuments, reasonsOfFiles } from './accuracy-reasons.mjs';

const RESULTS = {
  s: { commit: 'abc', files: { 'a/one.pdf': ['missed'], 'a/two.pdf': ['alarm', 'x/y'], 'a/three.pdf': ['found', 'x/y'], 'b/two.pdf': ['clean'], 'a/four.pdf': ['other', 'x/y'] } },
};
const SETS = { s: { name: 'A set', source: 'https://example.org/s' } };
const document = (verapdf, pave) => ({ both: [], verapdf, pave });
const DOCUMENTS = {
  sources: [{
    source: 'https://example.org/d',
    commit: 'def',
    files: { 'x/a.pdf': document(['7.2'], ['6.1 b/one, b/two']), 'x/b.pdf': document(['7.2'], ['6.1 b/two', '7.6 c/one']), 'x/c.pdf': document([], []) },
  }],
};

test('a test file that is judged wrongly has a reason, or is one that nobody has looked at', () => {
  const { known, unknown, old } = reasonsOfFiles([{ files: ['one.pdf'], why: 'w' }], RESULTS);
  assert.deepEqual(known[0].places, [['s', 'a/one.pdf', ['missed']]]);
  assert.deepEqual(unknown.map(([, path]) => path), ['a/two.pdf', 'a/four.pdf']);
  assert.deepEqual(old, []);
});

test('the reason of a file that is judged rightly now is old', () => {
  const { old } = reasonsOfFiles([{ files: ['three.pdf', 'ne.pdf', 'one.pdf'], why: 'w' }], RESULTS);
  assert.deepEqual(old, ['three.pdf', 'ne.pdf']);
});

test('a name that stands for two files needs its folder', () => {
  const results = { s: { files: { 'a/one.pdf': ['missed'], 'b/one.pdf': ['missed'] } } };
  assert.match(reasonsOfFiles([{ files: ['one.pdf'] }], results).old[0], /2 files/);
  assert.deepEqual(reasonsOfFiles([{ files: ['a/one.pdf'] }], results).old, []);
});

test('a difference is known by the document in veraPDF, and by the findings in PAVE', () => {
  const reasons = [
    { only: 'verapdf', clause: '7.2', files: ['a.pdf'] },
    { only: 'pave', clause: '6.1', findings: ['b/two'] },
    { only: 'pave', clause: '7.6', findings: ['c/one'] },
  ];
  const { known, unknown, old } = reasonsOfDocuments(reasons, DOCUMENTS);
  assert.deepEqual(known.map(({ places }) => places.map(({ path }) => path)), [['x/a.pdf'], ['x/b.pdf'], ['x/b.pdf']]);
  // One finding with a reason does not explain the other one.
  assert.deepEqual(unknown.map(({ path, clause }) => [path, clause]), [['x/a.pdf', '6.1'], ['x/b.pdf', '7.2']]);
  assert.deepEqual(old, []);
});

test('a reason with findings and documents only holds for these documents', () => {
  const reasons = [
    { only: 'pave', clause: '6.1', findings: ['b/two'], files: ['a.pdf'] },
    { only: 'pave', clause: '6.1', findings: ['b/one', 'b/two'], files: ['b.pdf'] },
  ];
  const { known, unknown } = reasonsOfDocuments(reasons, DOCUMENTS);
  assert.deepEqual(known.map(({ places }) => places.map(({ path }) => path)), [[], ['x/b.pdf']]);
  assert.ok(unknown.some(({ path, clause }) => path === 'x/a.pdf' && clause === '6.1'));
});

test('the reason of a difference that is gone is old', () => {
  const reasons = [
    { only: 'verapdf', clause: '7.2', files: ['a.pdf', 'c.pdf'] },
    { only: 'pave', clause: '6.1', findings: ['b/one', 'b/two', 'b/three'] },
    { only: 'pave', clause: '7.2', findings: ['b/one'] },
  ];
  assert.deepEqual(reasonsOfDocuments(reasons, DOCUMENTS).old, ['c.pdf (7.2)', 'b/three (6.1)', 'b/one (7.2)']);
});

test('the page separates what is to solve from results that stay', () => {
  const reasons = reasonsOfFiles([{ files: ['one.pdf'], why: 'to do', open: true, issue: 7 }, { files: ['two.pdf'], why: 'it stays' }], RESULTS);
  const open = openFiles(SETS, RESULTS, reasons, {});
  assert.match(open, /A set:\*\* 2\n/);
  assert.match(open, /one\.pdf.*Nothing found.*to do.*#7/);
  assert.match(open, /four\.pdf.*Only another finding, `x\/y`.*Nobody has looked/);
  assert.doesNotMatch(open, /two\.pdf/);
  assert.match(keptFiles(SETS, RESULTS, reasons), /\| 1 \| \[two\.pdf\].*it stays/);
});

test('the page says how many differences nobody has looked at', () => {
  const reasons = [{ only: 'verapdf', clause: '7.2', files: ['a.pdf', 'b.pdf'], why: 'w', right: 'both' }];
  const text = differencesTable(reasonsOfDocuments(reasons, DOCUMENTS));
  assert.match(text, /all 5 differences\. Nobody has looked at 3 of them/);
  assert.match(text, /\| 7\.2 \| veraPDF \| 2 \(/);
});
