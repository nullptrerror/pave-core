#!/usr/bin/env node
// Copyright 2026 Matias Miranda Noriega (NullPtrError)
// SPDX-License-Identifier: MPL-2.0

/**
 * Generates structured GitHub Release notes for `pave-core` releases (`v*.*.*`),
 * including `@nxf/pave-core` npm install + provenance info, a dynamically sized
 * 4-platform `pave` CLI binary table with SHA-256 checksums, a reference table
 * for the latest opt-in clean-room AI ONNX model release (`models-*`), and the
 * software-only PR changelog.
 */

import crypto from 'node:crypto';
import fs from 'node:fs';
import path from 'node:path';

function parseArgs(argv) {
  const opts = {
    tag: '',
    repo: 'nullptrerror/pave-core',
    assetsDir: '',
    cliJson: '',
    modelsJson: '',
    changelogFile: '',
    out: '',
  };
  for (let i = 0; i < argv.length; i += 1) {
    const key = argv[i];
    const val = argv[i + 1];
    switch (key) {
      case '--tag':
        opts.tag = val ?? '';
        i += 1;
        break;
      case '--repo':
        opts.repo = val ?? opts.repo;
        i += 1;
        break;
      case '--assets-dir':
        opts.assetsDir = val ?? '';
        i += 1;
        break;
      case '--cli-json':
        opts.cliJson = val ?? '';
        i += 1;
        break;
      case '--models-json':
        opts.modelsJson = val ?? '';
        i += 1;
        break;
      case '--changelog-file':
        opts.changelogFile = val ?? '';
        i += 1;
        break;
      case '--out':
        opts.out = val ?? '';
        i += 1;
        break;
      default:
        throw new Error(`Unknown argument: ${key}`);
    }
  }
  if (!opts.tag) {
    throw new Error('Missing required --tag <vX.Y.Z>');
  }
  return opts;
}

function formatMiB(bytes) {
  return `${(bytes / (1024 * 1024)).toFixed(2)} MiB`;
}

function formatBytes(bytes) {
  return bytes.toLocaleString('en-US');
}

function readUtf8(filePath) {
  return fs.readFileSync(filePath, 'utf8').replace(/^\uFEFF/, '');
}

function sha256File(filePath) {
  const hash = crypto.createHash('sha256');
  hash.update(fs.readFileSync(filePath));
  return hash.digest('hex');
}

function parseSha256Sums(text) {
  const map = new Map();
  for (const rawLine of text.split(/\r?\n/)) {
    const line = rawLine.trim();
    if (!line) continue;
    const match = line.match(/^([0-9a-fA-F]{64})\s+\*?(.+)$/);
    if (match) {
      map.set(match[2].trim(), match[1].toLowerCase());
    }
  }
  return map;
}

function platformLabel(filename) {
  if (filename.includes('x86_64-unknown-linux-gnu')) return 'Linux (x86_64)';
  if (filename.includes('x86_64-pc-windows-msvc')) return 'Windows (x86_64)';
  if (filename.includes('aarch64-apple-darwin')) return 'macOS (Apple Silicon / ARM64)';
  if (filename.includes('x86_64-apple-darwin')) return 'macOS (Intel / x86_64)';
  return 'Other';
}

const KNOWN_MODEL_NOTES = {
  'pave-ai-clean-v1-fp16w.onnx': {
    gzip: '3.39 MiB',
    metrics: 'wAP@50 `0.7746` · mAP@50 `0.7752` · F1 `0.7591`',
    notes: '**Recommended** — 0.0000 drop vs FP32, Chrome WASM 4T verified',
    sha256: '5900a5dbe57fde60b32e4b4a1ca407d6ad53874b15a9db295de8413607b8ba89',
  },
  'pave-ai-clean-v1-int8w.onnx': {
    gzip: '1.68 MiB',
    metrics: 'wAP@50 `0.7435` · mAP@50 `0.7510` · F1 `0.7399`',
    notes: 'Ultra-compact INT8-weight variant',
    sha256: 'b7c4b835f255d3f186e5c158ccca97bc0a8952deb34e1615a720d57c79bb9c45',
  },
};

function loadCliAssets(opts) {
  if (opts.assetsDir) {
    const sumsPath = path.join(opts.assetsDir, 'SHA256SUMS.txt');
    const sums = fs.existsSync(sumsPath)
      ? parseSha256Sums(readUtf8(sumsPath))
      : new Map();
    const entries = fs
      .readdirSync(opts.assetsDir)
      .filter((name) => name.endsWith('.tar.gz') || name.endsWith('.zip'))
      .sort();
    return entries.map((name) => {
      const full = path.join(opts.assetsDir, name);
      const size = fs.statSync(full).size;
      const sha256 = sums.get(name) ?? sha256File(full);
      return { name, size, sha256 };
    });
  }
  if (opts.cliJson) {
    const raw = JSON.parse(readUtf8(opts.cliJson));
    const assets = Array.isArray(raw) ? raw : (raw.assets ?? []);
    return assets
      .filter((a) => a.name.endsWith('.tar.gz') || a.name.endsWith('.zip'))
      .sort((a, b) => a.name.localeCompare(b.name))
      .map((a) => ({
        name: a.name,
        size: Number(a.size),
        sha256: (a.sha256 ?? '').toLowerCase(),
      }));
  }
  return [];
}

function loadModelsRelease(opts) {
  if (opts.modelsJson && fs.existsSync(opts.modelsJson)) {
    const raw = JSON.parse(readUtf8(opts.modelsJson));
    if (raw && raw.tagName) {
      return raw;
    }
  }
  return {
    tagName: 'models-v1',
    name: 'PAVE AI Clean-Room Models v1',
    url: `https://github.com/${opts.repo}/releases/tag/models-v1`,
    assets: [
      {
        name: 'pave-ai-clean-v1-fp16w.onnx',
        size: 4073470,
        url: `https://github.com/${opts.repo}/releases/download/models-v1/pave-ai-clean-v1-fp16w.onnx`,
      },
      {
        name: 'pave-ai-clean-v1-int8w.onnx',
        size: 2118573,
        url: `https://github.com/${opts.repo}/releases/download/models-v1/pave-ai-clean-v1-int8w.onnx`,
      },
    ],
  };
}

function buildMarkdown(opts) {
  const version = opts.tag.replace(/^v/, '');
  const repoUrl = `https://github.com/${opts.repo}`;
  const cliAssets = loadCliAssets(opts);
  const models = loadModelsRelease(opts);
  const modelTag = models.tagName;
  const modelReleaseUrl = models.url || `${repoUrl}/releases/tag/${modelTag}`;
  const onnxAssets = (models.assets ?? [])
    .filter((a) => a.name.endsWith('.onnx'))
    .sort((a, b) => a.name.localeCompare(b.name));

  const lines = [];
  lines.push(`## PAVE ${opts.tag}`);
  lines.push('');
  lines.push(
    'Pure Rust and WebAssembly PDF/UA-1 (ISO 14289-1), Matterhorn Protocol, and WCAG 2.x accessibility validation engine (`#![forbid(unsafe_code)]`, `MPL-2.0`).',
  );
  lines.push('');

  // 1. WebAssembly npm package
  lines.push('### WebAssembly Package (`@nxf/pave-core`)');
  lines.push('');
  lines.push('```sh');
  lines.push(`npm install @nxf/pave-core@${version}`);
  lines.push('```');
  lines.push('');
  lines.push(
    `- **npm:** https://www.npmjs.com/package/@nxf/pave-core/v/${version} (published via GitHub Actions OIDC with [SLSA v1 provenance](https://registry.npmjs.org/-/npm/v1/attestations/@nxf%2fpave-core@${version}))`,
  );
  lines.push(
    `- **Browser viewer:** [\`pave-lens\`](https://github.com/nullptrerror/pave-lens) (\`https://pave.nxf.ai\`)`,
  );
  lines.push('');

  // 2. CLI binaries
  lines.push('### Standalone `pave` CLI Binaries');
  lines.push('');
  if (cliAssets.length > 0) {
    lines.push('| Platform | Archive | Size | SHA-256 |');
    lines.push('| --- | --- | --- | --- |');
    for (const asset of cliAssets) {
      const dlUrl = `${repoUrl}/releases/download/${opts.tag}/${asset.name}`;
      const sizeStr = `${formatMiB(asset.size)} (${formatBytes(asset.size)} B)`;
      const shaCell = asset.sha256 ? `\`${asset.sha256.slice(0, 16)}…\`` : 'See `SHA256SUMS.txt`';
      lines.push(`| ${platformLabel(asset.name)} | [\`${asset.name}\`](${dlUrl}) | ${sizeStr} | ${shaCell} |`);
    }
    lines.push('');
    lines.push(
      `Verify downloads against [\`SHA256SUMS.txt\`](${repoUrl}/releases/download/${opts.tag}/SHA256SUMS.txt): \`sha256sum -c SHA256SUMS.txt\`.`,
    );
  } else {
    lines.push('See the release assets below and verify downloads against `SHA256SUMS.txt`.');
  }
  lines.push('');

  // 3. Opt-in clean-room AI models
  lines.push(`### Opt-In Clean-Room AI Layout Models ([\`${modelTag}\`](${modelReleaseUrl}))`);
  lines.push('');
  lines.push(
    'ONNX layout detection weights are distributed separately from git and loaded strictly on demand inside `pave-lens` via `onnxruntime-web` (zero server uploads, `MPL-2.0` architecture trained on DocLayNet v1.2 `CDLA-Permissive-1.0` + procedural `MPL-2.0` synthetic PDFs):',
  );
  lines.push('');
  if (onnxAssets.length > 0) {
    lines.push('| Model Asset | Size | Held-Out Metrics | Notes |');
    lines.push('| --- | --- | --- | --- |');
    for (const asset of onnxAssets) {
      const dlUrl =
        asset.url || `${repoUrl}/releases/download/${modelTag}/${asset.name}`;
      const meta = KNOWN_MODEL_NOTES[asset.name];
      const sizeCell = meta
        ? `${formatMiB(asset.size)} (${meta.gzip} gzip)`
        : `${formatMiB(asset.size)} (${formatBytes(asset.size)} B)`;
      const metricsCell = meta ? meta.metrics : 'See `MODEL_CARD.md`';
      const notesCell = meta ? meta.notes : 'Clean-room ONNX model';
      lines.push(`| [\`${asset.name}\`](${dlUrl}) | ${sizeCell} | ${metricsCell} | ${notesCell} |`);
    }
    lines.push('');
    lines.push(
      `Full model card and checksums: [\`MODEL_CARD.md\`](${repoUrl}/releases/download/${modelTag}/MODEL_CARD.md) · [\`SHA256SUMS.txt\`](${repoUrl}/releases/download/${modelTag}/SHA256SUMS.txt).`,
    );
  }
  lines.push('');

  // 4. Changelog
  if (opts.changelogFile && fs.existsSync(opts.changelogFile)) {
    const body = readUtf8(opts.changelogFile).trim();
    if (body) {
      lines.push(body);
      lines.push('');
    }
  }

  return `${lines.join('\n').trimEnd()}\n`;
}

const opts = parseArgs(process.argv.slice(2));
const markdown = buildMarkdown(opts);
if (opts.out) {
  fs.writeFileSync(opts.out, markdown, 'utf8');
  console.log(`Wrote release notes for ${opts.tag} to ${opts.out} (${markdown.length} chars)`);
} else {
  process.stdout.write(markdown);
}
