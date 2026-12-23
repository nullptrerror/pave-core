// Copyright 2026 Matias Miranda Noriega (NullPtrError)
// SPDX-License-Identifier: MPL-2.0

//! Writes the larger document that `scripts/compare-native-wasm.mjs` compares besides the fixtures.
//!
//! ```text
//! cargo run --release -p pave-core --example large_document -- target/large.pdf
//! ```

#[path = "../tests/fixture_suite/mod.rs"]
mod fixture_suite;

fn main() {
    let path = std::env::args().nth(1).expect("the path of the new file");
    std::fs::write(path, fixture_suite::large::document()).expect("the file can be written");
}
