#!/usr/bin/env node
// Copyright 2026 Matias Miranda Noriega (NullPtrError)
// SPDX-License-Identifier: MPL-2.0

/**
 * Writes the licences of all code and data that a crate is compiled with, for its archives.
 * Uses Cargo's own list of dependencies and the licence files in their packages.
 *
 * Usage: node scripts/third-party-licenses.mjs <crate> <target triple> <output file>
 */
import { execFileSync } from 'node:child_process';
import fs from 'node:fs';
import path from 'node:path';
import { fileURLToPath } from 'node:url';

const repoRoot = path.resolve(path.dirname(fileURLToPath(import.meta.url)), '..');

/** Data of others inside our own crates. */
const EMBEDDED = [
  {
    name: 'Adobe CMap resources, in the binary form of pdf.js',
    license: 'BSD-3-Clause',
    source: 'https://github.com/adobe-type-tools/cmap-resources',
    files: ['crates/pave-core/src/cjk/LICENSE'],
  },
];

/** What Rust programs contain apart from their crates. */
const STANDARD_LIBRARY = {
  name: 'Rust standard library',
  license: 'MIT OR Apache-2.0',
  source: 'https://github.com/rust-lang/rust',
  authors: 'The Rust Project contributors',
};

const MIT = `Permission is hereby granted, free of charge, to any person obtaining a copy
of this software and associated documentation files (the "Software"), to deal
in the Software without restriction, including without limitation the rights
to use, copy, modify, merge, publish, distribute, sublicense, and/or sell
copies of the Software, and to permit persons to whom the Software is
furnished to do so, subject to the following conditions:

The above copyright notice and this permission notice shall be included in all
copies or substantial portions of the Software.

THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR
IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY,
FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE
AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER
LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM,
OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE
SOFTWARE.`;

/** The packages that the code of `crate` is linked with: no build tools, tests or macros. */
function linkedPackages(crate, target) {
  const args = ['metadata', '--format-version', '1', '--locked', '--filter-platform', target];
  const options = { cwd: repoRoot, maxBuffer: 1 << 28, encoding: /** @type {const} */ ('utf8') };
  const { packages, resolve } = JSON.parse(execFileSync('cargo', args, options));
  const byId = new Map(packages.map((p) => [p.id, p]));
  const nodes = new Map(resolve.nodes.map((n) => [n.id, n]));
  const isMacro = (p) => p.targets.some((t) => t.kind.includes('proc-macro'));
  const start = packages.find((p) => p.name === crate && p.source === null);
  if (!start) throw new Error(`There is no crate ${crate}.`);
  const found = new Set([start.id]);
  for (const id of found) {
    for (const { pkg, dep_kinds: kinds } of nodes.get(id).deps) {
      if (kinds.some((k) => k.kind === null) && !isMacro(byId.get(pkg))) found.add(pkg);
    }
  }
  const own = (p) => p.source === null && !path.relative(repoRoot, p.manifest_path).startsWith('vendor');
  return [...found].map((id) => byId.get(id)).filter((p) => !own(p));
}

function licenseFiles(directory) {
  return fs
    .readdirSync(directory)
    .filter((name) => /^(licen[cs]e|copying|copyright|notice|unlicense)/i.test(name))
    .map((name) => path.join(directory, name))
    .filter((file) => fs.statSync(file).isFile())
    .sort();
}

function licenseTexts({ name, files = [], license, authors }) {
  const texts = files.map((file) => fs.readFileSync(file, 'utf8').replace(/\r\n/g, '\n').trim());
  if (texts.length > 0) return texts;
  if (!/\bMIT\b/.test(license)) throw new Error(`${name} (${license}) has no licence file.`);
  return [`Copyright (c) ${authors}\n\n${MIT}`];
}

function main() {
  const [crate, target, output] = process.argv.slice(2);
  if (!output) throw new Error('Usage: third-party-licenses.mjs <crate> <target triple> <output file>');
  const parts = linkedPackages(crate, target)
    .map((p) => ({
      name: `${p.name} ${p.version}`,
      license: p.license,
      source: p.repository ?? `https://crates.io/crates/${p.name}`,
      authors: p.authors.join(', ').replace(/ <[^>]*>/g, '') || `the authors of ${p.name}`,
      files: licenseFiles(path.dirname(p.manifest_path)),
    }))
    .sort((a, b) => a.name.localeCompare(b.name));
  // Some packages leave the file out that another package of the same repository has.
  const sameRepository = (a, b) => a.source === b.source && a.license === b.license && b.files.length > 0;
  for (const part of parts.filter((p) => p.files.length === 0)) {
    part.files = parts.find((other) => sameRepository(part, other))?.files ?? [];
  }
  const embedded = EMBEDDED.map((e) => ({ ...e, files: e.files.map((f) => path.join(repoRoot, f)) }));

  /** The parts that share a text, so that every text is there once. */
  const usedBy = new Map();
  const list = [];
  for (const part of [STANDARD_LIBRARY, ...embedded, ...parts]) {
    const texts = licenseTexts(part);
    list.push(`- ${part.name}: ${part.license}, ${part.source}`);
    for (const text of texts) {
      const key = text.replace(/\s+/g, ' ');
      if (!usedBy.has(key)) usedBy.set(key, { text, names: [] });
      usedBy.get(key).names.push(part.name);
    }
  }
  const line = '='.repeat(80);
  const sections = [...usedBy.values()].map(({ text, names }) => `${line}\n${names.join(', ')}\n${line}\n\n${text}\n`);
  const intro = `This program contains code and data of others, under these licences:\n\n${list.join('\n')}\n`;
  fs.writeFileSync(output, `${intro}\n${sections.join('\n')}`, 'utf8');
  console.log(`${output}: ${list.length} parts, ${usedBy.size} texts`);
}

main();
