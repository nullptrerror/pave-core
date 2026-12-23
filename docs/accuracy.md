# Accuracy

How often is `pave-core` right? This page compares it with two public sets of test files that others have made and judged. No expected result comes from this scanner.

## Results

| Set | Wrong files noticed | Right files that do not fail |
| --- | --- | --- |
| veraPDF corpus, PDF/UA-1 and PDF/UA-2 | 239 of 240 (99.6 %) | 181 of 195 (92.8 %) |
| Techniques for accessible PDF | 28 of 39 (71.8 %) | 42 of 42 (100 %) |

The first set tests rules that a program can check. The second one also has mistakes that take an understanding of the page, such as a paragraph that is tagged as a heading.

## The sets

| Set | Version | Files | Who says what is right |
| --- | --- | --- | --- |
| [veraPDF corpus](https://github.com/veraPDF/veraPDF-corpus), folders `PDF_UA-1` and `PDF_UA-2` | `bb75f4f`, September 2026 | 435 | The veraPDF project. The name of each file has the clause and `pass` or `fail`. |
| [Techniques for accessible PDF](https://github.com/pdf-association/techniques-for-accessible-pdf) | `3e31095`, August 2026 | 82 | The PDF Association. The name of each file says what it shows, and an `F` marks the wrong ones. |

The files are not part of this repository.

## How a file is counted

- **A wrong file of veraPDF** is noticed if it has a failure or a warning for PDF/UA. Four of the 239 files have only a warning, about the shape of a table.
- **A wrong file of the techniques** is noticed if one of the rules in `accuracy/techniques.json` has a finding. That file names the rules that are about the mistake, so other findings do not count. `H_F05` is left out: it should show a first heading of level 3, but the published file has one of level 1.
- **A right file** counts as failed if it has a failure for PDF/UA. In the techniques, a failure for WCAG counts too. Warnings do not count.

## Where the results differ

**The 14 right files of veraPDF that fail:**

| Files | Finding | Reason |
| --- | --- | --- |
| 12 | `document-language/unknown` | They declare languages such as `portugue` or `p-pt`. The form of the tag is valid, but no such language is registered. The other language findings in these files follow from that. |
| 1 | `cid-supplement/too-low` | PDF/UA-1 asks for the opposite of what PDF/UA-2 does. The test set follows the later wording for both. |
| 1 | `file-syntax/marked-content-missing` | A structure element refers to content that is not on the page. |

**The wrong file of veraPDF that is not noticed** is the counterpart of the second case: `7.21.3.1-t01-fail-c.pdf`.

**The 11 wrong files of the techniques that are not noticed:**

- Columns that are read across, and a sidebar at the wrong place (`G4_F03` and `G4_F04`). `reading-order` only notices pages that are read from the bottom to the top, and paragraphs whose own parts are in the wrong order.
- A paragraph around a picture that is tagged as two (`G5_F03`). `paragraph-text` looks for a sentence that goes on in the next paragraph, and here each part ends with a full stop.
- A paragraph that is an artifact (`G3_F02`). `artifact-text` compares with the other text of the page, and here there is hardly any.
- Seven mistakes that no rule looks for: a character with the Unicode value of another one, a word or a background that is a figure, two paragraphs that are tagged as one, a paragraph or a title that is a heading, and a list item that continues outside its list.

## Limits

- **The files are small and made for tests.** Each one has a single mistake. The figures say little about how many problems are found in real documents, or how many findings there are wrong.
- **Both sets were also used during the development of the scanner.** Files that it has not seen can give lower figures.
- **WCAG is hardly covered.** Neither set has judgements for it.
- For the veraPDF corpus, the count does not check that a finding is about the mistake of the file. The option `--files` lists the findings.

## Run it again

```sh
git clone https://github.com/veraPDF/veraPDF-corpus
git clone https://github.com/pdf-association/techniques-for-accessible-pdf
cargo build --release -p pave-cli
node scripts/accuracy.mjs --pave target/release/pave \
  --verapdf veraPDF-corpus --techniques techniques-for-accessible-pdf --files
```

The output has the results for each clause, each rule, and each technique. If a change alters the figures, update this page in the same pull request.
