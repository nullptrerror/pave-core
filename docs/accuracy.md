# Accuracy

How often is `pave-core` right, and what does it miss? This page compares it with two public sets of test files that others have made and judged, with veraPDF on about 500 real documents, and with what can be seen on their pages. No expected result comes from this scanner.

The results are measured again for each pull request, with the same files and the same rules. [`accuracy/results.json`](../accuracy/results.json) and [`accuracy/documents.json`](../accuracy/documents.json) have a line for each file, so the changes of a commit show which mistakes PAVE learned to find, and which it lost.

## Results

<!-- BEGIN results -->

| Set | Wrong files found | By a failure | Only another finding | Nothing found | Right files that pass |
| --- | --- | --- | --- | --- | --- |
| veraPDF corpus, PDF/UA-1 and PDF/UA-2 | **233 of 240** (97.1 %) | 233 | 6 | 1 | **181 of 195** (92.8 %) |
| Techniques for accessible PDF | **32 of 39** (82.1 %) | 12 | 7 | 0 | **42 of 42** (100.0 %) |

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
| Techniques: the same with warnings and advice | 32 of 39 | 10 of 39 |
| Techniques: right files that pass | 42 of 42 | 42 of 42 |

<!-- END comparison -->

- **The veraPDF corpus is made by the veraPDF project,** to test veraPDF. It is right there by definition, and the figures of PAVE say how far both agree.
- **The techniques are published by the PDF Association,** and are the better comparison. But PAVE was developed with these files at hand, which can make its figures look better than they are for files that it has not seen. veraPDF reports only what the standard lets a program decide, so it has no warnings and no advice. The first row compares what both do, and the second one says what PAVE adds.
- For the techniques, each failure of veraPDF counts as one about the mistake, apart from the missing entry that says that the file is PDF/UA. For PAVE, only the rules in `accuracy/techniques.json` count.
- veraPDF is told which part of PDF/UA to check. PAVE reads it from the file.
- There is no comparison of the time, because the two do not do the same work: PAVE also checks WCAG, for which it draws the pages.

[`accuracy/verapdf.json`](../accuracy/verapdf.json) has the result for each file and the exact version, and `node scripts/accuracy-verapdf.mjs` measures it again. What veraPDF says about the mistakes on real pages is [further down](#the-same-mistakes-in-verapdf).

## Real documents

The files above are made for tests. These are PDFs with tags that others use:

- 360 are from the tests of 21 open source projects, made by many programs. People sent many of them because a program had a problem with them.
- 142 are published by public agencies and international organisations in 25 repositories on GitHub: forms, budgets, guidelines, letters and contracts in English, French, Italian, Spanish and Russian. Nobody chose them. [A script](../scripts/accuracy-source.mjs) puts the PDFs of a repository in the order of a hash of their names, and takes the first six with tags. [Add the documents of an agency that you know](../CONTRIBUTING.md#add-documents), best of all in another language.

Nobody has judged all of them, so there is no right or wrong here, only how far PAVE and veraPDF agree about the clauses of PDF/UA-1 that a document fails. Each difference is a place to look at: either of the two can be wrong.

<!-- BEGIN documents -->

| Real documents | Count |
| --- | --- |
| Clauses that fail in both | 2089 |
| Clauses that only fail in veraPDF 1.30.4 | 68 |
| Clauses that only fail in PAVE | 257 |
| Documents without a difference | 241 of 501 |
| Documents that veraPDF cannot read, so nothing is compared | 1 |

<!-- END documents -->

<details>
<summary>By clause</summary>

<!-- BEGIN clauses -->

| Clause | Both | Only veraPDF | Only PAVE |
| --- | --- | --- | --- |
| 5 | 348 | 0 | 140 ([example](https://github.com/ajrcarey/pdfium-render/blob/961941930463dd016ccce22014ba46c165da5a5d/test/links-test.pdf)) |
| 6.1 | 8 | 0 | 21 ([example](https://github.com/ajrcarey/pdfium-render/blob/961941930463dd016ccce22014ba46c165da5a5d/test/export-clip-crop-test.pdf)) |
| 6.2 | 46 | 0 | 0 |
| 7.1 | 459 | 0 | 3 ([example](https://github.com/pdfminer/pdfminer.six/blob/0bd92531dde2a51931503ddfacf26d8c529c0b63/samples/simple4.pdf)) |
| 7.2 | 176 | 27 ([example](https://github.com/apache/tika/blob/67c71c1e8724d951ff2190a8f5e9940fcb825a0b/tika-parsers/tika-parsers-standard/tika-parsers-standard-modules/tika-parser-pdf-module/src/test/resources/test-documents/testPDF_XFA_govdocs1_258578.pdf)) | 5 ([example](https://github.com/apache/xmlgraphics-fop/blob/4029fff9b470f11e8b7b9ee3dedb28888bf261f8/fop/test/pdf/accessibility/pdf/language.pdf)) |
| 7.3 | 113 | 0 | 29 ([example](https://github.com/apache/xmlgraphics-fop/blob/4029fff9b470f11e8b7b9ee3dedb28888bf261f8/fop/test/pdf/1.5/test.pdf)) |
| 7.4.2 | 26 | 0 | 0 |
| 7.4.4 | 2 | 0 | 0 |
| 7.5 | 53 | 0 | 10 ([example](https://github.com/pdf-association/safedocs/blob/68f730ab8c39204844112c499c5707b79878533b/CompactedSyntax/CompactedPDFSyntaxMatrix.pdf)) |
| 7.6 | 0 | 0 | 46 ([example](https://github.com/apache/tika/blob/67c71c1e8724d951ff2190a8f5e9940fcb825a0b/tika-parsers/tika-parsers-ml/tika-parser-nlp-module/src/test/resources/test-documents/testJournalParser.pdf)) |
| 7.7 | 0 | 1 ([example](https://github.com/mozilla/pdf.js/blob/901028623eabe97a7bd611627200d4a3659de4aa/test/pdfs/bug2025674.pdf)) | 0 |
| 7.9 | 21 | 0 | 0 |
| 7.10 | 23 | 0 | 0 |
| 7.11 | 1 | 0 | 0 |
| 7.15 | 4 | 0 | 0 |
| 7.16 | 1 | 0 | 0 |
| 7.18.1 | 91 | 0 | 1 ([example](https://github.com/SuffolkLITLab/massaccess/blob/54cdb25ae2be264f63b069742bd11965c10d4abc/html_output/2021-07-22_17.10/pdfs/Affidavit_Disclosing_Care_or_Custody_Proceeding.pdf)) |
| 7.18.3 | 115 | 0 | 0 |
| 7.18.4 | 74 | 0 | 1 ([example](https://github.com/pdfcpu/pdfcpu/blob/a21a372de6864eccd9e554df63c7950dfd1a4b47/pkg/testdata/signatures/adbe.pkcs7.detached/usageRights.pdf)) |
| 7.18.5 | 156 | 0 | 0 |
| 7.20 | 2 | 0 | 0 |
| 7.21.3.2 | 14 | 0 | 0 |
| 7.21.4.1 | 251 | 1 ([example](https://github.com/UglyToad/PdfPig/blob/292ccd9c9897ea8fc98c06e2d068505ed7a4b35a/src/UglyToad.PdfPig.Tests/Integration/SpecificTestDocuments/InvalidCast.pdf)) | 0 |
| 7.21.4.2 | 22 | 38 ([example](https://github.com/apache/pdfbox/blob/7cfbd1b7d79eb622f1e97e4f695068f32018c5ca/pdfbox/src/test/resources/input/PDFBOX-4531-bidi-ligature-2.pdf)) | 1 ([example](https://github.com/mozilla/pdf.js/blob/901028623eabe97a7bd611627200d4a3659de4aa/test/pdfs/issue6782.pdf)) |
| 7.21.5 | 5 | 1 ([example](https://github.com/apache/tika/blob/67c71c1e8724d951ff2190a8f5e9940fcb825a0b/tika-parsers/tika-parsers-standard/tika-parsers-standard-modules/tika-parser-pdf-module/src/test/resources/test-documents/testPDFVarious.pdf)) | 0 |
| 7.21.6 | 15 | 0 | 0 |
| 7.21.7 | 60 | 0 | 0 |
| 7.21.8 | 3 | 0 | 0 |

<!-- END clauses -->

</details>

### Why they differ

<!-- BEGIN differences -->

These are all 325 differences. We have looked at each one.

| Clause | Only in | Documents | Why | Who is right, in our view |
| --- | --- | --- | --- | --- |
| 5 | PAVE | 140 ([example](https://github.com/ajrcarey/pdfium-render/blob/961941930463dd016ccce22014ba46c165da5a5d/test/links-test.pdf)) | The document has no metadata at all, and so it also lacks the entry for PDF/UA. veraPDF names only 7.1 for that. | PAVE |
| 6.1 | PAVE | 10 ([example](https://github.com/ajrcarey/pdfium-render/blob/961941930463dd016ccce22014ba46c165da5a5d/test/export-clip-crop-test.pdf)) | The structure has content without a page, a loop, or identifiers that are used twice, which ISO 32000-1, 14.7 does not allow. veraPDF has no rule for it. | PAVE |
| 6.1 | PAVE | 6 ([example](https://github.com/apache/pdfbox/blob/7cfbd1b7d79eb622f1e97e4f695068f32018c5ca/pdfbox/src/test/resources/input/merge/PDFBOX-5762-722238.pdf)) | `/OCProperties` has no `/D`, which ISO 32000-1, 8.11.4.2 requires. veraPDF has no rule for it. | PAVE |
| 6.1 | PAVE | 5 ([example](https://github.com/apache/pdfbox/blob/7cfbd1b7d79eb622f1e97e4f695068f32018c5ca/pdfbox-layout-awt/src/test/resources/pdf/GlyphLayoutDIN91379Form_ActualText.pdf)) | Objects or page contents are damaged. veraPDF repairs or skips them without a word. | PAVE |
| 7.1 | PAVE | 2 ([example](https://github.com/pdfminer/pdfminer.six/blob/0bd92531dde2a51931503ddfacf26d8c529c0b63/samples/simple4.pdf)) | The title in the metadata is there, but empty. | PAVE |
| 7.1 | PAVE | 1 ([example](https://github.com/canada-ca/ucvdcc/blob/eb172fd073c76ef646e5f3eacc49cbcc29267fd3/final/SecureKey-UCVDCC-showcase.pdf)) | The same form draws the sign in front of each point of a list. It is first drawn inside of a tag, and then outside of any. veraPDF does not report the later ones. | PAVE |
| 7.2 | veraPDF | 23 ([example](https://github.com/mozilla/pdf.js/blob/901028623eabe97a7bd611627200d4a3659de4aa/test/pdfs/160F-2019.pdf)) | Rows or columns of a table have different lengths. The Matterhorn Protocol says that PDF/UA-1 does not forbid that, but that it is nearly always a mistake, so PAVE has a warning. | Depends on how the text is read |
| 7.2 | veraPDF | 1 ([example](https://github.com/apache/tika/blob/67c71c1e8724d951ff2190a8f5e9940fcb825a0b/tika-parsers/tika-parsers-standard/tika-parsers-standard-modules/tika-parser-pdf-module/src/test/resources/test-documents/testPDF_XFA_govdocs1_258578.pdf)) | The descriptions of fields have no language of their own. PAVE takes the one of their structure element. | Depends on how the text is read |
| 7.2 | veraPDF | 2 ([example](https://github.com/mozilla/pdf.js/blob/901028623eabe97a7bd611627200d4a3659de4aa/test/pdfs/type4psfunc.pdf)) | The title in the metadata of an object inside of the document has no language. PAVE only looks at the metadata of the document. | Depends on how the text is read |
| 7.2 | veraPDF | 1 ([example](https://github.com/italia/designers.italia.it/blob/08838b6e706b19fbcb821ba77a9112cc86b34a8b/static/files/resources/community/materiali-di-disseminazione/insegnare-design-per-la-pa/DI-Progettare-servizi-pubblici-virtuosi---presentazione.pdf)) | Three drawings without text have an empty `/Lang`. ISO 32000-1, 14.9.2 allows that for an unknown language, and PAVE only asks for the language of text. | Depends on how the text is read |
| 7.2 | PAVE | 1 ([example](https://github.com/cfpb/regulation-b-form-files/blob/45b0470a6420018a04892041c16592fca15a9489/print_es/Form%20C-8_es.pdf)) | Only the marks in the page content have a language. ISO 32000-1, 14.9.2 allows that for a `Span` that is not part of the structure, and these are paragraphs of it. The language is also wrong: it is English, and the text is Spanish. | Depends on how the text is read |
| 7.2 | PAVE | 4 ([example](https://github.com/apache/xmlgraphics-fop/blob/4029fff9b470f11e8b7b9ee3dedb28888bf261f8/fop/test/pdf/accessibility/pdf/language.pdf)) | The language is `x-unknown`. Its form is valid, but it does not say which language the text has. | PAVE |
| 7.3 | PAVE | 29 ([example](https://github.com/apache/xmlgraphics-fop/blob/4029fff9b470f11e8b7b9ee3dedb28888bf261f8/fop/test/pdf/1.5/test.pdf)) | A figure has no `/BBox`, which ISO 32000-1, 14.8.5.4 requires. veraPDF has no rule for it. | PAVE |
| 7.5 | PAVE | 10 ([example](https://github.com/pdf-association/safedocs/blob/68f730ab8c39204844112c499c5707b79878533b/CompactedSyntax/CompactedPDFSyntaxMatrix.pdf)) | Header cells have neither a `/Scope` nor cells that refer to them. veraPDF only asks whether each data cell has a header next to it. | PAVE |
| 7.6 | PAVE | 44 ([example](https://github.com/apache/tika/blob/67c71c1e8724d951ff2190a8f5e9940fcb825a0b/tika-parsers/tika-parsers-ml/tika-parser-nlp-module/src/test/resources/test-documents/testJournalParser.pdf)) | A list has labels, but no `/ListNumbering`. veraPDF has no rule for it. | PAVE |
| 7.6 | PAVE | 2 ([example](https://github.com/canada-ca/ucvdcc/blob/eb172fd073c76ef646e5f3eacc49cbcc29267fd3/docs/2020-08-13%20Tell-Us-Once-Prototype-Summary-Report%20(EN).pdf)) | The labels of a list are numbers, but its `/ListNumbering` says that it has none. veraPDF has no rule for it. | PAVE |
| 7.7 | veraPDF | 1 ([example](https://github.com/mozilla/pdf.js/blob/901028623eabe97a7bd611627200d4a3659de4aa/test/pdfs/bug2025674.pdf)) | A formula has MathML, but no `/Alt`. PDF/UA-1 asks for `/Alt` also then. The file is PDF 2.0, where MathML is enough for PDF/UA-2, so PAVE does not ask for more. | veraPDF |
| 7.18.1 | PAVE | 1 ([example](https://github.com/SuffolkLITLab/massaccess/blob/54cdb25ae2be264f63b069742bd11965c10d4abc/html_output/2021-07-22_17.10/pdfs/Affidavit_Disclosing_Care_or_Custody_Proceeding.pdf)) | The name of a field is only a space, so a screen reader has nothing to say. veraPDF only asks whether there is a name. | PAVE |
| 7.18.4 | PAVE | 1 ([example](https://github.com/pdfcpu/pdfcpu/blob/a21a372de6864eccd9e554df63c7950dfd1a4b47/pkg/testdata/signatures/adbe.pkcs7.detached/usageRights.pdf)) | The structure element of the field is not part of the tree. | PAVE |
| 7.21.4.1 | veraPDF | 1 ([example](https://github.com/UglyToad/PdfPig/blob/292ccd9c9897ea8fc98c06e2d068505ed7a4b35a/src/UglyToad.PdfPig.Tests/Integration/SpecificTestDocuments/InvalidCast.pdf)) | The font program is in the file, but its data is damaged. PAVE says that it could not be checked, and veraPDF that it is missing. | Depends on how the text is read |
| 7.21.4.2 | veraPDF | 37 ([example](https://github.com/apache/pdfbox/blob/7cfbd1b7d79eb622f1e97e4f695068f32018c5ca/pdfbox/src/test/resources/input/PDFBOX-4531-bidi-ligature-2.pdf)) | `/CIDSet` leaves out glyphs that are empty in the font program. PAVE only asks for those with an outline. | Depends on how the text is read |
| 7.21.4.2 | veraPDF | 1 ([example](https://github.com/UglyToad/PdfPig/blob/292ccd9c9897ea8fc98c06e2d068505ed7a4b35a/src/UglyToad.PdfPig.Tests/Integration/Documents/iron-ore-q2-q3-2013.pdf)) | `/CIDSet` names each glyph of both font programs. We counted them with another program. | PAVE |
| 7.21.4.2 | PAVE | 1 ([example](https://github.com/mozilla/pdf.js/blob/901028623eabe97a7bd611627200d4a3659de4aa/test/pdfs/issue6782.pdf)) | `/CIDSet` leaves out glyphs that have an outline. veraPDF cannot read this font program, because it is of another format than the file says. | PAVE |
| 7.21.5 | veraPDF | 1 ([example](https://github.com/apache/tika/blob/67c71c1e8724d951ff2190a8f5e9940fcb825a0b/tika-parsers/tika-parsers-standard/tika-parsers-standard-modules/tika-parser-pdf-module/src/test/resources/test-documents/testPDFVarious.pdf)) | The width of the `.notdef` glyph is wrong. Both programs report under 7.21.8 that the text uses this glyph, and PAVE leaves it at that. | Depends on how the text is read |

<!-- END differences -->

"Who is right" is what we think after reading the standard, the Matterhorn Protocol and the file. [Tell us](https://github.com/nullptrerror/pave-core/issues/new?template=1-pdf.yml) if you see it in another way.

## Findings that only PAVE has

Most warnings of PAVE are about what a page shows, such as a line that looks like a heading. No other program reports them, so somebody has to look at the page to know whether they are right.

For each of these findings, up to 10 places in the real documents are judged, and at most 3 in one document. A hash of the names chooses them, so nobody can take the easy ones.

<!-- BEGIN judged -->

**450 of 503 judged places are right (89.5 %).** Unclear: 22. Not judged yet: 0. No longer reported: 6 wrong and 0 right ones. Checked by a person: 0.

<details>
<summary>By finding</summary>

| Finding | Documents | Places | Right | Wrong | Unclear | Wrong, solved | Right, lost | Not judged yet |
| --- | --- | --- | --- | --- | --- | --- | --- | --- |
| `actual-text/blank` | 1 | 1 | 1 | 0 | 0 | 0 | 0 | 0 |
| `alt-quality/looks-generated` | 14 | 25 | 15 | 0 | 0 | 0 | 0 | 0 |
| `artifact-text/in-body` | 15 | 191 | 13 | 2 | 1 | 1 | 0 | 0 |
| `change-on-input/unexpected` | 1 | 1 | 0 | 0 | 1 | 0 | 0 | 0 |
| `drawn-text/no-alternative` | 4 | 13 | 4 | 5 | 0 | 0 | 0 | 0 |
| `field-name-quality/placeholder` | 8 | 9 | 6 | 1 | 0 | 0 | 0 | 0 |
| `header-cells/contradictory-scope` | 1 | 1 | 0 | 1 | 0 | 0 | 0 | 0 |
| `heading-text/in-list` | 12 | 76 | 16 | 0 | 0 | 0 | 0 | 0 |
| `heading-text/in-paragraph` | 106 | 1033 | 24 | 3 | 4 | 0 | 0 | 0 |
| `heading-text/paragraph` | 9 | 27 | 9 | 1 | 0 | 0 | 0 | 0 |
| `heading-text/split` | 3 | 4 | 1 | 2 | 1 | 0 | 0 | 0 |
| `heading-text/title-level` | 3 | 3 | 3 | 0 | 0 | 0 | 0 | 0 |
| `language-script/other` | 3 | 53 | 7 | 0 | 0 | 0 | 0 | 0 |
| `language-words/other` | 27 | 301 | 14 | 0 | 0 | 0 | 0 | 0 |
| `link-color/similar` | 8 | 82 | 10 | 0 | 1 | 0 | 0 | 0 |
| `link-name/missing` | 15 | 102 | 16 | 0 | 0 | 0 | 0 | 0 |
| `list-label/in-body` | 85 | 682 | 18 | 0 | 0 | 0 | 0 | 0 |
| `list-tagging/paragraphs` | 20 | 55 | 16 | 1 | 1 | 0 | 0 | 0 |
| `list-tagging/split` | 30 | 78 | 18 | 0 | 0 | 0 | 0 | 0 |
| `note-label/missing` | 35 | 219 | 18 | 1 | 0 | 0 | 0 | 0 |
| `note-reference/none` | 23 | 141 | 14 | 1 | 0 | 0 | 0 | 0 |
| `off-page-content/tagged` | 7 | 8 | 2 | 5 | 0 | 1 | 0 | 0 |
| `paragraph-text/several` | 19 | 43 | 14 | 0 | 0 | 0 | 0 | 0 |
| `paragraph-text/split` | 34 | 109 | 18 | 0 | 0 | 0 | 0 | 0 |
| `reading-order/across-columns` | 5 | 6 | 3 | 1 | 0 | 0 | 0 | 0 |
| `reading-order/upwards` | 9 | 17 | 7 | 3 | 0 | 0 | 0 | 0 |
| `role-map-meaning/caption` | 2 | 9 | 3 | 3 | 0 | 0 | 0 | 0 |
| `role-map-meaning/heading` | 8 | 120 | 11 | 3 | 0 | 0 | 0 | 0 |
| `running-header/tagged` | 21 | 344 | 14 | 3 | 0 | 0 | 0 | 0 |
| `scanned-page/hidden-text` | 2 | 2 | 2 | 0 | 0 | 0 | 0 | 0 |
| `scanned-page/no-text` | 3 | 23 | 2 | 4 | 0 | 0 | 0 | 0 |
| `table-cells/missing` | 73 | 643 | 12 | 1 | 3 | 0 | 0 | 0 |
| `table-cells/one-line` | 24 | 113 | 9 | 0 | 7 | 0 | 0 | 0 |
| `table-shape/irregular-row` | 41 | 487 | 15 | 0 | 1 | 0 | 0 | 0 |
| `tagged-drawing/no-figure` | 86 | 549 | 17 | 0 | 0 | 0 | 0 | 0 |
| `tagged-image/no-alternative` | 19 | 72 | 13 | 2 | 0 | 1 | 0 | 0 |
| `text-contrast/artifact` | 22 | 1827 | 17 | 2 | 0 | 0 | 0 | 0 |
| `text-contrast/below-aa` | 76 | 3921 | 12 | 0 | 1 | 1 | 0 | 0 |
| `text-contrast/below-aaa` | 101 | 2989 | 14 | 0 | 0 | 0 | 0 | 0 |
| `title-quality/looks-generated` | 6 | 6 | 6 | 0 | 0 | 0 | 0 | 0 |
| `toc-target/not-a-heading` | 15 | 271 | 16 | 0 | 0 | 0 | 0 | 0 |
| `toc-target/wrong-heading` | 8 | 30 | 4 | 6 | 0 | 0 | 0 | 0 |
| `unicode-mapping/other-letters` | 2 | 3 | 3 | 0 | 0 | 0 | 0 | 0 |
| `url-text/no-link` | 66 | 184 | 13 | 2 | 1 | 2 | 0 | 0 |

</details>

<!-- END judged -->

- **A place is right** if somebody who makes the document accessible would change something there, and the finding says what.
- **This share rises when we solve a wrong place,** and that alone does not help with your documents. A fair measure is the first look at documents that no rule was made with. On 2026-12-26, we judged 221 places in the 142 documents of agencies before any rule changed: 173 right, 40 wrong and 8 unclear. That is 81 % of the clear ones. In the documents that the rules were made with, it was 95.5 %.
- **An AI assistant that works on PAVE has judged all places so far,** from pictures of the pages and from the files. That is better than no answer, but it is not independent. Your judgement counts more: [it takes a few minutes and no code](../CONTRIBUTING.md#look-at-a-page).
- **This is not the share of all findings.** A finding with thousands of places counts as much as one with ten. What PAVE misses is [below](#mistakes-on-whole-pages).
- Findings about a plain fact are left out, such as a long document without bookmarks. `facts` in [`accuracy/judged.json`](../accuracy/judged.json) has them, and `judged` each place with its judgement.

### Places to solve

<!-- BEGIN judged places -->

| Judgement | Finding | Why | Where |
| --- | --- | --- | --- |
| Wrong | `artifact-text/in-body` | These are the glyphs of a logo. | [adobeImplOfPDFSpec.pdf](https://github.com/pdfcpu/pdfcpu/blob/a21a372de6864eccd9e554df63c7950dfd1a4b47/pkg/testdata/adobeImplOfPDFSpec.pdf), p. 1 |
| Wrong | `artifact-text/in-body` | A part of the page footer. | [markers.pdf](https://github.com/apache/xmlgraphics-fop/blob/4029fff9b470f11e8b7b9ee3dedb28888bf261f8/fop/test/pdf/accessibility/pdf/markers.pdf), p. 2 |
| Wrong | `drawn-text/no-alternative` | A symbol in a `Figure`, and no text that was turned into shapes. The finding about the missing `/Alt` is enough. | [9789240093362-eng.pdf](https://github.com/WorldHealthOrganization/who-iris/blob/bc7e22c3f6ee56bcf59b4f9a24edfa34df8ab707/uploads/9789240093362-eng/9789240093362-eng.pdf), p. 77, [9789240101197-eng.pdf](https://github.com/WorldHealthOrganization/who-iris/blob/bc7e22c3f6ee56bcf59b4f9a24edfa34df8ab707/uploads/9789240101197-eng/9789240101197-eng.pdf), p. 25, [9789240093362-eng.pdf](https://github.com/WorldHealthOrganization/who-iris/blob/bc7e22c3f6ee56bcf59b4f9a24edfa34df8ab707/uploads/9789240093362-eng/9789240093362-eng.pdf), p. 77, [9789240101197-eng.pdf](https://github.com/WorldHealthOrganization/who-iris/blob/bc7e22c3f6ee56bcf59b4f9a24edfa34df8ab707/uploads/9789240101197-eng/9789240101197-eng.pdf), p. 66, [9789240101197-eng.pdf](https://github.com/WorldHealthOrganization/who-iris/blob/bc7e22c3f6ee56bcf59b4f9a24edfa34df8ab707/uploads/9789240101197-eng/9789240101197-eng.pdf), p. 32 |
| Wrong | `field-name-quality/placeholder` | The visible label next to the field has the same words. | [annotation-choice-widget.pdf](https://github.com/mozilla/pdf.js/blob/901028623eabe97a7bd611627200d4a3659de4aa/test/pdfs/annotation-choice-widget.pdf), p. 1 |
| Wrong | `header-cells/contradictory-scope` | The cell above the names of the rows, and its `/Scope` is right. The mistake is in the last cell of the row, which is a `TD`. | [2020 Autumn Section 508 Program Maturity Report - Executive Summary.pdf](https://github.com/GSA/Assets.Section508.gov/blob/c1d8f46b9cca483e744772229b91bbfcb8665381/assets/files/assessment/2019-2023/2020%20Autumn%20Section%20508%20Program%20Maturity%20Report%20-%20Executive%20Summary.pdf), p. 18 |
| Wrong | `heading-text/in-paragraph` | Large sample text, and no heading. | [kitchen-sink-accessible.pdf](https://github.com/foliojs/pdfkit/blob/db4c2b7fb85bc59a5371931aedda4e41a567bbc2/examples/kitchen-sink-accessible.pdf), p. 1 |
| Wrong | `heading-text/in-paragraph` | A link in large type, and no heading. | [kitchen-sink-accessible.pdf](https://github.com/foliojs/pdfkit/blob/db4c2b7fb85bc59a5371931aedda4e41a567bbc2/examples/kitchen-sink-accessible.pdf), p. 4 |
| Wrong | `heading-text/in-paragraph` | The name of the agency that sends the notice. The title is three lines below. | [PDFBOX-6261-085992.pdf](https://github.com/apache/pdfbox/blob/7cfbd1b7d79eb622f1e97e4f695068f32018c5ca/pdfbox/src/test/resources/org/apache/pdfbox/pdmodel/documentinterchange/logicalstructure/PDFBOX-6261-085992.pdf), p. 1 |
| Wrong | `heading-text/paragraph` | A question of a list of questions and answers. It is long, and still the heading of its answer. | [2 CFR Revised FAQs.pdf](https://github.com/GSA/COFFA.gov/blob/b565b609bbaf5dc5879118af9c53dfd8f8a69107/assets/files/2%20CFR%20Revised%20FAQs.pdf), p. 21 |
| Wrong | `heading-text/split` | Two labels of a form. The first belongs to one field, and the second to the columns below it. | [md502CR-TY2023.pdf](https://github.com/codeforamerica/vita-min/blob/bdfa953b96219dd8d854a8861a03d5efd85cab4c/app/lib/pdfs/md502CR-TY2023.pdf), p. 2 |
| Wrong | `heading-text/split` | Two headings: part G, which is reserved, and part H. | [md502CR-TY2023.pdf](https://github.com/codeforamerica/vita-min/blob/bdfa953b96219dd8d854a8861a03d5efd85cab4c/app/lib/pdfs/md502CR-TY2023.pdf), p. 8 |
| Wrong | `list-tagging/paragraphs` | A table of contents, and no list. It needs a `TOC`. | [cgu_api_sfip_r2p_bac_a_sable_2025_v3.0.pdf](https://github.com/etalab/data_pass/blob/19658fc0a744de42bbde669d51625afe1e1583fb/public/cgus/dgfip/cgu_api_sfip_r2p_bac_a_sable_2025_v3.0.pdf), p. 3 |
| Wrong | `note-label/missing` | The `Note` has nothing but blanks, so there is no note. | [2016-ed.pdf](https://github.com/uscensusbureau/the-opportunity-project/blob/ae38f64261284bf861098b19f4a609de9dc686c2/files/2016-ed.pdf), p. 1 |
| Wrong | `note-reference/none` | The `Note` has nothing but blanks, so there is no note. | [2016-ed.pdf](https://github.com/uscensusbureau/the-opportunity-project/blob/ae38f64261284bf861098b19f4a609de9dc686c2/files/2016-ed.pdf), p. 1 |
| Wrong | `off-page-content/tagged` | Only a blank lies outside of the page. Nobody hears it. | [ModuleIIIwebrev.3.27.17.pdf](https://github.com/codeforamerica/court.atlantaga.gov/blob/91087df926deb079ac1e132db5b19df6893d55da/pdfs/ModuleIIIwebrev.3.27.17.pdf), p. 1, [NRC.pdf](https://github.com/GSA/CFO.gov/blob/df9e99861dce40be9bb32dcbcbb106182100ca02/wp-content-2/Supplemental-Data-Call-2020/NRC.pdf), p. 5, [all_5-Paniere_dataset_open_data.pdf](https://github.com/italia/pianotriennale-ict.italia.it/blob/e104d6a3ca021273db3a4e435381d08fa23d567a/assets/pdf/2017-2019/all_5-Paniere_dataset_open_data.pdf), p. 20, [DOE.pdf](https://github.com/GSA/CFO.gov/blob/df9e99861dce40be9bb32dcbcbb106182100ca02/wp-content-2/Supplemental-Data-Call-2020/DOE.pdf), p. 7, [ModuleIIIwebrev.3.27.17.pdf](https://github.com/codeforamerica/court.atlantaga.gov/blob/91087df926deb079ac1e132db5b19df6893d55da/pdfs/ModuleIIIwebrev.3.27.17.pdf), p. 1 |
| Wrong | `reading-order/across-columns` | Questions with the answers "yes" and "no" next to them are read row by row. | [issue9972-2.pdf](https://github.com/mozilla/pdf.js/blob/901028623eabe97a7bd611627200d4a3659de4aa/test/pdfs/issue9972-2.pdf), p. 1 |
| Wrong | `reading-order/upwards` | Labels in a drawing, which have no order from the top to the bottom. | [path_ext_oddeven.pdf](https://github.com/UglyToad/PdfPig/blob/292ccd9c9897ea8fc98c06e2d068505ed7a4b35a/src/UglyToad.PdfPig.Tests/Integration/Documents/path_ext_oddeven.pdf), p. 1 |
| Wrong | `reading-order/upwards` | The values of a bar chart, which have no order from the top to the bottom. | [quelques-chiffres-clés-des-défis-eig.pdf](https://github.com/etalab/site-aic-v2/blob/6c0fea967ca285d25128777fd39772502db78478/site/static/img/quelques-chiffres-cl%C3%A9s-des-d%C3%A9fis-eig.pdf), p. 6, [quelques-chiffres-clés-des-défis-eig.pdf](https://github.com/etalab/site-aic-v2/blob/6c0fea967ca285d25128777fd39772502db78478/site/static/img/quelques-chiffres-cl%C3%A9s-des-d%C3%A9fis-eig.pdf), p. 3 |
| Wrong | `role-map-meaning/caption` | The style is used for its looks. The text is a term of a glossary, and no caption. | [NIST.SP.800-63-3.pdf](https://github.com/canada-ca/PCTF-CCP/blob/52a70f4a845ccd28c5fe4abe2eed23654b026b14/docs/RelatedPolicies/NIST.SP.800-63-3.pdf), p. 55, [NIST.SP.800-63-3.pdf](https://github.com/canada-ca/PCTF-CCP/blob/52a70f4a845ccd28c5fe4abe2eed23654b026b14/docs/RelatedPolicies/NIST.SP.800-63-3.pdf), p. 54 |
| Wrong | `role-map-meaning/caption` | The style is used for its looks. The text is a heading, and no caption. | [NIST.SP.800-63-3.pdf](https://github.com/canada-ca/PCTF-CCP/blob/52a70f4a845ccd28c5fe4abe2eed23654b026b14/docs/RelatedPolicies/NIST.SP.800-63-3.pdf), p. 35 |
| Wrong | `role-map-meaning/heading` | The heading style is used for its looks. The text is no heading. | [495712.pdf](https://github.com/openpreserve/format-corpus/blob/be8d9e968cf857859ef2da032baaaa37252bd977/govdocs1-error-pdfs/error_set_1/495712.pdf), p. 1 |
| Wrong | `role-map-meaning/heading` | The heading style is used for its looks. The text is an address. | [495712.pdf](https://github.com/openpreserve/format-corpus/blob/be8d9e968cf857859ef2da032baaaa37252bd977/govdocs1-error-pdfs/error_set_1/495712.pdf), p. 1 |
| Wrong | `role-map-meaning/heading` | The heading style is used for its looks. The text is the caption of a table. | [NIST.SP.800-63-3.pdf](https://github.com/canada-ca/PCTF-CCP/blob/52a70f4a845ccd28c5fe4abe2eed23654b026b14/docs/RelatedPolicies/NIST.SP.800-63-3.pdf), p. 37 |
| Wrong | `running-header/tagged` | The title of the slide. The titles of the next slides only differ in a number. | [November Innovation Exchange UEI - Nov 18 2021.pdf](https://github.com/GSA/COFFA.gov/blob/b565b609bbaf5dc5879118af9c53dfd8f8a69107/_unpublished/wp-content/2021/11/November%20Innovation%20Exchange%20UEI%20-%20Nov%2018%202021.pdf), p. 15 |
| Wrong | `running-header/tagged` | The end of the title of the slide. | [2020-08-13 Tell-Us-Once-Prototype-Summary-Report (EN).pdf](https://github.com/canada-ca/ucvdcc/blob/eb172fd073c76ef646e5f3eacc49cbcc29267fd3/docs/2020-08-13%20Tell-Us-Once-Prototype-Summary-Report%20(EN).pdf), p. 24 |
| Wrong | `running-header/tagged` | The number of the project that the page is about. Each page has another one. | [livretevcloture.pdf](https://github.com/etalab/site-aic-v2/blob/6c0fea967ca285d25128777fd39772502db78478/site/static/img/livretevcloture.pdf), p. 11 |
| Wrong | `scanned-page/no-text` | The picture is all white, so there is no text to recognize. | [testPDF_Version.11.x.PDFA-1b.pdf](https://github.com/apache/tika/blob/67c71c1e8724d951ff2190a8f5e9940fcb825a0b/tika-parsers/tika-parsers-standard/tika-parsers-standard-modules/tika-parser-pdf-module/src/test/resources/test-documents/testPDF_Version.11.x.PDFA-1b.pdf), p. 1 |
| Wrong | `scanned-page/no-text` | The page has text. It is marked as an artifact, which another finding says. | [November Innovation Exchange UEI - Nov 18 2021.pdf](https://github.com/GSA/COFFA.gov/blob/b565b609bbaf5dc5879118af9c53dfd8f8a69107/_unpublished/wp-content/2021/11/November%20Innovation%20Exchange%20UEI%20-%20Nov%2018%202021.pdf), p. 37, [November Innovation Exchange UEI - Nov 18 2021.pdf](https://github.com/GSA/COFFA.gov/blob/b565b609bbaf5dc5879118af9c53dfd8f8a69107/_unpublished/wp-content/2021/11/November%20Innovation%20Exchange%20UEI%20-%20Nov%2018%202021.pdf), p. 27, [November Innovation Exchange UEI - Nov 18 2021.pdf](https://github.com/GSA/COFFA.gov/blob/b565b609bbaf5dc5879118af9c53dfd8f8a69107/_unpublished/wp-content/2021/11/November%20Innovation%20Exchange%20UEI%20-%20Nov%2018%202021.pdf), p. 29 |
| Wrong | `table-cells/missing` | A table that was made for tests and has no text for a header. | [table_row-col-span.pdf](https://github.com/apache/xmlgraphics-fop/blob/4029fff9b470f11e8b7b9ee3dedb28888bf261f8/fop/test/pdf/accessibility/pdf/table_row-col-span.pdf), p. 1 |
| Wrong | `tagged-image/no-alternative` | The picture is fully transparent, so there is nothing to describe. | [suivi-et-évaluation-du-programme-eig.pdf](https://github.com/etalab/site-aic-v2/blob/6c0fea967ca285d25128777fd39772502db78478/site/static/img/suivi-et-%C3%A9valuation-du-programme-eig.pdf), p. 16, [DHS.ST.SVIP-Call-Preventing-Forgery-Interop-Test-Plan-Phase-1.pdf](https://github.com/canada-ca/ucvdcc/blob/eb172fd073c76ef646e5f3eacc49cbcc29267fd3/docs/DHS.ST.SVIP-Call-Preventing-Forgery-Interop-Test-Plan-Phase-1.pdf), p. 1 |
| Wrong | `text-contrast/artifact` | An area covers the text, so nobody sees it. | [suivi-et-évaluation-du-programme-eig.pdf](https://github.com/etalab/site-aic-v2/blob/6c0fea967ca285d25128777fd39772502db78478/site/static/img/suivi-et-%C3%A9valuation-du-programme-eig.pdf), p. 5 |
| Wrong | `text-contrast/artifact` | The number has nearly the color of its background. It was hidden on purpose. | [10-24-reducing-administrative-burden-a-states-perspective.pdf](https://github.com/GSA/COFFA.gov/blob/b565b609bbaf5dc5879118af9c53dfd8f8a69107/_unpublished/wp-content/2021/10-24-reducing-administrative-burden-a-states-perspective.pdf), p. 24 |
| Wrong | `toc-target/wrong-heading` | The entry leads to the matching caption. The mistake is that the caption is tagged as a `P`. | [2018 Final Budget Outcome (1).pdf](https://github.com/worldbank/budget-and-expenditure-documents/blob/5ce0a8966d6ab4ec3d2cfa933060d8a6922ed6b1/Papua%20Nueva%20Guinea/Execution/2018%20Final%20Budget%20Outcome%20(1).pdf), p. 5, [SpecificheTecnicheServiziCooperativiJWT_v1.1.0.pdf](https://github.com/italia/ansc/blob/852a4564b85a45cdb5f25da24e5df4e18011d619/docs/Note/SpecificheTecnicheServiziCooperativiJWT/SpecificheTecnicheServiziCooperativiJWT_v1.1.0.pdf), p. 2, [all_3-Quadro_sinottico_spesa_PAC.pdf](https://github.com/italia/pianotriennale-ict.italia.it/blob/e104d6a3ca021273db3a4e435381d08fa23d567a/assets/pdf/2017-2019/all_3-Quadro_sinottico_spesa_PAC.pdf), p. 4, [FOR-PUBLIC-REVIEW-PSP-PCTF-Version 1.1.pdf](https://github.com/canada-ca/PCTF-CCP/blob/52a70f4a845ccd28c5fe4abe2eed23654b026b14/Version1_1/Previous_Doc_Versions/FOR-PUBLIC-REVIEW-PSP-PCTF-Version%201.1.pdf), p. 7, [2018 Final Budget Outcome (1).pdf](https://github.com/worldbank/budget-and-expenditure-documents/blob/5ce0a8966d6ab4ec3d2cfa933060d8a6922ed6b1/Papua%20Nueva%20Guinea/Execution/2018%20Final%20Budget%20Outcome%20(1).pdf), p. 5, [SpecificheTecnicheServiziCooperativiJWT_v1.1.0.pdf](https://github.com/italia/ansc/blob/852a4564b85a45cdb5f25da24e5df4e18011d619/docs/Note/SpecificheTecnicheServiziCooperativiJWT/SpecificheTecnicheServiziCooperativiJWT_v1.1.0.pdf), p. 2 |
| Wrong | `url-text/no-link` | The name of an XML namespace, in a sentence about it. | [xdp_2.0.pdf](https://github.com/pdfcpu/pdfcpu/blob/a21a372de6864eccd9e554df63c7950dfd1a4b47/pkg/testdata/xdp_2.0.pdf), p. 9 |
| Wrong | `url-text/no-link` | An example of an address, which does not exist. | [fpki-profiles-pivi-13.pdf](https://github.com/GSA/idmanagement.gov/blob/b52f7abb3180c3b1beee0c088aaca10cf5989e30/docs/archived/fpki-profiles-pivi-13.pdf), p. 9 |
| Unclear | `artifact-text/in-body` | The label of a field. The name of the field (`/TU`) says the same, so people hear it. | [Notice_of_Limited_Appearance.pdf](https://github.com/SuffolkLITLab/massaccess/blob/54cdb25ae2be264f63b069742bd11965c10d4abc/html_output/2020-10-31_22.43/pdfs/Notice_of_Limited_Appearance.pdf), p. 1 |
| Unclear | `change-on-input/unexpected` | The script sends the form, but only after the Enter key. | [0000505.pdf](https://github.com/UglyToad/PdfPig/blob/292ccd9c9897ea8fc98c06e2d068505ed7a4b35a/src/UglyToad.PdfPig.Tests/Integration/SpecificTestDocuments/0000505.pdf), p. 1 |
| Unclear | `heading-text/in-paragraph` | A line with amounts below a title. The page content calls it a heading, and the structure does not. | [PDFBOX-4417-001031.pdf](https://github.com/apache/pdfbox/blob/7cfbd1b7d79eb622f1e97e4f695068f32018c5ca/pdfbox/src/test/resources/input/merge/PDFBOX-4417-001031.pdf), p. 1, [PDFBOX-4417-001031.pdf](https://github.com/apache/pdfbox/blob/7cfbd1b7d79eb622f1e97e4f695068f32018c5ca/pdfbox/src/test/resources/input/merge/PDFBOX-4417-001031.pdf), p. 1 |
| Unclear | `heading-text/in-paragraph` | A bold sentence that leads to a list. It can be a heading or a paragraph. | [ModuleIIIwebrev.3.27.17.pdf](https://github.com/codeforamerica/court.atlantaga.gov/blob/91087df926deb079ac1e132db5b19df6893d55da/pdfs/ModuleIIIwebrev.3.27.17.pdf), p. 1 |
| Unclear | `heading-text/in-paragraph` | A bold line of a form with a label and its value. It can be a heading or a paragraph. | [fpki-fbca-cp-2305.pdf](https://github.com/GSA/idmanagement.gov/blob/b52f7abb3180c3b1beee0c088aaca10cf5989e30/docs/archived/fpki-fbca-cp-2305.pdf), p. 1 |
| Unclear | `heading-text/split` | The names of a country and of its ministry. They can be one heading or two. | [en-1646133327-The Citizens Budget for the Financial year 2021_21 FINAL.pdf](https://github.com/worldbank/budget-and-expenditure-documents/blob/5ce0a8966d6ab4ec3d2cfa933060d8a6922ed6b1/Tanzania/Budget/Initial/2022/en-1646133327-The%20Citizens%20Budget%20for%20the%20Financial%20year%202021_21%20FINAL.pdf), p. 1 |
| Unclear | `link-color/similar` | A row of links in the footer. The lines between them also show that they are links. | [webCapture.pdf](https://github.com/openpreserve/format-corpus/blob/be8d9e968cf857859ef2da032baaaa37252bd977/pdfCabinetOfHorrors/webCapture.pdf), p. 3 |
| Unclear | `list-tagging/paragraphs` | Numbered rows of a form. A table fits better than a list. | [testPDF_XFA_govdocs1_258578.pdf](https://github.com/apache/tika/blob/67c71c1e8724d951ff2190a8f5e9940fcb825a0b/tika-parsers/tika-parsers-standard/tika-parsers-standard-modules/tika-parser-pdf-module/src/test/resources/test-documents/testPDF_XFA_govdocs1_258578.pdf), p. 1 |
| Unclear | `table-cells/missing` | The element has no content on a page, so nobody can see what it stands for. | [issue-90-example.pdf](https://github.com/jsvine/pdfplumber/blob/af4c1b149d736e876197c345a6b0378d17b3d189/tests/pdfs/issue-90-example.pdf), [TOME 1 LFR2021.pdf](https://github.com/worldbank/budget-and-expenditure-documents/blob/5ce0a8966d6ab4ec3d2cfa933060d8a6922ed6b1/Madagascar/Budget/Revised/revised%202021/TOME%201%20LFR2021.pdf) |
| Unclear | `table-cells/missing` | A table in a cell of another table, whose header cells also apply here. | [fpki-profiles-pivi-13.pdf](https://github.com/GSA/idmanagement.gov/blob/b52f7abb3180c3b1beee0c088aaca10cf5989e30/docs/archived/fpki-profiles-pivi-13.pdf), p. 46 |
| Unclear | `table-cells/one-line` | The element has no content on a page, so nobody can see what it stands for. | [smaskdim.pdf](https://github.com/mozilla/pdf.js/blob/901028623eabe97a7bd611627200d4a3659de4aa/test/pdfs/smaskdim.pdf), [iron-ore-q2-q3-2013.pdf](https://github.com/UglyToad/PdfPig/blob/292ccd9c9897ea8fc98c06e2d068505ed7a4b35a/src/UglyToad.PdfPig.Tests/Integration/Documents/iron-ore-q2-q3-2013.pdf), [structure_no_parent_tree.pdf](https://github.com/mozilla/pdf.js/blob/901028623eabe97a7bd611627200d4a3659de4aa/test/pdfs/structure_no_parent_tree.pdf), p. 1, [type4psfunc.pdf](https://github.com/mozilla/pdf.js/blob/901028623eabe97a7bd611627200d4a3659de4aa/test/pdfs/type4psfunc.pdf), [issue-90-example.pdf](https://github.com/jsvine/pdfplumber/blob/af4c1b149d736e876197c345a6b0378d17b3d189/tests/pdfs/issue-90-example.pdf), [Model_form_A-10(a).pdf](https://github.com/cfpb/prepaid-disclosure-files/blob/d42490a54a9620d757b0d6502be862780f42080e/print/cfpb_GovtCardShortForm_(A-10(a))/Model_form_A-10(a).pdf), [Sample_form_A-10(f).pdf](https://github.com/cfpb/prepaid-disclosure-files/blob/d42490a54a9620d757b0d6502be862780f42080e/print/cfpb_LongForm_(A-10(f))/Sample_form_A-10(f).pdf) |
| Unclear | `table-shape/irregular-row` | The element has no content on a page, so nobody can see what it stands for. | [issue-90-example.pdf](https://github.com/jsvine/pdfplumber/blob/af4c1b149d736e876197c345a6b0378d17b3d189/tests/pdfs/issue-90-example.pdf) |
| Unclear | `text-contrast/below-aa` | A watermark. It can be meant as decoration. | [issue17069.pdf](https://github.com/mozilla/pdf.js/blob/901028623eabe97a7bd611627200d4a3659de4aa/test/pdfs/issue17069.pdf), p. 1 |
| Unclear | `url-text/no-link` | The same address is a link just before it. | [436840.pdf](https://github.com/openpreserve/format-corpus/blob/be8d9e968cf857859ef2da032baaaa37252bd977/govdocs1-error-pdfs/error_set_1/436840.pdf), p. 11 |

<!-- END judged places -->

## Mistakes on whole pages

The figures above say how often a finding is right. These say how much of what is wrong PAVE finds. For some pages of the real documents, drawn by chance, [`accuracy/pages.json`](../accuracy/pages.json) has everything that is wrong there.

<!-- BEGIN pages -->

**PAVE finds 88 of 144 mistakes on the 30 newest pages at their place (61.1 %).** It was 88 (61.1 %) when they were drawn, before a rule could be made for them. For 14 others, it only says that the document has such a mistake. It misses 42. Pages checked by a person: 0.

| Pages drawn on | Pages | Mistakes | Found when they were drawn | Found now | Found without the place | Missed |
| --- | --- | --- | --- | --- | --- | --- |
| 2026-12-26 11:16 UTC | 30 | 144 | 88 (61.1 %) | 88 (61.1 %) | 14 | 42 |
| 2026-12-26 08:33 UTC | 28 | 114 | 65 (57.0 %) | 72 (63.2 %) | 18 | 24 |
| 2026-12-26 07:01 UTC | 30 | 115 | 69 (60.0 %) | 75 (65.2 %) | 7 | 33 |
| 2026-12-26 05:55 UTC | 30 | 135 | 68 (50.4 %) | 90 (66.7 %) | 14 | 31 |

On all these pages:

| What is wrong | Mistakes | Found | Found without the place | Missed |
| --- | --- | --- | --- | --- |
| A heading has no heading tag. | 123 | 53 | 53 | 17 |
| The text is read in another order than a person would. | 20 | 3 | 0 | 17 |
| Readers get other characters than the page shows, or none. | 19 | 9 | 0 | 10 |
| A picture with a meaning has no text. | 25 | 16 | 0 | 9 |
| A heading tag has the wrong level, or its text is no heading or only a part of one. | 12 | 4 | 0 | 8 |
| The number or sign of an item is part of its text. | 28 | 21 | 0 | 7 |
| The tags do not say where the paragraphs are. | 16 | 9 | 0 | 7 |
| The header or footer of the page, or something else that nobody needs, is read as text. | 11 | 4 | 0 | 7 |
| A list has no list tags. | 7 | 1 | 0 | 6 |
| A list has several list tags, or a list in it is not in its item. | 7 | 1 | 0 | 6 |
| A table has no table tags. | 5 | 0 | 0 | 5 |
| Header cells are tagged as data, or do not say what they belong to. | 31 | 27 | 0 | 4 |
| A decoration is tagged as content. | 17 | 14 | 0 | 3 |
| The name of a form field does not say what belongs into it. | 13 | 10 | 0 | 3 |
| The rows or columns of a table are not those that the page shows. | 6 | 3 | 0 | 3 |
| Nothing, or only the colour, shows that a text is a link. | 5 | 2 | 0 | 3 |
| Only the look of a text says something that matters. | 3 | 0 | 0 | 3 |
| The tags do not say where a note starts and ends. | 3 | 0 | 0 | 3 |
| Empty elements stand for the space between the lines. | 48 | 46 | 0 | 2 |
| The text is in another language than the tags say. | 11 | 9 | 0 | 2 |
| A tag has another meaning than its content, or none. | 6 | 4 | 0 | 2 |
| Text is left out for readers. | 6 | 4 | 0 | 2 |
| A formula has no Formula tag. | 1 | 0 | 0 | 1 |
| Lines, areas or page numbers have no tag and are not marked as artifacts. | 34 | 34 | 0 | 0 |
| There is too little contrast to read the text well. | 22 | 22 | 0 | 0 |
| A table only arranges things on the page. | 9 | 9 | 0 | 0 |
| A web address, or a text that looks like a link, is none. | 6 | 6 | 0 | 0 |
| A form field has no tag. | 4 | 4 | 0 | 0 |
| A link has no tag. | 4 | 4 | 0 | 0 |
| A comment or an attached file has no tag. | 3 | 3 | 0 | 0 |
| A link has no text. | 3 | 3 | 0 | 0 |

<!-- END pages -->

- **The pages were judged without a look at the report:** from a picture of the page and from its tags, before PAVE scanned it. An AI assistant that works on PAVE did this, so it is not independent. [Look at a page](../CONTRIBUTING.md#look-at-a-page) yourself, or add one: it needs no code.
- **Nobody chose the pages.** [A script](../scripts/accuracy-draw.mjs) draws them: a hash of the names gives the order of the documents, and one page of each. At most 4 documents of a drawing come from one project, a page has at least 40 words with tags, and a copy of a page counts once.
- **Found** means that a finding says the same about the same place. Each kind in `pages.json` names the findings that do. A finding about something else on the page does not count. For the first pages, this was decided after the first comparison, and one judgement was corrected then: a title that has a tag, but the wrong level. For the second drawing, two findings were added after the comparison: `language-script` for a text in another language, and `text-contrast/artifact` for a grey page header. Two were added for the [comparison with veraPDF](#the-same-mistakes-in-verapdf), whose rules ask for the same: `link-description` for a link without a text, and `font-glyphs/notdef` for wrong characters. The third drawing has a new kind, a formula without a tag, whose findings were named before PAVE scanned the pages. `actual-text` was added later, when that rule was made: a blank replacement text leaves words without characters. All versions are counted with the same findings.
- **The newest pages are the fair measure.** Rules are written with a look at what PAVE misses, so they fit the pages that were there before. The rule for headings without a tag shows how much that matters: it brought 13 points on the pages it was written with, and 4 on the pages that were drawn after it. So the figure on top, the chart and the history use the newest pages. No version before their drawing can know them, though single findings in some of these documents were looked at before. Later versions can, and so the table also says what was found when the pages were drawn. After a few new rules, we draw new pages, and measure all versions with them.
- **Found without the place** means that PAVE only says it about the document, such as "no headings". Somebody still has to look for them.
- Mistakes that no page shows are left out, such as a document without a title. If a page has the same mistake many times, such as empty paragraphs, it counts once.
- The pages are few, so a figure of one kind says little. What PAVE reports there and is not in the list counts neither for nor against it.

### The same mistakes in veraPDF

Does the report about the document name such a mistake, at any place in it? That is the same question for both programs, because veraPDF names objects of the file and no places on a page.

<!-- BEGIN pages compared -->

| Mistakes that the report names | PAVE | veraPDF 1.30.4 |
| --- | --- | --- |
| The newest pages: a failure of PDF/UA | 32 of 144 | 31 of 144 |
| The newest pages: any finding | 116 of 144 | 31 of 144 |
| All pages: a failure of PDF/UA | 122 of 508 | 131 of 508 |
| All pages: any finding | 413 of 508 | 131 of 508 |

Only veraPDF names 3 of them: The date from which the rates apply is an artifact. ([pr-138-example.pdf](https://github.com/jsvine/pdfplumber/blob/af4c1b149d736e876197c345a6b0378d17b3d189/tests/pdfs/pr-138-example.pdf), p. 2) The check boxes are only drawn, so nobody hears which one has a cross. ([150109DSP-Milw-505-90D.pdf](https://github.com/jsvine/pdfplumber/blob/af4c1b149d736e876197c345a6b0378d17b3d189/tests/pdfs/150109DSP-Milw-505-90D.pdf), p. 1) The title is an artifact. ([508_Leadership_Core_Competency_Model.pdf](https://github.com/GSA/Assets.Section508.gov/blob/c1d8f46b9cca483e744772229b91bbfcb8665381/assets/files/508_Leadership_Core_Competency_Model.pdf), p. 1)

veraPDF cannot read [Motion_to_Dismiss_CRA_JV.pdf](https://github.com/SuffolkLITLab/massaccess/blob/54cdb25ae2be264f63b069742bd11965c10d4abc/html_output/2021-07-20_30.00/pdfs/Motion_to_Dismiss_CRA_JV.pdf), p. 1, so it names none of the 8 mistakes there.

<details>
<summary>By what is wrong, on all pages</summary>

| What is wrong | Mistakes | PAVE: a failure of PDF/UA | PAVE: any finding | veraPDF |
| --- | --- | --- | --- | --- |
| Lines, areas or page numbers have no tag and are not marked as artifacts. | 34 | 34 | 34 | 33 |
| A picture with a meaning has no text. | 25 | 19 | 21 | 21 |
| Header cells are tagged as data, or do not say what they belong to. | 31 | 18 | 30 | 17 |
| A decoration is tagged as content. | 17 | 11 | 15 | 11 |
| Readers get other characters than the page shows, or none. | 19 | 7 | 10 | 7 |
| A heading tag has the wrong level, or its text is no heading or only a part of one. | 12 | 6 | 6 | 6 |
| A table only arranges things on the page. | 9 | 0 | 9 | 6 |
| Text is left out for readers. | 6 | 3 | 4 | 5 |
| A tag has another meaning than its content, or none. | 6 | 4 | 4 | 4 |
| A form field has no tag. | 4 | 4 | 4 | 4 |
| A link has no tag. | 4 | 4 | 4 | 4 |
| The name of a form field does not say what belongs into it. | 13 | 5 | 12 | 3 |
| The rows or columns of a table are not those that the page shows. | 6 | 0 | 3 | 3 |
| A comment or an attached file has no tag. | 3 | 3 | 3 | 3 |
| A link has no text. | 3 | 3 | 3 | 3 |
| The tags do not say where a note starts and ends. | 3 | 1 | 1 | 1 |
| A heading has no heading tag. | 123 | 0 | 111 | 0 |
| Empty elements stand for the space between the lines. | 48 | 0 | 48 | 0 |
| The number or sign of an item is part of its text. | 28 | 0 | 25 | 0 |
| There is too little contrast to read the text well. | 22 | 0 | 22 | 0 |
| The text is read in another order than a person would. | 20 | 0 | 4 | 0 |
| The tags do not say where the paragraphs are. | 16 | 0 | 12 | 0 |
| The header or footer of the page, or something else that nobody needs, is read as text. | 11 | 0 | 4 | 0 |
| The text is in another language than the tags say. | 11 | 0 | 11 | 0 |
| A list has no list tags. | 7 | 0 | 2 | 0 |
| A list has several list tags, or a list in it is not in its item. | 7 | 0 | 3 | 0 |
| A web address, or a text that looks like a link, is none. | 6 | 0 | 6 | 0 |
| A table has no table tags. | 5 | 0 | 0 | 0 |
| Nothing, or only the colour, shows that a text is a link. | 5 | 0 | 2 | 0 |
| Only the look of a text says something that matters. | 3 | 0 | 0 | 0 |
| A formula has no Formula tag. | 1 | 0 | 0 | 0 |

</details>

<!-- END pages compared -->

- **veraPDF does what it is made for:** it only reports what a program can decide for PDF/UA, and each result is a failure. PAVE also has WCAG, and warnings for what a person has to look at. So the first line for each group of pages compares the same thing, and the second one says what the warnings add.
- **More findings are not better if they are wrong.** [How often PAVE is right with those that veraPDF does not have](#findings-that-only-pave-has) is above.
- Each kind of mistake in `pages.json` names the rules of veraPDF that ask for the same as its findings. In doubt, a rule counts: veraPDF has one rule for all content without a tag, and it counts for a picture, a line and a text, although it may be about something else in the document. For PAVE, only a finding about a picture counts for a picture. The mistakes that only veraPDF names come from this rule, and what has no tag there are lines.
- **Where only veraPDF has a failure,** it is mostly for tables with rows of different lengths. PAVE has a warning for them, because the Matterhorn Protocol says that PDF/UA-1 does not ask for equal lengths.
- "At any place" is easier than "at its place", which the figures above ask for: in a long document, the report may be about another mistake of the same kind.

### What PAVE misses

This is the list for the next rules.

<details>
<summary>All mistakes without a finding at their place</summary>

<!-- BEGIN missed mistakes -->

| What is wrong | Count | Where | What it is (left, bottom, right, top) |
| --- | --- | --- | --- |
| A heading has no heading tag. | 1 | [pr-138-example.pdf](https://github.com/jsvine/pdfplumber/blob/af4c1b149d736e876197c345a6b0378d17b3d189/tests/pdfs/pr-138-example.pdf), p. 2 | “Things You Need to Know”. (10 163 93 172) |
| A heading has no heading tag. | 1 | [testPDF_XFA_govdocs1_258578.pdf](https://github.com/apache/tika/blob/67c71c1e8724d951ff2190a8f5e9940fcb825a0b/tika-parsers/tika-parsers-standard/tika-parsers-standard-modules/tika-parser-pdf-module/src/test/resources/test-documents/testPDF_XFA_govdocs1_258578.pdf), p. 1 | The title. (124 662 488 688) |
| A heading has no heading tag. | 4 | [225189.pdf](https://github.com/openpreserve/format-corpus/blob/be8d9e968cf857859ef2da032baaaa37252bd977/govdocs1-error-pdfs/error_set_1/225189.pdf), p. 1 | “HHS SELECT AGENTS AND TOXINS”. (54 674 209 684)<br>“USDA SELECT AGENTS AND TOXINS”. (342 674 504 684)<br>“USDA PLANT PROTECTION AND QUARANTINE (PPQ)”. (342 374 574 395)<br>“OVERLAP SELECT AGENTS AND TOXINS”. (54 302 234 312) |
| A heading has no heading tag. | 1 | [font_truetype_slow_post_lookup.pdf](https://github.com/LaurenzV/hayro/blob/e189820e21fb499d20fd61977a6ed9099263a3cf/tests/pdfs/custom/font_truetype_slow_post_lookup.pdf), p. 1 | Tagged as an item of a list. (72 380 228 389) |
| A heading has no heading tag. | 6 | [with_update_sections.pdf](https://github.com/Hopding/pdf-lib/blob/93dd36e85aa659a3bca09867d2d8fac172501fbe/assets/pdfs/with_update_sections.pdf), p. 1 | The title. (39 722 348 756)<br>“What Is Form 1040-V”. (36 690 154 702)<br>“How To Fill In Form 1040-V”. (36 578 190 590)<br>“How To Prepare Your Payment”. (317 690 492 702)<br>“How To Send In Your 2013 Tax Return, Payment, and Form 1040-V”. (317 498 537 523)<br>“Payment Voucher”. (251 207 369 220) |
| A heading has no heading tag. | 5 | [150109DSP-Milw-505-90D.pdf](https://github.com/jsvine/pdfplumber/blob/af4c1b149d736e876197c345a6b0378d17b3d189/tests/pdfs/150109DSP-Milw-505-90D.pdf), p. 1 | The title. (85 753 530 769)<br>“Child Information”. (24 668 180 680)<br>“Description of the incident”. (24 578 477 591)<br>“Findings by agency”. (24 467 483 479)<br>“Children residing at home”. (24 311 272 324) |
| A heading has no heading tag. | 3 | [issue9972-2.pdf](https://github.com/mozilla/pdf.js/blob/901028623eabe97a7bd611627200d4a3659de4aa/test/pdfs/issue9972-2.pdf), p. 1 | “Personal Sleep Study”. (9 651 193 668)<br>“A. SLEEP ENVIRONMENT”. (9 633 131 643)<br>“B. SLEEP RITUALS”. (11 312 103 322) |
| A heading has no heading tag. | 1 | [Layer pdf - 322_High_Holborn_building_Brochure.pdf](https://github.com/UglyToad/PdfPig/blob/292ccd9c9897ea8fc98c06e2d068505ed7a4b35a/src/UglyToad.PdfPig.Tests/Integration/Documents/Layer%20pdf%20-%20322_High_Holborn_building_Brochure.pdf), p. 3 | “NOTES”. (1450 1131 1484 1142) |
| A heading has no heading tag. | 1 | [PDFBOX-4417-001031.pdf](https://github.com/apache/pdfbox/blob/7cfbd1b7d79eb622f1e97e4f695068f32018c5ca/pdfbox/src/test/resources/input/merge/PDFBOX-4417-001031.pdf), p. 3 | “What activities will these funds support?”, tagged as a list with one item. (90 706 311 720) |
| A heading has no heading tag. | 1 | [ep.pdf](https://github.com/pdf-rs/pdf/blob/bfb1525e789e18123cf0adff961636e43ed529ed/files/ep.pdf), p. 47 | “Amendment 101”. (71 720 160 733) |
| A heading has no heading tag. | 2 | [testPDFPackage.pdf](https://github.com/apache/pdfbox/blob/7cfbd1b7d79eb622f1e97e4f695068f32018c5ca/tools/src/test/resources/org/apache/pdfbox/testPDFPackage.pdf), p. 1 | The title. (90 297 495 318)<br>“Don’t have the latest version of Adobe Reader?”. (127 129 465 149) |
| A heading has no heading tag. | 1 | [ag-energy-round-up-2017-02-24.pdf](https://github.com/jsvine/pdfplumber/blob/af4c1b149d736e876197c345a6b0378d17b3d189/examples/pdfs/ag-energy-round-up-2017-02-24.pdf), p. 1 | The title is a cell of the table. (17 580 185 591) |
| A heading has no heading tag. | 2 | [PDFBOX-5809-509329.pdf](https://github.com/apache/pdfbox/blob/7cfbd1b7d79eb622f1e97e4f695068f32018c5ca/pdfbox/src/test/resources/input/merge/PDFBOX-5809-509329.pdf), p. 3 | “Center for Reproductive Biology”. (72 623 229 634)<br>“NCER Project Abstract and Reports:”. (72 562 265 574) |
| A heading has no heading tag. | 1 | [pdf_structure.pdf](https://github.com/jsvine/pdfplumber/blob/af4c1b149d736e876197c345a6b0378d17b3d189/tests/pdfs/pdf_structure.pdf), p. 1 | The title. (184 691 428 722) |
| A heading has no heading tag. | 1 | [495712.pdf](https://github.com/openpreserve/format-corpus/blob/be8d9e968cf857859ef2da032baaaa37252bd977/govdocs1-error-pdfs/error_set_1/495712.pdf), p. 8 | “The Volunteer Promise”. (75 199 261 220) |
| A heading has no heading tag. | 1 | [160F-2019.pdf](https://github.com/mozilla/pdf.js/blob/901028623eabe97a7bd611627200d4a3659de4aa/test/pdfs/160F-2019.pdf), p. 1 | The title is a cell of the table. (52 763 514 804) |
| A heading has no heading tag. | 4 | [225188.pdf](https://github.com/openpreserve/format-corpus/blob/be8d9e968cf857859ef2da032baaaa37252bd977/govdocs1-error-pdfs/error_set_1/225188.pdf), p. 1 | “HHS NON-OVERLAP SELECT AGENTS AND TOXINS”. (72 683 296 693)<br>“USDA HIGH CONSEQUENCE LIVESTOCK PATHOGENS AND TOXINS”. (324 683 511 714)<br>“HIGH CONSEQUENCE LIVESTOCK PATHOGENS AND TOXINS/ SELECT AGENTS”. (72 300 300 321)<br>“LISTED PLANT PATHOGENS”. (324 404 448 414) |
| A heading has no heading tag. | 2 | [scotus-transcript-p1.pdf](https://github.com/jsvine/pdfplumber/blob/af4c1b149d736e876197c345a6b0378d17b3d189/tests/pdfs/scotus-transcript-p1.pdf), p. 1 | The title. (148 713 443 727)<br>“APPEARANCES:”. (126 352 212 365) |
| A heading has no heading tag. | 2 | [PDFBOX-4417-054080.pdf](https://github.com/apache/pdfbox/blob/7cfbd1b7d79eb622f1e97e4f695068f32018c5ca/pdfbox/src/test/resources/input/merge/PDFBOX-4417-054080.pdf), p. 1 | The title. (231 727 380 733)<br>“WATER-DISCHARGE RECORDS”. (258 671 349 677) |
| A heading has no heading tag. | 7 | [chrome-text-selection-markedContent.pdf](https://github.com/mozilla/pdf.js/blob/901028623eabe97a7bd611627200d4a3659de4aa/test/pdfs/chrome-text-selection-markedContent.pdf), p. 1 | The title. (27 485 179 518)<br>“A successful year overall”. (27 379 141 393)<br>“Growth and profitability improvement expected in guidance”. (27 58 302 71)<br>“Moderate upside in valuation, dividend offers good support”. (335 215 608 228)<br>“Business risk”. (786 484 858 499)<br>“Valuation risk”. (786 427 861 442)<br>“Guidance”. (670 98 720 113) |
| A heading has no heading tag. | 1 | [ClipPathLetterFilter-Test1.pdf](https://github.com/UglyToad/PdfPig/blob/292ccd9c9897ea8fc98c06e2d068505ed7a4b35a/src/UglyToad.PdfPig.Tests/Integration/Documents/ClipPathLetterFilter-Test1.pdf), p. 50 | “Kur riski yönetimi (devamı)”. (72 647 196 659) |
| A heading has no heading tag. | 1 | [PDFBOX-5762-722238.pdf](https://github.com/apache/pdfbox/blob/7cfbd1b7d79eb622f1e97e4f695068f32018c5ca/pdfbox/src/test/resources/input/merge/PDFBOX-5762-722238.pdf), p. 7 | Tagged as a list with one item. (72 694 402 708) |
| A heading has no heading tag. | 1 | [usageRights.pdf](https://github.com/pdfcpu/pdfcpu/blob/a21a372de6864eccd9e554df63c7950dfd1a4b47/pkg/testdata/signatures/adbe.pkcs7.detached/usageRights.pdf), p. 2 | “Step 4 (optional).”. (317 307 393 318) |
| A heading has no heading tag. | 2 | [export-clip-crop-test.pdf](https://github.com/ajrcarey/pdfium-render/blob/961941930463dd016ccce22014ba46c165da5a5d/test/export-clip-crop-test.pdf), p. 1 | “3 過渡階段的落日餘暉”. (69 548 189 561)<br>“4 士大夫觀念的死亡”. (69 177 177 190) |
| A heading has no heading tag. | 3 | [Motion_to_Dismiss_CRA_JV.pdf](https://github.com/SuffolkLITLab/massaccess/blob/54cdb25ae2be264f63b069742bd11965c10d4abc/html_output/2021-07-20_30.00/pdfs/Motion_to_Dismiss_CRA_JV.pdf), p. 1 | “MOTION TO DISMISS APPLICATION FOR ASSISTANCE”. (162 642 450 655)<br>“AFFIDAVIT OF SERVICE”. (247 283 366 295)<br>“ORDER OF THE COURT”. (243 149 371 174) |
| A heading has no heading tag. | 1 | [CA-23-02 Broadband Reporting.pdf](https://github.com/GSA/CFO.gov/blob/df9e99861dce40be9bb32dcbcbb106182100ca02/_unpublished/resources/assets-files/CA-23-02%20Broadband%20Reporting.pdf), p. 1 | The title. (90 621 474 648) |
| A heading has no heading tag. | 3 | [9789240101197-eng.pdf](https://github.com/WorldHealthOrganization/who-iris/blob/bc7e22c3f6ee56bcf59b4f9a24edfa34df8ab707/uploads/9789240101197-eng/9789240101197-eng.pdf), p. 44 | The title of the chapter. (198 618 536 732)<br>“Guiding principles”. (69 298 146 310)<br>“Outputs”. (362 298 397 310) |
| A heading has no heading tag. | 4 | [Affidavit_Disclosing_Care_or_Custody_Proceeding.pdf](https://github.com/SuffolkLITLab/massaccess/blob/54cdb25ae2be264f63b069742bd11965c10d4abc/html_output/2021-07-22_17.10/pdfs/Affidavit_Disclosing_Care_or_Custody_Proceeding.pdf), p. 2 | “LIST OF ATTORNEYS AND GUARDIANS AD LITEM/INVESTIGATORS”. (162 404 520 416)<br>“Section 10”. (49 569 84 590)<br>“Section 11”. (49 435 84 455)<br>“Section 12”. (49 209 84 230) |
| A heading has no heading tag. | 2 | [Notice_of_Limited_Appearance.pdf](https://github.com/SuffolkLITLab/massaccess/blob/54cdb25ae2be264f63b069742bd11965c10d4abc/html_output/2020-10-31_22.43/pdfs/Notice_of_Limited_Appearance.pdf), p. 1 | The title. (206 741 448 773)<br>“ATTORNEY CERTIFICATION”. (253 259 361 270) |
| A heading has no heading tag. | 3 | [LP-519Rev01D - Manual Procedure Illumina DNA Prep Library SOP.pdf](https://github.com/CDCgov/influenza-resources/blob/4eae18542a57d4162450f76442058ad1a8536e1f/docs/laboratory/LP-519Rev01D%20-%20Manual%20Procedure%20Illumina%20DNA%20Prep%20Library%20SOP.pdf), p. 7 | “Related Procedures”, tagged as an item of a list. (36 651 169 662)<br>“References”, tagged as an item of a list. (36 557 129 568)<br>“Attachments”, tagged as an item of a list. (36 463 135 474) |
| A heading has no heading tag. | 1 | [ModI-(webversion).pdf](https://github.com/codeforamerica/court.atlantaga.gov/blob/91087df926deb079ac1e132db5b19df6893d55da/pdfs/ModI-(webversion).pdf), p. 1 | The title. (230 735 439 748) |
| A heading has no heading tag. | 1 | [TechFAR Handbook_2014-08-07.pdf](https://github.com/usds/techfar-hub-website-v3/blob/963cb7aa835bff3556c555f657e73877cd1116f4/tech-far-hub/static/assets/files/TechFAR%20Handbook_2014-08-07.pdf), p. 27 | “Use of Competition”, tagged as a list with one item. (72 691 181 704) |
| The text is read in another order than a person would. | 1 | [ca-warn-report.pdf](https://github.com/jsvine/pdfplumber/blob/af4c1b149d736e876197c345a6b0378d17b3d189/examples/pdfs/ca-warn-report.pdf), p. 4 | In every second row, the last cell is read after the first one. (30 27 763 594) |
| The text is read in another order than a person would. | 1 | [testPDF_XFA_govdocs1_258578.pdf](https://github.com/apache/tika/blob/67c71c1e8724d951ff2190a8f5e9940fcb825a0b/tika-parsers/tika-parsers-standard/tika-parsers-standard-modules/tika-parser-pdf-module/src/test/resources/test-documents/testPDF_XFA_govdocs1_258578.pdf), p. 1 | All fields of the table are read before its rows, from the bottom to the top. (36 358 504 459) |
| The text is read in another order than a person would. | 1 | [with_xfa_fields.pdf](https://github.com/Hopding/pdf-lib/blob/93dd36e85aa659a3bca09867d2d8fac172501fbe/assets/pdfs/with_xfa_fields.pdf), p. 1 | The box on the left is read in the middle of line 9. (33 296 87 423) |
| The text is read in another order than a person would. | 1 | [RA_CI.pdf](https://github.com/pdfcpu/pdfcpu/blob/a21a372de6864eccd9e554df63c7950dfd1a4b47/pkg/testdata/RA_CI.pdf), p. 5 | The table and the picture are read after all of the text. (42 117 570 590) |
| The text is read in another order than a person would. | 1 | [submit-button-js.pdf](https://github.com/w3c/wcag/blob/d319a6c62f7fd585e4bbbf549f07a15bdeadcd71/working-examples/pdf-submit-button/submit-button-js.pdf), p. 1 | The names of three fields are read after the fields. (103 557 176 623) |
| The text is read in another order than a person would. | 2 | [Layer pdf - 322_High_Holborn_building_Brochure.pdf](https://github.com/UglyToad/PdfPig/blob/292ccd9c9897ea8fc98c06e2d068505ed7a4b35a/src/UglyToad.PdfPig.Tests/Integration/Documents/Layer%20pdf%20-%20322_High_Holborn_building_Brochure.pdf), p. 3 | The lines of the notes are read from the bottom to the top. (1450 1037 1628 1144)<br>All names in the box are read before all values. (1450 40 1645 420) |
| The text is read in another order than a person would. | 2 | [ag-energy-round-up-2017-02-24.pdf](https://github.com/jsvine/pdfplumber/blob/af4c1b149d736e876197c345a6b0378d17b3d189/examples/pdfs/ag-energy-round-up-2017-02-24.pdf), p. 1 | The last header is read first. (185 567 540 578)<br>The last cell is read before the values, and the values of two weeks are swapped. (29 60 540 133) |
| The text is read in another order than a person would. | 1 | [chrome-text-selection-markedContent.pdf](https://github.com/mozilla/pdf.js/blob/901028623eabe97a7bd611627200d4a3659de4aa/test/pdfs/chrome-text-selection-markedContent.pdf), p. 1 | The labels and values of the recommendation are mixed up. (671 381 759 499) |
| The text is read in another order than a person would. | 1 | [CompactedPDFSyntaxMatrix.pdf](https://github.com/pdf-association/safedocs/blob/68f730ab8c39204844112c499c5707b79878533b/CompactedSyntax/CompactedPDFSyntaxMatrix.pdf), p. 1 | The box is read in the middle of the legend. (506 78 811 155) |
| The text is read in another order than a person would. | 1 | [Motion_to_Dismiss_CRA_JV.pdf](https://github.com/SuffolkLITLab/massaccess/blob/54cdb25ae2be264f63b069742bd11965c10d4abc/html_output/2021-07-20_30.00/pdfs/Motion_to_Dismiss_CRA_JV.pdf), p. 1 | The end of the form is read before its start, and the title comes last. (28 23 581 763) |
| The text is read in another order than a person would. | 1 | [9789240101197-eng.pdf](https://github.com/WorldHealthOrganization/who-iris/blob/bc7e22c3f6ee56bcf59b4f9a24edfa34df8ab707/uploads/9789240101197-eng/9789240101197-eng.pdf), p. 44 | The texts of the steps are read before “Step” and their numbers. (263 435 422 577) |
| The text is read in another order than a person would. | 1 | [en-1646133327-The Citizens Budget for the Financial year 2021_21 FINAL.pdf](https://github.com/worldbank/budget-and-expenditure-documents/blob/5ce0a8966d6ab4ec3d2cfa933060d8a6922ed6b1/Tanzania/Budget/Initial/2022/en-1646133327-The%20Citizens%20Budget%20for%20the%20Financial%20year%202021_21%20FINAL.pdf), p. 13 | “a)” is read after its items. (30 544 577 673) |
| The text is read in another order than a person would. | 1 | [Affidavit_Disclosing_Care_or_Custody_Proceeding.pdf](https://github.com/SuffolkLITLab/massaccess/blob/54cdb25ae2be264f63b069742bd11965c10d4abc/html_output/2021-07-22_17.10/pdfs/Affidavit_Disclosing_Care_or_Custody_Proceeding.pdf), p. 2 | All fields are read before all texts. (29 35 595 772) |
| The text is read in another order than a person would. | 1 | [Notice_of_Limited_Appearance.pdf](https://github.com/SuffolkLITLab/massaccess/blob/54cdb25ae2be264f63b069742bd11965c10d4abc/html_output/2020-10-31_22.43/pdfs/Notice_of_Limited_Appearance.pdf), p. 1 | The first three events are read after the address at the end of the form. (38 418 575 469) |
| The text is read in another order than a person would. | 1 | [ModI-(webversion).pdf](https://github.com/codeforamerica/court.atlantaga.gov/blob/91087df926deb079ac1e132db5b19df6893d55da/pdfs/ModI-(webversion).pdf), p. 1 | Three columns are read line by line across the page. (90 653 545 721) |
| Readers get other characters than the page shows, or none. | 1 | [testPDF_XFA_govdocs1_258578.pdf](https://github.com/apache/tika/blob/67c71c1e8724d951ff2190a8f5e9940fcb825a0b/tika-parsers/tika-parsers-standard/tika-parsers-standard-modules/tika-parser-pdf-module/src/test/resources/test-documents/testPDF_XFA_govdocs1_258578.pdf), p. 1 | Some letters of the title are missing or out of order. (124 662 488 688) |
| Readers get other characters than the page shows, or none. | 1 | [225189.pdf](https://github.com/openpreserve/format-corpus/blob/be8d9e968cf857859ef2da032baaaa37252bd977/govdocs1-error-pdfs/error_set_1/225189.pdf), p. 1 | Two signs without a meaning in Unicode. (466 323 478 333) |
| Readers get other characters than the page shows, or none. | 1 | [smaskdim.pdf](https://github.com/mozilla/pdf.js/blob/901028623eabe97a7bd611627200d4a3659de4aa/test/pdfs/smaskdim.pdf), p. 1 | The sign of the list has no meaning in Unicode. (110 533 119 557) |
| Readers get other characters than the page shows, or none. | 2 | [PDFBOX-4417-001031.pdf](https://github.com/apache/pdfbox/blob/7cfbd1b7d79eb622f1e97e4f695068f32018c5ca/pdfbox/src/test/resources/input/merge/PDFBOX-4417-001031.pdf), p. 3 | The alternative text of a paragraph has “FDA™s” instead of “FDA’s” and “CeDER” instead of “CDER”. (90 361 521 472)<br>The alternative text of an item starts with “Ł” instead of a dot. (108 99 502 155) |
| Readers get other characters than the page shows, or none. | 1 | [testPDFVarious.pdf](https://github.com/apache/tika/blob/67c71c1e8724d951ff2190a8f5e9940fcb825a0b/tika-parsers/tika-parsers-standard/tika-parsers-standard-modules/tika-parser-pdf-module/src/test/resources/test-documents/testPDFVarious.pdf), p. 1 | The sign of the list has no meaning in Unicode. (90 547 100 593) |
| Readers get other characters than the page shows, or none. | 1 | [ocr-example-tagged.pdf](https://github.com/w3c/wcag/blob/d319a6c62f7fd585e4bbbf549f07a15bdeadcd71/working-examples/pdf-ocr/ocr-example-tagged.pdf), p. 1 | The text behind the picture has “¼” instead of “⅛” and “tum” instead of “turn”. (136 793 1916 1001) |
| Readers get other characters than the page shows, or none. | 1 | [apl-10001-tyco.pdf](https://github.com/GSA/idmanagement.gov/blob/b52f7abb3180c3b1beee0c088aaca10cf5989e30/docs/apl-10001-tyco.pdf), p. 2 | The sign of the first item has no meaning in Unicode. (108 599 116 614) |
| Readers get other characters than the page shows, or none. | 1 | [Affidavit_Disclosing_Care_or_Custody_Proceeding.pdf](https://github.com/SuffolkLITLab/massaccess/blob/54cdb25ae2be264f63b069742bd11965c10d4abc/html_output/2021-07-22_17.10/pdfs/Affidavit_Disclosing_Care_or_Custody_Proceeding.pdf), p. 2 | “ADDRESSES TO BE KEPT CONFIDENTIAL” is read letter by letter. (29 470 38 772) |
| Readers get other characters than the page shows, or none. | 1 | [ModI-(webversion).pdf](https://github.com/codeforamerica/court.atlantaga.gov/blob/91087df926deb079ac1e132db5b19df6893d55da/pdfs/ModI-(webversion).pdf), p. 1 | The signs of the first list have no meaning in Unicode. (144 428 152 472) |
| A picture with a meaning has no text. | 1 | [2023-06-20-PV.pdf](https://github.com/jsvine/pdfplumber/blob/af4c1b149d736e876197c345a6b0378d17b3d189/tests/pdfs/2023-06-20-PV.pdf), p. 1 | The logo has the name of the town and is an artifact. (254 899 358 973) |
| A picture with a meaning has no text. | 1 | [150109DSP-Milw-505-90D.pdf](https://github.com/jsvine/pdfplumber/blob/af4c1b149d736e876197c345a6b0378d17b3d189/tests/pdfs/150109DSP-Milw-505-90D.pdf), p. 1 | The check boxes are only drawn, so nobody hears which one has a cross. (169 656 330 667) |
| A picture with a meaning has no text. | 1 | [issue9972-2.pdf](https://github.com/mozilla/pdf.js/blob/901028623eabe97a7bd611627200d4a3659de4aa/test/pdfs/issue9972-2.pdf), p. 1 | The two calendars are pictures, and their texts do not say what is in them. (11 22 485 175) |
| A picture with a meaning has no text. | 1 | [GeoBase_NHNC1_Data_Model_UML_EN.pdf](https://github.com/py-pdf/pypdf/blob/4b6ca7cbc4ff90ddd5280053afe364cba9db25d9/resources/GeoBase_NHNC1_Data_Model_UML_EN.pdf), p. 11 | The diagram has no alternative text, only the words in it are read. (73 327 539 693) |
| A picture with a meaning has no text. | 1 | [Layer pdf - 322_High_Holborn_building_Brochure.pdf](https://github.com/UglyToad/PdfPig/blob/292ccd9c9897ea8fc98c06e2d068505ed7a4b35a/src/UglyToad.PdfPig.Tests/Integration/Documents/Layer%20pdf%20-%20322_High_Holborn_building_Brochure.pdf), p. 3 | The plan has no alternative text. (90 248 1403 929) |
| A picture with a meaning has no text. | 1 | [ag-energy-round-up-2017-02-24.pdf](https://github.com/jsvine/pdfplumber/blob/af4c1b149d736e876197c345a6b0378d17b3d189/examples/pdfs/ag-energy-round-up-2017-02-24.pdf), p. 1 | The three charts have no alternative text, and each number in them is a part of its own. (544 21 778 577) |
| A picture with a meaning has no text. | 1 | [signatures-test.pdf](https://github.com/ajrcarey/pdfium-render/blob/961941930463dd016ccce22014ba46c165da5a5d/test/signatures-test.pdf), p. 3 | The logo has no alternative text. (15 709 60 731) |
| A picture with a meaning has no text. | 1 | [bug1868759.pdf](https://github.com/mozilla/pdf.js/blob/901028623eabe97a7bd611627200d4a3659de4aa/test/pdfs/bug1868759.pdf), p. 1 | The logo has no tag. (48 716 120 747) |
| A picture with a meaning has no text. | 1 | [usageRights.pdf](https://github.com/pdfcpu/pdfcpu/blob/a21a372de6864eccd9e554df63c7950dfd1a4b47/pkg/testdata/signatures/adbe.pkcs7.detached/usageRights.pdf), p. 2 | The sign is three paragraphs: “▲”, “!” and “CAUTION”. (318 525 340 550) |
| A heading tag has the wrong level, or its text is no heading or only a part of one. | 1 | [225189.pdf](https://github.com/openpreserve/format-corpus/blob/be8d9e968cf857859ef2da032baaaa37252bd977/govdocs1-error-pdfs/error_set_1/225189.pdf), p. 1 | The title has level 3, and an empty heading comes before it. (116 721 429 735) |
| A heading tag has the wrong level, or its text is no heading or only a part of one. | 1 | [with_xfa_fields.pdf](https://github.com/Hopding/pdf-lib/blob/93dd36e85aa659a3bca09867d2d8fac172501fbe/assets/pdfs/with_xfa_fields.pdf), p. 1 | The title is three headings. (35 732 284 761) |
| A heading tag has the wrong level, or its text is no heading or only a part of one. | 2 | [issue9972-2.pdf](https://github.com/mozilla/pdf.js/blob/901028623eabe97a7bd611627200d4a3659de4aa/test/pdfs/issue9972-2.pdf), p. 1 | “C.” is not in its heading. (11 191 117 201)<br>“D.” is not in its heading. (11 105 132 115) |
| A heading tag has the wrong level, or its text is no heading or only a part of one. | 2 | [submit-button-js.pdf](https://github.com/w3c/wcag/blob/d319a6c62f7fd585e4bbbf549f07a15bdeadcd71/working-examples/pdf-submit-button/submit-button-js.pdf), p. 1 | “* = required” is no heading. (72 681 127 692)<br>“You will be contacted within a week.” is no heading. (144 452 312 463) |
| A heading tag has the wrong level, or its text is no heading or only a part of one. | 1 | [Budget in Brief 2020-21 (1).pdf](https://github.com/worldbank/budget-and-expenditure-documents/blob/5ce0a8966d6ab4ec3d2cfa933060d8a6922ed6b1/Malawi/Budget/Initial/2021/Budget%20in%20Brief%202020-21%20(1).pdf), p. 1 | The only heading is empty. (90 715 93 729) |
| A heading tag has the wrong level, or its text is no heading or only a part of one. | 1 | [2018-opioids.pdf](https://github.com/uscensusbureau/the-opportunity-project/blob/ae38f64261284bf861098b19f4a609de9dc686c2/files/2018-opioids.pdf), p. 1 | The heading is only the second line of the title. (44 683 309 705) |
| The number or sign of an item is part of its text. | 1 | [links.pdf](https://github.com/w3c/wcag/blob/d319a6c62f7fd585e4bbbf549f07a15bdeadcd71/working-examples/pdf-links/links.pdf), p. 1 | The number is a part of the link, and the label is blank. (90 571 102 673) |
| The number or sign of an item is part of its text. | 1 | [smaskdim.pdf](https://github.com/mozilla/pdf.js/blob/901028623eabe97a7bd611627200d4a3659de4aa/test/pdfs/smaskdim.pdf), p. 1 | The signs are part of the text. (110 533 172 557) |
| The number or sign of an item is part of its text. | 1 | [testPDFVarious.pdf](https://github.com/apache/tika/blob/67c71c1e8724d951ff2190a8f5e9940fcb825a0b/tika-parsers/tika-parsers-standard/tika-parsers-standard-modules/tika-parser-pdf-module/src/test/resources/test-documents/testPDFVarious.pdf), p. 1 | The signs are part of the text. (90 547 145 593) |
| The number or sign of an item is part of its text. | 1 | [CompactedPDFSyntaxMatrix.pdf](https://github.com/pdf-association/safedocs/blob/68f730ab8c39204844112c499c5707b79878533b/CompactedSyntax/CompactedPDFSyntaxMatrix.pdf), p. 1 | The numbers are part of the text. (42 212 106 899) |
| The number or sign of an item is part of its text. | 1 | [apl-10001-tyco.pdf](https://github.com/GSA/idmanagement.gov/blob/b52f7abb3180c3b1beee0c088aaca10cf5989e30/docs/apl-10001-tyco.pdf), p. 2 | The signs are part of the text. (108 500 403 614) |
| The number or sign of an item is part of its text. | 1 | [apl-10108-tyco-validation.pdf](https://github.com/GSA/idmanagement.gov/blob/b52f7abb3180c3b1beee0c088aaca10cf5989e30/docs/apl-10108-tyco-validation.pdf), p. 2 | The signs are part of the text. (108 576 483 638) |
| The number or sign of an item is part of its text. | 1 | [LP-519Rev01D - Manual Procedure Illumina DNA Prep Library SOP.pdf](https://github.com/CDCgov/influenza-resources/blob/4eae18542a57d4162450f76442058ad1a8536e1f/docs/laboratory/LP-519Rev01D%20-%20Manual%20Procedure%20Illumina%20DNA%20Prep%20Library%20SOP.pdf), p. 7 | The numbers are part of the text. (36 439 524 662) |
| The tags do not say where the paragraphs are. | 1 | [issue9972-2.pdf](https://github.com/mozilla/pdf.js/blob/901028623eabe97a7bd611627200d4a3659de4aa/test/pdfs/issue9972-2.pdf), p. 1 | Eight questions are one paragraph. (11 212 560 322) |
| The tags do not say where the paragraphs are. | 1 | [submit-button-js.pdf](https://github.com/w3c/wcag/blob/d319a6c62f7fd585e4bbbf549f07a15bdeadcd71/working-examples/pdf-submit-button/submit-button-js.pdf), p. 1 | The hint for the ZIP code and the text of the check box are one paragraph. (144 480 303 506) |
| The tags do not say where the paragraphs are. | 1 | [testPDFPackage.pdf](https://github.com/apache/pdfbox/blob/7cfbd1b7d79eb622f1e97e4f695068f32018c5ca/tools/src/test/resources/org/apache/pdfbox/testPDFPackage.pdf), p. 1 | One sentence is two paragraphs. (151 42 434 81) |
| The tags do not say where the paragraphs are. | 1 | [scotus-transcript-p1.pdf](https://github.com/jsvine/pdfplumber/blob/af4c1b149d736e876197c345a6b0378d17b3d189/tests/pdfs/scotus-transcript-p1.pdf), p. 1 | The paragraphs start and end in the middle of a sentence. (126 249 536 727) |
| The tags do not say where the paragraphs are. | 1 | [pctf-key-concepts-lexicon.pdf](https://github.com/canada-ca/PCTF-CCP/blob/52a70f4a845ccd28c5fe4abe2eed23654b026b14/docs/pctf-key-concepts-lexicon.pdf), p. 5 | Two or three paragraphs of a cell are one element. (181 327 522 715) |
| The tags do not say where the paragraphs are. | 1 | [Affidavit_Disclosing_Care_or_Custody_Proceeding.pdf](https://github.com/SuffolkLITLab/massaccess/blob/54cdb25ae2be264f63b069742bd11965c10d4abc/html_output/2021-07-22_17.10/pdfs/Affidavit_Disclosing_Care_or_Custody_Proceeding.pdf), p. 2 | The heading, the sentence after it and “1.” are one paragraph. (104 320 523 416) |
| The tags do not say where the paragraphs are. | 1 | [fpki-common-cp-2501.pdf](https://github.com/GSA/idmanagement.gov/blob/b52f7abb3180c3b1beee0c088aaca10cf5989e30/docs/archived/fpki-common-cp-2501.pdf), p. 3 | Each line of the first note is a paragraph of its own. (78 645 490 714) |
| The header or footer of the page, or something else that nobody needs, is read as text. | 1 | [with_xfa_fields.pdf](https://github.com/Hopding/pdf-lib/blob/93dd36e85aa659a3bca09867d2d8fac172501fbe/assets/pdfs/with_xfa_fields.pdf), p. 1 | The rows of dots. (115 277 470 453) |
| The header or footer of the page, or something else that nobody needs, is read as text. | 1 | [495712.pdf](https://github.com/openpreserve/format-corpus/blob/be8d9e968cf857859ef2da032baaaa37252bd977/govdocs1-error-pdfs/error_set_1/495712.pdf), p. 8 | The page header. (48 746 560 760) |
| The header or footer of the page, or something else that nobody needs, is read as text. | 1 | [scotus-transcript-p1.pdf](https://github.com/jsvine/pdfplumber/blob/af4c1b149d736e876197c345a6b0378d17b3d189/tests/pdfs/scotus-transcript-p1.pdf), p. 1 | The page number and the page footer. (264 36 386 69) |
| The header or footer of the page, or something else that nobody needs, is read as text. | 1 | [PDFBOX-4417-054080.pdf](https://github.com/apache/pdfbox/blob/7cfbd1b7d79eb622f1e97e4f695068f32018c5ca/pdfbox/src/test/resources/input/merge/PDFBOX-4417-054080.pdf), p. 1 | The page header. (54 741 341 747) |
| The header or footer of the page, or something else that nobody needs, is read as text. | 1 | [Notice_of_Limited_Appearance.pdf](https://github.com/SuffolkLITLab/massaccess/blob/54cdb25ae2be264f63b069742bd11965c10d4abc/html_output/2020-10-31_22.43/pdfs/Notice_of_Limited_Appearance.pdf), p. 1 | The page footer. (19 13 588 25) |
| The header or footer of the page, or something else that nobody needs, is read as text. | 1 | [FOR-PUBLIC-REVIEW-PSP-PCTF-Version 1.1.pdf](https://github.com/canada-ca/PCTF-CCP/blob/52a70f4a845ccd28c5fe4abe2eed23654b026b14/Version1_1/Previous_Doc_Versions/FOR-PUBLIC-REVIEW-PSP-PCTF-Version%201.1.pdf), p. 22 | The numbers of the lines are read in the middle of the sentences. (54 305 525 704) |
| The header or footer of the page, or something else that nobody needs, is read as text. | 1 | [2018-opioids.pdf](https://github.com/uscensusbureau/the-opportunity-project/blob/ae38f64261284bf861098b19f4a609de9dc686c2/files/2018-opioids.pdf), p. 1 | The page number. (570 34 578 49) |
| A list has no list tags. | 1 | [225189.pdf](https://github.com/openpreserve/format-corpus/blob/be8d9e968cf857859ef2da032baaaa37252bd977/govdocs1-error-pdfs/error_set_1/225189.pdf), p. 1 | Four lists of names. (54 95 336 674) |
| A list has no list tags. | 1 | [with_update_sections.pdf](https://github.com/Hopding/pdf-lib/blob/93dd36e85aa659a3bca09867d2d8fac172501fbe/assets/pdfs/with_update_sections.pdf), p. 1 | Paragraphs with a dot before them. (317 415 575 688) |
| A list has no list tags. | 1 | [225188.pdf](https://github.com/openpreserve/format-corpus/blob/be8d9e968cf857859ef2da032baaaa37252bd977/govdocs1-error-pdfs/error_set_1/225188.pdf), p. 1 | Lists of names. (72 82 514 683) |
| A list has no list tags. | 1 | [Motion_to_Dismiss_CRA_JV.pdf](https://github.com/SuffolkLITLab/massaccess/blob/54cdb25ae2be264f63b069742bd11965c10d4abc/html_output/2021-07-20_30.00/pdfs/Motion_to_Dismiss_CRA_JV.pdf), p. 1 | The statements 1 to 4. (48 513 504 630) |
| A list has no list tags. | 1 | [9789240101197-eng.pdf](https://github.com/WorldHealthOrganization/who-iris/blob/bc7e22c3f6ee56bcf59b4f9a24edfa34df8ab707/uploads/9789240101197-eng/9789240101197-eng.pdf), p. 44 | The four steps. (263 435 422 577) |
| A list has no list tags. | 1 | [Affidavit_Disclosing_Care_or_Custody_Proceeding.pdf](https://github.com/SuffolkLITLab/massaccess/blob/54cdb25ae2be264f63b069742bd11965c10d4abc/html_output/2021-07-22_17.10/pdfs/Affidavit_Disclosing_Care_or_Custody_Proceeding.pdf), p. 2 | The numbers 1 to 4. (104 161 548 372) |
| A list has several list tags, or a list in it is not in its item. | 1 | [GoForOptimization.pdf](https://github.com/pdfcpu/pdfcpu/blob/a21a372de6864eccd9e554df63c7950dfd1a4b47/pkg/testdata/GoForOptimization.pdf), p. 10 | The inner lists are next to the items, not in them. (127 45 683 428) |
| A list has several list tags, or a list in it is not in its item. | 1 | [RA_CI.pdf](https://github.com/pdfcpu/pdfcpu/blob/a21a372de6864eccd9e554df63c7950dfd1a4b47/pkg/testdata/RA_CI.pdf), p. 5 | The second item of the outer list is a list of its own. (47 656 549 727) |
| A list has several list tags, or a list in it is not in its item. | 1 | [CompactedPDFSyntaxMatrix.pdf](https://github.com/pdf-association/safedocs/blob/68f730ab8c39204844112c499c5707b79878533b/CompactedSyntax/CompactedPDFSyntaxMatrix.pdf), p. 1 | The numbers of the rows are eleven lists with one item. (42 212 106 899) |
| A list has several list tags, or a list in it is not in its item. | 1 | [apl-10001-tyco.pdf](https://github.com/GSA/idmanagement.gov/blob/b52f7abb3180c3b1beee0c088aaca10cf5989e30/docs/apl-10001-tyco.pdf), p. 2 | The inner list is not in the item that it belongs to. (108 500 403 614) |
| A list has several list tags, or a list in it is not in its item. | 1 | [en-1646133327-The Citizens Budget for the Financial year 2021_21 FINAL.pdf](https://github.com/worldbank/budget-and-expenditure-documents/blob/5ce0a8966d6ab4ec3d2cfa933060d8a6922ed6b1/Tanzania/Budget/Initial/2022/en-1646133327-The%20Citizens%20Budget%20for%20the%20Financial%20year%202021_21%20FINAL.pdf), p. 13 | The items of the inner lists are items of the outer one. (30 84 577 673) |
| A list has several list tags, or a list in it is not in its item. | 1 | [ModI-(webversion).pdf](https://github.com/codeforamerica/court.atlantaga.gov/blob/91087df926deb079ac1e132db5b19df6893d55da/pdfs/ModI-(webversion).pdf), p. 1 | The list is directly in another list. (144 428 562 472) |
| A table has no table tags. | 1 | [RA_CI.pdf](https://github.com/pdfcpu/pdfcpu/blob/a21a372de6864eccd9e554df63c7950dfd1a4b47/pkg/testdata/RA_CI.pdf), p. 5 | The table is one figure. (42 438 570 590) |
| A table has no table tags. | 1 | [PDFBOX-4417-054080.pdf](https://github.com/apache/pdfbox/blob/7cfbd1b7d79eb622f1e97e4f695068f32018c5ca/pdfbox/src/test/resources/input/merge/PDFBOX-4417-054080.pdf), p. 1 | Two tables are lines with blanks. (85 118 526 516) |
| A table has no table tags. | 1 | [ClipPathLetterFilter-Test1.pdf](https://github.com/UglyToad/PdfPig/blob/292ccd9c9897ea8fc98c06e2d068505ed7a4b35a/src/UglyToad.PdfPig.Tests/Integration/Documents/ClipPathLetterFilter-Test1.pdf), p. 50 | The table is one text. (72 147 539 506) |
| A table has no table tags. | 1 | [AS APPROVED DB2022_30.11.21.pdf](https://github.com/worldbank/budget-and-expenditure-documents/blob/5ce0a8966d6ab4ec3d2cfa933060d8a6922ed6b1/Kiribati/Budget/Initial/2022/AS%20APPROVED%20DB2022_30.11.21.pdf), p. 55 | The table is a figure with one text. (72 67 767 523) |
| A table has no table tags. | 1 | [Affidavit_Disclosing_Care_or_Custody_Proceeding.pdf](https://github.com/SuffolkLITLab/massaccess/blob/54cdb25ae2be264f63b069742bd11965c10d4abc/html_output/2021-07-22_17.10/pdfs/Affidavit_Disclosing_Care_or_Custody_Proceeding.pdf), p. 2 | The table of the children is several texts. (100 473 573 670) |
| Header cells are tagged as data, or do not say what they belong to. | 2 | [pr-138-example.pdf](https://github.com/jsvine/pdfplumber/blob/af4c1b149d736e876197c345a6b0378d17b3d189/tests/pdfs/pr-138-example.pdf), p. 2 | The names of the three groups of rows are data. (13 509 55 520)<br>The names of the loans are data. (12 175 100 498) |
| Header cells are tagged as data, or do not say what they belong to. | 1 | [with_xfa_fields.pdf](https://github.com/Hopding/pdf-lib/blob/93dd36e85aa659a3bca09867d2d8fac172501fbe/assets/pdfs/with_xfa_fields.pdf), p. 1 | The headers of three columns are not in the table. (253 517 547 525) |
| Header cells are tagged as data, or do not say what they belong to. | 1 | [apl-10001-tyco.pdf](https://github.com/GSA/idmanagement.gov/blob/b52f7abb3180c3b1beee0c088aaca10cf5989e30/docs/apl-10001-tyco.pdf), p. 2 | The words before the values are data. (90 142 241 467) |
| A decoration is tagged as content. | 1 | [issue8702.pdf](https://github.com/mozilla/pdf.js/blob/901028623eabe97a7bd611627200d4a3659de4aa/test/pdfs/issue8702.pdf), p. 1 | The background is in a Span element. (0 0 720 540) |
| A decoration is tagged as content. | 1 | [Motion_to_Dismiss_CRA_JV.pdf](https://github.com/SuffolkLITLab/massaccess/blob/54cdb25ae2be264f63b069742bd11965c10d4abc/html_output/2021-07-20_30.00/pdfs/Motion_to_Dismiss_CRA_JV.pdf), p. 1 | The lines to write on are read as underscores. (48 442 555 513) |
| A decoration is tagged as content. | 1 | [ModI-(webversion).pdf](https://github.com/codeforamerica/court.atlantaga.gov/blob/91087df926deb079ac1e132db5b19df6893d55da/pdfs/ModI-(webversion).pdf), p. 1 | The line for the signature is read as underscores. (348 85 579 98) |
| The name of a form field does not say what belongs into it. | 1 | [annotation-button-widget.pdf](https://github.com/mozilla/pdf.js/blob/901028623eabe97a7bd611627200d4a3659de4aa/test/pdfs/annotation-button-widget.pdf), p. 1 | All radio buttons have the same name, a technical one. (21 598 193 662) |
| The name of a form field does not say what belongs into it. | 2 | [testPDF_XFA_govdocs1_258578.pdf](https://github.com/apache/tika/blob/67c71c1e8724d951ff2190a8f5e9940fcb825a0b/tika-parsers/tika-parsers-standard/tika-parsers-standard-modules/tika-parser-pdf-module/src/test/resources/test-documents/testPDF_XFA_govdocs1_258578.pdf), p. 1 | The fields for the names of the teachers are called 1 to 5. (53 360 216 443)<br>DropDownList1 is the field for the program. (164 246 440 263) |
| The rows or columns of a table are not those that the page shows. | 1 | [iron-ore-q2-q3-2013.pdf](https://github.com/UglyToad/PdfPig/blob/292ccd9c9897ea8fc98c06e2d068505ed7a4b35a/src/UglyToad.PdfPig.Tests/Integration/Documents/iron-ore-q2-q3-2013.pdf), p. 7 | Each line of a cell is a row of its own. (38 154 561 807) |
| The rows or columns of a table are not those that the page shows. | 1 | [9789240093362-eng.pdf](https://github.com/WorldHealthOrganization/who-iris/blob/bc7e22c3f6ee56bcf59b4f9a24edfa34df8ab707/uploads/9789240093362-eng/9789240093362-eng.pdf), p. 36 | Four rows have no cell for the symbol, so the name is below “Symbol”. (57 84 539 376) |
| The rows or columns of a table are not those that the page shows. | 1 | [TechFAR Handbook_2014-08-07.pdf](https://github.com/usds/techfar-hub-website-v3/blob/963cb7aa835bff3556c555f657e73877cd1116f4/tech-far-hub/static/assets/files/TechFAR%20Handbook_2014-08-07.pdf), p. 27 | The cells with the numbers do not say that they are for two rows. (66 124 543 679) |
| Nothing, or only the colour, shows that a text is a link. | 1 | [links.pdf](https://github.com/w3c/wcag/blob/d319a6c62f7fd585e4bbbf549f07a15bdeadcd71/working-examples/pdf-links/links.pdf), p. 1 | Nothing shows that the last entry is a link. (108 571 169 583) |
| Nothing, or only the colour, shows that a text is a link. | 1 | [xdp_2.0.pdf](https://github.com/pdfcpu/pdfcpu/blob/a21a372de6864eccd9e554df63c7950dfd1a4b47/pkg/testdata/xdp_2.0.pdf), p. 12 | Nothing shows that the heading is a link. (71 279 211 297) |
| Nothing, or only the colour, shows that a text is a link. | 1 | [9789240093362-eng.pdf](https://github.com/WorldHealthOrganization/who-iris/blob/bc7e22c3f6ee56bcf59b4f9a24edfa34df8ab707/uploads/9789240093362-eng/9789240093362-eng.pdf), p. 36 | Nothing shows that the numbers of the references are links. (262 687 276 700) |
| Only the look of a text says something that matters. | 1 | [adobeImplOfPDFSpec.pdf](https://github.com/pdfcpu/pdfcpu/blob/a21a372de6864eccd9e554df63c7950dfd1a4b47/pkg/testdata/adobeImplOfPDFSpec.pdf), p. 7 | Text that is struck out reads like any other. (106 691 567 713) |
| Only the look of a text says something that matters. | 1 | [CompactedPDFSyntaxMatrix.pdf](https://github.com/pdf-association/safedocs/blob/68f730ab8c39204844112c499c5707b79878533b/CompactedSyntax/CompactedPDFSyntaxMatrix.pdf), p. 1 | Only bold says that a word is a keyword. (127 203 802 914) |
| Only the look of a text says something that matters. | 1 | [fpki-common-cp-2501.pdf](https://github.com/GSA/idmanagement.gov/blob/b52f7abb3180c3b1beee0c088aaca10cf5989e30/docs/archived/fpki-common-cp-2501.pdf), p. 3 | Only lines through and under the text say what was removed and added. (72 426 542 615) |
| The tags do not say where a note starts and ends. | 1 | [PDFBOX-5792-240045.pdf](https://github.com/apache/pdfbox/blob/7cfbd1b7d79eb622f1e97e4f695068f32018c5ca/pdfbox/src/test/resources/input/merge/PDFBOX-5792-240045.pdf), p. 6 | One Note element has eleven notes. (90 352 523 704) |
| The tags do not say where a note starts and ends. | 1 | [0000281.pdf](https://github.com/UglyToad/PdfPig/blob/292ccd9c9897ea8fc98c06e2d068505ed7a4b35a/src/UglyToad.PdfPig.Tests/Integration/SpecificTestDocuments/0000281.pdf), p. 1 | The note is a paragraph. (36 316 168 326) |
| The tags do not say where a note starts and ends. | 1 | [160F-2019.pdf](https://github.com/mozilla/pdf.js/blob/901028623eabe97a7bd611627200d4a3659de4aa/test/pdfs/160F-2019.pdf), p. 1 | Each line of the notes is a row of the table. (42 38 525 151) |
| Empty elements stand for the space between the lines. | 1 | [xdp_2.0.pdf](https://github.com/pdfcpu/pdfcpu/blob/a21a372de6864eccd9e554df63c7950dfd1a4b47/pkg/testdata/xdp_2.0.pdf), p. 12 | An empty paragraph. (306 36 319 57) |
| Empty elements stand for the space between the lines. | 1 | [TOME 1 LFR2021.pdf](https://github.com/worldbank/budget-and-expenditure-documents/blob/5ce0a8966d6ab4ec3d2cfa933060d8a6922ed6b1/Madagascar/Budget/Revised/revised%202021/TOME%201%20LFR2021.pdf), p. 19 | An empty paragraph. (42 524 560 543) |
| The text is in another language than the tags say. | 1 | [90 180 270 rotated.pdf](https://github.com/UglyToad/PdfPig/blob/292ccd9c9897ea8fc98c06e2d068505ed7a4b35a/src/UglyToad.PdfPig.Tests/Dla/Documents/90%20180%20270%20rotated.pdf), p. 1 | Latin, tagged as English. (112 62 467 209) |
| The text is in another language than the tags say. | 1 | [GeoBase_NHNC1_Data_Model_UML_EN.pdf](https://github.com/py-pdf/pypdf/blob/4b6ca7cbc4ff90ddd5280053afe364cba9db25d9/resources/GeoBase_NHNC1_Data_Model_UML_EN.pdf), p. 11 | English, tagged as French. (73 327 539 720) |
| A tag has another meaning than its content, or none. | 1 | [complete.pdf](https://github.com/apache/xmlgraphics-fop/blob/4029fff9b470f11e8b7b9ee3dedb28888bf261f8/fop/test/pdf/accessibility/pdf/complete.pdf), p. 5 | The page number is tagged as a quote. (306 201 310 211) |
| A tag has another meaning than its content, or none. | 1 | [R005_consultazione_ansc.pdf](https://github.com/italia/ansc/blob/852a4564b85a45cdb5f25da24e5df4e18011d619/docs/Caratteristiche_servizi/R005_consultazione_ansc.pdf), p. 1 | The headings, the lists and the table are all in one paragraph. (10 60 832 587) |
| Text is left out for readers. | 1 | [pr-138-example.pdf](https://github.com/jsvine/pdfplumber/blob/af4c1b149d736e876197c345a6b0378d17b3d189/tests/pdfs/pr-138-example.pdf), p. 2 | The date from which the rates apply is an artifact. (710 569 825 581) |
| Text is left out for readers. | 1 | [508_Leadership_Core_Competency_Model.pdf](https://github.com/GSA/Assets.Section508.gov/blob/c1d8f46b9cca483e744772229b91bbfcb8665381/assets/files/508_Leadership_Core_Competency_Model.pdf), p. 1 | The title is an artifact. (72 538 410 559) |
| A formula has no Formula tag. | 1 | [testJournalParser.pdf](https://github.com/apache/tika/blob/67c71c1e8724d951ff2190a8f5e9940fcb825a0b/tika-parsers/tika-parsers-ml/tika-parser-nlp-module/src/test/resources/test-documents/testJournalParser.pdf), p. 5 | The formulas are plain text. (45 80 572 738) |

<!-- END missed mistakes -->

</details>

## Progress

![Two charts of the results by date. The table below has the same figures.](accuracy.svg)

Each line is a change that altered a figure. All versions were measured with the same files, and counted by the same program. After a change of the files or the judgements, `node scripts/accuracy-history.mjs` builds each version and measures it again. The judged places are findings of the version of 26 December 2026, so older versions can only have fewer of them. The whole pages do not depend on any version.

<details>
<summary>All changes</summary>

<!-- BEGIN history -->

| Date | Change | veraPDF: found of 240 | veraPDF: pass of 195 | Techniques: found of 39 | Techniques: pass of 42 | Documents: also in PAVE, of the clauses that fail in veraPDF | Documents: only in PAVE | Judged places: right ones that are reported | Judged places: wrong ones that are reported | Newest pages: mistakes found at their place | Earlier pages: the same |
| --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- |
| 2026-12-26 | [Silent words, and several paragraphs in any element (`actual-text`, `paragraph-text`)](https://github.com/nullptrerror/pave-core/commit/2c7c575) | 233 | 181 | 32 | 42 | 2089 of 2157 | 257 | 450 of 450 | 53 of 59 | 88 of 144 | 237 of 364 |
| 2026-12-26 | [Lists with empty paragraphs between their items (`list-tagging`)](https://github.com/nullptrerror/pave-core/commit/fa82f48) | 233 | 181 | 32 | 42 | 2089 of 2157 | 257 | 441 of 450 | 53 of 59 | 88 of 144 | 233 of 364 |
| 2026-12-26 | [Headings that look unlike the tagged ones (`heading-text`)](https://github.com/nullptrerror/pave-core/commit/c41e75e) | 233 | 181 | 32 | 42 | 2089 of 2157 | 257 | 423 of 450 | 53 of 59 | 88 of 144 | 231 of 364 |
| 2026-12-26 | [Bold headings and titles that are only paragraphs (`heading-text`)](https://github.com/nullptrerror/pave-core/commit/617b916) | 233 | 181 | 32 | 42 | 2089 of 2157 | 257 | 417 of 450 | 52 of 59 | 81 of 144 | 229 of 364 |
| 2026-12-26 | [Lines and areas that are tagged as content (`tagged-drawing`)](https://github.com/nullptrerror/pave-core/commit/a259978) | 233 | 181 | 32 | 42 | 2089 of 2157 | 257 | 414 of 450 | 52 of 59 | 79 of 144 | 228 of 364 |
| 2026-12-26 | [Text in another language than the tags say (`language-words`)](https://github.com/nullptrerror/pave-core/commit/7917686) | 233 | 181 | 32 | 42 | 2089 of 2157 | 257 | 397 of 450 | 52 of 59 | 73 of 144 | 225 of 364 |
| 2026-12-26 | [Headings of documents that have no heading tags (`heading-text`)](https://github.com/nullptrerror/pave-core/commit/c13e43c) | 233 | 181 | 32 | 42 | 2089 of 2157 | 257 | 383 of 450 | 52 of 59 | 73 of 144 | 217 of 364 |
| 2026-12-26 | [Each web address in the text has a place of its own, and one with a link on it is no finding](https://github.com/nullptrerror/pave-core/commit/556a43c) | 233 | 181 | 32 | 42 | 2089 of 2157 | 257 | 358 of 450 | 52 of 59 | 66 of 144 | 189 of 364 |
| 2026-12-26 | [Signs of a font, headers that pages repeat, shadows of blanks, corners of pages](https://github.com/nullptrerror/pave-core/commit/6992190) | 233 | 181 | 32 | 42 | 2089 of 2157 | 257 | 347 of 450 | 53 of 59 | 66 of 144 | 189 of 364 |
| 2026-12-26 | [Judgements for the findings that only PAVE has](https://github.com/nullptrerror/pave-core/commit/3b44846) | 233 | 181 | 32 | 42 | 2089 of 2157 | 257 | 347 of 450 | 57 of 59 | 66 of 144 | 189 of 364 |
| 2026-12-26 | [Two paragraphs in one element (`paragraph-text/several`)](https://github.com/nullptrerror/pave-core/commit/ea66bfc) | 233 | 181 | 32 | 42 | 2089 of 2157 | 257 | 347 of 450 | 57 of 59 | 66 of 144 | 189 of 364 |
| 2026-12-26 | [A title with the level of the main headings](https://github.com/nullptrerror/pave-core/commit/6a519e3) | 233 | 181 | 31 | 42 | 2089 of 2157 | 257 | 341 of 450 | 57 of 59 | 66 of 144 | 188 of 364 |
| 2026-12-26 | [Characters that the font knows as other ones](https://github.com/nullptrerror/pave-core/commit/ea4cbd4) | 233 | 181 | 30 | 42 | 2089 of 2157 | 257 | 338 of 450 | 57 of 59 | 66 of 144 | 188 of 364 |
| 2026-12-26 | [Languages that end with a zero byte, and font programs of another format](https://github.com/nullptrerror/pave-core/commit/b117c68) | 233 | 181 | 29 | 42 | 2089 of 2157 | 257 | 338 of 450 | 57 of 59 | 66 of 144 | 188 of 364 |
| 2026-12-26 | [Fields that no page has, mapped standard types, fonts without a glyph map, layers without settings](https://github.com/nullptrerror/pave-core/commit/0750642) | 233 | 181 | 29 | 42 | 2075 of 2157 | 257 | 338 of 450 | 57 of 59 | 66 of 144 | 188 of 364 |
| 2026-12-26 | [Symbols of ZapfDingbats need a Unicode value for PDF/UA](https://github.com/nullptrerror/pave-core/commit/57ae520) | 233 | 181 | 29 | 42 | 2075 of 2157 | 264 | 315 of 450 | 51 of 59 | 66 of 144 | 183 of 364 |
| 2026-12-26 | [PDF/UA-1 needs a file of PDF 1.0 to 1.7](https://github.com/nullptrerror/pave-core/commit/8b40df2) | 233 | 181 | 29 | 42 | 2027 of 2157 | 264 | 315 of 450 | 51 of 59 | 66 of 144 | 183 of 364 |
| 2026-12-26 | [Form elements hold one field and nothing else](https://github.com/nullptrerror/pave-core/commit/8875247) | 233 | 181 | 29 | 42 | 2021 of 2157 | 264 | 315 of 450 | 51 of 59 | 66 of 144 | 183 of 364 |
| 2026-12-25 | [fix(fonts): check the fonts that only annotations use](https://github.com/nullptrerror/pave-core/commit/5fc9622) | 233 | 181 | 29 | 42 | 2008 of 2157 | 264 | 315 of 450 | 51 of 59 | 66 of 144 | 183 of 364 |
| 2026-12-25 | [Columns that are read across are a warning](https://github.com/nullptrerror/pave-core/commit/077ab82) | 233 | 181 | 29 | 42 | 1949 of 2157 | 264 | 315 of 450 | 51 of 59 | 66 of 144 | 183 of 364 |
| 2026-12-25 | [Each finding for PDF/UA names its clause](https://github.com/nullptrerror/pave-core/commit/3710f9a) | 233 | 181 | 28 | 42 | 1949 of 2157 | 264 | 312 of 450 | 50 of 59 | 66 of 144 | 181 of 364 |
| 2026-12-23 | [feat(reading-order): notice paragraphs whose text is split or in the wrong order](https://github.com/nullptrerror/pave-core/commit/712eddd) | 205 | 181 | 28 | 42 | 1914 of 2157 | 267 | 289 of 450 | 49 of 59 | 65 of 144 | 181 of 364 |
| 2026-12-23 | [feat(core): ask for a look at pages whose tags lead from the bottom to the top](https://github.com/nullptrerror/pave-core/commit/3025c90) | 205 | 181 | 25 | 42 | 1914 of 2157 | 267 | 271 of 450 | 49 of 59 | 65 of 144 | 179 of 364 |
| 2026-12-23 | [fix(core): tell what was not checked from what fails](https://github.com/nullptrerror/pave-core/commit/c5374d8) | 205 | 181 | 24 | 42 | 1914 of 2157 | 267 | 199 of 450 | 39 of 59 | 56 of 144 | 140 of 364 |
| 2026-12-23 | [feat(core): check files that declare PDF/UA-2 against PDF/UA-2](https://github.com/nullptrerror/pave-core/commit/0a185c6) | 205 | 181 | 24 | 42 | 1914 of 2157 | 268 | 164 of 450 | 27 of 59 | 56 of 144 | 136 of 364 |
| 2026-12-23 | [feat(core): read the namespaces of structure types](https://github.com/nullptrerror/pave-core/commit/e82fe00) | 128 | 133 | 24 | 42 | 1914 of 2157 | 268 | 164 of 450 | 27 of 59 | 56 of 144 | 136 of 364 |
| 2026-12-23 | [feat(core): report identifiers and forms that stand for more than one piece of content](https://github.com/nullptrerror/pave-core/commit/38b6591) | 128 | 133 | 24 | 42 | 1915 of 2157 | 268 | 158 of 450 | 25 of 59 | 56 of 144 | 135 of 364 |
| 2026-12-23 | [feat(core): report headings that hold a paragraph or only one of their lines](https://github.com/nullptrerror/pave-core/commit/8812be5) | 127 | 133 | 24 | 42 | 1911 of 2157 | 266 | 158 of 450 | 25 of 59 | 56 of 144 | 135 of 364 |
| 2026-12-23 | [fix(core): warn about wrong dates instead of failing the document](https://github.com/nullptrerror/pave-core/commit/bd6c94a) | 127 | 133 | 22 | 42 | 1911 of 2157 | 266 | 148 of 450 | 22 of 59 | 56 of 144 | 134 of 364 |
| 2026-12-23 | [feat(core): report list labels that are not tagged or have the wrong style](https://github.com/nullptrerror/pave-core/commit/ba609fb) | 127 | 133 | 22 | 31 | 1913 of 2157 | 266 | 148 of 450 | 22 of 59 | 56 of 144 | 134 of 364 |
| 2026-12-22 | [feat(core): check how lists are numbered and tagged](https://github.com/nullptrerror/pave-core/commit/1939a33) | 127 | 133 | 20 | 31 | 1913 of 2157 | 266 | 106 of 450 | 22 of 59 | 49 of 144 | 118 of 364 |
| 2026-12-22 | [fix(core): read damaged objects in part and report them](https://github.com/nullptrerror/pave-core/commit/88f2d79) | 127 | 133 | 16 | 31 | 1913 of 2157 | 220 | 90 of 450 | 21 of 59 | 49 of 144 | 116 of 364 |
| 2026-12-22 | [feat(core): compare fonts with their embedded programs](https://github.com/nullptrerror/pave-core/commit/b5ba986) | 127 | 133 | 16 | 31 | 1911 of 2157 | 219 | 90 of 450 | 21 of 59 | 49 of 144 | 116 of 364 |
| 2026-12-22 | [fix(core): give each structure element one place in the tree](https://github.com/nullptrerror/pave-core/commit/8c3dacb) | 122 | 133 | 16 | 31 | 1881 of 2157 | 215 | 90 of 450 | 21 of 59 | 49 of 144 | 115 of 364 |
| 2026-12-22 | [fix(core): report pages that could not be checked](https://github.com/nullptrerror/pave-core/commit/55ddd84) | 122 | 133 | 16 | 31 | 1881 of 2157 | 214 | 90 of 450 | 21 of 59 | 49 of 144 | 115 of 364 |
| 2026-12-22 | [fix(rules): bound table spans and tighten list, header, and Unicode rules](https://github.com/nullptrerror/pave-core/commit/f8992c6) | 122 | 133 | 16 | 31 | 1881 of 2157 | 213 | 90 of 450 | 21 of 59 | 49 of 144 | 115 of 364 |
| 2026-12-22 | [feat(rules): check the document entries PDF/UA-1 requires](https://github.com/nullptrerror/pave-core/commit/cf4b2ad) | 119 | 131 | 15 | 31 | 1881 of 2157 | 213 | 90 of 450 | 21 of 59 | 49 of 144 | 115 of 364 |
| 2026-12-22 | [fix(rules): judge annotation, link, and field descriptions by PDF/UA-1](https://github.com/nullptrerror/pave-core/commit/991daf4) | 104 | 173 | 15 | 31 | 1864 of 2157 | 207 | 90 of 450 | 21 of 59 | 49 of 144 | 115 of 364 |
| 2026-12-22 | [fix(rules): judge document language by what each standard asks for](https://github.com/nullptrerror/pave-core/commit/e1a6f38) | 99 | 172 | 15 | 31 | 1763 of 2157 | 210 | 90 of 450 | 21 of 59 | 48 of 144 | 112 of 364 |
| 2026-12-22 | [feat(core)!: name issues by rule and cite the clause behind each one](https://github.com/nullptrerror/pave-core/commit/df8ecf0) | 99 | 154 | 15 | 31 | 1767 of 2157 | 221 | 90 of 450 | 21 of 59 | 48 of 144 | 112 of 364 |

<!-- END history -->

A number in brackets counts wrong files with any finding. These versions did not say which clause a finding is about, so nobody can tell whether it is the right one.

</details>

## What is not right yet

Every file below is something to solve. [Contributing](../CONTRIBUTING.md#solve-something-from-the-list) says how.

<!-- BEGIN open files -->

**veraPDF corpus, PDF/UA-1 and PDF/UA-2:** none.

**Techniques for accessible PDF:** 7

| File | What is wrong | Why PAVE does not know it | Help wanted |
| --- | --- | --- | --- |
| [UA1_Tpdf-G2_F03.pdf](https://github.com/pdf-association/techniques-for-accessible-pdf/blob/3e31095d8aeea941eccbbb766a23369374c2e9a6/fundamentals/2-text/G2_F03-Graphics-representing-text-incorrectly-tagged-as-figure/UA1_Tpdf-G2_F03.pdf) | A drawn word in a sentence that is a figure | No rule compares a figure with the text around it. | [#227](https://github.com/nullptrerror/pave-core/issues/227) |
| [UA1_Tpdf-G3_F02.pdf](https://github.com/pdf-association/techniques-for-accessible-pdf/blob/3e31095d8aeea941eccbbb766a23369374c2e9a6/fundamentals/3-content/G3_F02-Real-content-incorrectly-tagged/UA1_Tpdf-G3_F02.pdf) | A paragraph that is an artifact | `artifact-text` compares an artifact with the other text of the page, and here there is hardly any. |  |
| [UA1_Tpdf-G3_F03.pdf](https://github.com/pdf-association/techniques-for-accessible-pdf/blob/3e31095d8aeea941eccbbb766a23369374c2e9a6/fundamentals/3-content/G3_F03-Decorative-content-incorrectly-tagged-as-figure/UA1_Tpdf-G3_F03.pdf) | A background that is a figure | No rule notices a figure that lies behind the text. | [#225](https://github.com/nullptrerror/pave-core/issues/225) |
| [UA1_Tpdf-G4_F04.pdf](https://github.com/pdf-association/techniques-for-accessible-pdf/blob/3e31095d8aeea941eccbbb766a23369374c2e9a6/fundamentals/4-logical-content-order/G4_F04-Sidebar-incorrectly-located-in-the-document-s-content-order/UA1_Tpdf-G4_F04.pdf) | A sidebar at the wrong place of the order | `reading-order` only notices pages that are read from the bottom to the top, columns that are read across, and paragraphs whose own parts are in the wrong order. |  |
| [UA1_Tpdf-G5_F03.pdf](https://github.com/pdf-association/techniques-for-accessible-pdf/blob/3e31095d8aeea941eccbbb766a23369374c2e9a6/fundamentals/5-appropriate-semantics/G5_F03-Single-semantic-unit-of-content-inappropriately-tagged/UA1_Tpdf-G5_F03.pdf) | A paragraph around a picture that is tagged as two | `paragraph-text` looks for a sentence that goes on in the next paragraph, and here each part ends with a full stop. |  |
| [UA1_Tpdf-H_F03.pdf](https://github.com/pdf-association/techniques-for-accessible-pdf/blob/3e31095d8aeea941eccbbb766a23369374c2e9a6/headings/H_F03-Paragraph-incorrectly-tagged-as-H2/UA1_Tpdf-H_F03.pdf) | A paragraph that is a heading | `heading-style` compares headings with each other, and not with the paragraphs. | [#226](https://github.com/nullptrerror/pave-core/issues/226) |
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

- **The files are small and made for tests.** Each one has a single mistake. The figures say little about how many problems are found in real documents. For those, [the judged places](#findings-that-only-pave-has) say how many findings are wrong, and [the whole pages](#mistakes-on-whole-pages) what is not found.
- **Both sets were also used during the development of the scanner.** Files that it has not seen can give lower figures.
- **Two programs that agree can both be wrong,** and neither notices what a person would. For the real documents, a judgement by people [is still needed](https://github.com/nullptrerror/pave-core/issues/228).
- **WCAG is hardly covered.** Neither set has judgements for it, and veraPDF does not check it.

## Run it again

```sh
cargo build --release -p pave-cli
node scripts/accuracy.mjs --pave target/release/pave
```

The first run downloads the files, about 90 MB. The output has the files whose result is another one than in `accuracy/results.json`. If a change of yours alters the figures, add `--write` and commit what it changes. `--what "text"` names the change in the table above.
