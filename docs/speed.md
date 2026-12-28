# Speed

<!-- Written by scripts/speed.mjs from docs/speed.json. -->

How long the versions of PAVE take, and veraPDF, for the same documents on the same computer. Measured on 2026-12-28 by [this run](https://github.com/nullptrerror/pave-core/actions/runs/52360015861).

## The versions of PAVE

Each version scans 501 real documents (110 MB) with one start and 4 processors.

| Version | Date | Seconds | Seconds of the processors | Most memory | Documents it can read |
| --- | --- | --- | --- | --- | --- |
| main (d98c4e0) | 2026-12-28 | 5.0 (4.9 to 5.1) | 10.4 (10.3 to 10.5) | 252 MB | 502 of 502 |
| 0.5.0 | 2026-12-28 | 4.9 (4.8 to 4.9) | 10.2 (10.1 to 10.3) | 271 MB | 502 of 502 |
| 0.4.1 | 2026-12-28 | 4.9 (4.8 to 4.9) | 10.2 (10.1 to 10.2) | 263 MB | 502 of 502 |
| 0.4.0 | 2026-12-27 | 4.9 (4.9 to 5.0) | 10.3 (10.3 to 10.4) | 262 MB | 502 of 502 |
| 0.3.1 | 2026-12-24 | 4.6 (4.5 to 4.6) | 9.5 (9.4 to 9.7) | 250 MB | 502 of 502 |
| 0.3.0 | 2026-12-24 | 4.6 (4.5 to 4.7) | 9.6 (9.5 to 9.7) | 245 MB | 502 of 502 |
| 0.2.1 | 2026-12-24 | 4.6 (4.5 to 4.6) | 9.6 (9.4 to 9.6) | 250 MB | 502 of 502 |
| 0.2.0 | 2026-12-23 | 4.7 (4.6 to 4.7) | 9.8 (9.7 to 9.9) | 258 MB | 502 of 502 |
| 0.1.1 | 2026-12-20 | 7.4 (7.4 to 7.6) | 14.0 (13.9 to 14.2) | 247 MB | 502 of 502 |

Later versions check more, so a version that takes as long as the one before does more in this time. [Coverage](coverage.md) and [Accuracy](accuracy.md) have what they find.

## PAVE and veraPDF

PAVE 0.5.0 and veraPDF 1.30.4 scan the same documents in the same container, with the same number of processors.

|  | PAVE, seconds | veraPDF, seconds | PAVE, most memory | veraPDF, most memory |
| --- | --- | --- | --- | --- |
| One start for 501 documents, 1 processor | 8.6 (8.5 to 9.1) | 72.0 (67.1 to 75.1) | 181 MB | 410 MB |
| One start for 501 documents, 4 processors | 5.3 (5.3 to 5.4) | 42.5 (41.9 to 43.2) | 246 MB | 1,711 MB |
| One start for 501 documents, 4 processors, veraPDF with 4 processes | 5.5 (5.4 to 5.7) | 57.4 (55.7 to 58.2) | 250 MB | 1,148 MB in one of them |
| One start for each of 36 documents, 1 processor | 0.7 (0.7 to 0.7) | 108 (107 to 110) | 80 MB | 227 MB |

What is not the same:

- veraPDF only checks PDF/UA-1 here. PAVE always checks WCAG 2.2 as well, such as the contrast of the text.
- veraPDF runs in Java, which needs time to start. With one start for many documents, this hardly counts. With one for each, it is most of the time.
- veraPDF only uses several processes if it is told to. PAVE uses several processors for a part of its work without being told.
- Both find mistakes that the other one does not. [Accuracy](accuracy.md) compares what they find in the same documents.

## How it is measured

- The documents are the 502 real ones of [Accuracy](accuracy.md). veraPDF returned no result for 1 of the 502 documents in [the reference data](../accuracy/documents.json). The timings use the same 501 documents that every program can read. Each program has to write a result for each document, or the measurement fails.
- The computer has 4 processors (AMD EPYC 9V74 80-Core Processor). The programs take turns 5 times, so that a slow moment meets all of them. One more turn at the start does not count.
- The table has the median, and the least and the most in brackets. The times include the start of the program. The results are written to memory and not to a disk.
- The numbers of two runs of this measurement are not comparable, because the computers can differ. So each run measures all versions again.

The workflow `Speed` does all of this, and anyone can start it in a fork. Its summary has this page with the new numbers. [Benchmark](benchmark.md) says how each pull request is compared with the version before it.
