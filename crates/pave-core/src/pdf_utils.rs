// Copyright 2026 Matias Miranda Noriega (NullPtrError)
// SPDX-License-Identifier: MPL-2.0

use lopdf::{Dictionary, Document, Object};
use std::borrow::Cow;
use std::collections::{HashMap, HashSet};
use std::hash::Hash;
use std::sync::{Arc, Mutex, OnceLock};

/// Values that are read once, also when several threads need one at the same time.
pub(crate) struct ReadOnce<K, V>(Mutex<HashMap<K, Arc<OnceLock<V>>>>);

impl<K, V> Default for ReadOnce<K, V> {
    fn default() -> Self {
        Self(Mutex::default())
    }
}

impl<K: Eq + Hash, V: Clone> ReadOnce<K, V> {
    /// The value for a key. Without a key it is read every time.
    pub fn get(&self, key: Option<K>, read: impl FnOnce() -> V) -> V {
        let Some(key) = key else {
            return read();
        };
        let slot = {
            let mut slots = self.0.lock().unwrap_or_else(|e| e.into_inner());
            slots.entry(key).or_default().clone()
        };
        slot.get_or_init(read).clone()
    }
}

/// The reference in an entry of a dictionary.
pub(crate) fn get_reference(dict: &Dictionary, key: &[u8]) -> Option<lopdf::ObjectId> {
    dict.get(key).ok()?.as_reference().ok()
}

/// Items read of a `/Differences` array. A number and a name for each of the 256 codes are half as
/// many, and the longest of 3,400 real arrays has 402.
const MAX_DIFFERENCES: usize = 1024;

/// The numbers and names of `/Differences` in the encoding of a simple font.
pub(crate) fn difference_items<'a>(
    doc: &'a Document,
    encoding: &'a Dictionary,
) -> impl Iterator<Item = &'a Object> {
    let items = get_dict_entry(doc, encoding, b"Differences").and_then(|d| get_array(doc, d));
    let items = items.into_iter().flatten().take(MAX_DIFFERENCES);
    items.filter_map(|item| resolve(doc, item))
}

/// The glyph name that `/Differences` gives each code (ISO 32000-1, 9.6.6.1).
pub(crate) fn differences<'a>(
    doc: &'a Document,
    encoding: &'a Dictionary,
) -> impl Iterator<Item = (usize, &'a [u8])> {
    let mut names = [None; 256];
    let mut code = 0;
    for item in difference_items(doc, encoding) {
        match item {
            Object::Name(name) => {
                if let Some(slot) = names.get_mut(code) {
                    *slot = Some(name.as_slice());
                }
                code = code.saturating_add(1);
            }
            item => code = get_number(item).map_or(code, |n| n.max(0.) as usize),
        }
    }
    (0..)
        .zip(names)
        .filter_map(|(code, name)| Some((code, name?)))
}

pub fn resolve<'a>(doc: &'a Document, mut obj: &'a Object) -> Option<&'a Object> {
    for _ in 0..32 {
        match obj {
            Object::Reference(id) => obj = doc.get_object(*id).ok()?,
            other => return Some(other),
        }
    }
    None
}

pub fn get_dict<'a>(doc: &'a Document, obj: &'a Object) -> Option<&'a Dictionary> {
    match resolve(doc, obj)? {
        Object::Dictionary(d) => Some(d),
        Object::Stream(s) => Some(&s.dict),
        _ => None,
    }
}

pub fn get_dict_entry<'a>(
    doc: &'a Document,
    dict: &'a Dictionary,
    key: &[u8],
) -> Option<&'a Object> {
    dict.get(key).ok().and_then(|obj| resolve(doc, obj))
}

pub fn get_array<'a>(doc: &'a Document, obj: &'a Object) -> Option<&'a Vec<Object>> {
    match resolve(doc, obj)? {
        Object::Array(arr) => Some(arr),
        _ => None,
    }
}

/// Lists that are read for each dictionary that uses them. Many can use the same one, so a small
/// file could ask for any amount of work.
#[derive(Default)]
pub struct SharedLists {
    seen: crate::fasthash::FastSet<usize>,
    /// Entries that were read again.
    again: usize,
}

impl SharedLists {
    /// Entries that are read again at most. If each dictionary has its own list, there are none.
    pub const MAX_ENTRIES: usize = 1_000_000;

    /// Whether to read `list` for one more dictionary. The first time, it always is.
    pub fn reads(&mut self, list: &[Object]) -> bool {
        // The time for a single entry is part of that for its dictionary.
        if list.len() < 2 || self.seen.insert(list.as_ptr() as usize) {
            return true;
        }
        self.again = self.again.saturating_add(list.len());
        self.again <= Self::MAX_ENTRIES
    }
}

pub fn get_name_string(obj: &Object) -> Option<String> {
    match obj {
        Object::Name(name) => Some(String::from_utf8_lossy(name).into_owned()),
        _ => None,
    }
}

/// PDFDocEncoding (ISO 32000-1, Annex D, Table D.2): code-point lookup for single-byte PDF
/// text strings without a UTF-16 byte order mark; undefined codes (0x7F, 0x9F, 0xAD) map to U+0000.
const PDF_DOC_ENCODING: [u16; 256] = [
    0x0000, 0x0001, 0x0002, 0x0003, 0x0004, 0x0005, 0x0006, 0x0007, 0x0008, 0x0009, 0x000A, 0x000B,
    0x000C, 0x000D, 0x000E, 0x000F, 0x0010, 0x0011, 0x0012, 0x0013, 0x0014, 0x0015, 0x0016, 0x0017,
    0x02D8, 0x02C7, 0x02C6, 0x02D9, 0x02DD, 0x02DB, 0x02DA, 0x02DC, 0x0020, 0x0021, 0x0022, 0x0023,
    0x0024, 0x0025, 0x0026, 0x0027, 0x0028, 0x0029, 0x002A, 0x002B, 0x002C, 0x002D, 0x002E, 0x002F,
    0x0030, 0x0031, 0x0032, 0x0033, 0x0034, 0x0035, 0x0036, 0x0037, 0x0038, 0x0039, 0x003A, 0x003B,
    0x003C, 0x003D, 0x003E, 0x003F, 0x0040, 0x0041, 0x0042, 0x0043, 0x0044, 0x0045, 0x0046, 0x0047,
    0x0048, 0x0049, 0x004A, 0x004B, 0x004C, 0x004D, 0x004E, 0x004F, 0x0050, 0x0051, 0x0052, 0x0053,
    0x0054, 0x0055, 0x0056, 0x0057, 0x0058, 0x0059, 0x005A, 0x005B, 0x005C, 0x005D, 0x005E, 0x005F,
    0x0060, 0x0061, 0x0062, 0x0063, 0x0064, 0x0065, 0x0066, 0x0067, 0x0068, 0x0069, 0x006A, 0x006B,
    0x006C, 0x006D, 0x006E, 0x006F, 0x0070, 0x0071, 0x0072, 0x0073, 0x0074, 0x0075, 0x0076, 0x0077,
    0x0078, 0x0079, 0x007A, 0x007B, 0x007C, 0x007D, 0x007E, 0x0000, 0x2022, 0x2020, 0x2021, 0x2026,
    0x2014, 0x2013, 0x0192, 0x2044, 0x2039, 0x203A, 0x2212, 0x2030, 0x201E, 0x201C, 0x201D, 0x2018,
    0x2019, 0x201A, 0x2122, 0xFB01, 0xFB02, 0x0141, 0x0152, 0x0160, 0x0178, 0x017D, 0x0131, 0x0142,
    0x0153, 0x0161, 0x017E, 0x0000, 0x20AC, 0x00A1, 0x00A2, 0x00A3, 0x00A4, 0x00A5, 0x00A6, 0x00A7,
    0x00A8, 0x00A9, 0x00AA, 0x00AB, 0x00AC, 0x0000, 0x00AE, 0x00AF, 0x00B0, 0x00B1, 0x00B2, 0x00B3,
    0x00B4, 0x00B5, 0x00B6, 0x00B7, 0x00B8, 0x00B9, 0x00BA, 0x00BB, 0x00BC, 0x00BD, 0x00BE, 0x00BF,
    0x00C0, 0x00C1, 0x00C2, 0x00C3, 0x00C4, 0x00C5, 0x00C6, 0x00C7, 0x00C8, 0x00C9, 0x00CA, 0x00CB,
    0x00CC, 0x00CD, 0x00CE, 0x00CF, 0x00D0, 0x00D1, 0x00D2, 0x00D3, 0x00D4, 0x00D5, 0x00D6, 0x00D7,
    0x00D8, 0x00D9, 0x00DA, 0x00DB, 0x00DC, 0x00DD, 0x00DE, 0x00DF, 0x00E0, 0x00E1, 0x00E2, 0x00E3,
    0x00E4, 0x00E5, 0x00E6, 0x00E7, 0x00E8, 0x00E9, 0x00EA, 0x00EB, 0x00EC, 0x00ED, 0x00EE, 0x00EF,
    0x00F0, 0x00F1, 0x00F2, 0x00F3, 0x00F4, 0x00F5, 0x00F6, 0x00F7, 0x00F8, 0x00F9, 0x00FA, 0x00FB,
    0x00FC, 0x00FD, 0x00FE, 0x00FF,
];

/// Bytes of a text string that are read. The checks ask whether a text is blank or looks like a
/// file name, which its start tells. Many objects can share one long string, and each decodes it.
pub const MAX_TEXT_BYTES: usize = 4 << 10;
/// Bytes of white space at the start of a text string that are passed over.
const MAX_BLANK_BYTES: usize = 64 << 10;

/// The start of a text string in UTF-8.
const UTF8_MARK: &[u8] = b"\xEF\xBB\xBF";

/// Decodes a PDF text string (ISO 32000-2, 7.9.2.2): UTF-16BE or UTF-8 after a byte order mark
/// (stripping language escape sequences between U+001B delimiters), or PDFDocEncoding with
/// trailing NUL characters removed. Names are read as UTF-8.
pub fn get_str(obj: &Object) -> Option<String> {
    match obj {
        Object::String(bytes, _) if bytes.len() > MAX_TEXT_BYTES => decode_text(&start_of(bytes)),
        Object::String(bytes, _) => decode_text(bytes),
        Object::Name(name) => String::from_utf8(name.clone()).ok(),
        _ => None,
    }
}

/// The first [`MAX_TEXT_BYTES`] of a long text string, after the white space that it starts with if
/// that is all there is in them.
fn start_of(bytes: &[u8]) -> Cow<'_, [u8]> {
    let (mark, unit) = if bytes.starts_with(b"\xFE\xFF") {
        (2, 2)
    } else if bytes.starts_with(UTF8_MARK) {
        (UTF8_MARK.len(), 1)
    } else {
        (0, 1)
    };
    let text = &bytes[mark..];
    let is_blank = |unit: &&[u8]| {
        let code = unit.iter().fold(0, |code, &b| code << 8 | u32::from(b));
        let is_space = |c: char| c == '\0' || c.is_whitespace();
        (unit.len() == 2 || code < 0x80) && char::from_u32(code).is_some_and(is_space)
    };
    let start = &text[..text.len().min(MAX_BLANK_BYTES)];
    let blank = unit * start.chunks_exact(unit).take_while(is_blank).count();
    if mark + blank < MAX_TEXT_BYTES {
        return Cow::Borrowed(&bytes[..MAX_TEXT_BYTES]);
    }
    let rest = &text[blank..];
    let rest = &rest[..rest.len().min(MAX_TEXT_BYTES - mark)];
    Cow::Owned([&bytes[..mark], rest].concat())
}

/// Whether all bytes stand for the same characters in ASCII and in PDFDocEncoding, as in most texts.
/// There is no early exit, so that many bytes are compared at once.
fn is_plain(bytes: &[u8]) -> bool {
    let is_same = |&b: &u8| matches!(b, b' '..=b'~' | b'\t' | b'\n' | b'\r');
    bytes.iter().fold(true, |all, b| all & is_same(b))
}

fn decode_text(bytes: &[u8]) -> Option<String> {
    if bytes.len() >= 2 && bytes[0] == 0xFE && bytes[1] == 0xFF {
        if !bytes.len().is_multiple_of(2) {
            let u16_chars: Vec<u16> = bytes[2..]
                .as_chunks::<2>()
                .0
                .iter()
                .map(|c| u16::from_be_bytes([c[0], c[1]]))
                .collect();
            return String::from_utf16(&u16_chars).ok();
        }
        let mut units = Vec::with_capacity(bytes.len() / 2);
        let mut escaped = false;
        for c in bytes[2..].as_chunks::<2>().0 {
            let unit = u16::from_be_bytes([c[0], c[1]]);
            if unit == 0x001B {
                escaped = !escaped;
                continue;
            }
            if !escaped {
                units.push(unit);
            }
        }
        Some(String::from_utf16_lossy(&units))
    } else if let Some(bytes) = bytes.strip_prefix(UTF8_MARK) {
        let text = String::from_utf8_lossy(bytes);
        Some(text.split('\u{1b}').step_by(2).collect())
    } else if is_plain(bytes) {
        String::from_utf8(bytes.to_vec()).ok()
    } else {
        let mut text: String = bytes
            .iter()
            .map(|&b| char::from_u32(PDF_DOC_ENCODING[b as usize] as u32).unwrap_or('\u{FFFD}'))
            .collect();
        while text.ends_with('\0') {
            text.pop();
        }
        Some(text)
    }
}

/// The names and values of the name tree `name` of the catalog.
pub fn name_tree<'a>(
    doc: &'a Document,
    catalog: &'a Dictionary,
    name: &[u8],
) -> Vec<(&'a [u8], &'a Object)> {
    read_name_tree(doc, catalog, name).entries
}

pub(crate) struct NameTree<'a> {
    pub entries: Vec<(&'a [u8], &'a Object)>,
    /// Only a complete traversal can show that a key is missing.
    pub complete: bool,
}

pub(crate) fn read_name_tree<'a>(
    doc: &'a Document,
    catalog: &'a Dictionary,
    name: &[u8],
) -> NameTree<'a> {
    let trees = get_dict_entry(doc, catalog, b"Names").and_then(|names| get_dict(doc, names));
    let tree = trees.and_then(|trees| get_dict(doc, get_dict_entry(doc, trees, name)?));
    let mut complete = (!catalog.has(b"Names") || trees.is_some())
        && (trees.is_none_or(|trees| !trees.has(name)) || tree.is_some());
    let mut found = Vec::new();
    let mut seen = HashSet::new();
    let mut arrays = HashSet::new();
    let mut stack: Vec<&Dictionary> = tree.into_iter().collect();
    while let Some(node) = stack.pop() {
        if !seen.insert(node as *const Dictionary) {
            complete = false;
            continue;
        }
        let entries = get_dict_entry(doc, node, b"Names").and_then(|names| get_array(doc, names));
        let kids = get_dict_entry(doc, node, b"Kids").and_then(|kids| get_array(doc, kids));
        complete &=
            (entries.is_some() && !node.has(b"Kids")) || (kids.is_some() && !node.has(b"Names"));
        // Shared arrays must not multiply the work of walking the tree.
        if let Some(entries) = entries {
            if arrays.insert(std::ptr::from_ref(entries)) {
                let (pairs, rest) = entries.as_chunks::<2>();
                complete &= rest.is_empty();
                for [key, value] in pairs {
                    if let Some(Object::String(name, _)) = resolve(doc, key) {
                        found.push((name.as_slice(), value));
                    } else {
                        complete = false;
                    }
                }
            } else {
                complete = false;
            }
        }
        if let Some(kids) = kids {
            if !arrays.insert(std::ptr::from_ref(kids)) {
                complete = false;
                continue;
            }
            for kid in kids.iter().rev() {
                if let Some(kid) = get_dict(doc, kid) {
                    stack.push(kid);
                } else {
                    complete = false;
                }
            }
        }
    }
    NameTree {
        entries: found,
        complete,
    }
}

/// A byte string, such as an `/ID`, for comparing it with others: its length and as much of its
/// start as is read of a text string.
pub type StringKey<'a> = (usize, &'a [u8]);

pub fn string_key(obj: &Object) -> Option<StringKey<'_>> {
    let bytes = obj.as_str().ok()?;
    Some((bytes.len(), &bytes[..bytes.len().min(MAX_TEXT_BYTES)]))
}

pub fn get_bool(obj: &Object) -> Option<bool> {
    match obj {
        Object::Boolean(b) => Some(*b),
        _ => None,
    }
}

pub fn get_rect(obj: &Object) -> Option<[f64; 4]> {
    match obj {
        Object::Array(arr) if arr.len() == 4 => {
            let mut coords = [0.0; 4];
            for (i, item) in arr.iter().enumerate() {
                coords[i] = match item {
                    Object::Real(f) => *f,
                    Object::Integer(n) => *n as f64,
                    _ => return None,
                };
            }
            Some(coords)
        }
        _ => None,
    }
}

/// A widget or a field, and the fields above it.
pub fn field_levels<'a>(
    doc: &'a Document,
    field: &'a Dictionary,
) -> impl Iterator<Item = &'a Dictionary> {
    const LEVELS: usize = 64;
    let above = move |field: &&'a Dictionary| get_dict(doc, get_dict_entry(doc, field, b"Parent")?);
    std::iter::successors(Some(field), above).take(LEVELS)
}

/// The value of `key` for a widget or a field, which may be on a field above it (ISO 32000-1,
/// 12.7.3.1).
pub fn inherited_field_entry<'a>(
    doc: &'a Document,
    field: &'a Dictionary,
    key: &[u8],
) -> Option<&'a Object> {
    field_levels(doc, field).find_map(|field| get_dict_entry(doc, field, key))
}

/// Resolves a PDF rectangle whose array or numeric coordinates may be indirect objects.
pub fn get_rect_resolved(doc: &Document, obj: &Object) -> Option<[f64; 4]> {
    let items = get_array(doc, obj)?;
    if items.len() != 4 {
        return None;
    }
    let mut coords = [0.0; 4];
    for (i, item) in items.iter().enumerate() {
        coords[i] = match resolve(doc, item)? {
            Object::Real(f) => *f,
            Object::Integer(n) => *n as f64,
            _ => return None,
        };
    }
    Some(coords)
}

/// Numeric value of a PDF number object.
pub fn get_number(obj: &Object) -> Option<f64> {
    match obj {
        Object::Integer(n) => Some(*n as f64),
        Object::Real(f) => Some(*f),
        _ => None,
    }
}

/// Maximum decoded size for a single PDF page/Form content stream or object stream (256 MiB).
pub const MAX_CONTENT_DECOMPRESSED_BYTES: usize = 256 * 1024 * 1024;

/// Maximum decoded size for auxiliary PDF streams (XMP metadata, CMaps, fonts, color tables,
/// PostScript functions, and JBIG2 globals: 64 MiB).
pub const MAX_AUX_DECOMPRESSED_BYTES: usize = 64 * 1024 * 1024;

/// Loads a PDF from raw bytes with bomb-safe bounded object/xref stream decompression.
pub fn load_document_bounded(bytes: &[u8]) -> lopdf::Result<Document> {
    Document::load_mem_with_options(
        bytes,
        lopdf::LoadOptions::with_max_decompressed_size(MAX_CONTENT_DECOMPRESSED_BYTES),
    )
}

/// Decompresses `stream` with an upper output bound of `max_bytes`, returning `None` on
/// filter errors or decompression bombs.
pub fn decompress_stream(stream: &lopdf::Stream, max_bytes: usize) -> Option<Vec<u8>> {
    stream.decompressed_content_with_limit(max_bytes).ok()
}

/// Decompresses `stream` with an upper output bound of `max_bytes`, falling back to raw
/// stream bytes on unsupported filters (when within `max_bytes`) and returning an empty
/// buffer if the stream exceeds `max_bytes`.
pub fn decompress_stream_or_raw(stream: &lopdf::Stream, max_bytes: usize) -> Vec<u8> {
    match stream.decompressed_content_with_limit(max_bytes) {
        Ok(bytes) => bytes,
        Err(lopdf::Error::Decompress(lopdf::DecompressError::MemoryLimitExceeded { .. })) => {
            Vec::new()
        }
        Err(_) if stream.content.len() <= max_bytes => stream.content.clone(),
        Err(_) => Vec::new(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn text_strings_are_read_in_each_encoding() {
        let text = |bytes: &[u8]| get_str(&Object::string_literal(bytes)).unwrap();
        assert_eq!(text(b"caf\xE9\0"), "café");
        assert_eq!(text(b"\xFE\xFF\0c\0a\0f\0\xE9"), "café");
        assert_eq!(text("\u{feff}café".as_bytes()), "café");
        assert_eq!(text("\u{feff}".as_bytes()), "");
        // The white space at the start of a long string is passed over.
        for blanks in [MAX_TEXT_BYTES - 1, MAX_TEXT_BYTES, 60_000] {
            let blank = " ".repeat(blanks);
            let long = "x".repeat(MAX_TEXT_BYTES);
            assert_eq!(text(format!("{blank}X").as_bytes()).trim(), "X");
            assert!(text(format!("\u{feff}{blank}\u{e9}{long}").as_bytes()).contains("\u{e9}xx"));
            let wide: Vec<u16> = format!("\u{feff}{blank}\u{e9}{long}")
                .encode_utf16()
                .collect();
            let wide: Vec<u8> = wide.iter().flat_map(|unit| unit.to_be_bytes()).collect();
            assert!(
                blanks > 20_000 || text(&wide).contains("\u{e9}xx"),
                "{blanks}"
            );
        }
        // Each byte alone, and between others
        for byte in 1..=255_u8 {
            let expected = char::from_u32(u32::from(PDF_DOC_ENCODING[usize::from(byte)])).unwrap();
            assert_eq!(text(&[b'a', byte, b'z']), format!("a{expected}z"), "{byte}");
        }
        // Language escape sequences
        assert_eq!(text(b"\xFE\xFF\0\x1B\0f\0r\0\x1B\0a"), "a");
        assert_eq!(text("\u{feff}a\u{1b}frFR\u{1b}b".as_bytes()), "ab");
        // Bytes that are no UTF-8, and a character that is cut at the end
        assert_eq!(text(b"\xEF\xBB\xBFa\xE9b"), "a\u{fffd}b");
        let long = format!("\u{feff}{}", "é".repeat(MAX_TEXT_BYTES));
        assert!(text(long.as_bytes()).starts_with("éé"));
    }
}
