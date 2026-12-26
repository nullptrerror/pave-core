// Copyright 2026 Matias Miranda Noriega (NullPtrError)
// SPDX-License-Identifier: MPL-2.0

import assert from 'node:assert/strict';
import { test } from 'node:test';
import { commonFindings, findingsOf, general, pageOf, rulesByTopic } from './findings.mjs';

const issue = (id, status = 'failed', standards = ['pdfua']) => ({ id, status, standards, caption: `About ${id}`, references: [`Clause of ${id.split('/')[0]}`] });
const reports = [
  { name: 'a-many', issues: [issue('figure-alt/missing'), issue('title/missing'), issue('nesting-H1/block-context', 'warning', ['quality'])] },
  { name: 'b-one', issues: [issue('figure-alt/missing', 'failed', ['wcag'])] },
  { name: 'c-one', issues: [issue('figure-alt/missing')] },
  { name: 'd-stopped', issues: [issue('title/missing', 'not-checked', ['wcag'])] },
];
const why = { 'figure-alt': ['No text', 'Nobody hears it.'], title: ['No title', 'Nobody knows it.'], nesting: ['Wrong place', 'It is lost.'] };
const fixes = { Pictures: { 'figure-alt': 'Describe it.' }, Rest: { 'title/missing': 'Write one.', 'nesting/unusual': 'Move it.' } };

test('a finding has all its results, and the example file with the fewest other findings', () => {
  const found = findingsOf(reports);
  assert.deepEqual(found.get('figure-alt/missing'), {
    caption: 'About figure-alt/missing', statuses: ['failed'], standards: ['pdfua', 'wcag'], references: ['Clause of figure-alt'], example: 'b-one',
  });
  // A file that stopped the check is no example of the mistake.
  const title = found.get('title/missing');
  assert.deepEqual([title.statuses, title.example], [['failed', 'not-checked'], 'a-many']);
  assert.ok(found.has(general('nesting-H1/block-context')));
});

test('each rule is in its topic with a fix for each finding, and nothing is left over', () => {
  const others = [['title/rare', 'failed', ['pdfua'], 'A rare one']];
  const topics = { ...fixes, Rest: { 'title/missing': 'Write one.', 'title/rare': 'Correct it.', nesting: 'Move it.' } };
  const data = rulesByTopic(findingsOf(reports, others), topics, why);
  assert.deepEqual(data.map(({ topic, rules }) => [topic, rules.map(({ rule }) => rule)]), [['Pictures', ['figure-alt']], ['Rest', ['title', 'nesting']]]);
  assert.deepEqual(data[1].rules[0].findings.map(({ id, fix, example }) => [id, fix, example]), [['title/missing', 'Write one.', 'a-many'], ['title/rare', 'Correct it.', undefined]]);
  const page = pageOf(data);
  assert.match(page, /### figure-alt\n\n\*\*No text\.\*\* Nobody hears it\.\n\n- `figure-alt\/missing` fails PDF\/UA and WCAG: About figure-alt\/missing\.\n\n\*\*Fix:\*\* Describe it\.\n\nClauses: Clause of figure-alt\n/);
  assert.match(page, /- `title\/rare` fails PDF\/UA: A rare one\.\n  \*\*Fix:\*\* Correct it\.\n/);
  const left = (own, about = why) => () => rulesByTopic(findingsOf(reports, others), own, about);
  assert.throws(left({ Pictures: fixes.Pictures }), /No fix .*: nesting, title/);
  assert.throws(left({ ...topics, More: { other: 'x' } }), /has other, which is no rule/);
  assert.throws(left({ ...topics, Rest: { ...topics.Rest, title: 'x' } }), /No finding uses these fixes: title/);
  assert.throws(left(topics, { ...why, title: undefined }), /title needs a title and a reason/);
  assert.throws(left(topics, { ...why, other: ['a', 'b'] }), /has other, which is no rule/);
});

test('a document counts once for each finding, and not if the check only stopped', () => {
  const twice = [{ issues: [issue('nesting-H1/block-context', 'warning'), issue('nesting-P/inline-context', 'warning')] }, ...reports, { issues: null }];
  assert.deepEqual(commonFindings(twice.map(({ issues }) => issues)), {
    documents: 6, findings: { 'figure-alt/missing': 3, [general('nesting-H1/block-context')]: 2, 'title/missing': 1 },
  });
});
