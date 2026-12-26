// Copyright 2026 Matias Miranda Noriega (NullPtrError)
// SPDX-License-Identifier: MPL-2.0

import { test } from 'node:test';
import assert from 'node:assert/strict';
import { changesOf, describe } from './changed-reports.mjs';

const issue = (id, contexts, status = 'failed') => ({ id, status, caption: `About ${id}`, occurrenceCount: contexts.length, occurrences: contexts.map((context) => ({ context })) });
const report = (status, ...issues) => ({ results: { pdfua: { status }, wcag: { status: 'passed' } }, issues });

test('a change names the result and the findings that are new or gone', () => {
  const lines = changesOf(report('passed', issue('a/b', ['x'], 'warning')), report('failed', issue('c/d', ['y', 'z'])));
  assert.deepEqual(lines, [
    'pdfua: passed → failed',
    'gone: warning `a/b`: About a/b; x',
    'new: failed `c/d`: About c/d; y; 2 times',
  ]);
});

test('a change that no finding shows is not left out', () => {
  assert.deepEqual(changesOf(report('passed'), report('passed')), []);
  assert.deepEqual(changesOf(report('passed'), { ...report('passed'), document: { pages: 2 } }), ['other fields of the report']);
});

test('a new document without findings says so', () => {
  assert.deepEqual(changesOf(undefined, report('passed')), ['no findings']);
});

test('new and deleted test documents are named', () => {
  const text = describe([['one', undefined, report('failed', issue('a/b', ['x']))], ['two', report('passed'), undefined], ['three', report('passed'), report('passed')]]);
  assert.match(text, /change: 2\n/);
  assert.match(text, /\*\*one \(new\)\*\*\n\n- new: failed `a\/b`/);
  assert.match(text, /\*\*two \(deleted\)\*\*/);
  assert.doesNotMatch(text, /three/);
});

test('without a change it says so', () => {
  assert.match(describe([]), /same as before/);
});
