# pave-core

Pure Rust and WebAssembly PDF/UA-1 (ISO 14289-1), Matterhorn Protocol, and WCAG 2.x accessibility engine.

`pave-core` parses PDF structure trees, fonts, content streams, colour spaces, transparency groups, soft masks, and WCAG 2.1/2.2 contrast ratios with `#![forbid(unsafe_code)]` across all workspace crates, producing deterministic JSON reports byte-identical between native and WebAssembly builds.

## Deliverables

- **Rust library (`pave-core`):** embeddable scanner with extensible `ScanHooks` trait (`crates/pave-core`).
- **Command-line tool (`pave`, crate `pave-cli`):** standalone CLI binary emitting JSON accessibility reports (`crates/pave-cli`).
- **WebAssembly package (`@nxf/pave-core`):** browser and Node ESM WebAssembly bindings (`crates/pave-wasm`).
- **Opt-in AI layout detection weights:** clean-room ONNX models (`pave-ai-clean-v1-fp16w.onnx` / `int8w`, trained on permissively licensed public datasets) are distributed separately via [GitHub Releases (`models-v1`)](https://github.com/nullptrerror/pave-core/releases/tag/models-v1); no model binaries are stored in git.

## Quick Start

```sh
# Format, lint, test, and dependency audit
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
cargo deny check

# Build the native CLI
cargo build --release -p pave-cli
./target/release/pave path/to/document.pdf --minify

# Build the @nxf/pave-core WebAssembly package
wasm-pack build crates/pave-wasm --target web --release --out-dir pkg
node scripts/prepare-npm-pkg.mjs --pkg-dir crates/pave-wasm/pkg
```

See [docs/release.md](docs/release.md) for the release and distribution workflow (npm trusted publishing with provenance, GitHub Releases CLI binaries, and crates.io prerequisites).

## Licence

Copyright 2026 Matias Miranda Noriega (NullPtrError). Licensed under the [Mozilla Public License 2.0](LICENSE) (`MPL-2.0`). Vendored libraries under `vendor/` keep their own upstream licences and patch notes (`PATCHES.md`).
