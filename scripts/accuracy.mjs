#!/usr/bin/env node
// Copyright 2026 Matias Miranda Noriega (NullPtrError)
// SPDX-License-Identifier: MPL-2.0

// Compares reports with what others say about public test files (docs/accuracy.md).
//
//   node scripts/accuracy.mjs --pave <program> [--verapdf <folder>] [--techniques <folder>]
//                             [--files]
//
// --verapdf      a copy of https://github.com/veraPDF/veraPDF-corpus
// --techniques   a copy of https://github.com/pdf-association/techniques-for-accessible-pdf
// --files        also lists the files that differ

import { execFileSync } from 'node:child_process';
import { readFileSync, readdirSync } from 'node:fs';
import { basename, join } from 'node:path';
import { fileURLToPath } from 'node:url';

function filesIn(folder) {
  const names = readdirSync(folder, { recursive: true }).map((name) => name.replaceAll('\\', '/'));
  return names.filter((name) => name.endsWith('.pdf')).sort();
}

const scan = (pave, path) =>
  JSON.parse(execFileSync(pave, [path, '--minify'], { encoding: 'utf8', maxBuffer: 1 << 30 }));

const ruleOf = (id) => id.split('/')[0];
const percent = (part, all) => (all ? `${((100 * part) / all).toFixed(1)} %` : '');

function table(columns, rows) {
  const line = (cells) => `| ${cells.join(' | ')} |`;
  return [line(columns), line(columns.map(() => '---')), ...rows.map(line)].join('\n');
}

/**
 * The names of these files say which clause they are about, and whether they conform:
 * PDF_UA-1/7.1 General/7.1-t05-fail-d.pdf
 */
function verapdf(pave, folder, showFiles) {
  const clauses = new Map();
  const rules = new Map();
  const listed = [];
  const empty = () => ({ fail: 0, failed: 0, warned: 0, pass: 0, clean: 0 });
  const totals = empty();
  for (const name of filesIn(folder)) {
    const match = /(?:^|\/)PDF_UA-([12])\/.*?([\d.]+)-t\d+-(pass|fail)-[^/]*\.pdf$/.exec(name);
    if (!match) continue;
    const [, part, clause, verdict] = match;
    const issues = scan(pave, join(folder, name)).issues.filter((i) => i.standards.includes('pdfua'));
    const failed = issues.filter((issue) => issue.status === 'failed');
    const warned = issues.filter((issue) => issue.status === 'warning');
    const key = `PDF/UA-${part}, ${clause}`;
    if (!clauses.has(key)) clauses.set(key, empty());
    const count = (what) => [clauses.get(key), totals].forEach((sum) => { sum[what] += 1; });
    count(verdict);
    if (verdict === 'fail') {
      if (failed.length) count('failed');
      else if (warned.length) count('warned');
      else listed.push([name, 'Not noticed', '']);
    } else if (failed.length) {
      listed.push([name, 'False alarm', failed.map((issue) => issue.id).join(', ')]);
    } else {
      count('clean');
    }
    for (const rule of new Set(failed.map((issue) => ruleOf(issue.id)))) {
      if (!rules.has(rule)) rules.set(rule, { fail: 0, pass: 0 });
      rules.get(rule)[verdict] += 1;
    }
  }
  const row = (name, c) => [name, c.fail, c.failed, c.warned, c.pass, c.clean];
  const inOrder = [...clauses].sort(([a], [b]) => a.localeCompare(b, 'en', { numeric: true }));
  console.log('## veraPDF corpus\n');
  console.log(
    table(
      ['Clause', 'Wrong files', 'Fail', 'Have a warning', 'Right files', 'Do not fail'],
      [...inOrder.map(([name, counts]) => row(name, counts)), row('**All**', totals)],
    ),
  );
  const { fail, failed, warned, pass, clean } = totals;
  console.log(`\n${failed + warned} of ${fail} wrong files are noticed (${percent(failed + warned, fail)}).`);
  console.log(`${clean} of ${pass} right files do not fail (${percent(clean, pass)}).\n`);
  const byName = [...rules].sort(([a], [b]) => a.localeCompare(b));
  console.log(
    table(
      ['Rule', 'Wrong files that it fails', 'Right files that it fails'],
      byName.map(([rule, files]) => [`\`${rule}\``, files.fail, files.pass]),
    ),
  );
  if (showFiles && listed.length) {
    console.log(`\n${table(['File', 'Difference', 'Findings'], listed)}`);
  }
}

/**
 * The names of these files say what they show, and those of wrong ones have an F:
 * UA1_Tpdf-G4_F01.pdf. techniques.json says what is wrong and which rules are about it.
 */
function techniques(pave, folder, showFiles) {
  const path = fileURLToPath(new URL('../accuracy/techniques.json', import.meta.url));
  const expected = JSON.parse(readFileSync(path, 'utf8'));
  const rows = [];
  const listed = [];
  const alarms = new Map();
  const totals = { right: 0, clean: 0, wrong: 0, found: 0 };
  for (const name of filesIn(folder)) {
    const id = /UA1_Tpdf-([A-Z]\d?_F?\d+)\.pdf$/.exec(basename(name))?.[1];
    if (!id) continue;
    const { issues } = scan(pave, join(folder, name));
    const counted = issues.filter((issue) => issue.status !== 'passed');
    const about = expected[id];
    if (/_F\d+$/.test(id)) {
      if (!about) throw new Error(`accuracy/techniques.json has nothing about ${id}`);
      if (about.skip) {
        rows.push([id, about.skip, 'Not counted']);
        continue;
      }
      const found = counted.filter((issue) => about.rules.includes(ruleOf(issue.id)));
      totals.wrong += 1;
      if (found.length) totals.found += 1;
      rows.push([id, about.wrong, found.map((i) => `\`${i.id}\` (${i.status})`).join(', ') || (about.rules.length ? 'Not noticed' : 'No rule for this')]);
      if (!found.length) listed.push([name, 'Not noticed', counted.map((i) => i.id).join(', ')]);
    } else {
      totals.right += 1;
      // The findings about the quality are advice, and no standard asks for them.
      const failed = counted.filter(
        (issue) => issue.status === 'failed' && issue.standards.some((s) => s !== 'quality'),
      );
      if (!failed.length) totals.clean += 1;
      else listed.push([name, 'False alarm', failed.map((i) => i.id).join(', ')]);
      for (const issue of failed) alarms.set(ruleOf(issue.id), (alarms.get(ruleOf(issue.id)) ?? 0) + 1);
    }
  }
  console.log('## Techniques for accessible PDF\n');
  console.log(table(['File', 'What is wrong', 'Finding'], rows));
  const { right, clean, wrong, found } = totals;
  console.log(`\n${found} of ${wrong} wrong files are noticed (${percent(found, wrong)}).`);
  console.log(`${clean} of ${right} right files do not fail (${percent(clean, right)}).`);
  if (alarms.size) console.log(`\n${table(['Rule', 'Right files that it fails'], [...alarms])}`);
  if (showFiles && listed.length) {
    console.log(`\n${table(['File', 'Difference', 'Findings'], listed)}`);
  }
}

const options = {};
const args = process.argv.slice(2);
while (args.length) {
  const name = args.shift().replace(/^--/, '');
  if (!['pave', 'verapdf', 'techniques', 'files'].includes(name)) throw new Error(`Unknown option: ${name}`);
  options[name] = name === 'files' ? true : args.shift();
}
if (!options.pave) throw new Error('--pave is needed: the path of the program.');
if (options.verapdf) verapdf(options.pave, options.verapdf, options.files);
if (options.verapdf && options.techniques) console.log('');
if (options.techniques) techniques(options.pave, options.techniques, options.files);
