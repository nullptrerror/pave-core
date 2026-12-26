// Copyright 2026 Matias Miranda Noriega (NullPtrError)
// SPDX-License-Identifier: MPL-2.0

// node --test scripts/accuracy.test.mjs

import assert from 'node:assert/strict';
import { test } from 'node:test';
import { addToHistory, citesClause, difference, judgeTechnique, judgeVeraPdf, totalsOf, withCommits } from './accuracy.mjs';
import { issuesOf, isAboutMore } from './accuracy-verapdf.mjs';
import { clausesOfVeraPdf, compareClauses, patternOf, referenceOf, totalsOfDocuments } from './accuracy-documents.mjs';
import { daysFor, replacePart } from './accuracy-page.mjs';

const finding = (id, status, references = [], standards = ['pdfua']) => ({ id, status, references, standards });
const WRONG = 'PDF_UA-1/7.2 Text/7.2-t03-fail-a.pdf';
const RIGHT = 'PDF_UA-1/7.2 Text/7.2-t03-pass-a.pdf';

test('a wrong file is only found by a finding with its clause', () => {
  const about = finding('nesting-P/not-allowed', 'failed', ['ISO 14289-1:2014, 7.2']);
  const other = finding('table-shape/irregular-row', 'failed', ['ISO 14289-1:2014, 7.5']);
  assert.deepEqual(judgeVeraPdf(WRONG, [other, about]), ['found', 'nesting-P/not-allowed']);
  assert.deepEqual(judgeVeraPdf(WRONG, [other]), ['other', 'table-shape/irregular-row']);
  assert.deepEqual(judgeVeraPdf(WRONG, []), ['missed']);
});

test('a finding that no part of PDF/UA asks for does not count', () => {
  const advice = finding('nesting-P/unusual', 'warning', ['ISO 14289-1:2014, 7.2'], ['quality']);
  const passed = finding('nesting-P/not-allowed', 'passed', ['ISO 14289-1:2014, 7.2']);
  assert.deepEqual(judgeVeraPdf(WRONG, [advice, passed]), ['missed']);
});

test('a right file fails with a failure, but not with a warning', () => {
  assert.deepEqual(judgeVeraPdf(RIGHT, [finding('table-shape/irregular-row', 'warning')]), ['clean']);
  assert.deepEqual(judgeVeraPdf(RIGHT, [finding('b/b', 'failed'), finding('a/a', 'failed')]), ['alarm', 'a/a', 'b/b']);
});

test('a clause is not mistaken for one that starts like it, or for that of the other part', () => {
  assert.ok(citesClause(['ISO 14289-1:2014, 7.18.1'], '1', '7.18.1'));
  assert.ok(!citesClause(['ISO 14289-1:2014, 7.18.1'], '1', '7.18'));
  assert.ok(!citesClause(['ISO 14289-1:2014, 7.2'], '1', '7.21'));
  assert.ok(!citesClause(['ISO 14289-2:2024, 8.4'], '1', '8.4'));
  assert.ok(!citesClause(undefined, '1', '7.2'));
});

test('clause 5 says which part a file belongs to, so it counts in either', () => {
  assert.ok(citesClause(['ISO 14289-1:2014, 5'], '2', '5'));
  assert.ok(citesClause(['ISO 14289-2:2024, 5'], '1', '5'));
});

test('a clause that only sends to another one is met by that one', () => {
  assert.ok(citesClause(['ISO 14289-1:2014, 7.11'], '1', '7.18.7'));
  assert.ok(!citesClause(['ISO 14289-1:2014, 7.18.7'], '1', '7.11'));
  assert.ok(!citesClause(['ISO 14289-2:2024, 7.11'], '2', '7.18.7'));
});

test('a file that could not be scanned is never a success', () => {
  assert.deepEqual(judgeVeraPdf(WRONG, null), ['missed', 'not scanned']);
  assert.deepEqual(judgeVeraPdf(RIGHT, null), ['alarm', 'not scanned']);
  assert.deepEqual(judgeTechnique('x/UA1_Tpdf-H_01.pdf', null, {}), ['alarm', 'not scanned']);
});

test('a technique is found by the rules that are about it', () => {
  const expected = { H_F08: { wrong: '', rules: ['heading-levels'] }, H_F05: { skip: 'No mistake in it' } };
  const name = 'headings/UA1_Tpdf-H_F08.pdf';
  const levels = finding('heading-levels/skipped', 'failed');
  assert.deepEqual(judgeTechnique(name, [levels], expected), ['found', 'heading-levels/skipped']);
  assert.deepEqual(judgeTechnique(name, [finding('a/a', 'failed')], expected), ['other', 'a/a']);
  assert.equal(judgeTechnique('headings/UA1_Tpdf-H_F05.pdf', [levels], expected), null);
  assert.throws(() => judgeTechnique('headings/UA1_Tpdf-H_F09.pdf', [], expected), /H_F09/);
});

test('a result says whether a finding is a failure, a warning or advice', () => {
  const clause = ['ISO 14289-1:2014, 7.2'];
  const warning = finding('list-numbering/other-bullet', 'warning', clause);
  const failure = finding('nesting-P/not-allowed', 'failed', clause);
  assert.deepEqual(judgeVeraPdf(WRONG, [warning, failure]), ['found', 'list-numbering/other-bullet (warning)', 'nesting-P/not-allowed']);
  const expected = { L_F05: { wrong: '', rules: ['list-body'] } };
  const advice = finding('list-body/not-one', 'failed', [], ['quality']);
  assert.deepEqual(judgeTechnique('list/UA1_Tpdf-L_F05.pdf', [advice], expected), ['found', 'list-body/not-one (advice)']);
});

test('the totals have each file once, and how many are found by a failure', () => {
  const files = { a: ['found', 'x/x (advice)', 'y/y'], b: ['other', 'x/x'], c: ['missed'], d: ['clean'], e: ['alarm', 'x/x'], f: ['clean'], g: ['found', 'x/x (warning)'] };
  assert.deepEqual(totalsOf(files), { found: 2, byFailure: 1, other: 1, missed: 1, clean: 2, alarm: 1 });
});

test('the difference has what got better and what got worse', () => {
  const set = (files) => ({ files });
  const before = { s: set({ a: ['missed'], b: ['clean'], c: ['other', 'x/x'], d: ['found', 'x/x'] }) };
  const after = { s: set({ a: ['found', 'y/y'], b: ['alarm', 'z/z'], c: ['other', 'x/x'], d: ['found', 'w/w'] }) };
  assert.deepEqual(difference(before, after), {
    better: [['s', 'a', 'missed', 'found', 'y/y']],
    worse: [['s', 'b', 'clean', 'alarm', 'z/z']],
  });
});

test('the history gets a line only if a figure changed', () => {
  const totals = { found: 1, byFailure: 1, other: 0, missed: 1, clean: 1, alarm: 0 };
  const first = addToHistory([], { s: { commit: 'abcdef0123', totals } }, '2026-12-25');
  assert.deepEqual(first, [{ date: '2026-12-25', s: { set: 'abcdef0', ...totals } }]);
  assert.deepEqual(addToHistory(first, { s: { commit: 'abcdef0123', totals } }, '2026-12-26'), first);
  const better = { ...totals, found: 2, missed: 0 };
  assert.equal(addToHistory(first, { s: { commit: 'abcdef0123', totals: better } }, '2026-12-26').length, 2);
});

test('a generated part is replaced, and the text around it stays', () => {
  const page = 'a\n<!-- BEGIN x -->\nold\n<!-- END x -->\nb';
  const once = replacePart(page, 'x', 'new');
  assert.equal(once, 'a\n<!-- BEGIN x -->\n\nnew\n\n<!-- END x -->\nb');
  assert.equal(replacePart(once, 'x', 'new'), once);
  assert.throws(() => replacePart(page, 'y', 'new'), /"y"/);
});

test('the time axis has at most five days, for four days and for ten years', () => {
  const start = Date.parse('2026-12-20T17:55Z');
  for (const days of [1, 4, 30, 400, 3650]) {
    const ticks = daysFor(start, start + days * 86_400_000);
    assert.ok(ticks.length >= 2 && ticks.length <= 5, `${days} days have ${ticks.length}`);
  }
});

test('the results of veraPDF are counted like those of PAVE', () => {
  const rule = (clause, testNumber, specification = 'ISO 14289-1:2014') => ({ specification, clause, testNumber });
  const issues = issuesOf({ compliant: false, details: { ruleSummaries: [rule('7.2', 3), rule('5', 1)] } });
  assert.deepEqual(judgeVeraPdf(WRONG, issues), ['found', '7.2/3']);
  assert.deepEqual(judgeVeraPdf(RIGHT, issuesOf({ compliant: true, details: { ruleSummaries: [] } })), ['clean']);
  const expected = isAboutMore({ G2_F02: { wrong: '', rules: [] }, H_F05: { skip: 'x' } });
  const technique = (clauses) => judgeTechnique('x/UA1_Tpdf-G2_F02.pdf', issuesOf({ details: { ruleSummaries: clauses } }), expected);
  assert.deepEqual(technique([rule('5', 1)]), ['other', '5/1']);
  assert.deepEqual(technique([rule('5', 1), rule('7.21.7', 1)]), ['found', '7.21.7/1']);
});

test('a line of the history keeps its commit, or gets it once there is one', () => {
  const lines = [{ date: 'a', commit: '1111111', what: 'x' }, { date: 'b', what: 'y' }, { date: 'c' }];
  const commits = { '"date":"a"': '9999999', '"date":"b"': '2222222' };
  assert.deepEqual(withCommits(lines, (text) => commits[text]), [lines[0], { date: 'b', commit: '2222222', what: 'y' }, lines[2]]);
});

test('a real document is compared by the clauses that fail', () => {
  const issues = [
    finding('font-embedding/not-embedded', 'failed', ['ISO 14289-1:2014, 7.21.4.1', 'Matterhorn 31-009']),
    finding('list-numbering/missing', 'failed', ['ISO 14289-1:2014, 7.6']),
    finding('table-shape/irregular-row', 'warning', ['ISO 14289-1:2014, 7.5']),
    finding('text-contrast/below-aa', 'failed', ['WCAG 2.2, 1.4.3 (AA)'], ['wcag']),
  ];
  assert.deepEqual(compareClauses(['7.21.4.1', '7.5'], issues), {
    both: ['7.21.4.1'],
    verapdf: ['7.5'],
    pave: ['7.6 list-numbering/missing'],
  });
});

test('a real document that PAVE cannot scan has nothing in common', () => {
  assert.deepEqual(compareClauses(['5', '7.1'], null), { both: [], verapdf: ['5', '7.1'], pave: ['not scanned'] });
});

test('a real document that veraPDF cannot read is not compared, and stays so', () => {
  const file = compareClauses(null, [finding('a/b', 'failed', ['ISO 14289-1:2014, 7.1'])]);
  assert.deepEqual(file, { both: [], verapdf: [], pave: [], unread: true });
  assert.deepEqual(compareClauses(referenceOf(file), []), file);
});

test('clauses are in the order of the standard', () => {
  const issues = ['7.18.1', '7.2', '5'].map((clause) => finding(`x-${clause}/y`, 'failed', [`ISO 14289-1:2014, ${clause}`]));
  assert.deepEqual(compareClauses([], issues).pave, ['5 x-5/y', '7.2 x-7.2/y', '7.18.1 x-7.18.1/y']);
});

test('what veraPDF says about a document stays when PAVE is measured again', () => {
  const file = compareClauses(['5', '7.1', '7.2'], [finding('a/b', 'failed', ['ISO 14289-1:2014, 7.1'])]);
  assert.deepEqual(referenceOf(file), ['5', '7.1', '7.2']);
  assert.deepEqual(referenceOf(compareClauses(referenceOf(file), [])), ['5', '7.1', '7.2']);
});

test('documents are counted by clauses, and by those without a difference', () => {
  const files = {
    a: { both: ['5', '7.1'], verapdf: [], pave: [] },
    b: { both: ['7.1'], verapdf: ['7.2'], pave: ['7.6 a/b', '7.9 c/d'] },
    c: { both: [], verapdf: [], pave: [], unread: true },
  };
  assert.deepEqual(totalsOfDocuments([{ files }]), { files: 2, unread: 1, same: 1, both: 3, verapdf: 1, pave: 2 });
});

test('veraPDF names 7.18.1 for links too, which have a clause of their own', () => {
  const summary = (clause, testNumber, kinds, failedChecks = kinds.length) => ({
    clause, testNumber, failedChecks, checks: kinds.map((kind) => ({ errorMessage: `${kind} annotation whose hidden flag is not set has neither Contents key nor an Alt entry` })),
  });
  const of = (...ruleSummaries) => clausesOfVeraPdf({ details: { ruleSummaries } });
  assert.deepEqual(of(summary('7.18.1', 2, ['Link', 'Link']), summary('7.18.5', 2, ['Link'])), ['7.18.5']);
  assert.deepEqual(of(summary('7.18.1', 2, ['Link', 'Stamp'])), ['7.18.1']);
  // Not all are shown, so nobody knows what the others are.
  assert.deepEqual(of(summary('7.18.1', 2, ['Link'], 2)), ['7.18.1']);
  assert.deepEqual(of(summary('7.18.1', 3, ['Link'])), ['7.18.1']);
});

test('paths are taken literally when files are chosen', () => {
  assert.equal(patternOf('test/a [1]*.pdf'), '/test/a \\[1\\]\\*.pdf');
  assert.equal(patternOf('a?b\\c.pdf'), '/a\\?b\\\\c.pdf');
});
