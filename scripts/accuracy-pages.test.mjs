// Copyright 2026 Matias Miranda Noriega (NullPtrError)
// SPDX-License-Identifier: MPL-2.0

import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { test } from 'node:test';
import { drawPages } from './accuracy-draw.mjs';
import { canBeMeasured, changedParts, withFigures } from './accuracy-history.mjs';
import { nameOf, namesOf } from './accuracy-judged.mjs';
import { chart, missedMistakes, namedTable, pagesTable } from './accuracy-page.mjs';
import { figuresOfPages, judgedPages, namedMistakes, pagesOfLine, readPages, totalsOfPages, whenDrawn } from './accuracy-pages.mjs';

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
const judge = (mistakes, ...issues) => judgedPages(kinds, [{ file: FILE, page: 2, mistakes }], new Map([[FILE, issues]]))[0];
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

test('both programs are asked the same: whether the report about the document names such a mistake', () => {
  const both = { heading: { ...kinds.heading, veraPDF: ['7.4.2/1'] }, picture: kinds.picture };
  const picture = { kind: 'picture', bounds: [0, 0, 9, 9], what: 'A logo.' };
  const pages = [{ file: FILE, page: 2, mistakes: [heading, picture] }];
  const named = (issues, rules) => namedMistakes(both, pages, new Map([[FILE, issues]]), { [FILE]: rules })
    .map(({ fails, names, veraPDF }) => [fails, names, veraPDF]);
  const failure = (id, standard, ...occurrences) => ({ ...issue(id, ...occurrences), status: 'failed', standards: [standard] });
  assert.deepEqual(named([], []), [[false, false, false], [false, false, false]]);
  // The place does not matter, because veraPDF has none.
  assert.deepEqual(named([issue('headings/none', {}), failure('figure-alt/missing', 'pdfua', at(7, [1, 1, 2, 2]))], ['7.4.2/1', '7.3/1']), [[false, true, true], [true, true, false]]);
  assert.deepEqual(named([failure('figure-alt/missing', 'wcag', at(2))], [])[1], [false, true, false]);
  assert.deepEqual(named([{ ...issue('headings/none', {}), status: 'not-checked' }], ['7.4.2/2'])[0], [false, false, false]);
  assert.deepEqual(named([issue('headings/none', {})], null)[0], [false, true, false]);
  assert.throws(() => namedMistakes(both, pages, new Map([[FILE, []]]), {}), /accuracy-verapdf\.mjs/);

  const one = (fails, names, veraPDF, kind = 'heading') => ({ file: FILE, page: 2, kind, what: 'A title.', bounds: [1, 2, 3, 4], fails, names, veraPDF });
  const sets = [[one(false, true, false), one(true, true, true)], [one(false, false, true), one(true, true, false, 'picture')]];
  const lines = namedTable(sets, both, '1.0', { sources: [{ source: 'https://github.com/o/r', commit: 'c1', files: { 'a.pdf': {} } }] }).split('\n');
  assert.deepEqual(lines.slice(2, 6), [
    '| The newest pages: a failure of PDF/UA | 1 of 2 | 1 of 2 |',
    '| The newest pages: any finding | 1 of 2 | 1 of 2 |',
    '| All pages: a failure of PDF/UA | 2 of 4 | 2 of 4 |',
    '| All pages: any finding | 3 of 4 | 2 of 4 |',
  ]);
  assert.ok(lines.includes('| A heading has no heading tag. | 3 | 1 | 2 | 2 |'));
  assert.ok(lines.includes('Only veraPDF names 1 of them: A title. ([a.pdf](https://github.com/o/r/blob/c1/a.pdf), p. 2)'));
  assert.ok(!lines.some((line) => line.includes('cannot read')));

  sets[1].push({ ...one(false, true, false), isUnread: true });
  const unread = namedTable(sets, both, '1.0', { sources: [{ source: 'https://github.com/o/r', commit: 'c1', files: { 'a.pdf': {} } }] });
  assert.match(unread, /veraPDF cannot read \[a\.pdf\]\(\S+\), p\. 2, so it names none of the 1 mistakes there\./);
});

test('the page counts the mistakes, and starts with what PAVE misses the most', () => {
  const picture = { kind: 'picture', bounds: [0, 0, 9, 9], what: 'A logo.', outcome: 'found' };
  const pages = [
    { file: FILE, page: 2, mistakes: [picture, { ...heading, what: 'The title.', outcome: 'missed' }, { ...heading, what: '“One”.', outcome: 'unplaced' }] },
    { file: FILE, page: 3, checked: 'somebody', mistakes: [] },
  ];
  assert.deepEqual(totalsOfPages(pages), { pages: 2, found: 1, unplaced: 1, missed: 1, checked: 1 });
  const earlier = [{ file: FILE, page: 4, mistakes: [picture] }];
  const history = [
    { date: '2026-12-01T09:00Z', pages1: { found: 0 }, pages2: { found: 0 } },
    { date: '2026-12-26T07:01Z', pages1: { found: 1 }, pages2: { found: 0 } },
    { date: '2026-12-26T07:02Z', pages1: { found: 1 }, pages2: { found: 1 } },
  ];
  const lines = pagesTable([{ drawn: '2026-12-01T10:00Z', pages: earlier }, { drawn: '2026-12-26T07:01Z', pages }], kinds, history).split('\n');
  assert.match(lines[0], /^\*\*PAVE finds 1 of 3 mistakes on the 2 newest pages at their place \(33\.3 %\)\.\*\* It was 0 \(0\.0 %\) when they were drawn, .* It misses 1\. Pages checked by a person: 1\.$/);
  assert.deepEqual(lines.slice(4, 6), ['| 2026-12-26 07:01 UTC | 2 | 3 | 0 (0.0 %) | 1 (33.3 %) | 1 | 1 |', '| 2026-12-01 10:00 UTC | 1 | 1 | 0 (0.0 %) | 1 (100.0 %) | 0 | 0 |']);
  assert.deepEqual(lines.slice(-2), ['| A heading has no heading tag. | 2 | 0 | 1 | 1 |', '| A picture has no text. | 2 | 2 | 0 | 0 |']);
  const sources = [{ source: 'https://github.com/o/r', commit: 'c1', files: { 'a.pdf': {} } }];
  assert.deepEqual(missedMistakes(pages, kinds, { sources }).split('\n').slice(2), [
    '| A heading has no heading tag. | 2 | [a.pdf](https://github.com/o/r/blob/c1/a.pdf), p. 2 | The title. (10 100 110 120)<br>“One”. (10 100 110 120) |',
  ]);
});

test('each set of pages is counted apart, also when it was drawn', () => {
  const pageOf = (page, ...outcomes) => ({ file: FILE, page, mistakes: outcomes.map((outcome) => ({ ...heading, what: 'A title.', outcome })) });
  const figures = figuresOfPages([[pageOf(1, 'found')], [pageOf(3, 'found', 'missed')]].map((pages) => ({ drawn: '', pages })));
  assert.deepEqual(Object.values(figures).map(({ totals }) => [totals.found, totals.missed]), [[1, 0], [1, 1]]);
  // What PAVE says about the pages does not change which ones they are.
  assert.equal(figuresOfPages([{ drawn: '', pages: [pageOf(3, 'missed', 'missed')] }]).pages1.commit, figures.pages2.commit);
  const lineOf = (date, ...found) => ({ date, ...Object.fromEntries(found.map((count, i) => [`pages${i + 1}`, { found: count }])) });
  const history = [lineOf('2026-12-20T00:00Z'), lineOf('2026-12-21T00:00Z', 1, 2), lineOf('2026-12-22T00:00Z', 3, 4)];
  assert.deepEqual(history.map((line) => pagesOfLine(line).length), [0, 2, 2]);
  const found = (drawn, set) => whenDrawn(history, drawn, set)?.found;
  assert.deepEqual([found('2026-12-21T00:00Z', 0), found('2026-12-21T12:00Z', 1), found('2026-12-23T00:00Z', 1)], [1, 2, 4]);
  assert.deepEqual([found('2026-12-19T00:00Z', 0), found('2026-12-20T12:00Z', 0)], [undefined, undefined]);
});

test('the next pages are the same for everybody, and none of them is there twice', () => {
  const treeOf = (words) => `Document\n  P "${'word '.repeat(words)}"`;
  const files = Array.from({ length: 30 }, (_, i) => `o/${i % 3 ? 'many' : 'few'}/${i}.pdf`);
  const trees = new Map(files.map((file, i) => [file, i === 7 ? treeOf(3) : `${treeOf(50)} ${i === 9 ? 0 : i}`]));
  const tagsOf = (file, page) => (file.endsWith('/4.pdf') ? null : `Page ${page} of 1\n\nTags\n\n${trees.get(file)}\n\nArtifacts\n\n`);
  const names = (drawn, list = files) => drawPages(list, drawn, 30, tagsOf).map(({ file }) => file);
  const first = names([]);
  assert.deepEqual(names([], [...files].reverse()), first);
  // Four of each project, without the file that cannot be read, the page with few words and the copy.
  assert.equal(first.length, 8);
  const second = names(first.map((file) => ({ file, page: 1 })));
  assert.ok(second.length > 0 && !second.some((file) => first.includes(file)));
  const all = [...first, ...second];
  assert.ok(!all.includes('o/many/4.pdf') && !all.includes('o/many/7.pdf'));
  // One of the two pages with the same tags is enough, also in another set.
  assert.deepEqual(names([{ file: 'o/few/0.pdf', page: 1 }], ['o/few/0.pdf', 'o/few/9.pdf']), []);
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
  const lineOf = (date, found, pages) => ({ date, verapdf: { found, clean: 5 }, ...(pages && { pages1: pages }) });
  const history = [lineOf('2026-12-20T00:00Z', null), lineOf('2026-12-21T00:00Z', 4, { found: 1, unplaced: 1, missed: 2 }), lineOf('2026-12-22T00:00Z', 5, { found: 2, unplaced: 1, missed: 1 })];
  const svg = chart(sets, history);
  assert.match(svg, /veraPDF: 50\.0 % of the wrong files found, 50\.0 % of the right files pass\. Real pages: 50\.0 % of the mistakes found at their place\./);
  assert.equal([...svg.matchAll(/class="line pages" d="M[\d. ]+H/g)].length, 1);
});

test('each mistake has a kind, a place and a description, and each kind names findings that exist', () => {
  const { kinds: all, sets } = readPages();
  const pages = sets.flatMap((set) => set.pages);
  const times = sets.map(({ drawn }) => drawn);
  assert.deepEqual(times, [...times].sort());
  for (const time of times) assert.match(time, /^\d{4}-\d\d-\d\dT\d\d:\d\dZ$/);
  const text = readFileSync(new URL('../docs/findings.md', import.meta.url), 'utf8');
  // The page has one part for all rules about elements in the wrong place, such as `nesting-P`.
  const exists = (id) => text.includes(id.endsWith('*') ? `### ${id.replace(/(-[A-Z]\w*)?\/?\*$/, '')}` : `\`${id}\``);
  for (const [kind, { is, findings: own, veraPDF = [] }] of Object.entries(all)) {
    assert.match(is, /\.$/, kind);
    for (const rule of veraPDF) assert.match(rule, /^7(\.\d+)+\/\d+$/, kind);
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

test('veraPDF says the same about a document in both files that have its results', () => {
  const read = (name) => JSON.parse(readFileSync(new URL(`../accuracy/${name}.json`, import.meta.url), 'utf8'));
  const [{ version, documents: rules }, { veraPDF, sources }] = [read('verapdf'), read('documents')];
  assert.equal(version, veraPDF);
  assert.deepEqual(Object.keys(rules), namesOf(sources));
  for (const { source, files } of sources) {
    for (const [path, { both, verapdf, unread }] of Object.entries(files)) {
      assert.equal(rules[nameOf(source, path)] === null, Boolean(unread), path);
      if (unread) continue;
      const clauses = new Set(rules[nameOf(source, path)].map((rule) => rule.split('/')[0]));
      const others = [...clauses].filter((clause) => ![...both, ...verapdf].includes(clause));
      // Only one clause is left out: a link has a clause of its own.
      assert.ok(others.every((clause) => clause === '7.18.1') && [...both, ...verapdf].every((clause) => clauses.has(clause)), `${path}: ${others}`);
    }
  }
});
