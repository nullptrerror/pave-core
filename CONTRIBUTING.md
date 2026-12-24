# Contributing

Thank you for your help. The most useful things are files with a wrong result, and corrections for them.

## Report a wrong result

[Open an issue](https://github.com/nullptrerror/pave-core/issues/new/choose) with the `id` of the finding, such as `heading-levels/skipped`, and say why it is wrong. A small PDF that shows it helps the most. Issues are public, so **do not attach a file with personal or confidential content**.

A file that crashes or blocks the program is different: see [SECURITY.md](SECURITY.md).

## Build and test

You need [Rust](https://rustup.rs). The version in `rust-toolchain.toml` is installed on the first build.

```sh
cargo build --release -p pave-cli
./target/release/pave document.pdf --text

cargo fmt --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
```

The WebAssembly package also needs [wasm-pack](https://github.com/wasm-bindgen/wasm-pack) and Node.js:

```sh
wasm-pack build crates/pave-wasm --target web --release --out-dir pkg
node scripts/prepare-npm-pkg.mjs --pkg-dir crates/pave-wasm/pkg
```

## Where things are

| Folder | |
| --- | --- |
| `crates/pave-core` | The checks. `src/rules` has a file for each topic, and `src/issues.rs` the list of all findings. |
| `crates/pave-cli` | The program `pave` |
| `crates/pave-wasm` | The npm package |
| `crates/pave-core/tests/fixture_suite` | The test documents, written in Rust |
| `fixtures` | These documents as PDFs, with the report of each |
| `vendor` | Changed copies of two libraries |

## Change a check

1. Add a small document that shows the mistake to `crates/pave-core/tests/fixture_suite`, and one that is right.
2. Run `cargo run -p pave-core --example fixture_gen`, which writes the PDFs and reports. Look at each changed report: it is a change that users will see.
3. Name the clause of the standard behind the check, from ISO 14289, ISO 32000 or WCAG.
4. Add a line to `Unreleased` in `CHANGELOG.md` if users will notice the change.

Please keep these rules:

- **All files in the repository are made by us or have a free licence.** Do not add PDFs from elsewhere.
- **Do not copy from programs whose licence does not allow it.** Write checks from the text of the standards.
- **A damaged file is normal input.** Return an error or a finding, do not panic, and give each loop and each allocation a limit.
- **Every scan of a file gives the same report,** in the native program and in WebAssembly.

## Pull requests

Give the title the form `fix(tables): ...` or `feat(report): ...` ([Conventional Commits](https://www.conventionalcommits.org)), because it becomes the commit message. The checks on GitHub have to pass.

Your contribution gets the licence of the project, the [Mozilla Public License 2.0](LICENSE).
