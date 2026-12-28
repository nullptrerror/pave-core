# Changelog

Changes that matter to people who use `pave`, the Rust crate or the npm package. `docs/release.md` says how a release is made.

## Unreleased

### Scan several PDFs in one process

Use `pave --batch --jsonl` to read one UTF-8 PDF path per line and receive one JSON report or error per line, in order. Add `--counts` for a smaller report that keeps every check, finding group and page count. Omit it when you need individual locations or previews.

```sh
printf '%s\n' guide.pdf 'annual report.pdf' | pave --batch --jsonl --counts
```

- Check each response. `ok: true` means a report was produced. Read `report.scan.engineCompleted` and `report.results` to see what was checked and what failed.
- A bad input line now produces an error and the batch continues. A broken input or output stream exits with code 1.
- When writing a report, PAVE refuses to overwrite the PDF it is scanning, even through a hard link. Choose a separate output file for each report.
- Rust callers can return `false` from `ScanHooks::wants_locations` to skip collecting individual locations.

[Command line guide](https://github.com/nullptrerror/pave-core/blob/main/crates/pave-cli/README.md) · [Report fields](https://github.com/nullptrerror/pave-core/blob/main/docs/report.md)

### What is new

- Installation with `pip install pave-cli`, since 0.3.1.
- [A page with all findings](https://github.com/nullptrerror/pave-core/blob/main/docs/findings.md): what each means, why it matters to a reader, and how to fix it. Programs can read the same from [`findings.json`](https://github.com/nullptrerror/pave-core/blob/main/docs/findings.json).
- [A page about what PAVE looks for, and what not yet](https://github.com/nullptrerror/pave-core/blob/main/docs/coverage.md): every way in which a file can break PDF/UA-1, and every criterion of WCAG 2.2 AA.
- [How often the warnings are right](https://github.com/nullptrerror/pave-core/blob/main/docs/accuracy.md#findings-that-only-pave-has) that no other program has: a sample of each kind in about 500 public documents was looked at. And [what PAVE misses](https://github.com/nullptrerror/pave-core/blob/main/docs/accuracy.md#mistakes-on-whole-pages): 30 pages have a list of everything that is wrong there. The wrong ones are listed, and we solve them next.
- [Laws and standards](https://github.com/nullptrerror/pave-core/blob/main/docs/laws.md): what the ADA, Section 508 and EN 301 549 ask of a PDF.
- [A guide for AI assistants](https://github.com/nullptrerror/pave-core/blob/main/docs/assistants.md) that check PDFs or report problems.
- [A form to send a PDF](https://github.com/nullptrerror/pave-core/issues/new?template=1-pdf.yml), and a folder for PDFs that people add to the tests.
- The action for GitHub workflows is in the [GitHub Marketplace](https://github.com/marketplace/actions/check-the-accessibility-of-pdfs-with-pave).
- **A warning about lines and areas that are tagged as content** (`tagged-drawing/no-figure`): a chart, a drawn check box or the lines of a table in a paragraph or a `Span`. If they show something, nobody hears it. If they are a decoration, they belong in an artifact. All of a page are one place.
- **A warning about columns that are read across.** `reading-order/across-columns` notices when the tags lead from a line of one column to the line beside it. A table that is tagged as paragraphs looks the same, so a person has to check.
- **A warning about headings that the role map hides** (`role-map-meaning/heading`). If the author used the style "Heading 1" and the file maps it to `P`, no screen reader says that it is a heading. The names of these styles are known in 20 languages. `role-map-meaning/caption` does the same for captions.
- **A warning about tables that may be none** (`table-cells/one-line`): those with only one cell, row or column and no header cells, such as a box around a text. Before, the report said that they have no header cells, as if they needed some.
- **Warnings about films and sounds.** `media` lists each film and sound of a file, those that start by themselves, and scripts that beep, with what a person has to check: captions, a description or a transcript, and flicker. A file without media now has the WCAG criteria 1.2.1, 1.2.2, 1.2.3, 1.2.5 and 1.4.2 under `nothingToCheck`.
- **A warning about characters that the font knows as other ones** (`unicode-mapping/other-character`). A file can show an arrow and give readers a `>`, or show a 1 and give them nothing that can be read. PAVE now compares each character with the names and the character map in the embedded font. Characters that look the same, such as kinds of hyphens, are no difference. In 1,465 public PDFs, the warning appears twice, and both times it is right.
- **A warning about a title with the level of the main headings** (`heading-text/title-level`). If the first H1 is clearly larger than all others, and there are at least two, they are parts of what it names. With the same level, somebody who goes from heading to heading cannot tell the title from the parts.
- **A warning about several paragraphs in one element** (`paragraph-text/several`). A screen reader goes from paragraph to paragraph, so a page that is one P can only be read as a whole. PAVE compares the distances between the lines: after the end of a sentence, a clearly larger one starts another paragraph. It also looks at text that is right in a `Sect`, a `Div`, a table cell or an element of a type that is not standard.
- **A warning about text in another language than the tags say** (`language-words/other`): a French text in a document marked as English is read with an English voice, and nobody understands it. The small words of a text, such as "the, of, and" or "le, de, et", show which language it is in. PAVE knows those of 19 languages, and of the placeholder "Lorem ipsum".
- **A warning about words that are silent** (`actual-text/blank`): a text that everybody sees has a blank as its replacement text (`/ActualText`), so a screen reader says nothing there. In one public form, this hides a hint about what to write. Labels that the name of their field repeats are left out.
- **The headings of a document without heading tags.** So far, the report only said that there are none. Now `heading-text/in-paragraph` lists the lines that look like one: short, in larger or bold letters, with text or a table below them. `heading-text/in-list` does so for a numbered heading that is tagged as a list with one item, as many programs do. Captions, terms, dates, names and addresses are left out.
- **More headings that are only a paragraph** (`heading-text/in-paragraph`). In a document that has headings, PAVE now also notices bold or larger lines above a paragraph, those that look just like the tagged headings, and a title that is larger than all of them. In one public guideline, 64 numbered headings are paragraphs. Labels, references, lines of a title page and the terms of a glossary are left out.
- **A warning about headings that are in one element with their text** (`heading-text/in-text`). Many authors end a bold line with a line break and go on with the text, and some programs put a whole page into one element. The heading is there for the eyes, but nobody can go to it.
- **A warning about a table of contents that is tagged as paragraphs** (`toc-tagging/paragraphs`). PAVE knows it from lines that end with a page number, one after the other. A screen reader reads all of them as short paragraphs, and nobody can skip them. They are no longer reported as a list without tags.
- **A warning about a table that is tagged as paragraphs** (`table-tagging/paragraphs`): at least three rows with at least two columns of numbers. Without the tags, a screen reader reads one number after the other, and nobody knows what they belong to. Tables that have only words are not found yet.
- **A warning about threads of articles** (`article-thread/other-order`) that lead through the text in another order than the tags.

### What is better

- **Lists with empty paragraphs between their items are found** (`list-tagging`). Many programs write an empty paragraph as the space between two lines, and each one hid the list. PAVE now also notices lists with the same bullet that follow each other directly, which are one list. In our public documents, it finds twice as many places as before.
- **Web addresses in the text are found one by one** (`url-text/no-link`). Each place is that of the address itself and not of the whole paragraph, and a paragraph can have several. An address with a link on it no longer fails only because the link has no tag (`link-tagging` says that), and the namespaces in a piece of XML are no addresses to follow. E-mail addresses with a hyphen after the `@` are found too.
- **Seven kinds of false alarms less, about something that nobody can see or hear.** We looked at what PAVE says about 142 documents of public agencies that no rule was made with, and these came up:
  - A blank outside of the page is no longer `off-page-content/tagged`, and a `Note` with only a blank no longer needs a label and a link.
  - A fully transparent picture, which some programs put behind each box of text, no longer needs an alternative text (`tagged-image/no-alternative`).
  - Text that an area covers no longer fails for its contrast, and neither does an artifact in the color of the page.
  - A symbol in a `Figure` is no longer `drawn-text/no-alternative` or `tagged-drawing/no-figure` for the paragraph around it.
  - A page with a picture as its background is no longer a scan (`scanned-page/no-text`) if its text is an artifact. `artifact-text/in-body` says what is wrong there.
- **More headings of documents without heading tags are found** (`heading-text/in-paragraph`): the title of a first page that has only fields, a table or a picture below it, small bold capital letters as on many forms, and lines above a web address.
- **Seven more kinds of false alarms less, about texts that look like something else,** from the same documents:
  - An entry of a list of figures that leads to its caption no longer leads to a wrong heading (`toc-target/wrong-heading`). If the caption is only a paragraph, `toc-target/not-a-heading` says so.
  - The large title that several slides share is no running header (`running-header/tagged`).
  - The values of a chart from Microsoft Office can go up the page (`reading-order/upwards`).
  - A long question can be the heading of its answer (`heading-text/paragraph`).
  - "Part G" and "Part H" are two headings and not one in two parts (`heading-text/split`).
  - The style of a heading or caption means nothing if the text is clearly something else, such as "Table 2: Trees" in the style "Heading 2" (`role-map-meaning`).
  - The cell in the corner of a table can name the first column, even if another one in its row is tagged as data (`header-cells/contradictory-scope`).
- **Four kinds of false alarms less,** all from [real documents](https://github.com/nullptrerror/pave-core/blob/main/docs/accuracy.md#places-to-solve):
  - Text on a sign of a font, such as a white number on a black circle, no longer fails for its contrast with what is below the sign. PAVE does not read the shape of the sign, so it says `text-contrast/not-checked`.
  - The header of a table that the next page shows again as an artifact is no hidden text (`artifact-text/in-body`).
  - The shadow of a blank is no image without an alternative text (`tagged-image/no-alternative`). Some presentations have one for each word.
  - A page whose `/MediaBox` starts at another corner was taken for an empty one, so all of its text was off the page (`off-page-content/tagged`).
- **A language that ends with a zero byte fails PDF/UA** (`part-language/zero-byte`, `document-language/zero-byte`). Files made with Acrobat 8 and 9 can have `EN-GB` this way. It looks right in most programs, but it is not a valid tag. PAVE left out the byte and said nothing. WCAG still passes.
- **A font program in another format than the file says fails PDF/UA** (`font-program/other-format`), such as an OpenType font that is declared as bare CFF. Some viewers cannot show such a font.
- **Four mistakes less.** We looked at each document where PAVE and veraPDF disagree, and PAVE was wrong in these:
  - A form field that no page has, such as an invisible signature, no longer fails for its missing name.
  - If `/RoleMap` maps a standard type to another one, its elements now count as that type, as ISO 32000-1, 14.7.3 says. A `Note` that is mapped to `P` needs no `/ID`, and the rows of a `Table` that is mapped to `Sect` are not in a table. The mapping itself still fails PDF/UA.
  - A font that is not embedded no longer fails for a missing `/CIDToGIDMap`. That it is not embedded still fails.
  - Layers without any settings (`/D`) were reported as settings without a name. They are now `file-syntax/layer-settings-missing`.
- **Symbols in ZapfDingbats need a Unicode value for PDF/UA** (`unicode-mapping/dingbats`). Many forms use this font for check marks. Its own names say what the marks are, so WCAG still passes, but PDF/UA only accepts names from other lists (ISO 32000-1, 9.10.2).
- **A PDF 2.0 file fails PDF/UA-1,** which is made for PDF 1.0 to 1.7 (`pdf-version/not-1`). This is also so if the file does not say which part of PDF/UA it follows, because PAVE then checks it against part 1. A file that says it is PDF/UA-2 is checked against part 2, as before.
- **`Form` tags have to hold one form field and nothing else,** unless they say what kind of field their content shows. `form-element/no-field`, `form-element/other-content` and `form-element/several-widgets` fail PDF/UA-1 (ISO 32000-1, Table 340). The results for WCAG stay the same.
- **The fonts of form fields and other annotations are checked,** not only those of the pages: whether they are embedded, their encoding, and whether their characters have a Unicode value. Many forms use ZapfDingbats for check marks without embedding it. PDF/UA does not allow that, and these files now fail it. The results for WCAG stay the same.
- **Text with too little contrast is listed once for each line** instead of once for each piece that the file paints, and the finding quotes the text. In PDFs from browsers, a piece is often a single letter: one pale sentence was 32 findings and is one now. The same goes for text whose contrast is unknown.
- **Each finding for PDF/UA names the clause behind it.** Those about elements at a place where they may not be, such as a paragraph right inside a table, named none of PDF/UA-1. Findings about fonts also name their own condition of the Matterhorn Protocol instead of a shared one or none.

## 0.3.1

### What is new

- An image for Docker, `ghcr.io/nullptrerror/pave`, for x86-64 and ARM.

### What is better

- The programs for Windows start without the Microsoft Visual C++ runtime, which a new Windows does not have.

The checks and their results are the same as in 0.3.0.

[All changes since 0.3.0](https://github.com/nullptrerror/pave-core/compare/v0.3.0...v0.3.1)

## 0.3.0

### What is new

- **The program for Linux runs on older systems.** The one of 0.2.1 needs glibc 2.38, so it does not start on Ubuntu 22.04, Debian 12 or Red Hat Enterprise Linux 9. Now it needs 2.28, from 2018.
- Programs for Linux and Windows on ARM, and static ones for Alpine and other systems without glibc.
- Installation with Homebrew, Scoop and `cargo binstall`, and an action for GitHub workflows. The [guide](https://github.com/nullptrerror/pave-core/blob/main/crates/pave-cli/README.md) has the commands.

### What is better

- Text that is not tagged or has no language, and body text that is marked as an artifact, is listed once for each line instead of once for each piece that the file paints. A word can have a piece for each letter. The finding also quotes the text. Reports of untagged files are often less than half as large, and some of these files are scanned in two thirds of the time.
- Form fields outside the structure tree are named.
- crates.io and docs.rs have a guide for each crate, and the links on crates.io work. The npm package contains this changelog.

### For developers

- The npm package, the Rust crate and the command line are used as before.
- **Reports have fewer places for texts without a tag or a language,** because each line is one place. If you compare the number of places between versions, expect smaller ones. The findings and the results of a file are the same.

[All changes since 0.2.1](https://github.com/nullptrerror/pave-core/compare/v0.2.1...v0.3.0)

## 0.2.1

> **Please upgrade if you scan files from other people.** A file of a few hundred bytes can make 0.2.0 use up all memory.

### What is new

- A warning for texts of a paragraph that are read in the wrong order (`reading-order/in-paragraph`).
- A quality warning for sentences that go on in the next paragraph element, such as at the end of a page (`paragraph-text/split`).
- A finding for fonts that give readers the wrong letters (`unicode-mapping/other-letters`): ligatures that lose some, so that "Office" is read as "Oice", and Greek letters that become Latin ones.

### What is better

- **A file of a few hundred bytes can no longer use up all memory.** It had structure elements without an object number in a list that contains itself.
- Lists that many structure elements or pages share are read a limited number of times.
- A small file can no longer keep a scan busy for minutes. All pages together have a limit for the work that their content takes, and those after it are listed as `page-content/not-checked`. The busiest of about 12,000 files needs less than half of it.
- The colours behind the texts also have a limit for all pages together. A file of 9 KB could take several GB of memory for them.
- A file with very many links to long addresses no longer takes gigabytes of memory.
- Content inside many marks, or in marks with long texts, is read much faster and in little memory. Such a page could take several GB, or was listed as `page-content/not-checked`.
- Large compressed streams are decompressed several times faster.
- A faint border of a form field is now also found if a picture or a colour at another field of the page cannot be read. A field whose own border or background cannot be read is listed as `field-outline/not-checked`.

### For developers

- The npm package and `Scanner` are used as before.
- **In Rust,** some types that `ScanHooks` hands out have changed. `Leaf::marks` is a `MarkList`, `Leaf::clip_shapes` is a function, and the records and sequences of a page have the number of their marks, which `PageContent::marks_of` looks up. `content_model::parse_marks` is gone, and `structure_model::kids` returns a slice.
- Both crates come with the text of the licence.

[All changes since 0.2.0](https://github.com/nullptrerror/pave-core/compare/v0.2.0...v0.2.1)

## 0.2.0

`pave` checks more, explains better what it finds, and copes with damaged and hostile files.

> **Please upgrade if you scan files from other people.** Some very small files can make 0.1.1 hang or crash.

### What is new

**More is checked**

- Files that declare PDF/UA-2 are checked against PDF/UA-2. All others are still checked against PDF/UA-1.
- WCAG has new rules: links that only their colour tells from the text, faint outlines of form fields, fields that open something on their own when they are reached or filled in, time limits, and pages that are read from the bottom to the top.
- Lists, tables, headings, languages, fonts, annotations and links are checked more closely. There are also hints for things that a person should look at, such as an alternative text that is only a placeholder.
- The contrast of text is measured as the page shows it, with its colour spaces, transparency, pictures and gradients. Text in form fields is included.

**Findings that are easier to act on**

- Each finding names the clause of the standard behind it, and the text, font, link or structure element that it is about.
- What could not be checked is now called `not-checked`. It is no longer counted as a mistake of the document.
- The WCAG result lists which success criteria were checked in part, and which ones still need a person.

**Command line**

- `pave file.pdf --text` prints a short summary for people.
- `pave docs/*.pdf --check pdfua` checks many files at once. The exit code says if one of them fails.

**Damaged and very large files**

- Files with mistakes in their structure are read as far as possible, and the report says what is missing.
- Time and memory have limits, which [docs/limits.md](https://github.com/nullptrerror/pave-core/blob/v0.2.0/docs/limits.md) lists.
- Large files are scanned faster. In our [benchmark](https://github.com/nullptrerror/pave-core/blob/v0.2.0/docs/benchmark.md), a file with 5,364 pages takes 4 seconds instead of 8 in WebAssembly, and 1.4 seconds instead of 2.7 on the command line. Small files need about 20 MB more memory than before.

**For developers**

- The npm package has complete TypeScript declarations, and its README shows how to scan in a Web Worker.
- The npm package and the programs come with the licences of all libraries in them.
- [docs/accuracy.md](https://github.com/nullptrerror/pave-core/blob/v0.2.0/docs/accuracy.md) compares the results with two public sets of test files. In the veraPDF corpus, 239 of 240 wrong files are noticed.

### Upgrading from 0.1

- **A file can get another result than before**, because there are more rules and fewer false alarms.
- **The identifiers and texts of all findings are new.** An `id` is now `<rule>/<finding>`, such as `heading-levels/skipped`. Please match on it and not on the text.
- **Reports have the format 2.1.** The new status `not-checked` can be in every result and finding. New fields are `references`, `element`, `pdfuaPart`, and for WCAG `version`, `level` and `coverage`.
- **A picture has its preview only at the first place** where a finding lists it.
- **In Rust,** `ScanHooks` has fewer methods. `WalkerPolicy`, `RulePolicy` and the hooks that no scan needed are gone.

[All changes since 0.1.1](https://github.com/nullptrerror/pave-core/compare/v0.1.1...v0.2.0)

## 0.1.1

The first public version.
