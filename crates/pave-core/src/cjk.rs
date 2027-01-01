// Copyright 2026 Matias Miranda Noriega (NullPtrError)
// SPDX-License-Identifier: MPL-2.0

//! The predefined CMaps of Adobe's CJK character collections (ISO 32000-1, 9.7.5.2, Table
//! 118): a character code's byte length (the codespace) and CID through a Type0 font's
//! predefined CMap (Identity-H/V: the code is the CID), and the CID's Unicode through the
//! collection's Adobe-<Ordering>-UCS2 CMap (9.10.2), which PDF/UA-1 (7.21.7) accepts for
//! text without a ToUnicode CMap.
//!
//! The CMaps are Adobe's CMap resources (BSD licence, cjk/LICENSE) in the binary form pdf.js
//! ships (cjk/*.bcmap, from pdfjs-dist 4.10.38). The reader below is a port of pdf.js's
//! BinaryCMapReader (Copyright Mozilla Foundation, Apache License 2.0). See cjk/README.md.
//!
//! The data is built in with the `cjk` feature only (650 KB; the browser mask build leaves it
//! out): without it no CMap is bundled, and `predefined` and `unicode` find none.
use crate::fasthash::FastMap;
use std::sync::{Arc, Mutex, OnceLock};

#[cfg(feature = "cjk")]
mod bcmap_bundle {
    include!(concat!(env!("OUT_DIR"), "/cjk_index.rs"));

    pub(super) fn get(name: &str) -> Option<&'static [u8]> {
        let (start, len) = bcmap_range(name)?;
        static UNPACKED: std::sync::OnceLock<Box<[u8]>> = std::sync::OnceLock::new();
        let all = UNPACKED.get_or_init(|| {
            let mut packed = Vec::with_capacity(BCMAP_RAW_LEN);
            let mut decoder = flate2::read::DeflateDecoder::new(BCMAP_DEFLATE);
            std::io::Read::read_to_end(&mut decoder, &mut packed)
                .expect("bundled CJK CMap data must decompress");
            let ops_len =
                u32::from_le_bytes(packed[0..4].try_into().expect("ops_len header")) as usize;
            let ops = &packed[4..4 + ops_len];
            let lits = &packed[4 + ops_len..];

            let mut out = Vec::with_capacity(BCMAP_RAW_LEN);
            let mut op_pos = 0usize;
            let mut lit_pos = 0usize;
            let read_varint = |buf: &[u8], pos: &mut usize| -> usize {
                let mut v = 0usize;
                let mut shift = 0u32;
                loop {
                    let b = buf[*pos];
                    *pos += 1;
                    v |= ((b & 0x7f) as usize) << shift;
                    if b & 0x80 == 0 {
                        return v;
                    }
                    shift += 7;
                }
            };

            loop {
                let lit_len = read_varint(ops, &mut op_pos);
                out.extend_from_slice(&lits[lit_pos..lit_pos + lit_len]);
                lit_pos += lit_len;
                let dist = read_varint(ops, &mut op_pos);
                if dist == 0 {
                    break;
                }
                let match_len = read_varint(ops, &mut op_pos);
                let src_start = out.len() - dist;
                for k in 0..match_len {
                    let byte = out[src_start + k];
                    out.push(byte);
                }
            }
            debug_assert_eq!(out.len(), BCMAP_RAW_LEN);
            out.into_boxed_slice()
        });
        Some(&all[start..start + len])
    }
}

macro_rules! bundled {
    ($($ordering:literal: [$($name:literal),*]),*) => {
        /// The bcmap of a bundled CMap.
        #[cfg(feature = "cjk")]
        fn data(name: &str) -> Option<&'static [u8]> {
            bcmap_bundle::get(name)
        }

        /// (Without the `cjk` feature: none.)
        #[cfg(not(feature = "cjk"))]
        fn data(_name: &str) -> Option<&'static [u8]> { None }

        /// The character collection (Adobe-<Ordering>) of a bundled predefined CMap:
        /// Table 118 groups them by collection.
        pub fn collection(cmap: &str) -> Option<&'static str> {
            match cmap {
                $($($name)|* => Some($ordering),)*
                _ => None,
            }
        }
    };
}

bundled! {
    "GB1": ["GB-EUC-H", "GB-EUC-V", "GBpc-EUC-H", "GBpc-EUC-V", "GBK-EUC-H", "GBK-EUC-V", "GBKp-EUC-H", "GBKp-EUC-V", "GBK2K-H", "GBK2K-V",
        "UniGB-UCS2-H", "UniGB-UCS2-V", "UniGB-UTF16-H", "UniGB-UTF16-V"],
    "CNS1": ["B5pc-H", "B5pc-V", "HKscs-B5-H", "HKscs-B5-V", "ETen-B5-H", "ETen-B5-V", "ETenms-B5-H", "ETenms-B5-V", "CNS-EUC-H", "CNS-EUC-V",
        "UniCNS-UCS2-H", "UniCNS-UCS2-V", "UniCNS-UTF16-H", "UniCNS-UTF16-V"],
    "Japan1": ["83pv-RKSJ-H", "90ms-RKSJ-H", "90ms-RKSJ-V", "90msp-RKSJ-H", "90msp-RKSJ-V", "90pv-RKSJ-H", "Add-RKSJ-H", "Add-RKSJ-V",
        "EUC-H", "EUC-V", "Ext-RKSJ-H", "Ext-RKSJ-V", "H", "V", "UniJIS-UCS2-H", "UniJIS-UCS2-V", "UniJIS-UCS2-HW-H", "UniJIS-UCS2-HW-V",
        "UniJIS-UTF16-H", "UniJIS-UTF16-V"],
    "Korea1": ["KSC-EUC-H", "KSC-EUC-V", "KSCms-UHC-H", "KSCms-UHC-V", "KSCms-UHC-HW-H", "KSCms-UHC-HW-V", "KSCpc-EUC-H",
        "UniKS-UCS2-H", "UniKS-UCS2-V", "UniKS-UTF16-H", "UniKS-UTF16-V"]
}

/// Returns the predefined `(Registry, Ordering, Supplement)` character collection
/// (`CIDSystemInfo`) defined by ISO 32000-1:2008, Section 9.7.5.2 (Tables 117 & 118)
/// for a Table 118 CJK CMap name. Returns `None` for `Identity-H`, `Identity-V`, and
/// non-Table-118 names.
pub fn predefined_cid_system_info(cmap: &str) -> Option<(&'static str, &'static str, i64)> {
    let ordering = collection(cmap)?;
    let supplement = match cmap {
        // Adobe-GB1 (ISO 32000-1 Table 117/118)
        "GB-EUC-H" | "GB-EUC-V" | "GBpc-EUC-H" | "GBpc-EUC-V" => 0,
        "GBK-EUC-H" | "GBK-EUC-V" | "GBKp-EUC-H" | "GBKp-EUC-V" => 2,
        "GBK2K-H" | "GBK2K-V" | "UniGB-UCS2-H" | "UniGB-UCS2-V" | "UniGB-UTF16-H"
        | "UniGB-UTF16-V" => 4,

        // Adobe-CNS1 (ISO 32000-1 Table 117/118)
        "B5pc-H" | "B5pc-V" | "ETen-B5-H" | "ETen-B5-V" | "ETenms-B5-H" | "ETenms-B5-V"
        | "CNS-EUC-H" | "CNS-EUC-V" => 0,
        "HKscs-B5-H" | "HKscs-B5-V" | "UniCNS-UCS2-H" | "UniCNS-UCS2-V" => 3,
        "UniCNS-UTF16-H" | "UniCNS-UTF16-V" => 4,

        // Adobe-Japan1 (ISO 32000-1 Table 117/118)
        "83pv-RKSJ-H" | "90pv-RKSJ-H" | "Add-RKSJ-H" | "Add-RKSJ-V" | "EUC-H" | "EUC-V" | "H"
        | "V" => 1,
        "90ms-RKSJ-H" | "90ms-RKSJ-V" | "90msp-RKSJ-H" | "90msp-RKSJ-V" | "Ext-RKSJ-H"
        | "Ext-RKSJ-V" => 2,
        "UniJIS-UCS2-H" | "UniJIS-UCS2-V" | "UniJIS-UCS2-HW-H" | "UniJIS-UCS2-HW-V" => 4,
        "UniJIS-UTF16-H" | "UniJIS-UTF16-V" => 5,

        // Adobe-Korea1 (ISO 32000-1 Table 117/118)
        "KSC-EUC-H" | "KSC-EUC-V" | "KSCpc-EUC-H" => 0,
        "KSCms-UHC-H" | "KSCms-UHC-V" | "KSCms-UHC-HW-H" | "KSCms-UHC-HW-V" | "UniKS-UCS2-H"
        | "UniKS-UCS2-V" | "UniKS-UTF16-H" | "UniKS-UTF16-V" => 1,

        _ => return None,
    };
    Some(("Adobe", ordering, supplement))
}

/// The character collection a CIDFont's /CIDSystemInfo names, when it is one of Adobe's four
/// CJK collections.
pub fn adobe_collection(registry: &[u8], ordering: &[u8]) -> Option<&'static str> {
    if registry != b"Adobe" {
        return None;
    }
    ["GB1", "CNS1", "Japan1", "Korea1"]
        .into_iter()
        .find(|o| o.as_bytes() == ordering)
}

/// A CMap as pdf.js reads it: codes are compared as integers, whatever their byte length.
#[derive(Debug, Default)]
pub struct CMap {
    /// (byte length, low, high) codespace ranges (the used CMap's when it has none).
    pub codespace: Vec<(usize, u32, u32)>,
    /// code -> CID (cidchar, cidrange).
    cids: FastMap<u32, u32>,
    /// code -> UTF-16BE bytes (bfchar, bfrange: the UCS2 CMaps).
    strings: FastMap<u32, Vec<u8>>,
}

impl CMap {
    pub fn cid(&self, code: u32) -> Option<u32> {
        self.cids.get(&code).copied()
    }
}

/// A bundled predefined CMap, its used CMap merged in (as pdf.js's extendCMap: the CMap's own
/// mappings win; its codespace is the used CMap's when it has none). Read once, then shared.
pub fn predefined(name: &str) -> Option<Arc<CMap>> {
    static CACHE: OnceLock<Mutex<FastMap<String, Arc<CMap>>>> = OnceLock::new();
    let cache = CACHE.get_or_init(Default::default);
    if let Some(cmap) = cache.lock().ok()?.get(name) {
        return Some(cmap.clone());
    }
    let (mut cmap, used) = read(data(name)?)?;
    if let Some(used) = used {
        // (Bundled CMaps use only bundled ones, one level deep at most twice: ETenms-B5-V.)
        let base = predefined(&used)?;
        if cmap.codespace.is_empty() {
            cmap.codespace = base.codespace.clone();
        }
        for (code, cid) in &base.cids {
            cmap.cids.entry(*code).or_insert(*cid);
        }
        for (code, s) in &base.strings {
            cmap.strings.entry(*code).or_insert_with(|| s.clone());
        }
    }
    let cmap = Arc::new(cmap);
    cache.lock().ok()?.insert(name.to_string(), cmap.clone());
    Some(cmap)
}

/// The Unicode text of `cid` in Adobe's `ordering` collection (through Adobe-<Ordering>-UCS2):
/// none for CID 0 (.notdef), a CID the CMap does not map, or one it maps to U+FFFD.
pub fn unicode(ordering: &str, cid: u32) -> Option<String> {
    if cid == 0 {
        return None;
    }
    let cmap = predefined(&format!("Adobe-{ordering}-UCS2"))?;
    let bytes = cmap.strings.get(&cid)?;
    let units: Vec<u16> = bytes
        .chunks(2)
        .map(|p| u16::from_be_bytes([p[0], *p.get(1).unwrap_or(&0)]))
        .collect();
    let text: String = char::decode_utf16(units)
        .map(|c| c.unwrap_or('\u{FFFD}'))
        .collect();
    (!text.is_empty() && !text.contains('\u{FFFD}')).then_some(text)
}

/// pdf.js's BinaryCMapStream.
struct Stream<'a> {
    data: &'a [u8],
    pos: usize,
}

const MAX_NUM_SIZE: usize = 16;

impl Stream<'_> {
    fn byte(&mut self) -> Option<u8> {
        let b = *self.data.get(self.pos)?;
        self.pos += 1;
        Some(b)
    }

    fn number(&mut self) -> Option<u32> {
        let mut n = 0u32;
        loop {
            let b = self.byte()?;
            n = (n << 7) | (b & 0x7f) as u32;
            if b & 0x80 == 0 {
                return Some(n);
            }
        }
    }

    fn signed(&mut self) -> Option<i64> {
        let n = self.number()?;
        Some(if n & 1 == 1 {
            !((n >> 1) as i64)
        } else {
            (n >> 1) as i64
        })
    }

    fn hex(&mut self, num: &mut [u8; MAX_NUM_SIZE], size: usize) -> Option<()> {
        num[..=size].copy_from_slice(self.data.get(self.pos..self.pos + size + 1)?);
        self.pos += size + 1;
        Some(())
    }

    /// A number in 7-bit groups, most significant first, into `num[..=size]` (big-endian).
    fn hex_number(&mut self, num: &mut [u8; MAX_NUM_SIZE], size: usize) -> Option<()> {
        let mut stack = Vec::new();
        loop {
            let b = self.byte()?;
            stack.push(b & 0x7f);
            if b & 0x80 == 0 {
                break;
            }
        }
        let (mut buffer, mut bits) = (0u32, 0i32);
        for i in (0..=size).rev() {
            while bits < 8 {
                buffer |= (stack.pop().unwrap_or(0) as u32) << bits;
                bits += 7;
            }
            num[i] = buffer as u8;
            buffer >>= 8;
            bits -= 8;
        }
        Some(())
    }

    fn hex_signed(&mut self, num: &mut [u8; MAX_NUM_SIZE], size: usize) -> Option<()> {
        self.hex_number(num, size)?;
        let sign = if num[size] & 1 == 1 { 255 } else { 0 };
        let mut c = 0u32;
        for v in num.iter_mut().take(size + 1) {
            c = ((c & 1) << 8) | *v as u32;
            *v = ((c >> 1) as u8) ^ sign;
        }
        Some(())
    }

    fn string(&mut self) -> Option<String> {
        let len = self.number()?;
        (0..len)
            .map(|_| self.number().and_then(char::from_u32))
            .collect()
    }
}

fn hex_to_int(a: &[u8; MAX_NUM_SIZE], size: usize) -> u32 {
    a[..=size].iter().fold(0u32, |n, b| (n << 8) | *b as u32)
}

fn add_hex(a: &mut [u8; MAX_NUM_SIZE], b: &[u8; MAX_NUM_SIZE], size: usize) {
    let mut c = 0u32;
    for i in (0..=size).rev() {
        c += a[i] as u32 + b[i] as u32;
        a[i] = c as u8;
        c >>= 8;
    }
}

fn inc_hex(a: &mut [u8; MAX_NUM_SIZE], size: usize) {
    let mut c = 1u32;
    for i in (0..=size).rev() {
        if c == 0 {
            break;
        }
        c += a[i] as u32;
        a[i] = c as u8;
        c >>= 8;
    }
}

/// The next destination string of a bfrange: the last byte incremented (with carry).
fn next_string(s: &mut [u8]) {
    for b in s.iter_mut().rev() {
        let (v, carry) = b.overflowing_add(1);
        *b = v;
        if !carry {
            break;
        }
    }
}

/// pdf.js's BinaryCMapReader.process: the CMap and the name of the CMap it uses.
fn read(data: &[u8]) -> Option<(CMap, Option<String>)> {
    let mut s = Stream { data, pos: 0 };
    let mut cmap = CMap::default();
    let _header = s.byte()?;
    let mut used = None;
    let (mut start, mut end, mut char, mut char_code, mut tmp) = (
        [0u8; MAX_NUM_SIZE],
        [0u8; MAX_NUM_SIZE],
        [0u8; MAX_NUM_SIZE],
        [0u8; MAX_NUM_SIZE],
        [0u8; MAX_NUM_SIZE],
    );
    while let Some(b) = s.byte() {
        let kind = b >> 5;
        if kind == 7 {
            match b & 0x1f {
                0 => {
                    s.string()?;
                }
                1 => used = Some(s.string()?),
                _ => {}
            }
            continue;
        }
        let sequence = b & 0x10 != 0;
        let size = (b & 15) as usize;
        if size + 1 > MAX_NUM_SIZE {
            return None;
        }
        const UCS2: usize = 1;
        let count = s.number()?;
        match kind {
            // codespacerange
            0 => {
                s.hex(&mut start, size)?;
                s.hex_number(&mut end, size)?;
                add_hex(&mut end, &start, size);
                cmap.codespace
                    .push((size + 1, hex_to_int(&start, size), hex_to_int(&end, size)));
                for _ in 1..count {
                    inc_hex(&mut end, size);
                    s.hex_number(&mut start, size)?;
                    add_hex(&mut start, &end, size);
                    s.hex_number(&mut end, size)?;
                    add_hex(&mut end, &start, size);
                    cmap.codespace.push((
                        size + 1,
                        hex_to_int(&start, size),
                        hex_to_int(&end, size),
                    ));
                }
            }
            // notdefrange (not used, as in pdf.js)
            1 => {
                s.hex(&mut start, size)?;
                s.hex_number(&mut end, size)?;
                add_hex(&mut end, &start, size);
                s.number()?;
                for _ in 1..count {
                    inc_hex(&mut end, size);
                    s.hex_number(&mut start, size)?;
                    add_hex(&mut start, &end, size);
                    s.hex_number(&mut end, size)?;
                    add_hex(&mut end, &start, size);
                    s.number()?;
                }
            }
            // cidchar
            2 => {
                s.hex(&mut char, size)?;
                let mut code = s.number()? as i64;
                cmap.cids.insert(hex_to_int(&char, size), code as u32);
                for _ in 1..count {
                    inc_hex(&mut char, size);
                    if !sequence {
                        s.hex_number(&mut tmp, size)?;
                        add_hex(&mut char, &tmp, size);
                    }
                    code = s.signed()? + code + 1;
                    cmap.cids.insert(hex_to_int(&char, size), code as u32);
                }
            }
            // cidrange
            3 => {
                s.hex(&mut start, size)?;
                s.hex_number(&mut end, size)?;
                add_hex(&mut end, &start, size);
                let code = s.number()?;
                map_cid_range(
                    &mut cmap,
                    hex_to_int(&start, size),
                    hex_to_int(&end, size),
                    code,
                );
                for _ in 1..count {
                    inc_hex(&mut end, size);
                    if !sequence {
                        s.hex_number(&mut start, size)?;
                        add_hex(&mut start, &end, size);
                    } else {
                        start = end;
                    }
                    s.hex_number(&mut end, size)?;
                    add_hex(&mut end, &start, size);
                    let code = s.number()?;
                    map_cid_range(
                        &mut cmap,
                        hex_to_int(&start, size),
                        hex_to_int(&end, size),
                        code,
                    );
                }
            }
            // bfchar
            4 => {
                s.hex(&mut char, UCS2)?;
                s.hex(&mut char_code, size)?;
                cmap.strings
                    .insert(hex_to_int(&char, UCS2), char_code[..=size].to_vec());
                for _ in 1..count {
                    inc_hex(&mut char, UCS2);
                    if !sequence {
                        s.hex_number(&mut tmp, UCS2)?;
                        add_hex(&mut char, &tmp, UCS2);
                    }
                    inc_hex(&mut char_code, size);
                    s.hex_signed(&mut tmp, size)?;
                    add_hex(&mut char_code, &tmp, size);
                    cmap.strings
                        .insert(hex_to_int(&char, UCS2), char_code[..=size].to_vec());
                }
            }
            // bfrange
            5 => {
                s.hex(&mut start, UCS2)?;
                s.hex_number(&mut end, UCS2)?;
                add_hex(&mut end, &start, UCS2);
                s.hex(&mut char_code, size)?;
                map_bf_range(
                    &mut cmap,
                    hex_to_int(&start, UCS2),
                    hex_to_int(&end, UCS2),
                    &char_code[..=size],
                );
                for _ in 1..count {
                    inc_hex(&mut end, UCS2);
                    if !sequence {
                        s.hex_number(&mut start, UCS2)?;
                        add_hex(&mut start, &end, UCS2);
                    } else {
                        start = end;
                    }
                    s.hex_number(&mut end, UCS2)?;
                    add_hex(&mut end, &start, UCS2);
                    s.hex(&mut char_code, size)?;
                    map_bf_range(
                        &mut cmap,
                        hex_to_int(&start, UCS2),
                        hex_to_int(&end, UCS2),
                        &char_code[..=size],
                    );
                }
            }
            _ => return None,
        }
    }
    Some((cmap, used))
}

fn map_cid_range(cmap: &mut CMap, low: u32, high: u32, cid: u32) {
    for (k, code) in (low..=high).enumerate() {
        cmap.cids.insert(code, cid + k as u32);
    }
}

fn map_bf_range(cmap: &mut CMap, low: u32, high: u32, first: &[u8]) {
    let mut s = first.to_vec();
    for code in low..=high {
        cmap.strings.insert(code, s.clone());
        next_string(&mut s);
    }
}

#[cfg(all(test, feature = "cjk"))]
mod tests {
    use super::*;

    /// Codes split by the CMap's codespace (as `text::Decoder` does), mapped to Unicode.
    fn decode(name: &str, bytes: &[u8]) -> String {
        let cmap = predefined(name).unwrap();
        let ordering = collection(name).unwrap();
        let mut out = String::new();
        let mut i = 0;
        while i < bytes.len() {
            let length = (1..=4)
                .find(|&l| {
                    l <= bytes.len() - i && {
                        let code = bytes[i..i + l]
                            .iter()
                            .fold(0u32, |a, b| (a << 8) | *b as u32);
                        cmap.codespace
                            .iter()
                            .any(|&(n, lo, hi)| n == l && (lo..=hi).contains(&code))
                    }
                })
                .unwrap();
            let code = bytes[i..i + length]
                .iter()
                .fold(0u32, |a, b| (a << 8) | *b as u32);
            out.push_str(
                &cmap
                    .cid(code)
                    .and_then(|cid| unicode(ordering, cid))
                    .unwrap_or_else(|| "?".into()),
            );
            i += length;
        }
        out
    }

    #[test]
    fn every_bundled_cmap_reads() {
        for name in [
            "GB-EUC-V",
            "GBK2K-V",
            "ETenms-B5-V",
            "HKscs-B5-V",
            "90ms-RKSJ-V",
            "UniJIS-UCS2-HW-V",
            "V",
            "KSCms-UHC-HW-V",
            "UniKS-UTF16-V",
            "UniCNS-UTF16-V",
            "UniGB-UTF16-V",
        ] {
            let cmap = predefined(name).unwrap_or_else(|| panic!("{name}"));
            assert!(
                !cmap.codespace.is_empty() && !cmap.cids.is_empty(),
                "{name}"
            );
        }
        for ordering in ["GB1", "CNS1", "Japan1", "Korea1"] {
            assert!(
                predefined(&format!("Adobe-{ordering}-UCS2"))
                    .is_some_and(|c| c.strings.len() > 10_000),
                "{ordering}"
            );
        }
    }

    #[cfg(feature = "cjk")]
    #[test]
    fn packed_bcmap_bundle_matches_source_files_exactly() {
        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src/cjk");
        let mut count = 0usize;
        for entry in std::fs::read_dir(&dir).expect("read src/cjk") {
            let path = entry.expect("dir entry").path();
            if path.extension().and_then(|e| e.to_str()) != Some("bcmap") {
                continue;
            }
            let name = path.file_stem().and_then(|s| s.to_str()).expect("stem");
            let expected = std::fs::read(&path).expect("read source bcmap");
            let actual = data(name).unwrap_or_else(|| panic!("missing packed bcmap {name}"));
            assert_eq!(actual, expected.as_slice(), "mismatch for {name}");
            count += 1;
        }
        assert_eq!(count, 63);
    }

    #[test]
    fn predefined_cid_system_info_covers_table118_cjk_cmaps() {
        assert_eq!(
            predefined_cid_system_info("UniJIS-UCS2-H"),
            Some(("Adobe", "Japan1", 4))
        );
        assert_eq!(
            predefined_cid_system_info("GBK-EUC-H"),
            Some(("Adobe", "GB1", 2))
        );
        assert_eq!(
            predefined_cid_system_info("ETen-B5-H"),
            Some(("Adobe", "CNS1", 0))
        );
        assert_eq!(
            predefined_cid_system_info("KSCms-UHC-H"),
            Some(("Adobe", "Korea1", 1))
        );
        assert_eq!(predefined_cid_system_info("Identity-H"), None);
        assert_eq!(predefined_cid_system_info("Identity-V"), None);
        assert_eq!(predefined_cid_system_info("Custom-CMap-H"), None);
    }

    #[test]
    fn codes_map_to_unicode_through_the_collection() {
        // Shift-JIS "A日本", EUC-JP "日本", GBK "中文", Big Five "中文", UHC "한국", UCS-2 "日本",
        // UTF-16 with a surrogate pair (U+20B9F, in Adobe-Japan1).
        assert_eq!(decode("90ms-RKSJ-H", b"\x41\x93\xfa\x96\x7b"), "A日本");
        assert_eq!(decode("90ms-RKSJ-V", b"\x93\xfa\x96\x7b"), "日本");
        assert_eq!(decode("EUC-H", b"\xc6\xfc\xcb\xdc"), "日本");
        assert_eq!(decode("GBK-EUC-H", b"\xd6\xd0\xce\xc4"), "中文");
        assert_eq!(decode("ETen-B5-H", b"\xa4\xa4\xa4\xe5"), "中文");
        assert_eq!(decode("KSCms-UHC-H", b"\xc7\xd1\xb1\xb9"), "한국");
        assert_eq!(decode("UniJIS-UCS2-H", b"\x65\xe5\x67\x2c"), "日本");
        assert_eq!(decode("UniJIS-UTF16-H", b"\xd8\x42\xdf\x9f"), "\u{20B9F}");
        // A code no range maps is CID 0: no Unicode.
        assert_eq!(decode("90ms-RKSJ-H", b"\x85\x40"), "?");
        assert_eq!(unicode("Japan1", 0), None);
    }
}
