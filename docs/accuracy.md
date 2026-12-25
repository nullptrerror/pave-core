# Accuracy

How often is `pave-core` right? This page compares it with two public sets of test files that others have made and judged. No expected result comes from this scanner.

The results are measured again for each pull request, with the same files and the same rules. [`accuracy/results.json`](../accuracy/results.json) has a line for each file, so the changes of a commit show which mistakes PAVE learned to find, and which it lost.

## Results

<!-- BEGIN results -->

| Set | Wrong files found | Only another finding | Nothing found | Right files that pass |
| --- | --- | --- | --- | --- |
| veraPDF corpus, PDF/UA-1 and PDF/UA-2 | **205 of 240** (85.4 %) | 34 | 1 | **181 of 195** (92.8 %) |
| Techniques for accessible PDF | **28 of 39** (71.8 %) | 11 | 0 | **42 of 42** (100.0 %) |

<!-- END results -->

The first set tests rules that a program can check. The second one also has mistakes that take an understanding of the page, such as a paragraph that is tagged as a heading.

## Progress

![Two charts of the results by date. The table below has the same figures.](accuracy.svg)

Each line is a change that altered a figure. All versions were measured with the same files, and counted by the same program.

<details>
<summary>All changes</summary>

<!-- BEGIN history -->

| Date | Change | veraPDF: found of 240 | veraPDF: pass of 195 | Techniques: found of 39 | Techniques: pass of 42 |
| --- | --- | --- | --- | --- | --- |
| 2026-12-23 | [feat(reading-order): notice paragraphs whose text is split or in the wrong order](https://github.com/nullptrerror/pave-core/commit/712eddd) | 205 | 181 | 28 | 42 |
| 2026-12-23 | [feat(core): ask for a look at pages whose tags lead from the bottom to the top](https://github.com/nullptrerror/pave-core/commit/3025c90) | 205 | 181 | 25 | 42 |
| 2026-12-23 | [feat(core): check files that declare PDF/UA-2 against PDF/UA-2](https://github.com/nullptrerror/pave-core/commit/0a185c6) | 205 | 181 | 24 | 42 |
| 2026-12-23 | [feat(core): report identifiers and forms that stand for more than one piece of content](https://github.com/nullptrerror/pave-core/commit/38b6591) | 128 | 133 | 24 | 42 |
| 2026-12-23 | [feat(core): report headings that hold a paragraph or only one of their lines](https://github.com/nullptrerror/pave-core/commit/8812be5) | 127 | 133 | 24 | 42 |
| 2026-12-23 | [fix(core): warn about wrong dates instead of failing the document](https://github.com/nullptrerror/pave-core/commit/bd6c94a) | 127 | 133 | 22 | 42 |
| 2026-12-23 | [feat(core): report list labels that are not tagged or have the wrong style](https://github.com/nullptrerror/pave-core/commit/ba609fb) | 127 | 133 | 22 | 31 |
| 2026-12-22 | [feat(core): check how lists are numbered and tagged](https://github.com/nullptrerror/pave-core/commit/1939a33) | 127 | 133 | 20 | 31 |
| 2026-12-22 | [feat(core): compare fonts with their embedded programs](https://github.com/nullptrerror/pave-core/commit/b5ba986) | 127 | 133 | 16 | 31 |
| 2026-12-22 | [fix(rules): bound table spans and tighten list, header, and Unicode rules](https://github.com/nullptrerror/pave-core/commit/f8992c6) | 122 | 133 | 16 | 31 |
| 2026-12-22 | [feat(rules): check the document entries PDF/UA-1 requires](https://github.com/nullptrerror/pave-core/commit/cf4b2ad) | 119 | 131 | 15 | 31 |
| 2026-12-22 | [fix(rules): judge annotation, link, and field descriptions by PDF/UA-1](https://github.com/nullptrerror/pave-core/commit/991daf4) | 104 | 173 | 15 | 31 |
| 2026-12-22 | [fix(rules): judge document language by what each standard asks for](https://github.com/nullptrerror/pave-core/commit/e1a6f38) | 99 | 172 | 15 | 31 |
| 2026-12-22 | [feat(core)!: name issues by rule and cite the clause behind each one](https://github.com/nullptrerror/pave-core/commit/df8ecf0) | 99 | 154 | 15 | 31 |
| 2026-12-21 | [fix(core): enforce ISO XMP prefix, Standard-14 FirstChar, composite CMap truncation, Reference XObject page, and outline cycles](https://github.com/nullptrerror/pave-core/commit/d3c934d) | (195) | 154 | (39) | 31 |
| 2026-12-20 | [feat: initial clean-room release v0.1.0](https://github.com/nullptrerror/pave-core/commit/b1e9abc) | (196) | 154 | (39) | 31 |

<!-- END history -->

A number in brackets counts wrong files with any finding. These versions did not say which clause a finding is about, so nobody can tell whether it is the right one.

</details>

## What is not right yet

Every file below is something to solve. [Contributing](../CONTRIBUTING.md#solve-something-from-the-list) says how.

<!-- BEGIN open files -->

**veraPDF corpus, PDF/UA-1 and PDF/UA-2:** 49

| File | Result | Findings |
| --- | --- | --- |
| [7.2-t03-fail-a.pdf](https://github.com/veraPDF/veraPDF-corpus/blob/bb75f4f0073d9350dfd058c0162a367e6fadf25e/PDF_UA-1/7.2%20Text/7.2-t03-fail-a.pdf) | Only another finding | `nesting-P/not-allowed` |
| [7.2-t03-fail-b.pdf](https://github.com/veraPDF/veraPDF-corpus/blob/bb75f4f0073d9350dfd058c0162a367e6fadf25e/PDF_UA-1/7.2%20Text/7.2-t03-fail-b.pdf) | Only another finding | `nesting-Caption/not-allowed` |
| [7.2-t03-fail-c.pdf](https://github.com/veraPDF/veraPDF-corpus/blob/bb75f4f0073d9350dfd058c0162a367e6fadf25e/PDF_UA-1/7.2%20Text/7.2-t03-fail-c.pdf) | Only another finding | `nesting-Caption/not-allowed` |
| [7.2-t04-fail-a.pdf](https://github.com/veraPDF/veraPDF-corpus/blob/bb75f4f0073d9350dfd058c0162a367e6fadf25e/PDF_UA-1/7.2%20Text/7.2-t04-fail-a.pdf) | Only another finding | `nesting-TR/not-allowed` |
| [7.2-t05-fail-a.pdf](https://github.com/veraPDF/veraPDF-corpus/blob/bb75f4f0073d9350dfd058c0162a367e6fadf25e/PDF_UA-1/7.2%20Text/7.2-t05-fail-a.pdf) | Only another finding | `nesting-THead/not-allowed` |
| [7.2-t06-fail-a.pdf](https://github.com/veraPDF/veraPDF-corpus/blob/bb75f4f0073d9350dfd058c0162a367e6fadf25e/PDF_UA-1/7.2%20Text/7.2-t06-fail-a.pdf) | Only another finding | `nesting-TBody/not-allowed` |
| [7.2-t07-fail-a.pdf](https://github.com/veraPDF/veraPDF-corpus/blob/bb75f4f0073d9350dfd058c0162a367e6fadf25e/PDF_UA-1/7.2%20Text/7.2-t07-fail-a.pdf) | Only another finding | `nesting-TFoot/not-allowed` |
| [7.2-t08-fail-a.pdf](https://github.com/veraPDF/veraPDF-corpus/blob/bb75f4f0073d9350dfd058c0162a367e6fadf25e/PDF_UA-1/7.2%20Text/7.2-t08-fail-a.pdf) | Only another finding | `nesting-TH/not-allowed` |
| [7.2-t09-fail-a.pdf](https://github.com/veraPDF/veraPDF-corpus/blob/bb75f4f0073d9350dfd058c0162a367e6fadf25e/PDF_UA-1/7.2%20Text/7.2-t09-fail-a.pdf) | Only another finding | `nesting-TD/not-allowed` |
| [7.2-t10-fail-a.pdf](https://github.com/veraPDF/veraPDF-corpus/blob/bb75f4f0073d9350dfd058c0162a367e6fadf25e/PDF_UA-1/7.2%20Text/7.2-t10-fail-a.pdf) | Only another finding | `nesting-Span/not-allowed` |
| [7.2-t11-fail-a.pdf](https://github.com/veraPDF/veraPDF-corpus/blob/bb75f4f0073d9350dfd058c0162a367e6fadf25e/PDF_UA-1/7.2%20Text/7.2-t11-fail-a.pdf) | Only another finding | `nesting-THead/not-allowed` |
| [7.2-t12-fail-a.pdf](https://github.com/veraPDF/veraPDF-corpus/blob/bb75f4f0073d9350dfd058c0162a367e6fadf25e/PDF_UA-1/7.2%20Text/7.2-t12-fail-a.pdf) | Only another finding | `nesting-TFoot/not-allowed` |
| [7.2-t13-fail-a.pdf](https://github.com/veraPDF/veraPDF-corpus/blob/bb75f4f0073d9350dfd058c0162a367e6fadf25e/PDF_UA-1/7.2%20Text/7.2-t13-fail-a.pdf) | Only another finding | `nesting-TR/not-allowed` |
| [7.2-t14-fail-a.pdf](https://github.com/veraPDF/veraPDF-corpus/blob/bb75f4f0073d9350dfd058c0162a367e6fadf25e/PDF_UA-1/7.2%20Text/7.2-t14-fail-a.pdf) | Only another finding | `nesting-TR/not-allowed` |
| [7.2-t17-fail-a.pdf](https://github.com/veraPDF/veraPDF-corpus/blob/bb75f4f0073d9350dfd058c0162a367e6fadf25e/PDF_UA-1/7.2%20Text/7.2-t17-fail-a.pdf) | Only another finding | `nesting-LI/not-allowed` |
| [7.2-t18-fail-a.pdf](https://github.com/veraPDF/veraPDF-corpus/blob/bb75f4f0073d9350dfd058c0162a367e6fadf25e/PDF_UA-1/7.2%20Text/7.2-t18-fail-a.pdf) | Only another finding | `nesting-LBody/not-allowed` |
| [7.2-t19-fail-a.pdf](https://github.com/veraPDF/veraPDF-corpus/blob/bb75f4f0073d9350dfd058c0162a367e6fadf25e/PDF_UA-1/7.2%20Text/7.2-t19-fail-a.pdf) | Only another finding | `nesting-Caption/not-allowed` |
| [7.2-t19-fail-b.pdf](https://github.com/veraPDF/veraPDF-corpus/blob/bb75f4f0073d9350dfd058c0162a367e6fadf25e/PDF_UA-1/7.2%20Text/7.2-t19-fail-b.pdf) | Only another finding | `nesting-Span/not-allowed` |
| [7.2-t19-fail-c.pdf](https://github.com/veraPDF/veraPDF-corpus/blob/bb75f4f0073d9350dfd058c0162a367e6fadf25e/PDF_UA-1/7.2%20Text/7.2-t19-fail-c.pdf) | Only another finding | `nesting-Caption/not-allowed` |
| [7.2-t20-fail-a.pdf](https://github.com/veraPDF/veraPDF-corpus/blob/bb75f4f0073d9350dfd058c0162a367e6fadf25e/PDF_UA-1/7.2%20Text/7.2-t20-fail-a.pdf) | Only another finding | `nesting-Span/not-allowed` |
| [7.2-t20-fail-b.pdf](https://github.com/veraPDF/veraPDF-corpus/blob/bb75f4f0073d9350dfd058c0162a367e6fadf25e/PDF_UA-1/7.2%20Text/7.2-t20-fail-b.pdf) | Only another finding | `nesting-L/not-allowed` |
| [7.2-t26-fail-a.pdf](https://github.com/veraPDF/veraPDF-corpus/blob/bb75f4f0073d9350dfd058c0162a367e6fadf25e/PDF_UA-1/7.2%20Text/7.2-t26-fail-a.pdf) | Only another finding | `nesting-TOCI/not-allowed` |
| [7.2-t27-fail-a.pdf](https://github.com/veraPDF/veraPDF-corpus/blob/bb75f4f0073d9350dfd058c0162a367e6fadf25e/PDF_UA-1/7.2%20Text/7.2-t27-fail-a.pdf) | Only another finding | `nesting-Caption/not-allowed` |
| [7.2-t27-fail-b.pdf](https://github.com/veraPDF/veraPDF-corpus/blob/bb75f4f0073d9350dfd058c0162a367e6fadf25e/PDF_UA-1/7.2%20Text/7.2-t27-fail-b.pdf) | Only another finding | `file-syntax/xmp-date`, `nesting-Caption/not-allowed` |
| [7.2-t27-fail-c.pdf](https://github.com/veraPDF/veraPDF-corpus/blob/bb75f4f0073d9350dfd058c0162a367e6fadf25e/PDF_UA-1/7.2%20Text/7.2-t27-fail-c.pdf) | Only another finding | `nesting-P/not-allowed` |
| [7.2-t36-fail-a.pdf](https://github.com/veraPDF/veraPDF-corpus/blob/bb75f4f0073d9350dfd058c0162a367e6fadf25e/PDF_UA-1/7.2%20Text/7.2-t36-fail-a.pdf) | Only another finding | `nesting-Span/not-allowed` |
| [7.2-t37-fail-a.pdf](https://github.com/veraPDF/veraPDF-corpus/blob/bb75f4f0073d9350dfd058c0162a367e6fadf25e/PDF_UA-1/7.2%20Text/7.2-t37-fail-a.pdf) | Only another finding | `nesting-Span/not-allowed` |
| [7.2-t38-fail-a.pdf](https://github.com/veraPDF/veraPDF-corpus/blob/bb75f4f0073d9350dfd058c0162a367e6fadf25e/PDF_UA-1/7.2%20Text/7.2-t38-fail-a.pdf) | Only another finding | `nesting-Span/not-allowed` |
| [7.2-t41-fail-a.pdf](https://github.com/veraPDF/veraPDF-corpus/blob/bb75f4f0073d9350dfd058c0162a367e6fadf25e/PDF_UA-1/7.2%20Text/7.2-t41-fail-a.pdf) | Only another finding | `header-cells/no-scope`, `table-shape/irregular-row` |
| [7.2-t42-fail-a.pdf](https://github.com/veraPDF/veraPDF-corpus/blob/bb75f4f0073d9350dfd058c0162a367e6fadf25e/PDF_UA-1/7.2%20Text/7.2-t42-fail-a.pdf) | Only another finding | `table-shape/irregular-row` |
| [7.2-t43-fail-a.pdf](https://github.com/veraPDF/veraPDF-corpus/blob/bb75f4f0073d9350dfd058c0162a367e6fadf25e/PDF_UA-1/7.2%20Text/7.2-t43-fail-a.pdf) | Only another finding | `table-shape/irregular-row` |
| [7.2-t43-fail-b.pdf](https://github.com/veraPDF/veraPDF-corpus/blob/bb75f4f0073d9350dfd058c0162a367e6fadf25e/PDF_UA-1/7.2%20Text/7.2-t43-fail-b.pdf) | Only another finding | `table-shape/irregular-row` |
| [7.2-t43-fail-c.pdf](https://github.com/veraPDF/veraPDF-corpus/blob/bb75f4f0073d9350dfd058c0162a367e6fadf25e/PDF_UA-1/7.2%20Text/7.2-t43-fail-c.pdf) | Only another finding | `table-shape/irregular-row` |
| [8.6-t01-fail-a.pdf](https://github.com/veraPDF/veraPDF-corpus/blob/bb75f4f0073d9350dfd058c0162a367e6fadf25e/PDF_UA-2/8.6%20Text%20string%20objects/8.6-t01-fail-a.pdf) | Only another finding | `bookmark-language/undetermined`, `document-language/malformed`, `metadata-language/undetermined` |
| [7.21.3.1-t01-fail-c.pdf](https://github.com/veraPDF/veraPDF-corpus/blob/bb75f4f0073d9350dfd058c0162a367e6fadf25e/PDF_UA-1/7.21%20Fonts/7.21.3%20Composite%20fonts/7.21.3.1%20General/7.21.3.1-t01-fail-c.pdf) | Nothing found |  |
| [7.1-t01-pass-b.pdf](https://github.com/veraPDF/veraPDF-corpus/blob/bb75f4f0073d9350dfd058c0162a367e6fadf25e/PDF_UA-1/7.1%20General/7.1-t01-pass-b.pdf) | Right, but fails | `file-syntax/marked-content-missing` |
| [7.2-t29-pass-a.pdf](https://github.com/veraPDF/veraPDF-corpus/blob/bb75f4f0073d9350dfd058c0162a367e6fadf25e/PDF_UA-1/7.2%20Text/7.2-t29-pass-a.pdf) | Right, but fails | `bookmark-language/undetermined`, `document-language/unknown`, `metadata-language/undetermined` |
| [7.2-t29-pass-b.pdf](https://github.com/veraPDF/veraPDF-corpus/blob/bb75f4f0073d9350dfd058c0162a367e6fadf25e/PDF_UA-1/7.2%20Text/7.2-t29-pass-b.pdf) | Right, but fails | `bookmark-language/undetermined`, `document-language/unknown`, `metadata-language/undetermined` |
| [7.2-t29-pass-c.pdf](https://github.com/veraPDF/veraPDF-corpus/blob/bb75f4f0073d9350dfd058c0162a367e6fadf25e/PDF_UA-1/7.2%20Text/7.2-t29-pass-c.pdf) | Right, but fails | `bookmark-language/undetermined`, `document-language/unknown`, `metadata-language/undetermined`, `part-language/unknown`, `text-language/undetermined` |
| [7.2-t29-pass-d.pdf](https://github.com/veraPDF/veraPDF-corpus/blob/bb75f4f0073d9350dfd058c0162a367e6fadf25e/PDF_UA-1/7.2%20Text/7.2-t29-pass-d.pdf) | Right, but fails | `bookmark-language/undetermined`, `document-language/unknown`, `metadata-language/undetermined`, `part-language/unknown`, `text-language/undetermined` |
| [7.2-t29-pass-e.pdf](https://github.com/veraPDF/veraPDF-corpus/blob/bb75f4f0073d9350dfd058c0162a367e6fadf25e/PDF_UA-1/7.2%20Text/7.2-t29-pass-e.pdf) | Right, but fails | `bookmark-language/undetermined`, `document-language/unknown`, `metadata-language/undetermined`, `part-language/unknown`, `text-language/undetermined` |
| [7.2-t29-pass-f.pdf](https://github.com/veraPDF/veraPDF-corpus/blob/bb75f4f0073d9350dfd058c0162a367e6fadf25e/PDF_UA-1/7.2%20Text/7.2-t29-pass-f.pdf) | Right, but fails | `bookmark-language/undetermined`, `document-language/unknown`, `metadata-language/undetermined`, `part-language/unknown`, `text-language/undetermined` |
| [7.21.3.1-t01-pass-d.pdf](https://github.com/veraPDF/veraPDF-corpus/blob/bb75f4f0073d9350dfd058c0162a367e6fadf25e/PDF_UA-1/7.21%20Fonts/7.21.3%20Composite%20fonts/7.21.3.1%20General/7.21.3.1-t01-pass-d.pdf) | Right, but fails | `cid-supplement/too-low` |
| [8.4.4-t02-pass-a.pdf](https://github.com/veraPDF/veraPDF-corpus/blob/bb75f4f0073d9350dfd058c0162a367e6fadf25e/PDF_UA-2/8.4%20Text%20representation%20for%20content/8.4.4%20Declaring%20natural%20language/8.4.4-t02-pass-a.pdf) | Right, but fails | `bookmark-language/undetermined`, `document-language/unknown`, `metadata-language/undetermined` |
| [8.4.4-t02-pass-b.pdf](https://github.com/veraPDF/veraPDF-corpus/blob/bb75f4f0073d9350dfd058c0162a367e6fadf25e/PDF_UA-2/8.4%20Text%20representation%20for%20content/8.4.4%20Declaring%20natural%20language/8.4.4-t02-pass-b.pdf) | Right, but fails | `bookmark-language/undetermined`, `document-language/unknown`, `metadata-language/undetermined` |
| [8.4.4-t02-pass-c.pdf](https://github.com/veraPDF/veraPDF-corpus/blob/bb75f4f0073d9350dfd058c0162a367e6fadf25e/PDF_UA-2/8.4%20Text%20representation%20for%20content/8.4.4%20Declaring%20natural%20language/8.4.4-t02-pass-c.pdf) | Right, but fails | `bookmark-language/undetermined`, `document-language/unknown`, `metadata-language/undetermined`, `part-language/unknown`, `text-language/undetermined` |
| [8.4.4-t02-pass-d.pdf](https://github.com/veraPDF/veraPDF-corpus/blob/bb75f4f0073d9350dfd058c0162a367e6fadf25e/PDF_UA-2/8.4%20Text%20representation%20for%20content/8.4.4%20Declaring%20natural%20language/8.4.4-t02-pass-d.pdf) | Right, but fails | `bookmark-language/undetermined`, `document-language/unknown`, `metadata-language/undetermined`, `part-language/unknown`, `text-language/undetermined` |
| [8.4.4-t02-pass-e.pdf](https://github.com/veraPDF/veraPDF-corpus/blob/bb75f4f0073d9350dfd058c0162a367e6fadf25e/PDF_UA-2/8.4%20Text%20representation%20for%20content/8.4.4%20Declaring%20natural%20language/8.4.4-t02-pass-e.pdf) | Right, but fails | `bookmark-language/undetermined`, `document-language/unknown`, `metadata-language/undetermined`, `part-language/unknown`, `text-language/undetermined` |
| [8.4.4-t02-pass-f.pdf](https://github.com/veraPDF/veraPDF-corpus/blob/bb75f4f0073d9350dfd058c0162a367e6fadf25e/PDF_UA-2/8.4%20Text%20representation%20for%20content/8.4.4%20Declaring%20natural%20language/8.4.4-t02-pass-f.pdf) | Right, but fails | `bookmark-language/undetermined`, `document-language/unknown`, `metadata-language/undetermined`, `part-language/unknown`, `text-language/undetermined` |

**Techniques for accessible PDF:** 11

| File | Result | Findings |
| --- | --- | --- |
| [UA1_Tpdf-G2_F02.pdf](https://github.com/pdf-association/techniques-for-accessible-pdf/blob/3e31095d8aeea941eccbbb766a23369374c2e9a6/fundamentals/2-text/G2_F02-Special-character-with-incorrect-Unicode-mapping/UA1_Tpdf-G2_F02.pdf) | Only another finding | `pdfua-identifier/missing` |
| [UA1_Tpdf-G2_F03.pdf](https://github.com/pdf-association/techniques-for-accessible-pdf/blob/3e31095d8aeea941eccbbb766a23369374c2e9a6/fundamentals/2-text/G2_F03-Graphics-representing-text-incorrectly-tagged-as-figure/UA1_Tpdf-G2_F03.pdf) | Only another finding | `pdfua-identifier/missing` |
| [UA1_Tpdf-G3_F02.pdf](https://github.com/pdf-association/techniques-for-accessible-pdf/blob/3e31095d8aeea941eccbbb766a23369374c2e9a6/fundamentals/3-content/G3_F02-Real-content-incorrectly-tagged/UA1_Tpdf-G3_F02.pdf) | Only another finding | `pdfua-identifier/missing` |
| [UA1_Tpdf-G3_F03.pdf](https://github.com/pdf-association/techniques-for-accessible-pdf/blob/3e31095d8aeea941eccbbb766a23369374c2e9a6/fundamentals/3-content/G3_F03-Decorative-content-incorrectly-tagged-as-figure/UA1_Tpdf-G3_F03.pdf) | Only another finding | `pdfua-identifier/missing` |
| [UA1_Tpdf-G4_F03.pdf](https://github.com/pdf-association/techniques-for-accessible-pdf/blob/3e31095d8aeea941eccbbb766a23369374c2e9a6/fundamentals/4-logical-content-order/G4_F03-Content-in-columns-incorrectly-ordered/UA1_Tpdf-G4_F03.pdf) | Only another finding | `pdfua-identifier/missing` |
| [UA1_Tpdf-G4_F04.pdf](https://github.com/pdf-association/techniques-for-accessible-pdf/blob/3e31095d8aeea941eccbbb766a23369374c2e9a6/fundamentals/4-logical-content-order/G4_F04-Sidebar-incorrectly-located-in-the-document-s-content-order/UA1_Tpdf-G4_F04.pdf) | Only another finding | `pdfua-identifier/missing` |
| [UA1_Tpdf-G5_F02.pdf](https://github.com/pdf-association/techniques-for-accessible-pdf/blob/3e31095d8aeea941eccbbb766a23369374c2e9a6/fundamentals/5-appropriate-semantics/G5_F02-Similar-real-content-inappropriately-tagged/UA1_Tpdf-G5_F02.pdf) | Only another finding | `pdfua-identifier/missing` |
| [UA1_Tpdf-G5_F03.pdf](https://github.com/pdf-association/techniques-for-accessible-pdf/blob/3e31095d8aeea941eccbbb766a23369374c2e9a6/fundamentals/5-appropriate-semantics/G5_F03-Single-semantic-unit-of-content-inappropriately-tagged/UA1_Tpdf-G5_F03.pdf) | Only another finding | `pdfua-identifier/missing` |
| [UA1_Tpdf-H_F03.pdf](https://github.com/pdf-association/techniques-for-accessible-pdf/blob/3e31095d8aeea941eccbbb766a23369374c2e9a6/headings/H_F03-Paragraph-incorrectly-tagged-as-H2/UA1_Tpdf-H_F03.pdf) | Only another finding | `pdfua-identifier/missing` |
| [UA1_Tpdf-H_F07.pdf](https://github.com/pdf-association/techniques-for-accessible-pdf/blob/3e31095d8aeea941eccbbb766a23369374c2e9a6/headings/H_F07-Both-title-and-top-level-headings-incorrectly-tagged-as-H1/UA1_Tpdf-H_F07.pdf) | Only another finding | `pdfua-identifier/missing` |
| [UA1_Tpdf-L_F08.pdf](https://github.com/pdf-association/techniques-for-accessible-pdf/blob/3e31095d8aeea941eccbbb766a23369374c2e9a6/list/L_F08-List-item-substructure-incorrectly-tagged/UA1_Tpdf-L_F08.pdf) | Only another finding | `file-syntax/xmp-date`, `pdfua-identifier/missing` |

<!-- END open files -->

## Reasons

**Right files of veraPDF that fail:**

- 12 of them declare languages such as `portugue` or `p-pt`. The form of the tag is valid, but no such language is registered (`document-language/unknown`). The other language findings in these files follow from that.
- For `7.21.3.1-t01-pass-b.pdf`, PDF/UA-1 asks for the opposite of what PDF/UA-2 does. The test set follows the later wording for both. The wrong file without a finding, `7.21.3.1-t01-fail-c.pdf`, is the counterpart.
- In one, a structure element refers to content that is not on the page (`file-syntax/marked-content-missing`).

**Wrong files of the techniques that are not found:**

- Columns that are read across, and a sidebar at the wrong place (`G4_F03` and `G4_F04`). `reading-order` only notices pages that are read from the bottom to the top, and paragraphs whose own parts are in the wrong order.
- A paragraph around a picture that is tagged as two (`G5_F03`). `paragraph-text` looks for a sentence that goes on in the next paragraph, and here each part ends with a full stop.
- A paragraph that is an artifact (`G3_F02`). `artifact-text` compares with the other text of the page, and here there is hardly any.
- Seven mistakes that no rule looks for: a character with the Unicode value of another one, a word or a background that is a figure, two paragraphs that are tagged as one, a paragraph or a title that is a heading, and a list item that continues outside its list.

## The sets

| Set | Files | Who says what is right |
| --- | --- | --- |
| [veraPDF corpus](https://github.com/veraPDF/veraPDF-corpus), folders `PDF_UA-1` and `PDF_UA-2` | 435 | The veraPDF project. The name of each file has the clause and `pass` or `fail`. |
| [Techniques for accessible PDF](https://github.com/pdf-association/techniques-for-accessible-pdf) | 81 | The PDF Association. The name of each file says what it shows, and an `F` marks the wrong ones. |

The files are not part of this repository. [`accuracy/sets.json`](../accuracy/sets.json) has the version of each set. If one is updated, all figures are measured again, because those of different files cannot be compared.

## How a file is counted

- **A wrong file of veraPDF is found** if a failure or a warning for PDF/UA names the clause that the file is about. A finding about another clause does not count: a file can have a second mistake, or the finding can be a false alarm. "Only another finding" has these files. Clause 7.18.7 only sends to 7.11, so a finding for 7.11 counts there.
- **A wrong file of the techniques is found** if one of the rules in `accuracy/techniques.json` has a finding. That file names the rules that are about the mistake. It is not enough that the file fails: all wrong files of this set also lack the entry that says that they are PDF/UA, so a program that looks for nothing else would notice every one. `H_F05` is left out: it should show a first heading of level 3, but the published file has one of level 1.
- **A right file passes** if it has no failure for PDF/UA. In the techniques, a failure for WCAG counts too. Warnings do not count.
- A file that cannot be scanned counts as wrong in both cases.

## Limits

- **The files are small and made for tests.** Each one has a single mistake. The figures say little about how many problems are found in real documents, or how many findings there are wrong.
- **Both sets were also used during the development of the scanner.** Files that it has not seen can give lower figures.
- **WCAG is hardly covered.** Neither set has judgements for it.

## Run it again

```sh
cargo build --release -p pave-cli
node scripts/accuracy.mjs --pave target/release/pave
```

The first run downloads the files, about 45 MB. The output has the files whose result is another one than in `accuracy/results.json`. If a change of yours alters the figures, add `--write` and commit what it changes. `--what "text"` names the change in the table above.
