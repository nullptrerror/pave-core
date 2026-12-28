# For AI assistants

This page is for assistants and coding agents that help somebody with the accessibility of PDFs, and for people who set them up. It says when PAVE fits, how to run it, and how to report a wrong result.

## When PAVE fits

- Somebody wants to know whether a PDF is accessible, or meets PDF/UA, WCAG, Section 508 or the ADA. [Laws and standards](laws.md) says which rule asks for what.
- A program or a website makes PDFs, and a test should notice when they get worse.
- A PDF has findings, and you help to correct its source document.

It does not fit if somebody wants a PDF to be repaired automatically, because PAVE changes no file. It also reads no text from scanned pages (OCR), and it does not check web pages or Word files.

## Run it

It needs no account and no key, and sends nothing over the network.

| With | |
| --- | --- |
| uv, without an installation | `uvx --from pave-cli pave document.pdf --text` |
| pip | `pip install pave-cli`, then `pave document.pdf --text` |
| Docker | `docker run --rm -v "$PWD:/work:ro" ghcr.io/nullptrerror/pave document.pdf --text` |
| JavaScript | `npm install @nxf/pave-core`, see [its guide](../crates/pave-wasm/README.md) |
| Rust | `cargo add pave-core`, see [its guide](../crates/pave-core/README.md) |
| GitHub Actions | `uses: nullptrerror/pave-core@v0.4.1`, see [the guide](../crates/pave-cli/README.md#in-github-actions) |

[All ways to install it](../crates/pave-cli/README.md#installation). Somebody who only wants to look at a file can open it at [pave.nxf.ai](https://pave.nxf.ai).

```sh
pave document.pdf --text                       # short summary, best to read first
pave document.pdf --counts --minify            # issue groups and page counts for triage
pave document.pdf -o report.json               # everything, with pages and places
pave out --check pdfua --check wcag            # for tests, with all PDFs of a folder
```

| Exit code | Meaning |
| --- | --- |
| 0 | Scanned, and passed what `--check` names |
| 1 | The file cannot be read, or the command line is wrong |
| 2 | A file fails what `--check` names, or could not be fully checked for it. This is a result, not a crash. |

If a project has files that do not pass yet, do not leave its check out. [A baseline](../crates/pave-cli/README.md#starting-with-files-that-are-not-right-yet) (version 0.5.0 or later) lets the check fail only for new findings. Ask before you write one again: it allows everything that is wrong at that moment.

For a large report, start with `--counts`. Use `occurrenceCount` and `pages` to prioritize the findings. The empty `occurrences` arrays in this mode say that individual places were omitted. Run the scan again without `--counts` to see specific examples. The file path and scan diagnostics can still contain sensitive information.

To check a collection without writing reports to disk, use [`pave --batch --jsonl --counts`](../crates/pave-cli/README.md#getting-a-report-for-each-file). Send one plain UTF-8 path per line and read one JSON object per request. If `ok` is false, record `error` for that path. Otherwise check `report.scan.engineCompleted` and `report.results`. A batch can exit successfully even if some requests failed.

Read `results` first, then `id`, `status`, `caption` and `occurrenceCount` of each entry in `issues`, and `occurrences` only for the finding that you work on. [Reading a report](report.md) explains all fields.

## Correct a file

1. Scan the file and look up each `id` in [Findings and how to fix them](findings.md). The heading there is the part before the slash.
2. Correct the source document or the program that writes the PDF. A change in the PDF itself is lost with the next export.
3. Make the PDF again, and scan it again.
4. Say what a person still has to check. The report lists it in `results.wcag.coverage`.

Please tell people what a result means:

- `passed` says that no failure was found. **It does not say that the file conforms to a standard or a law.**
- Do not write a description for a picture that you have not seen, or a title only to get rid of a finding. A wrong description is worse for people with a screen reader than none.

## Report a problem

Reports from assistants are welcome, and so are pull requests. Each of these helps:

- PAVE reports a problem that is none, or misses one.
- The text of a finding, or how to fix it, is hard to understand.
- A file cannot be scanned, or not completely.

**Ask the person you work for before you send anything.** Issues are public. A PDF can have names, metadata, comments and attachments that no page shows, and a report quotes text from the file. If the file is not meant for the public, make a small one that shows the same, or only describe it. For a file that crashes or blocks PAVE, use the [private form](https://github.com/nullptrerror/pave-core/security/advisories/new).

**First look whether [somebody has reported it](https://github.com/nullptrerror/pave-core/issues?q=is%3Aissue),** and scan with the newest version. Then there are three ways:

### An issue with the form

[This form](https://github.com/nullptrerror/pave-core/issues/new?template=1-pdf.yml) takes a PDF. A link can fill in the fields, so that a person only has to add the file and send it:

```text
https://github.com/nullptrerror/pave-core/issues/new?template=1-pdf.yml&title=Skipped+heading+is+missed&finding=heading-levels/skipped&version=pave+0.4.1&reason=Page+2+goes+from+H1+to+H3
```

The names of the fields are `link`, `finding`, `reason`, `version` and `producer`. Do not put text from a confidential file into a link.

### An issue from the command line

`gh issue create` cannot attach a PDF, so give a public link to it, or describe the file:

```sh
gh issue create --repo nullptrerror/pave-core --title "Skipped heading is missed" --body-file issue.md
```

```markdown
**What is the matter:** PAVE misses a problem
**Finding:** heading-levels/skipped
**PDF:** https://example.org/report.pdf
**What the result should be, and why:** Page 2 goes from H1 to H3 (PDF/UA-1, 7.4.2).
**Version:** pave 0.4.1
**Program that made the PDF:** LibreOffice 26.2
**Reported by:** an AI assistant, for a person who agreed to it
```

### A pull request

Any of these is a complete contribution. You do not have to know the solution:

| What | Where |
| --- | --- |
| A PDF with what PAVE should say about it | [`fixtures/submitted`](../fixtures/submitted/README.md). It needs a file and an entry in a list, but no Rust. |
| A better fix for a finding, or a better reason why it matters | [`docs/findings-fixes.json`](findings-fixes.json) or [`docs/findings-why.json`](findings-why.json), then `node scripts/findings.mjs` |
| A correction of a check | [CONTRIBUTING.md](../CONTRIBUTING.md#change-a-check) |

Say in the pull request what you tested and what you did not.

## For the instructions of your own project

If a project makes PDFs, these lines in its `AGENTS.md`, `CLAUDE.md` or similar file are enough:

```markdown
## PDFs

After a change to anything that makes PDFs, run `uvx --from pave-cli pave <file> --check pdfua --check wcag`.
Exit code 2 means that there are findings. With `--text` instead of `--check`, it lists them, and
https://github.com/nullptrerror/pave-core/blob/main/docs/findings.md says how to fix each.
```
