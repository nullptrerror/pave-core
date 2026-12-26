# Benchmark

The workflow `Benchmark` compares the time and memory of scans in a pull request with those of its base. It runs if the engine changed, and can also be started by hand for any two versions. The results are in the summary of the run. [Speed](speed.md) has the time and memory of all versions, and of veraPDF.

## How it measures

- `crates/pave-core/examples/benchmark_documents.rs` writes the documents: an ordinary one of 12 pages, two of 756 and 5,364 pages, one with very long lists, pages that share a large form, and a page with 33 MiB of content. None of them comes from other sources.
- Both versions are built and run on the same computer. They take turns, so a slow moment meets both. The results say so if both programs are the same, byte for byte.
- Each document is scanned five times by the native program and five times in WebAssembly (Node.js), each time in a new process. The table has the median, and the least and the most in brackets.
- The memory is the most that the native process had, and the size of the WebAssembly memory after the scan.

The check fails if a median is beyond the limits in `scripts/benchmark.mjs`: 1.5 times the time and 50 ms more, or 1.25 times the memory and 16 MB more. Smaller differences can be chance, because other programs run on the same computers.

If a change needs more time or memory for a good reason, say so in the pull request. It can be merged although the check fails.

## Size of the package

The workflow `CI` shows the size of the `.wasm` file, and fails if it is over the limit in `ci.yml`. Raise the limit together with the change that needs it.
