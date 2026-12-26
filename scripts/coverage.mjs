#!/usr/bin/env node
// Copyright 2026 Matias Miranda Noriega (NullPtrError)
// SPDX-License-Identifier: MPL-2.0

// Writes docs/coverage.md: which conditions of the Matterhorn Protocol and which criteria of WCAG
// have a finding, and which have none.
//
//   node scripts/coverage.mjs            writes the page, and a line in accuracy/coverage.jsonl if
//                                        other entries have a finding than before
//   node scripts/coverage.mjs --check    fails if one of them is old
//
// A claim in the code does not count. A condition has a finding if the report of one of the example
// files in fixtures/golden has one that names it, or that docs/coverage.json names as its example.

import { appendFileSync, readFileSync, readdirSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';
import { fileURLToPath, pathToFileURL } from 'node:url';

const root = fileURLToPath(new URL('..', import.meta.url));
const ISSUES = 'https://github.com/nullptrerror/pave-core/issues';

/** How a finding shows: a failure of the standard, or a warning that asks a person to look. */
const strongest = (a, b) => (a === 'failed' || b === 'failed' ? 'failed' : 'warning');

/**
 * The findings for each clause that `reports` name: `{ clause: { finding: 'failed' | 'warning' } }`.
 * `reports` are pairs of a name and a report. `examples` has the file and the finding for conditions
 * whose number no finding names.
 */
export function findingsByClause(reports, examples = {}) {
  const found = {};
  const add = (clause, id, status) => {
    const own = (found[clause] ??= {});
    own[id] = strongest(own[id], status);
  };
  const ids = new Map();
  for (const [name, { issues }] of reports) {
    for (const { id, status, references = [] } of issues) {
      if (status !== 'failed' && status !== 'warning') continue;
      ids.set(`${name} ${id}`, status);
      const rule = id.replace(/^nesting-\w+\/.*/, 'nesting');
      for (const reference of references) add(reference.replace(/ \(A+\)$/, ''), rule, status);
    }
  }
  for (const [condition, [name, id]] of Object.entries(examples)) {
    const status = ids.get(`${name} ${id}`);
    if (!status) throw new Error(`${name} is the example for ${condition}, but has no ${id}`);
    add(`Matterhorn ${condition}`, id, status);
  }
  return found;
}

/** Adds the findings to the entries of docs/coverage.json: `[{ group, number, by, text, findings }]`. */
export function entriesOf({ matterhorn, wcag, notes = {}, issues = {} }, found) {
  const own = (clause) => Object.entries(found[clause] ?? {}).sort(([a], [b]) => (a < b ? -1 : 1));
  const conditions = Object.entries(matterhorn).flatMap(([group, all]) =>
    Object.entries(all).map(([number, [by, text]]) => ({
      group, number, by, text, note: notes[number], issue: issues[number], findings: own(`Matterhorn ${number}`),
    })));
  const criteria = Object.entries(wcag).map(([number, [level, text]]) => ({
    group: 'WCAG', number, by: level, text, note: notes[number], issue: issues[number], findings: own(`WCAG 2.2, ${number}`),
  }));
  const known = new Set([...conditions.map((c) => `Matterhorn ${c.number}`), ...criteria.map((c) => `WCAG 2.2, ${c.number}`)]);
  // The enhanced contrast of level AAA is advice, and not part of the result.
  const unknown = Object.keys(found).filter((clause) => /^(Matterhorn|WCAG)/.test(clause) && !known.has(clause) && clause !== 'WCAG 2.2, 1.4.6');
  if (unknown.length) throw new Error(`docs/coverage.json does not have ${unknown.join(', ')}`);
  const done = [...conditions, ...criteria].filter(({ issue, findings }) => issue && findings.length);
  if (done.length) throw new Error(`${done[0].number} has a finding now. Delete its line under "issues" in docs/coverage.json`);
  return { conditions, criteria };
}

/** How many of `entries` fail a file, only ask a person to look, or have no finding. */
export function count(entries) {
  const result = { all: entries.length, failed: 0, warning: 0, none: 0 };
  for (const { findings } of entries) {
    const statuses = findings.map(([, status]) => status);
    result[statuses.length ? statuses.reduce(strongest) : 'none']++;
  }
  return result;
}

const numbersOf = (entries) => entries.filter(({ findings }) => findings.length).map(({ number }) => number);

/** The numbers with a finding after all lines of the history. */
export function withFinding(history) {
  const numbers = new Set();
  for (const { gained = [], lost = [] } of history) {
    gained.forEach((number) => numbers.add(number));
    lost.forEach((number) => numbers.delete(number));
  }
  return numbers;
}

/** The line for the history if other entries have a finding than its lines say, or nothing. */
export function changeSince(history, { conditions, criteria }, date) {
  const before = withFinding(history);
  const now = numbersOf([...conditions, ...criteria]);
  const gained = now.filter((number) => !before.has(number));
  const lost = [...before].filter((number) => !now.includes(number));
  if (!gained.length && !lost.length) return undefined;
  return { date, gained, ...(lost.length && { lost }) };
}

/** One row for each line of the history, the last one first. */
function progress(history, { conditions, criteria }) {
  const kinds = [conditions.filter(({ by }) => by === 'program'), conditions.filter(({ by }) => by === 'person'), criteria];
  const rows = history.map(({ date, gained = [], lost = [] }, i) => {
    const numbers = withFinding(history.slice(0, i + 1));
    const totals = kinds.map((entries) => entries.filter(({ number }) => numbers.has(number)).length);
    const more = i === 0 ? `the first ${gained.length}` : gained.join(', ');
    return [date, ...totals, [more, lost.length && `lost: ${lost.join(', ')}`].filter(Boolean).join('; ')];
  });
  return table(['Date', ...kinds.map((entries, i) => `${['A program', 'A person', 'WCAG'][i]}, of ${entries.length}`), 'New'], rows.reverse());
}

const link = ([id, status]) => {
  const rule = id.split('/')[0];
  const name = `[\`${id}\`](findings.md#${rule})`;
  return status === 'failed' ? name : `${name} (warning)`;
};
const table = (head, rows) => [`| ${head.join(' | ')} |`, `|${' --- |'.repeat(head.length)}`, ...rows.map((row) => `| ${row.join(' | ')} |`)];
const details = (summary, lines) => ['<details>', `<summary>${summary}</summary>`, '', ...lines, '', '</details>'];

export function pageWith({ conditions, criteria }, history = []) {
  const byProgram = conditions.filter(({ by }) => by === 'program');
  const byPerson = conditions.filter(({ by }) => by === 'person');
  const row = (name, entries) => {
    const { all, failed, warning, none } = count(entries);
    return [name, all, failed, warning, none];
  };
  const missing = (entries) => entries.filter(({ findings }) => !findings.length);
  const found = (entries) => entries.filter(({ findings }) => findings.length);
  const findingRows = (entries) => found(entries).map(({ number, text, findings }) => [number, text, findings.map(link).join(', ')]);
  const wanted = ({ text, note, issue }) => [note ? `${text}. ${note}` : text, issue && `([help wanted](${ISSUES}/${issue}))`].filter(Boolean).join(' ');
  const missingRows = (entries) => missing(entries).map((entry) => [entry.number, wanted(entry)]);
  return `${[
    '# What PAVE looks for, and what not yet',
    '',
    '<!-- Written by scripts/coverage.mjs. Change docs/coverage.json instead. -->',
    '',
    'This page goes through the two lists that tell how a PDF can fail, and says which findings PAVE has for each entry:',
    '',
    '- The [Matterhorn Protocol 1.1](https://pdfa.org/resource/the-matterhorn-protocol/) of the PDF Association has all the ways in which a file can break PDF/UA-1. For each one, it says whether a program can decide it, or only a person. The texts here are our own short form.',
    '- [WCAG 2.2](https://www.w3.org/TR/WCAG22/) has the success criteria of the levels A and AA.',
    '',
    'An entry only counts if one of the [example files](../fixtures) shows it: the file has the mistake, and the report has the finding. The tests compare these reports with every change.',
    '',
    ...table(['', 'Entries', 'Fail the file', 'Only ask a person to look', 'Nothing yet'], [
      row('PDF/UA-1, what a program can decide', byProgram),
      row('PDF/UA-1, what only a person can decide', byPerson),
      row('WCAG 2.2, A and AA', criteria),
    ]),
    '',
    'An entry with a finding is not solved. Most criteria of WCAG are about much more than one finding can notice, and what only a person can decide stays open even if PAVE has nothing to say. [Accuracy](accuracy.md) has how often the findings are right.',
    '',
    '## Progress',
    '',
    'How many entries had a finding after each change. All rows use the list of today and the findings that stand for its entries today, so an entry counts from the day on which an example file first showed one of them.',
    '',
    ...progress(history, { conditions, criteria }),
    '',
    '## Nothing yet',
    '',
    'For many of these, a program can still notice a typical case and ask a person to look. If you have an idea for one, or a PDF that shows it, [contributing](../CONTRIBUTING.md) says how to send it. "Help wanted" leads to a description of how it could be done.',
    '',
    '### What a program can decide',
    '',
    ...table(['Matterhorn', 'What is wrong with the file'], missingRows(byProgram)),
    '',
    '### What only a person can decide',
    '',
    ...table(['Matterhorn', 'What is wrong with the file'], missingRows(byPerson)),
    '',
    '### Criteria of WCAG',
    '',
    ...table(['WCAG', 'Criterion', 'Level'], missing(criteria).map((entry) => [entry.number, wanted(entry), entry.by])),
    '',
    '## With a finding',
    '',
    ...details('PDF/UA-1, what a program can decide', table(['Matterhorn', 'What is wrong with the file', 'Findings'], findingRows(byProgram))),
    '',
    ...details('PDF/UA-1, what only a person can decide', table(['Matterhorn', 'What is wrong with the file', 'Findings'], findingRows(byPerson))),
    '',
    ...details('WCAG 2.2, A and AA', table(['WCAG', 'Criterion', 'Findings'], findingRows(criteria))),
  ].join('\n')}\n`;
}

if (process.argv[1] && import.meta.url === pathToFileURL(process.argv[1]).href) {
  const golden = join(root, 'fixtures/golden');
  const page = join(root, 'docs/coverage.md');
  const data = JSON.parse(readFileSync(join(root, 'docs/coverage.json'), 'utf8'));
  const reports = readdirSync(golden).sort().map((name) => [name.replace(/\.json$/, ''), JSON.parse(readFileSync(join(golden, name), 'utf8'))]);
  const entries = entriesOf(data, findingsByClause(reports, data.examples));
  const historyFile = join(root, 'accuracy/coverage.jsonl');
  const history = readFileSync(historyFile, 'utf8').split('\n').filter(Boolean).map((line) => JSON.parse(line));
  const change = changeSince(history, entries, new Date().toISOString().slice(0, 10));
  if (process.argv[2] === '--check') {
    if (change || readFileSync(page, 'utf8').replaceAll('\r\n', '\n') !== pageWith(entries, history)) {
      console.error('docs/coverage.md is old. Run: node scripts/coverage.mjs');
      process.exit(1);
    }
  } else {
    if (change) {
      history.push(change);
      appendFileSync(historyFile, `${JSON.stringify(change)}\n`);
    }
    writeFileSync(page, pageWith(entries, history));
    const { all, none } = count(entries.conditions.filter(({ by }) => by === 'program'));
    console.log(`docs/coverage.md has findings for ${all - none} of ${all} conditions that a program can decide.`);
  }
}
