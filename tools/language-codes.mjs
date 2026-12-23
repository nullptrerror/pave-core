#!/usr/bin/env node
// Writes crates/pave-core/src/language_codes.rs from the IANA Language Subtag Registry (BCP 47).
// The registry is public domain (CC0 1.0):
// https://www.iana.org/assignments/language-subtag-registry/language-subtag-registry
//
//   node tools/language-codes.mjs <registry file>
import fs from 'node:fs';
import { fileURLToPath } from 'node:url';

const OUTPUT = new URL('../crates/pave-core/src/language_codes.rs', import.meta.url);

const records = fs.readFileSync(process.argv[2], 'utf8').split(/^%%\r?$/m);
const field = (record, name) => record.match(new RegExp(`^${name}: *(\\S+)`, 'm'))?.[1];
const date = field(records[0], 'File-Date');
// `qaa..qtz` is a range for private use, not a language.
const codes = records
  .filter((record) => field(record, 'Type') === 'language')
  .map((record) => field(record, 'Subtag'))
  .filter((code) => /^[a-z]{2,3}$/.test(code));
const scripts = records
  .filter((record) => field(record, 'Type') === 'language' && field(record, 'Suppress-Script'))
  .map((record) => [field(record, 'Subtag'), field(record, 'Suppress-Script')])
  .sort(([a], [b]) => (a < b ? -1 : 1));
if (!date || codes.length < 8000) throw new Error('This is not the language subtag registry.');

// The place of a code: the two-letter codes in order, then the three-letter codes.
const place = (code) =>
  (code.length === 3 ? 26 ** 2 : 0) +
  [...code].reduce((sum, letter) => sum * 26 + letter.charCodeAt(0) - 97, 0);
const words = new Array(Math.ceil((26 ** 2 + 26 ** 3) / 64)).fill(0n);
for (const code of codes) words[place(code) >> 6] |= 1n << BigInt(place(code) & 63);

/** Items with a comma after each, as many on a line as fit. */
const wrapped = (items) => {
  const lines = ['   '];
  for (const item of items) {
    if (lines.at(-1).length + item.length > 98) lines.push('   ');
    lines[lines.length - 1] += ` ${item},`;
  }
  return lines.join('\n');
};
const literal = (word) => `0x${word.toString(16).padStart(16, '0')}`;
fs.writeFileSync(
  fileURLToPath(OUTPUT),
  `// Copyright 2026 Matias Miranda Noriega (NullPtrError)
// SPDX-License-Identifier: MPL-2.0

//! The language codes and usual scripts of the IANA Language Subtag Registry of
//! ${date} (public domain). Made by \`tools/language-codes.mjs\`; do not edit.

/// One bit for each possible code: \`aa\` to \`zz\`, then \`aaa\` to \`zzz\`.
#[rustfmt::skip]
pub const REGISTERED: [u64; ${words.length}] = [
${wrapped(words.map(literal))}
];

/// The languages with one usual script (\`Suppress-Script\`), sorted by their code.
#[rustfmt::skip]
pub const USUAL_SCRIPTS: [(&str, &str); ${scripts.length}] = [
${wrapped(scripts.map(([code, script]) => `("${code}", "${script}")`))}
];
`,
);
console.log(`${codes.length} codes of ${date}`);
