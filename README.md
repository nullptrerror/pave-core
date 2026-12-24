# PAVE

[![Version on crates.io](https://img.shields.io/crates/v/pave-core?label=crates.io)](https://crates.io/crates/pave-core)
[![Version on npm](https://img.shields.io/npm/v/%40nxf%2Fpave-core?label=npm)](https://www.npmjs.com/package/@nxf/pave-core)
[![Documentation on docs.rs](https://img.shields.io/docsrs/pave-core?label=docs.rs)](https://docs.rs/pave-core)
[![Checks of the main branch](https://github.com/nullptrerror/pave-core/actions/workflows/ci.yml/badge.svg?branch=main)](https://github.com/nullptrerror/pave-core/actions/workflows/ci.yml)
[![Licence: MPL-2.0](https://img.shields.io/badge/licence-MPL--2.0-blue)](LICENSE)

PAVE checks whether people with disabilities can use a PDF, for example with a screen reader. It tests the file against PDF/UA-1 (ISO 14289-1) or PDF/UA-2 (ISO 14289-2) and against WCAG 2.2 AA, and lists each problem with its place on the page and the clause of the standard behind it.

**Try it in your browser: [pave.nxf.ai](https://pave.nxf.ai).** The file never leaves your computer.

## Get it

| For | | Guide |
| --- | --- | --- |
| Browser, without an installation | [pave.nxf.ai](https://pave.nxf.ai) | |
| Command line | Homebrew, Scoop, Docker, `pip install pave-cli`, `cargo binstall pave-cli`, or a program from the [releases](https://github.com/nullptrerror/pave-core/releases/latest) | [pave](crates/pave-cli/README.md#installation) |
| GitHub Actions | `uses: nullptrerror/pave-core@v0.3.1` | [In GitHub Actions](crates/pave-cli/README.md#in-github-actions) and [Marketplace](https://github.com/marketplace/actions/check-the-accessibility-of-pdfs-with-pave) |
| JavaScript, in browsers and Node.js | `npm install @nxf/pave-core` | [@nxf/pave-core](crates/pave-wasm/README.md) |
| Rust | `cargo add pave-core` | [pave-core](crates/pave-core/README.md) and [docs.rs](https://docs.rs/pave-core) |

All of them have the same checks and write the same report. [CHANGELOG.md](CHANGELOG.md) lists what is new in each version, and the [releases](https://github.com/nullptrerror/pave-core/releases) have it together with the programs.

## Example

```sh
pave document.pdf --text             # short summary for people
pave document.pdf -o report.json     # full report
pave docs/*.pdf --check pdfua        # exit code 2 if one of the files fails PDF/UA
```

## What it checks

- **Structure:** headings, lists, tables, figures, formulas, links, notes and form fields, the order in which they are read, and content without a tag.
- **Text:** languages, fonts, and whether the letters can be read out at all.
- **Sight:** the contrast of text as the page shows it, with colour spaces, transparency, pictures and gradients.
- **Document:** title, metadata, bookmarks, security settings, scripts and time limits.

A program cannot judge everything. It can tell that a picture has a description, but not whether the description is right. The report lists which WCAG criteria still need a person.

## Documents

| | |
| --- | --- |
| [Reading a report](docs/report.md) | The fields of a report and what a result means |
| [Limits](docs/limits.md) | What is not checked, and when a list is not complete |
| [Accuracy](docs/accuracy.md) | How often the results agree with two public sets of test files |
| [Benchmark](docs/benchmark.md) | Time and memory |
| [Contrast](docs/contrast.md) | How the contrast of text is measured |
| [Release](docs/release.md) | How a version is published |

## Related projects

- [pave-lens](https://github.com/nullptrerror/pave-lens) is the source of [pave.nxf.ai](https://pave.nxf.ai). It shows the pages with a box around each finding.
- [Models for page layout](https://github.com/nullptrerror/pave-core/releases/tag/models-v1) can be loaded in pave-lens to find headings, tables and other parts on the picture of a page. They are optional, and the scan does not use them.

## Help and contribute

Wrong results are the most useful thing to hear about: [open an issue](https://github.com/nullptrerror/pave-core/issues/new/choose). [CONTRIBUTING.md](CONTRIBUTING.md) says how to build and test the project, and [SECURITY.md](SECURITY.md) how to report a file that crashes or blocks a scan.

## Licence

Copyright 2026 Matias Miranda Noriega (NullPtrError). Licensed under the [Mozilla Public License 2.0](LICENSE) (`MPL-2.0`). Vendored libraries under `vendor/` keep their own upstream licences and patch notes (`PATCHES.md`). The npm package and the archives with the programs contain `THIRD-PARTY-LICENSES.txt`, with the licences of all libraries in them.
