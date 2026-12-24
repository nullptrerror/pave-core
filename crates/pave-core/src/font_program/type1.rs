// Copyright 2026 Matias Miranda Noriega (NullPtrError)
// SPDX-License-Identifier: MPL-2.0

//! Type 1 programs (Adobe Type 1 Font Format): glyph names, widths and the built-in encoding.
//! The format is a PostScript program; this reads the fixed form that the specification
//! prescribes and does not interpret PostScript.

use super::{u32_at, MAX_ENTRIES};
use crate::fasthash::FastMap;
use crate::standard_fonts::STANDARD_ENCODING;
use std::sync::Arc;

/// Keys of the two encryption layers.
const PROGRAM_KEY: u16 = 55665;
const CHARSTRING_KEY: u16 = 4330;
/// Bytes read from one charstring. The width is set by its first operator.
const WIDTH_BYTES: usize = 64;

pub struct Type1 {
    /// Thousandths of the text size in one glyph unit.
    scale: f64,
    /// Glyph for each name, in the order of the program from 1 on.
    glyphs: FastMap<Arc<[u8]>, u32>,
    /// Of the glyphs from 1 on.
    names: Vec<Arc<[u8]>>,
    /// Glyph units; `None` if the glyph's width is computed in a way that is not read here.
    widths: Vec<Option<f64>>,
    /// Glyph for each code, 0 if there is none.
    encoding: Option<Box<[u32; 256]>>,
}

impl Type1 {
    pub fn parse(data: &[u8]) -> Option<Self> {
        let joined;
        let data = if data.first() == Some(&0x80) {
            joined = join_segments(data);
            &joined
        } else {
            data
        };
        let mark = find(data, b"eexec")?;
        let (clear, encrypted) = (&data[..mark], &data[mark + 5..]);
        let private = decrypt_program(encrypted.trim_ascii_start());

        let mut glyphs = FastMap::default();
        let mut names = Vec::new();
        let mut widths = Vec::new();
        let skip = match find(&private, b"/lenIV") {
            Some(at) => Tokens::at(&private, at + 6).number()?,
            None => 4.,
        };
        let mut tokens = Tokens::at(&private, find(&private, b"/CharStrings")? + 12);
        while let Some(token) = tokens.next() {
            if token == b"end" {
                break;
            }
            let Some(name) = token.strip_prefix(b"/") else {
                continue;
            };
            let length = tokens.number()? as usize;
            // The operator that reads the bytes, `RD` or `-|`, and one space.
            tokens.next()?;
            let start = tokens.at + 1;
            let code = private.get(start..start.checked_add(length)?)?;
            tokens.at = start + length;
            let code = &code[..length.min(WIDTH_BYTES)];
            widths.push(if skip < 0. {
                width(code)
            } else {
                decrypt(code, CHARSTRING_KEY)
                    .get(skip as usize..)
                    .and_then(width)
            });
            if widths.len() > MAX_ENTRIES {
                return None;
            }
            let name = Arc::<[u8]>::from(name);
            names.push(Arc::clone(&name));
            glyphs.entry(name).or_insert(widths.len() as u32);
        }
        if glyphs.is_empty() {
            return None;
        }
        let scale = find(clear, b"/FontMatrix")
            .and_then(|at| Tokens::at(clear, at + 11).number())
            .unwrap_or(0.001);
        let mut font = Self {
            scale: scale * 1000.,
            glyphs,
            names,
            widths,
            encoding: None,
        };
        font.encoding = font.read_encoding(clear);
        Some(font)
    }

    pub fn glyph_names(&self) -> &FastMap<Arc<[u8]>, u32> {
        &self.glyphs
    }

    pub fn name(&self, glyph: u32) -> Option<&[u8]> {
        let index = (glyph as usize).checked_sub(1)?;
        self.names.get(index).map(|name| &**name)
    }

    /// The glyph for a code in the font's own encoding, 0 if there is none.
    pub fn encoded(&self, code: u8) -> Option<u32> {
        Some(self.encoding.as_ref()?[usize::from(code)])
    }

    pub fn width(&self, glyph: u32) -> Option<f64> {
        let index = (glyph as usize).checked_sub(1)?;
        Some((*self.widths.get(index)?)? * self.scale)
    }

    fn read_encoding(&self, clear: &[u8]) -> Option<Box<[u32; 256]>> {
        let mut glyphs = Box::new([0; 256]);
        let glyph = |name: &[u8]| self.glyphs.get(name).copied().unwrap_or(0);
        let mut tokens = Tokens::at(clear, find(clear, b"/Encoding")? + 9);
        if tokens.next()? == b"StandardEncoding" {
            for (slot, name) in glyphs.iter_mut().zip(STANDARD_ENCODING) {
                *slot = glyph(name.as_bytes());
            }
            return Some(glyphs);
        }
        // `dup 65 /A put`, up to `def`. The loop that fills the array first has no `dup`.
        while let Some(token) = tokens.next() {
            match token {
                b"def" | b"readonly" => return Some(glyphs),
                b"dup" => {
                    let code = tokens.number()?;
                    if let Some(name) = tokens.next()?.strip_prefix(b"/") {
                        if (0. ..256.).contains(&code) {
                            glyphs[code as usize] = glyph(name);
                        }
                    }
                }
                _ => {}
            }
        }
        None
    }
}

fn find(data: &[u8], what: &[u8]) -> Option<usize> {
    data.windows(what.len()).position(|w| w == what)
}

/// PostScript tokens, as far as a Type 1 program needs them.
struct Tokens<'a> {
    data: &'a [u8],
    at: usize,
}

impl<'a> Tokens<'a> {
    fn at(data: &'a [u8], at: usize) -> Self {
        Self { data, at }
    }

    fn next(&mut self) -> Option<&'a [u8]> {
        let ends = |b: u8| b.is_ascii_whitespace() || b == 0 || b"/[]{}()%".contains(&b);
        loop {
            match *self.data.get(self.at)? {
                b'%' => {
                    while !matches!(self.data.get(self.at)?, b'\r' | b'\n') {
                        self.at += 1;
                    }
                }
                b if b == 0 || b.is_ascii_whitespace() => self.at += 1,
                _ => break,
            }
        }
        let start = self.at;
        self.at += 1;
        if self.data[start] == b'/' || !ends(self.data[start]) {
            while self.data.get(self.at).is_some_and(|&b| !ends(b)) {
                self.at += 1;
            }
        }
        Some(&self.data[start..self.at])
    }

    /// The next token as a number; an opening bracket before it is skipped.
    fn number(&mut self) -> Option<f64> {
        let mut token = self.next()?;
        if matches!(token, b"[" | b"{") {
            token = self.next()?;
        }
        let value: f64 = std::str::from_utf8(token).ok()?.parse().ok()?;
        value.is_finite().then_some(value)
    }
}

/// Joins the segments of a PC font file, which PDF does not allow but some files have.
fn join_segments(data: &[u8]) -> Vec<u8> {
    let mut joined = Vec::with_capacity(data.len());
    let mut at = 0;
    while let Some(&[0x80, 1 | 2]) = data.get(at..).and_then(<[u8]>::first_chunk) {
        let Some(length) = data
            .get(at + 2..)
            .and_then(<[u8]>::first_chunk)
            .map(|b| u32::from_le_bytes(*b) as usize)
        else {
            break;
        };
        let rest = &data[at + 6..];
        joined.extend_from_slice(&rest[..length.min(rest.len())]);
        at = at.saturating_add(6).saturating_add(length);
    }
    joined
}

/// The encrypted part of the program, in binary or in hexadecimal digits.
fn decrypt_program(data: &[u8]) -> Vec<u8> {
    let hex = data
        .first_chunk::<4>()
        .is_some_and(|b| b.iter().all(u8::is_ascii_hexdigit));
    let mut plain = if hex {
        let digits: Vec<u8> = data
            .iter()
            .filter(|b| !b.is_ascii_whitespace())
            .map_while(|&b| char::from(b).to_digit(16))
            .map(|d| d as u8)
            .collect();
        let pairs = digits.as_chunks::<2>().0;
        let bytes: Vec<u8> = pairs.iter().map(|[a, b]| a << 4 | b).collect();
        decrypt(&bytes, PROGRAM_KEY)
    } else {
        decrypt(data, PROGRAM_KEY)
    };
    plain.drain(..plain.len().min(4));
    plain
}

fn decrypt(data: &[u8], mut key: u16) -> Vec<u8> {
    data.iter()
        .map(|&cipher| {
            let plain = cipher ^ (key >> 8) as u8;
            key = u16::from(cipher)
                .wrapping_add(key)
                .wrapping_mul(52845)
                .wrapping_add(22719);
            plain
        })
        .collect()
}

/// The width that `hsbw` or `sbw` sets at the start of a charstring.
fn width(code: &[u8]) -> Option<f64> {
    let mut stack: Vec<f64> = Vec::new();
    let mut at = 0;
    while let Some(&byte) = code.get(at) {
        at += 1;
        let first = f64::from(byte);
        let next = f64::from(code.get(at).copied().unwrap_or(0));
        match byte {
            32..=246 => stack.push(first - 139.),
            247..=250 => {
                stack.push((first - 247.) * 256. + next + 108.);
                at += 1;
            }
            251..=254 => {
                stack.push(-(first - 251.) * 256. - next - 108.);
                at += 1;
            }
            255 => {
                stack.push(f64::from(u32_at(code, at)? as i32));
                at += 4;
            }
            // hsbw: left side bearing, width.
            13 => return stack.get(1).copied(),
            12 => match code.get(at)? {
                // sbw: left side bearing x and y, width x and y.
                7 => return stack.get(2).copied(),
                // div
                12 => {
                    at += 1;
                    let (b, a) = (stack.pop()?, stack.pop()?);
                    stack.push((b != 0.).then_some(a / b)?);
                }
                _ => return None,
            },
            _ => return None,
        }
    }
    None
}
