// Copyright 2026 Matias Miranda Noriega (NullPtrError)
// SPDX-License-Identifier: MPL-2.0

//! CMaps: the `/ToUnicode` entry of a font (ISO 32000-1, 9.10.3) and the `/Encoding` of a
//! composite font (9.7.5). `cjk` has the predefined ones.
//!
//! A few bytes can map every code, thousands of times over, and thousands of fonts can share one
//! CMap. So a CMap keeps the ranges it was given, and is read once.

use crate::code_ranges::{ByCode, CodeRanges, RangeValue};
use crate::fasthash::FastMap;
use crate::pdf_utils::{decompress_stream, decompress_stream_or_raw, get_dict_entry, ReadOnce};
use crate::text::{glyph_unicode, GlyphText};
use lopdf::{Dictionary, Document, Object, ObjectId};
use std::sync::Arc;

/// Bytes read of one CMap. The largest of 9,400 real ones has less than 1 MB.
const MAX_BYTES: usize = 8 << 20;
/// Codespace ranges of one CMap. The same real ones have at most 7.
const MAX_CODESPACE_RANGES: usize = 256;

/// Byte length, first and last code of a codespace range.
pub type CodespaceRange = (usize, u32, u32);

#[derive(Clone, Default)]
pub struct CMap {
    pub codespace: Vec<CodespaceRange>,
    unicode: ByCode<Text>,
    /// CIDs of single codes, by byte length and code.
    cids: FastMap<(usize, u32), u32>,
    cid_ranges: CodeRanges,
    /// First code and first CID of each range.
    cid_starts: Vec<(u32, u32)>,
    /// The CMap this one builds on, for the codes it does not map.
    base: Base,
    /// `/WMode` in the program.
    pub writing_mode: Option<i64>,
    /// Whether the program has an indirect reference, which ISO 32000-1, 9.7.5.3 does not allow.
    pub has_reference: bool,
    /// Whether the stream could be decompressed.
    pub readable: bool,
}

#[derive(Clone, Default)]
enum Base {
    #[default]
    None,
    /// `Identity-H` or `Identity-V`: the CID is the two-byte code.
    Identity,
    Predefined(Arc<crate::cjk::CMap>),
}

const TWO_BYTES: CodespaceRange = (2, 0, 0xFFFF);

impl CMap {
    pub fn identity() -> Self {
        Self {
            codespace: vec![TWO_BYTES],
            base: Base::Identity,
            readable: true,
            ..Self::default()
        }
    }

    pub fn predefined(cmap: Arc<crate::cjk::CMap>) -> Self {
        Self {
            codespace: cmap.codespace.clone(),
            base: Base::Predefined(cmap),
            readable: true,
            ..Self::default()
        }
    }

    /// `/ToUnicode /Identity-H`, which is not valid but common: the codes are UTF-16.
    fn identity_unicode() -> Self {
        let entries = [(0, 0xD7FF), (0xE000, 0xFFFF)];
        let entries = entries.map(|(first, last)| (first, last, Text::From(vec![first as u16])));
        Self {
            unicode: ByCode::new(entries.into()),
            readable: true,
            ..Self::default()
        }
    }

    /// Whether every pair of bytes is a code and its own CID.
    pub fn is_identity(&self) -> bool {
        matches!(self.base, Base::Identity) && self.codespace.as_slice() == [TWO_BYTES]
    }

    /// Whether every pair of bytes is a code.
    pub fn is_two_byte(&self) -> bool {
        self.codespace.as_slice() == [TWO_BYTES]
    }

    /// The CID for a code of `length` bytes, 0 if there is none.
    pub fn cid(&self, code: u32, length: usize) -> u32 {
        if length == 0 {
            return 0;
        }
        if let Some(&cid) = self.cids.get(&(length, code)) {
            return cid;
        }
        if let Some(range) = self.cid_ranges.find(code_key(length, code)) {
            let (first, cid) = self.cid_starts[range];
            // A CID past the largest number names no glyph, as CID 0 does.
            return cid.checked_add(code - first).unwrap_or(0);
        }
        match &self.base {
            Base::Predefined(cmap) => cmap.cid(code).unwrap_or(0),
            Base::Identity if length == 2 => code,
            _ => 0,
        }
    }

    /// The text that `bfchar` and `bfrange` give for a code.
    pub fn unicode(&self, code: u32) -> Option<GlyphText> {
        self.unicode.get(code)
    }

    pub fn parse(bytes: &[u8]) -> Self {
        let mut cmap = Self {
            writing_mode: writing_mode(bytes),
            has_reference: has_reference(bytes),
            readable: true,
            ..Self::default()
        };
        let mut texts = Vec::new();
        let mut cid_ranges = Vec::new();
        let mut tokens = Tokens { bytes, at: 0 };
        let mut previous: &[u8] = b"";
        while let Some(token) = tokens.next() {
            let Token::Word(word) = token else {
                previous = b"";
                continue;
            };
            match word {
                b"begincodespacerange" => {
                    while let Some((low, high)) = tokens.take(|t| Some((t.hex()?, t.hex()?))) {
                        let range = (low.length(), low.number(), high.number());
                        if cmap.codespace.len() < MAX_CODESPACE_RANGES
                            && !cmap.codespace.contains(&range)
                        {
                            cmap.codespace.push(range);
                        }
                    }
                }
                b"beginbfchar" => {
                    while let Some((code, to)) = tokens.take(|t| Some((t.hex()?, t.next()?))) {
                        let text = match to {
                            Token::Hex(to) => Some(String::from_utf16_lossy(&to.units())),
                            Token::Word(name) => {
                                let name = String::from_utf8_lossy(name);
                                glyph_unicode(name.trim_start_matches('/'))
                            }
                            _ => None,
                        };
                        if let Some(text) = text {
                            let code = code.number();
                            texts.push((code, code, Text::Of(text.into())));
                        }
                    }
                }
                b"beginbfrange" => {
                    let texts_or_list =
                        |token: &Token| matches!(token, Token::Hex(_) | Token::Open);
                    while let Some((first, last, to)) =
                        tokens.take(|t| Some((t.hex()?, t.hex()?, t.next().filter(texts_or_list)?)))
                    {
                        let (first, last) = (first.number(), last.number());
                        match to {
                            Token::Hex(to) => {
                                let last = last.min(first.saturating_add(0xFFFF));
                                if first <= last {
                                    texts.push((first, last, Text::From(to.units())));
                                }
                            }
                            Token::Open => {
                                let mut code = Some(first);
                                while let Some(to) = tokens.next() {
                                    match (to, code) {
                                        (Token::Close, _) => break,
                                        (Token::Hex(to), Some(at)) => {
                                            if at <= last {
                                                let text = String::from_utf16_lossy(&to.units());
                                                texts.push((at, at, Text::Of(text.into())));
                                            }
                                            code = at.checked_add(1);
                                        }
                                        _ => {}
                                    }
                                }
                            }
                            _ => {}
                        }
                    }
                }
                b"begincidchar" => {
                    while let Some((code, cid)) = tokens.take(|t| Some((t.hex()?, t.integer()?))) {
                        cmap.cids.insert((code.length(), code.number()), cid);
                    }
                }
                b"begincidrange" => {
                    while let Some((first, last, cid)) =
                        tokens.take(|t| Some((t.hex()?, t.hex()?, t.integer()?)))
                    {
                        let length = first.length();
                        let (first, last) = (first.number(), last.number());
                        cid_ranges.push((code_key(length, first), code_key(length, last)));
                        cmap.cid_starts.push((first, cid));
                    }
                }
                b"usecmap" => {
                    let name = String::from_utf8_lossy(previous);
                    let name = name.trim_start_matches('/');
                    let codespace = if matches!(name, "Identity-H" | "Identity-V") {
                        cmap.base = Base::Identity;
                        vec![TWO_BYTES]
                    } else if let Some(base) = crate::cjk::predefined(name) {
                        let codespace = base.codespace.clone();
                        cmap.base = Base::Predefined(base);
                        codespace
                    } else {
                        Vec::new()
                    };
                    if cmap.codespace.is_empty() {
                        cmap.codespace = codespace;
                    }
                }
                _ => {}
            }
            previous = word;
        }
        if cmap.codespace.is_empty() {
            cmap.codespace.push(TWO_BYTES);
        }
        cmap.unicode = ByCode::new(texts);
        cmap.cid_ranges = CodeRanges::new(&cid_ranges);
        cmap
    }
}

/// Codes of different lengths are different codes.
fn code_key(length: usize, code: u32) -> u64 {
    (length as u64) << 32 | u64::from(code)
}

/// The text of a code, or of the first code of a range.
#[derive(Clone)]
enum Text {
    Of(GlyphText),
    /// UTF-16; the last unit counts up along the range.
    From(Vec<u16>),
}

impl RangeValue for Text {
    type At = GlyphText;
    fn at(&self, offset: u32) -> GlyphText {
        match self {
            Self::Of(text) => text.clone(),
            Self::From(units) => {
                let (last, before) = units.split_last().unwrap_or((&0, &[]));
                let last = (!units.is_empty()).then(|| last.wrapping_add(offset as u16));
                char::decode_utf16(before.iter().copied().chain(last))
                    .map(|c| c.unwrap_or(char::REPLACEMENT_CHARACTER))
                    .collect::<String>()
                    .into()
            }
        }
    }
}

/// Hexadecimal digits between `<` and `>`.
#[derive(Clone, Copy)]
struct Hex<'a>(&'a [u8]);

impl<'a> Hex<'a> {
    fn bytes(self) -> impl Iterator<Item = u8> + 'a {
        let mut digits = self
            .0
            .iter()
            .filter_map(|&b| Some(char::from(b).to_digit(16)? as u8));
        // A digit that is left over at the end is followed by a zero.
        std::iter::from_fn(move || Some(digits.next()? << 4 | digits.next().unwrap_or(0)))
    }

    /// Bytes in the code.
    fn length(self) -> usize {
        self.bytes().count().max(1)
    }

    fn number(self) -> u32 {
        self.bytes().take(4).fold(0, |n, b| n << 8 | u32::from(b))
    }

    fn units(self) -> Vec<u16> {
        let mut bytes = self.bytes();
        std::iter::from_fn(|| {
            let first = u16::from(bytes.next()?);
            Some(bytes.next().map_or(first, |b| first << 8 | u16::from(b)))
        })
        .collect()
    }
}

#[derive(Clone, Copy)]
enum Token<'a> {
    Hex(Hex<'a>),
    /// A name with its `/`, a number or an operator.
    Word(&'a [u8]),
    Open,
    Close,
}

struct Tokens<'a> {
    bytes: &'a [u8],
    at: usize,
}

impl<'a> Tokens<'a> {
    fn next(&mut self) -> Option<Token<'a>> {
        let bytes = self.bytes;
        loop {
            let start = self.at;
            let byte = *bytes.get(start)?;
            self.at += 1;
            match byte {
                b'%' => self.skip_to(|b| matches!(b, b'\n' | b'\r')),
                b'<' if bytes.get(self.at) == Some(&b'<') => self.at += 1,
                b'<' => {
                    self.skip_to(|b| b == b'>');
                    let digits = &bytes[start + 1..self.at];
                    self.at += 1;
                    return Some(Token::Hex(Hex(digits)));
                }
                b'[' => return Some(Token::Open),
                b']' => return Some(Token::Close),
                b'(' => {
                    let mut depth = 1;
                    while depth > 0 {
                        match bytes.get(self.at)? {
                            b'\\' => self.at += 1,
                            b'(' => depth += 1,
                            b')' => depth -= 1,
                            _ => {}
                        }
                        self.at += 1;
                    }
                }
                b'{' | b'}' | b'>' | b')' => {}
                _ if byte.is_ascii_whitespace() => {}
                _ => {
                    self.skip_to(|b| b.is_ascii_whitespace() || b"<>[](){}%/".contains(&b));
                    return Some(Token::Word(&bytes[start..self.at]));
                }
            }
        }
    }

    fn skip_to(&mut self, end: impl Fn(u8) -> bool) {
        let rest = &self.bytes[self.at..];
        self.at += rest.iter().position(|&b| end(b)).unwrap_or(rest.len());
    }

    /// Several tokens, or none of them.
    fn take<T>(&mut self, read: impl FnOnce(&mut Self) -> Option<T>) -> Option<T> {
        let start = self.at;
        let taken = read(self);
        if taken.is_none() {
            self.at = start;
        }
        taken
    }

    fn hex(&mut self) -> Option<Hex<'a>> {
        match self.next()? {
            Token::Hex(hex) => Some(hex),
            _ => None,
        }
    }

    fn integer(&mut self) -> Option<u32> {
        match self.next()? {
            Token::Word(word) => std::str::from_utf8(word).ok()?.parse().ok(),
            _ => None,
        }
    }
}

/// The number after the first `/WMode`.
fn writing_mode(program: &[u8]) -> Option<i64> {
    let key = b"/WMode";
    let mut at = 0;
    while let Some(found) = program[at..].windows(key.len()).position(|w| w == key) {
        at += found + key.len();
        let value = &program[at..];
        if value.first().is_some_and(u8::is_ascii_whitespace) {
            let value = value.trim_ascii_start();
            let digits = value.iter().skip(1).take_while(|b| b.is_ascii_digit());
            let number = &value[..value.len().min(1 + digits.count())];
            if let Some(mode) = std::str::from_utf8(number)
                .ok()
                .and_then(|n| n.parse().ok())
            {
                return Some(mode);
            }
        }
    }
    None
}

fn has_reference(program: &[u8]) -> bool {
    let integer = |token: &[u8]| token.iter().all(u8::is_ascii_digit);
    let mut before = [false; 2];
    for line in program.split(|&b| b == b'\n') {
        let line = line.split(|&b| b == b'%').next().unwrap_or_default();
        let tokens = line
            .split(|&b| b.is_ascii_whitespace() || b"[]<>()/{}".contains(&b))
            .filter(|token| !token.is_empty());
        for token in tokens {
            if token == b"R" && before == [true, true] {
                return true;
            }
            before = [before[1], integer(token)];
        }
    }
    false
}

/// The embedded CMaps of a document. Fonts that share a stream, or have streams with the same
/// bytes, share the CMap.
#[derive(Default)]
pub struct CMaps {
    by_stream: ReadOnce<ObjectId, Arc<CMap>>,
    by_bytes: ReadOnce<Vec<u8>, Arc<CMap>>,
}

impl CMaps {
    /// The CMap stream in an entry of a font. `None`: the entry is not a stream.
    pub fn embedded(&self, doc: &Document, font: &Dictionary, key: &[u8]) -> Option<Arc<CMap>> {
        let Some(Object::Stream(stream)) = get_dict_entry(doc, font, key) else {
            return None;
        };
        let id = font.get_opt(key).and_then(|o| o.as_reference().ok());
        Some(self.by_stream.get(id, || {
            if let Some(bytes) = decompress_stream(stream, MAX_BYTES) {
                let key = Some(bytes.clone());
                return self.by_bytes.get(key, || Arc::new(CMap::parse(&bytes)));
            }
            let mut cmap = CMap::parse(&decompress_stream_or_raw(stream, MAX_BYTES));
            cmap.readable = false;
            Arc::new(cmap)
        }))
    }

    /// What `/ToUnicode` maps codes to. `None`: nothing that can be read.
    pub fn to_unicode(&self, doc: &Document, font: &Dictionary) -> Option<Arc<CMap>> {
        match get_dict_entry(doc, font, b"ToUnicode") {
            Some(Object::Name(name)) if name.starts_with(b"Identity") => {
                static IDENTITY: std::sync::OnceLock<Arc<CMap>> = std::sync::OnceLock::new();
                let identity = IDENTITY.get_or_init(|| Arc::new(CMap::identity_unicode()));
                Some(identity.clone())
            }
            _ => (self.embedded(doc, font, b"ToUnicode")).filter(|cmap| cmap.readable),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn text(cmap: &CMap, code: u32) -> Option<String> {
        cmap.unicode(code).map(|text| text.to_string())
    }

    #[test]
    fn reads_texts_with_and_without_white_space() {
        let cmap = CMap::parse(
            b"1 begincodespacerange <0000><FFFF> endcodespacerange\n\
              2 beginbfchar <0003><0020> <0011><0041> <12> /fi endbfchar\n\
              1 beginbfrange <0044><0046><0061> <0050><0051>[<0078><00660069>] endbfrange",
        );
        assert_eq!(cmap.codespace, [(2, 0, 0xFFFF)]);
        assert!(cmap.is_two_byte() && !cmap.is_identity());
        let expected = [
            (3, " "),
            (0x11, "A"),
            (0x46, "c"),
            (0x50, "x"),
            (0x51, "fi"),
        ];
        for (code, expected) in expected {
            assert_eq!(text(&cmap, code).as_deref(), Some(expected), "{code:#x}");
        }
        assert_eq!(text(&cmap, 0x12), glyph_unicode("fi"));
        assert_eq!(text(&cmap, 0x47), None);
        assert_eq!(text(&cmap, 0x52), None);
    }

    #[test]
    fn large_ranges_count_up_like_small_ones() {
        let small = CMap::parse(b"2 beginbfrange <00><05><D83DDE00> <04><04><0078> endbfrange");
        let large = CMap::parse(b"2 beginbfrange <0000><FFFF><D83DDE00> <04><04><0078> endbfrange");
        for code in 0..6 {
            let expected = if code == 4 {
                "x".to_string()
            } else {
                char::from_u32(0x1F600 + code).unwrap().to_string()
            };
            assert_eq!(text(&small, code), Some(expected.clone()));
            assert_eq!(text(&large, code), Some(expected));
        }
        let identity = CMap::identity_unicode();
        assert_eq!(text(&identity, 0xE9).as_deref(), Some("\u{E9}"));
        assert_eq!(text(&identity, 0xE000).as_deref(), Some("\u{E000}"));
        assert_eq!(text(&identity, 0xD800), None);
    }

    #[test]
    fn a_list_ends_with_the_range_and_with_the_last_code() {
        let cmap = CMap::parse(
            b"2 beginbfrange <FFFFFFFE><FFFFFFFF>[<0061><0062><0063>] <01><02>[<0061><0062><0063>] \
              <10><11><0041> endbfrange",
        );
        assert_eq!(text(&cmap, u32::MAX).as_deref(), Some("b"));
        assert_eq!(text(&cmap, 0), None);
        assert_eq!(text(&cmap, 2).as_deref(), Some("b"));
        assert_eq!(text(&cmap, 3), None);
        assert_eq!(text(&cmap, 0x11).as_deref(), Some("B"));
    }

    #[test]
    fn cids_come_from_the_codes_then_the_last_range_then_the_parent() {
        let cmap = CMap::parse(
            b"/Identity-V usecmap 1 begincidchar <0005> 9 endcidchar \
              3 begincidrange <0004><0010> 100 <0008><0009> 200 <04><06> 300 endcidrange",
        );
        assert_eq!(cmap.codespace, [(2, 0, 0xFFFF)]);
        let expected = [
            (3, 3),
            (4, 100),
            (5, 9),
            (7, 103),
            (8, 200),
            (10, 106),
            (17, 17),
        ];
        for (code, cid) in expected {
            assert_eq!(cmap.cid(code, 2), cid, "{code}");
        }
        assert_eq!(cmap.cid(5, 1), 301);
        assert_eq!(cmap.cid(7, 1), 0);
        assert_eq!(cmap.cid(5, 0), 0);
        let past = CMap::parse(b"1 begincidrange <00><FF> 4294967295 endcidrange");
        assert_eq!((past.cid(0, 1), past.cid(1, 1)), (u32::MAX, 0));
    }

    #[test]
    fn a_codespace_is_not_longer_than_a_real_one() {
        let ranges: String = (0..5000).map(|i| format!("<{i:04X}><{i:04X}>")).collect();
        let cmap = CMap::parse(format!("begincodespacerange {ranges}").as_bytes());
        assert_eq!(cmap.codespace.len(), MAX_CODESPACE_RANGES);
        let cmap = CMap::parse("begincodespacerange <00><7F><00><7F>".repeat(9).as_bytes());
        assert_eq!(cmap.codespace, [(1, 0, 0x7F)]);
    }

    #[test]
    fn finds_the_writing_mode_and_references() {
        let mode = |program: &str| CMap::parse(program.as_bytes()).writing_mode;
        assert_eq!(
            mode("/WModeX 2 /WMode x /WMode  1 def /WMode 0 def"),
            Some(1)
        );
        assert_eq!(mode("/WMode -1 def"), Some(-1));
        assert_eq!(
            (mode("/WMode"), mode("/WMode "), mode("/WMode(1)")),
            (None, None, None)
        );
        let reference = |program: &str| CMap::parse(program.as_bytes()).has_reference;
        assert!(reference("/CIDSystemInfo 12 0 R def"));
        assert!(reference("[12\n0 R]"));
        assert!(!reference("% 12 0 R\n/A 12 R 0 0 RG"));
    }
}
