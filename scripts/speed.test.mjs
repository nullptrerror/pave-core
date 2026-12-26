// Copyright 2026 Matias Miranda Noriega (NullPtrError)
// SPDX-License-Identifier: MPL-2.0

import assert from 'node:assert/strict';
import { test } from 'node:test';

import { byVersion, measured, median, pageWith, spread, takeTurns, written } from './speed.mjs';

test('the last line has the times and the memory', () => {
  const text = 'Failed to read x.pdf\nCommand exited with non-zero status 1\n1.50 1.25 0.50 20480\n';
  assert.deepEqual(measured(text), { time: 1.5, processor: 1.75, memory: 20 });
  assert.throws(() => measured('no such program\n'), /no such program/);
});

test('the median is in the middle', () => {
  assert.equal(median([10, 2, 9]), 9);
  assert.equal(median([1, 10, 2, 4]), 3);
});

test('the documents of a smaller test are of all sizes', () => {
  const sizes = Array.from({ length: 100 }, (_, i) => 100 - i);
  assert.deepEqual(spread(sizes, 4, (size) => size), [1, 34, 67, 100]);
  assert.deepEqual(spread([3, 1], 4, (size) => size), [1, 3]);
});

test('versions are in the order of their numbers, and main is the last one', () => {
  assert.deepEqual(['main', '0.10.0', '0.2.1', '0.2.0'].sort(byVersion), ['0.2.0', '0.2.1', '0.10.0', 'main']);
});

test('programs take turns, and the first turn does not count', () => {
  const order = [];
  const run = (program) => ({ time: order.push(program), processor: 0, memory: 0 });
  const [a, b] = takeTurns(['a', 'b'], 2, run);
  assert.equal(order.join(''), 'abbaab');
  assert.deepEqual([a.time, b.time], [[4, 5], [3, 6]]);
});

const values = (time) => ({ time, processor: time, memory: time.map((seconds) => 100 * seconds) });
const results = {
  date: '2026-01-02',
  computer: { processor: 'Some processor', processors: 4 },
  runs: 3,
  documents: { all: 12, scanned: 10, megabytes: 30 },
  versions: [
    { version: '0.1.0', date: '2026-01-01', read: 10, ...values([2, 1.5, 4]) },
    { version: 'main', date: '2026-01-02', commit: 'abc1234', read: 12, ...values([1, 1, 1]) },
  ],
  comparison: {
    pave: '0.1.0',
    verapdf: '1.0',
    processes: { processes: 4, results: 9, time: 300 },
    scenarios: [{ task: 'single', processors: 1, documents: 4, pave: values([1, 2, 3]), verapdf: values([110, 120, 130]) }],
  },
};

test('the page is written from the file with the results', () => {
  const lines = pageWith(JSON.parse(written(results))).split('\n');
  const rows = lines.filter((line) => line.startsWith('| ') && !line.includes('---'));
  assert.deepEqual(rows, [
    '| Version | Date | Seconds | Seconds of the processors | Most memory | Documents it can read |',
    '| main (abc1234) | 2026-01-02 | 1.0 (1.0 to 1.0) | 1.0 (1.0 to 1.0) | 100 MB | 12 of 12 |',
    '| 0.1.0 | 2026-01-01 | 2.0 (1.5 to 4.0) | 2.0 (1.5 to 4.0) | 200 MB | 10 of 12 |',
    '|  | PAVE, seconds | veraPDF, seconds | PAVE, most memory | veraPDF, most memory |',
    '| One start for each of 4 documents, 1 processor | 2.0 (1.0 to 3.0) | 120 (110 to 130) | 200 MB | 12,000 MB |',
  ]);
  assert.ok(lines.some((line) => line.includes('2 of them are left out for all')));
});

test('the page says whether veraPDF could use several processes', () => {
  const about = (processes, scenarios = []) => {
    const { comparison } = results;
    const changed = { ...comparison, processes, scenarios: [...comparison.scenarios, ...scenarios] };
    const page = pageWith(JSON.parse(written({ ...results, comparison: changed })));
    return page.split('\n').filter((line) => line.includes('processes'));
  };
  const processes = { processes: 4, results: 9, time: 300 };
  const [stopped] = about(processes);
  assert.match(stopped, /With 4 of them, it had 9 of 10 results after 300 seconds and was stopped/);
  assert.match(about({ ...processes, time: 20 })[0], /9 of 10 results when it ended/);
  const row = { task: 'processes', processors: 4, documents: 10, pave: values([1]), verapdf: values([5]) };
  const works = about({ ...processes, results: 10, time: 5 }, [row]);
  assert.match(works[0], /^\| One start for 10 documents, 4 processors, veraPDF with 4 processes \| .* 500 MB in one of them \|$/);
  assert.match(works[1], /only uses several processes if it is told to/);
});
