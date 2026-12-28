# Speed

<!-- Written by scripts/speed.mjs from docs/speed.json. -->

How long the versions of PAVE take, and veraPDF, for the same documents on the same computer. Measured on 2026-12-28 by [this run](https://github.com/nullptrerror/pave-core/actions/runs/52253846556).

## The versions of PAVE

Each version scans 501 real documents (110 MB) with one start and 4 processors.

| Version | Date | Seconds | Seconds of the processors | Most memory | Documents it can read |
| --- | --- | --- | --- | --- | --- |
| main (d020075) | 2026-12-28 | 6.1 (6.1 to 6.4) | 13.0 (12.9 to 13.5) | 253 MB | 502 of 502 |
| 0.4.1 | 2026-12-28 | 6.0 (6.0 to 6.0) | 12.8 (12.7 to 12.8) | 270 MB | 502 of 502 |
| 0.4.0 | 2026-12-27 | 6.0 (6.0 to 6.1) | 12.9 (12.8 to 12.9) | 272 MB | 502 of 502 |
| 0.3.1 | 2026-12-24 | 5.6 (5.6 to 5.9) | 12.0 (11.9 to 12.3) | 253 MB | 502 of 502 |
| 0.3.0 | 2026-12-24 | 5.6 (5.6 to 5.7) | 12.0 (11.9 to 12.1) | 256 MB | 502 of 502 |
| 0.2.1 | 2026-12-24 | 5.6 (5.5 to 5.6) | 11.9 (11.9 to 12.0) | 251 MB | 502 of 502 |
| 0.2.0 | 2026-12-23 | 5.8 (5.7 to 5.9) | 12.4 (12.2 to 12.6) | 259 MB | 502 of 502 |
| 0.1.1 | 2026-12-20 | 9.1 (9.0 to 9.2) | 17.6 (17.5 to 17.8) | 247 MB | 502 of 502 |

Later versions check more, so a version that takes as long as the one before does more in this time. [Coverage](coverage.md) and [Accuracy](accuracy.md) have what they find.

## PAVE and veraPDF

PAVE 0.4.1 and veraPDF 1.30.4 scan the same documents in the same container, with the same number of processors.

|  | PAVE, seconds | veraPDF, seconds | PAVE, most memory | veraPDF, most memory |
| --- | --- | --- | --- | --- |
| One start for 501 documents, 1 processor | 10.4 (10.4 to 10.5) | 86.1 (83.6 to 88.5) | 181 MB | 410 MB |
| One start for 501 documents, 4 processors | 6.5 (6.5 to 6.5) | 54.8 (53.4 to 55.1) | 240 MB | 1,645 MB |
| One start for 501 documents, 4 processors, veraPDF with 4 processes | 6.5 (6.5 to 6.6) | 74.1 (72.9 to 74.8) | 245 MB | 1,082 MB in one of them |
| One start for each of 36 documents, 1 processor | 0.9 (0.9 to 0.9) | 138 (137 to 140) | 80 MB | 228 MB |

What is not the same:

- veraPDF only checks PDF/UA-1 here. PAVE always checks WCAG 2.2 as well, such as the contrast of the text.
- veraPDF runs in Java, which needs time to start. With one start for many documents, this hardly counts. With one for each, it is most of the time.
- veraPDF only uses several processes if it is told to. PAVE uses several processors for a part of its work without being told.
- Both find mistakes that the other one does not. [Accuracy](accuracy.md) compares what they find in the same documents.

## How it is measured

- The documents are the 502 real ones of [Accuracy](accuracy.md). veraPDF returned no result for 1 of the 502 documents in [the reference data](../accuracy/documents.json). The timings use the same 501 documents that every program can read. Each program has to write a result for each document, or the measurement fails.
- The computer has 4 processors (AMD EPYC 7763 64-Core Processor). The programs take turns 5 times, so that a slow moment meets all of them. One more turn at the start does not count.
- The table has the median, and the least and the most in brackets. The times include the start of the program. The results are written to memory and not to a disk.
- The numbers of two runs of this measurement are not comparable, because the computers can differ. So each run measures all versions again.

The workflow `Speed` does all of this, and anyone can start it in a fork. Its summary has this page with the new numbers. [Benchmark](benchmark.md) says how each pull request is compared with the version before it.
