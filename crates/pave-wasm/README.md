# @nxf/pave-core

Checks PDFs for accessibility: PDF/UA-1 (ISO 14289-1), PDF/UA-2 (ISO 14289-2) and WCAG 2.2. It is the WebAssembly build of [pave-core](https://github.com/nullptrerror/pave-core) and runs in browsers and in Node.js. A scan sends nothing over the network.

A program can check only a part of WCAG. `results.wcag.coverage` lists the criteria that still need a person.

## Usage

```js
import init, { scan_pdf } from '@nxf/pave-core';

await init();
const bytes = new Uint8Array(await file.arrayBuffer());
const report = scan_pdf(bytes, file.name);
if (!report.scan.engineCompleted) console.warn(report.scan.errors);
console.log(report.results, report.issues.length);
```

`scan_pdf` throws if the file cannot be read as a PDF. `scan_pdf_json` returns the same report as text. The package has TypeScript declarations of the report (`ScanReport`).

Without a bundler, import the package from a mirror of npm. Write the version that you want into the address, so that a new one cannot break the page:

```html
<script type="module">
  import init, { scan_pdf } from 'https://cdn.jsdelivr.net/npm/@nxf/pave-core@0.3.1/pave_wasm.js';
</script>
```

## In a Web Worker

**`scan_pdf` blocks its thread until the report is ready.** On the main thread of a page, nothing reacts in the meantime. This takes a moment for a short document, but several seconds for one with hundreds of pages, so scan in a worker:

```js
// pave-worker.js
import init, { scan_pdf } from '@nxf/pave-core';

const ready = init();

self.onmessage = async ({ data }) => {
  try {
    await ready;
    self.postMessage({ report: scan_pdf(data.bytes, data.name) });
  } catch (error) {
    self.postMessage({ error: String(error) });
  }
};
```

```js
// scan.js
/** Scans a File. The optional AbortSignal stops the scan. */
export async function scan(file, signal) {
  const bytes = new Uint8Array(await file.arrayBuffer());
  signal?.throwIfAborted();
  const worker = new Worker(new URL('./pave-worker.js', import.meta.url), { type: 'module' });
  try {
    return await new Promise((resolve, reject) => {
      signal?.addEventListener('abort', () => reject(signal.reason), { once: true });
      worker.onerror = (event) => reject(new Error(event.message));
      worker.onmessage = ({ data }) =>
        data.error ? reject(new Error(data.error)) : resolve(data.report);
      worker.postMessage({ bytes, name: file.name }, [bytes.buffer]);
    });
  } finally {
    worker.terminate();
  }
}
```

A scan does not report its progress. `worker.terminate()` stops it at any time, and it also gives the memory back: the memory of a WebAssembly module never gets smaller while the worker runs.

## Time and memory

Medians of five scans in Node.js on a GitHub computer (Intel Xeon 6973P-C). Phones and older computers need more time.

| Document | Size | Scan | Memory |
| --- | --- | --- | --- |
| 12 pages | 0.1 MB | 0.1 s | 19 MB |
| 756 pages | 21 MB | 4.4 s | 636 MB |
| 5,364 short pages | 24 MB | 3.9 s | 713 MB |

What the pages paint matters more than the size of the file.

## In Node.js

```js
// scan-file.mjs
import { readFileSync } from 'node:fs';
import { initSync, scan_pdf } from '@nxf/pave-core';

const wasm = import.meta.resolve('@nxf/pave-core/pave_wasm_bg.wasm');
initSync({ module: readFileSync(new URL(wasm)) });

const path = process.argv[2];
const report = scan_pdf(readFileSync(path), path);
console.log(report.results);
```

The native program `pave` is faster and uses all cores of the processor. [Its guide](https://github.com/nullptrerror/pave-core/blob/main/crates/pave-cli/README.md) says how to install it.

## What a page paints

`extract_page_leaves(bytes, pageIndex)` lists the texts, paths, images and shadings of a page with their boxes and colours. Without an index it lists all pages, or a selection of at most `maxPages`.

Each call loads the document again, which takes about 0.15 s for the two large documents above. If you need many pages, ask for all of them in one call.

A page has at most 4,096 entries. `leavesLeftOut` says how many more there are; what is painted last is left out. If parts of a page cannot be read, `errors` says why. A file that needs a password is an error, as in a scan.

## More

- [All findings and how to fix them](https://github.com/nullptrerror/pave-core/blob/main/docs/findings.md)
- [What a report contains](https://github.com/nullptrerror/pave-core/blob/main/docs/report.md)
- [What the ADA, Section 508 and EN 301 549 ask for](https://github.com/nullptrerror/pave-core/blob/main/docs/laws.md)
- [Send a PDF with a wrong result](https://github.com/nullptrerror/pave-core/issues/new?template=1-pdf.yml)

## Licence

Copyright 2026 Matias Miranda Noriega (NullPtrError). Licensed under MPL-2.0.
