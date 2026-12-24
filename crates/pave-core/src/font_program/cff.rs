// Copyright 2026 Matias Miranda Noriega (NullPtrError)
// SPDX-License-Identifier: MPL-2.0

//! Compact Font Format programs (Adobe Technical Note 5176), with as much of the Type 2
//! charstring format (Technical Note 5177) as it takes to find the width at its start.

use super::{names::CFF_STRINGS, u16_at, u8_at};
use crate::fasthash::FastMap;
use crate::standard_fonts::STANDARD_ENCODING;

/// Operators and operands read from one charstring before giving up on its width, which comes
/// before the first path operator.
const MAX_STEPS: usize = 4096;
/// Nested subroutine calls that the format allows.
const MAX_DEPTH: usize = 10;
/// Operands of one DICT operator that the format allows.
const MAX_OPERANDS: usize = 513;

pub struct Cff<'a> {
    char_strings: Index<'a>,
    global_subrs: Index<'a>,
    /// String id, or CID in a CID-keyed font, of each glyph. `None`: one of the predefined expert
    /// character sets.
    charset: Option<Vec<u16>>,
    strings: Index<'a>,
    cid_keyed: bool,
    /// Glyph for each code. `None`: the predefined expert encoding.
    encoding: Option<Box<[u32; 256]>>,
    fonts: Vec<Private<'a>>,
    /// Which of `fonts` each glyph uses, if there are several.
    select: Vec<u8>,
}

/// What the charstrings of one Font DICT need.
struct Private<'a> {
    /// Thousandths of the text size in one glyph unit.
    scale: f64,
    default_width: f64,
    nominal_width: f64,
    subrs: Index<'a>,
}

impl<'a> Cff<'a> {
    pub fn parse(data: &'a [u8]) -> Option<Self> {
        let names = Index::parse(data, usize::from(u8_at(data, 2)?))?;
        let tops = Index::parse(data, names.end)?;
        let strings = Index::parse(data, tops.end)?;
        let global_subrs = Index::parse(data, strings.end)?;
        let top = Dict::parse(tops.get(0)?);
        let char_strings = Index::parse(data, top.offset(17)?)?;
        let glyphs = char_strings.count;
        if glyphs == 0 {
            return None;
        }
        let cid_keyed = top.0.contains_key(&ROS);
        let charset = match top.offset(15).unwrap_or(0) {
            // The predefined sets have no CIDs, so the glyphs can only be meant in order.
            0..=2 if cid_keyed => Some((0..glyphs as u16).collect()),
            // ISOAdobe: the first 229 strings in order.
            0 => Some((0..229).collect()),
            1 | 2 => None,
            at => Some(read_charset(data, at, glyphs)?),
        };
        let mut font = Self {
            char_strings,
            global_subrs,
            charset,
            strings,
            cid_keyed,
            encoding: None,
            fonts: Vec::new(),
            select: Vec::new(),
        };
        if cid_keyed {
            let dicts = Index::parse(data, top.offset(FD_ARRAY)?)?;
            font.fonts = (0..dicts.count.min(256))
                .map(|i| Private::parse(data, &Dict::parse(dicts.get(i)?), top.scale()))
                .collect::<Option<_>>()?;
            font.select = read_select(data, top.offset(FD_SELECT)?, glyphs)?;
        } else {
            font.fonts.push(Private::parse(data, &top, None)?);
            font.encoding = font.read_encoding(data, top.offset(16).unwrap_or(0));
        }
        Some(font)
    }

    pub fn glyph_count(&self) -> u32 {
        self.char_strings.count as u32
    }

    /// Whether the glyphs are found by CID and have no names.
    pub fn is_cid_keyed(&self) -> bool {
        self.cid_keyed
    }

    /// The CID of each glyph. In a font that is not CID-keyed it is the glyph's number.
    pub fn cids(&self) -> Option<Vec<u16>> {
        if self.cid_keyed {
            self.charset.clone()
        } else {
            Some((0..self.char_strings.count as u16).collect())
        }
    }

    /// Glyphs by name. `None` if the font has no names or uses an expert character set.
    pub fn glyph_names(&self) -> Option<FastMap<&'a [u8], u32>> {
        let charset = self.charset.as_ref().filter(|_| !self.cid_keyed)?;
        let mut found = FastMap::default();
        for (&string, glyph) in charset.iter().zip(0..self.glyph_count()) {
            if let Some(name) = self.string(string) {
                found.entry(name).or_insert(glyph);
            }
        }
        Some(found)
    }

    /// The name of a glyph, if [`Self::glyph_names`] has names.
    pub fn name(&self, glyph: u32) -> Option<&'a [u8]> {
        let charset = self.charset.as_ref().filter(|_| !self.cid_keyed)?;
        self.string(*charset.get(glyph as usize)?)
    }

    /// The glyph for a code in the font's own encoding, 0 if there is none.
    pub fn encoded(&self, code: u8) -> Option<u32> {
        Some(self.encoding.as_ref()?[usize::from(code)])
    }

    pub fn width(&self, glyph: u32) -> Option<f64> {
        let index = glyph as usize;
        let font = match self.select.get(index) {
            Some(&font) => self.fonts.get(usize::from(font))?,
            None if self.cid_keyed => return None,
            None => self.fonts.first()?,
        };
        let mut reader = WidthReader {
            local: &font.subrs,
            global: &self.global_subrs,
            stack: Vec::new(),
            steps: 0,
        };
        let width = match reader.run(self.char_strings.get(index)?, 0)? {
            Found::Width(extra) => font.nominal_width + extra,
            Found::Default => font.default_width,
            Found::Return => return None,
        };
        Some(width * font.scale).filter(|w| w.is_finite())
    }

    fn string(&self, id: u16) -> Option<&'a [u8]> {
        let id = usize::from(id);
        match id.checked_sub(CFF_STRINGS.len()) {
            None => Some(CFF_STRINGS[id].as_bytes()),
            Some(own) => self.strings.get(own),
        }
    }

    fn read_encoding(&self, data: &[u8], at: usize) -> Option<Box<[u32; 256]>> {
        let mut glyphs = Box::new([0; 256]);
        let names = |name: &str, names: &FastMap<&[u8], u32>| {
            names.get(name.as_bytes()).copied().unwrap_or(0)
        };
        match at {
            0 => {
                let found = self.glyph_names()?;
                for (glyph, name) in glyphs.iter_mut().zip(STANDARD_ENCODING) {
                    *glyph = names(name, &found);
                }
                return Some(glyphs);
            }
            1 => return None,
            _ => {}
        }
        let format = u8_at(data, at)?;
        let count = usize::from(u8_at(data, at + 1)?);
        let mut next = 1;
        let mut end = at + 2;
        match format & 0x7F {
            0 => {
                for _ in 0..count {
                    glyphs[usize::from(u8_at(data, end)?)] = next;
                    next += 1;
                    end += 1;
                }
            }
            1 => {
                for _ in 0..count {
                    let first = usize::from(u8_at(data, end)?);
                    for code in first..=first + usize::from(u8_at(data, end + 1)?) {
                        if let Some(glyph) = glyphs.get_mut(code) {
                            *glyph = next;
                        }
                        next += 1;
                    }
                    end += 2;
                }
            }
            _ => return None,
        }
        if format & 0x80 != 0 {
            let charset = self.charset.as_ref()?;
            for i in 0..usize::from(u8_at(data, end)?) {
                let code = u8_at(data, end + 1 + 3 * i)?;
                let string = u16_at(data, end + 2 + 3 * i)?;
                if let Some(glyph) = charset.iter().position(|&s| s == string) {
                    glyphs[usize::from(code)] = glyph as u32;
                }
            }
        }
        for glyph in glyphs.iter_mut() {
            if *glyph >= self.glyph_count() {
                *glyph = 0;
            }
        }
        Some(glyphs)
    }
}

impl<'a> Private<'a> {
    fn parse(data: &'a [u8], font: &Dict, top_scale: Option<f64>) -> Option<Self> {
        let scale = match (top_scale, font.scale()) {
            (Some(top), Some(own)) => top * own,
            (one, other) => one.or(other).unwrap_or(0.001),
        };
        let mut private = Self {
            scale: scale * 1000.,
            default_width: 0.,
            nominal_width: 0.,
            subrs: Index::default(),
        };
        let Some([size, at]) = font.0.get(&18).map(Vec::as_slice) else {
            return Some(private);
        };
        let at = *at as usize;
        let dict = Dict::parse(data.get(at..at.checked_add(*size as usize)?)?);
        private.default_width = dict.number(20).unwrap_or(0.);
        private.nominal_width = dict.number(21).unwrap_or(0.);
        if let Some(subrs) = dict.offset(19) {
            private.subrs = Index::parse(data, at.checked_add(subrs)?)?;
        }
        Some(private)
    }
}

/// A list of byte strings.
#[derive(Default)]
struct Index<'a> {
    count: usize,
    offset_size: usize,
    offsets: &'a [u8],
    /// The strings and the byte before them; offsets start at 1.
    data: &'a [u8],
    /// Where the index ends in the font program.
    end: usize,
}

impl<'a> Index<'a> {
    fn parse(data: &'a [u8], at: usize) -> Option<Self> {
        let count = usize::from(u16_at(data, at)?);
        if count == 0 {
            return Some(Self {
                end: at + 2,
                ..Self::default()
            });
        }
        let offset_size = usize::from(u8_at(data, at + 2)?);
        if !(1..=4).contains(&offset_size) {
            return None;
        }
        let start = at + 3 + (count + 1) * offset_size;
        let mut index = Self {
            count,
            offset_size,
            offsets: data.get(at + 3..start)?,
            data: data.get(start - 1..)?,
            end: 0,
        };
        index.end = (start - 1).checked_add(index.offset(count)?)?;
        Some(index)
    }

    fn offset(&self, i: usize) -> Option<usize> {
        let at = i * self.offset_size;
        let bytes = self.offsets.get(at..at + self.offset_size)?;
        Some(bytes.iter().fold(0, |n, &b| n << 8 | usize::from(b)))
    }

    fn get(&self, i: usize) -> Option<&'a [u8]> {
        if i >= self.count {
            return None;
        }
        self.data.get(self.offset(i)?.max(1)..self.offset(i + 1)?)
    }
}

const FONT_MATRIX: u16 = 12 << 8 | 7;
const ROS: u16 = 12 << 8 | 30;
const FD_ARRAY: u16 = 12 << 8 | 36;
const FD_SELECT: u16 = 12 << 8 | 37;

/// Operands by operator; two-byte operators are `12 << 8 | second byte`.
struct Dict(FastMap<u16, Vec<f64>>);

impl Dict {
    /// A number that is not valid becomes NaN, so that the operators after it still count.
    fn parse(data: &[u8]) -> Self {
        let mut dict = FastMap::default();
        let mut operands = Vec::new();
        let mut at = 0;
        while let Some(byte) = u8_at(data, at) {
            at += 1;
            let value = match byte {
                0..=21 => {
                    let mut operator = u16::from(byte);
                    if byte == 12 {
                        operator = 12 << 8 | u16::from(u8_at(data, at).unwrap_or(0xFF));
                        at += 1;
                    }
                    dict.insert(operator, std::mem::take(&mut operands));
                    continue;
                }
                29 => {
                    at += 4;
                    super::u32_at(data, at - 4).map(|n| f64::from(n as i32))
                }
                30 => real(data, &mut at),
                22..=27 | 31 | 255 => Some(f64::NAN),
                _ => small_number(byte, data, &mut at),
            };
            match value {
                Some(value) if operands.len() < MAX_OPERANDS => operands.push(value),
                _ => break,
            }
        }
        Self(dict)
    }

    fn number(&self, operator: u16) -> Option<f64> {
        self.0.get(&operator)?.last().copied()
    }

    fn offset(&self, operator: u16) -> Option<usize> {
        self.number(operator)
            .filter(|&n| n >= 0.)
            .map(|n| n as usize)
    }

    fn scale(&self) -> Option<f64> {
        self.0.get(&FONT_MATRIX)?.first().copied()
    }
}

/// The numbers that DICTs and charstrings write in the same way.
fn small_number(byte: u8, data: &[u8], at: &mut usize) -> Option<f64> {
    let first = i32::from(byte);
    let value = match byte {
        28 => {
            *at += 2;
            i32::from(u16_at(data, *at - 2)? as i16)
        }
        32..=246 => first - 139,
        247..=254 => {
            *at += 1;
            let second = i32::from(u8_at(data, *at - 1)?);
            if byte < 251 {
                (first - 247) * 256 + second + 108
            } else {
                -(first - 251) * 256 - second - 108
            }
        }
        _ => return None,
    };
    Some(f64::from(value))
}

/// A decimal number, one digit in each half of a byte.
fn real(data: &[u8], at: &mut usize) -> Option<f64> {
    let mut text = String::new();
    loop {
        let byte = u8_at(data, *at)?;
        *at += 1;
        for digit in [byte >> 4, byte & 15] {
            // Longer numbers are not valid; their digits are only skipped.
            if text.len() < 64 || digit == 15 {
                match digit {
                    0..=9 => text.push(char::from(b'0' + digit)),
                    10 => text.push('.'),
                    11 => text.push('E'),
                    12 => text.push_str("E-"),
                    14 => text.push('-'),
                    15 => return Some(text.parse().unwrap_or(f64::NAN)),
                    _ => text.push('?'),
                }
            }
        }
    }
}

fn read_charset(data: &[u8], mut at: usize, glyphs: usize) -> Option<Vec<u16>> {
    let format = u8_at(data, at)?;
    at += 1;
    let mut charset = vec![0];
    while charset.len() < glyphs {
        let first = u16_at(data, at)?;
        let more = match format {
            0 => 0,
            1 => u16::from(u8_at(data, at + 2)?),
            2 => u16_at(data, at + 2)?,
            _ => return None,
        };
        at += 2 + usize::from(format);
        let left = (glyphs - charset.len() - 1).min(usize::from(more)) as u16;
        charset.extend((0..=left).map(|i| first.wrapping_add(i)));
    }
    Some(charset)
}

fn read_select(data: &[u8], at: usize, glyphs: usize) -> Option<Vec<u8>> {
    match u8_at(data, at)? {
        0 => Some(data.get(at + 1..at + 1 + glyphs)?.to_vec()),
        3 => {
            let mut select = Vec::with_capacity(glyphs);
            for i in 0..usize::from(u16_at(data, at + 1)?) {
                let range = at + 3 + 3 * i;
                let font = u8_at(data, range + 2)?;
                let end = usize::from(u16_at(data, range + 3)?).min(glyphs);
                select.resize(end.max(select.len()), font);
            }
            Some(select)
        }
        _ => None,
    }
}

/// Runs a charstring up to the operator that shows whether a width comes first.
struct WidthReader<'a> {
    local: &'a Index<'a>,
    global: &'a Index<'a>,
    stack: Vec<f64>,
    steps: usize,
}

enum Found {
    /// Difference from the nominal width.
    Width(f64),
    Default,
    /// The subroutine ended first.
    Return,
}

impl WidthReader<'_> {
    fn run(&mut self, code: &[u8], depth: usize) -> Option<Found> {
        if depth > MAX_DEPTH {
            return None;
        }
        let mut at = 0;
        while let Some(byte) = u8_at(code, at) {
            at += 1;
            self.steps += 1;
            if self.steps > MAX_STEPS {
                return None;
            }
            let count = self.stack.len();
            let has_width = match byte {
                10 | 29 => {
                    let subrs = if byte == 10 { self.local } else { self.global };
                    let bias = match subrs.count {
                        0..=1239 => 107.,
                        1240..=33899 => 1131.,
                        _ => 32768.,
                    };
                    let number = self.stack.pop()? + bias;
                    let subr = subrs.get((number >= 0.).then_some(number as usize)?)?;
                    match self.run(subr, depth + 1)? {
                        Found::Return => continue,
                        found => return Some(found),
                    }
                }
                11 => return Some(Found::Return),
                // Stem hints and hint masks take pairs.
                1 | 3 | 18 | 19 | 20 | 23 => count % 2 == 1,
                // vmoveto and hmoveto take one number, rmoveto two.
                4 | 22 => count > 1,
                21 => count > 2,
                // endchar takes none, or four to build an accented letter.
                14 => count == 1 || count == 5,
                255 => {
                    at += 4;
                    let fixed = super::u32_at(code, at - 4)? as i32;
                    self.stack.push(f64::from(fixed) / 65536.);
                    continue;
                }
                _ => {
                    self.stack.push(small_number(byte, code, &mut at)?);
                    continue;
                }
            };
            return Some(if has_width {
                Found::Width(self.stack[0])
            } else {
                Found::Default
            });
        }
        // Some subroutines leave out the return operator.
        Some(Found::Return)
    }
}
