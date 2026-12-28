# Speed

<!-- Written by scripts/speed.mjs from docs/speed.json. -->

How long the versions of PAVE take, and veraPDF, for the same documents on the same computer. Measured on 2026-12-28 by [this run](https://github.com/nullptrerror/pave-core/actions/runs/52215438884).

## The versions of PAVE

Each version scans 501 real documents (110 MB) with one start and 4 processors.

| Version | Date | Seconds | Seconds of the processors | Most memory | Documents it can read |
| --- | --- | --- | --- | --- | --- |
| main (449706c) | 2026-12-27 | 6.6 (6.4 to 6.7) | 14.1 (13.9 to 14.2) | 256 MB | 502 of 502 |
| 0.4.0 | 2026-12-27 | 6.4 (6.4 to 6.6) | 13.8 (13.7 to 14.1) | 254 MB | 502 of 502 |
| 0.3.1 | 2026-12-24 | 6.0 (5.9 to 6.1) | 12.8 (12.7 to 13.0) | 273 MB | 502 of 502 |
| 0.3.0 | 2026-12-24 | 6.0 (5.9 to 6.1) | 12.9 (12.7 to 13.1) | 270 MB | 502 of 502 |
| 0.2.1 | 2026-12-24 | 6.0 (5.9 to 6.0) | 12.9 (12.6 to 13.0) | 291 MB | 502 of 502 |
| 0.2.0 | 2026-12-23 | 6.1 (5.9 to 6.2) | 13.2 (12.9 to 13.3) | 296 MB | 502 of 502 |
| 0.1.1 | 2026-12-20 | 9.8 (9.5 to 9.9) | 18.9 (18.6 to 19.3) | 242 MB | 502 of 502 |

Later versions check more, so a version that takes as long as the one before does more in this time. [Coverage](coverage.md) and [Accuracy](accuracy.md) have what they find.

## PAVE and veraPDF

PAVE 0.4.0 and veraPDF 1.30.4 scan the same documents in the same container, with the same number of processors.

|  | PAVE, seconds | veraPDF, seconds | PAVE, most memory | veraPDF, most memory |
| --- | --- | --- | --- | --- |
| One start for 501 documents, 1 processor | 12.2 (11.9 to 12.2) | 91.3 (87.3 to 93.5) | 180 MB | 413 MB |
| One start for 501 documents, 4 processors | 8.2 (7.7 to 8.3) | 58.1 (57.0 to 59.4) | 262 MB | 1,753 MB |
| One start for 501 documents, 4 processors, veraPDF with 4 processes | 7.8 (7.7 to 7.8) | 73.1 (71.8 to 75.3) | 247 MB | 1,155 MB in one of them |
| One start for each of 36 documents, 1 processor | 1.0 (0.9 to 1.0) | 125 (124 to 128) | 80 MB | 227 MB |

What is not the same:

- veraPDF only checks PDF/UA-1 here. PAVE always checks WCAG 2.2 as well, such as the contrast of the text.
- veraPDF runs in Java, which needs time to start. With one start for many documents, this hardly counts. With one for each, it is most of the time.
- veraPDF only uses several processes if it is told to. PAVE uses several processors for a part of its work without being told.
- Both find mistakes that the other one does not. [Accuracy](accuracy.md) compares what they find in the same documents.

## How it is measured

- The documents are the 502 real ones of [Accuracy](accuracy.md). veraPDF returned no result for 1 of the 502 documents in [the reference data](../accuracy/documents.json). The timings use the same 501 documents that every program can read. Each program has to write a result for each document, or the measurement fails.
- The computer has 4 processors (Intel(R) Xeon(R) Platinum 8370C CPU @ 2.80GHz). The programs take turns 5 times, so that a slow moment meets all of them. One more turn at the start does not count.
- The table has the median, and the least and the most in brackets. The times include the start of the program. The results are written to memory and not to a disk.
- The numbers of two runs of this measurement are not comparable, because the computers can differ. So each run measures all versions again.

The workflow `Speed` does all of this, and anyone can start it in a fork. Its summary has this page with the new numbers. [Benchmark](benchmark.md) says how each pull request is compared with the version before it.
