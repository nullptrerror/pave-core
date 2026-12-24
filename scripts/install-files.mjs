#!/usr/bin/env node
// Copyright 2026 Matias Miranda Noriega (NullPtrError)
// SPDX-License-Identifier: MPL-2.0

// Writes the files that Homebrew and Scoop install `pave` with, for a version that is released:
// Formula/pave.rb and bucket/pave.json. They have the checksums of the archives, so they can only be
// written after the release.
//
//   node scripts/install-files.mjs <version>

import { writeFileSync } from 'node:fs';

const REPOSITORY = 'https://github.com/nullptrerror/pave-core';
const HOMEPAGE = 'https://pave.nxf.ai';
const DESCRIPTION = 'Checks the accessibility of PDFs with PDF/UA and WCAG 2.2';

const version = process.argv[2]?.replace(/^v/, '');
if (!/^\d+\.\d+\.\d+$/.test(version)) throw new Error('usage: install-files.mjs <version>');

const releases = `${REPOSITORY}/releases/download/v${version}`;
const response = await fetch(`${releases}/SHA256SUMS.txt`);
if (!response.ok) throw new Error(`There is no release ${version}: ${response.status}`);
const archives = (await response.text())
  .trim()
  .split('\n')
  .map((line) => line.trim().split(/\s+\*?/, 2))
  .map(([sha256, name]) => ({ sha256, url: `${releases}/${name}` }));

/** The archive for a system. Only those that are `optional` may be missing. */
function archive(target, { optional = false } = {}) {
  const found = archives.find(({ url }) => target.test(url));
  if (!found && !optional) throw new Error(`The release has no archive for ${target}`);
  return found;
}

const mac = { arm: archive(/aarch64-apple/), intel: archive(/x86_64-apple/) };
const linux = {
  arm: archive(/aarch64-unknown-linux-gnu/, { optional: true }),
  intel: archive(/x86_64-unknown-linux-gnu/),
};
const windows = {
  '64bit': archive(/x86_64-pc-windows/),
  arm64: archive(/aarch64-pc-windows/, { optional: true }),
};

const system = (name, { arm, intel }) => {
  const processor = (kind, { url, sha256 }) => `    on_${kind} do
      url "${url}"
      sha256 "${sha256}"
    end`;
  const parts = [arm && processor('arm', arm), processor('intel', intel)].filter(Boolean);
  return `  on_${name} do\n${parts.join('\n')}\n  end`;
};

const formula = `# Written by scripts/install-files.mjs.
class Pave < Formula
  desc "${DESCRIPTION}"
  homepage "${HOMEPAGE}"
  version "${version}"
  license "MPL-2.0"

${system('macos', mac)}

${system('linux', linux)}

  def install
    bin.install "pave"
    prefix.install "THIRD-PARTY-LICENSES.txt"
  end

  test do
    assert_match version.to_s, shell_output("#{bin}/pave --version")
  end
end
`;

const architecture = Object.fromEntries(
  Object.entries(windows)
    .filter(([, found]) => found)
    .map(([name, { url, sha256 }]) => [name, { url, hash: sha256 }]),
);
const manifest = {
  version,
  description: DESCRIPTION,
  homepage: HOMEPAGE,
  license: 'MPL-2.0',
  architecture,
  bin: 'pave.exe',
};

writeFileSync(new URL('../Formula/pave.rb', import.meta.url), formula);
writeFileSync(new URL('../bucket/pave.json', import.meta.url), `${JSON.stringify(manifest, null, 4)}\n`);
console.log(`Homebrew and Scoop install ${version}.`);
