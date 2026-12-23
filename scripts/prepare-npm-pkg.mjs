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
 *   - Appends structured TypeScript report interfaces (`ScanReport`, `Issue`, `Occurrence`, etc.)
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

const REPORT_TYPES = `
export interface Bounds {
  left: number;
  bottom: number;
  right: number;
  top: number;
}

export interface ElementSnippet {
  kind: string;
  svg?: string | null;
  imageData?: string | null;
  text?: string | null;
}

export interface Occurrence {
  pageNumber?: number | null;
  bounds?: Bounds | null;
  context?: string | null;
  snippet?: ElementSnippet | null;
}

export interface Issue {
  id: string;
  caption?: string;
  /** 'failed', 'warning' or 'not-checked'. */
  status: string;
  standards?: string[];
  occurrenceCount?: number;
  pages?: Record<string, number>;
  documentOccurrences?: number;
  occurrences?: Occurrence[];
}

export interface ProfileCounts {
  passed: number;
  warned: number;
  failed: number;
  /** Findings that say that something could not be checked; absent if there are none. */
  notChecked?: number;
}

export interface ProfileResult {
  /** 'passed', 'warning', 'not-checked' or 'failed'. */
  status: string;
  counts?: ProfileCounts;
}

export interface WcagCoverage {
  /** Criteria that rules checked something for. A person has to judge the rest of them. */
  partlyChecked: string[];
  /** Criteria that nothing in the document is about, as far as the rules can tell. */
  nothingToCheck: string[];
  /** Criteria that nothing was checked for. */
  notChecked: string[];
}

export interface WcagResult extends ProfileResult {
  version?: string;
  level?: string;
  coverage?: WcagCoverage;
}

export interface ScanReport {
  schemaVersion?: string;
  document: {
    fileName: string;
    pages: number;
    sizeBytes?: number;
    path?: string;
  };
  scan?: {
    durationSeconds?: number;
    /** Whether every check could be finished. */
    engineCompleted?: boolean;
    /** What could not be checked. */
    errors?: string[];
  };
  results?: {
    pdfua?: ProfileResult;
    wcag?: WcagResult;
    quality?: ProfileResult;
    [key: string]: ProfileResult | undefined;
  };
  issues: Issue[];
}

export interface PageLeaf {
  k: 0 | 1 | 2 | 3;
  b: [number, number, number, number];
  ar: 0 | 1;
  c: [number, number, number];
  a?: number;
  fs?: number;
  bd?: 0 | 1;
  len?: number;
  up?: 0 | 1;
  dg?: number;
  bl?: 0 | 1;
  st?: 0 | 1;
  fl?: 0 | 1;
}

export interface PageLeaves {
  page: number;
  mediaBox: [number, number, number, number];
  cropBox: [number, number, number, number];
  rotation: number;
  leafCount: number;
  leaves: PageLeaf[];
}

export interface PageLeavesDocument {
  pageCount: number;
  pages: PageLeaves[];
}
`;

const PKG_README = `# @nxf/pave-core

WebAssembly build of the PAVE PDF/UA-1 (ISO 14289-1) and WCAG 2.x accessibility engine.

## Usage

\`\`\`js
import init, { scan_pdf, scan_pdf_json } from '@nxf/pave-core';

await init();
const bytes = new Uint8Array(await file.arrayBuffer());
const report = scan_pdf(bytes, file.name);
console.log(report.results, report.issues.length);
\`\`\`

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

  const dtsPath = path.join(pkgDir, 'pave_wasm.d.ts');
  if (fs.existsSync(dtsPath)) {
    const existing = fs.readFileSync(dtsPath, 'utf8');
    if (!existing.includes('export interface ScanReport')) {
      fs.writeFileSync(dtsPath, `${existing.trimEnd()}\n${REPORT_TYPES}`, 'utf8');
    }
  }

  fs.writeFileSync(pkgJsonPath, `${JSON.stringify(pkg, null, 2)}\n`, 'utf8');
  console.log(`Prepared @nxf/pave-core v${pkg.version} in ${pkgDir} (repo=${finalUrl})`);
}

main();
