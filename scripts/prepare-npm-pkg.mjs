#!/usr/bin/env node
// Copyright 2026 Matias Miranda Noriega (NullPtrError)
// SPDX-License-Identifier: MPL-2.0

/**
 * Post-processes a `wasm-pack build crates/pave-wasm --target web --release --out-dir pkg`
 * directory into a publish-ready `@nxf/pave-core` npm package:
 *   - Sets package name to `@nxf/pave-core`
 *   - Sets exact case-sensitive `repository.url` (required for npm trusted publishing provenance)
 *   - Adds ESM `exports`, `license`, `homepage`, `bugs`, `author`, `keywords`, and `sideEffects: false`
 *   - Copies the root `LICENSE` and `CHANGELOG.md` and `crates/pave-wasm/README.md`, and collects the licences of the libraries
 */

import { execFileSync } from 'node:child_process';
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
  pkg.description = 'Accessibility checker for PDFs in browsers and Node.js: PDF/UA, WCAG 2.2, ADA and Section 508';
  pkg.license = 'MPL-2.0';
  pkg.author = 'Matias Miranda Noriega (NullPtrError)';
  pkg.homepage = 'https://pave.nxf.ai';
  pkg.repository = {
    type: 'git',
    url: finalUrl,
    directory: 'crates/pave-wasm',
  };
  pkg.bugs = 'https://github.com/nullptrerror/pave-core/issues';
  pkg.type = 'module';
  pkg.sideEffects = false;
  pkg.keywords = [
    'pdf', 'accessibility', 'a11y', 'pdf-accessibility', 'accessibility-checker', 'pdf-ua', 'wcag',
    'ada', 'section-508', 'screen-reader', 'validator', 'wasm', 'webassembly',
  ];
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
  files.add('CHANGELOG.md');
  files.add('THIRD-PARTY-LICENSES.txt');

  // Remove wasm-pack's .gitignore so npm pack includes generated files cleanly.
  const gi = path.join(pkgDir, '.gitignore');
  if (fs.existsSync(gi)) fs.unlinkSync(gi);

  fs.copyFileSync(path.join(repoRoot, 'LICENSE'), path.join(pkgDir, 'LICENSE'));
  fs.copyFileSync(path.join(repoRoot, 'CHANGELOG.md'), path.join(pkgDir, 'CHANGELOG.md'));
  fs.copyFileSync(path.join(repoRoot, 'crates', 'pave-wasm', 'README.md'), path.join(pkgDir, 'README.md'));
  const collect = path.join(repoRoot, 'scripts', 'third-party-licenses.mjs');
  const licenses = path.join(pkgDir, 'THIRD-PARTY-LICENSES.txt');
  execFileSync(process.execPath, [collect, 'pave-wasm', 'wasm32-unknown-unknown', licenses], { stdio: 'inherit' });

  pkg.files = [...files].filter((f) => fs.existsSync(path.join(pkgDir, f)));

  fs.writeFileSync(pkgJsonPath, `${JSON.stringify(pkg, null, 2)}\n`, 'utf8');
  console.log(`Prepared @nxf/pave-core v${pkg.version} in ${pkgDir} (repo=${finalUrl})`);
}

main();
