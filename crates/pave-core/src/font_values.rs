// Copyright 2026 Matias Miranda Noriega (NullPtrError)
// SPDX-License-Identifier: MPL-2.0

//! Values that many fonts of a document can share, each read once: CMaps, the widths of CIDFonts
//! and the vertical extent of font programs.

use crate::cmap::CMaps;
use crate::code_ranges::ByCode;
use crate::pdf_utils::{get_array, get_reference, resolve, ReadOnce};
use crate::walker::{error, number};
use lopdf::{Dictionary, Document, Object, ObjectId};
use std::sync::Arc;

/// Codes of a simple font.
const SIMPLE_CODES: usize = 256;

/// `None`: the value is part of an object that has no number, and cannot be told from others.
type Key = Option<(ObjectId, Place)>;

#[derive(Clone, Copy, PartialEq, Eq, Hash)]
enum Place {
    /// The object is the value.
    Object,
    /// The value is an entry of the object.
    Entry,
}

/// Where an entry of a font is. `font` is the reference to the font, if it has one.
fn key(font: Option<ObjectId>, dict: &Dictionary, entry: &[u8]) -> Key {
    let own = get_reference(dict, entry).map(|id| (id, Place::Object));
    own.or(font.map(|id| (id, Place::Entry)))
}

type Widths = Arc<ByCode<f64>>;
pub(crate) type VerticalWidths = Arc<ByCode<[f64; 3]>>;

/// Holds for one document.
#[derive(Default)]
pub struct FontValues {
    pub cmaps: Arc<CMaps>,
    widths: ReadOnce<(ObjectId, Place), Result<Widths, String>>,
    vertical_widths: ReadOnce<(ObjectId, Place), VerticalWidths>,
    extents: ReadOnce<ObjectId, Option<(f64, f64)>>,
}

/// The widths of a CIDFont by CID: `/W`, and `/DW` for the other CIDs.
#[derive(Clone, Default)]
pub(crate) struct CidWidths {
    widths: Widths,
    default: f64,
}

impl CidWidths {
    pub fn get(&self, cid: u32) -> f64 {
        self.widths.get(cid).unwrap_or(self.default)
    }
}

impl FontValues {
    /// ISO 32000-1, 9.7.4.3. `id` is the reference to the CIDFont, if it has one.
    pub(crate) fn cid_widths(
        &self,
        doc: &Document,
        id: Option<ObjectId>,
        cid_font: &Dictionary,
    ) -> Result<CidWidths, String> {
        let default = cid_font.get_opt(b"DW").map(|o| number(doc, o));
        let widths = match cid_font.get_opt(b"W") {
            Some(w) => (self.widths).get(key(id, cid_font, b"W"), || {
                let mut entries = Vec::new();
                by_cid(doc, w, |first, last, [width]| {
                    entries.push((first, last, width))
                })?;
                Ok(Arc::new(ByCode::new(entries)))
            })?,
            None => Widths::default(),
        };
        Ok(CidWidths {
            widths,
            default: default.transpose()?.unwrap_or(1000.),
        })
    }

    /// `/W2` by CID: vertical displacement, and the position vector's horizontal and vertical
    /// parts. What comes after an error is left out.
    pub(crate) fn vertical_widths(
        &self,
        doc: &Document,
        id: Option<ObjectId>,
        cid_font: &Dictionary,
    ) -> VerticalWidths {
        let Some(w2) = cid_font.get_opt(b"W2") else {
            return VerticalWidths::default();
        };
        (self.vertical_widths).get(key(id, cid_font, b"W2"), || {
            let mut entries = Vec::new();
            let _ = by_cid(doc, w2, |first, last, values| {
                entries.push((first, last, values))
            });
            Arc::new(ByCode::new(entries))
        })
    }

    /// Ascender and descender (1/1000 em) from an embedded TrueType/OpenType program's `hhea` (or
    /// `OS/2` typographic) table, selecting the stream key by font `/Subtype`.
    pub(crate) fn embedded_extent(
        &self,
        doc: &Document,
        descriptor: &Dictionary,
        subtype: Option<&str>,
    ) -> Option<(f64, f64)> {
        let key: &[u8] = match subtype? {
            "TrueType" | "CIDFontType2" => b"FontFile2",
            "Type1" | "MMType1" => b"FontFile",
            "Type1C" | "CIDFontType0C" | "OpenType" => b"FontFile3",
            _ => return None,
        };
        let program = descriptor.get_opt(key)?;
        self.extents.get(get_reference(descriptor, key), || {
            program_extent(doc, program)
        })
    }
}

/// Reads `/W` or `/W2`: `c [v ...]` or `c_first c_last v`, where `v` is `N` numbers.
fn by_cid<const N: usize>(
    doc: &Document,
    array: &Object,
    mut add: impl FnMut(u32, u32, [f64; N]),
) -> Result<(), String> {
    let array = get_array(doc, array).ok_or_else(|| error("invalid CID widths"))?;
    let mut items = array.iter();
    while let Some(first) = items.next() {
        let first = number(doc, first)? as u32;
        let mut next = || items.next().ok_or_else(|| error("truncated CID widths"));
        let second = next()?;
        if let Some(Object::Array(list)) = resolve(doc, second) {
            for (cid, values) in (first..=u32::MAX).zip(list.as_chunks::<N>().0) {
                let mut read = [0.; N];
                for (to, value) in read.iter_mut().zip(values) {
                    *to = number(doc, value)?;
                }
                add(cid, cid, read);
            }
            continue;
        }
        let last = number(doc, second)? as u32;
        let mut read = [0.; N];
        for to in &mut read {
            *to = number(doc, next()?)?;
        }
        if last < first || last - first > 0xFFFF {
            return Err(error("invalid CID widths range"));
        }
        add(first, last, read);
    }
    Ok(())
}

/// `/Widths` of a simple font for the codes that exist, and the first of these codes. `first` is
/// `/FirstChar`, and `count` the number of widths that apply.
pub(crate) fn simple_widths(
    doc: &Document,
    widths: &Object,
    first: i64,
    count: usize,
) -> Result<(i64, Vec<f64>), String> {
    let widths = get_array(doc, widths).ok_or_else(|| error("invalid Widths"))?;
    let skipped = usize::try_from(first.saturating_neg()).unwrap_or(0);
    let first = first.max(0);
    let codes = SIMPLE_CODES.saturating_sub(usize::try_from(first).unwrap_or(usize::MAX));
    let widths = widths.iter().take(count).skip(skipped).take(codes);
    let widths = widths.map(|o| number(doc, o)).collect::<Result<_, _>>()?;
    Ok((first, widths))
}

fn program_extent(doc: &Document, program: &Object) -> Option<(f64, f64)> {
    let stream = resolve(doc, program)?.as_stream().ok()?;
    let bytes = crate::pdf_utils::decompress_stream_or_raw(
        stream,
        crate::pdf_utils::MAX_AUX_DECOMPRESSED_BYTES,
    );
    let u16_at = |o: usize| {
        bytes
            .get(o..o + 2)
            .map(|b| u16::from_be_bytes([b[0], b[1]]))
    };
    let i16_at = |o: usize| u16_at(o).map(|v| v as i16);
    // sfnt only (TrueType 0x00010000, 'true', OpenType 'OTTO'); a bare CFF program has no hhea.
    if !matches!(bytes.get(0..4)?, [0, 1, 0, 0] | b"true" | b"OTTO") {
        return None;
    }
    let tables = u16_at(4)? as usize;
    let mut head = None;
    let mut hhea = None;
    let mut os2 = None;
    for i in 0..tables.min(512) {
        let entry = 12 + 16 * i;
        let tag = bytes.get(entry..entry + 4)?;
        let offset =
            u32::from_be_bytes(bytes.get(entry + 8..entry + 12)?.try_into().ok()?) as usize;
        match tag {
            b"head" => head = Some(offset),
            b"hhea" => hhea = Some(offset),
            b"OS/2" => os2 = Some(offset),
            _ => (),
        }
    }
    let units = u16_at(head? + 18)? as f64;
    // OS/2 fsSelection bit 7 (USE_TYPO_METRICS): sTypoAscender/sTypoDescender replace hhea.
    let typo = os2
        .filter(|&o| u16_at(o + 62).is_some_and(|f| f & 0x80 != 0))
        .and_then(|o| Some((i16_at(o + 68)? as f64, i16_at(o + 70)? as f64)));
    let (ascender, descender) = match typo {
        Some(t) => t,
        None => (i16_at(hhea? + 4)? as f64, i16_at(hhea? + 6)? as f64),
    };
    (units > 0. && ascender > descender)
        .then(|| (ascender * 1000. / units, descender * 1000. / units))
}
