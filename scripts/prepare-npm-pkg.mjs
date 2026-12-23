#!/usr/bin/env node
// Copyright 2026 Matias Miranda Noriega (NullPtrError)
// SPDX-License-Identifier: MPL-2.0

/**
 * Post-processes a `wasm-pack build crates/pave-wasm --target web --release --out-dir pkg`
 * directory into a publish-ready `@nxf/pave-core` npm package:
 *   - Sets package name to `@nxf/pave-core`
 *   - Sets exact case-sensitive `repository.url` (required for npm trusted publishing provenance)
 *   - Adds ESM `exports`, `license`, `homepage`, `author`, `keywords`, and `sideEffects: false`
 *   - Copies root `LICENSE` and generates a clean package `README.md`
 */

import fs from 'node:fs';
import path from 'node:path';
import { fileURLToPath } from 'node:url';

const __dirname = path.dirname(fileURLToPath(import.meta.url));
const repoRoot = path.resolve(__dirname, '..');

function parseArgs(argv) {
  const opts = {
    pkgDir: path.join(repoRoot, 'crates', 'pave-wasm', 'pkg'),
    repoUrl: 'git+https://github.com/nullptrerror/pave-core.git',
  };
  for (let i = 0; i < argv.length; i++) {
    if (argv[i] === '--pkg-dir' && argv[i + 1]) {
      opts.pkgDir = path.resolve(argv[++i]);
    } else if (argv[i] === '--repo-url' && argv[i + 1]) {
      opts.repoUrl = argv[++i];
    }
  }
  return opts;
}

const PKG_README = `# @nxf/pave-core

WebAssembly build of the PAVE PDF/UA-1 (ISO 14289-1) and WCAG 2.x accessibility engine.

## Usage

\`\`\`js
import init, { scan_pdf, scan_pdf_json } from '@nxf/pave-core';

await init();
const bytes = new Uint8Array(await file.arrayBuffer());
const report = scan_pdf(bytes, file.name);
if (!report.scan.engineCompleted) console.warn(report.scan.errors);
console.log(report.results, report.issues.length);
\`\`\`

The package has TypeScript declarations of the report (\`ScanReport\`). \`scan_pdf_json\` returns the same report as text.

## What a page paints

\`extract_page_leaves(bytes, pageIndex)\` lists the texts, paths, images and shadings of a page with their boxes and colours. Without an index it lists all pages, or a selection of at most \`maxPages\`.

A page has at most 4,096 entries. \`leavesLeftOut\` says how many more there are; what is painted last is left out. If parts of a page cannot be read, \`errors\` says why. A file that needs a password is an error, as in a scan.

## Licence

Copyright 2026 Matias Miranda Noriega (NullPtrError). Licensed under MPL-2.0.
`;

function main() {
  const { pkgDir, repoUrl } = parseArgs(process.argv.slice(2));
  const pkgJsonPath = path.join(pkgDir, 'package.json');
  if (!fs.existsSync(pkgJsonPath)) {
    throw new Error(`Missing wasm-pack package.json at ${pkgJsonPath}`);
  }

  const pkg = JSON.parse(fs.readFileSync(pkgJsonPath, 'utf8'));
  const normalizedUrl = repoUrl.startsWith('git+') ? repoUrl : `git+${repoUrl}`;
  const finalUrl = normalizedUrl.endsWith('.git') ? normalizedUrl : `${normalizedUrl}.git`;

  pkg.name = '@nxf/pave-core';
  pkg.description = 'WebAssembly PDF/UA-1 (ISO 14289-1) and WCAG 2.x accessibility engine';
  pkg.license = 'MPL-2.0';
  pkg.author = 'Matias Miranda Noriega (NullPtrError)';
  pkg.homepage = 'https://pave.nxf.ai';
  pkg.repository = {
    type: 'git',
    url: finalUrl,
  };
  pkg.type = 'module';
  pkg.sideEffects = false;
  pkg.keywords = ['pdf', 'accessibility', 'pdf-ua', 'wcag', 'wasm', 'webassembly'];
  pkg.exports = {
    '.': {
      types: './pave_wasm.d.ts',
      import: './pave_wasm.js',
    },
    './pave_wasm_bg.wasm': './pave_wasm_bg.wasm',
  };

  const files = new Set(Array.isArray(pkg.files) ? pkg.files : []);
  files.add('pave_wasm_bg.wasm');
  files.add('pave_wasm.js');
  files.add('pave_wasm.d.ts');
  files.add('pave_wasm_bg.wasm.d.ts');
  files.add('LICENSE');
  files.add('README.md');
  pkg.files = [...files].filter((f) => fs.existsSync(path.join(pkgDir, f)) || f === 'LICENSE' || f === 'README.md');

  // Remove wasm-pack's .gitignore so npm pack includes generated files cleanly.
  const gi = path.join(pkgDir, '.gitignore');
  if (fs.existsSync(gi)) fs.unlinkSync(gi);

  fs.copyFileSync(path.join(repoRoot, 'LICENSE'), path.join(pkgDir, 'LICENSE'));
  fs.writeFileSync(path.join(pkgDir, 'README.md'), PKG_README, 'utf8');

  fs.writeFileSync(pkgJsonPath, `${JSON.stringify(pkg, null, 2)}\n`, 'utf8');
  console.log(`Prepared @nxf/pave-core v${pkg.version} in ${pkgDir} (repo=${finalUrl})`);
}

main();
