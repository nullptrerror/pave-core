// Copyright 2026 Matias Miranda Noriega (NullPtrError)
// SPDX-License-Identifier: MPL-2.0

//! Reads embedded font programs far enough to say which glyphs they hold and how wide each one
//! is. Outlines are not read.
//!
//! Every offset in a font program is untrusted: all reads are checked, all loops are bounded by
//! the size of the data, and a table that cannot be read gives `None`, never a guess.

pub mod cff;
pub mod names;
pub mod truetype;
pub mod type1;

use cff::Cff;
use truetype::TrueType;
use type1::Type1;

/// Glyphs, names or character ranges read from one table. The formats allow no more glyphs.
const MAX_ENTRIES: usize = 65_536;

/// An embedded font program, recognized by its content. `/Subtype` and the key it is stored
/// under can be wrong.
pub enum FontProgram<'a> {
    TrueType(TrueType<'a>),
    Cff(Cff<'a>),
    Type1(Type1),
}

/// The format of a font program, if its first bytes tell it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Format {
    TrueType,
    /// OpenType with outlines of CFF.
    OpenType,
    /// CFF without anything around it.
    Cff,
    Type1,
}

impl Format {
    pub fn of(data: &[u8]) -> Option<Self> {
        match data.get(..4)? {
            [0, 1, 0, 0] | b"true" => Some(Self::TrueType),
            b"OTTO" => Some(Self::OpenType),
            [1, _, 4..=255, 1..=4] => Some(Self::Cff),
            [0x80, 1, ..] | [b'%', b'!', ..] => Some(Self::Type1),
            _ => None,
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Self::TrueType => "TrueType",
            Self::OpenType => "OpenType",
            Self::Cff => "CFF",
            Self::Type1 => "Type 1",
        }
    }

    /// Whether a program under `key` of a font descriptor may have this format, if its
    /// dictionary has this `/Subtype` (ISO 32000-1, Table 126).
    pub fn fits(self, key: &[u8], subtype: Option<&[u8]>) -> bool {
        match (key, subtype) {
            (b"FontFile", _) => self == Self::Type1,
            (b"FontFile2", _) => self == Self::TrueType,
            (b"FontFile3", Some(b"Type1C" | b"CIDFontType0C")) => self == Self::Cff,
            (b"FontFile3", Some(b"OpenType")) => matches!(self, Self::OpenType | Self::TrueType),
            _ => true,
        }
    }
}

impl<'a> FontProgram<'a> {
    pub fn parse(data: &'a [u8]) -> Option<Self> {
        match Format::of(data)? {
            Format::TrueType => TrueType::parse(data).map(Self::TrueType),
            Format::OpenType => Cff::parse(truetype::table(data, b"CFF ")?).map(Self::Cff),
            Format::Cff => Cff::parse(data).map(Self::Cff),
            Format::Type1 => Type1::parse(data).map(Self::Type1),
        }
    }

    /// The width of a glyph in thousandths of the text size.
    pub fn width(&self, glyph: u32) -> Option<f64> {
        match self {
            Self::TrueType(font) => font.width(glyph),
            Self::Cff(font) => font.width(glyph),
            Self::Type1(font) => font.width(glyph),
        }
    }
}

fn u8_at(data: &[u8], at: usize) -> Option<u8> {
    data.get(at).copied()
}

fn u16_at(data: &[u8], at: usize) -> Option<u16> {
    let bytes = data.get(at..)?.first_chunk()?;
    Some(u16::from_be_bytes(*bytes))
}

fn u32_at(data: &[u8], at: usize) -> Option<u32> {
    let bytes = data.get(at..)?.first_chunk()?;
    Some(u32::from_be_bytes(*bytes))
}
