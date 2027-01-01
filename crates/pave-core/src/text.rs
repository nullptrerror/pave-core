// Copyright 2026 Matias Miranda Noriega (NullPtrError)
// SPDX-License-Identifier: MPL-2.0

//! Unicode text of painted strings: the font's ToUnicode CMap, else (simple fonts)
//! its encoding (base encoding + Differences) through the Adobe Glyph List, or
//! (composite fonts) predefined Adobe CJK collections (ISO 32000-1, 9.10.2).
//! Character codes are split by the Encoding CMap's codespace ranges (composite
//! fonts) or byte by byte (simple fonts).

use crate::cmap::{CMap, CMaps, CodespaceRange};
use crate::fasthash::FastMap;
use crate::pdf_utils::*;
use crate::standard_fonts::ZAPF_DINGBATS_ENCODING;
use crate::standard_tables::{lookup_dingbat_unicode, lookup_glyph_unicode};
use lopdf::{Dictionary, Document, Object, ObjectId};
use std::sync::Arc;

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

/// Pre-validated single-byte ASCII slices so `GlyphText::as_str()` avoids calling
/// `std::str::from_utf8` on the 95%+ of decoded glyphs that are single ASCII characters.
static ASCII_STRS: [&str; 128] = [
    "\x00", "\x01", "\x02", "\x03", "\x04", "\x05", "\x06", "\x07", "\x08", "\x09", "\x0a", "\x0b",
    "\x0c", "\x0d", "\x0e", "\x0f", "\x10", "\x11", "\x12", "\x13", "\x14", "\x15", "\x16", "\x17",
    "\x18", "\x19", "\x1a", "\x1b", "\x1c", "\x1d", "\x1e", "\x1f", " ", "!", "\"", "#", "$", "%",
    "&", "'", "(", ")", "*", "+", ",", "-", ".", "/", "0", "1", "2", "3", "4", "5", "6", "7", "8",
    "9", ":", ";", "<", "=", ">", "?", "@", "A", "B", "C", "D", "E", "F", "G", "H", "I", "J", "K",
    "L", "M", "N", "O", "P", "Q", "R", "S", "T", "U", "V", "W", "X", "Y", "Z", "[", "\\", "]", "^",
    "_", "`", "a", "b", "c", "d", "e", "f", "g", "h", "i", "j", "k", "l", "m", "n", "o", "p", "q",
    "r", "s", "t", "u", "v", "w", "x", "y", "z", "{", "|", "}", "~", "\x7f",
];

impl GlyphText {
    #[inline]
    pub fn as_bytes(&self) -> &[u8] {
        match &self.0 {
            GlyphTextRepr::Inline { buf, len } => &buf[..*len as usize],
            GlyphTextRepr::Shared(s) => s.as_bytes(),
        }
    }

    #[inline]
    pub fn as_str(&self) -> &str {
        match &self.0 {
            GlyphTextRepr::Inline { buf, len } => {
                let n = *len as usize;
                if n == 1 && buf[0] < 0x80 {
                    ASCII_STRS[buf[0] as usize]
                } else if n == 0 {
                    ""
                } else {
                    std::str::from_utf8(&buf[..n]).unwrap_or("")
                }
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
    /// Whether only the list for Zapf Dingbats has the name that `text` comes from.
    pub is_dingbat: bool,
}

impl Glyph {
    /// Whether it is white space. A glyph without Unicode text shows something.
    #[inline]
    pub fn is_blank(&self) -> bool {
        if self.nul {
            return true;
        }
        let Some(text) = &self.text else {
            return false;
        };
        let bytes = text.as_bytes();
        if bytes.len() == 1 && bytes[0] < 0x80 {
            return bytes[0] == b' ' || bytes[0] == 0 || (9..=13).contains(&bytes[0]);
        }
        text.as_str()
            .chars()
            .all(|c| c == '\0' || c.is_whitespace())
    }
}

#[derive(Clone, Default)]
pub struct Decoder {
    composite: bool,
    /// True when `composite` and every pair of bytes is a code.
    two_byte_full: bool,
    /// A composite font's Encoding CMap, which splits strings into codes.
    encoding_cmap: Option<Arc<CMap>>,
    to_unicode: Option<Arc<CMap>>,
    /// Simple fonts: Unicode per code from the encoding.
    encoding: Vec<Option<GlyphText>>,
    /// Whether `/ToUnicode` is a CMap stream.
    to_unicode_stream: bool,
    /// Simple fonts: codes neither named by `/Differences` nor covered by an encoding table.
    unencoded: Vec<bool>,
    /// Simple fonts for dingbats: codes whose names only the list for Zapf Dingbats has.
    dingbats: Vec<bool>,
    /// Composite fonts without `/ToUnicode` over one of Adobe's CJK collections (ISO 32000-1,
    /// 9.10.2; see `crate::cjk`): optional predefined CMap (`None` = Identity-H/V) and collection.
    collection: Option<(Option<Arc<crate::cjk::CMap>>, &'static str)>,
}

impl std::fmt::Debug for Decoder {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Decoder")
            .field("composite", &self.composite)
            .field("codespace", &self.codespace())
            .field("to_unicode_stream", &self.to_unicode_stream)
            .finish()
    }
}

impl Decoder {
    pub fn new(doc: &Document, font: &Dictionary) -> Self {
        Self::sharing(doc, font, &CMaps::default())
    }

    /// Builds a decoder that shares CMaps through `cmaps`.
    pub fn sharing(doc: &Document, font: &Dictionary, cmaps: &CMaps) -> Self {
        let subtype = get_dict_entry(doc, font, b"Subtype")
            .and_then(get_name_string)
            .unwrap_or_default();
        let composite = subtype == "Type0";
        let to_unicode = cmaps.to_unicode(doc, font);
        let predefined = match get_dict_entry(doc, font, b"Encoding") {
            Some(Object::Name(name)) if composite => std::str::from_utf8(name)
                .ok()
                .and_then(crate::cjk::predefined),
            _ => None,
        };
        let encoding_cmap = composite.then(|| {
            cmaps.embedded(doc, font, b"Encoding").unwrap_or_else(|| {
                Arc::new(match &predefined {
                    Some(cmap) if !cmap.codespace.is_empty() => CMap::predefined(cmap.clone()),
                    _ => CMap::identity(),
                })
            })
        });
        let (encoding, unencoded, dingbats) = if composite {
            Default::default()
        } else {
            simple_encoding(doc, font, &subtype)
        };
        let encoding = encoding
            .into_iter()
            .map(|text| text.map(GlyphText::from))
            .collect();
        let to_unicode_stream = matches!(
            get_dict_entry(doc, font, b"ToUnicode"),
            Some(Object::Stream(_))
        );
        let collection = if composite && to_unicode.is_none() {
            cjk_collection(doc, font, predefined)
        } else {
            None
        };
        let two_byte_full = encoding_cmap.as_ref().is_some_and(|c| c.is_two_byte());
        Self {
            composite,
            two_byte_full,
            encoding_cmap,
            to_unicode,
            encoding,
            to_unicode_stream,
            unencoded,
            dingbats,
            collection,
        }
    }

    fn codespace(&self) -> &[CodespaceRange] {
        self.encoding_cmap.as_ref().map_or(&[], |c| &c.codespace)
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
        if !self.composite && self.to_unicode.is_none() {
            glyphs.reserve(bytes.len());
            if self.dingbats.is_empty() {
                for &b in bytes {
                    let idx = b as usize;
                    let text = self.encoding.get(idx).cloned().flatten();
                    let nul = self.unencoded.get(idx).copied().unwrap_or(true);
                    glyphs.push(Glyph {
                        code: b as u32,
                        text,
                        nul,
                        is_dingbat: false,
                    });
                }
            } else {
                for &b in bytes {
                    let idx = b as usize;
                    let text = self.encoding.get(idx).cloned().flatten();
                    let nul = self.unencoded.get(idx).copied().unwrap_or(true);
                    let is_dingbat = self.dingbats.get(idx).is_some_and(|&is| is);
                    glyphs.push(Glyph {
                        code: b as u32,
                        text,
                        nul,
                        is_dingbat,
                    });
                }
            }
            return;
        }
        if self.composite && self.two_byte_full {
            glyphs.reserve(bytes.len() / 2);
            if let (Some(cmap), None) = (self.to_unicode.as_deref(), self.collection.as_ref()) {
                let to_unicode_stream = self.to_unicode_stream;
                for chunk in bytes.as_chunks::<2>().0 {
                    let code = ((chunk[0] as u32) << 8) | chunk[1] as u32;
                    let text = cmap.unicode(code);
                    let nul = text.is_none() && to_unicode_stream;
                    glyphs.push(Glyph {
                        code,
                        text,
                        nul,
                        is_dingbat: false,
                    });
                }
                return;
            }
        }
        glyphs.reserve(if self.two_byte_full {
            bytes.len() / 2
        } else {
            bytes.len()
        });
        let mut i = 0;
        while i < bytes.len() {
            let (code, length) = match (self.composite, self.two_byte_full) {
                (false, _) => (bytes[i] as u32, 1),
                (true, true) => {
                    if bytes.len() - i < 2 {
                        break;
                    }
                    (((bytes[i] as u32) << 8) | bytes[i + 1] as u32, 2)
                }
                (true, false) => {
                    let (length, matched_codespace) =
                        match_codespace(self.codespace(), &bytes[i..]);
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
                            .and_then(|cmap| cmap.unicode(code))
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
                        is_dingbat: false,
                    });
                    continue;
                }
            };
            i += length;
            let mapped = self
                .to_unicode
                .as_ref()
                .and_then(|cmap| cmap.unicode(code))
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
            let is_dingbat =
                mapped.is_none() && self.dingbats.get(code as usize).is_some_and(|&is| is);
            let text = mapped.or_else(|| {
                if self.composite {
                    None
                } else {
                    self.encoding.get(code as usize).cloned().flatten()
                }
            });
            glyphs.push(Glyph {
                code,
                text,
                nul,
                is_dingbat,
            });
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
pub(crate) fn match_codespace(codespace: &[CodespaceRange], bytes: &[u8]) -> (usize, bool) {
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

/// Returns `true` when `name` is listed verbatim in the Adobe Glyph List (ISO 14289-1, 7.21.6).
/// Excludes `.notdef`, which is stored in `GLYPH_UNICODE` only as a placeholder mapping to `0`.
pub fn is_adobe_glyph_list_name(name: &str) -> bool {
    name != ".notdef" && lookup_glyph_unicode(name).is_some()
}

/// Unicode for a glyph name: the Adobe Glyph List, `uniXXXX`, and `uXXXX[XX]` forms.
pub fn glyph_unicode(name: &str) -> Option<String> {
    let name = name
        .split('.')
        .next()
        .filter(|n| !n.is_empty())
        .unwrap_or(name);
    if let Some(cp) = lookup_glyph_unicode(name) {
        return char::from_u32(cp).map(String::from);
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
        if dingbats {
            if let Some(u) = lookup_dingbat_unicode(c)
                .and_then(char::from_u32)
                .map(String::from)
            {
                return Some(u);
            }
        }
        if let Some(u) = lookup_glyph_unicode(c)
            .and_then(char::from_u32)
            .map(String::from)
        {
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
/// `/Differences` names, else the named encoding (or `/BaseEncoding`) of ISO 32000-1 Annex D, else
/// the built-in encoding of a standard Type 1 font. The last list has the codes whose names only
/// the list for Zapf Dingbats has, and is empty for other fonts.
fn simple_encoding(
    doc: &Document,
    font: &Dictionary,
    subtype: &str,
) -> (Vec<Option<String>>, Vec<bool>, Vec<bool>) {
    let base_font = get_dict_entry(doc, font, b"BaseFont")
        .and_then(get_name_string)
        .unwrap_or_default();
    let pick_named = |name: &str| -> Option<&'static [Option<&'static str>; 256]> {
        match name {
            "WinAnsiEncoding" | "MacRomanEncoding" | "MacExpertEncoding" | "StandardEncoding" => {
                crate::encodings::table_by_name(name)
            }
            _ => None,
        }
    };
    let pick_builtin = crate::encodings::table_by_name;
    let (base, names) = match get_dict_entry(doc, font, b"Encoding") {
        Some(Object::Name(name)) => (pick_named(&String::from_utf8_lossy(name)), None),
        Some(Object::Dictionary(d)) => (
            get_dict_entry(doc, d, b"BaseEncoding")
                .and_then(get_name_string)
                .and_then(|n| pick_named(&n)),
            Some(differences(doc, d)),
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
    let is_dingbats = base_font.contains("Dingbats");
    let is_only_there =
        |name: &str| agl_unicode(name, false).is_none() && agl_unicode(name, true).is_some();
    let mut dingbats = Vec::new();
    // PDF/UA takes the characters of a TrueType font from its encoding.
    let has_own_names = is_dingbats && subtype != "TrueType";
    if has_own_names {
        let is_built_in = base.is_none() && default.is_some();
        let names = ZAPF_DINGBATS_ENCODING.iter();
        dingbats.extend(names.map(|name| is_built_in && is_only_there(name)));
    }
    let mut unicode: Vec<Option<String>> = (0..256)
        .map(|c| table.and_then(|t| t[c]).map(String::from))
        .collect();
    let mut unencoded = vec![table.is_none(); 256];
    for (code, name) in names.into_iter().flatten() {
        let name = String::from_utf8_lossy(name);
        unicode[code] = agl_unicode(&name, is_dingbats);
        if has_own_names {
            dingbats[code] = is_only_there(&name);
        }
        unencoded[code] = false;
    }
    (unicode, unencoded, dingbats)
}

/// Decoders cached per font object, built on first use.
#[derive(Default)]
pub struct Decoders {
    cache: FastMap<String, usize>,
    entries: Vec<Option<Decoder>>,
    cmaps: Arc<CMaps>,
}

impl Decoders {
    pub fn sharing(cmaps: Arc<CMaps>) -> Self {
        Self {
            cache: FastMap::default(),
            entries: Vec::new(),
            cmaps,
        }
    }

    /// Stable index in `entries` for a font given as `"num:gen"`, for O(1) per-page lookup.
    pub(crate) fn get_index(&mut self, doc: &Document, font_object: &str) -> usize {
        if let Some(&idx) = self.cache.get(font_object) {
            return idx;
        }
        let decoder = (|| {
            let (n, g) = font_object.split_once(':')?;
            let id: ObjectId = (n.parse().ok()?, g.parse().ok()?);
            let font = doc.get_object(id).ok().and_then(|o| get_dict(doc, o))?;
            Some(Decoder::sharing(doc, font, &self.cmaps))
        })();
        let idx = self.entries.len();
        self.entries.push(decoder);
        self.cache.insert(font_object.to_string(), idx);
        idx
    }

    #[inline]
    pub(crate) fn at(&self, idx: usize) -> Option<&Decoder> {
        self.entries[idx].as_ref()
    }

    /// Decoder for a font given as `"num:gen"`.
    pub fn get(&mut self, doc: &Document, font_object: Option<&str>) -> Option<&Decoder> {
        let idx = self.get_index(doc, font_object?);
        self.at(idx)
    }

    /// Decoder for a direct font dictionary in `/Resources /Font`, cached under `key`.
    pub fn get_direct(
        &mut self,
        doc: &Document,
        key: String,
        font: &Dictionary,
    ) -> Option<&Decoder> {
        let idx = if let Some(&idx) = self.cache.get(&key) {
            idx
        } else {
            let idx = self.entries.len();
            self.entries
                .push(Some(Decoder::sharing(doc, font, &self.cmaps)));
            self.cache.insert(key, idx);
            idx
        };
        self.at(idx)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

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

    #[test]
    fn glyph_text_ascii_fast_paths_match_std() {
        for b in 0u8..128 {
            let buf = [b];
            let s = std::str::from_utf8(&buf).unwrap();
            let gt = GlyphText::from(s);
            assert_eq!(gt.as_str(), s);
            assert_eq!(gt.as_bytes(), &[b]);
            let g = Glyph {
                code: u32::from(b),
                text: Some(gt),
                nul: false,
                is_dingbat: false,
            };
            let expected_blank = (b as char) == '\0' || (b as char).is_whitespace();
            assert_eq!(g.is_blank(), expected_blank, "byte {b:#x}");
        }
    }
}
