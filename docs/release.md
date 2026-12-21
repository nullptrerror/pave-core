# Release & Distribution Guide

Distribution pipelines for `pave-core` are defined in `.github/workflows/release.yml` and `dist-workspace.toml`. Publishing is gated on explicit version tags (`v*`) or manual `workflow_dispatch` inputs so normal PRs and commits to `main` never publish externally.

## 1. WebAssembly npm Package (`@nxf/pave-core`)

Published from GitHub Actions using **npm OIDC Trusted Publishing with provenance** (`permissions: { id-token: write, contents: read }`, Node `24` / `npm >= 11.5.1`, **zero stored `NPM_TOKEN`**).

### One-Time Manual Bootstrap (Before First Automated Release)
Per npm Trusted Publishing requirements:
1. Ensure the GitHub repository is public if automatic provenance attestation is desired (provenance attaches only when publishing a public package from a public GitHub repository).
2. Perform the **initial publish manually** so `@nxf/pave-core` exists on npm (npm requires a package to exist before a trusted publisher can be configured):
   ```sh
   wasm-pack build crates/pave-wasm --target web --release --out-dir pkg
   node scripts/prepare-npm-pkg.mjs --pkg-dir crates/pave-wasm/pkg \
     --repo-url "git+https://github.com/nullptrerror/pave-core.git"
   (cd crates/pave-wasm/pkg && npm publish --access public)
   ```
3. Configure the GitHub Actions trusted publisher on npmjs.com (or via `npm trust github @nxf/pave-core --allow-publish`, requiring `npm >= 11.15.0` and 2FA):
   - Repository: `nullptrerror/pave-core` (exact case matching `package.json` `repository.url`).
   - Workflow filename: `release.yml`.
   - Explicitly enable direct `npm publish` (configs created after Sep 2026 default to staged publishing unless `--allow-publish` is set).
4. Trigger the first CI publish within **2 days** of creating the trusted publisher so the configuration validates before expiring.
5. Once validated, enable **"Require two-factor authentication and disallow tokens"** in the npm package publishing settings.

## 2. Prebuilt CLI Binaries (`pave` via GitHub Releases / `cargo-dist`)

- `.github/workflows/release.yml` builds `pave` (`pave-cli`) with `--profile dist` (`lto = "fat"`, `codegen-units = 1`) across:
  - `x86_64-pc-windows-msvc` (`.zip`)
  - `x86_64-unknown-linux-gnu` (`.tar.gz`)
  - `x86_64-apple-darwin` (`.tar.gz`)
  - `aarch64-apple-darwin` (`.tar.gz`)
- Generates `SHA256SUMS.txt`, renders structured release notes via `scripts/generate-release-notes.mjs` (CLI sizes/checksums, `@nxf/pave-core` npm/provenance link, latest clean-room `models-*` ONNX model sizes/links, and software-only PR changelog), and automatically publishes the **Latest** GitHub Release.
- `dist-workspace.toml` provides matching `cargo-dist` metadata if you prefer `cargo dist generate` shell/PowerShell installers.

## 3. Rust Crates (`pave-core` and `pave-cli` on crates.io)

- Both workspace crates include complete `MPL-2.0`, `readme`, `homepage`, `repository`, `keywords`, and `categories` metadata (`pave-wasm` sets `publish = false`).
- The two locally patched vendored crates are packaged under dedicated names (`pave-lopdf` under `MIT` and `pave-zune-jpeg` under `MIT OR Apache-2.0 OR Zlib`, preserving full upstream licences, attribution, and `PATCHES.md`) and referenced via Cargo package renaming in `crates/pave-core/Cargo.toml` (`package = "pave-lopdf"`, `package = "pave-zune-jpeg"`), eliminating `[patch.crates-io]`.
- **One-time initial bootstrap:** Publish `pave-lopdf`, `pave-zune-jpeg`, `pave-core`, and `pave-cli` once manually using a short-lived `publish-new` token via `cargo login`, then configure **crates.io Trusted Publishing** (`GitHub Actions`, `nullptrerror/pave-core`, workflow `release.yml`) on `pave-core` and `pave-cli` and revoke the bootstrap token.
- Ongoing `v*.*.*` releases authenticate passwordlessly via `rust-lang/crates-io-auth-action@v1` (OIDC, `permissions: { id-token: write, contents: read }`, zero stored `CARGO_REGISTRY_TOKEN`).
