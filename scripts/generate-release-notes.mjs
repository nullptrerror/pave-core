#!/usr/bin/env node
// Copyright 2026 Matias Miranda Noriega (NullPtrError)
// SPDX-License-Identifier: MPL-2.0

// Writes the notes of a GitHub release: the section of the version in CHANGELOG.md, and how to get
// that version.
//
//   node scripts/generate-release-notes.mjs --version <version> [--assets-dir <folder>]
//
// The folder has the archives with the program `pave`, which are named after their platform.

import { readFileSync, readdirSync, statSync } from 'node:fs';
import { join } from 'node:path';

const REPOSITORY = 'https://github.com/nullptrerror/pave-core';
const PLATFORMS = {
  'x86_64-pc-windows-msvc': 'Windows, x64',
  'aarch64-pc-windows-msvc': 'Windows, ARM',
  'aarch64-apple-darwin': 'macOS, Apple silicon',
  'x86_64-apple-darwin': 'macOS, Intel',
  'x86_64-unknown-linux-gnu': 'Linux, x86-64',
  'aarch64-unknown-linux-gnu': 'Linux, ARM',
  'x86_64-unknown-linux-musl': 'Linux, x86-64, static, such as for Alpine',
  'aarch64-unknown-linux-musl': 'Linux, ARM, static, such as for Alpine',
};

const options = {};
for (let args = process.argv.slice(2); args.length; args = args.slice(2)) {
  if (!['--version', '--assets-dir'].includes(args[0]) || !args[1]) {
    throw new Error(`Unknown or incomplete option: ${args[0]}`);
  }
  options[args[0]] = args[1];
}
const version = options['--version'];
if (!version) throw new Error('--version is needed.');

/** The text below the heading of the version, up to the next version. */
function changes() {
  const text = readFileSync(new URL('../CHANGELOG.md', import.meta.url), 'utf8');
  const section = text.split(/^## /m).find((part) => part.split(/\s/, 1)[0] === version);
  if (!section) throw new Error(`CHANGELOG.md has no section ${version}`);
  return section.slice(section.indexOf('\n')).trim();
}

function programs() {
  const folder = options['--assets-dir'];
  if (!folder) return [];
  const names = readdirSync(folder);
  const rows = Object.entries(PLATFORMS).map(([target, platform]) => {
    const name = names.find((n) => n.includes(target) && /\.(zip|tar\.gz)$/.test(n));
    if (!name) throw new Error(`There is no archive for ${target}`);
    const size = (statSync(join(folder, name)).size / 1e6).toFixed(1);
    return `| ${platform} | [${name}](${REPOSITORY}/releases/download/v${version}/${name}) | ${size} MB |`;
  });
  return [
    '',
    'The program `pave` without an installation:',
    '',
    '| System | Archive | Size |',
    '| --- | --- | --- |',
    ...rows,
    '',
    'The programs are not signed, so Windows and macOS may warn about them. `SHA256SUMS.txt` has the checksums.',
  ];
}

console.log(
  [
    changes(),
    '',
    '### Get it',
    '',
    '| For | | Page |',
    '| --- | --- | --- |',
    '| Browser | <https://pave.nxf.ai> | |',
    `| Command line | \`cargo binstall pave-cli@${version}\`, or \`cargo install\` to build it | [crates.io](https://crates.io/crates/pave-cli/${version}) |`,
    `| Python | \`pip install pave-cli==${version}\` | [PyPI](https://pypi.org/project/pave-cli/${version}/) |`,
    `| Docker | \`docker run --rm -v "$PWD:/work:ro" ghcr.io/nullptrerror/pave:${version} document.pdf\` | [Guide](${REPOSITORY}/blob/v${version}/crates/pave-cli/README.md#installation) |`,
    `| JavaScript | \`npm install @nxf/pave-core@${version}\` | [npm](https://www.npmjs.com/package/@nxf/pave-core/v/${version}) |`,
    `| Rust | \`cargo add pave-core@${version}\` | [crates.io](https://crates.io/crates/pave-core/${version}), [docs.rs](https://docs.rs/pave-core/${version}) |`,
    `| GitHub Actions | \`uses: nullptrerror/pave-core@v${version}\` | [Guide](${REPOSITORY}/blob/v${version}/crates/pave-cli/README.md#in-github-actions) |`,
    ...programs(),
  ].join('\n'),
);
