# Submitted PDFs

Files that people sent, each with what PAVE should say about it. A test scans them all, so a mistake that was corrected once does not come back.

## Add a file

You do not need Rust, and you do not need to know the solution. A pull request with these two things is enough:

1. The PDF in this folder, with a name that says what it shows, in lower case: `skipped-heading.pdf`
2. An entry in [`files.json`](files.json):

```json
{
  "file": "skipped-heading.pdf",
  "about": "The heading after a first-level heading is on the third level.",
  "source": "Printed to PDF with Chrome 159 from a page written for this test, with the font Liberation Sans",
  "maker": "Your name or your name on GitHub",
  "licence": "CC0-1.0",
  "issue": null,
  "expected": ["heading-levels/skipped"],
  "notExpected": ["headings/none"],
  "solved": true
}
```

| Field | |
| --- | --- |
| `about` | What is special about the file, in a sentence or two |
| `source` | How it was made, or the address that it comes from |
| `licence` | `CC0-1.0`, `CC-BY-4.0`, `MPL-2.0`, `MIT`, `Apache-2.0`, or `public-domain` for works that nobody has rights in |
| `issue` | The number of the issue about it, or `null` |
| `expected` | Findings that a scan has to report. [All findings](../../docs/findings.md) lists them. A name for a new one is fine, too. |
| `notExpected` | Findings that a scan must not report |
| `solved` | `false` as long as PAVE gets it wrong. The test then makes sure that it is still wrong, and asks to change this to `true` once it is right. |

## What the file needs

- **You made it, or it has a free licence.** Fonts and pictures inside count, too. Fonts under the SIL Open Font License are fine.
- **It has no personal or confidential content.** Metadata, comments, attachments and earlier versions of a page are part of the file, even if no page shows them.
- **It is small:** at most 1 MB, and best a single page.

If you cannot meet this, [send an issue](https://github.com/nullptrerror/pave-core/issues/new?template=1-pdf.yml) instead. Others can then make a file that shows the same.

A file that crashes or blocks PAVE does not belong here, but [in a private report](../../SECURITY.md).
