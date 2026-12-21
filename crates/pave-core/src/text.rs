// Copyright 2026 Matias Miranda Noriega (NullPtrError)
// SPDX-License-Identifier: MPL-2.0

//! Unicode text of painted strings: the font's ToUnicode CMap, else (simple fonts)
//! its encoding (base encoding + Differences) through the Adobe Glyph List, or
//! (composite fonts) predefined Adobe CJK collections (ISO 32000-1, 9.10.2).
//! Character codes are split by the Encoding CMap's codespace ranges (composite
//! fonts) or byte by byte (simple fonts).

use crate::hooks::{CustomCMap, DefaultHooks, ScanHooks};
use crate::pdf_utils::*;
use crate::standard_fonts::{DINGBATS_UNICODE, GLYPH_UNICODE};
use lopdf::{Dictionary, Document, Object, ObjectId};
use std::collections::HashMap;
use std::sync::Arc;

static DEFAULT_HOOKS: DefaultHooks = DefaultHooks;

#[derive(Clone, Copy)]
#[repr(u8)]
enum InlineLen {
    L0 = 0,
    L1 = 1,
    L2 = 2,
    L3 = 3,
    L4 = 4,
    L5 = 5,
    L6 = 6,
    L7 = 7,
    L8 = 8,
    L9 = 9,
    L10 = 10,
    L11 = 11,
    L12 = 12,
    L13 = 13,
    L14 = 14,
}

impl InlineLen {
    #[inline]
    fn from_len(n: usize) -> Option<Self> {
        match n {
            0 => Some(Self::L0),
            1 => Some(Self::L1),
            2 => Some(Self::L2),
            3 => Some(Self::L3),
            4 => Some(Self::L4),
            5 => Some(Self::L5),
            6 => Some(Self::L6),
            7 => Some(Self::L7),
            8 => Some(Self::L8),
            9 => Some(Self::L9),
            10 => Some(Self::L10),
            11 => Some(Self::L11),
            12 => Some(Self::L12),
            13 => Some(Self::L13),
            14 => Some(Self::L14),
            _ => None,
        }
    }
}

/// Compact Unicode text for a decoded glyph: stores up to 14 UTF-8 bytes inline with zero
/// heap allocation and zero atomic refcount traffic on clone or drop, falling back to a thin
/// `Arc<Box<str>>` for longer multi-character ligatures so `Option<GlyphText>` stays 16 bytes.
#[derive(Clone)]
pub struct GlyphText(GlyphTextRepr);

#[derive(Clone)]
enum GlyphTextRepr {
    Inline { buf: [u8; 14], len: InlineLen },
    Shared(Arc<Box<str>>),
}

const _: () = {
    assert!(std::mem::size_of::<Option<GlyphText>>() == 16);
    assert!(std::mem::size_of::<Glyph>() == 24);
};

impl GlyphText {
    #[inline]
    pub fn as_str(&self) -> &str {
        match &self.0 {
            GlyphTextRepr::Inline { buf, len } => {
                std::str::from_utf8(&buf[..*len as usize]).unwrap_or("")
            }
            GlyphTextRepr::Shared(s) => s,
        }
    }
}

impl std::ops::Deref for GlyphText {
    type Target = str;

    #[inline]
    fn deref(&self) -> &str {
        self.as_str()
    }
}

impl AsRef<str> for GlyphText {
    #[inline]
    fn as_ref(&self) -> &str {
        self.as_str()
    }
}

impl From<&str> for GlyphText {
    #[inline]
    fn from(s: &str) -> Self {
        if let Some(len) = InlineLen::from_len(s.len()) {
            let mut buf = [0u8; 14];
            buf[..s.len()].copy_from_slice(s.as_bytes());
            GlyphText(GlyphTextRepr::Inline { buf, len })
        } else {
            GlyphText(GlyphTextRepr::Shared(Arc::new(s.into())))
        }
    }
}

impl From<String> for GlyphText {
    #[inline]
    fn from(s: String) -> Self {
        if let Some(len) = InlineLen::from_len(s.len()) {
            let mut buf = [0u8; 14];
            buf[..s.len()].copy_from_slice(s.as_bytes());
            GlyphText(GlyphTextRepr::Inline { buf, len })
        } else {
            GlyphText(GlyphTextRepr::Shared(Arc::new(s.into_boxed_str())))
        }
    }
}

impl std::fmt::Debug for GlyphText {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        self.as_str().fmt(f)
    }
}

impl std::fmt::Display for GlyphText {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        self.as_str().fmt(f)
    }
}

impl PartialEq for GlyphText {
    #[inline]
    fn eq(&self, other: &Self) -> bool {
        self.as_str() == other.as_str()
    }
}

impl Eq for GlyphText {}

impl PartialEq<str> for GlyphText {
    #[inline]
    fn eq(&self, other: &str) -> bool {
        self.as_str() == other
    }
}

impl PartialEq<&str> for GlyphText {
    #[inline]
    fn eq(&self, other: &&str) -> bool {
        self.as_str() == *other
    }
}

/// One character code of a string and its Unicode text, if it can be determined.
#[derive(Debug, Clone)]
pub struct Glyph {
    pub code: u32,
    pub text: Option<GlyphText>,
    /// True when an unmapped code behaves like NUL (omitted from concatenated text) rather
    /// than U+FFFD: a Type0 font with a `/ToUnicode` stream, or a simple font with neither
    /// `/Differences` nor an encoding table covering the code.
    pub nul: bool,
}

#[derive(Clone, Default)]
pub struct Decoder {
    composite: bool,
    /// True when `composite` and `codespace` is the standard single 2-byte `[0x0000..=0xFFFF]` range.
    two_byte_full: bool,
    /// `(byte length, low, high)` codespace ranges of a composite font's Encoding CMap.
    codespace: Vec<(usize, u32, u32)>,
    /// Shared by decoders whose ToUnicode CMaps read identically (see `ToUnicodeMaps`).
    to_unicode: Option<Arc<crate::fasthash::FastMap<u32, GlyphText>>>,
    /// Simple fonts: Unicode per code from the encoding.
    encoding: Vec<Option<GlyphText>>,
    /// Whether `/ToUnicode` is a CMap stream.
    to_unicode_stream: bool,
    /// Simple fonts: codes neither named by `/Differences` nor covered by an encoding table.
    unencoded: Vec<bool>,
    /// Optional custom predefined CMap splitter supplied by `ScanHooks::custom_cmap`.
    custom_cmap: Option<&'static dyn CustomCMap>,
    /// Composite fonts without `/ToUnicode` over one of Adobe's CJK collections (ISO 32000-1,
    /// 9.10.2; see `crate::cjk`): optional predefined CMap (`None` = Identity-H/V) and collection.
    collection: Option<(Option<Arc<crate::cjk::CMap>>, &'static str)>,
}

impl std::fmt::Debug for Decoder {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Decoder")
            .field("composite", &self.composite)
            .field("codespace", &self.codespace)
            .field("to_unicode_stream", &self.to_unicode_stream)
            .field("has_custom_cmap", &self.custom_cmap.is_some())
            .finish()
    }
}

/// ToUnicode maps cached by stream bytes (and the Identity map) so fonts sharing identical
/// ToUnicode CMap streams parse once.
#[derive(Default)]
pub struct ToUnicodeMaps {
    by_bytes: HashMap<Vec<u8>, Arc<crate::fasthash::FastMap<u32, GlyphText>>>,
    identity: Option<Arc<crate::fasthash::FastMap<u32, GlyphText>>>,
}

impl ToUnicodeMaps {
    fn shared(map: HashMap<u32, String>) -> Arc<crate::fasthash::FastMap<u32, GlyphText>> {
        Arc::new(
            map.into_iter()
                .map(|(code, text)| (code, GlyphText::from(text)))
                .collect(),
        )
    }

    fn cmap(&mut self, bytes: Vec<u8>) -> Arc<crate::fasthash::FastMap<u32, GlyphText>> {
        if let Some(map) = self.by_bytes.get(&bytes) {
            return map.clone();
        }
        let map = Self::shared(parse_cmap(&bytes).1);
        self.by_bytes.insert(bytes, map.clone());
        map
    }

    fn identity(&mut self) -> Arc<crate::fasthash::FastMap<u32, GlyphText>> {
        self.identity
            .get_or_insert_with(|| Self::shared(identity_map()))
            .clone()
    }
}

impl Decoder {
    pub fn new(doc: &Document, font: &Dictionary) -> Self {
        Self::with_maps_and_hooks(doc, font, &mut ToUnicodeMaps::default(), &DEFAULT_HOOKS)
    }

    /// `new`, sharing ToUnicode maps through `maps`.
    pub fn with_maps(doc: &Document, font: &Dictionary, maps: &mut ToUnicodeMaps) -> Self {
        Self::with_maps_and_hooks(doc, font, maps, &DEFAULT_HOOKS)
    }

    /// Builds a decoder sharing ToUnicode maps through `maps` and applying `hooks`.
    pub fn with_maps_and_hooks(
        doc: &Document,
        font: &Dictionary,
        maps: &mut ToUnicodeMaps,
        hooks: &dyn ScanHooks,
    ) -> Self {
        let subtype = get_dict_entry(doc, font, b"Subtype")
            .and_then(get_name_string)
            .unwrap_or_default();
        let composite = subtype == "Type0";
        let to_unicode = match get_dict_entry(doc, font, b"ToUnicode") {
            Some(Object::Stream(stream)) => crate::pdf_utils::decompress_stream(
                stream,
                crate::pdf_utils::MAX_AUX_DECOMPRESSED_BYTES,
            )
            .map(|bytes| maps.cmap(bytes)),
            Some(Object::Name(name)) if name.starts_with(b"Identity") => Some(maps.identity()),
            _ => None,
        };
        let disable_cjk = hooks.rule_policy().disable_cjk_collection_fallback;
        let custom_cmap = match get_dict_entry(doc, font, b"Encoding") {
            Some(Object::Name(name)) if composite => std::str::from_utf8(name)
                .ok()
                .and_then(|n| hooks.custom_cmap(n)),
            _ => None,
        };
        let predefined = match get_dict_entry(doc, font, b"Encoding") {
            Some(Object::Name(name)) if composite && custom_cmap.is_none() && !disable_cjk => {
                std::str::from_utf8(name)
                    .ok()
                    .and_then(crate::cjk::predefined)
            }
            _ => None,
        };
        let codespace = if composite {
            match get_dict_entry(doc, font, b"Encoding") {
                Some(Object::Stream(stream)) => crate::pdf_utils::decompress_stream(
                    stream,
                    crate::pdf_utils::MAX_AUX_DECOMPRESSED_BYTES,
                )
                .map(|bytes| parse_cmap(&bytes).0)
                .filter(|c| !c.is_empty())
                .unwrap_or_else(two_byte),
                _ => predefined
                    .as_ref()
                    .map(|c| c.codespace.clone())
                    .filter(|c| !c.is_empty())
                    .unwrap_or_else(two_byte),
            }
        } else {
            Vec::new()
        };
        let (encoding, unencoded) = if composite {
            (Vec::new(), Vec::new())
        } else {
            simple_encoding(doc, font, &subtype, hooks)
        };
        let encoding = encoding
            .into_iter()
            .map(|text| text.map(GlyphText::from))
            .collect();
        let to_unicode_stream = matches!(
            get_dict_entry(doc, font, b"ToUnicode"),
            Some(Object::Stream(_))
        );
        let collection = if composite && to_unicode.is_none() && !disable_cjk {
            cjk_collection(doc, font, predefined)
        } else {
            None
        };
        let two_byte_full = composite && codespace.as_slice() == [(2, 0, 0xFFFF)];
        Self {
            composite,
            two_byte_full,
            codespace,
            to_unicode,
            encoding,
            to_unicode_stream,
            unencoded,
            custom_cmap,
            collection,
        }
    }

    pub fn has_to_unicode(&self) -> bool {
        self.to_unicode.is_some()
    }

    pub fn has_to_unicode_stream(&self) -> bool {
        self.to_unicode_stream
    }

    pub fn decode(&self, bytes: &[u8]) -> Vec<Glyph> {
        let mut glyphs = Vec::with_capacity(bytes.len());
        self.decode_into(bytes, &mut glyphs);
        glyphs
    }

    /// Decodes `bytes` and appends resulting glyphs into `glyphs`.
    pub fn decode_into(&self, bytes: &[u8], glyphs: &mut Vec<Glyph>) {
        if self.custom_cmap.is_none() {
            glyphs.reserve(if self.two_byte_full {
                bytes.len() / 2
            } else {
                bytes.len()
            });
        }
        let mut i = 0;
        let custom_codes = self.custom_cmap.map(|cmap| cmap.split_codes(bytes));
        let mut custom_codes = custom_codes.iter().flatten();
        while i < bytes.len() {
            let (code, length) = match self.custom_cmap {
                Some(_) => match custom_codes.next() {
                    Some(&c) => c,
                    None => break,
                },
                None if !self.composite => (bytes[i] as u32, 1),
                None if self.two_byte_full => {
                    if bytes.len() - i < 2 {
                        break;
                    }
                    (((bytes[i] as u32) << 8) | bytes[i + 1] as u32, 2)
                }
                None => {
                    let (length, matched_codespace) = match_codespace(&self.codespace, &bytes[i..]);
                    // ISO 32000-1, 9.7.6.2: trailing bytes shorter than the matched/partial
                    // composite codespace range cannot form a valid character code.
                    if bytes.len() - i < length {
                        break;
                    }
                    let code = bytes[i..i + length]
                        .iter()
                        .fold(0u32, |acc, b| (acc << 8) | *b as u32);
                    i += length;
                    let mapped = if matched_codespace {
                        self.to_unicode
                            .as_ref()
                            .and_then(|map| map.get(&code).cloned())
                            .or_else(|| {
                                let (cmap, ordering) = self.collection.as_ref()?;
                                crate::cjk::unicode(
                                    ordering,
                                    cmap.as_ref().map_or(Some(code), |c| c.cid(code))?,
                                )
                                .map(GlyphText::from)
                            })
                    } else {
                        None
                    };
                    let nul = mapped.is_none() && self.to_unicode_stream;
                    glyphs.push(Glyph {
                        code,
                        text: mapped,
                        nul,
                    });
                    continue;
                }
            };
            i += length;
            let mapped = self
                .to_unicode
                .as_ref()
                .and_then(|map| map.get(&code).cloned())
                .or_else(|| {
                    let (cmap, ordering) = self.collection.as_ref()?;
                    crate::cjk::unicode(
                        ordering,
                        cmap.as_ref().map_or(Some(code), |c| c.cid(code))?,
                    )
                    .map(GlyphText::from)
                });
            let nul = mapped.is_none()
                && if self.composite {
                    self.to_unicode_stream
                } else {
                    self.unencoded.get(code as usize).copied().unwrap_or(true)
                };
            let text = mapped.or_else(|| {
                if self.composite {
                    None
                } else {
                    self.encoding.get(code as usize).cloned().flatten()
                }
            });
            glyphs.push(Glyph { code, text, nul });
        }
    }

    /// Decoded string; codes without Unicode are dropped.
    pub fn text(&self, bytes: &[u8]) -> String {
        self.decode(bytes)
            .iter()
            .filter_map(|g| g.text.as_deref())
            .collect()
    }
}

/// Matches the leading bytes of a composite text string against a CMap's codespace ranges
/// per ISO 32000-1, 9.7.6.2: each byte of a candidate code must lie within the corresponding
/// byte bounds of a codespace range (rectangular bounds). When no range matches completely,
/// applies the longest-prefix partial-match fallback and returns `(fallback_len, false)`.
pub(crate) fn match_codespace(codespace: &[(usize, u32, u32)], bytes: &[u8]) -> (usize, bool) {
    #[inline]
    fn prefix_in_range(range_len: usize, lo: u32, hi: u32, bytes: &[u8], prefix: usize) -> bool {
        for (k, &b) in bytes.iter().take(prefix).enumerate() {
            let shift = (range_len - 1 - k) * 8;
            let l = ((lo >> shift) & 0xFF) as u8;
            let h = ((hi >> shift) & 0xFF) as u8;
            if b < l || b > h {
                return false;
            }
        }
        true
    }

    let max_len = 4.min(bytes.len());
    for length in 1..=max_len {
        if codespace
            .iter()
            .any(|&(l, lo, hi)| l == length && prefix_in_range(l, lo, hi, bytes, length))
        {
            return (length, true);
        }
    }

    let mut best_prefix = 0usize;
    let mut best_len = usize::MAX;
    for &(l, lo, hi) in codespace {
        let mut matched = 0usize;
        let check = l.min(bytes.len());
        while matched < check {
            let shift = (l - 1 - matched) * 8;
            let b = bytes[matched];
            let lo_b = ((lo >> shift) & 0xFF) as u8;
            let hi_b = ((hi >> shift) & 0xFF) as u8;
            if b < lo_b || b > hi_b {
                break;
            }
            matched += 1;
        }
        if matched > best_prefix || (matched == best_prefix && l < best_len) {
            best_prefix = matched;
            best_len = l;
        }
    }
    let fallback = if best_len == usize::MAX { 2 } else { best_len };
    (fallback, false)
}

fn two_byte() -> Vec<(usize, u32, u32)> {
    vec![(2, 0, 0xFFFF)]
}

/// The CJK collection a composite font without a ToUnicode CMap maps its text through (ISO
/// 32000-1, 9.10.2): a predefined CMap of Table 118 (other than Identity-H/V) maps codes to
/// CIDs of its own collection; with Identity-H/V the codes are CIDs of the descendant CIDFont's
/// collection, when that is Adobe-GB1, -CNS1, -Japan1, or -Korea1.
fn cjk_collection(
    doc: &Document,
    font: &Dictionary,
    predefined: Option<Arc<crate::cjk::CMap>>,
) -> Option<(Option<Arc<crate::cjk::CMap>>, &'static str)> {
    let Some(Object::Name(encoding)) = get_dict_entry(doc, font, b"Encoding") else {
        return None;
    };
    let encoding = std::str::from_utf8(encoding).ok()?;
    if let Some(cmap) = predefined {
        return Some((Some(cmap), crate::cjk::collection(encoding)?));
    }
    if !matches!(encoding, "Identity-H" | "Identity-V") {
        return None;
    }
    let descendant = match get_dict_entry(doc, font, b"DescendantFonts") {
        Some(Object::Array(fonts)) => fonts.first().and_then(|f| get_dict(doc, f)),
        _ => None,
    }?;
    let info = get_dict_entry(doc, descendant, b"CIDSystemInfo").and_then(|i| get_dict(doc, i))?;
    let string = |key: &[u8]| match get_dict_entry(doc, info, key) {
        Some(Object::String(bytes, _)) => Some(bytes),
        _ => None,
    };
    Some((
        None,
        crate::cjk::adobe_collection(string(b"Registry")?, string(b"Ordering")?)?,
    ))
}

fn identity_map() -> HashMap<u32, String> {
    (0u32..=0xFFFF)
        .filter_map(|c| char::from_u32(c).map(|ch| (c, ch.to_string())))
        .collect()
}

/// Returns `true` when `name` is listed verbatim in the Adobe Glyph List (ISO 14289-1, 7.21.6).
/// Excludes `.notdef`, which is stored in `GLYPH_UNICODE` only as a placeholder mapping to `0`.
pub fn is_adobe_glyph_list_name(name: &str) -> bool {
    name != ".notdef"
        && GLYPH_UNICODE
            .binary_search_by(|(g, _)| (*g).cmp(name))
            .is_ok()
}

/// Unicode for a glyph name: the Adobe Glyph List, `uniXXXX`, and `uXXXX[XX]` forms.
pub fn glyph_unicode(name: &str) -> Option<String> {
    let name = name
        .split('.')
        .next()
        .filter(|n| !n.is_empty())
        .unwrap_or(name);
    if let Ok(i) = GLYPH_UNICODE.binary_search_by(|(g, _)| (*g).cmp(name)) {
        return char::from_u32(GLYPH_UNICODE[i].1).map(String::from);
    }
    if let Some(hex) = name.strip_prefix("uni") {
        if hex.len() >= 4 && hex.len() % 4 == 0 {
            let units: Option<Vec<u16>> = (0..hex.len())
                .step_by(4)
                .map(|i| u16::from_str_radix(&hex[i..i + 4], 16).ok())
                .collect();
            return units.map(|u| {
                char::decode_utf16(u)
                    .map(|c| c.unwrap_or('\u{FFFD}'))
                    .collect()
            });
        }
    }
    if let Some(hex) = name.strip_prefix('u') {
        if (4..=6).contains(&hex.len()) {
            return u32::from_str_radix(hex, 16)
                .ok()
                .and_then(char::from_u32)
                .map(String::from);
        }
    }
    None
}

/// Unicode of a glyph name per the Adobe Glyph List Specification ("Mapping glyph names to
/// Unicode"): prefix before the first `.`, split on `_`, each component resolved via ITC Zapf
/// Dingbats (for Dingbats fonts), Adobe Glyph List, `uniXXXX...`, or `uXXXX[XX]` outside surrogates.
pub fn agl_unicode(name: &str, dingbats: bool) -> Option<String> {
    let name = name.split('.').next().unwrap_or("");
    let hex = |h: &str| -> Option<u32> {
        (!h.is_empty()
            && h.bytes()
                .all(|b| b.is_ascii_digit() || (b'A'..=b'F').contains(&b)))
        .then(|| u32::from_str_radix(h, 16).ok())
        .flatten()
    };
    let scalar = |v: u32| -> Option<char> {
        (!(0xD800..=0xDFFF).contains(&v))
            .then(|| char::from_u32(v))
            .flatten()
    };
    let component = |c: &str| -> Option<String> {
        let table = |t: &[(&str, u32)]| {
            t.binary_search_by(|(g, _)| (*g).cmp(c))
                .ok()
                .and_then(|i| char::from_u32(t[i].1))
                .map(String::from)
        };
        if dingbats {
            if let Some(u) = table(&DINGBATS_UNICODE) {
                return Some(u);
            }
        }
        if let Some(u) = table(&GLYPH_UNICODE) {
            return Some(u);
        }
        if let Some(h) = c
            .strip_prefix("uni")
            .filter(|h| !h.is_empty() && h.len() % 4 == 0)
        {
            return (0..h.len())
                .step_by(4)
                .map(|i| h.get(i..i + 4).and_then(hex).and_then(scalar))
                .collect();
        }
        c.strip_prefix('u')
            .filter(|h| (4..=6).contains(&h.len()))
            .and_then(hex)
            .and_then(scalar)
            .map(String::from)
    };
    let text: String = name
        .split('_')
        .filter(|c| !c.is_empty())
        .filter_map(component)
        .collect();
    (!text.is_empty()).then_some(text)
}

/// Builds the 256-entry Unicode table and unencoded flags for a simple font without `/ToUnicode`:
/// `/Differences` names resolved via `hooks.decode_glyph_name` or `agl_unicode`, falling back
/// to the named encoding (or `/BaseEncoding`) via `hooks.simple_encoding_table` or ISO 32000-1
/// Annex D (`crate::encodings`), and defaulting to built-in encodings for standard Type 1 fonts.
fn simple_encoding(
    doc: &Document,
    font: &Dictionary,
    subtype: &str,
    hooks: &dyn ScanHooks,
) -> (Vec<Option<String>>, Vec<bool>) {
    let base_font = get_dict_entry(doc, font, b"BaseFont")
        .and_then(get_name_string)
        .unwrap_or_default();
    let pick_named = |name: &str| -> Option<&'static [Option<&'static str>; 256]> {
        if let Some(t) = hooks.simple_encoding_table(name) {
            return Some(t);
        }
        match name {
            "WinAnsiEncoding" | "MacRomanEncoding" | "MacExpertEncoding" | "StandardEncoding" => {
                crate::encodings::table_by_name(name)
            }
            _ => None,
        }
    };
    let pick_builtin = |name: &str| -> Option<&'static [Option<&'static str>; 256]> {
        hooks
            .simple_encoding_table(name)
            .or_else(|| crate::encodings::table_by_name(name))
    };
    let (base, differences) = match get_dict_entry(doc, font, b"Encoding") {
        Some(Object::Name(name)) => (pick_named(&String::from_utf8_lossy(name)), None),
        Some(Object::Dictionary(d)) => (
            get_dict_entry(doc, d, b"BaseEncoding")
                .and_then(get_name_string)
                .and_then(|n| pick_named(&n)),
            get_dict_entry(doc, d, b"Differences"),
        ),
        _ => (None, None),
    };
    let default: Option<&[Option<&str>; 256]> = if matches!(subtype, "Type1" | "MMType1") {
        match base_font.as_str() {
            "ZapfDingbats" => pick_builtin("ZapfDingbats"),
            "Symbol" => pick_builtin("Symbol"),
            "Courier"
            | "Courier-Bold"
            | "Courier-Oblique"
            | "Courier-BoldOblique"
            | "Helvetica"
            | "Helvetica-Bold"
            | "Helvetica-Oblique"
            | "Helvetica-BoldOblique"
            | "Times-Roman"
            | "Times-Bold"
            | "Times-Italic"
            | "Times-BoldItalic" => pick_builtin("StandardEncoding"),
            _ => None,
        }
    } else {
        None
    };
    let table = base.or(default);
    let dingbats = base_font.contains("Dingbats");
    let mut unicode: Vec<Option<String>> = (0..256)
        .map(|c| table.and_then(|t| t[c]).map(String::from))
        .collect();
    let mut unencoded = vec![table.is_none(); 256];
    if let Some(Object::Array(items)) = differences {
        let mut code = 0usize;
        for item in items {
            match item {
                Object::Integer(n) => code = (*n).max(0) as usize,
                Object::Name(n) => {
                    if code < 256 {
                        let name = String::from_utf8_lossy(n);
                        unicode[code] = hooks
                            .decode_glyph_name(&name, dingbats)
                            .unwrap_or_else(|| agl_unicode(&name, dingbats));
                        unencoded[code] = false;
                    }
                    code += 1;
                }
                _ => {}
            }
        }
    }
    (unicode, unencoded)
}

/// Parsed CMap codespace ranges and code-to-Unicode mappings.
pub type CMapTables = (Vec<(usize, u32, u32)>, HashMap<u32, String>);

/// Codespace ranges and `bfchar`/`bfrange` mappings of a CMap.
pub fn parse_cmap(bytes: &[u8]) -> CMapTables {
    let tokens = tokenize(bytes);
    let mut codespace = Vec::new();
    let mut map = HashMap::new();
    let mut i = 0;
    while i < tokens.len() {
        match &tokens[i] {
            Token::Word(w) if w == "begincodespacerange" => {
                i += 1;
                while i + 1 < tokens.len() {
                    match (&tokens[i], &tokens[i + 1]) {
                        (Token::Hex(lo), Token::Hex(hi)) => {
                            codespace.push((lo.len().max(1), number(lo), number(hi)));
                            i += 2;
                        }
                        _ => break,
                    }
                }
            }
            Token::Word(w) if w == "beginbfchar" => {
                i += 1;
                while i + 1 < tokens.len() {
                    match (&tokens[i], &tokens[i + 1]) {
                        (Token::Hex(src), Token::Hex(dst)) => {
                            map.insert(number(src), utf16(dst));
                            i += 2;
                        }
                        (Token::Hex(src), Token::Word(name)) => {
                            if let Some(t) = glyph_unicode(name.trim_start_matches('/')) {
                                map.insert(number(src), t);
                            }
                            i += 2;
                        }
                        _ => break,
                    }
                }
            }
            Token::Word(w) if w == "beginbfrange" => {
                i += 1;
                while i + 2 < tokens.len() {
                    let (Token::Hex(lo), Token::Hex(hi)) = (&tokens[i], &tokens[i + 1]) else {
                        break;
                    };
                    let (lo, hi) = (number(lo), number(hi));
                    match &tokens[i + 2] {
                        Token::Hex(dst) => {
                            let mut units: Vec<u16> = dst
                                .chunks(2)
                                .map(|c| {
                                    if c.len() == 2 {
                                        u16::from_be_bytes([c[0], c[1]])
                                    } else {
                                        c[0] as u16
                                    }
                                })
                                .collect();
                            for code in lo..=hi.min(lo.saturating_add(0xFFFF)) {
                                map.insert(code, String::from_utf16_lossy(&units));
                                if let Some(last) = units.last_mut() {
                                    *last = last.wrapping_add(1);
                                }
                            }
                            i += 3;
                        }
                        Token::Open => {
                            i += 3;
                            let mut code = lo;
                            while i < tokens.len() && !matches!(tokens[i], Token::Close) {
                                if let Token::Hex(dst) = &tokens[i] {
                                    if code <= hi {
                                        map.insert(code, utf16(dst));
                                    }
                                    code += 1;
                                }
                                i += 1;
                            }
                            i += 1;
                        }
                        _ => break,
                    }
                }
            }
            Token::Word(w) if w == "usecmap" => {
                if codespace.is_empty() {
                    if let Some(Token::Word(prev)) = i.checked_sub(1).and_then(|j| tokens.get(j)) {
                        let base_name = prev.trim_start_matches('/');
                        if matches!(base_name, "Identity-H" | "Identity-V") {
                            codespace.push((2, 0, 0xFFFF));
                        } else if let Some(base) = crate::cjk::predefined(base_name) {
                            codespace.extend_from_slice(&base.codespace);
                        }
                    }
                }
                i += 1;
            }
            _ => i += 1,
        }
    }
    (codespace, map)
}

#[derive(Debug)]
enum Token {
    Hex(Vec<u8>),
    Word(String),
    Open,
    Close,
}

fn number(bytes: &[u8]) -> u32 {
    bytes
        .iter()
        .take(4)
        .fold(0u32, |acc, b| (acc << 8) | *b as u32)
}

fn utf16(bytes: &[u8]) -> String {
    if bytes.len() == 1 {
        return char::from(bytes[0]).to_string();
    }
    let units: Vec<u16> = bytes
        .chunks(2)
        .map(|c| {
            if c.len() == 2 {
                u16::from_be_bytes([c[0], c[1]])
            } else {
                c[0] as u16
            }
        })
        .collect();
    String::from_utf16_lossy(&units)
}

fn tokenize(bytes: &[u8]) -> Vec<Token> {
    let mut tokens = Vec::new();
    let mut i = 0;
    while i < bytes.len() {
        let c = bytes[i];
        match c {
            b'%' => {
                while i < bytes.len() && bytes[i] != b'\n' && bytes[i] != b'\r' {
                    i += 1
                }
            }
            b'<' if bytes.get(i + 1) == Some(&b'<') => i += 2,
            b'>' if bytes.get(i + 1) == Some(&b'>') => i += 2,
            b'<' => {
                let end = bytes[i + 1..]
                    .iter()
                    .position(|&b| b == b'>')
                    .map(|p| i + 1 + p)
                    .unwrap_or(bytes.len());
                let digits: Vec<u8> = bytes[i + 1..end]
                    .iter()
                    .filter(|b| b.is_ascii_hexdigit())
                    .copied()
                    .collect();
                let hex = digits
                    .chunks(2)
                    .map(|pair| {
                        let s = std::str::from_utf8(pair).unwrap_or("0");
                        let v = u8::from_str_radix(s, 16).unwrap_or(0);
                        if pair.len() == 1 {
                            v << 4
                        } else {
                            v
                        }
                    })
                    .collect();
                tokens.push(Token::Hex(hex));
                i = end + 1;
            }
            b'[' => {
                tokens.push(Token::Open);
                i += 1;
            }
            b']' => {
                tokens.push(Token::Close);
                i += 1;
            }
            b'(' => {
                let mut depth = 0;
                while i < bytes.len() {
                    match bytes[i] {
                        b'\\' => i += 1,
                        b'(' => depth += 1,
                        b')' => {
                            depth -= 1;
                            if depth == 0 {
                                i += 1;
                                break;
                            }
                        }
                        _ => {}
                    }
                    i += 1;
                }
            }
            _ if c.is_ascii_whitespace() => i += 1,
            _ => {
                let start = i;
                i += 1;
                while i < bytes.len()
                    && !bytes[i].is_ascii_whitespace()
                    && !b"<>[]()%".contains(&bytes[i])
                    && bytes[i] != b'/'
                {
                    i += 1;
                }
                tokens.push(Token::Word(
                    String::from_utf8_lossy(&bytes[start..i]).into_owned(),
                ));
            }
        }
    }
    tokens
}

/// Decoders cached per font object, built on first use.
#[derive(Default)]
pub struct Decoders {
    cache: HashMap<String, Option<Decoder>>,
    maps: ToUnicodeMaps,
}

impl Decoders {
    /// Decoder for a font given as `"num:gen"` using default hooks.
    pub fn get(&mut self, doc: &Document, font_object: Option<&str>) -> Option<&Decoder> {
        self.get_with_hooks(doc, font_object, &DEFAULT_HOOKS)
    }

    /// Decoder for a font given as `"num:gen"` using `hooks`.
    pub fn get_with_hooks(
        &mut self,
        doc: &Document,
        font_object: Option<&str>,
        hooks: &dyn ScanHooks,
    ) -> Option<&Decoder> {
        let key = font_object?;
        if !self.cache.contains_key(key) {
            let decoder = (|| {
                let (n, g) = key.split_once(':')?;
                let id: ObjectId = (n.parse().ok()?, g.parse().ok()?);
                let font = doc.get_object(id).ok().and_then(|o| get_dict(doc, o))?;
                Some(Decoder::with_maps_and_hooks(
                    doc,
                    font,
                    &mut self.maps,
                    hooks,
                ))
            })();
            self.cache.insert(key.to_string(), decoder);
        }
        self.cache.get(key)?.as_ref()
    }

    /// Decoder for a direct font dictionary in `/Resources /Font`, cached under `key`.
    pub fn get_direct(
        &mut self,
        doc: &Document,
        key: String,
        font: &Dictionary,
    ) -> Option<&Decoder> {
        self.get_direct_with_hooks(doc, key, font, &DEFAULT_HOOKS)
    }

    /// Decoder for a direct font dictionary using `hooks`.
    pub fn get_direct_with_hooks(
        &mut self,
        doc: &Document,
        key: String,
        font: &Dictionary,
        hooks: &dyn ScanHooks,
    ) -> Option<&Decoder> {
        self.cache
            .entry(key)
            .or_insert_with(|| {
                Some(Decoder::with_maps_and_hooks(
                    doc,
                    font,
                    &mut self.maps,
                    hooks,
                ))
            })
            .as_ref()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_bfchar_and_bfrange_without_whitespace() {
        let cmap = b"1 begincodespacerange <0000><FFFF> endcodespacerange\n2 beginbfchar <0003><0020> <0011><0041> endbfchar\n1 beginbfrange <0044><0046><0061> <0050><0051>[<0078><00660069>] endbfrange";
        let (codespace, map) = parse_cmap(cmap);
        assert_eq!(codespace, vec![(2, 0, 0xFFFF)]);
        assert_eq!(map[&3], " ");
        assert_eq!(map[&0x11], "A");
        assert_eq!(map[&0x46], "c");
        assert_eq!(map[&0x51], "fi");
    }

    #[test]
    fn glyph_names() {
        assert_eq!(glyph_unicode("space").as_deref(), Some(" "));
        assert_eq!(glyph_unicode("uni0041").as_deref(), Some("A"));
        assert_eq!(glyph_unicode("bullet").as_deref(), Some("\u{2022}"));
        assert_eq!(glyph_unicode("g123"), None);
    }

    #[test]
    fn default_simple_font_encodings() {
        let doc = Document::with_version("1.7");
        let font = |subtype: &str, base: &str, encoding: Option<Object>| {
            let mut d = Dictionary::new();
            d.set("Subtype", Object::Name(subtype.into()));
            d.set("BaseFont", Object::Name(base.into()));
            if let Some(e) = encoding {
                d.set("Encoding", e);
            }
            Decoder::new(&doc, &d)
        };
        let g = font("Type1", "Garamond-Book", None).decode(b"A")[0].clone();
        assert!(g.text.is_none() && g.nul);
        let g = font("TrueType", "Arial", None).decode(b"A")[0].clone();
        assert!(g.text.is_none() && g.nul);
        assert_eq!(
            font("Type1", "Times-Roman", None).decode(b"A")[0]
                .text
                .as_deref(),
            Some("A")
        );
        assert_eq!(
            font(
                "TrueType",
                "Arial",
                Some(Object::Name(b"WinAnsiEncoding".to_vec()))
            )
            .decode(b"A")[0]
                .text
                .as_deref(),
            Some("A")
        );
        let mut e = Dictionary::new();
        e.set(
            "Differences",
            Object::Array(vec![
                Object::Integer(65),
                Object::Name(b"B".to_vec()),
                Object::Name(b"g99".to_vec()),
            ]),
        );
        let d = font("Type1", "Garamond-Book", Some(Object::Dictionary(e))).decode(b"ABC");
        assert_eq!(d[0].text.as_deref(), Some("B"));
        assert!(
            d[1].text.is_none() && !d[1].nul,
            "an unknown glyph name stands for U+FFFD"
        );
        assert!(d[2].text.is_none() && d[2].nul);
        let g = font(
            "TrueType",
            "Arial",
            Some(Object::Name(b"WinAnsiEncoding".to_vec())),
        )
        .decode(&[0x7F])[0]
            .clone();
        assert!(g.text.is_none() && !g.nul);
    }

    #[test]
    fn adobe_glyph_list_names() {
        assert_eq!(agl_unicode("u0041", false).as_deref(), Some("A"));
        assert_eq!(agl_unicode("u1F600", false).as_deref(), Some("\u{1F600}"));
        assert_eq!(agl_unicode("uni00410042", false).as_deref(), Some("AB"));
        assert_eq!(agl_unicode("uniD800", false), None, "a surrogate");
        assert_eq!(agl_unicode("uni00e9", false), None, "lower-case hex digits");
        assert_eq!(agl_unicode("f_i", false).as_deref(), Some("fi"));
        assert_eq!(
            agl_unicode("Lcommaaccent_uni20AC0308_u1040C.alternate", false).as_deref(),
            Some("\u{13B}\u{20AC}\u{308}\u{1040C}")
        );
        assert_eq!(agl_unicode("A.sc", false).as_deref(), Some("A"));
        assert_eq!(agl_unicode(".notdef", false), None);
        assert_eq!(agl_unicode("g123", false), None);
        assert_eq!(
            agl_unicode("a204", false),
            None,
            "Zapf Dingbats names only in a Dingbats font"
        );
        assert_eq!(agl_unicode("a204", true).as_deref(), Some("\u{2752}"));
    }

    #[test]
    fn codespace_matching_is_per_byte_rectangular_with_partial_match() {
        // ISO 32000-1, 9.7.6.2: rectangular per-byte Shift-JIS codespace ranges.
        let sjis = vec![(1, 0x00, 0x7F), (2, 0x8140, 0x9FFC)];
        assert_eq!(match_codespace(&sjis, &[0x41, 0x42]), (1, true));
        assert_eq!(match_codespace(&sjis, &[0x81, 0x40]), (2, true));
        assert_eq!(match_codespace(&sjis, &[0x82, 0x9F]), (2, true));
        // 0x8220 lies numerically between 0x8140 and 0x9FFC, but byte 1 (0x20) is outside
        // 0x40..=0xFC: must not match and must partial-match the 2-byte range starting at 0x82.
        assert_eq!(match_codespace(&sjis, &[0x82, 0x20, 0x41]), (2, false));
        // Byte 0 (0xFF) matches no prefix -> shortest codespace length (1), unmatched.
        assert_eq!(match_codespace(&sjis, &[0xFF, 0x41]), (1, false));

        // UTF-8 style 1..4-byte codespace ranges (e.g. UniJIS-UTF8-H).
        let utf8 = vec![
            (1, 0x00, 0x7F),
            (2, 0xC080, 0xDFBF),
            (3, 0xE08080, 0xEFBFBF),
            (4, 0xF0808080, 0xF7BFBFBF),
        ];
        assert_eq!(match_codespace(&utf8, &[0xE3, 0x81, 0x82]), (3, true));
        // 0xE0E0E0 fails byte 1 (0xE0 not in 0x80..=0xBF), partial-matches 3-byte range.
        assert_eq!(
            match_codespace(&utf8, &[0xE0, 0xE0, 0xE0, 0x63, 0x6D]),
            (3, false)
        );
        // usecmap inherits Identity-V 2-byte codespace when none is declared.
        let (inherited, _) = parse_cmap(b"/Identity-V usecmap");
        assert_eq!(inherited, vec![(2, 0, 0xFFFF)]);
    }

    #[test]
    fn literal_string_end_of_line_is_line_feed() {
        // ISO 32000-1 7.3.4.2: an unescaped CR or CR LF reads as one LF.
        let content = lopdf::content::Content::decode(b"[(\r)] TJ (a\r\nb) Tj").unwrap();
        let bytes = |o: &Object| match o {
            Object::String(b, _) => b.clone(),
            Object::Array(a) => match &a[0] {
                Object::String(b, _) => b.clone(),
                _ => vec![],
            },
            _ => vec![],
        };
        assert_eq!(bytes(&content.operations[0].operands[0]), b"\n");
        assert_eq!(bytes(&content.operations[1].operands[0]), b"a\nb");
    }
}
