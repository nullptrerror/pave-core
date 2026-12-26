// Copyright 2026 Matias Miranda Noriega (NullPtrError)
// SPDX-License-Identifier: MPL-2.0

import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { test } from 'node:test';
import { canBeMeasured, changedParts, withFigures } from './accuracy-history.mjs';
import { chart, missedMistakes, pagesTable } from './accuracy-page.mjs';
import { judgedPages, readPages, totalsOfPages } from './accuracy-pages.mjs';

const FILE = 'o/r/a.pdf';
const kinds = {
  heading: { is: 'A heading has no heading tag.', findings: ['heading-text/in-paragraph', 'headings/none'] },
  picture: { is: 'A picture has no text.', findings: ['figure-alt/*'] },
};
const at = (pageNumber, bounds) => {
  const [left, bottom, right, top] = bounds ?? [];
  return { pageNumber, ...(bounds && { bounds: { left, bottom, right, top } }), element: { path: 'Document/P' } };
};
const issue = (id, ...occurrences) => ({ id, status: 'warning', standards: ['quality'], occurrences });
const judge = (mistakes, ...issues) => judgedPages({ kinds, pages: [{ file: FILE, page: 2, mistakes }] }, new Map([[FILE, issues]]))[0];
const heading = { kind: 'heading', bounds: [10, 100, 110, 120] };

test('a finding counts if it says the same about the same place', () => {
  const outcomeOf = (...issues) => judge([heading], ...issues).mistakes[0].outcome;
  assert.equal(outcomeOf(issue('heading-text/in-paragraph', at(2, [10, 100, 110, 118]))), 'found');
  assert.equal(outcomeOf(issue('heading-text/in-paragraph', at(1, [10, 100, 110, 118]))), 'missed');
  assert.equal(outcomeOf(issue('heading-text/in-paragraph', at(2, [10, 200, 110, 218]))), 'missed');
  assert.equal(outcomeOf(issue('heading-text/paragraph', at(2, [10, 100, 110, 118]))), 'missed');
  assert.equal(outcomeOf({ ...issue('heading-text/in-paragraph', at(2, [10, 100, 110, 118])), status: 'not-checked' }), 'missed');
  assert.equal(outcomeOf(), 'missed');
});

test('a finding without a place counts for itself', () => {
  assert.equal(judge([heading], issue('headings/none', {})).mistakes[0].outcome, 'unplaced');
  assert.equal(judge([heading], issue('heading-text/in-paragraph', at(2))).mistakes[0].outcome, 'unplaced');
  // It is about another place of the document, and nobody knows which one.
  assert.equal(judge([heading], issue('heading-text/in-paragraph', at(undefined))).mistakes[0].outcome, 'missed');
  const both = judge([heading], issue('headings/none', {}), issue('heading-text/in-paragraph', at(2, heading.bounds)));
  assert.deepEqual([both.mistakes[0].outcome, both.mistakes[0].by], ['found', ['heading-text/in-paragraph']]);
});

test('a finding that fits one mistake does not count for another one around it', () => {
  const [small, large] = [{ kind: 'picture', bounds: [50, 50, 90, 90] }, { kind: 'picture', bounds: [0, 0, 600, 800] }];
  const outcomes = (...issues) => judge([small, large], ...issues).mistakes.map(({ outcome }) => outcome);
  assert.deepEqual(outcomes(issue('figure-alt/missing', at(2, small.bounds))), ['found', 'missed']);
  assert.deepEqual(outcomes(issue('figure-alt/missing', at(2, small.bounds), at(2, [200, 200, 240, 240]))), ['found', 'found']);
});

test('what matches no mistake is listed', () => {
  const { rest } = judge([heading], issue('figure-alt/missing', at(2, [0, 0, 5, 5]), at(3, [0, 0, 5, 5])), issue('headings/none', {}));
  assert.deepEqual(rest.map(({ id, page }) => [id, page]), [['figure-alt/missing', 2]]);
});

test('the page counts the mistakes, and starts with what PAVE misses the most', () => {
  const picture = { kind: 'picture', bounds: [0, 0, 9, 9], what: 'A logo.', outcome: 'found' };
  const pages = [
    { file: FILE, page: 2, mistakes: [picture, { ...heading, what: 'The title.', outcome: 'missed' }, { ...heading, what: '“One”.', outcome: 'unplaced' }] },
    { file: FILE, page: 3, checked: 'somebody', mistakes: [] },
  ];
  assert.deepEqual(totalsOfPages(pages), { pages: 2, found: 1, unplaced: 1, missed: 1, checked: 1 });
  const lines = pagesTable(pages, kinds).split('\n');
  assert.match(lines[0], /^\*\*PAVE finds 1 of 3 mistakes on 2 pages at their place \(33\.3 %\)\.\*\* .* It misses 1\. Pages checked by a person: 1\.$/);
  assert.deepEqual(lines.slice(-2), ['| A heading has no heading tag. | 2 | 0 | 1 | 1 |', '| A picture has no text. | 1 | 1 | 0 | 0 |']);
  const sources = [{ source: 'https://github.com/o/r', commit: 'c1', files: { 'a.pdf': {} } }];
  assert.deepEqual(missedMistakes(pages, kinds, { sources }).split('\n').slice(2), [
    '| A heading has no heading tag. | 2 | [a.pdf](https://github.com/o/r/blob/c1/a.pdf), p. 2 | The title. (10 100 110 120)<br>“One”. (10 100 110 120) |',
  ]);
});

test('an old version keeps its date and name, and gets the figures of today', () => {
  const line = { date: '2026-12-26T00:00Z', commit: 'c1', what: 'A rule', verapdf: { set: 's1', found: 1 }, judged: { set: 'old', right: 1 } };
  assert.ok(canBeMeasured(line));
  assert.ok(!canBeMeasured({ ...line, commit: undefined }));
  assert.ok(!canBeMeasured({ ...line, verapdf: { set: 's1', found: null } }));
  const figures = { verapdf: { set: 's1', found: 2 }, judged: { set: 'new', right: 5 }, pages: { set: 'p1', found: 3 } };
  assert.deepEqual(withFigures(line, figures), { date: line.date, commit: 'c1', what: 'A rule', ...figures });
  // Other judgements can have other figures, but not the same files.
  assert.deepEqual(changedParts(line, figures), ['verapdf']);
});

test('the chart has a line for the pages from the first version that was measured with them', () => {
  const sets = { verapdf: { wrong: 10, right: 10 } };
  const lineOf = (date, found, pages) => ({ date, verapdf: { found, clean: 5 }, ...(pages && { pages }) });
  const history = [lineOf('2026-12-20T00:00Z', null), lineOf('2026-12-21T00:00Z', 4, { found: 1, unplaced: 1, missed: 2 }), lineOf('2026-12-22T00:00Z', 5, { found: 2, unplaced: 1, missed: 1 })];
  const svg = chart(sets, history);
  assert.match(svg, /veraPDF: 50\.0 % of the wrong files found, 50\.0 % of the right files pass\. Real pages: 50\.0 % of the mistakes found at their place\./);
  assert.equal([...svg.matchAll(/class="line pages" d="M[\d. ]+H/g)].length, 1);
});

test('each mistake has a kind, a place and a description, and each kind names findings that exist', () => {
  const { kinds: all, pages } = readPages();
  const text = readFileSync(new URL('../docs/findings.md', import.meta.url), 'utf8');
  // The page has one part for all rules about elements in the wrong place, such as `nesting-P`.
  const exists = (id) => text.includes(id.endsWith('*') ? `### ${id.replace(/(-[A-Z]\w*)?\/?\*$/, '')}` : `\`${id}\``);
  for (const [kind, { is, findings: own }] of Object.entries(all)) {
    assert.match(is, /\.$/, kind);
    assert.deepEqual(own, [...own].sort(), kind);
    for (const id of own) assert.ok(exists(id), `${kind}: ${id}`);
  }
  assert.equal(new Set(pages.map(({ file, page }) => `${file} ${page}`)).size, pages.length);
  for (const { file, page, mistakes } of pages) {
    assert.match(file, /^[^/]+\/[^/]+\/.+\.pdf$/i);
    assert.ok(page > 0, file);
    for (const { kind, bounds, what } of mistakes) {
      assert.ok(all[kind], `${file}: ${kind}`);
      assert.ok(bounds.length === 4 && bounds.every(Number.isInteger) && bounds[0] < bounds[2] && bounds[1] < bounds[3], `${file}: ${bounds}`);
      assert.match(what, /[.)”]$/, `${file}: ${bounds}`);
    }
  }
});
