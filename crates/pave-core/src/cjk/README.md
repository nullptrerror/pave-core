# CJK CMap data

The `*.bcmap` files are Adobe's CMap resources for the Adobe-GB1, Adobe-CNS1, Adobe-Japan1 and Adobe-Korea1 character collections. They are in the binary "bcmap" form distributed with pdf.js (`pdfjs-dist` 4.10.38, `cmaps/`).

There are two kinds of file:
- The predefined CMaps of ISO 32000-1 Table 118, which map character codes to CIDs.
- The `Adobe-<Ordering>-UCS2` CMaps, which map CIDs to Unicode.

Licences:
- **The CMap data:** Adobe's BSD-style licence, reproduced in [LICENSE](LICENSE). Copyright 1990-2009 Adobe Systems Incorporated.
- **The bcmap reader in `../cjk.rs`:** a Rust port of pdf.js's `BinaryCMapReader` (`src/core/binary_cmap.js`). pdf.js is Copyright Mozilla Foundation, licensed under the Apache License, Version 2.0 (https://www.apache.org/licenses/LICENSE-2.0).

To refresh the data, copy the same file names from a newer `pdfjs-dist/cmaps`. Every CMap a bundled file names with `usecmap` must be bundled too; the unit test `every_bundled_cmap_reads` checks this.
