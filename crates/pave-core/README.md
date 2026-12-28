# pave-core

Checks the accessibility of PDFs in Rust: PDF/UA-1 (ISO 14289-1), PDF/UA-2 (ISO 14289-2) and WCAG 2.2. It reads the structure tree, the fonts and what the pages paint, and lists each problem with its place and the clause of the standard behind it.

It takes the bytes of a file and returns a report. It reads and writes no files and sends nothing over the network. No file should make it panic or use memory without a limit. The crate has no `unsafe` code of its own.

## Usage

```sh
cargo add pave-core
```

```rust,no_run
use pave_core::Scanner;

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let bytes = std::fs::read("document.pdf")?;
    let report = Scanner::scan_bytes(&bytes, "document.pdf", None)?;

    println!("PDF/UA: {}", report.results.pdfua.status);
    println!("WCAG: {}", report.results.wcag.status);
    for issue in &report.issues {
        println!("{} ({}): {}", issue.id, issue.occurrence_count, issue.caption);
    }
    Ok(())
}
```

`Scanner::scan_bytes` fails if the file cannot be read as a PDF. If only a part of it could not be checked, there is a report, `report.scan.engine_completed` is `false`, and `report.scan.errors` says what is missing.

`ScanReport` can be written as JSON with `serde`, which is what the command line program `pave` does. [Reading a report](https://github.com/nullptrerror/pave-core/blob/main/docs/report.md) explains its fields.

A program can check only a part of WCAG. `report.results.wcag.coverage` lists the criteria that still need a person.

## Counts by page

To keep issue groups and counts while skipping individual locations and previews,
return `false` from `ScanHooks::wants_locations`. This saves memory on files with
many findings. The returned report has `detail` set to `"counts"` and empty
`occurrences` arrays. Read `occurrence_count` for the total and `pages` for counts
by page.

```rust,no_run
use pave_core::{ScanHooks, Scanner};

struct Counts;
impl ScanHooks for Counts {
    fn wants_locations(&self) -> bool {
        false
    }
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let bytes = std::fs::read("document.pdf")?;
    let report = Scanner::scan_bytes_with_hooks(&bytes, "document.pdf", None, &Counts)?;
    for issue in report.issues {
        println!("{} {}", issue.id, issue.occurrence_count);
    }
    Ok(())
}
```

## Features

`cjk` is on by default. It has the predefined character maps for Chinese, Japanese and Korean fonts (650 KB). Without them, some text in such fonts cannot be read, so keep the feature if you scan files from other people.

## Other packages

| For | |
| --- | --- |
| Browser, without an installation | [pave.nxf.ai](https://pave.nxf.ai) |
| Command line | [`pave-cli`](https://crates.io/crates/pave-cli) |
| JavaScript | [`@nxf/pave-core`](https://www.npmjs.com/package/@nxf/pave-core) |

## More

- [All findings and how to fix them](https://github.com/nullptrerror/pave-core/blob/main/docs/findings.md)
- [What the ADA, Section 508 and EN 301 549 ask for](https://github.com/nullptrerror/pave-core/blob/main/docs/laws.md)
- [What limits a scan has](https://github.com/nullptrerror/pave-core/blob/main/docs/limits.md)
- [How often the results are right](https://github.com/nullptrerror/pave-core/blob/main/docs/accuracy.md)
- [Send a PDF with a wrong result](https://github.com/nullptrerror/pave-core/issues/new?template=1-pdf.yml)
- [What changed in each version](https://github.com/nullptrerror/pave-core/blob/main/CHANGELOG.md)

## Licence

Copyright 2026 Matias Miranda Noriega (NullPtrError). Licensed under MPL-2.0.
