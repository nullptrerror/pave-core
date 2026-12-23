# pave-core

Pure Rust and WebAssembly PDF/UA-1 (ISO 14289-1), PDF/UA-2 (ISO 14289-2), Matterhorn Protocol, and WCAG 2.x accessibility engine.

`pave-core` parses PDF structure trees, fonts, content streams, colour spaces, transparency groups, soft masks, and WCAG 2.1/2.2 contrast ratios with `#![forbid(unsafe_code)]` across all workspace crates, producing deterministic JSON reports byte-identical between native and WebAssembly builds.

## Deliverables

- **Rust library (`pave-core`):** embeddable scanner with extensible `ScanHooks` trait (`crates/pave-core`).
- **Command-line tool (`pave`, crate `pave-cli`):** standalone CLI binary that writes JSON reports or a short text summary (`crates/pave-cli`).
- **WebAssembly package (`@nxf/pave-core`):** browser and Node ESM WebAssembly bindings (`crates/pave-wasm`).
- **Opt-in AI layout detection weights:** clean-room ONNX models (`pave-ai-clean-v1-fp16w.onnx` / `int8w`, trained on permissively licensed public datasets) are distributed separately via [GitHub Releases (`models-v1`)](https://github.com/nullptrerror/pave-core/releases/tag/models-v1); no model binaries are stored in git.

## Quick Start

```sh
# Format, lint, test, and dependency audit
cargo fmt --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
cargo deny check

# Build the native CLI
cargo build --release -p pave-cli
./target/release/pave path/to/document.pdf --text

# Build the @nxf/pave-core WebAssembly package
wasm-pack build crates/pave-wasm --target web --release --out-dir pkg
node scripts/prepare-npm-pkg.mjs --pkg-dir crates/pave-wasm/pkg
```

## Command line

```sh
pave document.pdf                    # JSON report on standard output
pave document.pdf -o report.json     # JSON report in a file
pave document.pdf --text             # short summary for people
pave document.pdf --check pdfua      # exit code 2 unless the file passes PDF/UA
```

| Exit code | Meaning |
| --- | --- |
| 0 | The file was scanned. With `--check`, it has no failure and no unfinished check for the standards given. |
| 1 | The file cannot be scanned, the report cannot be written, or an option is wrong. |
| 2 | With `--check`: the file fails one of the standards, or could not be fully checked for it. |

`pave --help` lists all options. The wording of the text summary may change, so scripts should read the JSON report.

## PDF/UA-1 or PDF/UA-2

A file whose metadata says that it is PDF/UA-2 (`pdfuaid:part` is 2) is checked against PDF/UA-2, and any other file against PDF/UA-1. In a report about PDF/UA-2, `results.pdfuaPart` is 2, and `references` names clauses of ISO 14289-2.

## Reading a report

Each entry in `issues` names one problem and lists where it occurs:

```json
{
  "id": "heading-levels/skipped",
  "caption": "Heading is more than one level below the heading before it",
  "status": "failed",
  "standards": ["pdfua"],
  "references": ["ISO 14289-1:2014, 7.4.2", "Matterhorn 14-003"],
  "occurrenceCount": 1,
  "pages": { "1": 1 },
  "occurrences": [
    {
      "pageNumber": 1,
      "bounds": { "left": 72.0, "bottom": 617.2, "right": 156.0, "top": 631.2 },
      "context": "Heading jumped from H1 to H3"
    }
  ]
}
```

- `id` is `<rule>/<finding>`. Match on it in scripts; captions may be reworded.
- `status` is `failed`, `warning`, or `not-checked`. A warning asks a person to look and fails nothing. `not-checked` says that something could not be checked, which is no fault of the document for all we know. [docs/limits.md](docs/limits.md) lists when that happens.
- `standards` says which results the finding counts for: `pdfua`, `wcag`, or `quality`. A file can break PDF/UA and still pass WCAG, as with a skipped heading level.
- `references` lists the clauses that the rule comes from. A finding that counts as a WCAG failure names the success criterion that it breaks. The full list of rules is in [`issues.rs`](crates/pave-core/src/issues.rs).

`results` holds one result for each standard. Its `status` is the first of these that one of its findings has: `failed`, `not-checked`, `warning`, and otherwise `passed`. So a file only passes a standard if every check for it could be finished. `scan.engineCompleted` is `false` if any check of the scan was not finished, and `scan.errors` says what was left out.

See [docs/release.md](docs/release.md) for the release and distribution workflow (npm trusted publishing with provenance, GitHub Releases CLI binaries, and crates.io prerequisites).

## Licence

Copyright 2026 Matias Miranda Noriega (NullPtrError). Licensed under the [Mozilla Public License 2.0](LICENSE) (`MPL-2.0`). Vendored libraries under `vendor/` keep their own upstream licences and patch notes (`PATCHES.md`).
