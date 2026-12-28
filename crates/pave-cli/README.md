# pave

A command line program that checks the accessibility of PDFs: PDF/UA-1 (ISO 14289-1), PDF/UA-2 (ISO 14289-2) and WCAG 2.2. It sends nothing over the network. To try it without an installation, open [pave.nxf.ai](https://pave.nxf.ai).

## Installation

| With | |
| --- | --- |
| [Homebrew](https://brew.sh), macOS and Linux | `brew tap nullptrerror/pave https://github.com/nullptrerror/pave-core`<br>`brew install nullptrerror/pave/pave` |
| [Scoop](https://scoop.sh), Windows | `scoop bucket add pave https://github.com/nullptrerror/pave-core`<br>`scoop install pave/pave` |
| [pip](https://pypi.org/project/pave-cli/), for all systems | `pip install pave-cli` |
| [cargo-binstall](https://github.com/cargo-bins/cargo-binstall) | `cargo binstall pave-cli` |
| [Docker](https://www.docker.com), for the PDFs in the current folder | `docker run --rm -v "$PWD:/work:ro" ghcr.io/nullptrerror/pave document.pdf` |
| Rust, which builds it | `cargo install pave-cli` |
| Nothing | Unpack a program from the [releases](https://github.com/nullptrerror/pave-core/releases/latest): Windows, macOS and Linux, each for x86-64 and ARM |

The programs for Linux run on systems since 2018, such as Debian 10 and Red Hat Enterprise Linux 8. For Alpine and others without glibc, take the archive with `musl` in its name. It runs anywhere, but takes longer to scan.

The programs are not signed, so Windows and macOS may warn about a download.

## Usage

```sh
pave document.pdf                    # JSON report on standard output
pave document.pdf -o report.json     # JSON report in a file
pave document.pdf --text             # short summary for people
pave document.pdf --counts --minify  # JSON with groups and counts by page
pave document.pdf --check pdfua      # exit code 2 unless the file passes PDF/UA
pave docs/*.pdf --check wcag         # the same for several files, with a line about each
```

| Exit code | Meaning |
| --- | --- |
| 0 | All files were scanned. With `--check`, none of them has a failure or an unfinished check for the standards given. |
| 1 | A file cannot be scanned, the report cannot be written, or an option is wrong. |
| 2 | With `--check`: a file fails one of the standards, or could not be fully checked for it. |

Use `--counts` for a smaller JSON report. It keeps every check, issue group,
reference and count by page. The `occurrences` arrays are empty, so use a full
report when you need examples or exact locations. It works with `--minify`,
`--batch`, and a single file with `--check`. It cannot be combined with `--text`.

## Checking many files

With several files, `--check` writes a line for each file instead of a report. A line has the result, the path, and the standards that are not met, with tabs between them:

```text
passed	docs/guide.pdf
failed	docs/report.pdf	pdfua: failed, wcag: failed
not-checked	docs/scan.pdf	pdfua: not-checked
error	docs/broken.pdf	Scan error: The file cannot be read as a PDF: ...
```

The exit code is 0 only if all files passed.

## Getting a report for each file

Use `--batch --jsonl` to scan many files in one process without saving reports
to disk. Give one plain UTF-8 path per line on standard input, without quotes
or tabs. Spaces in a path are fine.

```sh
printf '%s\n' docs/guide.pdf 'docs/annual report.pdf' | pave --batch --jsonl --counts
```

Read one compact JSON object per line from standard output, in input order.
Each answer is flushed before the next request. If using pipes, read each
answer as you go so that a large report cannot block the writer.

- When `ok` is `true`, `report` contains the usual [JSON report](https://github.com/nullptrerror/pave-core/blob/main/docs/report.md).
  Check `report.scan.engineCompleted` and the status of each standard under
  `report.results`. A report can contain failures or incomplete checks.
- When `ok` is `false`, `error` explains the problem. Blank lines and lines
  with tabs also get an error. The next request can still succeed.

To write reports to disk, use `--batch` without `--jsonl`. Send the input
and output paths on one line separated by a tab. Blank lines are skipped.
Each response gives `ok` or `error`, elapsed milliseconds, and on error a
message, separated by tabs. Use a separate destination for each report.
Existing reports are overwritten. PAVE refuses to write a report over its
own input PDF, including through a hard link.

Both batch modes accept `--counts` and limit each input line to 256 KiB
excluding LF or CRLF. The process exits with code 0 after processing all
requests, even if individual rows failed. Check every response. A failure
to read standard input or write standard output exits with code 1.

`pave --help` lists all options. The wording of the text summary may change, so scripts should read the JSON report.

## In GitHub Actions

The action is in the [GitHub Marketplace](https://github.com/marketplace/actions/check-the-accessibility-of-pdfs-with-pave). This step fails if one of the files does not meet the standards. It lists the results in the summary of the job, and the findings of these files in the log:

```yaml
- uses: nullptrerror/pave-core@v0.4.0
  with:
    files: |
      docs/**/*.pdf
      !docs/drafts/**
    standards: pdfua wcag
```

| Input | |
| --- | --- |
| `files` | Names and patterns, one on each line. A line with `!` leaves files out. A pattern without a file is an error, so that a wrong path does not look like a success. |
| `standards` | What each file has to meet: `pdfua`, `wcag` or `quality`. Without this input, it is `pdfua wcag`. |
| `version` | The version of `pave`. Without this input, it is the version of the action. |

The outputs `passed` and `failed` are numbers of files. Later steps can use the program `pave`, and without `files` the action only installs it. It runs on Linux, macOS and Windows.

## More

- [All findings and how to fix them](https://github.com/nullptrerror/pave-core/blob/main/docs/findings.md)
- [What a report contains](https://github.com/nullptrerror/pave-core/blob/main/docs/report.md)
- [What limits a scan has](https://github.com/nullptrerror/pave-core/blob/main/docs/limits.md)
- [How often the results are right](https://github.com/nullptrerror/pave-core/blob/main/docs/accuracy.md)
- [What the ADA, Section 508 and EN 301 549 ask for](https://github.com/nullptrerror/pave-core/blob/main/docs/laws.md)
- [For AI assistants](https://github.com/nullptrerror/pave-core/blob/main/docs/assistants.md)
- [Send a PDF with a wrong result](https://github.com/nullptrerror/pave-core/issues/new?template=1-pdf.yml)
- [What changed in each version](https://github.com/nullptrerror/pave-core/blob/main/CHANGELOG.md)

## Licence

Copyright 2026 Matias Miranda Noriega (NullPtrError). Licensed under MPL-2.0.
