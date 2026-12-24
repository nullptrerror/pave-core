#!/usr/bin/env node
// Copyright 2026 Matias Miranda Noriega (NullPtrError)
// SPDX-License-Identifier: MPL-2.0

// Writes docs/findings.md: what each finding means and how to correct it.
//
//   node scripts/findings.mjs            writes the page
//   node scripts/findings.mjs --check    fails if the page is old or a finding has no fix
//
// The findings come from the reports of the example files in fixtures/golden, so the page has the
// words that users see. The fixes are in docs/findings-fixes.json, for a rule or for one finding.

import { readFileSync, readdirSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';
import { fileURLToPath } from 'node:url';

const root = fileURLToPath(new URL('..', import.meta.url));
const golden = join(root, 'fixtures/golden');
const page = join(root, 'docs/findings.md');
const topics = JSON.parse(readFileSync(join(root, 'docs/findings-fixes.json'), 'utf8'));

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
const general = (id) => {
  const [, kind] = id.match(/^nesting-\w+\/(.+)$/) ?? [];
  return kind ? `nesting-…/${kind.replace(/^(block|inline)-context$/, 'unusual')}` : id;
};

/** All findings by their id: `{ caption, statuses, standards, references }`. */
function findings() {
  const found = new Map();
  const add = (id, status, standards, caption, references = []) => {
    const entry = found.get(id) ?? { caption, statuses: new Set(), standards: new Set(), references: new Set() };
    entry.statuses.add(status);
    standards.forEach((standard) => entry.standards.add(standard));
    references.forEach((reference) => entry.references.add(reference));
    found.set(id, entry);
  };
  for (const name of readdirSync(golden).sort()) {
    for (const issue of JSON.parse(readFileSync(join(golden, name), 'utf8')).issues) {
      const id = general(issue.id);
      const caption = CAPTIONS[id] ?? NESTING[id.split('nesting-…/')[1]] ?? issue.caption;
      add(id, issue.status, issue.standards, caption, issue.references);
    }
  }
  for (const [id, status, standards, caption] of OTHERS) {
    if (found.has(id)) throw new Error(`${id} has an example file now. Remove it from OTHERS.`);
    add(id, status, standards, caption);
  }
  return found;
}

const NAMES = { pdfua: 'PDF/UA', wcag: 'WCAG', quality: 'quality' };

/** Such as "fails PDF/UA and WCAG". */
function result({ statuses, standards }) {
  const names = Object.keys(NAMES).filter((name) => standards.has(name)).map((name) => NAMES[name]);
  const list = names.length > 2 ? `${names.slice(0, -1).join(', ')} and ${names.at(-1)}` : names.join(' and ');
  const verbs = { failed: 'fails', warning: 'is a warning for', 'not-checked': 'was not checked for' };
  if (list === 'quality' && !statuses.has('failed')) return 'is a warning';
  return `${Object.keys(verbs).filter((status) => statuses.has(status)).map((status) => verbs[status]).join(' or ')} ${list}`;
}

function write() {
  const rules = new Map();
  for (const [id, finding] of [...findings()].sort(([a], [b]) => (a < b ? -1 : 1))) {
    const rule = id.split('/')[0].replace('-…', '');
    rules.set(rule, [...(rules.get(rule) ?? []), { id, ...finding }]);
  }
  const lines = [
    '# Findings and how to fix them',
    '',
    '<!-- Written by scripts/findings.mjs. Change docs/findings-fixes.json instead. -->',
    '',
    'All problems that PAVE finds in a PDF, with the clause of the standard behind each, and what to do about it. The heading is the part of the `id` in a report before the slash, so `heading-levels/skipped` is under [heading-levels](#heading-levels).',
    '',
    'It is best to correct the source document, such as the Word file, and to export it again. Where the text names an entry such as `/Alt`, it is one of the PDF itself, for programs that write or repair PDFs.',
    '',
    '- **Fails** means that the file does not pass the standard.',
    '- **Is a warning** means that a person should look at it. It fails nothing.',
    '- **Was not checked** means that something in the file stopped the check. [Limits](limits.md) says when this happens.',
    '',
    ...Object.keys(topics).map((topic) => `- [${topic}](#${topic.toLowerCase().replaceAll(',', '').replaceAll(' ', '-')})`),
  ];
  const unused = new Set();
  for (const [topic, fixes] of Object.entries(topics)) {
    lines.push('', `## ${topic}`);
    Object.keys(fixes).forEach((key) => unused.add(key));
    for (const rule of new Set(Object.keys(fixes).map((key) => key.split('/')[0]))) {
      if (!rules.has(rule)) throw new Error(`docs/findings-fixes.json has ${rule}, which is no rule`);
      lines.push('', `### ${rule}`, '');
      const references = new Set();
      const own = rules.get(rule).map((finding) => {
        const key = finding.id in fixes ? finding.id : rule;
        if (!(key in fixes)) throw new Error(`${finding.id} needs a fix in docs/findings-fixes.json`);
        unused.delete(key);
        finding.references.forEach((reference) => references.add(reference));
        return { ...finding, fix: fixes[key] };
      });
      const isSame = new Set(own.map(({ fix }) => fix)).size === 1;
      for (const finding of own) {
        lines.push(`- \`${finding.id}\` ${result(finding)}: ${finding.caption}.`);
        if (!isSame) lines.push(`  **Fix:** ${finding.fix}`);
      }
      if (isSame) lines.push('', `**Fix:** ${own[0].fix}`);
      if (references.size) lines.push('', `Clauses: ${[...references].join('; ')}`);
      rules.delete(rule);
    }
  }
  if (rules.size) throw new Error(`No fix in docs/findings-fixes.json: ${[...rules.keys()].join(', ')}`);
  if (unused.size) throw new Error(`No finding uses these fixes: ${[...unused].join(', ')}`);
  return `${lines.join('\n')}\n`;
}

const text = write();
if (process.argv[2] === '--check') {
  if (readFileSync(page, 'utf8').replaceAll('\r\n', '\n') !== text) {
    console.error('docs/findings.md is old. Run: node scripts/findings.mjs');
    process.exit(1);
  }
} else {
  writeFileSync(page, text);
  console.log(`docs/findings.md has ${text.match(/^### /gm).length} rules.`);
}
