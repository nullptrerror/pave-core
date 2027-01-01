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
    let manifest_dir =
        PathBuf::from(env::var_os("CARGO_MANIFEST_DIR").expect("CARGO_MANIFEST_DIR"));
    let out_dir = PathBuf::from(env::var_os("OUT_DIR").expect("OUT_DIR"));

    pack_standard_tables(&manifest_dir, &out_dir);

    println!("cargo:rerun-if-env-changed=CARGO_FEATURE_CJK");
    if env::var_os("CARGO_FEATURE_CJK").is_none() {
        return;
    }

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

    let deduped = long_range_lz_encode(&raw);
    let mut encoder = flate2::write::DeflateEncoder::new(Vec::new(), flate2::Compression::best());
    encoder.write_all(&deduped).expect("compress bcmaps");
    let compressed = encoder.finish().expect("finish bcmap compression");

    fs::write(out_dir.join("cjk_bcmaps.deflate"), compressed).expect("write cjk_bcmaps.deflate");
    fs::write(out_dir.join("cjk_index.rs"), index_rs).expect("write cjk_index.rs");
}

/// Deduplicates matches farther than DEFLATE's 32 KiB sliding window (such as
/// `Uni*-UCS2-H` vs `Uni*-UTF16-H` CJK CMaps) before feeding the stream to
/// `flate2`. Encodes `[ops_len: u32 LE][ops][lits]` where `ops` is a sequence
/// of LEB128 varints `(lit_len, dist, [match_len if dist != 0])`.
fn long_range_lz_encode(data: &[u8]) -> Vec<u8> {
    use std::collections::HashMap;

    const MIN_MATCH: usize = 8;
    const MIN_DIST: usize = 32_768;
    const MAX_CHAIN: usize = 16;

    fn push_varint(buf: &mut Vec<u8>, mut v: usize) {
        loop {
            let b = (v & 0x7f) as u8;
            v >>= 7;
            if v != 0 {
                buf.push(b | 0x80);
            } else {
                buf.push(b);
                break;
            }
        }
    }

    let n = data.len();
    let mut ops = Vec::with_capacity(16_384);
    let mut lits = Vec::with_capacity(n);
    let mut table: HashMap<u64, Vec<u32>> = HashMap::with_capacity(n / 2);
    let mut i = 0usize;
    let mut lit_start = 0usize;

    while i + MIN_MATCH <= n {
        let key = u64::from_le_bytes(data[i..i + 8].try_into().unwrap());
        let mut best_len = 0usize;
        let mut best_pos = 0usize;
        if let Some(cands) = table.get(&key) {
            let start = cands.len().saturating_sub(MAX_CHAIN);
            for &prev_u32 in cands[start..].iter().rev() {
                let prev = prev_u32 as usize;
                if i - prev < MIN_DIST {
                    continue;
                }
                let mut ml = MIN_MATCH;
                while i + ml < n && data[prev + ml] == data[i + ml] {
                    ml += 1;
                }
                if ml > best_len {
                    best_len = ml;
                    best_pos = prev;
                }
            }
        }
        table.entry(key).or_default().push(i as u32);

        if best_len >= MIN_MATCH {
            let lit_len = i - lit_start;
            push_varint(&mut ops, lit_len);
            lits.extend_from_slice(&data[lit_start..i]);
            push_varint(&mut ops, i - best_pos);
            push_varint(&mut ops, best_len);
            let skip_end = (i + best_len).min(n.saturating_sub(MIN_MATCH));
            for k in (i + 1..skip_end).step_by(4) {
                let sk = u64::from_le_bytes(data[k..k + 8].try_into().unwrap());
                table.entry(sk).or_default().push(k as u32);
            }
            i += best_len;
            lit_start = i;
        } else {
            i += 1;
        }
    }

    let tail = n - lit_start;
    push_varint(&mut ops, tail);
    lits.extend_from_slice(&data[lit_start..]);
    push_varint(&mut ops, 0);

    let mut out = Vec::with_capacity(4 + ops.len() + lits.len());
    out.extend_from_slice(&(ops.len() as u32).to_le_bytes());
    out.extend_from_slice(&ops);
    out.extend_from_slice(&lits);
    out
}

/// Packs `GLYPH_UNICODE`, `DINGBATS_UNICODE`, and `STANDARD_WIDTHS` from `src/standard_fonts.rs`
/// into a single raw-deflate blob in `OUT_DIR` so WebAssembly builds avoid carrying ~140 KiB of
/// uncompressed fat-pointer static tables while keeping the native `standard_fonts` constants intact.
fn pack_standard_tables(manifest_dir: &std::path::Path, out_dir: &std::path::Path) {
    let src_path = manifest_dir.join("src").join("standard_fonts.rs");
    println!("cargo:rerun-if-changed={}", src_path.display());
    let src = fs::read_to_string(&src_path).expect("read src/standard_fonts.rs");

    enum Section {
        None,
        Widths,
        Glyphs,
        Dingbats,
    }
    let mut section = Section::None;
    let mut widths: Vec<(u8, String, u16)> = Vec::with_capacity(3_000);
    let mut glyphs: Vec<(String, u32)> = Vec::with_capacity(4_400);
    let mut dingbats: Vec<(String, u32)> = Vec::with_capacity(220);

    for raw_line in src.lines() {
        let line = raw_line.trim();
        if line.starts_with("pub const STANDARD_WIDTHS:") {
            section = Section::Widths;
            continue;
        } else if line.starts_with("pub const GLYPH_UNICODE:") {
            section = Section::Glyphs;
            continue;
        } else if line.starts_with("pub const DINGBATS_UNICODE:") {
            section = Section::Dingbats;
            continue;
        } else if line == "];" {
            section = Section::None;
            continue;
        }
        match section {
            Section::None => {}
            Section::Widths => {
                let inner = line
                    .strip_prefix('(')
                    .and_then(|s| s.strip_suffix("),"))
                    .expect("STANDARD_WIDTHS tuple");
                let (font_s, rest) = inner.split_once(", \"").expect("width font");
                let (name, width_s) = rest.split_once("\", ").expect("width name");
                assert!(!name.contains('\\'), "unexpected escape in {name}");
                widths.push((
                    font_s.parse().expect("font index"),
                    name.to_owned(),
                    width_s.parse().expect("width value"),
                ));
            }
            Section::Glyphs | Section::Dingbats => {
                let inner = line
                    .strip_prefix("(\"")
                    .and_then(|s| s.strip_suffix("),"))
                    .expect("glyph tuple");
                let (name, val_s) = inner.split_once("\", ").expect("glyph pair");
                assert!(!name.contains('\\'), "unexpected escape in {name}");
                let pair = (name.to_owned(), val_s.parse().expect("unicode value"));
                if matches!(section, Section::Glyphs) {
                    glyphs.push(pair);
                } else {
                    dingbats.push(pair);
                }
            }
        }
    }
    assert!(!glyphs.is_empty() && !dingbats.is_empty() && !widths.is_empty());

    let mut raw = Vec::with_capacity(96_000);
    // Store sorted names contiguously (length-prefixed) before their numeric payloads so LZ77
    // matches shared prefixes across adjacent sorted glyph names (`Abreve`, `Abreveacute`, ...).
    let write_glyph_list = |buf: &mut Vec<u8>, list: &[(String, u32)]| {
        buf.extend_from_slice(&(list.len() as u32).to_le_bytes());
        for (name, _) in list {
            let len = u8::try_from(name.len()).expect("glyph name fits in u8");
            buf.push(len);
            buf.extend_from_slice(name.as_bytes());
        }
        for (_, cp) in list {
            buf.extend_from_slice(&cp.to_le_bytes());
        }
    };
    write_glyph_list(&mut raw, &glyphs);
    write_glyph_list(&mut raw, &dingbats);
    raw.extend_from_slice(&(widths.len() as u32).to_le_bytes());
    for (font, _, _) in &widths {
        raw.push(*font);
    }
    for (_, name, _) in &widths {
        let len = u8::try_from(name.len()).expect("width glyph name fits in u8");
        raw.push(len);
        raw.extend_from_slice(name.as_bytes());
    }
    for (_, _, width) in &widths {
        raw.extend_from_slice(&width.to_le_bytes());
    }

    let mut encoder = flate2::write::DeflateEncoder::new(Vec::new(), flate2::Compression::best());
    encoder.write_all(&raw).expect("compress standard tables");
    let compressed = encoder
        .finish()
        .expect("finish standard tables compression");
    fs::write(out_dir.join("standard_tables.deflate"), compressed)
        .expect("write standard_tables.deflate");
}
