# pave-core

Pure Rust and WebAssembly PDF/UA-1 (ISO 14289-1), PDF/UA-2 (ISO 14289-2), Matterhorn Protocol, and WCAG 2.x accessibility engine.

`pave-core` parses PDF structure trees, fonts, content streams, colour spaces, transparency groups, soft masks, and WCAG 2.1/2.2 contrast ratios with `#![forbid(unsafe_code)]` across all workspace crates, producing JSON reports that are the same from the native and WebAssembly builds ([with two exceptions](#comparing-reports)).

## Deliverables

- **Rust library (`pave-core`):** embeddable scanner with extensible `ScanHooks` trait (`crates/pave-core`).
- **Command-line tool (`pave`, crate `pave-cli`):** standalone CLI binary that writes JSON reports or a short text summary (`crates/pave-cli`).
- **WebAssembly package (`@nxf/pave-core`):** browser and Node ESM WebAssembly bindings (`crates/pave-wasm`).
- **Opt-in AI layout detection weights:** clean-room ONNX models (`pave-ai-clean-v1-fp16w.onnx` / `int8w`, trained on permissively licensed public datasets) are distributed separately via [GitHub Releases (`models-v1`)](https://github.com/nullptrerror/pave-core/releases/tag/models-v1); no model binaries are stored in git.

## Installation

| For | |
| --- | --- |
| Browser, without an installation | [pave.nxf.ai](https://pave.nxf.ai) |
| Command line | `cargo install pave-cli`, or a program from the [releases](https://github.com/nullptrerror/pave-core/releases) |
| JavaScript | `npm install @nxf/pave-core`, with [examples](crates/pave-wasm/README.md) |
| Rust | `cargo add pave-core` |

[CHANGELOG.md](CHANGELOG.md) lists what changed in each version.

## Build from source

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
pave docs/*.pdf --check wcag         # the same for several files, with a line about each
```

| Exit code | Meaning |
| --- | --- |
| 0 | All files were scanned. With `--check`, none of them has a failure or an unfinished check for the standards given. |
| 1 | A file cannot be scanned, the report cannot be written, or an option is wrong. |
| 2 | With `--check`: a file fails one of the standards, or could not be fully checked for it. |

### Checking many files

With several files, `--check` writes a line for each file instead of a report. A line has the result, the path, and the standards that are not met, with tabs between them:

```text
passed	docs/guide.pdf
failed	docs/report.pdf	pdfua: failed, wcag: failed
not-checked	docs/scan.pdf	pdfua: not-checked
error	docs/broken.pdf	Scan error: The file cannot be read as a PDF: ...
```

The exit code is 0 only if all files passed. For example, this step of a GitHub Actions workflow fails if one of them does not:

```yaml
- name: Check the PDF files
  shell: bash
  run: |
    shopt -s globstar nullglob
    files=(docs/**/*.pdf)
    if [ ${#files[@]} -gt 0 ]; then pave "${files[@]}" --check pdfua --check wcag; fi
```

To get the reports of many files, use `--batch`. Its `ok` only means that a report was written, not that the file passed.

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
      "context": "Heading jumped from H1 to H3",
      "element": { "path": "Document/H3", "objectNumber": 10 }
    }
  ]
}
```

- `id` is `<rule>/<finding>`. Match on it in scripts; captions may be reworded.
- `status` is `failed`, `warning`, or `not-checked`. A warning asks a person to look and fails nothing. `not-checked` says that something could not be checked, which is no fault of the document for all we know. [docs/limits.md](docs/limits.md) lists when that happens.
- `standards` says which results the finding counts for: `pdfua`, `wcag`, or `quality`. A file can break PDF/UA and still pass WCAG, as with a skipped heading level.
- `references` lists the clauses that the rule comes from. A finding that counts as a WCAG failure names the success criterion that it breaks, with its level. The full list of rules is in [`issues.rs`](crates/pave-core/src/issues.rs).
- `occurrences` lists the places of the finding. `bounds` is a box in points on the page `pageNumber`, from the lower left corner. `element` names the structure element that the finding is about by its path and the number of its object in the file. If the element is on several pages, `element.otherPages` has its box on each of the others. [docs/limits.md](docs/limits.md#what-a-report-lists) says when a list is not complete.

`results` holds one result for each standard. Its `status` is the first of these that one of its findings has: `failed`, `not-checked`, `warning`, and otherwise `passed`. So a file only passes a standard if every check for it could be finished. `scan.engineCompleted` is `false` if any check of the scan was not finished, and `scan.errors` says what was left out.

### Comparing reports

Every scan of a file gives the same report. What `pave --minify` prints is the same, byte for byte, as what `scan_pdf_json` returns in WebAssembly, except for two fields:

- `scan.durationSeconds` is the time that the scan took.
- `document.path` is the path that the command line was given. A report from WebAssembly has none.

Set the first to 0 and remove the second before you compare or hash reports. The continuous integration of this repository does the same.

### What a WCAG result means

`results.wcag` is about the version and level that it names: WCAG 2.2 AA. That includes WCAG 2.1 AA. (Version 2.2 only dropped criterion 4.1.1, which W3C now counts as always met.) What goes beyond this level, such as the enhanced contrast of level AAA, is a warning under `quality`.

`passed` means that no rule found a failure. It does not mean that the document conforms, because no program can judge every criterion. `coverage` lists all 55 criteria by what happened to them:

```json
"wcag": {
  "status": "passed",
  "version": "2.2",
  "level": "AA",
  "counts": { "passed": 17, "warned": 0, "failed": 0 },
  "coverage": {
    "partlyChecked": ["1.3.1", "1.3.2", "1.4.3", "2.4.2", "3.1.1", "3.1.2"],
    "nothingToCheck": ["1.1.1", "1.4.1", "2.4.3", "2.4.4", "3.2.1", "4.1.2"],
    "notChecked": ["1.2.1", "1.2.2", "..."]
  }
}
```

- `partlyChecked`: rules looked at something that the criterion is about. A person has to judge the rest, such as whether an alternative text says what a picture shows.
- `nothingToCheck`: there are rules for the criterion, but they found nothing in the document that it is about, such as a form field.
- `notChecked`: nothing was checked. There is no rule for the criterion, or the scan could not be finished. The rules for 1.3.2, 1.4.1 and 1.4.11 each look at one thing: tagged texts below each other, links within a text, and form fields. These criteria are also here if the document has no such thing.

[docs/accuracy.md](docs/accuracy.md) says how often the results agree with two public sets of test files.

See [docs/release.md](docs/release.md) for the release and distribution workflow (npm trusted publishing with provenance, GitHub Releases CLI binaries, and crates.io prerequisites).

## Licence

Copyright 2026 Matias Miranda Noriega (NullPtrError). Licensed under the [Mozilla Public License 2.0](LICENSE) (`MPL-2.0`). Vendored libraries under `vendor/` keep their own upstream licences and patch notes (`PATCHES.md`). The npm package and the archives with the programs contain `THIRD-PARTY-LICENSES.txt`, with the licences of all libraries in them.
