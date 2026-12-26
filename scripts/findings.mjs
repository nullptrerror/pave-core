#!/usr/bin/env node
// Copyright 2026 Matias Miranda Noriega (NullPtrError)
// SPDX-License-Identifier: MPL-2.0

// Writes what each finding means and how to correct it: docs/findings.md for people, and
// docs/findings.json for programs, such as the website.
//
//   node scripts/findings.mjs            writes both
//   node scripts/findings.mjs --check    fails if one of them is old or a finding has no fix
//
// The findings come from the reports of the example files in fixtures/golden, so the page has the
// words that users see. The fixes are in docs/findings-fixes.json, for a rule or for one finding, and
// docs/findings-why.json has a title for each rule and why it matters to a reader.

import { readFileSync, readdirSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';
import { fileURLToPath, pathToFileURL } from 'node:url';

const root = fileURLToPath(new URL('..', import.meta.url));
const FIXES = 'docs/findings-fixes.json';
const WHY = 'docs/findings-why.json';

// Captions that name something of the example file, in general words.
const CAPTIONS = {
  'file-syntax/attribute-value': 'Attribute has a value that ISO 32000-1 does not know',
  'file-syntax/colour-operands': 'Colour operator does not have as many operands as its colour space needs',
  'file-syntax/content-stream': 'Content stream has a syntax error or cannot be decoded',
  'file-syntax/unreadable': 'Part of the file could not be read',
  'page-content/not-checked': 'Page content could not be fully checked',
  'page-tree/not-checked': 'Pages that cannot be found were not checked',
  'parent-tree/malformed': 'Structural parent tree is no valid number tree',
  'role-map-custom/unmapped': 'Custom structure type is not mapped to a standard type',
  'role-map-cycle/circular': 'Role map sends a structure type back to itself',
  'role-map-standard/remapped': 'Role map changes the meaning of a standard type',
  'text-contrast/not-checked': 'Text contrast could not be checked',
  'truetype-cmap/none': 'Embedded program of a TrueType font has no character map that fits its use',
};

// Findings that no example file has, because they need a very large or a rare kind of damage.
const ALL = ['pdfua', 'wcag', 'quality'];
const STATUSES = ['failed', 'warning', 'not-checked'];
const OTHERS = [
  ['annotations/not-checked', 'not-checked', ALL, 'Pages share long lists of annotations, which were not checked on all of them'],
  ['file-syntax/stream', 'failed', ['pdfua'], 'Stream has a syntax error'],
  ['file-syntax/structure-loop', 'failed', ['pdfua'], 'Structure element is one of its own descendants'],
  ['file-syntax/structure-page-unlisted', 'failed', ['pdfua'], 'Object reference whose page (Pg) is not a page of the document'],
  ['file-syntax/structure-parents', 'failed', ['pdfua'], 'Structure element is listed as a kid more than once'],
  ['file-syntax/structure-type', 'failed', ['pdfua'], 'Structure element whose /Type is not StructElem'],
  ['header-cells/not-checked', 'not-checked', ['pdfua', 'wcag'], 'Table has too many columns to check which cells its header cells apply to'],
  ['printer-mark/not-checked', 'not-checked', ['pdfua'], "What a printer's mark paints could not be read"],
  ['structure-tree/not-checked', 'not-checked', ALL, 'Structure elements nested too deeply could not be checked'],
];

// There is a rule for each type of structure element, such as nesting-H1. They are one here.
const NESTING = {
  'not-allowed': 'Element is not allowed inside its parent element',
  'at-root': 'Element is not inside any other structure element',
  'not-root': 'Document element is nested inside another structure element',
  unusual: 'Element is unusual inside its parent element',
};
/** The id of a finding as the page has it. */
export const general = (id) => {
  const [, kind] = id.match(/^nesting-\w+\/(.+)$/) ?? [];
  return kind ? `nesting-…/${kind.replace(/^(block|inline)-context$/, 'unusual')}` : id;
};

/** Whether the check came to a result, and did not only stop. */
const isResult = ({ status }) => status === 'failed' || status === 'warning';

/**
 * All findings by their id. `reports` are those of the example files, and `others` the findings that
 * no example file has. The example of a finding is the file with the fewest others.
 */
export function findingsOf(reports, others = []) {
  const found = new Map();
  const add = (id, status, standards, caption, references = []) => {
    const entry = found.get(id) ?? { caption, statuses: new Set(), standards: new Set(), references: new Set() };
    entry.statuses.add(status);
    standards.forEach((standard) => entry.standards.add(standard));
    references.forEach((reference) => entry.references.add(reference));
    found.set(id, entry);
    return entry;
  };
  for (const { name, issues } of reports) {
    const count = issues.filter(isResult).length;
    for (const issue of issues) {
      const id = general(issue.id);
      const caption = CAPTIONS[id] ?? NESTING[id.split('nesting-…/')[1]] ?? issue.caption;
      const entry = add(id, issue.status, issue.standards, caption, issue.references);
      if (isResult(issue) && !(entry.count <= count)) Object.assign(entry, { example: name, count });
    }
  }
  for (const [id, status, standards, caption] of others) {
    if (found.has(id)) throw new Error(`${id} has an example file now. Remove it from OTHERS.`);
    add(id, status, standards, caption);
  }
  return new Map([...found].map(([id, { count, statuses, standards, references, ...rest }]) => {
    const inOrder = (names, own) => names.filter((name) => own.has(name));
    return [id, { ...rest, statuses: inOrder(STATUSES, statuses), standards: inOrder(ALL, standards), references: [...references] }];
  }));
}

/** In how many documents each finding is. `reports` has the findings of each one, or null if it was not scanned. */
export function commonFindings(reports) {
  const counts = new Map();
  for (const issues of reports) {
    for (const id of new Set((issues ?? []).filter(isResult).map((issue) => general(issue.id)))) counts.set(id, (counts.get(id) ?? 0) + 1);
  }
  return { documents: reports.length, findings: Object.fromEntries([...counts].sort(([a, x], [b, y]) => y - x || (a < b ? -1 : 1))) };
}

/** The rules of each topic, with why each one matters, its findings, and what to do about them. */
export function rulesByTopic(found, topics, about) {
  const rules = new Map();
  for (const [id, finding] of [...found].sort(([a], [b]) => (a < b ? -1 : 1))) {
    const rule = id.split('/')[0].replace('-…', '');
    rules.set(rule, [...(rules.get(rule) ?? []), { id, ...finding }]);
  }
  const unused = new Set(Object.values(topics).flatMap((fixes) => Object.keys(fixes)));
  const data = Object.entries(topics).map(([topic, fixes]) => ({
    topic,
    rules: [...new Set(Object.keys(fixes).map((key) => key.split('/')[0]))].map((rule) => {
      if (!rules.has(rule)) throw new Error(`${FIXES} has ${rule}, which is no rule`);
      const own = rules.get(rule);
      rules.delete(rule);
      const findings = own.map(({ references, ...finding }) => {
        const key = finding.id in fixes ? finding.id : rule;
        if (!(key in fixes)) throw new Error(`${finding.id} needs a fix in ${FIXES}`);
        unused.delete(key);
        return { ...finding, fix: fixes[key] };
      });
      const [title, why] = about[rule] ?? [];
      if (!why) throw new Error(`${rule} needs a title and a reason in ${WHY}`);
      return { rule, title, why, findings, references: [...new Set(own.flatMap(({ references }) => references))] };
    }),
  }));
  if (rules.size) throw new Error(`No fix in ${FIXES}: ${[...rules.keys()].join(', ')}`);
  if (unused.size) throw new Error(`No finding uses these fixes: ${[...unused].join(', ')}`);
  const known = new Set(data.flatMap((topic) => topic.rules.map(({ rule }) => rule)));
  const others = Object.keys(about).filter((rule) => !known.has(rule));
  if (others.length) throw new Error(`${WHY} has ${others.join(', ')}, which is no rule`);
  return data;
}

const NAMES = { pdfua: 'PDF/UA', wcag: 'WCAG', quality: 'quality' };

/** Such as "fails PDF/UA and WCAG". */
function result({ statuses, standards }) {
  const names = standards.map((name) => NAMES[name]);
  const list = names.length > 2 ? `${names.slice(0, -1).join(', ')} and ${names.at(-1)}` : names.join(' and ');
  const verbs = { failed: 'fails', warning: 'is a warning for', 'not-checked': 'was not checked for' };
  if (list === 'quality' && !statuses.includes('failed')) return 'is a warning';
  return `${statuses.map((status) => verbs[status]).join(' or ')} ${list}`;
}

export function pageOf(data) {
  const lines = [
    '# Findings and how to fix them',
    '',
    '<!-- Written by scripts/findings.mjs. Change docs/findings-fixes.json or docs/findings-why.json instead. -->',
    '',
    'All problems that PAVE finds in a PDF, with why each one matters, what to do about it, and the clause of the standard behind it. The heading is the part of the `id` in a report before the slash, so `heading-levels/skipped` is under [heading-levels](#heading-levels).',
    '',
    'It is best to correct the source document, such as the Word file, and to export it again. Where the text names an entry such as `/Alt`, it is one of the PDF itself, for programs that write or repair PDFs.',
    '',
    '- **Fails** means that the file does not pass the standard.',
    '- **Is a warning** means that a person should look at it. It fails nothing.',
    '- **Was not checked** means that something in the file stopped the check. [Limits](limits.md) says when this happens.',
    '',
    ...data.map(({ topic }) => `- [${topic}](#${topic.toLowerCase().replaceAll(',', '').replaceAll(' ', '-')})`),
  ];
  for (const { topic, rules } of data) {
    lines.push('', `## ${topic}`);
    for (const { rule, title, why, findings, references } of rules) {
      lines.push('', `### ${rule}`, '', `**${title}.** ${why}`, '');
      const isSame = new Set(findings.map(({ fix }) => fix)).size === 1;
      for (const finding of findings) {
        lines.push(`- \`${finding.id}\` ${result(finding)}: ${finding.caption}.`);
        if (!isSame) lines.push(`  **Fix:** ${finding.fix}`);
      }
      if (isSame) lines.push('', `**Fix:** ${findings[0].fix}`);
      if (references.length) lines.push('', `Clauses: ${references.join('; ')}`);
    }
  }
  return `${lines.join('\n')}\n`;
}

/** One line for each finding, so that a change is easy to read. */
function written(data) {
  const list = (items, indent) => items.join(`,\n${indent}`);
  const topics = data.map(({ topic, rules }) => {
    const own = rules.map(({ rule, title, why, findings, references }) => `{"rule": ${JSON.stringify(rule)}, "title": ${JSON.stringify(title)}, "why": ${JSON.stringify(why)}, "references": ${JSON.stringify(references)}, "findings": [\n      ${list(findings.map((finding) => JSON.stringify(finding)), '      ')}\n    ]}`);
    return `{"topic": ${JSON.stringify(topic)}, "rules": [\n    ${list(own, '    ')}\n  ]}`;
  });
  return `[\n  ${list(topics, '  ')}\n]\n`;
}

function main() {
  const golden = join(root, 'fixtures/golden');
  const reports = readdirSync(golden).sort().map((name) => ({ name: name.replace(/\.json$/, ''), issues: JSON.parse(readFileSync(join(golden, name), 'utf8')).issues }));
  const read = (path) => JSON.parse(readFileSync(join(root, path), 'utf8'));
  const data = rulesByTopic(findingsOf(reports, OTHERS), read(FIXES), read(WHY));
  const outputs = [['docs/findings.md', pageOf(data)], ['docs/findings.json', written(data)]];
  if (process.argv[2] === '--check') {
    const old = outputs.filter(([path, text]) => readFileSync(join(root, path), 'utf8').replaceAll('\r\n', '\n') !== text);
    if (old.length) {
      console.error(`Old: ${old.map(([path]) => path).join(', ')}. Run: node scripts/findings.mjs`);
      process.exitCode = 1;
    }
    return;
  }
  for (const [path, text] of outputs) writeFileSync(join(root, path), text);
  console.log(`docs/findings.md has ${data.flatMap(({ rules }) => rules).length} rules.`);
}

if (process.argv[1] && import.meta.url === pathToFileURL(process.argv[1]).href) main();
