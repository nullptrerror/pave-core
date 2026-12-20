// Copyright 2026 Matias Miranda Noriega (NullPtrError)
// SPDX-License-Identifier: MPL-2.0

//! ISO 32000-1 Annex D simple-font code-to-Unicode lookup tables derived from
//! `standard_fonts` (Adobe Glyph List / ITC Zapf Dingbats / Annex D glyph names)
//! and `lopdf::encodings` (MacExpertEncoding).

use crate::standard_fonts::{
    DINGBATS_UNICODE, GLYPH_UNICODE, MAC_ROMAN_ENCODING, STANDARD_ENCODING, SYMBOL_SET_ENCODING,
    WIN_ANSI_ENCODING, ZAPF_DINGBATS_ENCODING,
};
use std::sync::OnceLock;

fn leak_char(cp: u32) -> Option<&'static str> {
    let ch = char::from_u32(cp)?;
    Some(Box::leak(ch.to_string().into_boxed_str()))
}

fn glyph_to_unicode(name: &str, dingbats: bool) -> Option<&'static str> {
    if name.is_empty() {
        return None;
    }
    if dingbats {
        if let Ok(i) = DINGBATS_UNICODE.binary_search_by(|(g, _)| (*g).cmp(name)) {
            return leak_char(DINGBATS_UNICODE[i].1);
        }
    }
    GLYPH_UNICODE
        .binary_search_by(|(g, _)| (*g).cmp(name))
        .ok()
        .and_then(|i| leak_char(GLYPH_UNICODE[i].1))
}

fn build_from_names(names: &[&str; 256], dingbats: bool) -> [Option<&'static str>; 256] {
    let mut table = [None; 256];
    for (slot, &name) in table.iter_mut().zip(names.iter()) {
        *slot = glyph_to_unicode(name, dingbats);
    }
    table
}

fn build_mac_expert() -> [Option<&'static str>; 256] {
    let mut table = [None; 256];
    for (i, glyph) in lopdf::encodings::MAC_EXPERT_ENCODING.iter().enumerate() {
        if let Some(g) = glyph {
            table[i] = leak_char(g.utf16_code_unit() as u32);
        }
    }
    table
}

pub fn win_ansi() -> &'static [Option<&'static str>; 256] {
    static TABLE: OnceLock<[Option<&'static str>; 256]> = OnceLock::new();
    TABLE.get_or_init(|| {
        let mut t = build_from_names(&WIN_ANSI_ENCODING, false);
        // ISO 32000-1 Annex D.2: undefined Windows-1252 slots map to unencoded (.notdef).
        for unused in [0x7F, 0x81, 0x8D, 0x8F, 0x90, 0x9D] {
            t[unused] = None;
        }
        t[0xA0] = Some("\u{00A0}");
        t[0xAD] = Some("\u{00AD}");
        t
    })
}

pub fn mac_roman() -> &'static [Option<&'static str>; 256] {
    static TABLE: OnceLock<[Option<&'static str>; 256]> = OnceLock::new();
    TABLE.get_or_init(|| build_from_names(&MAC_ROMAN_ENCODING, false))
}

pub fn mac_expert() -> &'static [Option<&'static str>; 256] {
    static TABLE: OnceLock<[Option<&'static str>; 256]> = OnceLock::new();
    TABLE.get_or_init(build_mac_expert)
}

pub fn standard() -> &'static [Option<&'static str>; 256] {
    static TABLE: OnceLock<[Option<&'static str>; 256]> = OnceLock::new();
    TABLE.get_or_init(|| build_from_names(&STANDARD_ENCODING, false))
}

pub fn symbol() -> &'static [Option<&'static str>; 256] {
    static TABLE: OnceLock<[Option<&'static str>; 256]> = OnceLock::new();
    TABLE.get_or_init(|| build_from_names(&SYMBOL_SET_ENCODING, false))
}

pub fn zapf_dingbats() -> &'static [Option<&'static str>; 256] {
    static TABLE: OnceLock<[Option<&'static str>; 256]> = OnceLock::new();
    TABLE.get_or_init(|| build_from_names(&ZAPF_DINGBATS_ENCODING, true))
}

pub fn table_by_name(name: &str) -> Option<&'static [Option<&'static str>; 256]> {
    match name {
        "WinAnsiEncoding" => Some(win_ansi()),
        "MacRomanEncoding" => Some(mac_roman()),
        "MacExpertEncoding" => Some(mac_expert()),
        "StandardEncoding" => Some(standard()),
        "Symbol" => Some(symbol()),
        "ZapfDingbats" => Some(zapf_dingbats()),
        _ => None,
    }
}
