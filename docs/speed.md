# Speed

<!-- Written by scripts/speed.mjs from docs/speed.json. -->

How long the versions of PAVE take, and veraPDF, for the same documents on the same computer. Measured on 2026-12-26 by [this run](https://github.com/nullptrerror/pave-core/actions/runs/51891145101).

## The versions of PAVE

Each version scans 360 real documents (37 MB) with one start and 4 processors.

| Version | Date | Seconds | Seconds of the processors | Most memory | Documents it can read |
| --- | --- | --- | --- | --- | --- |
| main (b117c68) | 2026-12-25 | 1.3 (1.3 to 1.3) | 2.4 (2.4 to 2.4) | 195 MB | 360 of 360 |
| 0.3.1 | 2026-12-24 | 1.3 (1.3 to 1.3) | 2.4 (2.3 to 2.4) | 205 MB | 360 of 360 |
| 0.3.0 | 2026-12-24 | 1.3 (1.3 to 1.3) | 2.4 (2.4 to 2.4) | 193 MB | 360 of 360 |
| 0.2.1 | 2026-12-24 | 1.3 (1.3 to 1.3) | 2.4 (2.4 to 2.4) | 199 MB | 360 of 360 |
| 0.2.0 | 2026-12-23 | 1.3 (1.3 to 1.3) | 2.4 (2.4 to 2.4) | 193 MB | 360 of 360 |
| 0.1.1 | 2026-12-20 | 1.9 (1.9 to 1.9) | 3.3 (3.3 to 3.3) | 110 MB | 360 of 360 |

Later versions check more, so a version that takes as long as the one before does more in this time. [Coverage](coverage.md) and [Accuracy](accuracy.md) have what they find.

## PAVE and veraPDF

PAVE 0.3.1 and veraPDF 1.30.4 scan the same documents in the same container, with the same number of processors.

|  | PAVE, seconds | veraPDF, seconds | PAVE, most memory | veraPDF, most memory |
| --- | --- | --- | --- | --- |
| One start for 360 documents, 1 processor | 2.3 (2.3 to 2.4) | 25.3 (24.8 to 26.6) | 107 MB | 400 MB |
| One start for 360 documents, 4 processors | 1.7 (1.7 to 1.7) | 14.8 (14.6 to 15.1) | 184 MB | 889 MB |
| One start for 360 documents, 4 processors, veraPDF with 4 processes | 1.7 (1.7 to 1.7) | 24.5 (24.1 to 24.5) | 191 MB | 601 MB in one of them |
| One start for each of 36 documents, 1 processor | 0.3 (0.3 to 0.3) | 87.2 (86.9 to 89.3) | 45 MB | 189 MB |

What is not the same:

- veraPDF only checks PDF/UA-1 here. PAVE always checks WCAG 2.2 as well, such as the contrast of the text.
- veraPDF runs in Java, which needs time to start. With one start for many documents, this hardly counts. With one for each, it is most of the time.
- veraPDF only uses several processes if it is told to. PAVE uses several processors for a part of its work without being told.
- Both find mistakes that the other one does not. [Accuracy](accuracy.md) compares what they find in the same documents.

## How it is measured

- The documents are the 360 real ones of [Accuracy](accuracy.md). Each program has to write a result for each document, or the measurement fails.
- The computer has 4 processors (Intel(R) Xeon(R) 6975P-C). The programs take turns 5 times, so that a slow moment meets all of them. One more turn at the start does not count.
- The table has the median, and the least and the most in brackets. The times include the start of the program. The results are written to memory and not to a disk.
- The numbers of two runs of this measurement are not comparable, because the computers can differ. So each run measures all versions again.

The workflow `Speed` does all of this, and anyone can start it in a fork. Its summary has this page with the new numbers. [Benchmark](benchmark.md) says how each pull request is compared with the version before it.
