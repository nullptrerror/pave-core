# PAVE: accessibility checker for PDFs

[![Checks of the main branch](https://github.com/nullptrerror/pave-core/actions/workflows/ci.yml/badge.svg?branch=main)](https://github.com/nullptrerror/pave-core/actions/workflows/ci.yml)
[![Version on crates.io](https://img.shields.io/crates/v/pave-core?label=crates.io&logo=rust)](https://crates.io/crates/pave-core)
[![Version on npm](https://img.shields.io/npm/v/%40nxf%2Fpave-core?label=npm&logo=npm)](https://www.npmjs.com/package/@nxf/pave-core)
[![Version on PyPI](https://img.shields.io/pypi/v/pave-cli?label=PyPI&logo=pypi&logoColor=white)](https://pypi.org/project/pave-cli/)
[![Image for Docker](https://img.shields.io/badge/Docker-ghcr.io-2496ed?logo=docker&logoColor=white)](https://github.com/nullptrerror/pave-core/pkgs/container/pave)
[![Action in the GitHub Marketplace](https://img.shields.io/badge/GitHub_Action-Marketplace-2088ff?logo=githubactions&logoColor=white)](https://github.com/marketplace/actions/check-the-accessibility-of-pdfs-with-pave)
[![Documentation on docs.rs](https://img.shields.io/docsrs/pave-core?label=docs.rs)](https://docs.rs/pave-core)
[![Licence: MPL-2.0](https://img.shields.io/badge/licence-MPL--2.0-blue)](LICENSE)

[![Checks PDF/UA-1 and PDF/UA-2](https://img.shields.io/badge/PDF%2FUA-1_and_2-6f42c1)](docs/laws.md)
[![Checks WCAG 2.2 AA, which includes 2.1 AA](https://img.shields.io/badge/WCAG-2.2_AA-6f42c1)](docs/laws.md)
[![For the ADA and Section 508](https://img.shields.io/badge/ADA-Section_508-6f42c1)](docs/laws.md)
[![Files are never uploaded](https://img.shields.io/badge/files-never_uploaded-2ea44f)](https://pave.nxf.ai)

PAVE checks whether people with disabilities can use a PDF, for example with a screen reader. It tests the file against PDF/UA-1 (ISO 14289-1) or PDF/UA-2 (ISO 14289-2) and against WCAG 2.2 AA, and lists each problem with its place on the page, the clause of the standard behind it, and [how to fix it](docs/findings.md). It is free and open source.

**Try it in your browser: [pave.nxf.ai](https://pave.nxf.ai).** The file never leaves your computer.

[![The website shows a page of a PDF with a box around each problem, and a list of them beside it](https://raw.githubusercontent.com/nullptrerror/pave-lens/main/docs/viewer.png)](https://pave.nxf.ai)

## Why it exists

A check of a PDF should be quick, and its result should not depend on where you run it. PAVE is one library for browsers, servers, build systems and the command line, with the same report in all of them. It is open source so that the people who use it can maintain it together. [Every kind of help](#help-and-contribute) is welcome, and much of it needs no code.

## Get it

| For | | Guide |
| --- | --- | --- |
| Browser, without an installation | [pave.nxf.ai](https://pave.nxf.ai) | |
| Command line | Homebrew, Scoop, Docker, `pip install pave-cli`, `cargo binstall pave-cli`, or a program from the [releases](https://github.com/nullptrerror/pave-core/releases/latest) | [pave](crates/pave-cli/README.md#installation) |
| GitHub Actions | `uses: nullptrerror/pave-core@v0.4.1` | [In GitHub Actions](crates/pave-cli/README.md#in-github-actions) and [Marketplace](https://github.com/marketplace/actions/check-the-accessibility-of-pdfs-with-pave) |
| JavaScript, in browsers and Node.js | `npm install @nxf/pave-core` | [@nxf/pave-core](crates/pave-wasm/README.md) |
| Rust | `cargo add pave-core` | [pave-core](crates/pave-core/README.md) and [docs.rs](https://docs.rs/pave-core) |

All of them have the same checks and write the same report. [CHANGELOG.md](CHANGELOG.md) lists what is new in each version, and the [releases](https://github.com/nullptrerror/pave-core/releases) have it together with the programs.

## Example

```sh
pave document.pdf --text             # short summary for people
pave document.pdf --counts --minify  # JSON with groups and counts by page
pave document.pdf -o report.json     # full report
pave docs --check pdfua              # exit code 2 if a PDF in this folder fails PDF/UA
```

Your PDFs have problems already? [A baseline](crates/pave-cli/README.md#starting-with-files-that-are-not-right-yet) keeps what is known, so that a check only fails if something new comes.

## What it checks

- **Structure:** headings, lists, tables, figures, formulas, links, notes and form fields, the order in which they are read, and content without a tag.
- **Text:** languages, fonts, and whether the letters can be read out at all.
- **Sight:** the contrast of text as the page shows it, with colour spaces, transparency, pictures and gradients.
- **Document:** title, metadata, bookmarks, security settings, scripts and time limits.

This covers what a program can check for the ADA (WCAG 2.1 AA), Section 508 and EN 301 549. [Laws and standards](docs/laws.md) says which of them asks for what.

A program cannot judge everything. It can tell that a picture has a description, but not whether the description is right. The report lists which WCAG criteria still need a person.

## Documents

| | |
| --- | --- |
| [Findings and how to fix them](docs/findings.md) | All problems that PAVE finds, and what to do about each |
| [Laws and standards](docs/laws.md) | ADA, Section 508, EN 301 549 and PDF/UA |
| [For AI assistants](docs/assistants.md) | When PAVE fits, how to run it, and how to report a problem |
| [Reading a report](docs/report.md) | The fields of a report and what a result means |
| [Coverage](docs/coverage.md) | Every way in which a file can break PDF/UA-1, and every criterion of WCAG 2.2 AA, with the findings that PAVE has for it, or that it has none |
| [Limits](docs/limits.md) | What is not checked, and when a list is not complete |
| [Accuracy](docs/accuracy.md) | How often the results agree with two public sets of test files, and with veraPDF on about 500 real documents, how many of the warnings are right that no other program has, what PAVE misses on real pages and what veraPDF says about the same mistakes, how that changed, and what is still wrong |
| [Speed](docs/speed.md) | Time and memory of each version, and of veraPDF, for the same real documents on the same computer |
| [Contrast](docs/contrast.md) | How the contrast of text is measured |
| [Release](docs/release.md) | How a version is published |

## Related projects

- [pave-lens](https://github.com/nullptrerror/pave-lens) is the source of [pave.nxf.ai](https://pave.nxf.ai). It shows the pages with a box around each finding.
- [Models for page layout](https://github.com/nullptrerror/pave-core/releases/tag/models-v1) can be loaded in pave-lens to find headings, tables and other parts on the picture of a page. They are optional, and the scan does not use them.

## Help and contribute

**Do you have a PDF that PAVE judges wrongly, or a finding that you cannot solve? [Send it](https://github.com/nullptrerror/pave-core/issues/new?template=1-pdf.yml).** You do not need to know the cause. Issues are public, so please send no file with personal content.

You can also [add a PDF to the tests](fixtures/submitted/README.md) without writing any code, [look at a page](CONTRIBUTING.md#look-at-a-page) and say whether a finding is right or what is missing, or take one of the files that [PAVE still judges wrongly](docs/accuracy.md#what-is-not-right-yet). [CONTRIBUTING.md](CONTRIBUTING.md) says how to build and test the project, and [SECURITY.md](SECURITY.md) how to report a file that crashes or blocks a scan.

If your project checks its PDFs with PAVE, you can show it: [![PDFs checked with PAVE](https://img.shields.io/badge/PDFs_checked_with-PAVE-6f42c1)](https://pave.nxf.ai)

```markdown
[![PDFs checked with PAVE](https://img.shields.io/badge/PDFs_checked_with-PAVE-6f42c1)](https://pave.nxf.ai)
```

## Licence

Copyright 2026 Matias Miranda Noriega (NullPtrError). Licensed under the [Mozilla Public License 2.0](LICENSE) (`MPL-2.0`). Vendored libraries under `vendor/` keep their own upstream licences and patch notes (`PATCHES.md`). The npm package and the archives with the programs contain `THIRD-PARTY-LICENSES.txt`, with the licences of all libraries in them.
