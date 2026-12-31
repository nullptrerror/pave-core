// Copyright 2026 Matias Miranda Noriega (NullPtrError)
// SPDX-License-Identifier: MPL-2.0

//! Packs bundled `src/cjk/*.bcmap` files into a single raw-deflate blob in `OUT_DIR`
//! when the `cjk` feature is enabled, reducing binary and WebAssembly data size while
//! keeping the source `.bcmap` files untouched.

use std::env;
use std::fmt::Write as _;
use std::fs;
use std::io::Write as _;
use std::path::PathBuf;

fn main() {
    println!("cargo:rerun-if-env-changed=CARGO_FEATURE_CJK");
    if env::var_os("CARGO_FEATURE_CJK").is_none() {
        return;
    }

    let manifest_dir =
        PathBuf::from(env::var_os("CARGO_MANIFEST_DIR").expect("CARGO_MANIFEST_DIR"));
    let cjk_dir = manifest_dir.join("src").join("cjk");
    println!("cargo:rerun-if-changed={}", cjk_dir.display());

    let mut entries: Vec<(String, PathBuf)> = fs::read_dir(&cjk_dir)
        .expect("read src/cjk directory")
        .filter_map(|entry| {
            let path = entry.ok()?.path();
            if path.extension().and_then(|e| e.to_str()) != Some("bcmap") {
                return None;
            }
            let stem = path.file_stem()?.to_str()?.to_string();
            Some((stem, path))
        })
        .collect();
    entries.sort_by(|a, b| a.0.cmp(&b.0));

    let mut raw = Vec::with_capacity(550_000);
    let mut index_rs = String::with_capacity(4_096);
    index_rs.push_str(
        "const BCMAP_DEFLATE: &[u8] = include_bytes!(concat!(env!(\"OUT_DIR\"), \"/cjk_bcmaps.deflate\"));\n",
    );

    let mut ranges: Vec<(String, usize, usize)> = Vec::with_capacity(entries.len());
    for (name, path) in &entries {
        println!("cargo:rerun-if-changed={}", path.display());
        let bytes = fs::read(path).expect("read bcmap file");
        let start = raw.len();
        raw.extend_from_slice(&bytes);
        ranges.push((name.clone(), start, bytes.len()));
    }

    let _ = writeln!(index_rs, "const BCMAP_RAW_LEN: usize = {};", raw.len());
    index_rs.push_str("fn bcmap_range(name: &str) -> Option<(usize, usize)> {\n    match name {\n");
    for (name, start, len) in &ranges {
        let _ = writeln!(index_rs, "        {name:?} => Some(({start}, {len})),");
    }
    index_rs.push_str("        _ => None,\n    }\n}\n");

    let mut encoder = flate2::write::DeflateEncoder::new(Vec::new(), flate2::Compression::best());
    encoder.write_all(&raw).expect("compress bcmaps");
    let compressed = encoder.finish().expect("finish bcmap compression");

    let out_dir = PathBuf::from(env::var_os("OUT_DIR").expect("OUT_DIR"));
    fs::write(out_dir.join("cjk_bcmaps.deflate"), compressed).expect("write cjk_bcmaps.deflate");
    fs::write(out_dir.join("cjk_index.rs"), index_rs).expect("write cjk_index.rs");
}
