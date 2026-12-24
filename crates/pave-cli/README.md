# pave

A command line program that checks the accessibility of PDFs: PDF/UA-1 (ISO 14289-1), PDF/UA-2 (ISO 14289-2) and WCAG 2.2. It sends nothing over the network. To try it without an installation, open [pave.nxf.ai](https://pave.nxf.ai).

```sh
cargo install pave-cli
```

The [releases](https://github.com/nullptrerror/pave-core/releases) have the program for Windows, macOS and Linux.

## Usage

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

## Checking many files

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

## More

- [What a report contains](https://github.com/nullptrerror/pave-core/blob/main/docs/report.md)
- [What limits a scan has](https://github.com/nullptrerror/pave-core/blob/main/docs/limits.md)
- [How often the results are right](https://github.com/nullptrerror/pave-core/blob/main/docs/accuracy.md)
- [What changed in each version](https://github.com/nullptrerror/pave-core/blob/main/CHANGELOG.md)

## Licence

Copyright 2026 Matias Miranda Noriega (NullPtrError). Licensed under MPL-2.0.
