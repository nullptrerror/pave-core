# Accuracy

How often is `pave-core` right? This page compares it with two public sets of test files that others have made and judged, and with veraPDF on 360 real documents. No expected result comes from this scanner.

The results are measured again for each pull request, with the same files and the same rules. [`accuracy/results.json`](../accuracy/results.json) and [`accuracy/documents.json`](../accuracy/documents.json) have a line for each file, so the changes of a commit show which mistakes PAVE learned to find, and which it lost.

## Results

<!-- BEGIN results -->

| Set | Wrong files found | By a failure | Only another finding | Nothing found | Right files that pass |
| --- | --- | --- | --- | --- | --- |
| veraPDF corpus, PDF/UA-1 and PDF/UA-2 | **233 of 240** (97.1 %) | 233 | 6 | 1 | **181 of 195** (92.8 %) |
| Techniques for accessible PDF | **29 of 39** (74.4 %) | 12 | 10 | 0 | **42 of 42** (100.0 %) |

<!-- END results -->

The first set tests rules that a program can check. The second one also has mistakes that take an understanding of the page, such as a paragraph that is tagged as a heading.

**By a failure** has the files that fail a standard because of their mistake. The others are found by a warning, which asks a person to look, or by advice, which no standard asks for.

## Compared with veraPDF

[veraPDF](https://verapdf.org) is the open source validator for PDF/A and PDF/UA. Here it is measured with the same files and the same count.

<!-- BEGIN comparison -->

| Files | PAVE | veraPDF 1.30.4 |
| --- | --- | --- |
| veraPDF: wrong files that fail for their mistake | 233 of 240 | 240 of 240 |
| veraPDF: the same with warnings and advice | 233 of 240 | 240 of 240 |
| veraPDF: right files that pass | 181 of 195 | 195 of 195 |
| Techniques: wrong files that fail for their mistake | 12 of 39 | 10 of 39 |
| Techniques: the same with warnings and advice | 29 of 39 | 10 of 39 |
| Techniques: right files that pass | 42 of 42 | 42 of 42 |

<!-- END comparison -->

- **The veraPDF corpus is made by the veraPDF project,** to test veraPDF. It is right there by definition, and the figures of PAVE say how far both agree.
- **The techniques are published by the PDF Association,** and are the better comparison. But PAVE was developed with these files at hand, which can make its figures look better than they are for files that it has not seen. veraPDF reports only what the standard lets a program decide, so it has no warnings and no advice. The first row compares what both do, and the second one says what PAVE adds.
- For the techniques, each failure of veraPDF counts as one about the mistake, apart from the missing entry that says that the file is PDF/UA. For PAVE, only the rules in `accuracy/techniques.json` count.
- veraPDF is told which part of PDF/UA to check. PAVE reads it from the file.
- There is no comparison of the time, because the two do not do the same work: PAVE also checks WCAG, for which it draws the pages.

[`accuracy/verapdf.json`](../accuracy/verapdf.json) has the result for each file and the exact version, and `node scripts/accuracy-verapdf.mjs` measures it again.

## Real documents

The files above are made for tests. These are PDFs with tags from the tests of 21 open source projects, made by many programs. Nobody has judged them, so there is no right or wrong here, only how far PAVE and veraPDF agree about the clauses of PDF/UA-1 that a document fails. Each difference is a place to look at: either of the two can be wrong.

<!-- BEGIN documents -->

| Real documents | Count |
| --- | --- |
| Clauses that fail in both | 1468 |
| Clauses that only fail in veraPDF 1.30.4 | 23 |
| Clauses that only fail in PAVE | 173 |
| Documents without a difference | 188 of 360 |

<!-- END documents -->

<details>
<summary>By clause</summary>

<!-- BEGIN clauses -->

| Clause | Both | Only veraPDF | Only PAVE |
| --- | --- | --- | --- |
| 5 | 238 | 0 | 112 ([example](https://github.com/ajrcarey/pdfium-render/blob/961941930463dd016ccce22014ba46c165da5a5d/test/links-test.pdf)) |
| 6.1 | 8 | 0 | 20 ([example](https://github.com/ajrcarey/pdfium-render/blob/961941930463dd016ccce22014ba46c165da5a5d/test/export-clip-crop-test.pdf)) |
| 6.2 | 44 | 0 | 0 |
| 7.1 | 335 | 0 | 2 ([example](https://github.com/pdfminer/pdfminer.six/blob/0bd92531dde2a51931503ddfacf26d8c529c0b63/samples/simple4.pdf)) |
| 7.2 | 128 | 9 ([example](https://github.com/apache/tika/blob/67c71c1e8724d951ff2190a8f5e9940fcb825a0b/tika-parsers/tika-parsers-standard/tika-parsers-standard-modules/tika-parser-pdf-module/src/test/resources/test-documents/testPDF_XFA_govdocs1_258578.pdf)) | 4 ([example](https://github.com/apache/xmlgraphics-fop/blob/4029fff9b470f11e8b7b9ee3dedb28888bf261f8/fop/test/pdf/accessibility/pdf/language.pdf)) |
| 7.3 | 62 | 0 | 17 ([example](https://github.com/apache/xmlgraphics-fop/blob/4029fff9b470f11e8b7b9ee3dedb28888bf261f8/fop/test/pdf/1.5/test.pdf)) |
| 7.4.2 | 10 | 0 | 0 |
| 7.4.4 | 2 | 0 | 0 |
| 7.5 | 15 | 0 | 2 ([example](https://github.com/pdf-association/safedocs/blob/68f730ab8c39204844112c499c5707b79878533b/CompactedSyntax/CompactedPDFSyntaxMatrix.pdf)) |
| 7.6 | 0 | 0 | 14 ([example](https://github.com/apache/tika/blob/67c71c1e8724d951ff2190a8f5e9940fcb825a0b/tika-parsers/tika-parsers-ml/tika-parser-nlp-module/src/test/resources/test-documents/testJournalParser.pdf)) |
| 7.7 | 0 | 1 ([example](https://github.com/mozilla/pdf.js/blob/901028623eabe97a7bd611627200d4a3659de4aa/test/pdfs/bug2025674.pdf)) | 0 |
| 7.9 | 8 | 0 | 0 |
| 7.10 | 17 | 0 | 0 |
| 7.11 | 1 | 0 | 0 |
| 7.15 | 4 | 0 | 0 |
| 7.16 | 1 | 0 | 0 |
| 7.18.1 | 83 | 0 | 0 |
| 7.18.3 | 104 | 0 | 0 |
| 7.18.4 | 66 | 0 | 1 ([example](https://github.com/pdfcpu/pdfcpu/blob/a21a372de6864eccd9e554df63c7950dfd1a4b47/pkg/testdata/signatures/adbe.pkcs7.detached/usageRights.pdf)) |
| 7.18.5 | 70 | 0 | 0 |
| 7.20 | 1 | 0 | 0 |
| 7.21.3.2 | 14 | 0 | 0 |
| 7.21.4.1 | 176 | 1 ([example](https://github.com/UglyToad/PdfPig/blob/292ccd9c9897ea8fc98c06e2d068505ed7a4b35a/src/UglyToad.PdfPig.Tests/Integration/SpecificTestDocuments/InvalidCast.pdf)) | 0 |
| 7.21.4.2 | 8 | 11 ([example](https://github.com/apache/pdfbox/blob/7cfbd1b7d79eb622f1e97e4f695068f32018c5ca/pdfbox/src/test/resources/input/PDFBOX-4531-bidi-ligature-2.pdf)) | 1 ([example](https://github.com/mozilla/pdf.js/blob/901028623eabe97a7bd611627200d4a3659de4aa/test/pdfs/issue6782.pdf)) |
| 7.21.5 | 0 | 1 ([example](https://github.com/apache/tika/blob/67c71c1e8724d951ff2190a8f5e9940fcb825a0b/tika-parsers/tika-parsers-standard/tika-parsers-standard-modules/tika-parser-pdf-module/src/test/resources/test-documents/testPDFVarious.pdf)) | 0 |
| 7.21.6 | 15 | 0 | 0 |
| 7.21.7 | 56 | 0 | 0 |
| 7.21.8 | 2 | 0 | 0 |

<!-- END clauses -->

</details>

### Why they differ

<!-- BEGIN differences -->

These are all 196 differences. We have looked at each one.

| Clause | Only in | Documents | Why | Who is right, in our view |
| --- | --- | --- | --- | --- |
| 5 | PAVE | 112 ([example](https://github.com/ajrcarey/pdfium-render/blob/961941930463dd016ccce22014ba46c165da5a5d/test/links-test.pdf)) | The document has no metadata at all, and so it also lacks the entry for PDF/UA. veraPDF names only 7.1 for that. | PAVE |
| 6.1 | PAVE | 9 ([example](https://github.com/ajrcarey/pdfium-render/blob/961941930463dd016ccce22014ba46c165da5a5d/test/export-clip-crop-test.pdf)) | The structure has content without a page, a loop, or identifiers that are used twice, which ISO 32000-1, 14.7 does not allow. veraPDF has no rule for it. | PAVE |
| 6.1 | PAVE | 6 ([example](https://github.com/apache/pdfbox/blob/7cfbd1b7d79eb622f1e97e4f695068f32018c5ca/pdfbox/src/test/resources/input/merge/PDFBOX-5762-722238.pdf)) | `/OCProperties` has no `/D`, which ISO 32000-1, 8.11.4.2 requires. veraPDF has no rule for it. | PAVE |
| 6.1 | PAVE | 5 ([example](https://github.com/apache/pdfbox/blob/7cfbd1b7d79eb622f1e97e4f695068f32018c5ca/pdfbox-layout-awt/src/test/resources/pdf/GlyphLayoutDIN91379Form_ActualText.pdf)) | Objects or page contents are damaged. veraPDF repairs or skips them without a word. | PAVE |
| 7.1 | PAVE | 2 ([example](https://github.com/pdfminer/pdfminer.six/blob/0bd92531dde2a51931503ddfacf26d8c529c0b63/samples/simple4.pdf)) | The title in the metadata is there, but empty. | PAVE |
| 7.2 | veraPDF | 7 ([example](https://github.com/mozilla/pdf.js/blob/901028623eabe97a7bd611627200d4a3659de4aa/test/pdfs/160F-2019.pdf)) | Rows or columns of a table have different lengths. The Matterhorn Protocol says that PDF/UA-1 does not forbid that, but that it is nearly always a mistake, so PAVE has a warning. | Depends on how the text is read |
| 7.2 | veraPDF | 1 ([example](https://github.com/apache/tika/blob/67c71c1e8724d951ff2190a8f5e9940fcb825a0b/tika-parsers/tika-parsers-standard/tika-parsers-standard-modules/tika-parser-pdf-module/src/test/resources/test-documents/testPDF_XFA_govdocs1_258578.pdf)) | The descriptions of fields have no language of their own. PAVE takes the one of their structure element. | Depends on how the text is read |
| 7.2 | veraPDF | 1 ([example](https://github.com/mozilla/pdf.js/blob/901028623eabe97a7bd611627200d4a3659de4aa/test/pdfs/type4psfunc.pdf)) | The title in the metadata of an object inside of the document has no language. PAVE only looks at the metadata of the document. | Depends on how the text is read |
| 7.2 | PAVE | 4 ([example](https://github.com/apache/xmlgraphics-fop/blob/4029fff9b470f11e8b7b9ee3dedb28888bf261f8/fop/test/pdf/accessibility/pdf/language.pdf)) | The language is `x-unknown`. Its form is valid, but it does not say which language the text has. | PAVE |
| 7.3 | PAVE | 17 ([example](https://github.com/apache/xmlgraphics-fop/blob/4029fff9b470f11e8b7b9ee3dedb28888bf261f8/fop/test/pdf/1.5/test.pdf)) | A figure has no `/BBox`, which ISO 32000-1, 14.8.5.4 requires. veraPDF has no rule for it. | PAVE |
| 7.5 | PAVE | 2 ([example](https://github.com/pdf-association/safedocs/blob/68f730ab8c39204844112c499c5707b79878533b/CompactedSyntax/CompactedPDFSyntaxMatrix.pdf)) | Header cells have neither a `/Scope` nor cells that refer to them. veraPDF only asks whether each data cell has a header next to it. | PAVE |
| 7.6 | PAVE | 14 ([example](https://github.com/apache/tika/blob/67c71c1e8724d951ff2190a8f5e9940fcb825a0b/tika-parsers/tika-parsers-ml/tika-parser-nlp-module/src/test/resources/test-documents/testJournalParser.pdf)) | A list has labels, but no `/ListNumbering`. veraPDF has no rule for it. | PAVE |
| 7.7 | veraPDF | 1 ([example](https://github.com/mozilla/pdf.js/blob/901028623eabe97a7bd611627200d4a3659de4aa/test/pdfs/bug2025674.pdf)) | A formula has MathML, but no `/Alt`. PDF/UA-1 asks for `/Alt` also then. The file is PDF 2.0, where MathML is enough for PDF/UA-2, so PAVE does not ask for more. | veraPDF |
| 7.18.4 | PAVE | 1 ([example](https://github.com/pdfcpu/pdfcpu/blob/a21a372de6864eccd9e554df63c7950dfd1a4b47/pkg/testdata/signatures/adbe.pkcs7.detached/usageRights.pdf)) | The structure element of the field is not part of the tree. | PAVE |
| 7.21.4.1 | veraPDF | 1 ([example](https://github.com/UglyToad/PdfPig/blob/292ccd9c9897ea8fc98c06e2d068505ed7a4b35a/src/UglyToad.PdfPig.Tests/Integration/SpecificTestDocuments/InvalidCast.pdf)) | The font program is in the file, but its data is damaged. PAVE says that it could not be checked, and veraPDF that it is missing. | Depends on how the text is read |
| 7.21.4.2 | veraPDF | 10 ([example](https://github.com/apache/pdfbox/blob/7cfbd1b7d79eb622f1e97e4f695068f32018c5ca/pdfbox/src/test/resources/input/PDFBOX-4531-bidi-ligature-2.pdf)) | `/CIDSet` leaves out glyphs that are empty in the font program. PAVE only asks for those with an outline. | Depends on how the text is read |
| 7.21.4.2 | veraPDF | 1 ([example](https://github.com/UglyToad/PdfPig/blob/292ccd9c9897ea8fc98c06e2d068505ed7a4b35a/src/UglyToad.PdfPig.Tests/Integration/Documents/iron-ore-q2-q3-2013.pdf)) | `/CIDSet` names each glyph of both font programs. We counted them with another program. | PAVE |
| 7.21.4.2 | PAVE | 1 ([example](https://github.com/mozilla/pdf.js/blob/901028623eabe97a7bd611627200d4a3659de4aa/test/pdfs/issue6782.pdf)) | `/CIDSet` leaves out glyphs that have an outline. veraPDF cannot read this font program, because it is of another format than the file says. | PAVE |
| 7.21.5 | veraPDF | 1 ([example](https://github.com/apache/tika/blob/67c71c1e8724d951ff2190a8f5e9940fcb825a0b/tika-parsers/tika-parsers-standard/tika-parsers-standard-modules/tika-parser-pdf-module/src/test/resources/test-documents/testPDFVarious.pdf)) | The width of the `.notdef` glyph is wrong. Both programs report under 7.21.8 that the text uses this glyph, and PAVE leaves it at that. | Depends on how the text is read |

<!-- END differences -->

"Who is right" is what we think after reading the standard, the Matterhorn Protocol and the file. [Tell us](https://github.com/nullptrerror/pave-core/issues/new?template=1-pdf.yml) if you see it in another way.

## Progress

![Two charts of the results by date. The table below has the same figures.](accuracy.svg)

Each line is a change that altered a figure. All versions were measured with the same files, and counted by the same program.

<details>
<summary>All changes</summary>

<!-- BEGIN history -->

| Date | Change | veraPDF: found of 240 | veraPDF: pass of 195 | Techniques: found of 39 | Techniques: pass of 42 | Documents: also in PAVE, of the clauses that fail in veraPDF | Documents: only in PAVE |
| --- | --- | --- | --- | --- | --- | --- | --- |
| 2026-12-26 | Languages that end with a zero byte, and font programs of another format | 233 | 181 | 29 | 42 | 1468 of 1491 | 173 |
| 2026-12-26 | [Fields that no page has, mapped standard types, fonts without a glyph map, layers without settings](https://github.com/nullptrerror/pave-core/commit/0750642) | 233 | 181 | 29 | 42 | 1454 of 1491 | 173 |
| 2026-12-26 | [Symbols of ZapfDingbats need a Unicode value for PDF/UA](https://github.com/nullptrerror/pave-core/commit/57ae520) | 233 | 181 | 29 | 42 | 1454 of 1491 | 180 |
| 2026-12-26 | [PDF/UA-1 needs a file of PDF 1.0 to 1.7](https://github.com/nullptrerror/pave-core/commit/8b40df2) | 233 | 181 | 29 | 42 | 1410 of 1491 | 180 |
| 2026-12-26 | [Form elements hold one field and nothing else](https://github.com/nullptrerror/pave-core/commit/8875247) | 233 | 181 | 29 | 42 | 1404 of 1491 | 180 |
| 2026-12-25 | [fix(fonts): check the fonts that only annotations use](https://github.com/nullptrerror/pave-core/commit/5fc9622) | 233 | 181 | 29 | 42 | 1392 of 1491 | 180 |
| 2026-12-25 | [Columns that are read across are a warning](https://github.com/nullptrerror/pave-core/commit/077ab82) | 233 | 181 | 29 | 42 | 1337 of 1491 | 180 |
| 2026-12-25 | [Each finding for PDF/UA names its clause](https://github.com/nullptrerror/pave-core/commit/3710f9a) | 233 | 181 | 28 | 42 | 1337 of 1491 | 180 |
| 2026-12-23 | [feat(reading-order): notice paragraphs whose text is split or in the wrong order](https://github.com/nullptrerror/pave-core/commit/712eddd) | 205 | 181 | 28 | 42 | 1329 of 1491 | 182 |
| 2026-12-23 | [feat(core): ask for a look at pages whose tags lead from the bottom to the top](https://github.com/nullptrerror/pave-core/commit/3025c90) | 205 | 181 | 25 | 42 | 1329 of 1491 | 182 |
| 2026-12-23 | [fix(core): tell what was not checked from what fails](https://github.com/nullptrerror/pave-core/commit/c5374d8) | 205 | 181 | 24 | 42 | 1329 of 1491 | 182 |
| 2026-12-23 | [feat(core): check files that declare PDF/UA-2 against PDF/UA-2](https://github.com/nullptrerror/pave-core/commit/0a185c6) | 205 | 181 | 24 | 42 | 1329 of 1491 | 183 |
| 2026-12-23 | [feat(core): read the namespaces of structure types](https://github.com/nullptrerror/pave-core/commit/e82fe00) | 128 | 133 | 24 | 42 | 1329 of 1491 | 183 |
| 2026-12-23 | [feat(core): report identifiers and forms that stand for more than one piece of content](https://github.com/nullptrerror/pave-core/commit/38b6591) | 128 | 133 | 24 | 42 | 1330 of 1491 | 183 |
| 2026-12-23 | [feat(core): report headings that hold a paragraph or only one of their lines](https://github.com/nullptrerror/pave-core/commit/8812be5) | 127 | 133 | 24 | 42 | 1327 of 1491 | 181 |
| 2026-12-23 | [fix(core): warn about wrong dates instead of failing the document](https://github.com/nullptrerror/pave-core/commit/bd6c94a) | 127 | 133 | 22 | 42 | 1327 of 1491 | 181 |
| 2026-12-23 | [feat(core): report list labels that are not tagged or have the wrong style](https://github.com/nullptrerror/pave-core/commit/ba609fb) | 127 | 133 | 22 | 31 | 1329 of 1491 | 181 |
| 2026-12-22 | [feat(core): check how lists are numbered and tagged](https://github.com/nullptrerror/pave-core/commit/1939a33) | 127 | 133 | 20 | 31 | 1329 of 1491 | 181 |
| 2026-12-22 | [fix(core): read damaged objects in part and report them](https://github.com/nullptrerror/pave-core/commit/88f2d79) | 127 | 133 | 16 | 31 | 1329 of 1491 | 167 |
| 2026-12-22 | [feat(core): compare fonts with their embedded programs](https://github.com/nullptrerror/pave-core/commit/b5ba986) | 127 | 133 | 16 | 31 | 1327 of 1491 | 166 |
| 2026-12-22 | [fix(core): give each structure element one place in the tree](https://github.com/nullptrerror/pave-core/commit/8c3dacb) | 122 | 133 | 16 | 31 | 1317 of 1491 | 163 |
| 2026-12-22 | [fix(core): report pages that could not be checked](https://github.com/nullptrerror/pave-core/commit/55ddd84) | 122 | 133 | 16 | 31 | 1317 of 1491 | 162 |
| 2026-12-22 | [fix(rules): bound table spans and tighten list, header, and Unicode rules](https://github.com/nullptrerror/pave-core/commit/f8992c6) | 122 | 133 | 16 | 31 | 1317 of 1491 | 161 |
| 2026-12-22 | [feat(rules): check the document entries PDF/UA-1 requires](https://github.com/nullptrerror/pave-core/commit/cf4b2ad) | 119 | 131 | 15 | 31 | 1317 of 1491 | 161 |
| 2026-12-22 | [fix(rules): judge annotation, link, and field descriptions by PDF/UA-1](https://github.com/nullptrerror/pave-core/commit/991daf4) | 104 | 173 | 15 | 31 | 1304 of 1491 | 155 |
| 2026-12-22 | [fix(rules): judge document language by what each standard asks for](https://github.com/nullptrerror/pave-core/commit/e1a6f38) | 99 | 172 | 15 | 31 | 1272 of 1491 | 159 |
| 2026-12-22 | [feat(core)!: name issues by rule and cite the clause behind each one](https://github.com/nullptrerror/pave-core/commit/df8ecf0) | 99 | 154 | 15 | 31 | 1275 of 1491 | 164 |

<!-- END history -->

A number in brackets counts wrong files with any finding. These versions did not say which clause a finding is about, so nobody can tell whether it is the right one.

</details>

## What is not right yet

Every file below is something to solve. [Contributing](../CONTRIBUTING.md#solve-something-from-the-list) says how.

<!-- BEGIN open files -->

**veraPDF corpus, PDF/UA-1 and PDF/UA-2:** none.

**Techniques for accessible PDF:** 10

| File | What is wrong | Why PAVE does not know it | Help wanted |
| --- | --- | --- | --- |
| [UA1_Tpdf-G2_F02.pdf](https://github.com/pdf-association/techniques-for-accessible-pdf/blob/3e31095d8aeea941eccbbb766a23369374c2e9a6/fundamentals/2-text/G2_F02-Special-character-with-incorrect-Unicode-mapping/UA1_Tpdf-G2_F02.pdf) | A character with the Unicode value of another one | No rule compares the Unicode value of a character with its shape. |  |
| [UA1_Tpdf-G2_F03.pdf](https://github.com/pdf-association/techniques-for-accessible-pdf/blob/3e31095d8aeea941eccbbb766a23369374c2e9a6/fundamentals/2-text/G2_F03-Graphics-representing-text-incorrectly-tagged-as-figure/UA1_Tpdf-G2_F03.pdf) | A drawn word in a sentence that is a figure | No rule compares a figure with the text around it. | [#227](https://github.com/nullptrerror/pave-core/issues/227) |
| [UA1_Tpdf-G3_F02.pdf](https://github.com/pdf-association/techniques-for-accessible-pdf/blob/3e31095d8aeea941eccbbb766a23369374c2e9a6/fundamentals/3-content/G3_F02-Real-content-incorrectly-tagged/UA1_Tpdf-G3_F02.pdf) | A paragraph that is an artifact | `artifact-text` compares an artifact with the other text of the page, and here there is hardly any. |  |
| [UA1_Tpdf-G3_F03.pdf](https://github.com/pdf-association/techniques-for-accessible-pdf/blob/3e31095d8aeea941eccbbb766a23369374c2e9a6/fundamentals/3-content/G3_F03-Decorative-content-incorrectly-tagged-as-figure/UA1_Tpdf-G3_F03.pdf) | A background that is a figure | No rule notices a figure that lies behind the text. | [#225](https://github.com/nullptrerror/pave-core/issues/225) |
| [UA1_Tpdf-G4_F04.pdf](https://github.com/pdf-association/techniques-for-accessible-pdf/blob/3e31095d8aeea941eccbbb766a23369374c2e9a6/fundamentals/4-logical-content-order/G4_F04-Sidebar-incorrectly-located-in-the-document-s-content-order/UA1_Tpdf-G4_F04.pdf) | A sidebar at the wrong place of the order | `reading-order` only notices pages that are read from the bottom to the top, columns that are read across, and paragraphs whose own parts are in the wrong order. |  |
| [UA1_Tpdf-G5_F02.pdf](https://github.com/pdf-association/techniques-for-accessible-pdf/blob/3e31095d8aeea941eccbbb766a23369374c2e9a6/fundamentals/5-appropriate-semantics/G5_F02-Similar-real-content-inappropriately-tagged/UA1_Tpdf-G5_F02.pdf) | Two paragraphs that are tagged as one | No rule looks for two paragraphs in one tag. |  |
| [UA1_Tpdf-G5_F03.pdf](https://github.com/pdf-association/techniques-for-accessible-pdf/blob/3e31095d8aeea941eccbbb766a23369374c2e9a6/fundamentals/5-appropriate-semantics/G5_F03-Single-semantic-unit-of-content-inappropriately-tagged/UA1_Tpdf-G5_F03.pdf) | A paragraph around a picture that is tagged as two | `paragraph-text` looks for a sentence that goes on in the next paragraph, and here each part ends with a full stop. |  |
| [UA1_Tpdf-H_F03.pdf](https://github.com/pdf-association/techniques-for-accessible-pdf/blob/3e31095d8aeea941eccbbb766a23369374c2e9a6/headings/H_F03-Paragraph-incorrectly-tagged-as-H2/UA1_Tpdf-H_F03.pdf) | A paragraph that is a heading | `heading-style` compares headings with each other, and not with the paragraphs. | [#226](https://github.com/nullptrerror/pave-core/issues/226) |
| [UA1_Tpdf-H_F07.pdf](https://github.com/pdf-association/techniques-for-accessible-pdf/blob/3e31095d8aeea941eccbbb766a23369374c2e9a6/headings/H_F07-Both-title-and-top-level-headings-incorrectly-tagged-as-H1/UA1_Tpdf-H_F07.pdf) | A title and the first headings that are all of level 1 | No rule tells the title of a document from its first headings. |  |
| [UA1_Tpdf-L_F08.pdf](https://github.com/pdf-association/techniques-for-accessible-pdf/blob/3e31095d8aeea941eccbbb766a23369374c2e9a6/list/L_F08-List-item-substructure-incorrectly-tagged/UA1_Tpdf-L_F08.pdf) | A list item whose second part is outside the list | No rule looks at the text that follows a list. | [#224](https://github.com/nullptrerror/pave-core/issues/224) |

<!-- END open files -->

## Results that stay

PAVE also judges these files in another way than their authors. We have looked at each one and think that the finding helps, or that the standard says something else. **They still count as mistakes in all figures above.**

<!-- BEGIN kept files -->

| Count | Files | Why |
| --- | --- | --- |
| 12 | [7.2-t29-pass-a.pdf](https://github.com/veraPDF/veraPDF-corpus/blob/bb75f4f0073d9350dfd058c0162a367e6fadf25e/PDF_UA-1/7.2%20Text/7.2-t29-pass-a.pdf), [7.2-t29-pass-b.pdf](https://github.com/veraPDF/veraPDF-corpus/blob/bb75f4f0073d9350dfd058c0162a367e6fadf25e/PDF_UA-1/7.2%20Text/7.2-t29-pass-b.pdf), [7.2-t29-pass-c.pdf](https://github.com/veraPDF/veraPDF-corpus/blob/bb75f4f0073d9350dfd058c0162a367e6fadf25e/PDF_UA-1/7.2%20Text/7.2-t29-pass-c.pdf), [7.2-t29-pass-d.pdf](https://github.com/veraPDF/veraPDF-corpus/blob/bb75f4f0073d9350dfd058c0162a367e6fadf25e/PDF_UA-1/7.2%20Text/7.2-t29-pass-d.pdf), [7.2-t29-pass-e.pdf](https://github.com/veraPDF/veraPDF-corpus/blob/bb75f4f0073d9350dfd058c0162a367e6fadf25e/PDF_UA-1/7.2%20Text/7.2-t29-pass-e.pdf), [7.2-t29-pass-f.pdf](https://github.com/veraPDF/veraPDF-corpus/blob/bb75f4f0073d9350dfd058c0162a367e6fadf25e/PDF_UA-1/7.2%20Text/7.2-t29-pass-f.pdf), [8.4.4-t02-pass-a.pdf](https://github.com/veraPDF/veraPDF-corpus/blob/bb75f4f0073d9350dfd058c0162a367e6fadf25e/PDF_UA-2/8.4%20Text%20representation%20for%20content/8.4.4%20Declaring%20natural%20language/8.4.4-t02-pass-a.pdf), [8.4.4-t02-pass-b.pdf](https://github.com/veraPDF/veraPDF-corpus/blob/bb75f4f0073d9350dfd058c0162a367e6fadf25e/PDF_UA-2/8.4%20Text%20representation%20for%20content/8.4.4%20Declaring%20natural%20language/8.4.4-t02-pass-b.pdf), [8.4.4-t02-pass-c.pdf](https://github.com/veraPDF/veraPDF-corpus/blob/bb75f4f0073d9350dfd058c0162a367e6fadf25e/PDF_UA-2/8.4%20Text%20representation%20for%20content/8.4.4%20Declaring%20natural%20language/8.4.4-t02-pass-c.pdf), [8.4.4-t02-pass-d.pdf](https://github.com/veraPDF/veraPDF-corpus/blob/bb75f4f0073d9350dfd058c0162a367e6fadf25e/PDF_UA-2/8.4%20Text%20representation%20for%20content/8.4.4%20Declaring%20natural%20language/8.4.4-t02-pass-d.pdf), [8.4.4-t02-pass-e.pdf](https://github.com/veraPDF/veraPDF-corpus/blob/bb75f4f0073d9350dfd058c0162a367e6fadf25e/PDF_UA-2/8.4%20Text%20representation%20for%20content/8.4.4%20Declaring%20natural%20language/8.4.4-t02-pass-e.pdf), [8.4.4-t02-pass-f.pdf](https://github.com/veraPDF/veraPDF-corpus/blob/bb75f4f0073d9350dfd058c0162a367e6fadf25e/PDF_UA-2/8.4%20Text%20representation%20for%20content/8.4.4%20Declaring%20natural%20language/8.4.4-t02-pass-f.pdf) | They declare languages such as `portugue` or `p-pt`. The form of the tag is valid, but no such language is registered (`document-language/unknown`), so nobody can tell which one is meant. The other findings about languages follow from that. |
| 5 | [7.2-t41-fail-a.pdf](https://github.com/veraPDF/veraPDF-corpus/blob/bb75f4f0073d9350dfd058c0162a367e6fadf25e/PDF_UA-1/7.2%20Text/7.2-t41-fail-a.pdf), [7.2-t42-fail-a.pdf](https://github.com/veraPDF/veraPDF-corpus/blob/bb75f4f0073d9350dfd058c0162a367e6fadf25e/PDF_UA-1/7.2%20Text/7.2-t42-fail-a.pdf), [7.2-t43-fail-a.pdf](https://github.com/veraPDF/veraPDF-corpus/blob/bb75f4f0073d9350dfd058c0162a367e6fadf25e/PDF_UA-1/7.2%20Text/7.2-t43-fail-a.pdf), [7.2-t43-fail-b.pdf](https://github.com/veraPDF/veraPDF-corpus/blob/bb75f4f0073d9350dfd058c0162a367e6fadf25e/PDF_UA-1/7.2%20Text/7.2-t43-fail-b.pdf), [7.2-t43-fail-c.pdf](https://github.com/veraPDF/veraPDF-corpus/blob/bb75f4f0073d9350dfd058c0162a367e6fadf25e/PDF_UA-1/7.2%20Text/7.2-t43-fail-c.pdf) | Rows or columns of a table have different lengths. The Matterhorn Protocol says that PDF/UA-1 does not forbid that, but that it is nearly always a mistake. PAVE warns about it (`table-shape/irregular-row`) and names clause 7.5, while veraPDF names 7.2. |
| 2 | [7.21.3.1-t01-fail-c.pdf](https://github.com/veraPDF/veraPDF-corpus/blob/bb75f4f0073d9350dfd058c0162a367e6fadf25e/PDF_UA-1/7.21%20Fonts/7.21.3%20Composite%20fonts/7.21.3.1%20General/7.21.3.1-t01-fail-c.pdf), [7.21.3.1-t01-pass-d.pdf](https://github.com/veraPDF/veraPDF-corpus/blob/bb75f4f0073d9350dfd058c0162a367e6fadf25e/PDF_UA-1/7.21%20Fonts/7.21.3%20Composite%20fonts/7.21.3.1%20General/7.21.3.1-t01-pass-d.pdf) | For the supplement of a font, PDF/UA-1 asks for the opposite of what PDF/UA-2 does. The test set follows the later wording for both. |
| 1 | [7.1-t01-pass-b.pdf](https://github.com/veraPDF/veraPDF-corpus/blob/bb75f4f0073d9350dfd058c0162a367e6fadf25e/PDF_UA-1/7.1%20General/7.1-t01-pass-b.pdf) | A structure element refers to content that is not on the page (`file-syntax/marked-content-missing`). The file is about something else, and this is a second mistake in it. |
| 1 | [8.6-t01-fail-a.pdf](https://github.com/veraPDF/veraPDF-corpus/blob/bb75f4f0073d9350dfd058c0162a367e6fadf25e/PDF_UA-2/8.6%20Text%20string%20objects/8.6-t01-fail-a.pdf) | A text string has a wrong language. PAVE reports it, but names 8.4.4, which is about languages, and not 8.6 about text strings. |

<!-- END kept files -->

[`accuracy/reasons.json`](../accuracy/reasons.json) has all reasons of this page.

## The sets

| Set | Files | Who says what is right |
| --- | --- | --- |
| [veraPDF corpus](https://github.com/veraPDF/veraPDF-corpus), folders `PDF_UA-1` and `PDF_UA-2` | 435 | The veraPDF project. The name of each file has the clause and `pass` or `fail`. |
| [Techniques for accessible PDF](https://github.com/pdf-association/techniques-for-accessible-pdf) | 81 | The PDF Association. The name of each file says what it shows, and an `F` marks the wrong ones. |

The real documents come on top: files with tags of at most 1 MB that both programs can read and that do not say that they are PDF/UA-2, from a larger collection that we had at hand.

The files are not part of this repository. [`accuracy/sets.json`](../accuracy/sets.json) has the version of each set. If one is updated, all figures are measured again, because those of different files cannot be compared.

## How a file is counted

- **A wrong file of veraPDF is found** if a failure or a warning for PDF/UA names the clause that the file is about. A finding about another clause does not count: a file can have a second mistake, or the finding can be a false alarm. "Only another finding" has these files. Clause 7.18.7 only sends to 7.11, so a finding for 7.11 counts there.
- **A wrong file of the techniques is found** if one of the rules in `accuracy/techniques.json` has a finding. That file names the rules that are about the mistake. It is not enough that the file fails: all wrong files of this set also lack the entry that says that they are PDF/UA, so a program that looks for nothing else would notice every one. `H_F05` is left out: it should show a first heading of level 3, but the published file has one of level 1.
- **A right file passes** if it has no failure for PDF/UA. In the techniques, a failure for WCAG counts too. Warnings do not count.
- A file that cannot be scanned counts as wrong in both cases.
- **For a real document,** only failures count, by the clause of PDF/UA-1 that they name. A clause counts once for each document, however many places have the mistake. veraPDF names 7.18.1 for a link without a description, in addition to 7.18.5. The Matterhorn Protocol leaves links out there (28-004), so this 7.18.1 does not count.

## Limits

- **The files are small and made for tests.** Each one has a single mistake. The figures say little about how many problems are found in real documents, or how many findings there are wrong.
- **Both sets were also used during the development of the scanner.** Files that it has not seen can give lower figures.
- **Two programs that agree can both be wrong,** and neither notices what a person would. For the real documents, a judgement by people [is still needed](https://github.com/nullptrerror/pave-core/issues/228).
- **WCAG is hardly covered.** Neither set has judgements for it, and veraPDF does not check it.

## Run it again

```sh
cargo build --release -p pave-cli
node scripts/accuracy.mjs --pave target/release/pave
```

The first run downloads the files, about 90 MB. The output has the files whose result is another one than in `accuracy/results.json`. If a change of yours alters the figures, add `--write` and commit what it changes. `--what "text"` names the change in the table above.
