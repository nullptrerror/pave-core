// Copyright 2026 Matias Miranda Noriega (NullPtrError)
// SPDX-License-Identifier: MPL-2.0

//! Writes the documents that `scripts/benchmark.mjs` scans.
//!
//! ```text
//! cargo run --release -p pave-core --example benchmark_documents -- target/benchmark/documents
//! ```

#[path = "../tests/fixture_suite/mod.rs"]
mod fixture_suite;

use std::path::PathBuf;

fn main() -> std::io::Result<()> {
    let folder = PathBuf::from(std::env::args().nth(1).expect("the path of a folder"));
    std::fs::create_dir_all(&folder)?;
    for (name, build) in fixture_suite::benchmark::DOCUMENTS {
        std::fs::write(folder.join(format!("{name}.pdf")), build())?;
    }
    Ok(())
}
