// Copyright 2026 Matias Miranda Noriega (NullPtrError)
// SPDX-License-Identifier: MPL-2.0

//! Prints what `extract_page_leaves` gives for a file, as compact JSON.
//!
//! ```text
//! cargo run --release -p pave-core --example page_leaves -- <file> [--page <index> | --max <pages>]
//! ```

use pave_core::leaf_export::extract_page_leaves;

fn main() -> Result<(), String> {
    let mut args = std::env::args().skip(1);
    let path = args.next().ok_or("A file is missing.")?;
    let option = args.next();
    let number = args.next().map(|n| n.parse::<usize>());
    let number = number.transpose().map_err(|e| e.to_string())?;
    let (page, max) = match (option.as_deref(), number) {
        (None, _) => (None, None),
        (Some("--page"), Some(page)) => (Some([page]), None),
        (Some("--max"), Some(max)) => (None, Some(max)),
        _ => return Err("Expected --page <index> or --max <pages>.".into()),
    };
    let bytes = std::fs::read(path).map_err(|e| e.to_string())?;
    let leaves = extract_page_leaves(&bytes, max, page.as_ref().map(|page| page.as_slice()))?;
    let json = serde_json::to_string(&leaves).map_err(|e| e.to_string())?;
    println!("{json}");
    Ok(())
}
