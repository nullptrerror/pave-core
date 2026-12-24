# Laws and standards

Which rules ask for accessible PDFs, and what PAVE says about them. This page was checked in December 2026. It is no legal advice.

| Rule | Where | What a PDF has to meet | In a report |
| --- | --- | --- | --- |
| [ADA, Title II](https://www.ada.gov/resources/2024-03-08-web-rule/) | State and local governments in the USA | WCAG 2.1 AA | `results.wcag` |
| [Section 508](https://www.access-board.gov/ict/) | Federal agencies of the USA and what they buy | WCAG 2.0 AA. Programs that export PDFs have to be able to write PDF/UA-1. | `results.wcag`, `results.pdfua` |
| [EN 301 549](https://www.etsi.org/deliver/etsi_en/301500_301599/301549/) | The European Union, for public bodies and for the European Accessibility Act | WCAG 2.1 AA in version 3.2.1, WCAG 2.2 AA in version 4.1.1 of September 2026 | `results.wcag` |
| PDF/UA-1 (ISO 14289-1) and PDF/UA-2 (ISO 14289-2) | Contracts, and rules of organisations | The standard for tagged PDFs that screen readers can use | `results.pdfua` |

The Official Journal of the European Union says which version of EN 301 549 counts for a law.

**PAVE checks against WCAG 2.2 AA, which includes WCAG 2.1 AA and 2.0 AA.** A file without a failure there has none for the older versions either. The one criterion that version 2.2 dropped, 4.1.1, is about HTML and similar languages, and W3C counts it as always met.

## ADA, Title II

The rule of April 2024 names WCAG 2.1 AA for the web content and mobile apps of state and local governments. PDFs on their websites count as web content. The dates were moved by a year in April 2026:

| Who | From |
| --- | --- |
| Governments for 50,000 people or more | April 26, 2027 |
| Smaller ones, and special districts | April 26, 2028 |

There are exceptions, such as for documents that were already on the website before that date and that nobody needs for a service today. The [page of the Department of Justice](https://www.ada.gov/resources/2024-03-08-web-rule/) explains them with examples.

## What a program cannot say

`passed` means that PAVE found no failure. **It does not mean that a document meets a law or a standard.** A program can tell that a picture has a description, but not that the description is right. `results.wcag.coverage` in the report lists the criteria that a person still has to check, and [Reading a report](report.md#what-a-wcag-result-means) explains it.

To correct a file, look up its findings in [Findings and how to fix them](findings.md).
