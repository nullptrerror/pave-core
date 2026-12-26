// Copyright 2026 Matias Miranda Noriega (NullPtrError)
// SPDX-License-Identifier: MPL-2.0

import assert from 'node:assert/strict';
import { test } from 'node:test';

import { changeSince, count, entriesOf, findingsByClause, pageWith } from './coverage.mjs';

const report = (...issues) => ({ issues: issues.map(([id, status, ...references]) => ({ id, status, references })) });

test('a clause has the findings that name it, and a failure counts more than a warning', () => {
  const found = findingsByClause([
    ['one', report(['list-body/not-one', 'warning', 'Matterhorn 09-005'], ['nesting-LI/not-allowed', 'failed', 'Matterhorn 09-005', 'WCAG 2.2, 1.3.1 (A)'])],
    ['two', report(['list-body/not-one', 'failed', 'Matterhorn 09-005'], ['nesting-LI/at-root', 'warning', 'Matterhorn 09-005'])],
  ]);
  assert.deepEqual(found, {
    'Matterhorn 09-005': { 'list-body/not-one': 'failed', nesting: 'failed' },
    'WCAG 2.2, 1.3.1': { nesting: 'failed' },
  });
});

test('what could not be checked is no finding', () => {
  assert.deepEqual(findingsByClause([['one', report(['text-contrast/not-checked', 'not-checked', 'WCAG 2.2, 1.4.3 (AA)'])]]), {});
});

test('an example counts only if its report has the finding', () => {
  const reports = [['formula', report(['unicode-mapping/unmapped', 'failed', 'Matterhorn 10-001'])]];
  const found = findingsByClause(reports, { '17-003': ['formula', 'unicode-mapping/unmapped'] });
  assert.deepEqual(found['Matterhorn 17-003'], { 'unicode-mapping/unmapped': 'failed' });
  assert.throws(() => findingsByClause(reports, { '17-003': ['formula', 'formula-alt/missing'] }), /has no formula-alt\/missing/);
  assert.throws(() => findingsByClause(reports, { '17-003': ['other', 'unicode-mapping/unmapped'] }), /other is the example/);
});

const lists = {
  matterhorn: {
    '09 Fitting tags': { '09-001': ['person', 'Wrong order'], '09-003': ['person', 'Wrong type'], '09-005': ['program', 'Wrong list'] },
  },
  wcag: { '1.3.1': ['A', 'Info and Relationships'], '1.3.3': ['A', 'Sensory Characteristics'] },
  notes: { '09-003': 'Nobody has tried.' },
  issues: { '09-003': 12 },
};
const found = {
  'Matterhorn 09-001': { 'reading-order/upwards': 'warning' },
  'Matterhorn 09-005': { nesting: 'failed', 'list-body/not-one': 'warning' },
  'WCAG 2.2, 1.3.1': { nesting: 'failed' },
};

test('entries are counted by their strongest finding', () => {
  const { conditions, criteria } = entriesOf(lists, found);
  assert.deepEqual(count(conditions), { all: 3, failed: 1, warning: 1, none: 1 });
  assert.deepEqual(count(criteria), { all: 2, failed: 1, warning: 0, none: 1 });
});

test('a number that the lists do not have is an error, but level AAA is not part of them', () => {
  assert.throws(() => entriesOf(lists, { 'Matterhorn 99-001': { nesting: 'failed' } }), /does not have Matterhorn 99-001/);
  assert.equal(entriesOf(lists, { 'WCAG 2.2, 1.4.6': { 'text-contrast/enhanced': 'warning' } }).criteria.length, 2);
});

test('an entry with a finding no longer asks for help', () => {
  assert.throws(() => entriesOf(lists, { 'Matterhorn 09-003': { 'blank-element/whitespace': 'warning' } }), /09-003 has a finding now/);
});

test('the history gets a line when entries gain or lose their finding', () => {
  const entries = entriesOf(lists, found);
  const first = changeSince([], entries, '2026-01-01');
  assert.deepEqual(first, { date: '2026-01-01', gained: ['09-001', '09-005', '1.3.1'] });
  assert.equal(changeSince([first], entries, '2026-01-02'), undefined);
  const fewer = entriesOf({ ...lists, issues: {} }, { 'Matterhorn 09-003': { 'blank-element/whitespace': 'warning' }, 'WCAG 2.2, 1.3.1': found['WCAG 2.2, 1.3.1'] });
  const second = changeSince([first], fewer, '2026-01-02');
  assert.deepEqual(second, { date: '2026-01-02', gained: ['09-003'], lost: ['09-001', '09-005'] });
  const rows = pageWith(fewer, [first, second]).split('\n').filter((line) => line.startsWith('| 2026-'));
  assert.deepEqual(rows, ['| 2026-01-02 | 0 | 1 | 1 | 09-003; lost: 09-001, 09-005 |', '| 2026-01-01 | 1 | 1 | 1 | the first 3 |']);
});

test('the page has each entry once: with its findings, or among those without', () => {
  const page = pageWith(entriesOf(lists, found));
  const rows = (number) => page.split('\n').filter((line) => line.startsWith(`| ${number} |`));
  assert.deepEqual(rows('09-001'), ['| 09-001 | Wrong order | [`reading-order/upwards`](findings.md#reading-order) (warning) |']);
  assert.deepEqual(rows('09-003'), ['| 09-003 | Wrong type. Nobody has tried. ([help wanted](https://github.com/nullptrerror/pave-core/issues/12)) |']);
  assert.deepEqual(rows('09-005'), ['| 09-005 | Wrong list | [`list-body/not-one`](findings.md#list-body) (warning), [`nesting`](findings.md#nesting) |']);
  assert.deepEqual(rows('1.3.3'), ['| 1.3.3 | Sensory Characteristics | A |']);
});
