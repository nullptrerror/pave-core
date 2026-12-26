// Copyright 2026 Matias Miranda Noriega (NullPtrError)
// SPDX-License-Identifier: MPL-2.0

import assert from 'node:assert/strict';
import { test } from 'node:test';
import { judgedPlaces, judgedTable } from './accuracy-page.mjs';
import { isSame, judgedKinds, placesOfKinds, readJudged, reportsByName, sampleOf, totalsOfJudged } from './accuracy-judged.mjs';

const occurrence = (pageNumber, left = 0) => ({ pageNumber, bounds: { left, bottom: 0, right: left + 10, top: 10 }, element: { path: 'Document/P' }, context: `p. ${pageNumber}` });
const issue = (id, status, standards, ...occurrences) => ({ id, status, standards, occurrences });
const place = (file, page, left = 0) => ({ file, page, bounds: [left, 0, left + 10, 10], element: 'Document/P', context: `p. ${page}` });

test('a document has the name of its project and its path', () => {
  const sources = [{ source: 'https://github.com/a/b', files: { 'x/1.pdf': {}, '2.pdf': {} } }, { source: 'https://github.com/c/d', files: { '3.pdf': {} } }];
  const found = [issue('a/b', 'warning', ['quality'])];
  assert.deepEqual([...reportsByName(sources, [found, null, []])], [['a/b/x/1.pdf', found], ['a/b/2.pdf', []], ['c/d/3.pdf', []]]);
});

test('only what no other program reports and what is no fact is judged', () => {
  const issues = [
    issue('text-contrast/below-aa', 'failed', ['wcag'], occurrence(1)),
    issue('paragraph-text/split', 'warning', ['quality'], occurrence(2), occurrence(3)),
    issue('figure-alt/missing', 'failed', ['pdfua', 'wcag'], occurrence(1)),
    issue('font-program/not-checked', 'not-checked', ['pdfua'], occurrence(1)),
    issue('headings/none', 'warning', ['quality'], {}),
    issue('nesting-P/unusual', 'warning', ['pdfua'], occurrence(1)),
  ];
  const kinds = placesOfKinds(new Map([['a.pdf', issues]]), ['headings/none', 'nesting-*']);
  assert.deepEqual([...kinds], [['paragraph-text/split', [[place('a.pdf', 2), place('a.pdf', 3)]]], ['text-contrast/below-aa', [[place('a.pdf', 1)]]]]);
});

test('a sample has places of many documents, in an order that only depends on the names', () => {
  const large = Array.from({ length: 50 }, (_, i) => place('large.pdf', i + 1));
  const few = sampleOf('a/b', [large, [place('small.pdf', 60)]]);
  assert.deepEqual(few.map(({ file }) => file).sort(), ['large.pdf', 'large.pdf', 'large.pdf', 'small.pdf']);
  assert.deepEqual(sampleOf('a/b', [[place('small.pdf', 60)], [...large].reverse()]), few);
  assert.notDeepEqual(sampleOf('a/c', [large]), sampleOf('a/b', [large]));
  const many = Array.from({ length: 30 }, (_, i) => [place(`${i}.pdf`, i + 1), place(`${i}.pdf`, i + 100)]);
  const sample = sampleOf('a/b', many);
  assert.equal(new Set(sample.map(({ file }) => file)).size, 10);
  assert.equal(sample.length, 10);
});

test('a copy of a document counts once', () => {
  assert.equal(sampleOf('a/b', [[place('one.pdf', 1)], [place('copy.pdf', 1)]]).length, 1);
});

test('a place is the same one if its box is nearly the same', () => {
  assert.ok(isSame(place('a.pdf', 1), { ...place('a.pdf', 1, 2), element: 'Document/P[2]' }));
  assert.ok(!isSame(place('a.pdf', 1), place('a.pdf', 1, 8)));
  assert.ok(!isSame(place('a.pdf', 1), place('a.pdf', 2)));
  assert.ok(!isSame(place('a.pdf', 1), place('b.pdf', 1)));
  assert.ok(isSame({ file: 'a.pdf', element: 'P' }, { file: 'a.pdf', element: 'P', bounds: [1, 1, 2, 2] }));
  assert.ok(isSame({ file: 'a.pdf' }, { file: 'a.pdf' }));
});

test('judgements are compared with what a version reports', () => {
  const documents = new Map([['a.pdf', [issue('a/b', 'warning', ['quality'], occurrence(1), occurrence(2), occurrence(3))]]]);
  const judged = {
    'a/b': [{ ...place('a.pdf', 1), is: 'right' }, { ...place('a.pdf', 2), is: 'wrong' }, { ...place('a.pdf', 8), is: 'right' }, { ...place('b.pdf', 1), is: 'wrong' }],
    'c/d': [{ ...place('a.pdf', 1), is: 'right', checked: 'somebody' }],
  };
  const kinds = judgedKinds({ facts: [], judged }, documents);
  assert.deepEqual(kinds.map(({ id, documents, places }) => [id, documents, places]), [['a/b', 1, 3], ['c/d', 0, 0]]);
  assert.deepEqual(kinds[0].open, [place('a.pdf', 3)]);
  assert.deepEqual(totalsOfJudged(kinds), { right: 1, wrong: 1, unclear: 0, lost: 2, solved: 1, open: 1, checked: 1 });
});

test('the page counts the judged places, and lists those to solve', () => {
  const sources = [{ source: 'https://github.com/o/r', commit: 'c1', files: { 'x/a.pdf': {}, 'b.pdf': {} } }];
  const at = (file, page, why) => ({ file: `o/r/${file}`, page, ...(why && { why }) });
  const kind = {
    id: 'a/b', documents: 2, places: 9,
    right: [at('b.pdf', 1), at('b.pdf', 2), at('b.pdf', 3)], wrong: [at('x/a.pdf', 1, 'A logo.')], unclear: [],
    lost: [at('b.pdf', 4)], solved: [at('b.pdf', 5, 'A footer.')], open: [at('b.pdf')], checked: [],
  };
  const text = judgedTable([kind]);
  assert.match(text, /\*\*3 of 4 judged places are right \(75\.0 %\)\.\*\* Unclear: 0\. Not judged yet: 1\. No longer reported: 1 wrong and 1 right ones\. Checked by a person: 0\./);
  assert.match(text, /^\| `a\/b` \| 2 \| 9 \| 3 \| 1 \| 0 \| 1 \| 1 \| 1 \|$/m);
  assert.deepEqual(judgedPlaces([kind], { sources }).split('\n').slice(2), [
    '| Wrong | `a/b` | A logo. | [a.pdf](https://github.com/o/r/blob/c1/x/a.pdf), p. 1 |',
    '| Right, but no longer reported | `a/b` |  | [b.pdf](https://github.com/o/r/blob/c1/b.pdf), p. 4 |',
    '| Not judged yet | `a/b` |  | [b.pdf](https://github.com/o/r/blob/c1/b.pdf) |',
  ]);
  assert.equal(judgedPlaces([], { sources }), 'None.');
});

test('each judgement names a file, and says why a place is not right', () => {
  const { facts, judged } = readJudged();
  assert.deepEqual(facts, [...facts].sort());
  assert.deepEqual(Object.keys(judged), Object.keys(judged).sort());
  for (const [id, places] of Object.entries(judged)) {
    for (const { file, is, why } of places) {
      assert.match(file, /^[^/]+\/[^/]+\/.+\.pdf$/i, id);
      assert.ok(['right', 'wrong', 'unclear'].includes(is), `${id}: ${is}`);
      assert.ok(is === 'right' || why, `${id}: ${file} says nothing about why it is ${is}`);
    }
  }
});
