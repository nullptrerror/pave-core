// Copyright 2026 Matias Miranda Noriega (NullPtrError)
// SPDX-License-Identifier: MPL-2.0

//! Content-stream walker extracting painted text runs, paths, images, shadings,
//! Form XObjects, marked-content stacks, and geometry from PDF pages.

use crate::cmap::{CMap, CMaps};
use crate::color::{space_from_resource, to_rgb, ColorReading, Space};
use crate::content_model::{ClipList, Mark, MarkList};
use crate::fasthash::{FastMap, FastSet};
use crate::font_values::{simple_widths, CidWidths, FontValues, VerticalWidths};
use crate::hooks::ColorHooks;
use crate::leafcode::{RecordBatch, RecordWriter};
use crate::models::Bounds;
use crate::page_budget::{self, PageShare};
use crate::pdf_utils::{get_str, ReadOnce, MAX_TEXT_BYTES};
use crate::standard_fonts::*;
use lopdf::{content::Operations, Dictionary, Document, Object, ObjectDamage, ObjectId};
use serde_json::{json, Value};
use std::cell::Cell;
use std::collections::BTreeMap;
use std::sync::Arc;

const MAX_DEPTH: usize = 64;
/// `/Parent` links followed up from a page: a page tree may be as deep as the document's
/// page count; a visited set prevents cycles.
const MAX_PAGE_TREE_DEPTH: usize = 1 << 16;
// Safety limits sized far beyond ordinary documents (e.g. map pages with tens of thousands of paths).
const MAX_ITEMS: usize = 20_000_000;
const OPERATION_LIMIT: &str = "content operation limit";
/// Different reasons kept for what a page's walk left out.
const MAX_REASONS: usize = 8;
const BYTE_LIMIT: &str = "decoded content byte limit";
/// Bytes of records kept for one page. Forms that draw each other and deeply nested marked
/// content multiply what a small file makes the walker keep.
const MAX_RECORD_BYTES: usize = 256 << 20;
const MAX_BYTES: usize = crate::pdf_utils::MAX_CONTENT_DECOMPRESSED_BYTES;
const CONTENTS_LIMIT: &str = "page content byte limit";
const PAGE_LIMIT: &str = "page content limit";
/// Estimated bytes for a point of the path that is being built: lists grow by doubling.
const PATH_POINT_BYTES: u64 = 150;
/// Estimated bytes for a point of a clip path, which is kept as JSON.
const CLIP_POINT_BYTES: u64 = 300;
/// Work for the colours of one page, as `Space::cost` counts it: about a quarter of a second. The
/// busiest of the pages in 12,188 files needs 173,439.
const MAX_COLOR_WORK: u64 = 1 << 26;
/// Dashes and gaps read of an ExtGState's `/D`. Real ones have up to 4.
const MAX_DASHES: usize = 1024;
/// Groups and operators evaluated of a visibility expression. Real ones have up to 10.
const MAX_VISIBILITY_ITEMS: usize = 10_000;
/// Graphics-state and marked-content nesting.
const MAX_NESTING: usize = 4096;
pub type Matrix = [f64; 6];
const IDENTITY: Matrix = [1., 0., 0., 1., 0., 0.];

/// How much larger a matrix makes things, on average.
fn scale_of(m: Matrix) -> f64 {
    (m[0] * m[3] - m[1] * m[2]).abs().sqrt()
}

pub(crate) fn error(e: impl std::fmt::Display) -> String {
    format!("SEMANTIC_PDF_INVALID: {e}")
}
/// Walk error for `Do` naming an XObject absent from `/Resources /XObject`.
const XOBJECT_MISSING: &str = "XObject not in the resources:";
/// Walk error for `Do` naming an XObject entry that is not a stream.
const XOBJECT_NOT_STREAM: &str = "XObject no stream:";
/// NUL is a white-space character (ISO 32000-1, Table 1), which lopdf's content parser
/// rejects; it is replaced by a space outside strings and inline image data, whose
/// bytes are kept (a NUL there is data, e.g. the high byte of a 2-byte code).
pub(crate) fn nul_as_whitespace(bytes: &[u8]) -> std::borrow::Cow<'_, [u8]> {
    if !bytes.contains(&0) {
        return std::borrow::Cow::Borrowed(bytes);
    }
    const LO: u64 = 0x0101_0101_0101_0101;
    const HI: u64 = 0x8080_8080_8080_8080;
    const PCT: u64 = 0x2525_2525_2525_2525; // '%'
    const LPAREN: u64 = 0x2828_2828_2828_2828; // '('
    const LT: u64 = 0x3C3C_3C3C_3C3C_3C3C; // '<'
    const CAP_I: u64 = 0x4949_4949_4949_4949; // 'I'
    const CAP_E: u64 = 0x4545_4545_4545_4545; // 'E'
    #[inline(always)]
    fn any_zero_byte(w: u64) -> bool {
        (w.wrapping_sub(LO) & !w & HI) != 0
    }
    let delimiter = |b: u8| b"()<>[]{}/%".contains(&b) || b.is_ascii_whitespace() || b == 0;
    let mut out: Option<Vec<u8>> = None;
    let mut i = 0;
    let len = bytes.len();
    while i < len {
        // Skip 8-byte runs containing none of {NUL, '%', '(', '<', 'I'}.
        while i + 8 <= len {
            let w = u64::from_ne_bytes(bytes[i..i + 8].try_into().unwrap());
            if !any_zero_byte(w)
                && !any_zero_byte(w ^ PCT)
                && !any_zero_byte(w ^ LPAREN)
                && !any_zero_byte(w ^ LT)
                && !any_zero_byte(w ^ CAP_I)
            {
                i += 8;
            } else {
                break;
            }
        }
        if i >= len {
            break;
        }
        match bytes[i] {
            0 => {
                let buf = out.get_or_insert_with(|| bytes.to_vec());
                buf[i] = b' ';
                i += 1;
            }
            b'%' => {
                while i < len && bytes[i] != b'\n' && bytes[i] != b'\r' {
                    i += 1;
                }
            }
            b'(' => {
                let mut depth = 0usize;
                while i < len {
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
            b'<' if bytes.get(i + 1) != Some(&b'<') => {
                while i < len && bytes[i] != b'>' {
                    i += 1;
                }
                i += 1;
            }
            b'I' if bytes.get(i + 1) == Some(&b'D')
                && (i == 0 || delimiter(bytes[i - 1]))
                && bytes.get(i + 2).is_none_or(|&b| delimiter(b)) =>
            {
                // Inline image data runs to the first "EI" bounded by white space or an
                // explicit filter end-of-data marker (`0xFF 0xD9` for DCT, `~>` for A85).
                i += 3;
                let swar_limit = len.saturating_sub(2);
                let mut found = false;
                let is_ei_at = |pos: usize| -> bool {
                    bytes.get(pos + 1) == Some(&b'I')
                        && bytes.get(pos + 2).is_none_or(|&b| delimiter(b))
                        && (bytes[pos - 1].is_ascii_whitespace()
                            || (pos >= 2 && matches!(&bytes[pos - 2..pos], b"\xFF\xD9" | b"~>")))
                };
                while i + 8 <= swar_limit {
                    let w = u64::from_le_bytes(bytes[i..i + 8].try_into().unwrap());
                    let x = w ^ CAP_E;
                    let mut mask = x.wrapping_sub(LO) & !x & HI;
                    while mask != 0 {
                        let pos = i + (mask.trailing_zeros() as usize >> 3);
                        if is_ei_at(pos) {
                            i = pos;
                            found = true;
                            break;
                        }
                        mask &= mask - 1;
                    }
                    if found {
                        break;
                    }
                    i += 8;
                }
                if !found {
                    let tail_limit = len.saturating_sub(1);
                    while i < tail_limit && !(bytes[i] == b'E' && is_ei_at(i)) {
                        i += 1;
                    }
                }
            }
            _ => i += 1,
        }
    }
    match out {
        Some(buf) => std::borrow::Cow::Owned(buf),
        None => std::borrow::Cow::Borrowed(bytes),
    }
}
fn resolve<'a>(doc: &'a Document, object: &'a Object) -> Result<&'a Object, String> {
    let Object::Reference(first) = *object else {
        return Ok(object);
    };
    let mut value = doc.get_object(first).map_err(error)?;
    if !matches!(value, Object::Reference(_)) {
        return Ok(value);
    }
    let mut seen = FastSet::default();
    seen.insert(first);
    while let Object::Reference(id) = value {
        if seen.len() >= MAX_DEPTH || !seen.insert(*id) {
            return Err(error("cyclic or deep reference"));
        }
        value = doc.get_object(*id).map_err(error)?;
    }
    Ok(value)
}
fn dict<'a>(doc: &'a Document, object: &'a Object) -> Result<&'a Dictionary, String> {
    resolve(doc, object)?.as_dict().map_err(error)
}
fn object_id(value: &Object) -> Option<String> {
    value.as_reference().ok().map(|(n, g)| format!("{n}:{g}"))
}
fn name(d: &Dictionary, key: &[u8]) -> Option<String> {
    d.get(key)
        .ok()?
        .as_name()
        .ok()
        .map(|n| String::from_utf8_lossy(n).into_owned())
}
fn resolved_name(doc: &Document, d: &Dictionary, key: &[u8]) -> Option<String> {
    d.get(key)
        .ok()
        .and_then(|o| resolve(doc, o).ok())
        .and_then(|o| o.as_name().ok())
        .map(|n| String::from_utf8_lossy(n).into_owned())
}

/// A value as leaves keep it, to be written once and copied into each of them.
fn encoded(value: &Value) -> std::rc::Rc<[u8]> {
    let mut bytes = Vec::new();
    crate::leafcode::encode(value, &mut bytes);
    bytes.into()
}

/// The font that a text leaf is shown in: its names and its weight.
fn font_metadata(
    doc: &Document,
    resources: &Dictionary,
    resource_name: Option<&str>,
) -> Result<Value, String> {
    let Some(resource_name) = resource_name else {
        return Ok(Value::Null);
    };
    let Some(font_object) = resources
        .get_opt(b"Font")
        .map(|o| dict(doc, o))
        .transpose()?
        .and_then(|fonts| fonts.get(resource_name.as_bytes()).ok())
    else {
        return Ok(Value::Null);
    };
    font_object_metadata(doc, font_object, Some(resource_name))
}

fn font_object_metadata(
    doc: &Document,
    font_object: &Object,
    resource_name: Option<&str>,
) -> Result<Value, String> {
    let font = dict(doc, font_object)?;
    let subtype = resolved_name(doc, font, b"Subtype");
    let descendant_object = if subtype.as_deref() == Some("Type0") {
        font.get_opt(b"DescendantFonts")
            .map(|o| resolve(doc, o).and_then(|o| o.as_array().map_err(error)))
            .transpose()?
            .and_then(|a| a.first())
    } else {
        None
    };
    let metrics_font = descendant_object
        .map(|o| dict(doc, o))
        .transpose()?
        .unwrap_or(font);
    let descriptor_object = metrics_font.get_opt(b"FontDescriptor");
    let descriptor = descriptor_object.map(|o| dict(doc, o)).transpose()?;
    Ok(json!({
        "resourceName": resource_name,
        "objectId": object_id(font_object),
        "subtype": subtype,
        "baseFontName": resolved_name(doc, font, b"BaseFont"),
        "descendantBaseFontName": resolved_name(doc, metrics_font, b"BaseFont"),
        "fontDescriptorObjectId": descriptor_object.and_then(object_id),
        "fontName": descriptor.and_then(|d| resolved_name(doc, d, b"FontName")),
        "fontWeight": descriptor
            .and_then(|d| d.get_opt(b"FontWeight"))
            .and_then(|weight| number(doc, weight).ok()),
    }))
}
/// Glyph advances and vertical extent declared by a font dictionary.
#[derive(Clone)]
struct FontWidths {
    two_byte: bool,
    cmap: Arc<CMap>,
    first_char: i64,
    widths: Vec<f64>,
    cid_widths: CidWidths,
    missing: f64,
    ascent: f64,
    descent: f64,
    writing: Option<VerticalMetrics>,
}
/// Vertical writing metrics for WMode 1 composite fonts (ISO 32000-1, 9.7.4.3):
/// `/DW2` `(vy, w1y)` defaulting to `[880 -1000]`, and `/W2` by CID.
#[derive(Clone, Default)]
struct VerticalMetrics {
    dw2: (f64, f64),
    w2: VerticalWidths,
}
impl FontWidths {
    /// Advance of a character code (composite fonts: of the CID the Encoding CMap maps it to).
    fn width(&self, code: u32, length: usize) -> f64 {
        if self.two_byte {
            return self.cid_widths.get(self.cid(code, length));
        }
        i64::from(code)
            .checked_sub(self.first_char)
            .and_then(|i| self.widths.get(usize::try_from(i).ok()?))
            .copied()
            .unwrap_or(self.missing)
    }
    fn cid(&self, code: u32, length: usize) -> u32 {
        self.cmap.cid(code, length)
    }
    /// `(code, byte length)` of each character code of a string.
    fn codes(&self, bytes: &[u8]) -> Vec<(u32, usize)> {
        let mut codes = Vec::new();
        self.codes_into(bytes, &mut codes);
        codes
    }
    /// `codes` into `codes` (cleared first), reusing allocation across strings.
    fn codes_into(&self, bytes: &[u8], codes: &mut Vec<(u32, usize)>) {
        codes.clear();
        if !self.two_byte {
            return codes.extend(bytes.iter().map(|&b| (b as u32, 1)));
        }
        if self.cmap.is_identity() {
            codes.reserve(bytes.len() / 2);
            let mut i = 0;
            while i + 1 < bytes.len() {
                codes.push((((bytes[i] as u32) << 8) | bytes[i + 1] as u32, 2));
                i += 2;
            }
            return;
        }
        let mut i = 0;
        while i < bytes.len() {
            let (length, matched) = crate::text::match_codespace(&self.cmap.codespace, &bytes[i..]);
            // ISO 32000-1, 9.7.6.2: a trailing byte shorter than the matched/partial codespace
            // code length cannot form a valid composite character code; stop decoding cleanly.
            if bytes.len() - i < length {
                break;
            }
            let code = bytes[i..i + length]
                .iter()
                .fold(0u32, |acc, b| (acc << 8) | *b as u32);
            // Unmatched codespace sequences use length 0 so `cid()` yields `.notdef` (CID 0)
            // without accidentally hitting out-of-codespace `cidchar` entries or `Tw` spacing.
            codes.push((code, if matched { length } else { 0 }));
            i += length;
        }
    }
}
/// The widths of the font a font resource names (test helper).
#[cfg(test)]
fn font_widths(
    doc: &Document,
    resources: &Dictionary,
    resource_name: Option<&str>,
) -> Result<Option<FontWidths>, String> {
    let Some(font_object) = font_resource(doc, resources, resource_name)? else {
        return Ok(None);
    };
    font_object_widths(doc, font_object, &FontValues::default())
}
/// The font object a font resource names (`None`: no such resource).
fn font_resource<'d>(
    doc: &'d Document,
    resources: &'d Dictionary,
    resource_name: Option<&str>,
) -> Result<Option<&'d Object>, String> {
    let Some(resource_name) = resource_name else {
        return Ok(None);
    };
    Ok(resources
        .get_opt(b"Font")
        .map(|o| dict(doc, o))
        .transpose()?
        .and_then(|fonts| fonts.get(resource_name.as_bytes()).ok()))
}
/// A composite font's Encoding CMap; `None` if it has none that is known.
fn composite_cmap(
    doc: &Document,
    font: &Dictionary,
    cmaps: &CMaps,
) -> Result<Option<Arc<CMap>>, String> {
    let adobe = |n: &[u8]| std::str::from_utf8(n).ok().and_then(crate::cjk::predefined);
    Ok(
        match font
            .get_opt(b"Encoding")
            .map(|o| resolve(doc, o))
            .transpose()?
        {
            Some(Object::Name(n))
                if n.as_slice() == b"Identity-H" || n.as_slice() == b"Identity-V" =>
            {
                Some(Arc::new(CMap::identity()))
            }
            Some(Object::Name(n)) => adobe(n).map(|cmap| Arc::new(CMap::predefined(cmap))),
            Some(Object::Stream(_)) => cmaps.embedded(doc, font, b"Encoding"),
            _ => None,
        },
    )
}
/// Finds the CID for a character code of a composite font, 0 if the Encoding CMap has none.
/// `None` if the font has no Encoding CMap that is known and can be read.
pub(crate) fn cid_finder(
    doc: &Document,
    font: &Dictionary,
    cmaps: &CMaps,
) -> Option<impl Fn(u32) -> u32> {
    let cmap = composite_cmap(doc, font, cmaps).ok()?;
    let cmap = cmap.filter(|cmap| cmap.readable)?;
    Some(move |code: u32| {
        let ranges = cmap.codespace.iter();
        ranges
            .filter(|&&(_, low, high)| (low..=high).contains(&code))
            .map(|&(length, ..)| cmap.cid(code, length))
            .find(|&cid| cid != 0)
            .unwrap_or(0)
    })
}
/// `font_widths` of a font object.
fn font_object_widths(
    doc: &Document,
    font_object: &Object,
    values: &FontValues,
) -> Result<Option<FontWidths>, String> {
    let font = dict(doc, font_object)?;
    let subtype = resolved_name(doc, font, b"Subtype");
    // Type3 font metrics: /Widths in 1/1000 em, codes outside FirstChar..LastChar use MissingWidth,
    // vertical extent from descriptor Ascent/Descent when non-zero else FontBBox (ury, lly).
    if subtype.as_deref() == Some("Type3") {
        let Ok(widths) = font.get(b"Widths") else {
            return Ok(None);
        };
        let first_char = font
            .get_opt(b"FirstChar")
            .map(|o| number(doc, o))
            .transpose()?
            .unwrap_or(0.) as i64;
        let last_char = font.get_opt(b"LastChar").map(|o| number(doc, o));
        let count = last_char.transpose()?.map_or(usize::MAX, |last| {
            let count = (last as i64).saturating_sub(first_char).saturating_add(1);
            usize::try_from(count).unwrap_or(0)
        });
        let (first_char, widths) = simple_widths(doc, widths, first_char, count)?;
        let descriptor = font
            .get_opt(b"FontDescriptor")
            .and_then(|o| dict(doc, o).ok());
        let metric = |key: &[u8]| {
            descriptor
                .and_then(|d| d.get(key).ok())
                .and_then(|o| number(doc, o).ok())
        };
        let missing = metric(b"MissingWidth").unwrap_or(0.);
        let (ascent, descent) = match (metric(b"Ascent"), metric(b"Descent")) {
            (Some(a), Some(d)) if a.abs() >= 1e-4 && d.abs() >= 1e-4 => (a, d),
            _ => font
                .get_opt(b"FontBBox")
                .and_then(|o| numbers::<4>(doc, o).ok())
                .map_or((0., 0.), |b| (b[3], b[1])),
        };
        return Ok(Some(FontWidths {
            two_byte: false,
            cmap: Arc::default(),
            first_char,
            widths,
            cid_widths: CidWidths::default(),
            missing,
            ascent,
            descent,
            writing: None,
        }));
    }
    let two_byte = subtype.as_deref() == Some("Type0");
    let mut cmap = Arc::default();
    let mut metrics_id = None;
    let metrics_font = if two_byte {
        let Some(found) = composite_cmap(doc, font, &values.cmaps)? else {
            return Ok(None);
        };
        cmap = found;
        let Some(descendant) = font
            .get_opt(b"DescendantFonts")
            .map(|o| resolve(doc, o).and_then(|o| o.as_array().map_err(error)))
            .transpose()?
            .and_then(|a| a.first())
        else {
            return Ok(None);
        };
        metrics_id = descendant.as_reference().ok();
        dict(doc, descendant)?
    } else {
        font
    };
    let descriptor = metrics_font
        .get_opt(b"FontDescriptor")
        .map(|o| dict(doc, o))
        .transpose()?;
    let metric = |key: &[u8]| {
        descriptor
            .and_then(|d| d.get(key).ok())
            .map(|o| number(doc, o))
            .transpose()
    };
    // A simple font without /Widths uses the standard 14 AFM metrics.
    let standard = if !two_byte && !font.has(b"Widths") {
        let Some(index) =
            resolved_name(doc, font, b"BaseFont").and_then(|name| standard_font(&name))
        else {
            return Ok(None);
        };
        Some(index)
    } else {
        None
    };
    // Vertical metrics: embedded TrueType/OpenType hhea/OS2 first, then descriptor Ascent/Descent,
    // then FontBBox, and finally standard-14 AFM FontBBox.
    let embedded = descriptor.and_then(|d| {
        let subtype = resolved_name(doc, metrics_font, b"Subtype");
        values.embedded_extent(doc, d, subtype.as_deref())
    });
    let raw_bbox = descriptor
        .and_then(|d| d.get_opt(b"FontBBox"))
        .map(|o| numbers::<4>(doc, o))
        .transpose()?;
    let bbox = raw_bbox.filter(|b| b[3] > b[1]);
    let embedded = match embedded {
        Some((a, d)) if a == 0. || d == 0. => Some(bbox.map_or((a, d), |b| (b[3], b[1]))),
        other => other,
    };
    let (decl_ascent, decl_descent) = (metric(b"Ascent")?, metric(b"Descent")?);
    let (ascent, descent) = match (embedded, decl_ascent, decl_descent) {
        (Some(metrics), _, _) => metrics,
        (None, Some(a), Some(d)) if a > d && d != 0. && a != 0. => (a, d),
        _ => match bbox {
            Some(b) => (b[3], b[1]),
            None => match standard.or_else(|| {
                if two_byte {
                    None
                } else {
                    resolved_name(doc, font, b"BaseFont").and_then(|name| standard_font(&name))
                }
            }) {
                Some(index) => (STANDARD_BBOX[index][3], STANDARD_BBOX[index][1]),
                // ISO 32000-1 Table 122 / 9.4.4: keep explicit Ascent/Descent (including
                // degenerate zero-height descriptors such as Ascent=0, Descent=0) so
                // horizontal glyph widths and baseline bounding boxes are preserved.
                None => match (decl_ascent, decl_descent, raw_bbox) {
                    (Some(a), Some(d), _) if a >= d => (a, d),
                    (_, _, Some(b)) if b[3] >= b[1] => (b[3], b[1]),
                    _ => return Ok(None),
                },
            },
        },
    };
    let mut result = FontWidths {
        two_byte,
        cmap,
        first_char: 0,
        widths: Vec::new(),
        cid_widths: CidWidths::default(),
        missing: 0.,
        ascent,
        descent,
        writing: None,
    };
    if two_byte && writes_vertically(doc, font, &result.cmap)? {
        let dw2 = metrics_font.get_opt(b"DW2").map(|o| numbers::<2>(doc, o));
        result.writing = Some(VerticalMetrics {
            dw2: dw2
                .and_then(Result::ok)
                .map_or((880., -1000.), |d| (d[0], d[1])),
            w2: values.vertical_widths(doc, metrics_id, metrics_font),
        });
    }
    if two_byte {
        result.cid_widths = values.cid_widths(doc, metrics_id, metrics_font)?;
    } else {
        if let Some(index) = standard {
            result.widths = standard_widths(doc, font, index)?;
            return Ok(Some(result));
        }
        let Ok(widths) = font.get(b"Widths") else {
            return Ok(None);
        };
        let first_char = font.get_opt(b"FirstChar").map(|o| number(doc, o));
        let first_char = first_char.transpose()?.unwrap_or(0.) as i64;
        (result.first_char, result.widths) = simple_widths(doc, widths, first_char, usize::MAX)?;
        result.missing = metric(b"MissingWidth")?.unwrap_or(0.);
    }
    Ok(Some(result))
}
/// Whether a composite font's Encoding CMap writes vertically: `Identity-V`, an Adobe CMap named
/// `-V`, or an embedded CMap with `/WMode 1` (in its dictionary or program).
fn writes_vertically(doc: &Document, font: &Dictionary, cmap: &CMap) -> Result<bool, String> {
    let encoding = font.get_opt(b"Encoding").map(|o| resolve(doc, o));
    Ok(match encoding.transpose()? {
        Some(Object::Name(n)) => {
            n.as_slice() == b"Identity-V"
                || (n.ends_with(b"-V")
                    && std::str::from_utf8(n)
                        .ok()
                        .and_then(crate::cjk::predefined)
                        .is_some())
        }
        Some(Object::Stream(s)) => match s.dict.get_opt(b"WMode") {
            Some(declared) => number(doc, declared)? == 1.,
            None => cmap.writing_mode == Some(1),
        },
        _ => false,
    })
}
/// Standard 14 font index for a BaseFont, via PDF.js alias normalization (e.g. Arial -> Helvetica).
fn standard_font(base_font: &str) -> Option<usize> {
    let name = base_font
        .split_once('+')
        .filter(|(prefix, _)| prefix.len() == 6)
        .map_or(base_font, |(_, rest)| rest);
    let name: String = name
        .chars()
        .filter(|c| *c != ' ')
        .map(|c| if c == ',' || c == '_' { '-' } else { c })
        .collect();
    STANDARD_FONTS.iter().position(|f| *f == name).or_else(|| {
        STANDARD_ALIASES
            .binary_search_by(|(alias, _)| alias.cmp(&name.as_str()))
            .ok()
            .map(|i| STANDARD_ALIASES[i].1 as usize)
    })
}
/// Per-code AFM widths of a standard 14 font without `/Widths`, by glyph name (ISO 32000-1,
/// 9.6.2.2 and Annex D).
fn standard_widths(doc: &Document, font: &Dictionary, index: usize) -> Result<Vec<f64>, String> {
    let name = STANDARD_FONTS[index];
    let pick = |n: &[u8]| match n {
        b"StandardEncoding" => Some(&STANDARD_ENCODING),
        b"WinAnsiEncoding" => Some(&WIN_ANSI_ENCODING),
        b"MacRomanEncoding" => Some(&MAC_ROMAN_ENCODING),
        _ => None,
    };
    let (base, names) = match font
        .get_opt(b"Encoding")
        .map(|o| resolve(doc, o))
        .transpose()?
    {
        Some(Object::Name(n)) => (pick(n), None),
        Some(Object::Dictionary(d)) => (
            d.get_opt(b"BaseEncoding")
                .and_then(|o| o.as_name().ok())
                .and_then(pick),
            Some(crate::pdf_utils::differences(doc, d)),
        ),
        _ => (None, None),
    };
    let builtin = match name {
        "Symbol" => &SYMBOL_SET_ENCODING,
        "ZapfDingbats" => &ZAPF_DINGBATS_ENCODING,
        _ if resolved_name(doc, font, b"Subtype").as_deref() == Some("TrueType") => {
            &WIN_ANSI_ENCODING
        }
        _ => &STANDARD_ENCODING,
    };
    let mut glyphs: Vec<String> = base
        .unwrap_or(builtin)
        .iter()
        .map(|g| g.to_string())
        .collect();
    for (code, name) in names.into_iter().flatten() {
        glyphs[code] = String::from_utf8_lossy(name).into_owned();
    }
    let font_index = index as u8;
    let width = |glyph: &str| -> f64 {
        if glyph.is_empty() {
            return 0.;
        }
        let find =
            |g: &str| crate::standard_tables::lookup_standard_width(font_index, g).map(f64::from);
        find("*").or_else(|| find(glyph)).unwrap_or(0.)
    };
    Ok(glyphs.iter().map(|g| width(g)).collect())
}
/// The boxes of the runs of a show operator and of their glyphs in device space are appended
/// directly into `TextGeometry`, returning the updated text matrix.
#[inline]
fn push_finite_glyph_rect(out: &mut Vec<crate::models::Bounds>, r: [f64; 4]) {
    if r[0].is_finite() && r[1].is_finite() && r[2].is_finite() && r[3].is_finite() {
        out.push(crate::models::Bounds::new(r[0], r[1], r[2], r[3]));
    }
}

/// Single-pass 4-point bounding box matching `bbox(&[c0, c1, c2, c3]).unwrap()` bit-for-bit.
#[inline]
fn bbox4(c0: [f64; 2], c1: [f64; 2], c2: [f64; 2], c3: [f64; 2]) -> [f64; 4] {
    [
        c0[0].min(c1[0]).min(c2[0]).min(c3[0]),
        c0[1].min(c1[1]).min(c2[1]).min(c3[1]),
        c0[0].max(c1[0]).max(c2[0]).max(c3[0]),
        c0[1].max(c1[1]).max(c2[1]).max(c3[1]),
    ]
}

/// Extends an optional running bounding box with a single point, bit-identical to `bbox()`.
#[inline]
fn extend_bbox(box_opt: &mut Option<[f64; 4]>, p: [f64; 2]) {
    *box_opt = Some(match *box_opt {
        Some(b) => [
            b[0].min(p[0]),
            b[1].min(p[1]),
            b[2].max(p[0]),
            b[3].max(p[1]),
        ],
        None => [p[0], p[1], p[0], p[1]],
    });
}

/// Appends the boxes of a show operator (one run per non-empty string) directly into `geom`,
/// returning the updated text matrix.
fn glyph_cells_into(
    font: &FontWidths,
    show: &Object,
    state: &State,
    codes: &mut Vec<(u32, usize)>,
    leaf_index: usize,
    geom: &mut TextGeometry,
) -> Result<Matrix, String> {
    if let Some(writing) = &font.writing {
        return vertical_glyph_cells_into(font, writing, show, state, leaf_index, geom);
    }
    let mark = geom.mark();
    let (size, scale) = (state.font_size, state.horizontal_scale);
    let (bottom, top) = (
        state.rise + font.descent / 1000. * size,
        state.rise + font.ascent / 1000. * size,
    );
    let ctm_axis_aligned = state.ctm[1] == 0.0
        && state.ctm[2] == 0.0
        && bottom.is_finite()
        && top.is_finite()
        && state.ctm.iter().all(|v| v.is_finite());
    let mut tm = state.text_matrix;
    let mut orig_run_count = 0usize;

    let mut run_string = |bytes: &[u8], tm: &mut Matrix, fold: Option<f64>| {
        let run_idx = orig_run_count;
        orig_run_count += 1;
        font.codes_into(bytes, codes);
        let start = *tm;
        let (mut widths, mut t, mut count, mut spaces) = (0., 0., 0., 0.);
        let mut wide_spaces = 0.;
        let bm2 = start[2] * bottom;
        let bm3 = start[3] * bottom;
        let tm2 = start[2] * top;
        let tm3 = start[3] * top;

        let glyph_before = geom.glyph_rects.len();
        let mut has_glyph = false;
        let mut first_t0 = 0.0;
        let mut last_t1 = 0.0;

        if codes.is_empty() && !bytes.is_empty() && font.two_byte {
            let w = -state.char_space * scale;
            let p0 = point(start, 0., bottom);
            let p1 = point(start, w, bottom);
            let p2 = point(start, w, top);
            let p3 = point(start, 0., top);
            push_finite_glyph_rect(
                &mut geom.glyph_rects,
                bbox4(
                    point(state.ctm, p0[0], p0[1]),
                    point(state.ctm, p1[0], p1[1]),
                    point(state.ctm, p2[0], p2[1]),
                    point(state.ctm, p3[0], p3[1]),
                ),
            );
            has_glyph = true;
            first_t0 = 0.0;
            last_t1 = w;
        }
        let fast_axis = ctm_axis_aligned
            && start[1] == 0.0
            && start[2] == 0.0
            && start.iter().all(|v| v.is_finite());
        if fast_axis {
            let y_bot = state.ctm[3] * (bm3 + start[5]) + state.ctm[5];
            let y_top = state.ctm[3] * (tm3 + start[5]) + state.ctm[5];
            let min_y = y_bot.min(y_top);
            let max_y = y_bot.max(y_top);
            let y_ok = min_y.is_finite() && max_y.is_finite();
            for &(code, length) in codes.iter() {
                let w_units = font.width(code, length);
                let w_em = w_units / 1000.;
                let w_scaled = w_em * size;
                let advance = w_scaled * scale;
                let t0 = t;
                let t1 = t + advance;
                if y_ok {
                    let x0 = state.ctm[0] * (start[0] * t0 + start[4]) + state.ctm[4];
                    let x1 = state.ctm[0] * (start[0] * t1 + start[4]) + state.ctm[4];
                    if x0.is_finite() && x1.is_finite() {
                        geom.glyph_rects.push(crate::models::Bounds::new(
                            x0.min(x1),
                            min_y,
                            x0.max(x1),
                            max_y,
                        ));
                    }
                }
                if !has_glyph {
                    first_t0 = t;
                    has_glyph = true;
                }
                last_t1 = t + advance + wide_spaces * state.word_space * scale;
                if length != 1 && code == 32 {
                    wide_spaces += 1.;
                }
                let word = if length == 1 && code == 32 {
                    state.word_space
                } else {
                    0.
                };
                t += (w_scaled + state.char_space + word) * scale;
                widths += w_em;
                count += 1.;
                if length == 1 && code == 32 {
                    spaces += 1.;
                }
            }
        } else {
            for &(code, length) in codes.iter() {
                let w_units = font.width(code, length);
                let w_em = w_units / 1000.;
                let w_scaled = w_em * size;
                let advance = w_scaled * scale;
                let t0 = t;
                let t1 = t + advance;
                let p0 = [
                    start[0] * t0 + bm2 + start[4],
                    start[1] * t0 + bm3 + start[5],
                ];
                let p1 = [
                    start[0] * t1 + bm2 + start[4],
                    start[1] * t1 + bm3 + start[5],
                ];
                let p2 = [
                    start[0] * t1 + tm2 + start[4],
                    start[1] * t1 + tm3 + start[5],
                ];
                let p3 = [
                    start[0] * t0 + tm2 + start[4],
                    start[1] * t0 + tm3 + start[5],
                ];
                push_finite_glyph_rect(
                    &mut geom.glyph_rects,
                    bbox4(
                        point(state.ctm, p0[0], p0[1]),
                        point(state.ctm, p1[0], p1[1]),
                        point(state.ctm, p2[0], p2[1]),
                        point(state.ctm, p3[0], p3[1]),
                    ),
                );
                if !has_glyph {
                    first_t0 = t;
                    has_glyph = true;
                }
                last_t1 = t + advance + wide_spaces * state.word_space * scale;
                if length != 1 && code == 32 {
                    wide_spaces += 1.;
                }
                let word = if length == 1 && code == 32 {
                    state.word_space
                } else {
                    0.
                };
                t += (w_scaled + state.char_space + word) * scale;
                widths += w_em;
                count += 1.;
                if length == 1 && code == 32 {
                    spaces += 1.;
                }
            }
        }
        let tx = ((widths - fold.unwrap_or(0.) / 1000.) * size
            + count * state.char_space
            + spaces * state.word_space)
            * state.tz
            / 100.;
        *tm = [
            start[0],
            start[1],
            start[2],
            start[3],
            tx * start[0] + start[4],
            tx * start[1] + start[5],
        ];
        if has_glyph {
            let m = multiply(state.ctm, start);
            geom.run_rects.push(bbox4(
                point(m, first_t0, bottom),
                point(m, last_t1, bottom),
                point(m, last_t1, top),
                point(m, first_t0, top),
            ));
            geom.glyph_ends
                .push((geom.glyph_rects.len() - mark.glyph_start as usize) as u32);
            geom.kept.push(run_idx as u32);
        } else {
            geom.glyph_rects.truncate(glyph_before);
        }
    };

    let result: Result<(), String> = (|| {
        match show {
            Object::String(bytes, _) => {
                run_string(bytes, &mut tm, None);
            }
            Object::Array(items) => {
                let number = |o: &Object| o.as_float().ok().map(decimal);
                let numbers = |from: usize| -> f64 {
                    let mut sum = 0.;
                    for o in &items[from..] {
                        if matches!(o, Object::String(..)) {
                            break;
                        }
                        sum += number(o).unwrap_or(0.);
                    }
                    sum
                };
                let after_string = |k: usize| {
                    k > 0 && matches!(&items[k - 1], Object::String(b, _) if !b.is_empty())
                };
                for (k, item) in items.iter().enumerate() {
                    match item {
                        Object::String(bytes, _) => {
                            let fold = if bytes.is_empty()
                                || !matches!(
                                    items.get(k + 1),
                                    Some(Object::Integer(_) | Object::Real(_))
                                ) {
                                None
                            } else {
                                Some(numbers(k + 1))
                            };
                            run_string(bytes, &mut tm, fold);
                        }
                        Object::Integer(_) | Object::Real(_) => {
                            let _ = decimal(item.as_float().map_err(error)?);
                            if !after_string(k)
                                && !(k > 0
                                    && matches!(
                                        &items[k - 1],
                                        Object::Integer(_) | Object::Real(_)
                                    ))
                            {
                                let tx = ((0. - numbers(k) / 1000.) * size
                                    + 0. * state.char_space
                                    + 0. * state.word_space)
                                    * state.tz
                                    / 100.;
                                tm = [
                                    tm[0],
                                    tm[1],
                                    tm[2],
                                    tm[3],
                                    tx * tm[0] + tm[4],
                                    tx * tm[1] + tm[5],
                                ];
                            }
                        }
                        _ => {}
                    }
                }
            }
            _ => return Err(error("invalid text show string")),
        }
        Ok(())
    })();
    if let Err(err) = result {
        geom.rollback(mark);
        return Err(err);
    }
    geom.finish_leaf(leaf_index, mark, orig_run_count);
    Ok(tm)
}

/// `glyph_cells_into` for a font that writes vertically (ISO 32000-1, 9.7.4.3): each glyph's box
/// lies around its vertical origin (x from -vx to w0 - vx, horizontal scaling applied; y from
/// Descent - vy to Ascent - vy, plus the rise), and the origin moves by ty = w1y Tfs / 1000 +
/// Tc (+ Tw for the single-byte code 32); a TJ number moves it by -n Tfs / 1000. The box of a run
/// is as wide as its widest glyph.
fn vertical_glyph_cells_into(
    font: &FontWidths,
    writing: &VerticalMetrics,
    show: &Object,
    state: &State,
    leaf_index: usize,
    geom: &mut TextGeometry,
) -> Result<Matrix, String> {
    let mark = geom.mark();
    let (s, scale) = (state.font_size / 1000., state.horizontal_scale);
    let mut tm = state.text_matrix;
    let mut run_count = 0usize;
    let mut string = |bytes: &[u8], tm: &mut Matrix| {
        let start = *tm;
        let to_device = multiply(state.ctm, start);
        let cell = |x0: f64, x1: f64, y0: f64, y1: f64| {
            bbox4(
                point(to_device, x0, y0),
                point(to_device, x1, y0),
                point(to_device, x1, y1),
                point(to_device, x0, y1),
            )
        };
        let glyph_before = geom.glyph_rects.len();
        let mut around: Option<[f64; 4]> = None;
        let mut t = 0.;
        for (code, length) in font.codes(bytes) {
            let w0 = font.width(code, length);
            let [w1, vx, vy] = (writing.w2.get(font.cid(code, length))).unwrap_or([
                writing.dw2.1,
                w0 / 2.,
                writing.dw2.0,
            ]);
            let (x0, x1) = (-vx * s * scale, (w0 - vx) * s * scale);
            let (y0, y1) = (
                (font.descent - vy) * s + state.rise - t,
                (font.ascent - vy) * s + state.rise - t,
            );
            push_finite_glyph_rect(&mut geom.glyph_rects, cell(x0, x1, y0, y1));
            // From the first glyph to the last, in the direction of the text.
            around = Some(match around {
                Some([left, right, _, top]) => [left.min(x0), right.max(x1), y0, top],
                None => [x0, x1, y0, y1],
            });
            let word = if length == 1 && code == 32 {
                state.word_space
            } else {
                0.
            };
            t -= w1 * s + state.char_space + word;
        }
        *tm = [
            start[0],
            start[1],
            start[2],
            start[3],
            -t * start[2] + start[4],
            -t * start[3] + start[5],
        ];
        if let Some([left, right, bottom, top]) = around {
            geom.run_rects.push(cell(left, right, bottom, top));
            geom.glyph_ends
                .push((geom.glyph_rects.len() - mark.glyph_start as usize) as u32);
            geom.kept.push(run_count as u32);
        } else {
            geom.glyph_rects.truncate(glyph_before);
        }
        run_count += 1;
    };
    let result: Result<(), String> = (|| {
        match show {
            Object::String(bytes, _) => string(bytes, &mut tm),
            Object::Array(items) => {
                for item in items {
                    match item {
                        Object::String(bytes, _) => string(bytes, &mut tm),
                        Object::Integer(_) | Object::Real(_) => {
                            let n = decimal(item.as_float().map_err(error)?);
                            let ty = -n / 1000. * state.font_size;
                            tm[4] += ty * tm[2];
                            tm[5] += ty * tm[3];
                        }
                        _ => {}
                    }
                }
            }
            _ => return Err(error("invalid text show string")),
        }
        Ok(())
    })();
    if let Err(err) = result {
        geom.rollback(mark);
        return Err(err);
    }
    geom.finish_leaf(leaf_index, mark, run_count);
    Ok(tm)
}
/// Preserves parsed `f64` PDF real values without `f32` truncation.
pub fn decimal(value: f64) -> f64 {
    value
}

/// Expected PDF operand type in ISO 32000-1 Annex A operator validation.
#[derive(Clone, Copy)]
enum Operand {
    Number,
    Integer,
    Name,
    Str,
    Array,
    Any,
}

impl Operand {
    fn accepts(self, value: &Object) -> bool {
        match self {
            Operand::Number => matches!(value, Object::Integer(_) | Object::Real(_)),
            Operand::Integer => matches!(value, Object::Integer(_)),
            Operand::Name => matches!(value, Object::Name(_)),
            Operand::Str => matches!(value, Object::String(..)),
            Operand::Array => matches!(value, Object::Array(_)),
            Operand::Any => true,
        }
    }
    fn type_name(self) -> &'static str {
        match self {
            Operand::Number => "number",
            Operand::Integer => "integer",
            Operand::Name => "name",
            Operand::Str => "string",
            Operand::Array => "array",
            Operand::Any => "",
        }
    }
}

/// Validates operator operand count and types per ISO 32000-1 Annex A.
fn operand_violation(operator: &str, operands: &[Object]) -> Option<String> {
    use Operand::*;
    let kinds: &[Operand] = match operator {
        "b" | "B" | "b*" | "B*" | "BT" | "BX" | "EMC" | "ET" | "EX" | "f" | "F" | "f*" | "h"
        | "n" | "q" | "Q" | "s" | "S" | "T*" | "W" | "W*" => &[],
        "'" | "Tj" => &[Str],
        "\"" => &[Number, Number, Str],
        "BDC" | "DP" => &[Name, Any],
        "BMC" | "cs" | "CS" | "Do" | "gs" | "MP" | "ri" | "sh" => &[Name],
        "c" | "cm" | "Tm" => &[Number; 6],
        "d" => &[Array, Number],
        "g" | "G" | "i" | "M" | "Tc" | "TL" | "Ts" | "Tw" | "Tz" | "w" => &[Number],
        "j" | "J" | "Tr" => &[Integer],
        "k" | "K" | "re" | "v" | "y" => &[Number; 4],
        "l" | "m" | "Td" | "TD" => &[Number; 2],
        "rg" | "RG" => &[Number; 3],
        "Tf" => &[Name, Number],
        "TJ" => &[Array],
        _ => return None,
    };
    if operands.len() != kinds.len() {
        return Some(format!(
            "Operator '{operator}' needs {} operand(s)",
            kinds.len()
        ));
    }
    kinds
        .iter()
        .zip(operands)
        .position(|(k, o)| !k.accepts(o))
        .map(|i| {
            format!(
                "Operator '{operator}' has operand {} of the wrong type; expected {}",
                i + 1,
                kinds[i].type_name()
            )
        })
}

#[inline]
fn direct_f64(value: &Object) -> Option<f64> {
    let v = match *value {
        Object::Real(f) => f,
        Object::Integer(i) => i as f64,
        _ => return None,
    };
    v.is_finite().then_some(v)
}

#[inline]
fn operand_numbers<const N: usize>(
    doc: &Document,
    operands: &[Object],
) -> Result<Option<[f64; N]>, String> {
    let mut out = [0.; N];
    for (k, o) in operands.iter().enumerate() {
        let v = number(doc, o)?;
        if k < N {
            out[k] = v;
        }
    }
    Ok((operands.len() == N).then_some(out))
}

#[inline]
pub(crate) fn number(doc: &Document, value: &Object) -> Result<f64, String> {
    let value = match *value {
        Object::Real(f) => decimal(f),
        Object::Integer(i) => decimal(i as f64),
        _ => decimal(resolve(doc, value)?.as_float().map_err(error)?),
    };
    if !value.is_finite() {
        return Err(error("nonfinite coordinate"));
    }
    Ok(value)
}
pub(crate) fn numbers<const N: usize>(doc: &Document, value: &Object) -> Result<[f64; N], String> {
    let a = resolve(doc, value)?.as_array().map_err(error)?;
    if a.len() != N {
        return Err(error("wrong coordinate count"));
    }
    let mut out = [0.; N];
    for (i, v) in a.iter().enumerate() {
        out[i] = number(doc, v)?;
    }
    Ok(out)
}
/// The values a page may inherit, each from the nearest node that has it: the resources, which
/// many pages can share, and a copy of the others.
fn inherited(doc: &Document, page: ObjectId) -> Result<(Option<&Object>, Dictionary), String> {
    let mut output = Dictionary::new();
    let mut resources = None;
    let mut current = page;
    let mut seen = FastSet::default();
    loop {
        if seen.len() >= MAX_PAGE_TREE_DEPTH || !seen.insert(current) {
            return Err(error("cyclic or deep page tree"));
        }
        let node = doc.get_dictionary(current).map_err(error)?;
        resources = resources.or(node.get_opt(b"Resources"));
        for key in [b"MediaBox".as_slice(), b"CropBox", b"Rotate"] {
            if !output.has(key) {
                if let Ok(value) = node.get(key) {
                    output.set(key, value.clone());
                }
            }
        }
        // A /Parent that is not a reference (e.g. null on the root node) ends the chain.
        match node.get_opt(b"Parent").and_then(|p| p.as_reference().ok()) {
            Some(parent) => current = parent,
            None => break,
        }
    }
    Ok((resources, output))
}

fn inherited_resources_owner(doc: &Document, page: ObjectId) -> Option<ResourceOwner> {
    let mut current = page;
    let mut seen = FastSet::default();
    loop {
        if seen.len() >= MAX_PAGE_TREE_DEPTH || !seen.insert(current) {
            return None;
        }
        let node = doc.get_dictionary(current).ok()?;
        if let Ok(value) = node.get(b"Resources") {
            if !matches!(resolve(doc, value), Ok(Object::Null)) {
                return Some(match value {
                    Object::Reference(id) => ResourceOwner::ResourcesDict(*id),
                    _ => ResourceOwner::ObjectWithResources(current),
                });
            }
            return None;
        }
        current = node
            .get_opt(b"Parent")
            .and_then(|p| p.as_reference().ok())?;
    }
}

/// Every /Nums pair of a number tree (any depth) with an integer key, the first for each key.
fn number_tree(
    doc: &Document,
    value: &Object,
    output: &mut FastMap<i64, Object>,
    visited: &mut FastSet<usize>,
    depth: usize,
) {
    if depth >= MAX_DEPTH || output.len() >= MAX_ITEMS {
        return;
    }
    let Ok(node) = dict(doc, value) else { return };
    if !visited.insert(node as *const Dictionary as usize) {
        return;
    }
    if let Some(nums) = node
        .get_opt(b"Nums")
        .and_then(|n| resolve(doc, n).ok())
        .and_then(|n| n.as_array().ok())
    {
        for pair in nums.as_chunks::<2>().0 {
            if let Some(key) = resolve(doc, &pair[0]).ok().and_then(|k| k.as_i64().ok()) {
                output.entry(key).or_insert_with(|| pair[1].clone());
            }
        }
    }
    if let Some(kids) = node
        .get_opt(b"Kids")
        .and_then(|k| resolve(doc, k).ok())
        .and_then(|k| k.as_array().ok())
    {
        for kid in kids {
            number_tree(doc, kid, output, visited, depth + 1);
        }
    }
}

#[inline]
fn inline_key_name(k: &[u8]) -> &[u8] {
    match k {
        b"BPC" => b"BitsPerComponent",
        b"CS" => b"ColorSpace",
        b"D" => b"Decode",
        b"DP" => b"DecodeParms",
        b"F" => b"Filter",
        b"H" => b"Height",
        b"IM" => b"ImageMask",
        b"I" => b"Interpolate",
        b"W" => b"Width",
        k => k,
    }
}

#[inline]
fn inline_val_name(n: &[u8]) -> &[u8] {
    match n {
        b"CMYK" => b"DeviceCMYK",
        b"G" => b"DeviceGray",
        b"RGB" => b"DeviceRGB",
        b"I" => b"Indexed",
        b"AHx" => b"ASCIIHexDecode",
        b"A85" => b"ASCII85Decode",
        b"CCF" => b"CCITTFaxDecode",
        b"DCT" => b"DCTDecode",
        b"Fl" => b"FlateDecode",
        b"LZW" => b"LZWDecode",
        b"RL" => b"RunLengthDecode",
        n => n,
    }
}

/// Writes a value of an inline image dictionary as `leafcode::encode` writes its JSON.
/// `expand_names` says whether its names may be abbreviations (ISO 32000-1, Table 94).
fn encode_object(value: &Object, expand_names: bool, out: &mut Vec<u8>) {
    use crate::leafcode::{float, length, signed, string, unsigned};
    // An object of one entry: its tag, count and key.
    let entry = |key: &str, out: &mut Vec<u8>| {
        out.push(9);
        length(1, out);
        length(key.len(), out);
        out.extend_from_slice(key.as_bytes());
    };
    match value {
        Object::Null => out.push(0),
        Object::Boolean(v) => out.push(if *v { 2 } else { 1 }),
        Object::Integer(v) => signed(*v, out),
        Object::Real(v) => float(*v, out),
        Object::Name(v) => {
            let raw = if expand_names {
                inline_val_name(v)
            } else {
                v.as_slice()
            };
            entry("name", out);
            string(&String::from_utf8_lossy(raw), out);
        }
        Object::String(v, _) => {
            entry("bytes", out);
            out.push(8);
            length(v.len(), out);
            for &b in v {
                unsigned(b as u64, out);
            }
        }
        Object::Reference((n, g)) => {
            entry("ref", out);
            let s = format!("{n}:{g}");
            string(&s, out);
        }
        Object::Array(v) => {
            out.push(8);
            length(v.len(), out);
            for item in v {
                encode_object(item, expand_names, out);
            }
        }
        Object::Dictionary(d) => {
            let mut entries: Vec<(std::borrow::Cow<'_, str>, &Object)> = d
                .iter()
                .map(|(k, v)| (String::from_utf8_lossy(k), v))
                .collect();
            crate::fasthash::shell_sort_by(&mut entries, |a, b| a.0.as_ref().cmp(b.0.as_ref()));
            out.push(9);
            length(entries.len(), out);
            for (k, v) in entries {
                length(k.len(), out);
                out.extend_from_slice(k.as_bytes());
                encode_object(v, false, out);
            }
        }
        Object::Stream(_) => {
            entry("stream", out);
            out.push(2);
        }
    }
}

/// Encodes a zero-alloc borrowed [`lopdf::content::InlineImageFast`] directly into `leafcode`
/// bytes matching [`encode_inline_image`] bit-for-bit without heap-allocating any `Dictionary`,
/// `Vec<u8>` keys, `Value`, or hex `String`.
fn encode_inline_image_fast(
    img: &lopdf::content::InlineImageFast<'_>,
    resources: &Dictionary,
    doc: &Document,
    data: &[u8],
    dict_cache: Option<&mut (Vec<u8>, Vec<u8>)>,
    out: &mut Vec<u8>,
) {
    use crate::leafcode::{length, signed, string};
    use lopdf::content::{InlineAtom, InlineValue};

    out.push(9);
    length(2, out);
    length(4, out);
    out.extend_from_slice(b"data");
    crate::leafcode::hex_bytes(data, out);
    length(4, out);
    out.extend_from_slice(b"dict");

    if let Some((cached_raw, cached_enc)) = dict_cache.as_deref() {
        if !cached_enc.is_empty() && cached_raw.as_slice() == img.raw_dict {
            out.extend_from_slice(cached_enc);
            return;
        }
    }

    #[derive(Clone, Copy)]
    enum FastVal<'a> {
        Inline(&'a InlineValue<'a>),
        Resolved(&'a Object),
    }

    static DUMMY_VAL: InlineValue<'static> = InlineValue::Atom(InlineAtom::Int(0));
    let mut stack_entries: [(&[u8], FastVal<'_>, bool); 12] =
        [(&[], FastVal::Inline(&DUMMY_VAL), false); 12];
    let mut stack_len = 0usize;
    for (k, v) in &img.entries[..img.len as usize] {
        let full = inline_key_name(k);
        let is_abbr = full != *k;
        if let Some(pos) = stack_entries[..stack_len]
            .iter()
            .position(|(ek, _, _)| *ek == full)
        {
            if is_abbr {
                stack_entries[pos] = (full, FastVal::Inline(v), true);
            }
        } else {
            stack_entries[stack_len] = (full, FastVal::Inline(v), true);
            stack_len += 1;
        }
    }
    let slice = &mut stack_entries[..stack_len];
    if let Some(cs_entry) = slice.iter_mut().find(|(k, _, _)| *k == b"ColorSpace") {
        if let FastVal::Inline(InlineValue::Atom(InlineAtom::Name(n))) = cs_entry.1 {
            let expanded = inline_val_name(n);
            if !matches!(
                expanded,
                b"DeviceGray" | b"DeviceRGB" | b"DeviceCMYK" | b"Pattern"
            ) {
                if let Some(resolved) = resources
                    .get_opt(b"ColorSpace")
                    .and_then(|o| dict(doc, o).ok())
                    .and_then(|r| r.get(expanded).ok())
                {
                    cs_entry.1 = FastVal::Resolved(resolved);
                    cs_entry.2 = false;
                }
            }
        }
    }
    let all_ascii = slice.iter().all(|(k, _, _)| k.is_ascii());
    if all_ascii {
        crate::fasthash::shell_sort_by(slice, |a, b| a.0.cmp(b.0));
    } else {
        crate::fasthash::shell_sort_by(slice, |a, b| {
            String::from_utf8_lossy(a.0)
                .cmp(&String::from_utf8_lossy(b.0))
                .then_with(|| a.0.cmp(b.0))
        });
    }

    let encode_atom = |atom: InlineAtom<'_>, expand_names: bool, out: &mut Vec<u8>| match atom {
        InlineAtom::Int(v) => signed(v, out),
        InlineAtom::Bool(v) => out.push(if v { 2 } else { 1 }),
        InlineAtom::Name(v) => {
            let raw = if expand_names { inline_val_name(v) } else { v };
            out.push(9);
            length(1, out);
            length(4, out);
            out.extend_from_slice(b"name");
            if raw.is_ascii() {
                out.push(7);
                length(raw.len(), out);
                out.extend_from_slice(raw);
            } else {
                string(&String::from_utf8_lossy(raw), out);
            }
        }
    };

    let dict_start = out.len();
    out.push(9);
    length(slice.len(), out);
    for &(k, v, expand) in slice.iter() {
        if all_ascii {
            length(k.len(), out);
            out.extend_from_slice(k);
        } else {
            let ks = String::from_utf8_lossy(k);
            length(ks.len(), out);
            out.extend_from_slice(ks.as_bytes());
        }
        match v {
            FastVal::Resolved(obj) => encode_object(obj, expand, out),
            FastVal::Inline(InlineValue::Atom(atom)) => encode_atom(*atom, expand, out),
            FastVal::Inline(InlineValue::SubDict(len)) => {
                let mut sub_buf = img.sub_entries;
                let sub = &mut sub_buf[..*len as usize];
                let sub_ascii = sub.iter().all(|(sk, _)| sk.is_ascii());
                if sub_ascii {
                    crate::fasthash::shell_sort_by(sub, |a, b| a.0.cmp(b.0));
                } else {
                    crate::fasthash::shell_sort_by(sub, |a, b| {
                        String::from_utf8_lossy(a.0)
                            .cmp(&String::from_utf8_lossy(b.0))
                            .then_with(|| a.0.cmp(b.0))
                    });
                }
                out.push(9);
                length(sub.len(), out);
                for &(sk, sa) in sub.iter() {
                    if sub_ascii {
                        length(sk.len(), out);
                        out.extend_from_slice(sk);
                    } else {
                        let ks = String::from_utf8_lossy(sk);
                        length(ks.len(), out);
                        out.extend_from_slice(ks.as_bytes());
                    }
                    encode_atom(sa, false, out);
                }
            }
        }
    }
    if let Some((cached_raw, cached_enc)) = dict_cache {
        cached_raw.clear();
        cached_raw.extend_from_slice(img.raw_dict);
        cached_enc.clear();
        cached_enc.extend_from_slice(&out[dict_start..]);
    }
}

/// Writes an inline image as `{"data": hexadecimal, "dict": dictionary}`, the abbreviations of
/// its keys and names (ISO 32000-1, Tables 93 and 94) written out.
fn encode_inline_image(
    dict_in: &Dictionary,
    resources: &Dictionary,
    doc: &Document,
    data: &[u8],
    out: &mut Vec<u8>,
) {
    use crate::leafcode::length;

    // Stack-backed fast path for typical inline-image dictionaries (<= 16 entries, zero heap allocs).
    let mut stack_entries: [(&[u8], &Object, bool); 16] = [(&[], &Object::Null, false); 16];
    let mut stack_len = 0usize;
    let mut heap_entries: Vec<(&[u8], &Object, bool)> = Vec::new();
    let use_stack = dict_in.len() <= 16;

    for (k, v) in dict_in.iter() {
        let full = inline_key_name(k);
        let is_abbr = full != k.as_slice();
        if use_stack {
            if let Some(pos) = stack_entries[..stack_len]
                .iter()
                .position(|(ek, _, _)| *ek == full)
            {
                if is_abbr {
                    stack_entries[pos] = (full, v, true);
                }
            } else {
                stack_entries[stack_len] = (full, v, true);
                stack_len += 1;
            }
        } else if let Some(pos) = heap_entries.iter().position(|(ek, _, _)| *ek == full) {
            if is_abbr {
                heap_entries[pos] = (full, v, true);
            }
        } else {
            heap_entries.push((full, v, true));
        }
    }
    let slice: &mut [(&[u8], &Object, bool)] = if use_stack {
        &mut stack_entries[..stack_len]
    } else {
        &mut heap_entries[..]
    };
    // Resolve non-device `/ColorSpace` names against current `/Resources /ColorSpace`.
    if let Some(cs_entry) = slice.iter_mut().find(|(k, _, _)| *k == b"ColorSpace") {
        if let Object::Name(n) = cs_entry.1 {
            let expanded = inline_val_name(n);
            if !matches!(
                expanded,
                b"DeviceGray" | b"DeviceRGB" | b"DeviceCMYK" | b"Pattern"
            ) {
                if let Some(resolved) = resources
                    .get_opt(b"ColorSpace")
                    .and_then(|o| dict(doc, o).ok())
                    .and_then(|r| r.get(expanded).ok())
                {
                    cs_entry.1 = resolved;
                    cs_entry.2 = false;
                }
            }
        }
    }
    // Sort by UTF-8 key name to match `serde_json::Map` (`BTreeMap`) iteration order.
    let all_ascii = slice.iter().all(|(k, _, _)| k.is_ascii());
    if all_ascii {
        crate::fasthash::shell_sort_by(slice, |a, b| a.0.cmp(b.0));
    } else {
        crate::fasthash::shell_sort_by(slice, |a, b| {
            String::from_utf8_lossy(a.0)
                .cmp(&String::from_utf8_lossy(b.0))
                .then_with(|| a.0.cmp(b.0))
        });
    }

    // Outer object: keys "data", "dict" in sorted BTreeMap order.
    out.push(9);
    length(2, out);
    // "data": lowercase hex string written directly into `out` via a 2-byte LUT.
    length(4, out);
    out.extend_from_slice(b"data");
    crate::leafcode::hex_bytes(data, out);
    // "dict": expanded inline-image dictionary.
    length(4, out);
    out.extend_from_slice(b"dict");
    out.push(9);
    length(slice.len(), out);
    if all_ascii {
        for &(k, v, expand) in slice.iter() {
            length(k.len(), out);
            out.extend_from_slice(k);
            encode_object(v, expand, out);
        }
    } else {
        for &(k, v, expand) in slice.iter() {
            let ks = String::from_utf8_lossy(k);
            length(ks.len(), out);
            out.extend_from_slice(ks.as_bytes());
            encode_object(v, expand, out);
        }
    }
}
#[cfg(test)]
fn object_json(value: &Object) -> Value {
    match value {
        Object::Null => Value::Null,
        Object::Boolean(v) => json!(v),
        Object::Integer(v) => json!(v),
        Object::Real(v) => json!(v),
        Object::Name(v) => json!({"name":String::from_utf8_lossy(v)}),
        Object::String(v, _) => json!({"bytes":v}),
        Object::Reference(_) => json!({"ref":object_id(value)}),
        Object::Array(v) => Value::Array(v.iter().map(object_json).collect()),
        Object::Dictionary(v) => {
            let mut out = serde_json::Map::new();
            for (k, v) in v.iter() {
                out.insert(String::from_utf8_lossy(k).into_owned(), object_json(v));
            }
            Value::Object(out)
        }
        Object::Stream(_) => json!({"stream":true}),
    }
}
fn multiply(a: Matrix, b: Matrix) -> Matrix {
    [
        a[0] * b[0] + a[2] * b[1],
        a[1] * b[0] + a[3] * b[1],
        a[0] * b[2] + a[2] * b[3],
        a[1] * b[2] + a[3] * b[3],
        a[0] * b[4] + a[2] * b[5] + a[4],
        a[1] * b[4] + a[3] * b[5] + a[5],
    ]
}
fn point(m: Matrix, x: f64, y: f64) -> [f64; 2] {
    [m[0] * x + m[2] * y + m[4], m[1] * x + m[3] * y + m[5]]
}
/// Returns whether an axis-aligned clip rectangle spans at least 1.5 units on both axes
/// on a 1/64-unit quantized grid.
fn clip_rect_rounds_out(r: [f64; 4]) -> bool {
    let grid = |v: f64| ((v as f32) * 64. + 0.5) as i64;
    let (w, h) = (
        (grid(r[2]) - grid(r[0])).abs(),
        (grid(r[3]) - grid(r[1])).abs(),
    );
    w >= 96 && h >= 96
}

fn intersect(clip: Option<[f64; 4]>, new: Option<[f64; 4]>) -> Option<[f64; 4]> {
    match (clip, new) {
        (Some(a), Some(b)) => {
            let r = [
                a[0].max(b[0]),
                a[1].max(b[1]),
                a[2].min(b[2]),
                a[3].min(b[3]),
            ];
            Some(if r[0] > r[2] || r[1] > r[3] {
                [r[0], r[1], r[0], r[1]]
            } else {
                r
            })
        }
        (a, None) => a,
        (None, b) => b,
    }
}
/// Points of a cubic Bezier where it turns along x or y (B'(t) = 0 per axis, 0 < t < 1).
/// Points of a cubic Bezier at its true axis extrema (device geometry: the renderer's extent).
/// Returns `(points, len)` on the stack (at most 2 x-extrema + 2 y-extrema = 4 points).
fn geometric_cubic_extrema(
    p0: [f64; 2],
    p1: [f64; 2],
    p2: [f64; 2],
    p3: [f64; 2],
) -> ([[f64; 2]; 4], usize) {
    let at = |t: f64| {
        let u = 1. - t;
        [0, 1].map(|k| {
            u * u * u * p0[k] + 3. * u * u * t * p1[k] + 3. * u * t * t * p2[k] + t * t * t * p3[k]
        })
    };
    let mut out = [[0.0; 2]; 4];
    let mut len = 0usize;
    for k in 0..2 {
        // B'(t)/3 = a t^2 + b t + c.
        let (a, b, c) = (
            p3[k] - 3. * p2[k] + 3. * p1[k] - p0[k],
            2. * (p2[k] - 2. * p1[k] + p0[k]),
            p1[k] - p0[k],
        );
        let (roots, rlen) = if a.abs() < 1e-12 {
            if b.abs() < 1e-12 {
                ([0.0; 2], 0)
            } else {
                ([-c / b, 0.0], 1)
            }
        } else {
            let d = b * b - 4. * a * c;
            if d < 0. {
                ([0.0; 2], 0)
            } else {
                let r = d.sqrt();
                ([(-b + r) / (2. * a), (-b - r) / (2. * a)], 2)
            }
        };
        for &t in &roots[..rlen] {
            if t > 0. && t < 1. {
                out[len] = at(t);
                len += 1;
            }
        }
    }
    (out, len)
}
/// Whether a closed polygon is an axis-aligned rectangle (its bounds are the region).
fn is_axis_rectangle(points: &[[f64; 2]]) -> bool {
    let mut p = [[0.0f64; 2]; 4];
    let mut n = 0usize;
    let mut prev: Option<[f64; 2]> = None;
    let slice = if points.len() > 1 && points.first() == points.last() {
        &points[..points.len() - 1]
    } else {
        points
    };
    for &pt in slice {
        if prev == Some(pt) {
            continue;
        }
        prev = Some(pt);
        if n == 4 {
            return false;
        }
        p[n] = pt;
        n += 1;
    }
    n == 4
        && (0..4).all(|i| {
            let (a, b) = (p[i], p[(i + 1) % 4]);
            a[0] == b[0] || a[1] == b[1]
        })
}

fn bbox(points: &[[f64; 2]]) -> Option<[f64; 4]> {
    if points.is_empty() {
        return None;
    }
    Some([
        points.iter().map(|p| p[0]).fold(f64::INFINITY, f64::min),
        points.iter().map(|p| p[1]).fold(f64::INFINITY, f64::min),
        points
            .iter()
            .map(|p| p[0])
            .fold(f64::NEG_INFINITY, f64::max),
        points
            .iter()
            .map(|p| p[1])
            .fold(f64::NEG_INFINITY, f64::max),
    ])
}
fn rectangle(m: Matrix, a: [f64; 4]) -> [f64; 4] {
    bbox(&[
        point(m, a[0], a[1]),
        point(m, a[2], a[1]),
        point(m, a[2], a[3]),
        point(m, a[0], a[3]),
    ])
    .unwrap()
}

/// Inline storage for up to 4 colour components (Gray, RGB, CMYK, Lab) with Rc fallback
/// for high-dimensional DeviceN spaces, eliminating heap allocations on colour ops and `q`/`Q`.
#[derive(Clone)]
enum ColorValues {
    Inline([f64; 4], u8),
    Heap(std::rc::Rc<[f64]>),
}

impl ColorValues {
    #[inline]
    fn from_slice(s: &[f64]) -> Self {
        if s.len() <= 4 {
            let mut arr = [0.0; 4];
            arr[..s.len()].copy_from_slice(s);
            Self::Inline(arr, s.len() as u8)
        } else {
            Self::Heap(std::rc::Rc::from(s))
        }
    }

    #[inline]
    fn from_vec(v: Vec<f64>) -> Self {
        Self::from_slice(&v)
    }

    #[inline]
    fn initial_for(space: &Space) -> Self {
        match space {
            Space::Cmyk(_) => Self::Inline([0.0, 0.0, 0.0, 1.0], 4),
            Space::Tint { components, .. } if *components <= 4 => {
                let mut arr = [0.0; 4];
                for slot in &mut arr[..*components] {
                    *slot = 1.0;
                }
                Self::Inline(arr, *components as u8)
            }
            Space::Lab { .. } => Self::Inline([0.0, 0.0, 0.0, 0.0], 3),
            other if other.components() <= 4 => Self::Inline([0.0; 4], other.components() as u8),
            other => Self::from_vec(other.initial()),
        }
    }
}

impl std::ops::Deref for ColorValues {
    type Target = [f64];
    #[inline]
    fn deref(&self) -> &[f64] {
        match self {
            Self::Inline(arr, len) => &arr[..*len as usize],
            Self::Heap(rc) => rc,
        }
    }
}

#[derive(Clone, Copy)]
struct CachedFill {
    rgb: Option<[f64; 3]>,
    short: bool,
}

#[derive(Clone, Copy)]
struct CachedStroke {
    rgb: Option<[f64; 3]>,
    short: bool,
}

static SPACE_GRAY: Space = Space::Gray;
static SPACE_RGB: Space = Space::Rgb;
static SPACE_CMYK: Space = Space::Cmyk(None);

/// Compact colour space handle stored in `State` and `Walker::color_spaces`: inline zero-cost
/// tags for device spaces and O(1) `Rc`-shared handles for ICC/Indexed/Separation/DeviceN/Pattern
/// spaces, eliminating deep clones of `Vec<u8>` lookup tables and `lopdf::Object` tint functions
/// on `cs`/`CS` and `q`/`Q`.
#[derive(Clone)]
enum StateSpace {
    Gray,
    Rgb,
    Cmyk,
    Other(std::rc::Rc<Space>),
}

impl StateSpace {
    #[inline]
    fn from_space(space: Space) -> Self {
        match space {
            Space::Gray => Self::Gray,
            Space::Rgb => Self::Rgb,
            Space::Cmyk(None) => Self::Cmyk,
            other => Self::Other(std::rc::Rc::new(other)),
        }
    }

    #[inline]
    fn as_space(&self) -> &Space {
        match self {
            Self::Gray => &SPACE_GRAY,
            Self::Rgb => &SPACE_RGB,
            Self::Cmyk => &SPACE_CMYK,
            Self::Other(rc) => rc,
        }
    }

    #[inline]
    fn is_pattern(&self) -> bool {
        matches!(self, Self::Other(rc) if matches!(rc.as_ref(), Space::Pattern(_)))
    }

    /// Whether something unknown is painted in this space if it has no colour in RGB: not with a
    /// pattern, and not with the colorant `/None`, which leaves no marks.
    fn paints_unknown(&self, has_pattern: bool) -> bool {
        match self.as_space() {
            Space::Pattern(_) => !has_pattern,
            Space::Tint { none, .. } => !none,
            _ => true,
        }
    }
}

/// A clip path as JSON. Its size counts for the page as long as something keeps it.
struct ClipShape {
    value: Value,
    _size: ClipSize,
    /// Its place in `clip_table`, once an object is painted through it.
    place: Cell<Option<usize>>,
}

/// The clip paths of a graphics state: the last one, and those that were there before it. A state
/// shares the latter with the one that `q` saved, as there can be many.
struct Clips {
    shape: std::rc::Rc<ClipShape>,
    before: Option<std::rc::Rc<Clips>>,
    /// The number of the list of all of them, once an object is painted through it.
    list: Cell<Option<usize>>,
}

impl Clips {
    /// All clip paths, the last one first.
    fn shapes(&self) -> impl Iterator<Item = &std::rc::Rc<ClipShape>> {
        let clips = std::iter::successors(Some(self), |clips| clips.before.as_deref());
        clips.map(|clips| &clips.shape)
    }
}

impl Drop for Clips {
    /// Drops them one after the other, not one inside the other, which would need a deep stack.
    fn drop(&mut self) {
        let mut before = self.before.take();
        while let Some(clips) = before {
            let clips = std::rc::Rc::try_unwrap(clips);
            before = clips.ok().and_then(|mut clips| clips.before.take());
        }
    }
}

struct ClipSize {
    bytes: u64,
    total: std::rc::Rc<std::cell::Cell<u64>>,
}

impl ClipSize {
    fn new(points: usize, total: &std::rc::Rc<std::cell::Cell<u64>>) -> Self {
        let bytes = page_budget::RECORD_BYTES + points as u64 * CLIP_POINT_BYTES;
        total.set(total.get() + bytes);
        Self {
            bytes,
            total: total.clone(),
        }
    }
}

impl Drop for ClipSize {
    fn drop(&mut self) {
        self.total.set(self.total.get() - self.bytes);
    }
}

/// Copy-on-write rarely-mutated graphics state (line style, dashes, patterns, soft masks,
/// blend modes, clip shapes, transparency groups), lazily allocated only when mutated so
/// default streams incur zero `Rc` refcount overhead on `q`/`Q` and zero indirection per leaf.
#[derive(Clone)]
struct RareState {
    line_cap: i64,
    dashed: bool,
    dash: Option<std::rc::Rc<[f64]>>,
    dash_phase: f64,
    /// Fill pattern (pre-encoded leafcode object: objectId, pattern-to-device matrix, color).
    fill_pattern: Option<std::rc::Rc<[u8]>>,
    stroke_pattern: Option<std::rc::Rc<[u8]>>,
    /// Soft mask of the graphics state: group form, subtype, CTM when set, backdrop, transfer.
    soft_mask_group: Option<std::rc::Rc<Value>>,
    /// Compositing beyond plain alpha: a soft mask or a non-Normal blend mode.
    soft_mask: bool,
    blend: bool,
    /// The clip paths that are not axis-aligned rectangles (those `clip` bounds exactly):
    /// device-space subpaths, flattened, and whether the even-odd rule applies.
    clip_shapes: Option<std::rc::Rc<Clips>>,
    /// The product of the constant fill alphas that were current when the enclosing
    /// transparency groups (11.6.6) were painted. It applies to the result of a group, whose
    /// content starts without it.
    group_alpha: f64,
    /// The current blend mode if it is not Normal.
    blend_mode: Option<std::rc::Rc<str>>,
    /// Enclosing transparency groups, outermost first, as the renderer composites them:
    /// id, blend mode, constant alpha, isolation, soft mask and device bounds.
    groups: Option<std::rc::Rc<Vec<Value>>>,
    groups_encoded: Option<std::rc::Rc<[u8]>>,
}

impl Default for RareState {
    fn default() -> Self {
        Self {
            line_cap: 0,
            dashed: false,
            dash: None,
            dash_phase: 0.,
            fill_pattern: None,
            stroke_pattern: None,
            soft_mask_group: None,
            soft_mask: false,
            blend: false,
            clip_shapes: None,
            group_alpha: 1.,
            blend_mode: None,
            groups: None,
            groups_encoded: None,
        }
    }
}

/// The colour in RGB, or `None` once the page has used up its work for colours.
fn rgb_within_limit(
    space: &Space,
    components: &[f64],
    work: &mut u64,
) -> Option<crate::color::Rgb> {
    *work = work.saturating_add(space.cost());
    if *work > MAX_COLOR_WORK {
        return None;
    }
    to_rgb(space, components)
}

#[derive(Clone)]
struct State {
    ctm: Matrix,
    font: Option<std::rc::Rc<str>>,
    /// Direct indirect font reference selected via `ExtGState` `/Font` (ISO 32000-1, Table 58).
    font_object: Option<ObjectId>,
    font_size: f64,
    text_matrix: Matrix,
    text_line: Matrix,
    text_known: bool,
    leading: f64,
    char_space: f64,
    word_space: f64,
    horizontal_scale: f64,
    tz: f64,
    rise: f64,
    render_mode: i64,
    /// CTM at the start of the content stream: pattern space maps into this space.
    base_ctm: Matrix,
    clipped: bool,
    line_width: f64,
    fill_space: StateSpace,
    fill: ColorValues,
    fill_cache: std::cell::Cell<Option<CachedFill>>,
    stroke_space: StateSpace,
    stroke: ColorValues,
    stroke_cache: std::cell::Cell<Option<CachedStroke>>,
    fill_alpha: f64,
    stroke_alpha: f64,
    /// True when a new clip was intersected into an already-empty clip region.
    clip_null: bool,
    /// Bounds of the clipping region (intersection of clip path bounds), when clipped.
    clip: Option<[f64; 4]>,
    /// The clip made of the shapes of a text (ISO 32000-1, 9.3.6): the one that is active, and
    /// the one of the current text object, which is active after it. 0 is none.
    text_clip: u32,
    next_text_clip: u32,
    rare: Option<std::rc::Rc<RareState>>,
}
impl State {
    fn begin_text(&mut self) {
        self.text_matrix = IDENTITY;
        self.text_line = IDENTITY;
        self.text_known = true;
        self.next_text_clip = 0;
    }

    fn end_text(&mut self) {
        if self.next_text_clip != 0 {
            self.text_clip = std::mem::take(&mut self.next_text_clip);
        }
    }

    #[inline]
    fn rare_mut(&mut self) -> &mut RareState {
        std::rc::Rc::make_mut(
            self.rare
                .get_or_insert_with(|| std::rc::Rc::new(RareState::default())),
        )
    }

    #[inline]
    fn resolved_fill(&self, work: &mut u64) -> CachedFill {
        if let Some(cached) = self.fill_cache.get() {
            return cached;
        }
        let sp = self.fill_space.as_space();
        let cached = CachedFill {
            rgb: rgb_within_limit(sp, &self.fill, work),
            short: !matches!(sp, Space::Pattern(_) | Space::Unknown(_))
                && self.fill.len() < sp.components(),
        };
        self.fill_cache.set(Some(cached));
        cached
    }

    #[inline]
    fn resolved_stroke(&self, work: &mut u64) -> CachedStroke {
        if let Some(cached) = self.stroke_cache.get() {
            return cached;
        }
        let sp = self.stroke_space.as_space();
        let cached = CachedStroke {
            rgb: rgb_within_limit(sp, &self.stroke, work),
            short: !matches!(sp, Space::Pattern(_) | Space::Unknown(_))
                && self.stroke.len() < sp.components(),
        };
        self.stroke_cache.set(Some(cached));
        cached
    }
}
impl Default for State {
    fn default() -> Self {
        Self {
            ctm: IDENTITY,
            font: None,
            font_object: None,
            font_size: 0.,
            text_matrix: IDENTITY,
            text_line: IDENTITY,
            text_known: true,
            leading: 0.,
            char_space: 0.,
            word_space: 0.,
            horizontal_scale: 1.,
            tz: 100.,
            rise: 0.,
            render_mode: 0,
            base_ctm: IDENTITY,
            clipped: false,
            line_width: 1.,
            fill_space: StateSpace::Gray,
            fill: ColorValues::Inline([0., 0., 0., 0.], 1),
            fill_cache: std::cell::Cell::new(None),
            stroke_space: StateSpace::Gray,
            stroke: ColorValues::Inline([0., 0., 0., 0.], 1),
            stroke_cache: std::cell::Cell::new(None),
            fill_alpha: 1.,
            stroke_alpha: 1.,
            text_clip: 0,
            next_text_clip: 0,
            clip_null: false,
            clip: None,
            rare: None,
        }
    }
}
/// Graphics object a content stream is currently in (ISO 32000-2, Figure 9):
/// bitmask of 1 page level, 2 text object, 4 inline image, 8 path, 16 clipping path.
#[derive(Clone, Copy, PartialEq)]
struct ObjectState(u8);

impl ObjectState {
    const PAGE: ObjectState = ObjectState(1);

    /// Advances state for `operator`, returning `Err(operator)` when the current state
    /// disallows it per ISO 32000-2 Figure 9.
    fn next<'o>(&mut self, operator: &'o str) -> Result<(), &'o str> {
        let (allowed, next): (u8, Option<u8>) = match operator {
            "'" | "\"" | "T*" | "TD" | "TJ" | "Td" | "Tj" | "Tm" => (2, None),
            "B" | "B*" | "b" | "b*" | "f" | "F" | "f*" | "s" | "S" => (24, Some(1)),
            "BDC" | "BMC" | "EMC" | "MP" | "DP" | "CS" | "cs" | "SC" | "SCN" | "sc" | "scn"
            | "G" | "g" | "RG" | "rg" | "K" | "k" | "d" | "gs" | "i" | "J" | "j" | "M" | "ri"
            | "Tc" | "TL" | "Tf" | "Tr" | "Ts" | "Tw" | "Tz" => (3, None),
            // A whole inline image (BI ... ID ... EI) comes back to the page level.
            "BI" => (1, None),
            "ID" => (4, None),
            "EI" => (4, Some(1)),
            "BT" => (1, Some(2)),
            "ET" => (2, Some(1)),
            "Do" | "Q" | "cm" | "sh" => (1, None),
            "q" => (9, None),
            "W" | "W*" => (8, Some(16)),
            "c" | "l" | "v" | "y" => (8, None),
            "h" => {
                return Ok(());
            }
            "m" | "re" => (9, Some(8)),
            "n" => {
                *self = ObjectState::PAGE;
                return Ok(());
            }
            "w" => (11, None),
            _ => return Ok(()),
        };
        if self.0 & allowed == 0 {
            return Err(operator);
        }
        if let Some(next) = next {
            self.0 = next;
        }
        Ok(())
    }
}

/// Default optional-content configuration (catalog `/OCProperties /D`, ISO 32000-1, 8.11):
/// tracks which optional content groups are OFF.
#[derive(Default)]
struct OcConfig {
    base_off: bool,
    on: FastSet<ObjectId>,
    off: FastSet<ObjectId>,
    /// Whether the content of a group or membership dictionary is hidden.
    hidden: ReadOnce<ObjectId, bool>,
    /// The groups in an array, and how many of them are visible.
    groups: ReadOnce<ObjectId, (usize, usize)>,
}
impl OcConfig {
    fn from_doc(doc: &Document) -> Self {
        let mut c = OcConfig::default();
        let Some(d) = doc
            .trailer
            .get_opt(b"Root")
            .and_then(|o| dict(doc, o).ok())
            .and_then(|r| r.get_opt(b"OCProperties"))
            .and_then(|o| dict(doc, o).ok())
            .and_then(|p| p.get_opt(b"D"))
            .and_then(|o| dict(doc, o).ok())
        else {
            return c;
        };
        c.base_off = d.get_opt(b"BaseState").and_then(|o| o.as_name().ok()) == Some(b"OFF");
        let ids = |key: &[u8]| -> FastSet<ObjectId> {
            d.get(key)
                .ok()
                .and_then(|o| resolve(doc, o).ok())
                .and_then(|o| o.as_array().ok())
                .map(|a| a.iter().filter_map(|o| o.as_reference().ok()).collect())
                .unwrap_or_default()
        };
        c.on = ids(b"ON");
        c.off = ids(b"OFF");
        c
    }
    fn group_visible(&self, id: ObjectId) -> bool {
        if self.base_off {
            self.on.contains(&id)
        } else {
            !self.off.contains(&id)
        }
    }
    /// `left` counts down the items that may still be evaluated.
    fn eval_ve(
        &self,
        doc: &Document,
        expr: &[Object],
        depth: usize,
        left: &mut usize,
    ) -> Option<bool> {
        if depth > 16 {
            return None;
        }
        let op = expr.first()?.as_name().ok()?;
        let mut vals = Vec::new();
        for item in &expr[1..] {
            *left = left.checked_sub(1)?;
            vals.extend(match item {
                Object::Reference(id) => match doc.get_object(*id) {
                    Ok(Object::Array(nested)) => self.eval_ve(doc, nested, depth + 1, left),
                    _ => Some(self.group_visible(*id)),
                },
                Object::Array(nested) => self.eval_ve(doc, nested, depth + 1, left),
                _ => None,
            });
        }
        if vals.is_empty() {
            return Some(true);
        }
        match op {
            b"Not" => Some(!vals[0]),
            b"And" => Some(vals.into_iter().all(|v| v)),
            b"Or" => Some(vals.into_iter().any(|v| v)),
            _ => None,
        }
    }
    /// Whether an /OC property (an OCG, or a direct/indirect OCMD with /VE or /P) is hidden.
    fn hidden(&self, doc: &Document, property: &Object) -> bool {
        if self.off.is_empty() && !self.base_off {
            return false;
        }
        let id = property.as_reference().ok();
        self.hidden.get(id, || self.read_hidden(doc, property))
    }
    fn count_groups(&self, groups: &[Object]) -> (usize, usize) {
        let groups = groups.iter().filter_map(|o| o.as_reference().ok());
        groups.fold((0, 0), |(all, visible), id| {
            (all + 1, visible + usize::from(self.group_visible(id)))
        })
    }
    fn read_hidden(&self, doc: &Document, property: &Object) -> bool {
        let Ok(d) = dict(doc, property) else {
            return false;
        };
        match d.get_opt(b"Type").and_then(|o| o.as_name().ok()) {
            Some(b"OCMD") => {
                if let Some(ve) = d
                    .get_opt(b"VE")
                    .and_then(|o| resolve(doc, o).ok())
                    .and_then(|o| o.as_array().ok())
                {
                    let mut left = MAX_VISIBILITY_ITEMS;
                    if let Some(visible) = self.eval_ve(doc, ve, 0, &mut left) {
                        return !visible;
                    }
                }
                let (all, on) = match d.get_opt(b"OCGs") {
                    Some(group @ Object::Reference(id)) => match doc.get_object(*id) {
                        Ok(Object::Array(a)) => self.groups.get(Some(*id), || self.count_groups(a)),
                        _ => self.count_groups(std::slice::from_ref(group)),
                    },
                    Some(Object::Array(a)) => self.count_groups(a),
                    _ => return false,
                };
                if all == 0 {
                    return false;
                }
                let visible = match d.get_opt(b"P").and_then(|o| o.as_name().ok()) {
                    Some(b"AllOn") => on == all,
                    Some(b"AnyOff") => on < all,
                    Some(b"AllOff") => on == 0,
                    _ => on > 0,
                };
                !visible
            }
            _ => property
                .as_reference()
                .ok()
                .is_some_and(|id| !self.group_visible(id)),
        }
    }
}

/// Direct `leafcode` writers matching `encode_serialize` bit-for-bit without serde dispatch.
#[inline]
fn encode_point_2d(p: [f64; 2], out: &mut Vec<u8>) {
    if p[0].is_finite() && p[1].is_finite() {
        let mut buf = [0u8; 23];
        buf[0] = 8;
        buf[1..5].copy_from_slice(&2u32.to_le_bytes());
        buf[5] = 6;
        buf[6..14].copy_from_slice(&p[0].to_bits().to_le_bytes());
        buf[14] = 6;
        buf[15..23].copy_from_slice(&p[1].to_bits().to_le_bytes());
        out.extend_from_slice(&buf);
    } else {
        out.push(8);
        crate::leafcode::length(2, out);
        crate::leafcode::float(p[0], out);
        crate::leafcode::float(p[1], out);
    }
}

const CUBIC_WEIGHTS: [[f64; 4]; 8] = {
    let mut table = [[0.0; 4]; 8];
    let mut i = 1usize;
    while i <= 8 {
        let t = i as f64 / 8.0;
        let u = 1.0 - t;
        let u2 = u * u;
        let t2 = t * t;
        table[i - 1] = [u2 * u, 3.0 * u2 * t, 3.0 * u * t2, t2 * t];
        i += 1;
    }
    table
};

fn encode_subpaths(subpaths: &[Vec<[f64; 2]>], out: &mut Vec<u8>) {
    let total_pts: usize = subpaths.iter().map(Vec::len).sum();
    out.reserve(5 + subpaths.len() * 5 + total_pts * 23);
    out.push(8);
    crate::leafcode::length(subpaths.len(), out);
    for sub in subpaths {
        out.push(8);
        crate::leafcode::length(sub.len(), out);
        for &p in sub {
            encode_point_2d(p, out);
        }
    }
}

fn encode_bools(bools: &[bool], force_last_true: bool, out: &mut Vec<u8>) {
    out.reserve(5 + bools.len());
    out.push(8);
    crate::leafcode::length(bools.len(), out);
    if force_last_true && !bools.is_empty() {
        for &b in &bools[..bools.len() - 1] {
            out.push(if b { 2 } else { 1 });
        }
        out.push(2);
    } else {
        for &b in bools {
            out.push(if b { 2 } else { 1 });
        }
    }
}

#[cfg(test)]
fn encode_rect_4(r: [f64; 4], out: &mut Vec<u8>) {
    out.push(8);
    crate::leafcode::length(4, out);
    for v in r {
        crate::leafcode::float(v, out);
    }
}

#[cfg(test)]
fn encode_opt_rects(rects: Option<&[[f64; 4]]>, out: &mut Vec<u8>) {
    let Some(rects) = rects else {
        out.push(0);
        return;
    };
    out.push(8);
    crate::leafcode::length(rects.len(), out);
    for &r in rects {
        encode_rect_4(r, out);
    }
}

#[cfg(test)]
fn encode_opt_rect_runs(runs: Option<&[Vec<[f64; 4]>]>, out: &mut Vec<u8>) {
    let Some(runs) = runs else {
        out.push(0);
        return;
    };
    out.push(8);
    crate::leafcode::length(runs.len(), out);
    for run in runs {
        out.push(8);
        crate::leafcode::length(run.len(), out);
        for &r in run {
            encode_rect_4(r, out);
        }
    }
}

#[cfg(test)]
fn encode_opt_usizes(items: Option<&[usize]>, out: &mut Vec<u8>) {
    let Some(items) = items else {
        out.push(0);
        return;
    };
    out.push(8);
    crate::leafcode::length(items.len(), out);
    for &n in items {
        crate::leafcode::unsigned(n as u64, out);
    }
}

/// A mark around the current content.
struct EnclosingMark {
    mark: Arc<Mark>,
    /// Whether it or a mark around it is an artifact.
    artifact: bool,
    /// Whether it or a mark around it hides the content.
    oc_hidden: bool,
    /// The number of the list of the marks up to this one, once something needs it.
    list: Cell<Option<usize>>,
}

/// The current marked-content stack. `BMC`, `BDC`, and `EMC` add or drop one mark, whatever the
/// depth.
#[derive(Default)]
struct MarkStack(Vec<EnclosingMark>);

impl MarkStack {
    fn artifact(&self) -> bool {
        self.0.last().is_some_and(|m| m.artifact)
    }

    fn oc_hidden(&self) -> bool {
        self.0.last().is_some_and(|m| m.oc_hidden)
    }

    fn push(&mut self, mark: Mark, oc_hidden: bool) {
        self.0.push(EnclosingMark {
            artifact: self.artifact() || mark.tag == "Artifact",
            oc_hidden: self.oc_hidden() || oc_hidden,
            mark: Arc::new(mark),
            list: Cell::new(None),
        });
    }
}

#[derive(Clone, Copy)]
struct TextLeafOp {
    leaf_index: u32,
    entry_start: u32,
    entry_end: u32,
    font_meta_id: u32,
    transform_id: u32,
}

/// The strings that the text leaves of a page show, in one list and not in the leaves' records.
#[derive(Default)]
pub(crate) struct TextOperands {
    bytes: Vec<u8>,
    /// `(byte_start, byte_len, group_index)` for each string operand of a text operator.
    entries: Vec<(u32, u32, u32)>,
    /// Per-text-leaf operand ranges and sidecar font/transform IDs in ascending leaf index order.
    leaves: Vec<TextLeafOp>,
    #[cfg(test)]
    text_matrices: Vec<Option<[f64; 6]>>,
}

impl TextOperands {
    fn push_show(
        &mut self,
        leaf_index: usize,
        show: &Object,
        font_meta_id: u32,
        transform_id: u32,
        #[cfg(test)] text_matrix: Option<[f64; 6]>,
    ) {
        let entry_start = self.entries.len() as u32;
        match show {
            Object::String(b, _) => {
                let b_start = self.bytes.len() as u32;
                self.bytes.extend_from_slice(b);
                self.entries.push((b_start, b.len() as u32, 0));
            }
            Object::Array(items) => {
                let mut group = 0u32;
                let mut pending_split = false;
                let mut seen_any = false;
                for item in items {
                    match item {
                        Object::String(b, _) => {
                            if pending_split && seen_any {
                                group += 1;
                            }
                            pending_split = false;
                            seen_any = true;
                            let b_start = self.bytes.len() as u32;
                            self.bytes.extend_from_slice(b);
                            self.entries.push((b_start, b.len() as u32, group));
                        }
                        Object::Integer(_) | Object::Real(_) => {
                            pending_split = true;
                        }
                        _ => {}
                    }
                }
            }
            _ => {}
        }
        let entry_end = self.entries.len() as u32;
        self.leaves.push(TextLeafOp {
            leaf_index: leaf_index as u32,
            entry_start,
            entry_end,
            font_meta_id,
            transform_id,
        });
        #[cfg(test)]
        self.text_matrices.push(text_matrix);
    }

    #[cfg(not(target_arch = "wasm32"))]
    #[inline]
    pub(crate) fn cursor_at(&self, start_leaf: usize) -> usize {
        self.leaves
            .partition_point(|e| (e.leaf_index as usize) < start_leaf)
    }

    /// The entries, font metadata id, and text transform id of leaf `leaf_index` (`u32::MAX` when
    /// not a text leaf). `cursor` moves along the leaves, which are asked for in ascending order.
    pub(crate) fn next_for_leaf(
        &self,
        leaf_index: usize,
        cursor: &mut usize,
    ) -> (std::ops::Range<usize>, u32, u32) {
        while (self.leaves.get(*cursor)).is_some_and(|leaf| (leaf.leaf_index as usize) < leaf_index)
        {
            *cursor += 1;
        }
        match self.leaves.get(*cursor) {
            Some(&op) if op.leaf_index as usize == leaf_index => {
                *cursor += 1;
                (
                    op.entry_start as usize..op.entry_end as usize,
                    op.font_meta_id,
                    op.transform_id,
                )
            }
            _ => (0..0, u32::MAX, u32::MAX),
        }
    }

    #[cfg(test)]
    fn font_meta_and_matrix(&self, leaf_index: usize) -> Option<(u32, Option<[f64; 6]>)> {
        let pos = self
            .leaves
            .binary_search_by_key(&(leaf_index as u32), |e| e.leaf_index)
            .ok()?;
        Some((self.leaves[pos].font_meta_id, self.text_matrices[pos]))
    }

    #[inline]
    pub(crate) fn entry_bytes(&self, entry_idx: usize) -> &[u8] {
        let (start, len, _) = self.entries[entry_idx];
        &self.bytes[start as usize..(start + len) as usize]
    }

    #[inline]
    pub(crate) fn entry_group(&self, entry_idx: usize) -> u32 {
        self.entries[entry_idx].2
    }
}

/// Flat sidecar storage for text run boxes, glyph boxes, and kept-string indices computed during
/// `walk_page`, avoiding round-trip serialization through `RecordBatch`.
#[derive(Default)]
pub(crate) struct TextGeometry {
    run_rects: Vec<[f64; 4]>,
    glyph_rects: Vec<crate::models::Bounds>,
    glyph_ends: Vec<u32>,
    kept: Vec<u32>,
    leaves: Vec<TextGeometryLeaf>,
}

#[derive(Clone, Copy)]
pub(crate) struct TextGeometryLeaf {
    leaf_index: u32,
    run_start: u32,
    run_end: u32,
    glyph_start: u32,
    glyph_end: u32,
    kept_start: u32,
    kept_end: u32,
    has_kept: bool,
}

#[derive(Clone, Copy)]
struct TextGeometryMark {
    run_start: u32,
    glyph_start: u32,
    kept_start: u32,
}

impl TextGeometry {
    #[inline]
    fn mark(&self) -> TextGeometryMark {
        TextGeometryMark {
            run_start: self.run_rects.len() as u32,
            glyph_start: self.glyph_rects.len() as u32,
            kept_start: self.kept.len() as u32,
        }
    }

    fn rollback(&mut self, mark: TextGeometryMark) {
        self.run_rects.truncate(mark.run_start as usize);
        self.glyph_ends.truncate(mark.run_start as usize);
        self.glyph_rects.truncate(mark.glyph_start as usize);
        self.kept.truncate(mark.kept_start as usize);
    }

    fn finish_leaf(&mut self, leaf_index: usize, mark: TextGeometryMark, orig_run_count: usize) {
        let kept_start = mark.kept_start as usize;
        let has_kept = if self.kept.len() - kept_start == orig_run_count {
            self.kept.truncate(kept_start);
            false
        } else {
            true
        };
        self.leaves.push(TextGeometryLeaf {
            leaf_index: leaf_index as u32,
            run_start: mark.run_start,
            run_end: self.run_rects.len() as u32,
            glyph_start: mark.glyph_start,
            glyph_end: self.glyph_rects.len() as u32,
            kept_start: mark.kept_start,
            kept_end: self.kept.len() as u32,
            has_kept,
        });
    }

    fn byte_len(&self) -> usize {
        self.run_rects.len() * std::mem::size_of::<[f64; 4]>()
            + self.glyph_rects.len() * std::mem::size_of::<crate::models::Bounds>()
            + self.glyph_ends.len() * std::mem::size_of::<u32>()
            + self.kept.len() * std::mem::size_of::<u32>()
            + self.leaves.len() * std::mem::size_of::<TextGeometryLeaf>()
    }

    #[cfg(not(target_arch = "wasm32"))]
    #[inline]
    pub(crate) fn cursor_at(&self, start_leaf: usize) -> usize {
        self.leaves
            .partition_point(|e| (e.leaf_index as usize) < start_leaf)
    }

    #[inline]
    pub(crate) fn next_for_leaf(
        &self,
        leaf_index: usize,
        cursor: &mut usize,
    ) -> Option<TextGeometryLeaf> {
        while self
            .leaves
            .get(*cursor)
            .is_some_and(|e| (e.leaf_index as usize) < leaf_index)
        {
            *cursor += 1;
        }
        match self.leaves.get(*cursor) {
            Some(&entry) if entry.leaf_index as usize == leaf_index => {
                *cursor += 1;
                Some(entry)
            }
            _ => None,
        }
    }

    pub(crate) fn rects_of(&self, entry: TextGeometryLeaf) -> crate::content_model::Rects {
        let slice = &self.run_rects[entry.run_start as usize..entry.run_end as usize];
        let to_bounds = |r: [f64; 4]| {
            (r[0].is_finite() && r[1].is_finite() && r[2].is_finite() && r[3].is_finite())
                .then(|| crate::models::Bounds::new(r[0], r[1], r[2], r[3]))
        };
        match slice.len() {
            0 => crate::content_model::Rects::Empty,
            1 => crate::content_model::Rects::One(to_bounds(slice[0])),
            _ => crate::content_model::Rects::Many(slice.iter().copied().map(to_bounds).collect()),
        }
    }

    pub(crate) fn glyph_rects_of(
        &self,
        entry: TextGeometryLeaf,
    ) -> crate::content_model::Runs<crate::models::Bounds> {
        let items = self.glyph_rects[entry.glyph_start as usize..entry.glyph_end as usize].to_vec();
        let ends = self.glyph_ends[entry.run_start as usize..entry.run_end as usize].to_vec();
        crate::content_model::Runs::from_parts(items, ends)
    }

    #[inline]
    pub(crate) fn kept_of(&self, entry: TextGeometryLeaf) -> Option<&[u32]> {
        entry
            .has_kept
            .then(|| &self.kept[entry.kept_start as usize..entry.kept_end as usize])
    }

    #[cfg(test)]
    fn run_rects_value(&self, leaf_index: usize) -> Option<Value> {
        let pos = self
            .leaves
            .binary_search_by_key(&(leaf_index as u32), |e| e.leaf_index)
            .ok()?;
        let entry = self.leaves[pos];
        let slice = &self.run_rects[entry.run_start as usize..entry.run_end as usize];
        let num = |v: f64| {
            serde_json::Number::from_f64(v)
                .map(Value::Number)
                .unwrap_or(Value::Null)
        };
        Some(Value::Array(
            slice
                .iter()
                .map(|r| Value::Array(r.iter().copied().map(num).collect()))
                .collect(),
        ))
    }
}

/// The lists of a path's subpaths kept when it is painted, for the subpaths of the paths
/// after it: not a list of a few points made per subpath (a map has millions).
#[derive(Default)]
struct Subpaths(Vec<Vec<[f64; 2]>>);

impl Subpaths {
    /// Lists kept, and the most room a kept list may have.
    const KEPT: usize = 64;
    const ROOM: usize = 256;

    /// A subpath's list of points, starting with `first`.
    fn points(&mut self, first: [f64; 2]) -> Vec<[f64; 2]> {
        match self.0.pop() {
            Some(mut list) => {
                list.push(first);
                list
            }
            None => vec![first],
        }
    }

    /// Takes back a painted path's lists, emptied (those with much room are dropped).
    fn keep(&mut self, shape: &mut Vec<Vec<[f64; 2]>>) {
        for mut list in shape.drain(..) {
            if self.0.len() < Self::KEPT && list.capacity() <= Self::ROOM {
                list.clear();
                self.0.push(list);
            }
        }
    }
}

#[derive(Clone, Copy)]
enum ResourceOwner {
    /// Indirect `/Resources` dictionary object (`doc.get_object(id)` is `/Resources`).
    ResourcesDict(ObjectId),
    /// Page, `/Pages`, or Form XObject carrying a direct `/Resources` dictionary entry.
    ObjectWithResources(ObjectId),
}

fn hex_encode_bytes(bytes: &[u8]) -> String {
    const HEX: &[u8; 16] = b"0123456789abcdef";
    let mut out = String::with_capacity(bytes.len() * 2);
    for &b in bytes {
        out.push(HEX[(b >> 4) as usize] as char);
        out.push(HEX[(b & 0x0f) as usize] as char);
    }
    out
}

/// Resolves the indirect object holding a direct resource dictionary entry under
/// `resources[category][name]` (ISO 32000-1, 7.8.3 Table 33).
fn direct_resource_ref(
    resources: &Dictionary,
    resources_owner: Option<ResourceOwner>,
    category: &[u8],
    name: &[u8],
) -> Option<Value> {
    let (owner_id, kind) = if let Some(Object::Reference(sub_id)) = resources.get_opt(category) {
        (*sub_id, "subdict")
    } else {
        match resources_owner? {
            ResourceOwner::ResourcesDict(id) => (id, "res"),
            ResourceOwner::ObjectWithResources(id) => (id, "obj"),
        }
    };
    Some(json!({
        "owner": format!("{}:{}", owner_id.0, owner_id.1),
        "kind": kind,
        "nameHex": hex_encode_bytes(name),
    }))
}

#[derive(Clone)]
enum CachedPatternRef {
    ObjectId(String),
    Resource(Value),
}

/// A font's widths, its sidecar `font_metas` index, and whether it carries an `objectId`.
type FontCacheEntry = (Option<std::sync::Arc<FontWidths>>, u32, bool);
type DocumentFontsCache = FastMap<ObjectId, Option<std::sync::Arc<FontWidths>>>;
type ColorSpaceCacheEntry = (StateSpace, ColorValues);
type PatternCacheEntry = Option<(CachedPatternRef, Matrix, Option<std::rc::Rc<[u8]>>)>;

#[derive(Clone)]
enum CachedSMask {
    Unset,
    None,
    Active(Option<Box<CachedSMaskMeta>>),
}

#[derive(Clone)]
struct CachedSMaskMeta {
    group: String,
    subtype: Option<String>,
    backdrop: Option<Vec<f64>>,
    transfer_function: Option<String>,
}

#[derive(Clone)]
struct CachedDash {
    dashed: bool,
    array: Option<std::rc::Rc<[f64]>>,
    phase: f64,
}

#[derive(Clone)]
struct ParsedExtGState {
    font: Option<(ObjectId, f64)>,
    fill_alpha: Option<f64>,
    stroke_alpha: Option<f64>,
    line_width: Option<f64>,
    line_cap: Option<i64>,
    dash: Option<CachedDash>,
    smask: CachedSMask,
    blend: Option<(bool, Option<std::rc::Rc<str>>)>,
}

#[derive(Clone)]
enum ExtGStateCacheEntry {
    Missing,
    Dict(std::rc::Rc<ParsedExtGState>),
}

struct Walker<'a> {
    oc: &'a OcConfig,
    doc: &'a Document,
    parents: &'a FastMap<i64, Object>,
    /// DeviceCMYK, which the operators `k` and `K` set.
    cmyk: StateSpace,
    leaves: RecordBatch,
    /// The clip paths that are not rectangles, each once.
    clip_table: Vec<std::rc::Rc<ClipShape>>,
    /// The clip paths that apply to an object, as places in `clip_table`. Objects have the number of
    /// their list.
    clip_lists: Vec<Vec<usize>>,
    /// Estimated size of the clip paths that are kept.
    clip_bytes: std::rc::Rc<std::cell::Cell<u64>>,
    /// The clip paths in all lists.
    clip_uses: usize,
    /// Enclosing stream depth where an extension hook stopped painting subsequent operations.
    stream_unpainted: usize,
    /// Enclosing Form/Image XObject depth hidden by `/OC` (ISO 32000-1, 8.11.3.3).
    xobject_oc_hidden: usize,
    active_forms: FastSet<ObjectId>,
    operations: usize,
    /// Operands of the operations that do not only have numbers, see [`operands`], and as many more
    /// as take the time of what else an operation needs.
    operands: usize,
    /// The work for them that `share` has.
    counted_work: Cell<u64>,
    decoded_bytes: usize,
    /// Approximate size of the marks kept, in `sequences` as well.
    mark_bytes: usize,
    /// The part of them that the page keeps, without the records.
    kept_mark_bytes: u64,
    /// The marks around objects and sequences, by the number that these have as `markList`.
    mark_lists: Vec<MarkList>,
    /// Bytes of the strings shown, which is about the number of glyphs.
    glyphs: u64,
    /// Strings shown.
    strings: u64,
    /// Clips made of the shapes of a text.
    text_clips: u32,
    /// Points of the path that is being built.
    path_points: u64,
    /// The page's part of what is read at the same time.
    share: Option<&'a PageShare>,
    /// Work done for colours, up to `MAX_COLOR_WORK`.
    color_work: u64,
    /// Whether optional content is hidden, by the address of the dictionary that has the property
    /// and the property's name in it.
    oc_hidden: FastMap<(usize, Vec<u8>), bool>,
    /// Per font resource (resources pointer, name): cached widths and metadata record fields.
    fonts: FastMap<(usize, String), FontCacheEntry>,
    /// Per indirect font object selected via `ExtGState` `/Font`: cached widths and metadata.
    fonts_by_id: FastMap<ObjectId, FontCacheEntry>,
    /// Last font resource lookup (`(resources_ptr, font_name)` -> entry) for O(1) text show hits.
    last_font: Option<(usize, Option<std::rc::Rc<str>>, FontCacheEntry)>,
    /// Per colour-space resource `(resources_ptr, name)`: cached space, initial color, alpha tag.
    color_spaces: FastMap<(usize, Vec<u8>), ColorSpaceCacheEntry>,
    /// Last colour-space resource lookup for O(1) repeated `cs`/`CS` hits.
    last_cs: Option<(usize, Vec<u8>, ColorSpaceCacheEntry)>,
    /// Per pattern resource `(resources_ptr, name)`: cached `(objectId, matrix, encoded_identity)`.
    patterns: FastMap<(usize, Vec<u8>), PatternCacheEntry>,
    /// Last pattern resource lookup for zero-allocation repeated `scn`/`SCN` hits.
    last_pattern: Option<(usize, Vec<u8>, PatternCacheEntry)>,
    /// Per ExtGState resource `(resources_ptr, name)`: cached graphics state attributes.
    ext_gstates: FastMap<(usize, Vec<u8>), ExtGStateCacheEntry>,
    /// Last ExtGState resource lookup for O(1) repeated `gs` hits.
    last_gs: Option<(usize, Vec<u8>, ExtGStateCacheEntry)>,
    /// Pooled subpath vectors reused across path operators.
    subpaths: Subpaths,
    /// Reusable character-code scratch buffer for `glyph_cells`.
    codes_scratch: Vec<(u32, usize)>,
    /// The strings that the text leaves show.
    text_operands: TextOperands,
    /// Run rectangles, glyph boxes, and kept-string indices for text leaves.
    text_geometry: TextGeometry,
    /// Deduplicated encoded `fontMetadata` payloads referenced by `TextLeafOp::font_meta_id`.
    font_metas: Vec<Box<[u8]>>,
    /// Deduplicated `(fontSize, CTM[0..4] * Tm[0..4])` transforms referenced by `TextLeafOp::transform_id`.
    text_transforms: Vec<crate::content_model::TextTransform>,
    text_transform_map: FastMap<[u64; 5], u32>,
    last_text_transform: Option<([u64; 5], u32)>,
    /// Document-level cached readings shared across pages (`DocumentReading`).
    reading: &'a DocumentReading,
    /// Every marked-content sequence with an MCID, painted or not: `(stream, mcid)`.
    sequences: Vec<crate::content_model::MarkedSequence>,
    /// First operator state or operand violation encountered (ISO 32000-2, Figure 9 / Annex A).
    state_violation: Option<String>,
    /// What the walk left out, and why.
    unread: Vec<String>,
    /// Whether an unread failure affected the page as a whole (rather than specific MCIDs).
    unread_all: bool,
    /// Specific `(stream, mcid)` sequences that experienced an unread XObject/form failure.
    unread_sequences: FastSet<(Option<ObjectId>, i64)>,
    /// First ISO 32000-1 content-stream syntax/operator defect per walked stream (`""` = page).
    stream_syntax_defects: BTreeMap<String, String>,
    /// Marked-content sequences begun so far (numbers each sequence instance).
    sequence_count: u64,
    /// Colour operators whose operand count does not match their colour space (ISO 32000-1,
    /// 8.6.8): the first ones as messages.
    invalid_colours: Vec<String>,
}
impl<'a> Walker<'a> {
    fn new(
        doc: &'a Document,
        parents: &'a FastMap<i64, Object>,
        reading: &'a DocumentReading,
    ) -> Self {
        Walker {
            oc: reading.oc(doc),
            doc,
            parents,
            cmyk: StateSpace::from_space(reading.colors.cmyk()),
            reading,
            leaves: RecordBatch::default(),
            clip_table: Vec::new(),
            clip_lists: Vec::new(),
            clip_uses: 0,
            clip_bytes: Default::default(),
            stream_unpainted: 0,
            xobject_oc_hidden: 0,
            active_forms: FastSet::default(),
            operations: 0,
            operands: 0,
            counted_work: Cell::new(0),
            decoded_bytes: 0,
            mark_bytes: 0,
            kept_mark_bytes: 0,
            mark_lists: Vec::new(),
            glyphs: 0,
            text_clips: 0,
            strings: 0,
            path_points: 0,
            share: None,
            color_work: 0,
            oc_hidden: FastMap::default(),
            fonts: FastMap::default(),
            fonts_by_id: FastMap::default(),
            last_font: None,
            color_spaces: FastMap::default(),
            last_cs: None,
            patterns: FastMap::default(),
            last_pattern: None,
            ext_gstates: FastMap::default(),
            last_gs: None,
            subpaths: Default::default(),
            codes_scratch: Vec::new(),
            text_operands: TextOperands::default(),
            text_geometry: TextGeometry::default(),
            font_metas: Vec::new(),
            text_transforms: Vec::new(),
            text_transform_map: FastMap::default(),
            last_text_transform: None,
            sequences: Vec::new(),
            state_violation: None,
            unread: Vec::new(),
            unread_all: false,
            unread_sequences: FastSet::default(),
            stream_syntax_defects: BTreeMap::new(),
            sequence_count: 0,
            invalid_colours: Vec::new(),
        }
    }

    fn intern_font_meta(&mut self, metadata: &Value) -> (u32, bool) {
        let has_object_id = metadata.get("objectId").and_then(Value::as_str).is_some();
        let bytes = encoded(metadata);
        let id = self.font_metas.len() as u32;
        self.font_metas.push(bytes.to_vec().into_boxed_slice());
        (id, has_object_id)
    }

    #[inline]
    fn intern_text_transform(&mut self, state: &State) -> u32 {
        let font_size = if state.font_size.is_finite() {
            state.font_size.abs()
        } else {
            12.0
        };
        let ctm = if state.ctm.iter().all(|v| v.is_finite()) {
            state.ctm
        } else {
            IDENTITY
        };
        let tm = if state.text_known && state.text_matrix.iter().all(|v| v.is_finite()) {
            state.text_matrix
        } else {
            IDENTITY
        };
        let dir = [
            ctm[0] * tm[0] + ctm[2] * tm[1],
            ctm[1] * tm[0] + ctm[3] * tm[1],
            ctm[0] * tm[2] + ctm[2] * tm[3],
            ctm[1] * tm[2] + ctm[3] * tm[3],
        ];
        let key = [
            font_size.to_bits(),
            dir[0].to_bits(),
            dir[1].to_bits(),
            dir[2].to_bits(),
            dir[3].to_bits(),
        ];
        if let Some((last_key, id)) = self.last_text_transform {
            if last_key == key {
                return id;
            }
        }
        let id = *self.text_transform_map.entry(key).or_insert_with(|| {
            let next = self.text_transforms.len() as u32;
            self.text_transforms
                .push(crate::content_model::TextTransform { font_size, dir });
            next
        });
        self.last_text_transform = Some((key, id));
        id
    }

    /// The widths of a font, read once for each font object of the document.
    fn font_widths(
        &self,
        resources: &Dictionary,
        resource_name: Option<&str>,
    ) -> Result<Option<std::sync::Arc<FontWidths>>, String> {
        let Some(font_object) = font_resource(self.doc, resources, resource_name)? else {
            return Ok(None);
        };
        self.font_widths_for_object(font_object)
    }

    fn font_widths_for_object(
        &self,
        font_object: &Object,
    ) -> Result<Option<std::sync::Arc<FontWidths>>, String> {
        let read = |values| {
            let widths = font_object_widths(self.doc, font_object, values);
            Ok::<_, String>(widths?.map(Arc::new))
        };
        let reading = self.reading;
        let Object::Reference(id) = font_object else {
            return read(&reading.font_values);
        };
        let key = *id;
        if let Some(known) = reading
            .fonts
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .get(&key)
        {
            return Ok(known.clone());
        }
        let widths = read(&reading.font_values)?;
        Ok(reading
            .fonts
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .entry(key)
            .or_insert(widths)
            .clone())
    }
    /// The part of [`Walker::kept_bytes`] for clip paths.
    fn clip_memory(&self) -> u64 {
        self.clip_bytes.get() + self.clip_uses as u64 * page_budget::CLIP_USE_BYTES
    }
    /// Estimates what the content that was read takes in memory.
    fn kept_bytes(&self) -> u64 {
        self.leaves.len() as u64 * page_budget::RECORD_BYTES
            + self.glyphs * page_budget::GLYPH_BYTES
            + self.strings * page_budget::STRING_BYTES
            + self.mark_bytes as u64
            + self.clip_memory()
            + self.path_points * PATH_POINT_BYTES
    }
    /// Adds the work for the operations since the last call.
    fn count_work(&self, share: &PageShare) {
        let work = page_budget::work(0, self.operations, self.operands);
        share.add_work(work - self.counted_work.replace(work));
    }
    /// Waits for other pages if there is no room for what the page takes by now. An error if it
    /// takes too much.
    fn check_size(&self) -> Result<(), String> {
        let kept = self.kept_bytes();
        if kept > page_budget::MAX_PAGE_BYTES {
            return Err(error(PAGE_LIMIT));
        }
        if let Some(share) = self.share {
            self.count_work(share);
            // The records are decoded while they are still kept.
            let bytes = kept
                + (self.decoded_bytes + 2 * self.leaves.byte_len() + self.text_geometry.byte_len())
                    as u64;
            if !share.need(bytes) {
                return Err(error(page_budget::DOCUMENT_LIMIT));
            }
        }
        Ok(())
    }
    /// Notes why part of the page was not read (page-wide scope).
    fn leave_out(&mut self, reason: String) {
        if self.unread.len() < MAX_REASONS && !self.unread.contains(&reason) {
            self.unread.push(reason);
        }
        self.unread_all = true;
    }
    /// Notes why part of the page was not read, scoping the unread marker to the enclosing MCID
    /// sequence(s) when inside marked content and falling back to page-wide scope otherwise.
    fn leave_out_in_marks(&mut self, reason: String, marks: &MarkStack) {
        if self.unread.len() < MAX_REASONS && !self.unread.contains(&reason) {
            self.unread.push(reason);
        }
        let mut scoped = false;
        for m in &marks.0 {
            if let Some(mcid) = m.mark.mcid {
                self.unread_sequences.insert((m.mark.stream_id, mcid));
                scoped = true;
            }
        }
        if !scoped {
            self.unread_all = true;
        }
    }
    /// Reads what the annotations of the page paint, if text can be among it. What is wrong with an
    /// appearance is no fault of the content of the page.
    fn walk_appearances(&mut self, page: &Dictionary) -> Appearances {
        let doc = self.doc;
        let mut found = Appearances {
            start: self.leaves.len(),
            needed: self.leaves.len(),
            ..Appearances::default()
        };
        let annotations = page.get_opt(b"Annots");
        let annotations = annotations.and_then(|list| resolve(doc, list).ok()?.as_array().ok());
        self.operands += 2 * annotations.map_or(0, Vec::len);
        let mut shown = Vec::new();
        let mut other_states = Vec::new();
        let mut seen_states = FastSet::default();
        for annotation in annotations.into_iter().flatten() {
            let Ok(annotation) = dict(doc, annotation) else {
                continue;
            };
            let Some((now, states)) = Appearance::form_of(doc, self.oc, annotation) else {
                continue;
            };
            shown.extend(now.and_then(|form| Appearance::of(doc, annotation, form)));
            // Many annotations can share their states.
            let states = states.filter(|&states| seen_states.insert(states as *const Dictionary));
            for (_, form) in states.into_iter().flatten() {
                self.operands += 1;
                other_states.extend(Appearance::of(doc, annotation, form));
            }
        }
        // Nothing is behind what is painted later.
        let up_to = |last: Option<usize>| last.map_or(0, |last| last + 1);
        let texts = up_to(shown.iter().rposition(|appearance| appearance.has_text));
        let fields = up_to(
            shown
                .iter()
                .rposition(|appearance| appearance.field.is_some()),
        );
        let needed = texts.max(fields);
        // Of the rest, only the fonts matter: once for each form, and also in other states, such as
        // the mark of a check box that is off (ISO 14289-1, 7.21.4.1).
        let rest = shown.split_off(needed);
        let mut seen_forms = FastSet::default();
        let mut is_new = |appearance: &Appearance| {
            let form = appearance.form.as_reference();
            appearance.has_fonts && form.map_or(true, |form| seen_forms.insert(form))
        };
        shown.iter().for_each(|appearance| {
            is_new(appearance);
        });
        shown.extend(rest.into_iter().chain(other_states).filter(is_new));
        if shown.is_empty() {
            return found;
        }
        let sequences = std::mem::take(&mut self.sequences);
        let state_violation = self.state_violation.take();
        let syntax_defects = std::mem::take(&mut self.stream_syntax_defects);
        let invalid_colours = std::mem::take(&mut self.invalid_colours);
        let unread = std::mem::take(&mut self.unread);
        let unread_all = std::mem::replace(&mut self.unread_all, false);
        let unread_sequences = std::mem::take(&mut self.unread_sequences);

        // Each appearance is painted like a form, by a content of its own.
        let mut forms = Dictionary::new();
        for (index, appearance) in shown.iter().enumerate() {
            forms.set(index.to_string(), appearance.form.clone());
        }
        let mut resources = Dictionary::new();
        resources.set("XObject", forms);
        for (index, appearance) in shown.iter().enumerate() {
            let state = State {
                ctm: appearance.placement,
                ..State::default()
            };
            let start = self.leaves.len();
            let content = format!("/{index} Do");
            let walked = self.walk(
                content.as_bytes(),
                &resources,
                None,
                None,
                None,
                state,
                &mut MarkStack::default(),
                0,
            );
            if appearance.has_text {
                found.with_text.push(start..self.leaves.len());
            }
            if index < needed {
                found.needed = self.leaves.len();
            }
            let is_incomplete =
                walked.is_err() || !self.unread.is_empty() || self.color_work > MAX_COLOR_WORK;
            // What only fields need says nothing about the texts.
            found.is_incomplete |= is_incomplete && index < texts;
            found.lacks_fields |= is_incomplete && index < fields;
            if walked.is_err() {
                break;
            }
        }
        if !found.lacks_fields {
            let fields = shown.iter().filter_map(|appearance| appearance.field);
            found.fields.extend(fields);
        }

        self.sequences = sequences;
        self.state_violation = state_violation;
        self.stream_syntax_defects = syntax_defects;
        self.invalid_colours = invalid_colours;
        self.unread = unread;
        self.unread_all = unread_all;
        self.unread_sequences = unread_sequences;
        found
    }
    /// Maximum outline vertices retained on a leaf (subpaths, stroke outlines, clip shapes).
    fn outline_cap(&self) -> usize {
        1 << 20
    }
    fn owner(&self, key: Option<i64>, mcid: i64) -> Option<String> {
        let entry = key.and_then(|k| self.parents.get(&k))?;
        let entry = match resolve(self.doc, entry) {
            Err(_) => return None,
            Ok(entry) => entry,
        };
        let Object::Array(items) = entry else {
            return None;
        };
        usize::try_from(mcid)
            .ok()
            .and_then(|i| items.get(i))
            .and_then(object_id)
    }
    /// The clip paths that apply to an object, by the number that the object has as `clipList`.
    fn take_clip_lists(&mut self) -> Vec<ClipList> {
        use std::rc::Rc;
        let shapes = std::mem::take(&mut self.clip_table).into_iter();
        let shapes: Vec<Arc<Value>> = shapes
            .map(|shape| Rc::try_unwrap(shape).map_or_else(|s| s.value.clone(), |s| s.value))
            .map(Arc::new)
            .collect();
        let lists = std::mem::take(&mut self.clip_lists).into_iter();
        lists
            .map(|list| list.into_iter().map(|at| shapes[at].clone()).collect())
            .collect()
    }
    /// The number of the list of clip paths that apply to an object.
    fn clip_list(&mut self, clips: &Clips) -> usize {
        if let Some(list) = clips.list.get() {
            return list;
        }
        let table = &mut self.clip_table;
        let places = clips.shapes().map(|shape| {
            let place = shape.place.get().unwrap_or_else(|| {
                table.push(shape.clone());
                table.len() - 1
            });
            shape.place.set(Some(place));
            place
        });
        let mut places: Vec<usize> = places.collect();
        places.reverse();
        self.clip_uses += places.len();
        self.clip_lists.push(places);
        let list = self.clip_lists.len() - 1;
        clips.list.set(Some(list));
        list
    }
    /// The number of the list of the marks around an object, if there are any.
    fn mark_list(&mut self, marks: &MarkStack) -> Option<usize> {
        let inmost = marks.0.last()?;
        if inmost.list.get().is_none() {
            let list: MarkList = marks.0.iter().map(|m| m.mark.clone()).collect();
            let bytes = 64 + 8 * list.len();
            self.mark_bytes += bytes;
            self.kept_mark_bytes += bytes as u64;
            inmost.list.set(Some(self.mark_lists.len()));
            self.mark_lists.push(list);
        }
        inmost.list.get()
    }
    /// Records a painted object (a leaf): common graphics state fields plus per-kind `extra`.
    /// `paint_flags`: bit 0 = fill used, bit 1 = stroke used.
    #[allow(clippy::too_many_arguments)]
    fn leaf(
        &mut self,
        kind: &str,
        stream: Option<&str>,
        marks: &MarkStack,
        state: &State,
        bounds: Option<[f64; 4]>,
        paint_flags: u8,
        extra: impl FnOnce(&mut RecordWriter<'_>),
    ) {
        let artifact = marks.artifact();
        let oc_hidden = marks.oc_hidden() || self.xobject_oc_hidden > 0;
        let need_fill = (paint_flags & 1) != 0;
        let need_stroke = (paint_flags & 2) != 0;
        let stream_unpainted = self.stream_unpainted;
        let fill_c = if need_fill {
            Some(state.resolved_fill(&mut self.color_work))
        } else {
            None
        };
        let stroke_c = if need_stroke {
            Some(state.resolved_stroke(&mut self.color_work))
        } else {
            None
        };
        let clips = state.rare.as_deref().and_then(|r| r.clip_shapes.as_deref());
        let clips = clips.filter(|_| kind != "text");
        let clip_list = clips.map(|clips| self.clip_list(clips));
        let mark_list = self.mark_list(marks);
        self.leaves.push_with(|r| {
            if oc_hidden {
                r.set_bool("ocHidden", oc_hidden);
            }
            r.set_str("kind", kind);
            if stream.is_some() {
                r.set_opt_str("streamObjectId", stream);
            }
            if let Some(list) = mark_list {
                r.set_u64("markList", list as u64);
            }
            r.set_bool("artifact", artifact);
            let path_needs_ctm = stream.is_some()
                || ((paint_flags & 2) != 0 && state.rare.as_deref().is_some_and(|r| r.dashed));
            if !matches!(kind, "path" | "text") || path_needs_ctm {
                r.set_f64_slice("ctm", &state.ctm);
            }
            if bounds.is_some() {
                r.set_opt_f64_slice("bounds", bounds.as_ref().map(|b| b.as_slice()));
            }
            if let Some(fill_c) = &fill_c {
                if fill_c.rgb.is_some() {
                    r.set_opt_f64_slice("fillColor", fill_c.rgb.as_ref().map(|c| c.as_slice()));
                }
            }
            if let Some(stroke_c) = &stroke_c {
                if stroke_c.rgb.is_some() {
                    r.set_opt_f64_slice("strokeColor", stroke_c.rgb.as_ref().map(|c| c.as_slice()));
                }
            }
            let rare = state.rare.as_deref();
            let has_pattern = rare.is_some_and(|r| r.fill_pattern.is_some());
            if fill_c.as_ref().is_some_and(|c| c.rgb.is_none())
                && state.fill_space.paints_unknown(has_pattern)
            {
                r.set_bool("lostFill", true);
            }
            let has_pattern = rare.is_some_and(|r| r.stroke_pattern.is_some());
            if stroke_c.as_ref().is_some_and(|c| c.rgb.is_none())
                && state.stroke_space.paints_unknown(has_pattern)
            {
                r.set_bool("lostStroke", true);
            }
            if kind != "text" && state.text_clip != 0 {
                r.set_i64("textClip", state.text_clip.into());
            }
            if let Some(rare) = state.rare.as_deref() {
                let fill_pat = if need_fill && state.fill_space.is_pattern() {
                    rare.fill_pattern.as_deref()
                } else {
                    None
                };
                if let Some(bytes) = fill_pat {
                    r.set_encoded("fillPattern", bytes);
                }
                let stroke_pat = if need_stroke && state.stroke_space.is_pattern() {
                    rare.stroke_pattern.as_deref()
                } else {
                    None
                };
                if let Some(bytes) = stroke_pat {
                    r.set_encoded("strokePattern", bytes);
                }
                let eff_fill_alpha = state.fill_alpha * rare.group_alpha;
                let eff_stroke_alpha = state.stroke_alpha * rare.group_alpha;
                if need_fill && eff_fill_alpha != 1.0 {
                    r.set_f64("fillAlpha", eff_fill_alpha);
                }
                if need_stroke && eff_stroke_alpha != 1.0 {
                    r.set_f64("strokeAlpha", eff_stroke_alpha);
                }
                if rare.soft_mask {
                    r.set_bool("ownSoftMask", rare.soft_mask);
                }
                let smask_grp = if rare.soft_mask {
                    rare.soft_mask_group.as_deref()
                } else {
                    None
                };
                if smask_grp.is_some() {
                    r.set_option("softMaskGroup", smask_grp);
                }
                if rare.blend_mode.is_some() {
                    r.set_opt_str("blendModeName", rare.blend_mode.as_deref());
                }
                if let Some(enc) = rare.groups_encoded.as_deref() {
                    r.set_encoded("groups", enc);
                }
            } else {
                if need_fill && state.fill_alpha != 1.0 {
                    r.set_f64("fillAlpha", state.fill_alpha);
                }
                if need_stroke && state.stroke_alpha != 1.0 {
                    r.set_f64("strokeAlpha", state.stroke_alpha);
                }
            }
            if state.clip_null {
                r.set_bool("clipNull", state.clip_null);
            }
            if need_fill && state.fill_alpha != 1.0 {
                r.set_f64("ownFillAlpha", state.fill_alpha);
            }
            if need_stroke && state.stroke_alpha != 1.0 {
                r.set_f64("ownStrokeAlpha", state.stroke_alpha);
            }
            if state.clip.is_some() {
                r.set_opt_f64_slice("clipBounds", state.clip.as_ref().map(|c| c.as_slice()));
            }
            extra(r);
            if stream_unpainted > 0 {
                r.set_bool("streamUnpainted", true);
            }
            // A colour operand with fewer components than its colour space cannot paint that part
            // of a fill/stroke (or stencil image mask); record the effective operator for renderers.
            let fill_short = fill_c.as_ref().is_some_and(|c| c.short);
            let stroke_short = stroke_c.as_ref().is_some_and(|c| c.short);
            if kind == "path" && (fill_short || stroke_short) {
                let op = r
                    .get("operator")
                    .and_then(|o| o.as_str().map(str::to_string))
                    .unwrap_or_default();
                let fills = matches!(op.as_str(), "f" | "F" | "f*" | "B" | "B*" | "b" | "b*");
                let strokes = matches!(op.as_str(), "S" | "s" | "B" | "B*" | "b" | "b*");
                let (fills, strokes) = (fills && !fill_short, strokes && !stroke_short);
                let raster = match (fills, strokes) {
                    (true, true) => None,
                    (true, false) => Some(if op.ends_with('*') { "f*" } else { "f" }),
                    (false, true) => Some(if op.starts_with(['b', 's']) { "s" } else { "S" }),
                    (false, false) => {
                        r.set_bool("streamUnpainted", true);
                        None
                    }
                };
                if let Some(raster) = raster.filter(|raster| *raster != op) {
                    r.set_str("rasterOperator", raster);
                }
            }
            if kind == "image" && fill_short && r.get("stencil") == Some(Value::Bool(true)) {
                r.set_bool("streamUnpainted", true);
            }
            if let Some(list) = clip_list {
                r.set_u64("clipList", list as u64);
            }
        });
    }
    /// Records a colour operator whose operand count does not match its colour space.
    fn invalid_colour(&mut self, operator: &str, given: usize, space: &Space) {
        if self.invalid_colours.len() >= 100 {
            return;
        }
        let name = match space {
            Space::Gray => "DeviceGray",
            Space::Rgb => "DeviceRGB",
            Space::CalRgb(_) => "CalRGB",
            Space::Cmyk(_) => "DeviceCMYK",
            Space::CalGray(_) => "CalGray",
            Space::Icc { .. } => "ICCBased",
            Space::Lab { .. } => "Lab",
            Space::Indexed { .. } => "Indexed",
            Space::Tint { components: 1, .. } => "Separation",
            Space::Tint { .. } => "DeviceN",
            Space::Pattern(_) => "Pattern",
            Space::Unknown(_) => "unknown",
        };
        let need = space.components();
        self.invalid_colours.push(format!("Color operator '{operator}' has {given} operand{} where its color space ({name}) needs {need} (ISO 32000-1, 8.6.8)", if given==1 {""} else {"s"}));
    }
    #[allow(clippy::too_many_arguments)]
    fn walk(
        &mut self,
        bytes: &[u8],
        resources: &Dictionary,
        resources_owner: Option<ResourceOwner>,
        key: Option<i64>,
        stream: Option<String>,
        initial: State,
        marks: &mut MarkStack,
        depth: usize,
    ) -> Result<(), String> {
        if depth >= MAX_DEPTH {
            return Err(error("Form nesting limit"));
        }
        let cleaned = nul_as_whitespace(bytes);
        let stream_id = stream.as_deref().and_then(crate::structure_model::parse_id);
        let defect_key = stream.as_deref().unwrap_or("");
        let mut check_syntax = !self.stream_syntax_defects.contains_key(defect_key);
        let mut compatibility = 0usize;
        let mut state = initial;
        state.base_ctm = state.ctm;
        let mut stack = Vec::new();
        let inherited_marks = marks.0.len();
        let mut path_box: Option<[f64; 4]> = None;
        // ISO 32000-1 Table 59: consecutive `m` overrides the previous `m` leaving no vestige.
        // Defer extending `path_box` until a segment, close, or paint commits it.
        let mut pending_move: Option<[f64; 2]> = None;
        // Device-space subpaths with flattened curves, for filled-area hit tests.
        let mut shape: Vec<Vec<[f64; 2]>> = Vec::new();
        // Per subpath of `shape`: whether it is closed (h, re, or s/b/b* for the last one).
        let mut closed: Vec<bool> = Vec::new();
        let mut clip_pending = false;
        let mut clip_even_odd = false;
        let mut objects = ObjectState::PAGE;
        // Identifiers of marked content that this painting of the stream has used.
        let mut identifiers: FastSet<i64> = FastSet::default();
        /// Why an operator failed. A `Skip` costs only that operator.
        enum StepErr {
            Skip(String),
            Stop(String),
        }
        impl From<String> for StepErr {
            fn from(reason: String) -> Self {
                StepErr::Skip(reason)
            }
        }
        #[inline(always)]
        fn num0(nums: Option<&[f64]>, ops: Option<&[Object]>) -> bool {
            match nums {
                Some(n) => n.is_empty(),
                None => ops.is_some_and(<[Object]>::is_empty),
            }
        }
        #[inline(always)]
        fn num1(nums: Option<&[f64]>, ops: Option<&[Object]>) -> Option<f64> {
            match nums {
                Some(&[a]) => Some(a),
                Some(_) => None,
                None => match ops? {
                    [a] => direct_f64(a),
                    _ => None,
                },
            }
        }
        #[inline(always)]
        fn num2(nums: Option<&[f64]>, ops: Option<&[Object]>) -> Option<(f64, f64)> {
            match nums {
                Some(&[a, b]) => Some((a, b)),
                Some(_) => None,
                None => match ops? {
                    [a, b] => Some((direct_f64(a)?, direct_f64(b)?)),
                    _ => None,
                },
            }
        }
        #[inline(always)]
        fn num3(nums: Option<&[f64]>, ops: Option<&[Object]>) -> Option<(f64, f64, f64)> {
            match nums {
                Some(&[a, b, c]) => Some((a, b, c)),
                Some(_) => None,
                None => match ops? {
                    [a, b, c] => Some((direct_f64(a)?, direct_f64(b)?, direct_f64(c)?)),
                    _ => None,
                },
            }
        }
        #[inline(always)]
        fn num4(nums: Option<&[f64]>, ops: Option<&[Object]>) -> Option<(f64, f64, f64, f64)> {
            match nums {
                Some(&[a, b, c, d]) => Some((a, b, c, d)),
                Some(_) => None,
                None => match ops? {
                    [a, b, c, d] => Some((
                        direct_f64(a)?,
                        direct_f64(b)?,
                        direct_f64(c)?,
                        direct_f64(d)?,
                    )),
                    _ => None,
                },
            }
        }
        #[inline(always)]
        fn num6(nums: Option<&[f64]>, ops: Option<&[Object]>) -> Option<[f64; 6]> {
            match nums {
                Some(&[a, b, c, d, e, f]) => Some([a, b, c, d, e, f]),
                Some(_) => None,
                None => match ops? {
                    [a, b, c, d, e, f] => Some([
                        direct_f64(a)?,
                        direct_f64(b)?,
                        direct_f64(c)?,
                        direct_f64(d)?,
                        direct_f64(e)?,
                        direct_f64(f)?,
                    ]),
                    _ => None,
                },
            }
        }
        let mut inline_dict_cache: (Vec<u8>, Vec<u8>) = (Vec::new(), Vec::new());
        let mut step = |op_index: usize,
                        fast_op: lopdf::content::FastOp<'_>|
         -> Result<(), String> {
            self.operations += 1;
            if self.operations > MAX_ITEMS {
                return Err(error(OPERATION_LIMIT));
            }
            if op_index.is_multiple_of(1024) {
                crate::wasm_memory::grow_ahead();
            }
            if self.leaves.byte_len() + self.mark_bytes > MAX_RECORD_BYTES {
                // What was recorded would take several times its size to decode.
                if let Some(share) = self.share {
                    share.add_extra(self.kept_bytes() - self.clip_memory());
                }
                self.leaves = RecordBatch::default();
                self.sequences = Vec::new();
                self.mark_lists = Vec::new();
                self.kept_mark_bytes = 0;
                return Err(error("page record limit"));
            }
            if op_index.is_multiple_of(64) {
                self.check_size()?;
            }
            let (operator, fast_nums, general_ops): (&str, Option<&[f64]>, Option<&[Object]>) =
                match fast_op {
                    lopdf::content::FastOp::Numeric {
                        operator,
                        ref nums,
                        len,
                    } => (operator, Some(&nums[..len as usize]), None),
                    lopdf::content::FastOp::InlineImage(img) => {
                        if objects.0 & 1 == 0 {
                            if let Err(operator) = objects.next("BI") {
                                self.state_violation.get_or_insert_with(||format!("Operator '{operator}' is not permitted at this point (ISO 32000-2, Figure 9)"));
                            }
                        }
                        let im_val = img.entries[..img.len as usize]
                            .iter()
                            .find(|(k, _)| *k == b"IM")
                            .or_else(|| {
                                img.entries[..img.len as usize]
                                    .iter()
                                    .find(|(k, _)| *k == b"ImageMask")
                            })
                            .map(|(_, v)| *v);
                        let stencil = matches!(
                            im_val,
                            Some(lopdf::content::InlineValue::Atom(
                                lopdf::content::InlineAtom::Bool(true)
                            ))
                        );
                        let doc_ref = self.doc;
                        let skip_inline_payload = state.clip_null
                            || self.stream_unpainted > 0
                            || marks.oc_hidden()
                            || self.xobject_oc_hidden > 0;
                        let emit_payload = !skip_inline_payload;
                        self.leaf(
                            "image",
                            stream.as_deref(),
                            marks,
                            &state,
                            Some(rectangle(state.ctm, [0., 0., 1., 1.])),
                            1,
                            |r| {
                                r.set_bool("inline", true);
                                if stencil {
                                    r.set_bool("stencil", true);
                                }
                                if emit_payload {
                                    r.set_written("inlineImage", |out| {
                                        encode_inline_image_fast(
                                            img,
                                            resources,
                                            doc_ref,
                                            img.data,
                                            Some(&mut inline_dict_cache),
                                            out,
                                        );
                                    });
                                }
                            },
                        );
                        return Ok(());
                    }
                    lopdf::content::FastOp::General(op) => {
                        // Such an operation takes as long as two operands more.
                        self.operands += 2 + operands(op.operands);
                        (op.operator, None, Some(op.operands))
                    }
                };
            self.path_points += match operator.as_bytes() {
                b"m" | b"l" | b"h" => 1,
                b"re" => 5,
                b"c" | b"v" | b"y" => {
                    // It becomes lines.
                    self.operands += 2;
                    8
                }
                _ => 0,
            };
            let hidden = self.xobject_oc_hidden;
            let res: Result<(), StepErr> = (|| {
                // Single-dispatch fast path for the highest-frequency standard PDF operators
                // (path construction, painting, gstate stack, matrix, line width, device colours):
                // validates state bitmask and direct numeric operands inline without constructing Objects.
                let mut prevalidated = false;
                match operator {
                    "l" => {
                        if objects.0 & 8 != 0 {
                            if let Some((x, y)) = num2(fast_nums, general_ops) {
                                if let Some(start) = pending_move.take() {
                                    extend_bbox(&mut path_box, start);
                                }
                                let p = point(state.ctm, x, y);
                                extend_bbox(&mut path_box, p);
                                if closed.last() == Some(&true) {
                                    let start =
                                        shape.last().and_then(|s| s.first()).copied().unwrap_or(p);
                                    shape.push(self.subpaths.points(start));
                                    closed.push(false);
                                }
                                if shape.is_empty() {
                                    shape.push(self.subpaths.points(p));
                                    closed.push(false);
                                } else {
                                    shape.last_mut().unwrap().push(p);
                                }
                                return Ok(());
                            }
                        }
                    }
                    "m" => {
                        if objects.0 & 9 != 0 {
                            if let Some((x, y)) = num2(fast_nums, general_ops) {
                                objects.0 = 8;
                                let p = point(state.ctm, x, y);
                                if pending_move.is_some() {
                                    if let Some(last) = shape.last_mut() {
                                        last[0] = p;
                                    }
                                } else {
                                    shape.push(self.subpaths.points(p));
                                    closed.push(false);
                                }
                                pending_move = Some(p);
                                return Ok(());
                            }
                        }
                    }
                    "h" => {
                        if num0(fast_nums, general_ops) {
                            if let Some(start) = pending_move.take() {
                                extend_bbox(&mut path_box, start);
                            }
                            if let Some(c) = closed.last_mut() {
                                *c = true;
                            }
                            return Ok(());
                        }
                    }
                    "re" => {
                        if objects.0 & 9 != 0 {
                            if let Some((x, y, w, h)) = num4(fast_nums, general_ops) {
                                objects.0 = 8;
                                if let Some(start) = pending_move.take() {
                                    extend_bbox(&mut path_box, start);
                                }
                                let corners = [
                                    point(state.ctm, x, y),
                                    point(state.ctm, x + w, y),
                                    point(state.ctm, x + w, y + h),
                                    point(state.ctm, x, y + h),
                                ];
                                for &corner in &corners {
                                    extend_bbox(&mut path_box, corner);
                                }
                                let mut sub = self.subpaths.points(corners[0]);
                                sub.extend_from_slice(&corners[1..]);
                                shape.push(sub);
                                closed.push(true);
                                return Ok(());
                            }
                        }
                    }
                    "c" => {
                        if objects.0 & 8 != 0 {
                            if let Some([x1, y1, x2, y2, x3, y3]) = num6(fast_nums, general_ops) {
                                if let Some(start) = pending_move.take() {
                                    extend_bbox(&mut path_box, start);
                                }
                                let p0 = point(state.ctm, x1, y1);
                                let p1 = point(state.ctm, x2, y2);
                                let end = point(state.ctm, x3, y3);
                                if shape.last().and_then(|s| s.last()).is_none() {
                                    extend_bbox(&mut path_box, p0);
                                    extend_bbox(&mut path_box, p1);
                                    extend_bbox(&mut path_box, end);
                                }
                                if let Some(sub) = shape.last_mut() {
                                    if let Some(&start) = sub.last() {
                                        extend_bbox(&mut path_box, end);
                                        let (gext, glen) =
                                            geometric_cubic_extrema(start, p0, p1, end);
                                        for &gp in &gext[..glen] {
                                            extend_bbox(&mut path_box, gp);
                                        }
                                        sub.reserve(8);
                                        for &[w0, w1, w2, w3] in &CUBIC_WEIGHTS {
                                            sub.push([
                                                w0 * start[0]
                                                    + w1 * p0[0]
                                                    + w2 * p1[0]
                                                    + w3 * end[0],
                                                w0 * start[1]
                                                    + w1 * p0[1]
                                                    + w2 * p1[1]
                                                    + w3 * end[1],
                                            ]);
                                        }
                                    }
                                }
                                return Ok(());
                            }
                        }
                    }
                    "q" => {
                        if objects.0 & 9 != 0
                            && num0(fast_nums, general_ops)
                            && stack.len() < MAX_NESTING
                        {
                            stack.push(state.clone());
                            return Ok(());
                        }
                    }
                    "Q" => {
                        if objects.0 & 1 != 0 && num0(fast_nums, general_ops) {
                            if let Some(prev) = stack.pop() {
                                state = prev;
                                return Ok(());
                            }
                        }
                    }
                    "cm" => {
                        if objects.0 & 1 != 0 {
                            if let Some(n) = num6(fast_nums, general_ops) {
                                state.ctm = multiply(state.ctm, n);
                                return Ok(());
                            }
                        }
                    }
                    "w" => {
                        if objects.0 & 11 != 0 {
                            if let Some(w) = num1(fast_nums, general_ops) {
                                state.line_width = w;
                                return Ok(());
                            }
                        }
                    }
                    "g" | "G" => {
                        if objects.0 & 3 != 0 {
                            if let Some(v) = num1(fast_nums, general_ops) {
                                let col = ColorValues::Inline([v, 0.0, 0.0, 0.0], 1);
                                if operator == "g" {
                                    state.fill_space = StateSpace::Gray;
                                    state.fill = col;
                                    state.fill_cache.set(None);
                                } else {
                                    state.stroke_space = StateSpace::Gray;
                                    state.stroke = col;
                                    state.stroke_cache.set(None);
                                }
                                return Ok(());
                            }
                        }
                    }
                    "rg" | "RG" => {
                        if objects.0 & 3 != 0 {
                            if let Some((r, g, bl)) = num3(fast_nums, general_ops) {
                                let col = ColorValues::Inline([r, g, bl, 0.0], 3);
                                if operator == "rg" {
                                    state.fill_space = StateSpace::Rgb;
                                    state.fill = col;
                                    state.fill_cache.set(None);
                                } else {
                                    state.stroke_space = StateSpace::Rgb;
                                    state.stroke = col;
                                    state.stroke_cache.set(None);
                                }
                                return Ok(());
                            }
                        }
                    }
                    "k" | "K" => {
                        if objects.0 & 3 != 0 {
                            if let Some((c0, c1, c2, c3)) = num4(fast_nums, general_ops) {
                                let col = ColorValues::Inline([c0, c1, c2, c3], 4);
                                if operator == "k" {
                                    state.fill_space = self.cmyk.clone();
                                    state.fill = col;
                                    state.fill_cache.set(None);
                                } else {
                                    state.stroke_space = self.cmyk.clone();
                                    state.stroke = col;
                                    state.stroke_cache.set(None);
                                }
                                return Ok(());
                            }
                        }
                    }
                    "f" | "F" | "f*" | "S" | "s" | "B" | "B*" | "b" | "b*" => {
                        if objects.0 & 24 != 0 && num0(fast_nums, general_ops) {
                            objects.0 = 1;
                            prevalidated = true;
                        }
                    }
                    "n" => {
                        if num0(fast_nums, general_ops) {
                            objects = ObjectState::PAGE;
                            prevalidated = true;
                        }
                    }
                    "W" | "W*" => {
                        if objects.0 & 8 != 0 && num0(fast_nums, general_ops) {
                            objects.0 = 16;
                            clip_pending = true;
                            clip_even_odd = operator == "W*";
                            return Ok(());
                        }
                    }
                    "BT" => {
                        if objects.0 & 1 != 0 && num0(fast_nums, general_ops) {
                            objects.0 = 2;
                            state.begin_text();
                            return Ok(());
                        }
                    }
                    "ET" => {
                        if objects.0 & 2 != 0 && num0(fast_nums, general_ops) {
                            objects.0 = 1;
                            state.end_text();
                            return Ok(());
                        }
                    }
                    "Td" | "TD" => {
                        if objects.0 & 2 != 0 {
                            if let Some((tx, ty)) = num2(fast_nums, general_ops) {
                                if operator == "TD" {
                                    state.leading = -ty;
                                }
                                state.text_line =
                                    multiply(state.text_line, [1., 0., 0., 1., tx, ty]);
                                state.text_matrix = state.text_line;
                                state.text_known = true;
                                return Ok(());
                            }
                        }
                    }
                    "Tm" => {
                        if objects.0 & 2 != 0 {
                            if let Some(m) = num6(fast_nums, general_ops) {
                                state.text_matrix = m;
                                state.text_line = state.text_matrix;
                                state.text_known = true;
                                return Ok(());
                            }
                        }
                    }
                    "Tj" => {
                        if objects.0 & 2 != 0 && matches!(general_ops, Some([Object::String(..)])) {
                            prevalidated = true;
                        }
                    }
                    "TJ" => {
                        if objects.0 & 2 != 0 && matches!(general_ops, Some([Object::Array(_)])) {
                            prevalidated = true;
                        }
                    }
                    "Tf" => {
                        if objects.0 & 3 != 0
                            && matches!(
                                general_ops,
                                Some([Object::Name(_), Object::Integer(_) | Object::Real(_)])
                            )
                        {
                            prevalidated = true;
                        }
                    }
                    "cs" | "CS" | "gs" | "BMC" => {
                        if objects.0 & 3 != 0 && matches!(general_ops, Some([Object::Name(_)])) {
                            prevalidated = true;
                        }
                    }
                    "BDC" => {
                        if objects.0 & 3 != 0 && matches!(general_ops, Some([Object::Name(_), _])) {
                            prevalidated = true;
                        }
                    }
                    "EMC" => {
                        if objects.0 & 3 != 0 && num0(fast_nums, general_ops) {
                            prevalidated = true;
                        }
                    }
                    "sc" | "scn" | "SC" | "SCN" if objects.0 & 3 != 0 => {
                        prevalidated = true;
                    }
                    _ => {}
                }
                let mut fallback_objs: Option<[Object; 6]> = None;
                let operands: &[Object] = match general_ops {
                    Some(ops) => ops,
                    None => {
                        let ns = fast_nums.unwrap();
                        if ns.is_empty() {
                            &[]
                        } else {
                            let arr = fallback_objs.insert([
                                Object::Null,
                                Object::Null,
                                Object::Null,
                                Object::Null,
                                Object::Null,
                                Object::Null,
                            ]);
                            for (dst, &v) in arr.iter_mut().zip(ns.iter()) {
                                *dst = Object::Real(v);
                            }
                            &arr[..ns.len()]
                        }
                    }
                };
                let op = lopdf::content::Op { operator, operands };
                if !prevalidated {
                    if check_syntax {
                        match op.operator {
                            "BX" => compatibility += 1,
                            "EX" => compatibility = compatibility.saturating_sub(1),
                            "R" if compatibility == 0 => {
                                self.stream_syntax_defects.insert(
                                    defect_key.to_string(),
                                    "Indirect reference in a content stream (ISO 32000-1, 7.8.2)"
                                        .to_string(),
                                );
                                check_syntax = false;
                            }
                            operator
                                if compatibility == 0
                                    && !crate::content_model::is_known_pdf_operator(operator) =>
                            {
                                self.stream_syntax_defects.insert(
                                defect_key.to_string(),
                                format!(
                                    "Unknown operator '{operator}' outside a BX/EX section (ISO 32000-1, 7.8.2 and Annex A)"
                                ),
                            );
                                check_syntax = false;
                            }
                            _ => {}
                        }
                    }
                    if let Err(operator) = objects.next(op.operator) {
                        self.state_violation.get_or_insert_with(||format!("Operator '{operator}' is not permitted at this point (ISO 32000-2, Figure 9)"));
                    }
                    if self.state_violation.is_none() {
                        self.state_violation = operand_violation(op.operator, op.operands);
                    }
                }
                let numeric = || {
                    op.operands
                        .iter()
                        .map(|o| number(self.doc, o))
                        .collect::<Result<Vec<_>, _>>()
                };
                match op.operator {
                    "q" => {
                        if stack.len() >= MAX_NESTING {
                            return Err(StepErr::Stop(error("graphics state nesting limit")));
                        }
                        stack.push(state.clone());
                    }
                    "Q" => {
                        if let Some(saved) = stack.pop() {
                            state = saved;
                        }
                    }
                    "cm" => {
                        let Some(n) = operand_numbers::<6>(self.doc, op.operands)? else {
                            return Err(error("invalid cm").into());
                        };
                        state.ctm = multiply(state.ctm, n);
                    }
                    "BMC" | "BDC" => {
                        if marks.0.len() >= MAX_NESTING {
                            return Err(StepErr::Stop(error("marked content nesting limit")));
                        }
                        let tag = op
                            .operands
                            .first()
                            .and_then(|o| o.as_name().ok())
                            .ok_or_else(|| error("missing marked tag"))?;
                        let mut properties = op.operands.get(1);
                        let mut resource = None;
                        if let Some(Object::Name(key)) = properties {
                            resource = Some((resources as *const Dictionary as usize, key));
                            properties = resources
                                .get_opt(b"Properties")
                                .and_then(|o| dict(self.doc, o).ok())
                                .and_then(|d| d.get(key).ok());
                        }
                        let prop_dict = properties.and_then(|o| dict(self.doc, o).ok());
                        let mcid = prop_dict
                            .and_then(|d| d.get_opt(b"MCID"))
                            .and_then(|o| o.as_i64().ok());
                        let owner = mcid.and_then(|m| self.owner(key, m));
                        let has_other_props =
                            prop_dict.is_some_and(|d| d.len() > usize::from(mcid.is_some()));
                        // Language and replacement texts carried by the sequence's property list.
                        let string = |key: &[u8]| {
                            prop_dict
                                .filter(|_| has_other_props)
                                .and_then(|d| d.get(key).ok())
                                .and_then(|o| resolve(self.doc, o).ok())
                                .filter(|o| o.as_str().is_ok())
                        };
                        let property = |key: &[u8]| {
                            string(key).and_then(|o| match o.as_str() {
                                // Many marks can share a long text.
                                Ok(text) if text.len() > MAX_TEXT_BYTES => get_str(o),
                                _ => lopdf::decode_text_string(o).ok(),
                            })
                        };
                        // Artifact kind (/Type Pagination, Layout, Page, Background; /Subtype Header, Footer, Watermark...).
                        let name_property = |key: &[u8]| {
                            prop_dict
                                .filter(|_| has_other_props)
                                .and_then(|d| d.get(key).ok())
                                .and_then(|o| resolve(self.doc, o).ok())
                                .and_then(|o| o.as_name().ok())
                                .map(|n| &n[..n.len().min(MAX_TEXT_BYTES)])
                                .map(|n| String::from_utf8_lossy(n).into_owned())
                        };
                        // Optional content off in the default configuration (ISO 32000-1, 8.11).
                        let hidden = || properties.is_some_and(|p| self.oc.hidden(self.doc, p));
                        let oc_hidden = tag == b"OC"
                            && match resource {
                                Some((owner, name)) => *self
                                    .oc_hidden
                                    .entry((owner, name.clone()))
                                    .or_insert_with(hidden),
                                None => hidden(),
                            };
                        let is_artifact_tag = tag == b"Artifact";
                        let tag = String::from_utf8_lossy(tag).into_owned();
                        let seq_num = self.sequence_count + 1;
                        let mark = Mark {
                            seq: Some(seq_num),
                            tag,
                            mcid,
                            owner,
                            stream: stream.clone(),
                            stream_id,
                            lang: string(b"Lang").and_then(crate::language::value),
                            actual_text: property(b"ActualText"),
                            alt: property(b"Alt"),
                            expansion_text: property(b"E"),
                            kind: name_property(b"Type"),
                            subtype: name_property(b"Subtype"),
                        };
                        let tagged_owners: Vec<String> = if mcid.is_none() {
                            marks
                                .0
                                .iter()
                                .map(|m| &*m.mark)
                                .filter(|m| m.mcid.is_some())
                                .filter_map(|m| m.owner.clone())
                                .collect()
                        } else {
                            Vec::new()
                        };
                        // About 1 KB for each mark and its record, which has the tag too, and 64 bytes for
                        // each owner's name.
                        let texts = mark.text_bytes() + mark.tag.len();
                        self.mark_bytes += 1024 + texts + 64 * tagged_owners.len();
                        self.kept_mark_bytes += texts as u64;
                        // Each text is decoded and checked, and all marks around it are looked at.
                        self.operands += 16 + texts / 4 + marks.0.len() / 32;
                        // The marks around a sequence with replacement texts are kept: the texts of
                        // sequences that paint nothing are checked too.
                        let keeps_marks = mark.alt.is_some()
                            || mark.actual_text.is_some()
                            || mark.expansion_text.is_some();
                        let seq_owner = if mcid.is_some() {
                            mark.owner.clone()
                        } else {
                            None
                        };
                        marks.push(mark, oc_hidden);
                        let mut in_artifact = false;
                        let mut repeated = false;
                        if let Some(m) = mcid {
                            in_artifact = marks.artifact();
                            if !identifiers.insert(m) {
                                repeated = true;
                            }
                        }
                        let mark_list = if keeps_marks {
                            self.mark_list(marks).map(|n| n as u32)
                        } else {
                            None
                        };
                        self.sequences.push(crate::content_model::MarkedSequence {
                            seq: seq_num,
                            mcid,
                            is_artifact_tag,
                            stream: stream.clone(),
                            stream_id,
                            owner: seq_owner,
                            tagged_owners,
                            mark_list,
                            in_artifact,
                            repeated,
                        });
                        self.sequence_count += 1;
                    }
                    "EMC" => {
                        if marks.0.len() > inherited_marks {
                            marks.0.pop();
                        }
                    }
                    "m" | "l" => {
                        let Some(n) = operand_numbers::<2>(self.doc, op.operands)? else {
                            return Err(error("invalid path point").into());
                        };
                        let p = point(state.ctm, n[0], n[1]);
                        if op.operator == "m" {
                            if pending_move.is_some() {
                                if let Some(last) = shape.last_mut() {
                                    last[0] = p;
                                }
                            } else {
                                shape.push(self.subpaths.points(p));
                                closed.push(false);
                            }
                            pending_move = Some(p);
                        } else {
                            if let Some(start) = pending_move.take() {
                                extend_bbox(&mut path_box, start);
                            }
                            extend_bbox(&mut path_box, p);
                            // After h, a segment starts a new subpath at the closed one's start (8.5.2.1).
                            if closed.last() == Some(&true) {
                                let start =
                                    shape.last().and_then(|s| s.first()).copied().unwrap_or(p);
                                shape.push(self.subpaths.points(start));
                                closed.push(false);
                            }
                            if shape.is_empty() {
                                shape.push(self.subpaths.points(p));
                                closed.push(false);
                            } else {
                                shape.last_mut().unwrap().push(p);
                            }
                        }
                    }
                    "h" => {
                        if let Some(start) = pending_move.take() {
                            extend_bbox(&mut path_box, start);
                        }
                        if let Some(c) = closed.last_mut() {
                            *c = true;
                        }
                    }
                    "c" | "v" | "y" => {
                        if let Some(start) = pending_move.take() {
                            extend_bbox(&mut path_box, start);
                        }
                        // (A curve's six numbers at most, and its three points, in arrays: lists only
                        // for more operands.)
                        let (mut numbers, listed) = ([0.; 6], op.operands.len() > 6);
                        let all;
                        let n: &[f64] = if listed {
                            all = numeric()?;
                            &all
                        } else {
                            for (k, o) in op.operands.iter().enumerate() {
                                numbers[k] = number(self.doc, o)?;
                            }
                            &numbers[..op.operands.len()]
                        };
                        if !n.len().is_multiple_of(2) {
                            return Err(error("invalid curve").into());
                        }
                        let mut device = [[0.; 2]; 3];
                        let all_points;
                        let points: &[[f64; 2]] = if listed {
                            all_points = n
                                .as_chunks::<2>()
                                .0
                                .iter()
                                .map(|n| point(state.ctm, n[0], n[1]))
                                .collect::<Vec<_>>();
                            &all_points
                        } else {
                            for (k, n) in n.as_chunks::<2>().0.iter().enumerate() {
                                device[k] = point(state.ctm, n[0], n[1]);
                            }
                            &device[..n.len() / 2]
                        };
                        // Without a current point the control points stand in for the curve.
                        if shape.last().and_then(|s| s.last()).is_none() {
                            for &pt in points {
                                extend_bbox(&mut path_box, pt);
                            }
                        }
                        if let (Some(sub), Some(&end)) = (shape.last_mut(), points.last()) {
                            if let Some(&start) = sub.last() {
                                let (c1, c2) = match (op.operator, points.len()) {
                                    ("c", 3) => (points[0], points[1]),
                                    ("v", 2) => (start, points[0]),
                                    ("y", 2) => (points[0], end),
                                    _ => (start, end),
                                };
                                // Curve geometric bounds from axis extrema rather than control points.
                                extend_bbox(&mut path_box, end);
                                let (gext, glen) = geometric_cubic_extrema(start, c1, c2, end);
                                for &gp in &gext[..glen] {
                                    extend_bbox(&mut path_box, gp);
                                }
                                sub.reserve(8);
                                for &[w0, w1, w2, w3] in &CUBIC_WEIGHTS {
                                    sub.push([
                                        w0 * start[0] + w1 * c1[0] + w2 * c2[0] + w3 * end[0],
                                        w0 * start[1] + w1 * c1[1] + w2 * c2[1] + w3 * end[1],
                                    ]);
                                }
                            }
                        }
                    }
                    "re" => {
                        let Some(n) = operand_numbers::<4>(self.doc, op.operands)? else {
                            return Err(error("invalid re").into());
                        };
                        if let Some(start) = pending_move.take() {
                            extend_bbox(&mut path_box, start);
                        }
                        let corners = [
                            (n[0], n[1]),
                            (n[0] + n[2], n[1]),
                            (n[0] + n[2], n[1] + n[3]),
                            (n[0], n[1] + n[3]),
                        ]
                        .map(|(x, y)| point(state.ctm, x, y));
                        for &c in &corners {
                            extend_bbox(&mut path_box, c);
                        }
                        let mut sub = self.subpaths.points(corners[0]);
                        sub.extend_from_slice(&corners[1..]);
                        shape.push(sub);
                        closed.push(true);
                    }
                    "W" | "W*" => {
                        clip_pending = true;
                        clip_even_odd = op.operator == "W*";
                    }
                    "w" => {
                        if let Some(first) = op.operands.first() {
                            let w = number(self.doc, first)?;
                            state.line_width = w;
                        }
                    }
                    "J" => {
                        if let Some(first) = op.operands.first() {
                            let c = number(self.doc, first)? as i64;
                            if c != 0 || state.rare.is_some() {
                                let rare = state.rare_mut();
                                rare.line_cap = c;
                            }
                        }
                    }
                    // The line join and miter limit are only checked for being numbers.
                    "j" | "M" => {
                        if let Some(first) = op.operands.first() {
                            number(self.doc, first)?;
                        }
                    }
                    "d" => {
                        let phase = op
                            .operands
                            .get(1)
                            .and_then(|o| direct_f64(o).or_else(|| number(self.doc, o).ok()))
                            .unwrap_or(0.);
                        let mut stack_dash = [0.0f64; 8];
                        let mut stack_len = 0usize;
                        let mut heap_dash: Option<Vec<f64>> = None;
                        if let Some(arr) = op
                            .operands
                            .first()
                            .and_then(|o| resolve(self.doc, o).ok())
                            .and_then(|o| o.as_array().ok())
                        {
                            if arr.len() <= stack_dash.len() {
                                for v in arr {
                                    if let Some(n) =
                                        direct_f64(v).or_else(|| number(self.doc, v).ok())
                                    {
                                        stack_dash[stack_len] = n;
                                        stack_len += 1;
                                    }
                                }
                            } else {
                                heap_dash = Some(
                                    arr.iter()
                                        .filter_map(|v| {
                                            direct_f64(v).or_else(|| number(self.doc, v).ok())
                                        })
                                        .collect(),
                                );
                            }
                        }
                        let dash_slice: &[f64] = match &heap_dash {
                            Some(v) => v.as_slice(),
                            None => &stack_dash[..stack_len],
                        };
                        let dashed = !dash_slice.is_empty();
                        let unchanged = match state.rare.as_deref() {
                            None => !dashed && phase == 0.0,
                            Some(rare) => {
                                rare.dashed == dashed
                                    && rare.dash_phase.to_bits() == phase.to_bits()
                                    && match &rare.dash {
                                        None => !dashed,
                                        Some(cur) => cur.as_ref() == dash_slice,
                                    }
                            }
                        };
                        if !unchanged {
                            let rare = state.rare_mut();
                            rare.dashed = dashed;
                            rare.dash = if dashed {
                                Some(match heap_dash {
                                    Some(v) => std::rc::Rc::from(v),
                                    None => std::rc::Rc::from(dash_slice),
                                })
                            } else {
                                None
                            };
                            rare.dash_phase = phase;
                        }
                    }
                    // Colours (ISO 32000-1, 8.6.8) and ExtGState constant alpha.
                    "g" | "rg" | "k" | "G" | "RG" | "K" => {
                        let space = match op.operator {
                            "g" | "G" => StateSpace::Gray,
                            "rg" | "RG" => StateSpace::Rgb,
                            _ => self.cmyk.clone(),
                        };
                        let need = space.as_space().components();
                        let mut buf = [0.0; 4];
                        if op.operands.len() == need {
                            for (i, o) in op.operands.iter().enumerate() {
                                buf[i] = number(self.doc, o)?;
                            }
                            let col = ColorValues::Inline(buf, need as u8);
                            if op.operator.as_bytes()[0].is_ascii_lowercase() {
                                state.fill_space = space;
                                state.fill = col;
                                state.fill_cache.set(None);
                            } else {
                                state.stroke_space = space;
                                state.stroke = col;
                                state.stroke_cache.set(None);
                            }
                        } else {
                            let n = numeric()?;
                            self.invalid_colour(op.operator, n.len(), space.as_space());
                        }
                    }
                    "cs" | "CS" => {
                        if let Some(name) = op.operands.first().and_then(|o| o.as_name().ok()) {
                            let res_ptr = resources as *const Dictionary as usize;
                            let (space, initial) = match &self.last_cs {
                                Some((ptr, last_name, entry))
                                    if *ptr == res_ptr && last_name.as_slice() == name =>
                                {
                                    entry.clone()
                                }
                                _ => {
                                    let entry = if let Some(cached) =
                                        self.color_spaces.get(&(res_ptr, name.to_vec()))
                                    {
                                        cached.clone()
                                    } else {
                                        let space_raw = space_from_resource(
                                            self.doc,
                                            resources,
                                            name,
                                            &self.reading.colors,
                                        );
                                        let initial = ColorValues::initial_for(&space_raw);
                                        let space = StateSpace::from_space(space_raw);
                                        let e = (space, initial);
                                        self.color_spaces
                                            .insert((res_ptr, name.to_vec()), e.clone());
                                        e
                                    };
                                    self.last_cs = Some((res_ptr, name.to_vec(), entry.clone()));
                                    entry
                                }
                            };
                            if op.operator == "cs" {
                                state.fill_space = space;
                                state.fill = initial;
                                state.fill_cache.set(None);
                                if state
                                    .rare
                                    .as_deref()
                                    .is_some_and(|r| r.fill_pattern.is_some())
                                {
                                    state.rare_mut().fill_pattern = None;
                                }
                            } else {
                                state.stroke_space = space;
                                state.stroke = initial;
                                state.stroke_cache.set(None);
                                if state
                                    .rare
                                    .as_deref()
                                    .is_some_and(|r| r.stroke_pattern.is_some())
                                {
                                    state.rare_mut().stroke_pattern = None;
                                }
                            }
                        }
                    }
                    "sc" | "scn" | "SC" | "SCN" => {
                        let mut inline = [0.0; 4];
                        let mut ilen = 0usize;
                        let mut overflow: Option<Vec<f64>> = None;
                        for o in op.operands {
                            if let Some(f) = direct_f64(o).or_else(|| {
                                resolve(self.doc, o)
                                    .ok()
                                    .and_then(|o| o.as_float().ok())
                                    .map(decimal)
                            }) {
                                if let Some(v) = &mut overflow {
                                    v.push(f);
                                } else if ilen < 4 {
                                    inline[ilen] = f;
                                    ilen += 1;
                                } else {
                                    let mut v = Vec::with_capacity(op.operands.len());
                                    v.extend_from_slice(&inline);
                                    v.push(f);
                                    overflow = Some(v);
                                }
                            }
                        }
                        let col = match overflow {
                            Some(v) => ColorValues::from_vec(v),
                            None => ColorValues::Inline(inline, ilen as u8),
                        };
                        let is_fill = op.operator.starts_with('s');
                        let target = if is_fill {
                            &state.fill_space
                        } else {
                            &state.stroke_space
                        };
                        let target_sp = target.as_space();
                        if !matches!(target_sp, Space::Pattern(_) | Space::Unknown(_))
                            && op.operands.len() != target_sp.components()
                        {
                            let target = target.clone();
                            self.invalid_colour(op.operator, op.operands.len(), target.as_space());
                        }
                        if is_fill {
                            state.fill = col;
                            state.fill_cache.set(None);
                        } else {
                            state.stroke = col;
                            state.stroke_cache.set(None);
                        }
                        // A pattern fill or stroke: its object and matrix (pattern space to device space).
                        let filling = op.operator == "scn";
                        if (filling && state.fill_space.is_pattern())
                            || (op.operator == "SCN" && state.stroke_space.is_pattern())
                        {
                            let pattern: Option<std::rc::Rc<[u8]>> =
                                op.operands.last().and_then(|o| o.as_name().ok()).and_then(
                                    |name| {
                                        let res_ptr = resources as *const Dictionary as usize;
                                        let entry_ref: &PatternCacheEntry = match &self.last_pattern
                                        {
                                            Some((ptr, last_name, entry))
                                                if *ptr == res_ptr
                                                    && last_name.as_slice() == name =>
                                            {
                                                entry
                                            }
                                            _ => {
                                                let key = (res_ptr, name.to_vec());
                                                let val = self
                                                    .patterns
                                                    .entry(key)
                                                    .or_insert_with(|| {
                                                        let value = resources
                                                            .get_opt(b"Pattern")
                                                            .and_then(|o| dict(self.doc, o).ok())?
                                                            .get(name)
                                                            .ok()?;
                                                        let pat_ref = if let Some(id) =
                                                            object_id(value)
                                                        {
                                                            CachedPatternRef::ObjectId(id)
                                                        } else {
                                                            CachedPatternRef::Resource(
                                                                direct_resource_ref(
                                                                    resources,
                                                                    resources_owner,
                                                                    b"Pattern",
                                                                    name,
                                                                )?,
                                                            )
                                                        };
                                                        let matrix = resolve(self.doc, value)
                                                            .ok()?
                                                            .as_dict()
                                                            .ok()
                                                            .or_else(|| {
                                                                resolve(self.doc, value)
                                                                    .ok()?
                                                                    .as_stream()
                                                                    .ok()
                                                                    .map(|s| &s.dict)
                                                            })?
                                                            .get_opt(b"Matrix")
                                                            .map(|m| numbers::<6>(self.doc, m))
                                                            .transpose()
                                                            .ok()?
                                                            .unwrap_or(IDENTITY);
                                                        let mut enc = Vec::with_capacity(96);
                                                        let payload = match &pat_ref {
                                                            CachedPatternRef::ObjectId(id) => json!({"objectId": id, "matrix": matrix, "color": Value::Null}),
                                                            CachedPatternRef::Resource(res) => json!({"resource": res, "matrix": matrix, "color": Value::Null}),
                                                        };
                                                        crate::leafcode::encode(&payload, &mut enc);
                                                        Some((
                                                            pat_ref,
                                                            matrix,
                                                            Some(std::rc::Rc::from(enc)),
                                                        ))
                                                    })
                                                    .clone();
                                                self.last_pattern =
                                                    Some((res_ptr, name.to_vec(), val));
                                                &self.last_pattern.as_ref().unwrap().2
                                            }
                                        };
                                        let (pat_ref, matrix, encoded_id) = entry_ref.as_ref()?;
                                        // An uncoloured pattern (PaintType 2): the colour its cell is painted in,
                                        // the components before the name in the base space of [/Pattern base].
                                        let (space, col_vals) = if filling {
                                            (state.fill_space.as_space(), &state.fill)
                                        } else {
                                            (state.stroke_space.as_space(), &state.stroke)
                                        };
                                        let color = match space {
                                            Space::Pattern(Some(base))
                                                if col_vals.len() == base.components() =>
                                            {
                                                rgb_within_limit(base, col_vals, &mut self.color_work)
                                            }
                                            _ => None,
                                        };
                                        if color.is_none() && state.base_ctm == IDENTITY {
                                            if let Some(enc) = encoded_id {
                                                return Some(enc.clone());
                                            }
                                        }
                                        let mut enc = Vec::with_capacity(96);
                                        let eff_matrix = multiply(state.base_ctm, *matrix);
                                        let payload = match pat_ref {
                                            CachedPatternRef::ObjectId(id) => json!({"objectId": id, "matrix": eff_matrix, "color": color}),
                                            CachedPatternRef::Resource(res) => json!({"resource": res, "matrix": eff_matrix, "color": color}),
                                        };
                                        crate::leafcode::encode(&payload, &mut enc);
                                        Some(std::rc::Rc::from(enc))
                                    },
                                );
                            if pattern.is_some() || state.rare.is_some() {
                                let rare = state.rare_mut();
                                if filling {
                                    rare.fill_pattern = pattern;
                                } else {
                                    rare.stroke_pattern = pattern;
                                }
                            }
                        }
                    }
                    "gs" => {
                        if let Some(name) = op.operands.first().and_then(|o| o.as_name().ok()) {
                            let res_ptr = resources as *const Dictionary as usize;
                            let cached = match &self.last_gs {
                                Some((ptr, last_name, entry))
                                    if *ptr == res_ptr && last_name.as_slice() == name =>
                                {
                                    entry.clone()
                                }
                                _ => {
                                    let entry = if let Some(found) =
                                        self.ext_gstates.get(&(res_ptr, name.to_vec()))
                                    {
                                        found.clone()
                                    } else {
                                        let raw_entry = resources
                                            .get_opt(b"ExtGState")
                                            .and_then(|o| dict(self.doc, o).ok())
                                            .and_then(|d| d.get(name).ok());
                                        let built = if let Some(gs) =
                                            raw_entry.and_then(|o| dict(self.doc, o).ok())
                                        {
                                            let font = gs
                                                .get_opt(b"Font")
                                                .and_then(|o| resolve(self.doc, o).ok())
                                                .and_then(|o| o.as_array().ok())
                                                .and_then(|font_arr| {
                                                    Some((
                                                        font_arr.first()?.as_reference().ok()?,
                                                        number(self.doc, font_arr.get(1)?).ok()?,
                                                    ))
                                                });
                                            let fill_alpha = gs
                                                .get_opt(b"ca")
                                                .and_then(|o| o.as_float().ok())
                                                .map(decimal);
                                            let stroke_alpha = gs
                                                .get_opt(b"CA")
                                                .and_then(|o| o.as_float().ok())
                                                .map(decimal);
                                            let line_width = gs
                                                .get_opt(b"LW")
                                                .and_then(|o| o.as_float().ok())
                                                .map(decimal);
                                            let line_cap =
                                                gs.get_opt(b"LC").and_then(|o| o.as_i64().ok());
                                            let dash = gs
                                                .get_opt(b"D")
                                                .and_then(|o| resolve(self.doc, o).ok())
                                                .and_then(|o| o.as_array().ok())
                                                .map(|dash| {
                                                    let array: Vec<f64> = dash
                                                        .first()
                                                        .and_then(|o| resolve(self.doc, o).ok())
                                                        .and_then(|o| o.as_array().ok())
                                                        .map(|a| {
                                                            a.iter()
                                                                .take(MAX_DASHES)
                                                                .filter_map(|v| {
                                                                    number(self.doc, v).ok()
                                                                })
                                                                .collect()
                                                        })
                                                        .unwrap_or_default();
                                                    let dashed = !array.is_empty();
                                                    let rc =
                                                        dashed.then(|| std::rc::Rc::from(array));
                                                    let phase = dash
                                                        .get(1)
                                                        .and_then(|o| number(self.doc, o).ok())
                                                        .unwrap_or(0.);
                                                    CachedDash {
                                                        dashed,
                                                        array: rc,
                                                        phase,
                                                    }
                                                });
                                            let smask = match gs.get(b"SMask") {
                                                Ok(mask) => {
                                                    if mask.as_name().ok() == Some(b"None") {
                                                        CachedSMask::None
                                                    } else {
                                                        let meta = dict(self.doc, mask)
                                                            .ok()
                                                            .and_then(|m| {
                                                                let group =
                                                                    object_id(m.get_opt(b"G")?)?;
                                                                let backdrop: Option<Vec<f64>> = m
                                                                    .get_opt(b"BC")
                                                                    .and_then(|o| {
                                                                        resolve(self.doc, o).ok()
                                                                    })
                                                                    .and_then(|o| o.as_array().ok())
                                                                    .map(|a| {
                                                                        a.iter()
                                                                            .filter_map(|v| {
                                                                                number(self.doc, v)
                                                                                    .ok()
                                                                            })
                                                                            .collect()
                                                                    });
                                                                Some(Box::new(CachedSMaskMeta {
                                                                    group,
                                                                    subtype: resolved_name(
                                                                        self.doc, m, b"S",
                                                                    ),
                                                                    backdrop,
                                                                    transfer_function: m
                                                                        .get_opt(b"TR")
                                                                        .and_then(object_id),
                                                                }))
                                                            });
                                                        CachedSMask::Active(meta)
                                                    }
                                                }
                                                Err(_) => CachedSMask::Unset,
                                            };
                                            let blend = gs.get(b"BM").ok().map(|bm| {
                                                let first = match bm {
                                                    Object::Array(a) => {
                                                        a.first().and_then(|o| o.as_name().ok())
                                                    }
                                                    o => o.as_name().ok(),
                                                };
                                                let is_blend = !matches!(
                                                    first,
                                                    Some(b"Normal") | Some(b"Compatible") | None
                                                );
                                                let mode = if is_blend {
                                                    first.map(|n| {
                                                        std::rc::Rc::from(
                                                            String::from_utf8_lossy(n).as_ref(),
                                                        )
                                                    })
                                                } else {
                                                    None
                                                };
                                                (is_blend, mode)
                                            });
                                            ExtGStateCacheEntry::Dict(std::rc::Rc::new(
                                                ParsedExtGState {
                                                    font,
                                                    fill_alpha,
                                                    stroke_alpha,
                                                    line_width,
                                                    line_cap,
                                                    dash,
                                                    smask,
                                                    blend,
                                                },
                                            ))
                                        } else {
                                            ExtGStateCacheEntry::Missing
                                        };
                                        self.ext_gstates
                                            .insert((res_ptr, name.to_vec()), built.clone());
                                        built
                                    };
                                    self.last_gs = Some((res_ptr, name.to_vec(), entry.clone()));
                                    entry
                                }
                            };
                            match cached {
                                ExtGStateCacheEntry::Missing => {}
                                ExtGStateCacheEntry::Dict(gs) => {
                                    if let Some((font_ref, size)) = gs.font {
                                        state.font_object = Some(font_ref);
                                        state.font = None;
                                        state.font_size = size;
                                    }
                                    if let Some(a) = gs.fill_alpha {
                                        state.fill_alpha = a;
                                    }
                                    if let Some(a) = gs.stroke_alpha {
                                        state.stroke_alpha = a;
                                    }
                                    if let Some(w) = gs.line_width {
                                        state.line_width = w;
                                    }
                                    let needs_rare = gs.line_cap.is_some()
                                        || gs.dash.is_some()
                                        || matches!(gs.smask, CachedSMask::Active(_))
                                        || (matches!(gs.smask, CachedSMask::None)
                                            && state.rare.as_deref().is_some_and(|r| r.soft_mask))
                                        || gs.blend.as_ref().is_some_and(|(is_b, _)| {
                                            *is_b || state.rare.as_deref().is_some_and(|r| r.blend)
                                        });
                                    if needs_rare {
                                        let ctm = state.ctm;
                                        let rare = state.rare_mut();
                                        if let Some(c) = gs.line_cap {
                                            rare.line_cap = c;
                                        }
                                        if let Some(ref d) = gs.dash {
                                            rare.dashed = d.dashed;
                                            rare.dash = d.array.clone();
                                            rare.dash_phase = d.phase;
                                        }
                                        match &gs.smask {
                                            CachedSMask::Unset => {}
                                            CachedSMask::None => {
                                                rare.soft_mask = false;
                                                rare.soft_mask_group = None;
                                            }
                                            CachedSMask::Active(meta) => {
                                                rare.soft_mask = true;
                                                rare.soft_mask_group = meta.as_deref().map(|m| {
                                                    std::rc::Rc::new(json!({
                                                        "group": m.group,
                                                        "subtype": m.subtype,
                                                        "matrix": ctm,
                                                        "backdrop": m.backdrop,
                                                        "transferFunction": m.transfer_function
                                                    }))
                                                });
                                            }
                                        }
                                        if let Some((is_blend, ref mode)) = gs.blend {
                                            rare.blend = is_blend;
                                            rare.blend_mode = mode.clone();
                                        }
                                    }
                                }
                            }
                        }
                    }
                    "S" | "s" | "f" | "F" | "f*" | "B" | "B*" | "b" | "b*" | "n" => {
                        if op.operator != "n" || clip_pending {
                            if let Some(start) = pending_move.take() {
                                extend_bbox(&mut path_box, start);
                            }
                        }
                        if op.operator != "n" {
                            let stroke = matches!(op.operator, "S" | "s" | "B" | "B*" | "b" | "b*");
                            let cap = self.outline_cap();
                            let points = shape.iter().map(Vec::len).sum::<usize>();
                            let fills = !matches!(op.operator, "S" | "s");
                            let skip_unpainted_geom = state.clip_null
                                || self.stream_unpainted > 0
                                || marks.oc_hidden()
                                || self.xobject_oc_hidden > 0;
                            let is_tagged = !marks.artifact() && !marks.0.is_empty();
                            self.leaf(
                                "path",
                                stream.as_deref(),
                                marks,
                                &state,
                                path_box,
                                u8::from(fills) | (u8::from(stroke) << 1),
                                |r| {
                                    r.set_str("operator", op.operator);
                                    r.set_bool("stroked", stroke);
                                    if stroke {
                                        let scale = scale_of(state.ctm);
                                        r.set_f64("lineWidth", state.line_width * scale);
                                        if let Some(rare) = state.rare.as_deref() {
                                            if rare.line_cap != 0 {
                                                r.set_i64("lineCap", rare.line_cap);
                                            }
                                            if rare.dashed {
                                                r.set_bool("rasterDash", true);
                                                r.set_f64_slice(
                                                    "rasterDashArray",
                                                    rare.dash.as_deref().unwrap_or(&[]),
                                                );
                                                r.set_f64("rasterDashPhase", rare.dash_phase);
                                            }
                                        }
                                    }
                                    if fills && is_tagged && points > 5 && !skip_unpainted_geom {
                                        r.set_i64("points", points as i64);
                                    }
                                    if fills && points <= cap && !skip_unpainted_geom {
                                        r.set_written("subpaths", |out| {
                                            if !crate::leafcode::encode_packed_subpaths(&shape, out)
                                            {
                                                encode_subpaths(&shape, out);
                                            }
                                        });
                                    }
                                    // Stroked outlines (centre lines, flattened) and which are closed.
                                    if stroke && points <= cap && !skip_unpainted_geom {
                                        r.set_written("strokeSubpaths", |out| {
                                            if !crate::leafcode::encode_packed_subpaths(&shape, out)
                                            {
                                                encode_subpaths(&shape, out);
                                            }
                                        });
                                    }
                                    if stroke {
                                        let close_last = matches!(op.operator, "s" | "b" | "b*");
                                        r.set_written("strokeClosed", |out| {
                                            encode_bools(&closed, close_last, out)
                                        });
                                    }
                                },
                            );
                        }
                        if clip_pending {
                            if state.clip.is_some_and(|c| !(c[2] > c[0] && c[3] > c[1])) {
                                state.clip_null = true;
                            }
                            // Subpaths with fewer than 3 vertices enclose zero area; ignore stray move/line subpaths.
                            let mut area_count = 0usize;
                            let mut only_area: Option<&Vec<[f64; 2]>> = None;
                            for s in &shape {
                                if s.len() > 2 {
                                    area_count += 1;
                                    if area_count == 1 {
                                        only_area = Some(s);
                                    }
                                }
                            }
                            let bounds = if area_count == shape.len() || area_count == 0 {
                                path_box
                            } else {
                                let mut b: Option<[f64; 4]> = None;
                                for s in shape.iter().filter(|s| s.len() > 2) {
                                    for &pt in s {
                                        extend_bbox(&mut b, pt);
                                    }
                                }
                                b
                            };
                            state.clip = intersect(state.clip, bounds);
                            // Collapse collinear/degenerate clip paths (zero area on a 1/64-unit grid) to an empty clip.
                            let grid = |p: &[f64; 2]| {
                                ((p[0] * 64. + 0.5) as i64, (p[1] * 64. + 0.5) as i64)
                            };
                            let flat = |s: &Vec<[f64; 2]>| {
                                let p0 = grid(&s[0]);
                                let from_p0 = |p: (i64, i64)| {
                                    (
                                        i128::from(p.0.saturating_sub(p0.0)),
                                        i128::from(p.1.saturating_sub(p0.1)),
                                    )
                                };
                                let mut p1: Option<(i64, i64)> = None;
                                for pt in &s[1..] {
                                    let p = grid(pt);
                                    match p1 {
                                        None if p != p0 => p1 = Some(p),
                                        None => {}
                                        Some(q)
                                            if from_p0(q).0 * from_p0(p).1
                                                != from_p0(q).1 * from_p0(p).0 =>
                                        {
                                            return false;
                                        }
                                        Some(_) => {}
                                    }
                                }
                                true
                            };
                            if !shape.is_empty() && shape.iter().filter(|s| !s.is_empty()).all(flat)
                            {
                                if let Some(c) = state.clip {
                                    state.clip = Some([c[0], c[1], c[0], c[1]]);
                                }
                            }
                            let narrow = |s: &Vec<[f64; 2]>| {
                                let (mut x0, mut y0, mut x1, mut y1) = (
                                    f64::INFINITY,
                                    f64::INFINITY,
                                    f64::NEG_INFINITY,
                                    f64::NEG_INFINITY,
                                );
                                for p in s {
                                    x0 = x0.min(p[0]);
                                    y0 = y0.min(p[1]);
                                    x1 = x1.max(p[0]);
                                    y1 = y1.max(p[1]);
                                }
                                !clip_rect_rounds_out([x0, y0, x1, y1])
                            };
                            let rectangle = area_count == 1
                                && only_area.is_some_and(|a| is_axis_rectangle(a) && !narrow(a));
                            if !rectangle
                                && !shape.is_empty()
                                && shape.iter().map(Vec::len).sum::<usize>() <= self.outline_cap()
                            {
                                let ctm = state.ctm;
                                let points = shape.iter().map(Vec::len).sum();
                                // Its points become JSON.
                                self.operands += 8 + 2 * points;
                                let _size = ClipSize::new(points, &self.clip_bytes);
                                self.check_size().map_err(StepErr::Stop)?;
                                let value =
                                    json!({"evenOdd":clip_even_odd,"subpaths":&shape,"ctm":ctm});
                                let shape = std::rc::Rc::new(ClipShape {
                                    value,
                                    _size,
                                    place: Cell::new(None),
                                });
                                let clips = &mut state.rare_mut().clip_shapes;
                                let before = clips.take();
                                *clips = Some(std::rc::Rc::new(Clips {
                                    shape,
                                    before,
                                    list: Cell::new(None),
                                }));
                            }
                        }
                        path_box = None;
                        pending_move = None;
                        self.subpaths.keep(&mut shape);
                        closed.clear();
                        self.path_points = 0;
                        if clip_pending {
                            state.clipped = true;
                            clip_pending = false;
                        }
                    }
                    "Do" => {
                        let x_name = op
                            .operands
                            .first()
                            .and_then(|o| o.as_name().ok())
                            .ok_or_else(|| error("Do without name"))?;
                        let missing = || {
                            error(format!(
                                "{XOBJECT_MISSING} /{}",
                                String::from_utf8_lossy(x_name)
                            ))
                        };
                        let xobjects = resources
                            .get(b"XObject")
                            .map_err(|_| missing())
                            .and_then(|o| dict(self.doc, o))?;
                        let value = xobjects.get(x_name).map_err(|_| missing())?;
                        let dangling = matches!(value,Object::Reference(id) if self.doc.get_object(*id).is_err())
                            || matches!(value, Object::Null);
                        if dangling {
                            return Err(missing().into());
                        }
                        let x = match resolve(self.doc, value)? {
                            Object::Stream(s) => s,
                            other => {
                                return Err(error(format!(
                                    "{XOBJECT_NOT_STREAM} /{} {}",
                                    String::from_utf8_lossy(x_name),
                                    other.enum_variant()
                                ))
                                .into())
                            }
                        };
                        let x_id = object_id(value);
                        // Optional content attached directly to an Image or Form XObject
                        // (ISO 32000-1, 8.11.3.3, Tables 89 & 95).
                        let xobj_oc_hidden = x.dict.get_opt(b"OC").is_some_and(|oc| {
                            let key = (&raw const *x as usize, b"OC".to_vec());
                            let hidden = || self.oc.hidden(self.doc, oc);
                            *self.oc_hidden.entry(key).or_insert_with(hidden)
                        });
                        match name(&x.dict, b"Subtype").as_deref() {
                            Some("Image") => {
                                let stencil =
                                    x.dict.get_opt(b"ImageMask").and_then(|v| v.as_bool().ok())
                                        == Some(true);
                                if xobj_oc_hidden {
                                    self.xobject_oc_hidden += 1;
                                }
                                self.leaf(
                                    "image",
                                    stream.as_deref(),
                                    marks,
                                    &state,
                                    Some(rectangle(state.ctm, [0., 0., 1., 1.])),
                                    1,
                                    |r| {
                                        r.set_opt_str("objectId", x_id.as_deref());
                                        if stencil {
                                            r.set_bool("stencil", true);
                                        }
                                    },
                                );
                                if xobj_oc_hidden {
                                    self.xobject_oc_hidden -= 1;
                                }
                            }
                            Some("Form") => {
                                if xobj_oc_hidden {
                                    self.xobject_oc_hidden += 1;
                                }
                                let mut child = state.clone();
                                if let Ok(matrix) = x.dict.get(b"Matrix") {
                                    child.ctm =
                                        multiply(state.ctm, numbers::<6>(self.doc, matrix)?);
                                }
                                // A transparency group's content starts with no soft mask, alpha 1 and the
                                // Normal blend mode; the current ones apply to the group as a whole.
                                let group = x
                                    .dict
                                    .get_opt(b"Group")
                                    .and_then(|g| dict(self.doc, g).ok())
                                    .filter(|g| name(g, b"S").as_deref() == Some("Transparency"));
                                let state_rare = state.rare.as_deref();
                                if let Some(g) = group {
                                    let isolated = g
                                        .get_opt(b"I")
                                        .and_then(|o| resolve(self.doc, o).ok())
                                        .and_then(|o| o.as_bool().ok())
                                        .unwrap_or(false);
                                    let parent = state_rare
                                        .and_then(|r| r.groups.as_deref())
                                        .and_then(|g| g.last())
                                        .and_then(|g| g["id"].as_str())
                                        .unwrap_or("")
                                        .to_string();
                                    let device = x
                                        .dict
                                        .get_opt(b"BBox")
                                        .map(|o| numbers::<4>(self.doc, o))
                                        .transpose()?
                                        .map(|b| rectangle(child.ctm, b));
                                    let child_rare = child.rare_mut();
                                    let groups_rc = child_rare
                                        .groups
                                        .get_or_insert_with(|| std::rc::Rc::new(Vec::new()));
                                    std::rc::Rc::make_mut(groups_rc).push(json!({"id":format!("{parent}/{:?}:{op_index}",stream),"blend":state_rare.and_then(|r| r.blend_mode.as_deref()),"alpha":state.fill_alpha,"isolated":isolated,
                                    "mask":if state_rare.is_some_and(|r| r.soft_mask) {state_rare.and_then(|r| r.soft_mask_group.as_deref()).cloned()} else {None},"bbox":device}));
                                    let mut enc = Vec::with_capacity(128);
                                    enc.push(8);
                                    crate::leafcode::length(groups_rc.len(), &mut enc);
                                    for v in groups_rc.iter() {
                                        crate::leafcode::encode(v, &mut enc);
                                    }
                                    child_rare.groups_encoded = Some(std::rc::Rc::from(enc));
                                    child_rare.group_alpha *= state.fill_alpha;
                                    child_rare.blend_mode = None;
                                    child_rare.soft_mask = false;
                                    child_rare.soft_mask_group = None;
                                    child_rare.blend = false;
                                    child.fill_alpha = 1.;
                                    child.stroke_alpha = 1.;
                                }
                                let bounds = x
                                    .dict
                                    .get_opt(b"BBox")
                                    .map(|o| numbers::<4>(self.doc, o))
                                    .transpose()?
                                    .map(|b| rectangle(child.ctm, b));
                                self.leaf(
                                    "form",
                                    stream.as_deref(),
                                    marks,
                                    &child,
                                    bounds,
                                    0,
                                    |r| {
                                        r.set("objectId", &x_id);
                                    },
                                );
                                let form_id = value.as_reference().ok();
                                if form_id.is_some_and(|id| self.active_forms.contains(&id)) {
                                    return Err(error("cyclic Form XObject").into());
                                }
                                let child_resources_owner = match x.dict.get_opt(b"Resources") {
                                    Some(Object::Reference(id)) => {
                                        Some(ResourceOwner::ResourcesDict(*id))
                                    }
                                    Some(_) => value
                                        .as_reference()
                                        .ok()
                                        .map(ResourceOwner::ObjectWithResources),
                                    None => resources_owner,
                                };
                                let child_resources = x
                                    .dict
                                    .get_opt(b"Resources")
                                    .map(|o| dict(self.doc, o))
                                    .transpose()?
                                    .unwrap_or(resources);
                                let child_key = x
                                    .dict
                                    .get_opt(b"StructParents")
                                    .and_then(|o| o.as_i64().ok());
                                let remaining = MAX_BYTES
                                    .checked_sub(self.decoded_bytes)
                                    .ok_or_else(|| StepErr::Stop(error(BYTE_LIMIT)))?;
                                let (child_bytes, complete) =
                                    decode_content(x, remaining, self.share).map_err(|e| {
                                        if is_too_long(&e) {
                                            StepErr::Stop(error(BYTE_LIMIT))
                                        } else {
                                            StepErr::Skip(error(e))
                                        }
                                    })?;
                                if let Some(share) = self.share {
                                    share.add_work(page_budget::FORM_WORK);
                                }
                                self.decoded_bytes += child_bytes.len();
                                if !complete {
                                    self.leave_out_in_marks(error(DAMAGED_DATA), marks);
                                }
                                if child.clip.is_some_and(|c| !(c[2] > c[0] && c[3] > c[1])) {
                                    child.clip_null = true;
                                }
                                child.clipped = true; // Form BBox is an implicit clipping boundary.
                                child.clip = intersect(child.clip, bounds);
                                self.active_forms.extend(form_id);
                                let enclosing = marks.0.len();
                                let walk_res = self.walk(
                                    &child_bytes,
                                    child_resources,
                                    child_resources_owner,
                                    child_key,
                                    x_id,
                                    child,
                                    marks,
                                    depth + 1,
                                );
                                marks.0.truncate(enclosing);
                                if let Some(id) = form_id {
                                    self.active_forms.remove(&id);
                                }
                                if xobj_oc_hidden {
                                    self.xobject_oc_hidden -= 1;
                                }
                                walk_res.map_err(StepErr::Stop)?;
                            }
                            _ => {}
                        }
                    }
                    "BT" => state.begin_text(),
                    "ET" => state.end_text(),
                    "Tf" => {
                        state.font = op
                            .operands
                            .first()
                            .and_then(|o| o.as_name().ok())
                            .map(|n| std::rc::Rc::from(String::from_utf8_lossy(n).as_ref()));
                        state.font_object = None;
                        state.font_size = number(
                            self.doc,
                            op.operands.get(1).ok_or_else(|| error("invalid Tf"))?,
                        )?;
                    }
                    "Tm" => {
                        let Some(n) = operand_numbers::<6>(self.doc, op.operands)? else {
                            return Err(error("invalid Tm").into());
                        };
                        state.text_matrix = n;
                        state.text_line = state.text_matrix;
                        state.text_known = true;
                    }
                    "Td" | "TD" => {
                        let Some(n) = operand_numbers::<2>(self.doc, op.operands)? else {
                            return Err(error("invalid Td").into());
                        };
                        if op.operator == "TD" {
                            state.leading = -n[1];
                        }
                        state.text_line = multiply(state.text_line, [1., 0., 0., 1., n[0], n[1]]);
                        state.text_matrix = state.text_line;
                        state.text_known = true;
                    }
                    "T*" => {
                        state.text_line =
                            multiply(state.text_line, [1., 0., 0., 1., 0., -state.leading]);
                        state.text_matrix = state.text_line;
                        state.text_known = true;
                    }
                    "Tc" | "Tw" | "Tz" | "TL" | "Ts" | "Tr" => {
                        let n = number(
                            self.doc,
                            op.operands
                                .first()
                                .ok_or_else(|| error("missing text state operand"))?,
                        )?;
                        match op.operator {
                            "Tc" => state.char_space = n,
                            "Tw" => state.word_space = n,
                            "Tz" => {
                                state.horizontal_scale = n / 100.;
                                state.tz = n;
                            }
                            "TL" => state.leading = n,
                            "Ts" => state.rise = n,
                            "Tr" => state.render_mode = n as i64,
                            _ => (),
                        }
                    }
                    "Tj" | "TJ" | "'" | "\"" => {
                        let show = op
                            .operands
                            .last()
                            .ok_or_else(|| error("text show without string"))?;
                        if op.operator == "TJ" {
                            let array = show.as_array().map_err(error)?;
                            if array.iter().any(|o| {
                                !matches!(
                                    o,
                                    Object::String(_, _) | Object::Integer(_) | Object::Real(_)
                                )
                            }) {
                                let stream_key = stream.as_deref().unwrap_or("");
                                self.stream_syntax_defects
                                .entry(stream_key.to_string())
                                .or_insert_with(|| {
                                    "Operator 'TJ' array elements must be strings or numbers (ISO 32000-1, Table 109)"
                                        .to_string()
                                });
                            }
                        } else if !matches!(show, Object::String(_, _)) {
                            return Err(error("invalid text show string").into());
                        }
                        let shown = show.as_array().map_or(std::slice::from_ref(show), |a| a);
                        for string in shown.iter().filter_map(|o| o.as_str().ok()) {
                            self.strings += 1;
                            self.glyphs += string.len() as u64;
                        }
                        self.check_size().map_err(StepErr::Stop)?;
                        if op.operator != "\"" && op.operands.len() != 1 {
                            return Err(error("invalid text show operands").into());
                        }
                        if op.operator == "'" || op.operator == "\"" {
                            state.text_line =
                                multiply(state.text_line, [1., 0., 0., 1., 0., -state.leading]);
                            state.text_matrix = state.text_line;
                            state.text_known = true;
                        }
                        if op.operator == "\"" {
                            if op.operands.len() != 3 {
                                return Err(error("invalid double quote text show").into());
                            }
                            state.word_space = number(self.doc, &op.operands[0])?;
                            state.char_space = number(self.doc, &op.operands[1])?;
                        }
                        let font_entry = if let Some(font_id) = state.font_object {
                            if !self.fonts_by_id.contains_key(&font_id) {
                                let font_obj = Object::Reference(font_id);
                                let metadata = font_object_metadata(self.doc, &font_obj, None)?;
                                let widths = self.font_widths_for_object(&font_obj)?;
                                let (meta_id, has_obj_id) = self.intern_font_meta(&metadata);
                                self.fonts_by_id
                                    .insert(font_id, (widths, meta_id, has_obj_id));
                            }
                            self.fonts_by_id[&font_id].clone()
                        } else {
                            let res_ptr = resources as *const Dictionary as usize;
                            match &self.last_font {
                                Some((ptr, last_name, entry))
                                    if *ptr == res_ptr
                                        && match (last_name, &state.font) {
                                            (Some(a), Some(b)) => std::rc::Rc::ptr_eq(a, b),
                                            (None, None) => true,
                                            _ => false,
                                        } =>
                                {
                                    entry.clone()
                                }
                                _ => {
                                    let font_key =
                                        (res_ptr, state.font.as_deref().unwrap_or("").to_string());
                                    if !self.fonts.contains_key(&font_key) {
                                        let metadata = font_metadata(
                                            self.doc,
                                            resources,
                                            state.font.as_deref(),
                                        )?;
                                        let widths =
                                            self.font_widths(resources, state.font.as_deref())?;
                                        let (meta_id, has_obj_id) =
                                            self.intern_font_meta(&metadata);
                                        self.fonts.insert(
                                            font_key.clone(),
                                            (widths, meta_id, has_obj_id),
                                        );
                                    }
                                    let entry = self.fonts[&font_key].clone();
                                    self.last_font =
                                        Some((res_ptr, state.font.clone(), entry.clone()));
                                    entry
                                }
                            }
                        };
                        let (font_widths_opt, font_meta_id, has_object_id) = font_entry;
                        // Declared-width glyph cells (advance x Ascent/Descent), including spaces.
                        // Each string of a TJ array produces its own run; textBounds is their union.
                        // `text_run_strings` is which of the operator's strings each run is (strings
                        // without glyphs make none).
                        let mut end_matrix: Option<Matrix> = None;
                        if let (Some(font), true) = (&font_widths_opt, state.text_known) {
                            let leaf_index = self.leaves.len();
                            let after = glyph_cells_into(
                                font,
                                show,
                                &state,
                                &mut self.codes_scratch,
                                leaf_index,
                                &mut self.text_geometry,
                            )?;
                            end_matrix = Some(after);
                        }
                        if matches!(state.render_mode, 4..=7) && state.next_text_clip == 0 {
                            self.text_clips = self.text_clips.saturating_add(1);
                            state.next_text_clip = self.text_clips;
                        }
                        let transform_id = self.intern_text_transform(&state);
                        self.text_operands.push_show(
                            self.leaves.len(),
                            show,
                            font_meta_id,
                            transform_id,
                            #[cfg(test)]
                            state.text_known.then_some(state.text_matrix),
                        );
                        let text_paint = if matches!(state.render_mode, 1 | 2 | 5 | 6) {
                            3
                        } else {
                            1
                        };
                        self.leaf(
                            "text",
                            stream.as_deref(),
                            marks,
                            &state,
                            None,
                            text_paint,
                            |r| {
                                r.set_str("operator", op.operator);
                                if !has_object_id && state.font.is_some() {
                                    r.set_opt_str("fontName", state.font.as_deref());
                                }
                                if state.render_mode != 0 {
                                    r.set_i64("renderMode", state.render_mode);
                                }
                                if matches!(state.render_mode, 1 | 2 | 5 | 6) {
                                    r.set_f64("lineWidth", state.line_width * scale_of(state.ctm));
                                }
                                if matches!(state.render_mode, 4..=7) {
                                    r.set_i64("textClip", state.next_text_clip.into());
                                }
                            },
                        );
                        match end_matrix {
                            Some(after) => state.text_matrix = after,
                            None => state.text_known = false,
                        }
                    }
                    "sh" => {
                        let shading_name = op.operands.first().and_then(|o| o.as_name().ok());
                        let object = shading_name.and_then(|name| {
                            resources
                                .get_opt(b"Shading")
                                .and_then(|o| dict(self.doc, o).ok())?
                                .get(name)
                                .ok()
                        });
                        let shading = object.and_then(object_id);
                        let shading_resource = if shading.is_none() && object.is_some() {
                            shading_name.and_then(|name| {
                                direct_resource_ref(resources, resources_owner, b"Shading", name)
                            })
                        } else {
                            None
                        };
                        // A shading fills the clip, as far as its /BBox goes (shading space, under the CTM).
                        let bbox = object
                            .and_then(|o| resolve(self.doc, o).ok())
                            .and_then(|o| match o {
                                Object::Dictionary(d) => Some(d),
                                Object::Stream(s) => Some(&s.dict),
                                _ => None,
                            })
                            .and_then(|d| d.get_opt(b"BBox"))
                            .and_then(|b| numbers::<4>(self.doc, b).ok())
                            .map(|b| rectangle(state.ctm, b));
                        self.leaf(
                            "shading",
                            stream.as_deref(),
                            marks,
                            &state,
                            intersect(state.clip, bbox),
                            0,
                            |r| {
                                r.set("shadingId", &shading);
                                if let Some(res) = &shading_resource {
                                    r.set("shadingResource", res);
                                }
                            },
                        );
                    }
                    // lopdf decodes BI...ID...EI into one operation; like an image XObject it paints the unit square.
                    // The renderer gets the image itself too, if lopdf kept its data.
                    "BI" => {
                        let inline_stream = op.operands.first().and_then(|o| o.as_stream().ok());
                        let mut stencil = false;
                        if let Some(s) = inline_stream {
                            stencil = s
                                .dict
                                .get_opt(b"IM")
                                .or_else(|| s.dict.get_opt(b"ImageMask"))
                                .and_then(|v| v.as_bool().ok())
                                == Some(true);
                        }
                        let doc_ref = self.doc;
                        let skip_inline_payload = state.clip_null
                            || self.stream_unpainted > 0
                            || marks.oc_hidden()
                            || self.xobject_oc_hidden > 0;
                        self.leaf(
                            "image",
                            stream.as_deref(),
                            marks,
                            &state,
                            Some(rectangle(state.ctm, [0., 0., 1., 1.])),
                            1,
                            |r| {
                                r.set_bool("inline", true);
                                if stencil {
                                    r.set_bool("stencil", true);
                                }
                                if !skip_inline_payload {
                                    if let Some(s) = inline_stream {
                                        r.set_written("inlineImage", |out| {
                                            encode_inline_image(
                                                &s.dict, resources, doc_ref, &s.content, out,
                                            );
                                        });
                                    }
                                }
                            },
                        );
                    }
                    _ => (),
                }
                Ok(())
            })();
            match res {
                Err(StepErr::Skip(reason)) => {
                    self.xobject_oc_hidden = hidden;
                    // Operands that do not fit the operator are reported as such.
                    let zeros = vec![Object::Real(0.); fast_nums.map_or(0, <[f64]>::len)];
                    let operands = general_ops.unwrap_or(&zeros);
                    if operand_violation(operator, operands).is_none() {
                        self.leave_out_in_marks(reason, marks);
                    }
                    Ok(())
                }
                Err(StepErr::Stop(reason)) => Err(reason),
                Ok(()) => Ok(()),
            }
        };
        let mut op_index = 0usize;
        let (mut damage, mut lost, mut damages) = (None, None, 0usize);
        let mut on_damage = |found, rest_lost: bool| {
            damages += 1;
            damage.get_or_insert(found);
            if rest_lost {
                lost = Some(found);
            }
        };
        let read = Operations::for_each_fast(&cleaned, Some(&mut on_damage), |op| {
            let r = step(op_index, op);
            op_index += 1;
            r
        });
        if let Some(damage) = damage {
            self.stream_syntax_defects.insert(
                defect_key.to_string(),
                crate::content_model::syntax_error(damage),
            );
            // A damaged operation is read twice, and then the whole stream once more.
            self.operands += 8 * damages + 2 * op_index;
            // The stream can lose its rest, or be no content at all. The page that draws it
            // keeps the rest of its content.
            if let Some(damage) = lost {
                if damage == ObjectDamage::TooManyValues {
                    // They were read twice.
                    self.operands += 2 * Operations::MAX_VALUES;
                }
                if depth > 0 {
                    self.leave_out_in_marks(error(damage), marks);
                } else {
                    self.leave_out(error(damage));
                }
            } else if mostly_unreadable(&cleaned) {
                if depth > 0 {
                    self.leave_out_in_marks(
                        error("the content stream is mostly unreadable"),
                        marks,
                    );
                } else {
                    self.leave_out(error("the content stream is mostly unreadable"));
                }
            }
        }
        match read {
            Ok(()) => Ok(()),
            Err(lopdf::content::ContentEachError::Parse(e)) => {
                self.state_violation = None;
                Err(error(e))
            }
            Err(lopdf::content::ContentEachError::Callback(reason, _)) => Err(reason),
        }
    }
}

/// How many operands there are, with those in arrays and dictionaries.
fn operands(list: &[Object]) -> usize {
    let inside = |object: &Object| match object {
        // They are copied from the content.
        Object::Name(bytes) | Object::String(bytes, _) => 1 + bytes.len() / 16,
        Object::Array(list) => operands(list),
        Object::Dictionary(dict) => dict
            .iter()
            .map(|(_, value)| operands(std::slice::from_ref(value)))
            .sum(),
        _ => 0,
    };
    list.len() + list.iter().map(inside).sum::<usize>()
}

/// Whether a content stream has more errors and unknown operators than operators.
fn mostly_unreadable(content: &[u8]) -> bool {
    use lopdf::content::FastOp;
    let (mut errors, mut known, mut unknown) = (0usize, 0usize, 0usize);
    let _ = Operations::for_each_fast::<()>(content, Some(&mut |_, _| errors += 1), |op| {
        match op {
            FastOp::General(op) if !crate::content_model::is_known_pdf_operator(op.operator) => {
                unknown += 1
            }
            _ => known += 1,
        }
        Ok(())
    });
    errors + unknown > known
}

/// What a form or a pattern's cell paints, as records like those of a page.
pub(crate) struct Painted {
    pub leaves: RecordBatch,
    /// Run rectangles and glyph boxes for text leaves in this form/pattern.
    pub text_geometry: TextGeometry,
    /// By the number that a leaf has as `clipList`
    pub clips: Vec<ClipList>,
}

/// What reading a form or a pattern's cell takes, also if it fails.
#[derive(Default)]
pub(crate) struct PaintCost {
    pub bytes: usize,
    pub operations: usize,
    pub operands: usize,
    pub record_bytes: usize,
}

/// What a form paints with `ctm`.
pub(crate) fn form_painted(
    doc: &Document,
    form: ObjectId,
    ctm: Matrix,
    reading: &DocumentReading,
    share: Option<&PageShare>,
    cost: &mut PaintCost,
) -> Result<Painted, String> {
    let matrix = match doc.get_object(form).and_then(Object::as_stream) {
        Ok(stream) => stream.dict.get(b"Matrix").ok(),
        Err(_) => None,
    };
    let ctm = match matrix {
        Some(matrix) => multiply(ctm, numbers::<6>(doc, matrix)?),
        None => ctm,
    };
    stream_painted(doc, form, ctm, reading, share, cost)
}

/// Whether `form` paints anything that is not marked as an artifact.
pub(crate) fn paints_content(
    doc: &Document,
    form: ObjectId,
    reading: &DocumentReading,
    cost: &mut PaintCost,
) -> Result<bool, String> {
    let painted = form_painted(doc, form, IDENTITY, reading, None, cost)?;
    let is_content = painted.leaves.iter().any(|leaf| {
        let is = |key: &str, value: Value| {
            let at = leaf.keys().iter().position(|k| k.as_str() == key);
            at.is_some_and(|at| leaf.value(at) == value)
        };
        !is("artifact", Value::Bool(true)) && !is("kind", "form".into())
    });
    Ok(is_content)
}

/// What the cell of a tiling pattern paints. `matrix` is that of the cell, so the pattern's own
/// does not apply.
pub(crate) fn pattern_painted(
    doc: &Document,
    pattern: ObjectId,
    matrix: Matrix,
    reading: &DocumentReading,
    share: Option<&PageShare>,
    cost: &mut PaintCost,
) -> Result<Painted, String> {
    stream_painted(doc, pattern, matrix, reading, share, cost)
}

fn stream_painted(
    doc: &Document,
    form: ObjectId,
    ctm: Matrix,
    reading: &DocumentReading,
    share: Option<&PageShare>,
    cost: &mut PaintCost,
) -> Result<Painted, String> {
    let stream = doc
        .get_object(form)
        .map_err(error)?
        .as_stream()
        .map_err(error)?;
    let resources = stream
        .dict
        .get_opt(b"Resources")
        .map(|o| dict(doc, o))
        .transpose()?;
    let bounds = stream
        .dict
        .get_opt(b"BBox")
        .map(|o| numbers::<4>(doc, o))
        .transpose()?
        .map(|b| rectangle(ctm, b));
    let state = State {
        ctm,
        clipped: true,
        clip: intersect(None, bounds),
        ..State::default()
    };
    // What cannot be read may be as long as any other.
    cost.bytes = MAX_BYTES;
    let (bytes, _) = decode_content(stream, MAX_BYTES, share).map_err(error)?;
    cost.bytes = bytes.len();
    let parents = FastMap::default();
    let mut walker = Walker::new(doc, &parents, reading);
    walker.share = share;
    walker.decoded_bytes = bytes.len();
    let resources_owner = match stream.dict.get_opt(b"Resources") {
        Some(Object::Reference(id)) => Some(ResourceOwner::ResourcesDict(*id)),
        Some(_) => Some(ResourceOwner::ObjectWithResources(form)),
        None => None,
    };
    let walked = walker.walk(
        &bytes,
        resources.unwrap_or(&Dictionary::new()),
        resources_owner,
        None,
        Some(format!("{}:{}", form.0, form.1)),
        state,
        &mut MarkStack::default(),
        0,
    );
    *cost = PaintCost {
        bytes: walker.decoded_bytes,
        operations: walker.operations,
        operands: walker.operands,
        record_bytes: walker.leaves.byte_len() + walker.text_geometry.byte_len(),
    };
    walked?;
    Ok(Painted {
        clips: walker.take_clip_lists(),
        leaves: walker.leaves,
        text_geometry: walker.text_geometry,
    })
}

/// The normal appearance of an annotation that a page shows (ISO 32000-1, 12.5.5).
struct Appearance {
    form: Object,
    /// From the space of the form to the page, after the matrix of the form.
    placement: Matrix,
    /// Whether its text is content.
    has_text: bool,
    /// Whether it can have any text.
    has_fonts: bool,
    /// The place of a form field that can be filled in and may be empty.
    field: Option<Bounds>,
}

impl Appearance {
    /// The form that a visible annotation shows now, and those of all its states, if it has some.
    fn form_of<'a>(
        doc: &'a Document,
        oc: &OcConfig,
        annotation: &'a Dictionary,
    ) -> Option<(Option<&'a Object>, Option<&'a Dictionary>)> {
        const HIDDEN: i64 = 1 << 1;
        const NO_VIEW: i64 = 1 << 5;
        let entry = |key: &[u8]| resolve(doc, annotation.get_opt(key)?).ok();
        let flags = entry(b"F").and_then(|flags| flags.as_i64().ok());
        let is_off = |property| oc.hidden(doc, property);
        if flags.unwrap_or(0) & (HIDDEN | NO_VIEW) != 0
            || annotation.get_opt(b"OC").is_some_and(is_off)
        {
            return None;
        }
        let form = entry(b"AP")?.as_dict().ok()?.get_opt(b"N")?;
        let Object::Dictionary(states) = resolve(doc, form).ok()? else {
            return Some((Some(form), None));
        };
        let state = entry(b"AS").and_then(|state| state.as_name().ok());
        Some((state.and_then(|state| states.get_opt(state)), Some(states)))
    }

    fn of(doc: &Document, annotation: &Dictionary, form: &Object) -> Option<Self> {
        let entry = |key: &[u8]| resolve(doc, annotation.get_opt(key)?).ok();
        let stream = resolve(doc, form).ok()?.as_stream().ok()?;
        let matrix = stream.dict.get_opt(b"Matrix");
        let matrix = matrix.map_or(Ok(IDENTITY), |matrix| numbers::<6>(doc, matrix));
        let area = numbers::<4>(doc, stream.dict.get_opt(b"BBox")?).ok()?;
        let area = rectangle(matrix.ok()?, area);
        let place = numbers::<4>(doc, annotation.get_opt(b"Rect")?).ok()?;
        let place = rectangle(IDENTITY, place);
        let scale = |axis| (place[axis + 2] - place[axis]) / (area[axis + 2] - area[axis]);
        let (x, y) = (scale(0), scale(1));
        // An area or a place without a size shows nothing.
        let is_shown = |scale: f64| scale.is_finite() && scale > 0.0;
        if !is_shown(x) || !is_shown(y) {
            return None;
        }
        let shift = |axis, scale: f64| place[axis] - area[axis] * scale;
        let has_text = match entry(b"Subtype")?.as_name().ok()? {
            b"FreeText" => true,
            b"Widget" => !is_check_mark(doc, annotation),
            // A program shows it in its own way.
            b"Popup" => return None,
            _ => false,
        };
        Some(Self {
            form: form.clone(),
            placement: [x, 0., 0., y, shift(0, x), shift(1, y)],
            has_text,
            has_fonts: can_have_text(doc, &stream.dict),
            field: is_open_field(doc, annotation)
                .then(|| Bounds::new(place[0], place[1], place[2], place[3])),
        })
    }
}

/// Whether a form has fonts, or other forms that can have some.
fn can_have_text(doc: &Document, form: &Dictionary) -> bool {
    let resources = form.get_opt(b"Resources");
    let resources = resources.and_then(|resources| dict(doc, resources).ok());
    let has_any = |key: &[u8]| {
        let entries = resources.and_then(|resources| dict(doc, resources.get_opt(key)?).ok());
        entries.is_some_and(|entries| !entries.is_empty())
    };
    has_any(b"Font") || has_any(b"XObject")
}

/// Whether an annotation is a field that readers can change: a text field, a list, or a check box
/// or a radio button that is off.
fn is_open_field(doc: &Document, annotation: &Dictionary) -> bool {
    const READ_ONLY: i64 = 1;
    const LOCKED: i64 = 1 << 6;
    let name = |key: &[u8]| resolve(doc, annotation.get_opt(key)?).ok()?.as_name().ok();
    let inherited = |key: &[u8]| crate::pdf_utils::inherited_field_entry(doc, annotation, key);
    let number = |value: Option<&Object>| value.and_then(|v| v.as_i64().ok()).unwrap_or(0);
    let flags = annotation
        .get_opt(b"F")
        .and_then(|flags| resolve(doc, flags).ok());
    if name(b"Subtype") != Some(b"Widget")
        || number(inherited(b"Ff")) & READ_ONLY != 0
        || number(flags) & LOCKED != 0
    {
        return false;
    }
    match inherited(b"FT").and_then(|kind| kind.as_name().ok()) {
        Some(b"Tx" | b"Ch") => true,
        Some(b"Btn") => is_check_mark(doc, annotation) && name(b"AS") == Some(b"Off"),
        _ => false,
    }
}

/// Whether a widget is a check box or a radio button, which shows a symbol and no text.
fn is_check_mark(doc: &Document, widget: &Dictionary) -> bool {
    const PUSH_BUTTON: i64 = 1 << 16;
    let entry = |key: &[u8]| crate::pdf_utils::inherited_field_entry(doc, widget, key);
    let flags = entry(b"Ff").and_then(|flags| flags.as_i64().ok());
    let kind = entry(b"FT").and_then(|kind| kind.as_name().ok());
    kind == Some(b"Btn") && flags.unwrap_or(0) & PUSH_BUTTON == 0
}

/// What a page paints, and what is wrong with its content.
pub(crate) struct PageWalk {
    pub media_box: Option<[f64; 4]>,
    pub crop_box: Option<[f64; 4]>,
    pub rotation: i64,
    pub leaves: RecordBatch,
    /// The operands of the text operators, by leaf.
    pub text_operands: TextOperands,
    /// Run rectangles, glyph boxes, and kept-string indices for text leaves.
    pub text_geometry: TextGeometry,
    /// Deduplicated encoded `fontMetadata` payloads referenced by `text_operands`.
    pub font_metas: Vec<Box<[u8]>>,
    /// Deduplicated `(fontSize, CTM[0..4] * Tm[0..4])` transforms referenced by `text_operands`.
    pub text_transforms: Vec<crate::content_model::TextTransform>,
    /// The clip paths that apply to a leaf, by the number that it has as `clipList`.
    pub clips: Vec<ClipList>,
    /// The marks around leaves and sequences, by the number that these have as `markList`.
    pub marks: Vec<MarkList>,
    /// Every marked-content sequence, painted or not.
    pub sequences: Vec<crate::content_model::MarkedSequence>,
    /// The first operator that is not permitted where it is.
    pub state_violation: Option<String>,
    /// The first syntax error of each content stream, by object (`""` is the page itself).
    pub syntax_defects: BTreeMap<String, String>,
    pub invalid_colours: Vec<String>,
    pub unread: Vec<String>,
    pub unread_all: bool,
    pub unread_sequences: FastSet<(Option<ObjectId>, i64)>,
    pub appearances: Appearances,
}

/// Which of the leaves of a page its annotations paint, after its content.
#[derive(Default)]
pub(crate) struct Appearances {
    /// The first of them. All others follow.
    pub start: usize,
    /// Those of form fields and free text, in order. Their text is content.
    pub with_text: Vec<std::ops::Range<usize>>,
    /// Those from here on are above all fields and all text that is content.
    pub needed: usize,
    /// Whether something could not be read.
    pub is_incomplete: bool,
    /// The places of the form fields that can be filled in. None if not all can be read.
    pub fields: Vec<Bounds>,
    pub lacks_fields: bool,
}

/// Document-wide cached readings shared across threads walking pages of the same document:
/// optional-content config, ParentTree, indirect font width tables, the values that fonts
/// share, and what the colour spaces share.
#[derive(Default)]
pub struct DocumentReading {
    oc: std::sync::OnceLock<OcConfig>,
    parent_tree: std::sync::OnceLock<FastMap<i64, Object>>,
    fonts: std::sync::Mutex<DocumentFontsCache>,
    pub(crate) font_values: FontValues,
    pub(crate) colors: ColorReading,
}

impl DocumentReading {
    pub fn new(colors: Option<Arc<dyn ColorHooks>>) -> Self {
        Self {
            colors: ColorReading::new(colors),
            ..Self::default()
        }
    }

    fn oc(&self, doc: &Document) -> &OcConfig {
        self.oc.get_or_init(|| OcConfig::from_doc(doc))
    }

    /// The entries of the document's ParentTree by key, as far as they can be read.
    fn parent_tree(&self, doc: &Document) -> &FastMap<i64, Object> {
        self.parent_tree.get_or_init(|| {
            let mut parents = FastMap::default();
            let root = doc.catalog().and_then(|c| c.get(b"StructTreeRoot"));
            let root = root.ok().and_then(|root| dict(doc, root).ok());
            if let Some(tree) = root.and_then(|root| root.get_opt(b"ParentTree")) {
                number_tree(doc, tree, &mut parents, &mut FastSet::default(), 0);
            }
            parents
        })
    }
}

/// Reads the content of a page. An error if nothing of it can be read.
pub(crate) fn walk_page(
    doc: &Document,
    pages: &[ObjectId],
    page_index: usize,
    reading: &DocumentReading,
    share: Option<&PageShare>,
) -> Result<PageWalk, String> {
    let page = *pages
        .get(page_index)
        .ok_or("MASK_PAGE_INVALID: page index out of range")?;
    let page_dict = doc.get_dictionary(page).map_err(error)?;
    let (resources, attrs) = inherited(doc, page)?;
    let box_attr =
        |dict: &Dictionary, key: &[u8], label: &str| -> Result<Option<[f64; 4]>, String> {
            dict.get_opt(key)
                .filter(|o| !matches!(resolve(doc, o), Ok(Object::Null)))
                .map(|o| numbers::<4>(doc, o).map_err(|_| error(label)))
                .transpose()
        };
    let crop_raw = box_attr(&attrs, b"CropBox", "invalid page CropBox")?;
    let media = match box_attr(&attrs, b"MediaBox", "invalid page MediaBox")? {
        Some(m) => Some(m),
        None => match crop_raw {
            Some(c) => Some(c),
            None => box_attr(page_dict, b"TrimBox", "invalid page TrimBox")
                .ok()
                .flatten()
                .or_else(|| {
                    box_attr(page_dict, b"BleedBox", "invalid page BleedBox")
                        .ok()
                        .flatten()
                })
                .or_else(|| {
                    box_attr(page_dict, b"ArtBox", "invalid page ArtBox")
                        .ok()
                        .flatten()
                }),
        },
    };
    let resources = resources
        .filter(|o| !matches!(resolve(doc, o), Ok(Object::Null)))
        .map(|o| dict(doc, o))
        .transpose();
    let nothing = Dictionary::new();
    let (resources, resources_error) = match resources {
        Err(reason) => (&nothing, Some(reason)),
        Ok(resources) => (resources.unwrap_or(&nothing), None),
    };
    let (bytes, complete) = checked_page_content(doc, page, share)?;
    let mut walker = Walker::new(doc, reading.parent_tree(doc), reading);
    walker.leaves = RecordBatch::with_capacity_hint(bytes.len());
    walker.decoded_bytes = bytes.len();
    walker.share = share;
    if let Some(reason) = resources_error {
        walker.leave_out(reason);
    }
    if !complete {
        walker.leave_out(error(DAMAGED_DATA));
    }
    let walked = walker.walk(
        &bytes,
        resources,
        inherited_resources_owner(doc, page),
        page_dict
            .get_opt(b"StructParents")
            .and_then(|o| o.as_i64().ok()),
        None,
        State::default(),
        &mut MarkStack::default(),
        0,
    );
    // What was read before a limit was reached stays.
    if let Err(reason) = walked {
        walker.leave_out(reason);
    }
    if walker.color_work > MAX_COLOR_WORK {
        walker.leave_out(error("colour function limit"));
    }
    let appearances = walker.walk_appearances(page_dict);
    if let Some(share) = share {
        walker.count_work(share);
        share.add_extra(walker.clip_memory() + walker.kept_mark_bytes);
    }
    Ok(PageWalk {
        media_box: media,
        crop_box: crop_raw.or(media),
        rotation: attrs
            .get_opt(b"Rotate")
            .and_then(|o| o.as_i64().ok())
            .unwrap_or(0),
        clips: walker.take_clip_lists(),
        marks: walker.mark_lists,
        leaves: walker.leaves,
        text_operands: walker.text_operands,
        text_geometry: walker.text_geometry,
        font_metas: walker.font_metas,
        text_transforms: walker.text_transforms,
        sequences: walker.sequences,
        state_violation: walker.state_violation,
        syntax_defects: walker.stream_syntax_defects,
        invalid_colours: walker.invalid_colours,
        unread: walker.unread,
        unread_all: walker.unread_all,
        unread_sequences: walker.unread_sequences,
        appearances,
    })
}

/// Concatenates `/Contents` array streams per ISO 32000-1, 7.7.3.3 (Table 30):
/// separates adjacent streams with LF when between lexical tokens or after a `%` comment,
/// while preserving split literal strings `(...)`, hex strings `<...>`, and inline-image
/// `BI ... ID ... EI` payloads without injecting corrupting newline bytes.
struct ContentStreamJoiner {
    out: Vec<u8>,
    parts: usize,
    scanned: usize,
    state: ContentJoinLex,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum InlineEod {
    None,
    Dct,
    A85,
    Ahx,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum ContentJoinLex {
    Normal {
        in_bi: bool,
        bi_expect_filter: bool,
        bi_eod: InlineEod,
    },
    Comment,
    LiteralString {
        depth: usize,
        escaped: bool,
    },
    HexString,
    InlineImage {
        eod: InlineEod,
    },
}

impl ContentStreamJoiner {
    pub(crate) fn new() -> Self {
        Self {
            out: Vec::new(),
            parts: 0,
            scanned: 0,
            state: ContentJoinLex::Normal {
                in_bi: false,
                bi_expect_filter: false,
                bi_eod: InlineEod::None,
            },
        }
    }

    pub(crate) fn len(&self) -> usize {
        self.out.len()
    }

    fn advance_lex(&mut self) {
        let bytes = &self.out;
        let len = bytes.len();
        let mut i = self.scanned;
        let is_delim = |b: u8| b"()<>[]{}/%".contains(&b) || b.is_ascii_whitespace() || b == 0;
        let is_ws = |b: u8| b.is_ascii_whitespace() || b == 0 || b == 0x0c;
        while i < len {
            match self.state {
                ContentJoinLex::Normal {
                    in_bi,
                    bi_expect_filter,
                    bi_eod,
                } => match bytes[i] {
                    b'%' => {
                        self.state = ContentJoinLex::Comment;
                        i += 1;
                    }
                    b'(' => {
                        self.state = ContentJoinLex::LiteralString {
                            depth: 1,
                            escaped: false,
                        };
                        i += 1;
                    }
                    b'<' if bytes.get(i + 1) == Some(&b'<') => {
                        i += 2;
                    }
                    b'<' => {
                        self.state = ContentJoinLex::HexString;
                        i += 1;
                    }
                    b'/' => {
                        // Skip PDF name token so `/BI` or `/ID` never triggers inline-image state.
                        let start = i + 1;
                        i += 1;
                        while i < len && !is_delim(bytes[i]) {
                            i += 1;
                        }
                        if in_bi {
                            let name = &bytes[start..i];
                            if bi_expect_filter {
                                let eod = match name {
                                    b"DCTDecode" | b"DCT" => InlineEod::Dct,
                                    b"ASCII85Decode" | b"A85" => InlineEod::A85,
                                    b"ASCIIHexDecode" | b"AHx" => InlineEod::Ahx,
                                    _ => InlineEod::None,
                                };
                                self.state = ContentJoinLex::Normal {
                                    in_bi: true,
                                    bi_expect_filter: false,
                                    bi_eod: eod,
                                };
                            } else if name == b"F" || name == b"Filter" {
                                self.state = ContentJoinLex::Normal {
                                    in_bi: true,
                                    bi_expect_filter: true,
                                    bi_eod,
                                };
                            }
                        }
                    }
                    b'B' if !in_bi
                        && bytes.get(i + 1) == Some(&b'I')
                        && (i == 0 || (is_delim(bytes[i - 1]) && bytes[i - 1] != b'/'))
                        && bytes.get(i + 2).is_none_or(|&b| is_delim(b)) =>
                    {
                        self.state = ContentJoinLex::Normal {
                            in_bi: true,
                            bi_expect_filter: false,
                            bi_eod: InlineEod::None,
                        };
                        i += 2;
                    }
                    b'I' if in_bi
                        && bytes.get(i + 1) == Some(&b'D')
                        && (i == 0 || (is_delim(bytes[i - 1]) && bytes[i - 1] != b'/'))
                        && bytes.get(i + 2).is_none_or(|&b| is_delim(b)) =>
                    {
                        self.state = ContentJoinLex::InlineImage { eod: bi_eod };
                        // Skip `ID` plus the single required whitespace byte if present.
                        i += if i + 2 < len && is_ws(bytes[i + 2]) {
                            3
                        } else {
                            2
                        };
                    }
                    _ => i += 1,
                },
                ContentJoinLex::Comment => {
                    if bytes[i] == b'\n' || bytes[i] == b'\r' {
                        self.state = ContentJoinLex::Normal {
                            in_bi: false,
                            bi_expect_filter: false,
                            bi_eod: InlineEod::None,
                        };
                    }
                    i += 1;
                }
                ContentJoinLex::LiteralString { depth, escaped } => {
                    if escaped {
                        self.state = ContentJoinLex::LiteralString {
                            depth,
                            escaped: false,
                        };
                    } else {
                        match bytes[i] {
                            b'\\' => {
                                self.state = ContentJoinLex::LiteralString {
                                    depth,
                                    escaped: true,
                                };
                            }
                            b'(' => {
                                self.state = ContentJoinLex::LiteralString {
                                    depth: depth + 1,
                                    escaped: false,
                                };
                            }
                            b')' => {
                                if depth <= 1 {
                                    self.state = ContentJoinLex::Normal {
                                        in_bi: false,
                                        bi_expect_filter: false,
                                        bi_eod: InlineEod::None,
                                    };
                                } else {
                                    self.state = ContentJoinLex::LiteralString {
                                        depth: depth - 1,
                                        escaped: false,
                                    };
                                }
                            }
                            _ => {}
                        }
                    }
                    i += 1;
                }
                ContentJoinLex::HexString => {
                    if bytes[i] == b'>' {
                        self.state = ContentJoinLex::Normal {
                            in_bi: false,
                            bi_expect_filter: false,
                            bi_eod: InlineEod::None,
                        };
                    }
                    i += 1;
                }
                ContentJoinLex::InlineImage { eod } => {
                    let eod_match = match eod {
                        InlineEod::None => false,
                        InlineEod::Dct => i >= 2 && &bytes[i - 2..i] == b"\xFF\xD9",
                        InlineEod::A85 => i >= 2 && &bytes[i - 2..i] == b"~>",
                        InlineEod::Ahx => i >= 1 && bytes[i - 1] == b'>',
                    };
                    if bytes[i] == b'E'
                        && bytes.get(i + 1) == Some(&b'I')
                        && ((i > 0 && is_ws(bytes[i - 1])) || eod_match)
                        && bytes.get(i + 2).is_none_or(|&b| is_delim(b))
                    {
                        self.state = ContentJoinLex::Normal {
                            in_bi: false,
                            bi_expect_filter: false,
                            bi_eod: InlineEod::None,
                        };
                        i += 2;
                    } else {
                        i += 1;
                    }
                }
            }
        }
        self.scanned = len;
    }

    fn push_owned(&mut self, part: Vec<u8>) {
        if self.parts == 0 && self.out.is_empty() {
            self.out = part;
            self.parts = 1;
            return;
        }
        self.push(&part);
    }

    pub(crate) fn push(&mut self, part: &[u8]) {
        if self.parts > 0 && !self.out.is_empty() && !part.is_empty() {
            self.advance_lex();
            match self.state {
                ContentJoinLex::Normal { .. } | ContentJoinLex::Comment => {
                    self.out.push(b'\n');
                }
                ContentJoinLex::LiteralString { .. }
                | ContentJoinLex::HexString
                | ContentJoinLex::InlineImage { .. } => {}
            }
        }
        self.out.extend_from_slice(part);
        self.parts += 1;
    }

    pub(crate) fn into_bytes(self) -> Vec<u8> {
        self.out
    }
}

/// Why content is not all there. Before the damage, everything is read.
const DAMAGED_DATA: &str = "compressed content data ends early or is damaged";

/// Whether a stream decodes to more than the limit.
fn is_too_long(e: &lopdf::Error) -> bool {
    use lopdf::{DecompressError, Error};
    matches!(
        e,
        Error::Decompress(DecompressError::MemoryLimitExceeded { .. })
    )
}

/// The content of a stream, and whether it is complete. If it is large, it is decoded in several
/// tries, each once there is room for it next to the other pages that are read.
fn decode_content(
    stream: &lopdf::Stream,
    limit: usize,
    share: Option<&PageShare>,
) -> lopdf::Result<(Vec<u8>, bool)> {
    let Some(share) = share else {
        return stream.plain_content_and_completeness(limit);
    };
    let size = |decoded: &lopdf::Result<(Vec<u8>, bool)>, limit: usize| match decoded {
        Ok((content, _)) => content.len(),
        Err(e) if is_too_long(e) => limit + 1,
        Err(_) => 0,
    };
    let held = share.held();
    let mut part = limit.min(page_budget::SHARE_STEP as usize);
    let mut decoded = stream.plain_content_and_completeness(part);
    while part < limit && size(&decoded, part) > part {
        share.add_work(page_budget::work(part, 0, 0));
        part = limit.min(4 * part);
        // A buffer that grows is copied to one of twice the size.
        if !share.need(held + 2 * part as u64) {
            break;
        }
        decoded = stream.plain_content_and_completeness(part);
    }
    share.shrink(held + decoded.as_ref().map_or(0, |(content, _)| content.len()) as u64);
    share.add_work(page_budget::work(size(&decoded, limit), 0, 0));
    decoded
}

/// The content of a page, and whether it is complete.
fn checked_page_content(
    doc: &Document,
    page: ObjectId,
    share: Option<&PageShare>,
) -> Result<(Vec<u8>, bool), String> {
    fn collect(
        doc: &Document,
        o: &Object,
        (joiner, complete): (&mut ContentStreamJoiner, &mut bool),
        active: &mut FastSet<ObjectId>,
        depth: usize,
        share: Option<&PageShare>,
    ) -> Result<(), String> {
        if depth >= MAX_DEPTH {
            return Err(error("page Contents depth limit"));
        }
        let resolved = match resolve(doc, o) {
            Ok(obj) => obj,
            // ISO 32000-1, 7.3.10: an indirect reference to an undefined object shall
            // be treated as a reference to the null object.
            Err(_) if matches!(o, Object::Reference(id) if !doc.objects.contains_key(id)) => {
                return Ok(());
            }
            Err(e) => return Err(e),
        };
        match resolved {
            Object::Stream(s) => {
                let remaining = MAX_BYTES
                    .checked_sub(joiner.len() + 1)
                    .ok_or_else(|| error(CONTENTS_LIMIT))?;
                let (part, all) = decode_content(s, remaining, share).map_err(|e| {
                    if is_too_long(&e) {
                        error(CONTENTS_LIMIT)
                    } else {
                        error(e)
                    }
                })?;
                joiner.push_owned(part);
                *complete &= all;
            }
            Object::Array(a) => {
                let id = o.as_reference().ok();
                if let Some(id) = id {
                    if !active.insert(id) {
                        return Err(error("cyclic page Contents"));
                    }
                }
                if let Some(share) = share {
                    // Even a stream with hardly anything in it takes time.
                    share.add_work(page_budget::work(0, 0, 2 * a.len()));
                }
                for v in a {
                    collect(doc, v, (joiner, complete), active, depth + 1, share)?;
                }
                if let Some(id) = id {
                    active.remove(&id);
                }
            }
            Object::Null => (),
            _ => return Err(error("invalid page Contents")),
        }
        Ok(())
    }
    let (mut joiner, mut complete) = (ContentStreamJoiner::new(), true);
    if let Ok(contents) = doc.get_dictionary(page).map_err(error)?.get(b"Contents") {
        let into = (&mut joiner, &mut complete);
        collect(doc, contents, into, &mut FastSet::default(), 0, share)?;
    }
    Ok((joiner.into_bytes(), complete))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::leafcode::Record;
    use lopdf::dictionary;

    /// A page read on its own.
    fn walked(doc: &Document, page: ObjectId) -> PageWalk {
        let reading = DocumentReading::default();
        walk_page(doc, &[page], 0, &reading, None).unwrap()
    }
    /// The innermost mark around leaf `index`.
    fn mark_around(walk: &PageWalk, index: usize) -> &Mark {
        let list = walk.leaves.get(index).to_value()["markList"].as_u64();
        walk.marks[list.unwrap() as usize].last().unwrap()
    }
    /// The leaves of a page as JSON values.
    fn leaves_of(doc: &Document, page: ObjectId) -> Vec<Value> {
        let walk = walked(doc, page);
        walk.leaves
            .iter()
            .enumerate()
            .map(|(i, leaf)| {
                let mut v = leaf.to_value();
                if let Some(obj) = v.as_object_mut() {
                    if let Some(runs) = walk.text_geometry.run_rects_value(i) {
                        obj.insert("textRuns".to_string(), runs);
                    }
                    if let Some((font_id, tm)) = walk.text_operands.font_meta_and_matrix(i) {
                        if let Some(bytes) = walk.font_metas.get(font_id as usize) {
                            obj.insert(
                                "fontMetadata".to_string(),
                                crate::leafcode::decode(&mut &**bytes),
                            );
                        }
                        if let Some(m) = tm {
                            obj.insert("textMatrix".to_string(), json!(m));
                        }
                    }
                }
                v
            })
            .collect()
    }

    /// `operand_numbers` is `number` over the operands collected, then their count checked.
    #[test]
    fn fixed_operand_counts_read_like_collected_numbers() {
        let doc = Document::with_version("1.7");
        let cases: Vec<Vec<Object>> = vec![
            vec![],
            vec![1.into()],
            vec![1.into(), Object::Real(2.5)],
            vec![1.into(), 2.into(), 3.into()],
            vec![Object::Name(b"x".to_vec()), 2.into()],
            vec![1.into(), 2.into(), Object::Null],
            vec![1.into(), Object::Real(f64::NAN)],
            vec![1.into(), Object::Real(f64::INFINITY)],
        ];
        for operands in cases {
            let collected = operands
                .iter()
                .map(|o| number(&doc, o))
                .collect::<Result<Vec<_>, _>>();
            let expected = collected.map(|n| <[f64; 2]>::try_from(n).ok());
            assert_eq!(
                operand_numbers::<2>(&doc, &operands),
                expected,
                "{operands:?}"
            );
        }
    }
    #[test]
    fn objects_encode_as_their_json_values_do() {
        let objects = vec![
            Object::Null,
            Object::Boolean(true),
            Object::Boolean(false),
            Object::Integer(0),
            Object::Integer(255),
            Object::Integer(256),
            Object::Integer(-7),
            Object::Integer(i64::MIN),
            Object::Real(2.),
            Object::Real(-0.),
            Object::Real(0.125),
            Object::Real(f64::NAN),
            Object::Real(f64::INFINITY),
            Object::Name(b"F1".to_vec()),
            Object::Name(vec![0xFF, b'A']),
            Object::String(vec![], lopdf::StringFormat::Literal),
            Object::String(vec![0, 1, 200, 255], lopdf::StringFormat::Hexadecimal),
            Object::Reference((12, 0)),
            Object::Array(vec![
                Object::String(b"Hi".to_vec(), lopdf::StringFormat::Literal),
                Object::Integer(-250),
                Object::Real(33.5),
                Object::Array(vec![]),
            ]),
            Object::Dictionary(dictionary! {"MCID"=>3,"Lang"=>Object::string_literal("en")}),
        ];
        for object in &objects {
            let (mut direct, mut via) = (Vec::new(), Vec::new());
            encode_object(object, false, &mut direct);
            crate::leafcode::encode(&object_json(object), &mut via);
            assert_eq!(direct, via, "{object:?}");
        }
        let (mut direct, mut via) = (Vec::new(), Vec::new());
        encode_object(&Object::Array(objects.clone()), false, &mut direct);
        crate::leafcode::encode(
            &Value::Array(objects.iter().map(object_json).collect()),
            &mut via,
        );
        assert_eq!(direct, via);
    }
    #[test]
    #[cfg(feature = "cjk")]
    fn predefined_cjk_cmaps_split_codes_and_give_cid_widths() {
        let doc = Document::with_version("1.7");
        let cid = crate::cjk::predefined("GBK-EUC-H")
            .unwrap()
            .cid(0xD6D0)
            .unwrap();
        let descendant = dictionary! {"Type"=>"Font","Subtype"=>"CIDFontType0","BaseFont"=>"Song","DW"=>1000,"FontDescriptor"=>dictionary!{"Type"=>"FontDescriptor","FontName"=>"Song","Ascent"=>880,"Descent"=>-120},"W"=>vec![Object::Integer(cid as i64),vec![777.into()].into()],
        "CIDSystemInfo"=>dictionary!{"Registry"=>Object::string_literal("Adobe"),"Ordering"=>Object::string_literal("GB1"),"Supplement"=>2}};
        let font = dictionary! {"Type"=>"Font","Subtype"=>"Type0","BaseFont"=>"Song","Encoding"=>"GBK-EUC-H","DescendantFonts"=>vec![descendant.into()]};
        let resources = dictionary! {"Font"=>dictionary!{"F1"=>font}};
        let widths = font_widths(&doc, &resources, Some("F1")).unwrap().unwrap();
        assert_eq!(widths.codes(b"\xD6\xD0A"), vec![(0xD6D0, 2), (0x41, 1)]);
        assert_eq!(widths.width(0xD6D0, 2), 777.);
    }
    /// Three pages with marked content owned through a ParentTree whose two kids hold keys 0
    /// and 1, and 1 again with 2 when `duplicate`. Also gives the owner of each page's content.
    fn owned_pages(duplicate: bool) -> (Document, Vec<ObjectId>, Vec<ObjectId>) {
        let mut doc = Document::with_version("1.7");
        let tree_id = doc.new_object_id();
        let elements: Vec<ObjectId> = (0..4)
            .map(|_| doc.add_object(dictionary! {"Type"=>"StructElem","S"=>"P"}))
            .collect();
        let pages:Vec<ObjectId>=(0..3).map(|i|{
            let content=doc.add_object(lopdf::Stream::new(dictionary!{},b"/P <</MCID 0>> BDC 0 0 10 10 re f EMC".to_vec()));
            doc.add_object(dictionary!{"Type"=>"Page","Parent"=>tree_id,"MediaBox"=>vec![0.into(),0.into(),100.into(),100.into()],"Contents"=>content,"StructParents"=>i as i64})
        }).collect();
        doc.objects.insert(tree_id,Object::Dictionary(dictionary!{"Type"=>"Pages","Kids"=>pages.iter().map(|&p|Object::Reference(p)).collect::<Vec<_>>(),"Count"=>3}));
        let entry = |e: ObjectId| Object::Array(vec![Object::Reference(e)]);
        let second = if duplicate {
            vec![1.into(), entry(elements[3]), 2.into(), entry(elements[2])]
        } else {
            vec![2.into(), entry(elements[2])]
        };
        let kids=vec![doc.add_object(dictionary!{"Limits"=>vec![0.into(),1.into()],"Nums"=>vec![0.into(),entry(elements[0]),1.into(),entry(elements[1])]}).into(),
            doc.add_object(dictionary!{"Limits"=>vec![(if duplicate {1} else {2}).into(),2.into()],"Nums"=>second}).into()];
        let parent_tree = doc.add_object(dictionary! {"Kids"=>kids});
        let root = doc.add_object(dictionary! {"Type"=>"StructTreeRoot","ParentTree"=>parent_tree});
        let catalog =
            doc.add_object(dictionary! {"Type"=>"Catalog","Pages"=>tree_id,"StructTreeRoot"=>root});
        doc.trailer.set("Root", catalog);
        (doc, pages, elements)
    }
    #[test]
    fn pages_walked_with_a_shared_reading_are_walked_alike() {
        let walk = |doc: &Document, pages: &[ObjectId], i: usize, reading: &DocumentReading| {
            let walk = walk_page(doc, pages, i, reading, None).unwrap();
            let leaves: Vec<_> = walk.leaves.iter().map(|leaf| leaf.to_value()).collect();
            (leaves, walk.sequences, walk.marks)
        };
        for duplicate in [false, true] {
            let (doc, pages, elements) = owned_pages(duplicate);
            let shared = DocumentReading::default();
            for (i, (number, generation)) in elements.into_iter().take(3).enumerate() {
                let alone = walk(&doc, &pages, i, &DocumentReading::default());
                assert_eq!(
                    walk(&doc, &pages, i, &shared),
                    alone,
                    "{duplicate}, page {i}"
                );
                assert_eq!(
                    alone.2[0][0].owner,
                    Some(format!("{number}:{generation}")),
                    "{duplicate}, page {i}"
                );
            }
        }
    }
    /// In-memory single-page PDF fixture with tagged text, an artifact, 3 annotations,
    /// `/AcroForm`, `/StructTreeRoot`, and `/ParentTree`.
    fn fixture() -> Document {
        let mut doc = Document::with_version("1.7");
        let pages_id = doc.new_object_id();
        let page_id = doc.new_object_id();
        let root_id = doc.new_object_id();
        let font = doc.add_object(dictionary! {
            "Type" => "Font",
            "Subtype" => "Type1",
            "BaseFont" => "Helvetica"
        });
        let content = doc.add_object(lopdf::Stream::new(
            dictionary! {},
            b"/P <</MCID 0>> BDC BT /F1 12 Tf 72 700 Td (Hello) Tj ET EMC /Artifact BMC BT /F1 10 Tf 72 40 Td (Footer) Tj ET EMC".to_vec(),
        ));
        let annots: Vec<Object> = (0..3)
            .map(|i| {
                let y = 500 - i * 40;
                Object::Reference(doc.add_object(dictionary! {
                    "Type" => "Annot",
                    "Subtype" => "Widget",
                    "Rect" => vec![72.into(), y.into(), 200.into(), (y + 20).into()]
                }))
            })
            .collect();
        let p_elem = doc.add_object(dictionary! {
            "Type" => "StructElem",
            "S" => "P",
            "P" => root_id,
            "Pg" => page_id,
            "K" => 0
        });
        let parent_tree = doc.add_object(dictionary! {
            "Nums" => vec![0.into(), Object::Array(vec![Object::Reference(p_elem)])]
        });
        doc.objects.insert(
            root_id,
            Object::Dictionary(dictionary! {
                "Type" => "StructTreeRoot",
                "K" => p_elem,
                "ParentTree" => parent_tree
            }),
        );
        doc.objects.insert(
            page_id,
            Object::Dictionary(dictionary! {
                "Type" => "Page",
                "Parent" => pages_id,
                "MediaBox" => vec![0.into(), 0.into(), 612.into(), 792.into()],
                "Contents" => content,
                "Resources" => dictionary! { "Font" => dictionary! { "F1" => font } },
                "Annots" => annots,
                "StructParents" => 0
            }),
        );
        doc.objects.insert(
            pages_id,
            Object::Dictionary(dictionary! {
                "Type" => "Pages",
                "Kids" => vec![Object::Reference(page_id)],
                "Count" => 1
            }),
        );
        let acroform = doc.add_object(dictionary! { "Fields" => Vec::<Object>::new() });
        let catalog = doc.add_object(dictionary! {
            "Type" => "Catalog",
            "Pages" => pages_id,
            "StructTreeRoot" => root_id,
            "AcroForm" => acroform
        });
        doc.trailer.set("Root", catalog);
        doc
    }
    #[test]
    fn text_leaves_have_their_owner_and_no_bounds() {
        let doc = fixture();
        let page = doc.get_pages()[&1];
        let (walk, leaves) = (walked(&doc, page), leaves_of(&doc, page));
        assert_eq!(leaves.len(), 2);
        assert!(leaves
            .iter()
            .all(|leaf| leaf["kind"] == "text" && leaf["bounds"].is_null()));
        assert_eq!(leaves[0]["artifact"], false);
        assert!(mark_around(&walk, 0).owner.is_some());
        assert_eq!(leaves[1]["artifact"], true);
        assert!(mark_around(&walk, 1).owner.is_none());
    }
    #[test]
    fn matrix_order_preserves_pdf_user_space() {
        let matrix = multiply([2., 0., 0., 3., 10., 20.], [1., 0., 0., 1., 4., 5.]);
        assert_eq!(point(matrix, 0., 0.), [18., 35.]);
        assert_eq!(rectangle(matrix, [0., 0., 1., 1.]), [18., 35., 20., 38.]);
    }
    #[test]
    fn form_mcids_use_own_parent_tree_and_compose_matrices() {
        let mut doc = fixture();
        let page = doc.get_pages()[&1];
        let root = doc.add_object(Dictionary::new());
        let owner =
            doc.add_object(dictionary! {"Type"=>"StructElem","S"=>"Custom","P"=>root,"Pg"=>page});
        let form=doc.add_object(lopdf::Stream::new(dictionary!{"Subtype"=>"Form","BBox"=>vec![0.into(),0.into(),10.into(),10.into()],"Matrix"=>vec![1.into(),0.into(),0.into(),1.into(),4.into(),5.into()],"StructParents"=>2},b"/P << /MCID 0 >> BDC 0 0 2 4 re f EMC".to_vec()));
        doc.get_object_mut(owner)
            .unwrap()
            .as_dict_mut()
            .unwrap()
            .set(
                "K",
                dictionary! {"Type"=>"MCR","Pg"=>page,"Stm"=>form,"MCID"=>0},
            );
        *doc.get_object_mut(root).unwrap()=dictionary!{"Type"=>"StructTreeRoot","K"=>owner,"RoleMap"=>dictionary!{"Custom"=>"P"},"ParentTree"=>dictionary!{"Nums"=>vec![2.into(),Object::Array(vec![owner.into()])]}}.into();
        doc.catalog_mut().unwrap().set("StructTreeRoot", root);
        let contents = doc.add_object(lopdf::Stream::new(
            Dictionary::new(),
            b"q 2 0 0 3 10 20 cm /Fm Do Q".to_vec(),
        ));
        let page_dict = doc.get_object_mut(page).unwrap().as_dict_mut().unwrap();
        page_dict.set("Contents", contents);
        page_dict.set(
            "Resources",
            dictionary! {"XObject"=>dictionary!{"Fm"=>form}},
        );
        let leaves = leaves_of(&doc, page);
        let index = leaves.iter().position(|v| v["kind"] == "path").unwrap();
        assert_eq!(leaves[index]["bounds"], json!([18., 35., 22., 47.]));
        let walk = walked(&doc, page);
        let mark = mark_around(&walk, index);
        assert_eq!(mark.owner, Some(format!("{}:{}", owner.0, owner.1)));
        assert_eq!(mark.stream, Some(format!("{}:{}", form.0, form.1)));
    }
    #[test]
    fn wrong_operands_are_named_and_the_first_owner_of_a_key_counts() {
        let mut doc = fixture();
        let page = doc.get_pages()[&1];
        let contents = doc.add_object(lopdf::Stream::new(
            Dictionary::new(),
            b"BT /F1 12 Tf 3 Tj ET".to_vec(),
        ));
        doc.get_object_mut(page)
            .unwrap()
            .as_dict_mut()
            .unwrap()
            .set("Contents", contents);
        assert_eq!(
            walked(&doc, page).state_violation.as_deref(),
            Some("Operator 'Tj' has operand 1 of the wrong type; expected string")
        );
        let twice = dictionary! {"Nums"=>vec![1.into(),2.into(),1.into(),3.into(),"x".into(),4.into(),5.into()]};
        let mut entries = FastMap::default();
        number_tree(
            &doc,
            &twice.into(),
            &mut entries,
            &mut FastSet::default(),
            0,
        );
        assert_eq!(entries, FastMap::from_iter([(1, 2.into())]));
    }
    #[test]
    fn text_leaves_name_their_font_and_use_standard_widths() {
        let mut doc = fixture();
        let page = doc.get_pages()[&1];
        let descriptor=doc.add_object(dictionary!{"Type"=>"FontDescriptor","FontName"=>"Helvetica","FontBBox"=>vec![(-166).into(),(-225).into(),1000.into(),931.into()],"Ascent"=>718,"Descent"=>-207});
        let font=doc.add_object(dictionary!{"Type"=>"Font","Subtype"=>"Type1","BaseFont"=>"Helvetica","FontDescriptor"=>descriptor});
        let content = doc.add_object(lopdf::Stream::new(
            Dictionary::new(),
            b"BT /F1 18 Tf 1 0 0 1 0 385 Tm (x) Tj ET".to_vec(),
        ));
        let node = doc.get_object_mut(page).unwrap().as_dict_mut().unwrap();
        node.set("Contents", content);
        node.set("Resources", dictionary! {"Font"=>dictionary!{"F1"=>font}});
        let leaf = &leaves_of(&doc, page)[0];
        assert_eq!(leaf["fontMetadata"]["baseFontName"], "Helvetica");
        assert_eq!(leaf["fontMetadata"]["fontName"], "Helvetica");
        assert!(leaf["fontMetadata"]["fontWeight"].is_null());
        assert!(leaf["bounds"].is_null());
        let cid=doc.add_object(dictionary!{"Type"=>"Font","Subtype"=>"CIDFontType2","BaseFont"=>"CustomCID","FontDescriptor"=>descriptor});
        let type0=doc.add_object(dictionary!{"Type"=>"Font","Subtype"=>"Type0","BaseFont"=>"Composite","DescendantFonts"=>vec![Object::Reference(cid)]});
        let resources = dictionary! {"Font"=>dictionary!{"F0"=>type0}};
        let metadata = font_metadata(&doc, &resources, Some("F0")).unwrap();
        assert_eq!(metadata["baseFontName"], "Composite");
        assert_eq!(metadata["descendantBaseFontName"], "CustomCID");
        let plain = dictionary! {"Font"=>dictionary!{"F1"=>dictionary!{"Subtype"=>"Type1","BaseFont"=>"Helvetica"}}};
        let metadata = font_metadata(&doc, &plain, Some("F1")).unwrap();
        assert_eq!(metadata["baseFontName"], "Helvetica");
        // Standard 14 without /Widths: AFM width of 'x' (500) with the descriptor's Ascent/Descent.
        assert_eq!(
            leaf["textRuns"],
            json!([[0., 385. - 0.207 * 18., 9., 385. + 0.718 * 18.]])
        );
        let alias = dictionary! {"Subtype"=>"TrueType","BaseFont"=>"Arial,Bold","Encoding"=>dictionary!{"Differences"=>vec![65.into(),Object::Name(b"space".to_vec())]}};
        let widths = font_widths(
            &doc,
            &dictionary! {"Font"=>dictionary!{"F2"=>alias.clone()}},
            Some("F2"),
        )
        .unwrap()
        .unwrap();
        // Arial,Bold -> Helvetica-Bold: code 65 is 'space' (278), WinAnsi 'B' is 722, and
        // WinAnsi's 0xAD is a second hyphen (333; ISO 32000-1, Annex D).
        assert_eq!(
            (
                widths.width(65, 1),
                widths.width(66, 1),
                widths.width(0xAD, 1),
                widths.ascent,
                widths.descent
            ),
            (278., 722., 333., 962., -228.)
        );
        // ZapfDingbats' table is built over its own built-in encoding: code 52 (a20, check mark) is 846.
        let zapf = dictionary! {"Font"=>dictionary!{"F4"=>dictionary!{"Subtype"=>"Type1","BaseFont"=>"ZapfDingbats"}}};
        assert_eq!(
            font_widths(&doc, &zapf, Some("F4"))
                .unwrap()
                .unwrap()
                .width(52, 1),
            846.
        );
        let unknown = dictionary! {"Font"=>dictionary!{"F3"=>dictionary!{"Subtype"=>"Type1","BaseFont"=>"NotAStandardFont"}}};
        assert!(font_widths(&doc, &unknown, Some("F3")).unwrap().is_none());
    }
    #[test]
    fn content_is_read_without_a_readable_structure_tree() {
        let mut doc = fixture();
        let page = doc.get_pages()[&1];
        let bad = doc.add_object(dictionary! {"Type"=>"StructElem","K"=>0});
        let root = doc
            .add_object(dictionary! {"Type"=>"StructTreeRoot","K"=>vec![Object::Reference(bad)]});
        let catalog = doc.trailer.get(b"Root").unwrap().as_reference().unwrap();
        doc.get_object_mut(catalog)
            .unwrap()
            .as_dict_mut()
            .unwrap()
            .set("StructTreeRoot", root);
        assert_eq!(leaves_of(&doc, page).len(), 2);
    }
    #[test]
    fn text_run_box_ends_at_last_glyph_origin_plus_width() {
        // Sum of widths + (n-1) Tc. Helvetica WinAnsi: '-' 333, and 0xAD a second hyphen (ISO
        // 32000-1, Annex D), so "-" + 0xAD with Tc 1 at size 10 spans 3.33 + 1 + 3.33.
        let mut doc = fixture();
        let page = doc.get_pages()[&1];
        let font=doc.add_object(dictionary!{"Type"=>"Font","Subtype"=>"Type1","BaseFont"=>"Helvetica","Encoding"=>"WinAnsiEncoding"});
        let content = doc.add_object(lopdf::Stream::new(
            Dictionary::new(),
            [
                &b"BT /F1 10 Tf 1 Tc 1 0 0 1 100 200 Tm (-"[..],
                &[0xAD],
                b") Tj ET",
            ]
            .concat(),
        ));
        let node = doc.get_object_mut(page).unwrap().as_dict_mut().unwrap();
        node.set("Contents", content);
        node.set("Resources", dictionary! {"Font"=>dictionary!{"F1"=>font}});
        let right = leaves_of(&doc, page)[0]["textRuns"][0][2].as_f64().unwrap();
        assert!((right - 107.66).abs() < 1e-9, "{}", right);
    }
    #[test]
    fn declared_widths_give_space_inclusive_text_rectangles_and_advance_the_cursor() {
        let mut doc = fixture();
        let page = doc.get_pages()[&1];
        let descriptor=doc.add_object(dictionary!{"Type"=>"FontDescriptor","FontName"=>"Custom","FontBBox"=>vec![(-500).into(),(-300).into(),2000.into(),700.into()],"Ascent"=>800,"Descent"=>-200});
        // Codes 32 (space, 250) .. 120 ('x', 500).
        let mut widths = vec![Object::Integer(0); 89];
        widths[0] = 250.into();
        widths[88] = 500.into();
        let font=doc.add_object(dictionary!{"Type"=>"Font","Subtype"=>"TrueType","BaseFont"=>"Custom","FirstChar"=>32,"Widths"=>widths,"FontDescriptor"=>descriptor});
        let mut cid_widths = vec![Object::Integer(5), Object::Array(vec![600.into()])];
        cid_widths.extend([7.into(), 9.into(), 400.into()]);
        let cid=doc.add_object(dictionary!{"Type"=>"Font","Subtype"=>"CIDFontType2","BaseFont"=>"CustomCID","FontDescriptor"=>descriptor,"W"=>cid_widths,"DW"=>1000});
        let type0=doc.add_object(dictionary!{"Type"=>"Font","Subtype"=>"Type0","BaseFont"=>"Composite","Encoding"=>"Identity-H","DescendantFonts"=>vec![Object::Reference(cid)]});
        let content=doc.add_object(lopdf::Stream::new(Dictionary::new(),
            b"BT /F1 10 Tf 2 Tw 1 0 0 1 100 200 Tm (x ) Tj [(x) -1000 (x)] TJ ET BT /F0 10 Tf 1 0 0 1 0 0 Tm <00050008> Tj ET".to_vec()));
        let node = doc.get_object_mut(page).unwrap().as_dict_mut().unwrap();
        node.set("Contents", content);
        node.set(
            "Resources",
            dictionary! {"Font"=>dictionary!{"F1"=>font,"F0"=>type0}},
        );
        let leaves = leaves_of(&doc, page);
        // Descriptor Ascent/Descent, not FontBBox; the trailing space (2.5 + word spacing) moves the cursor.
        assert_eq!(leaves[0]["textRuns"], json!([[100., 198., 107.5, 208.]]));
        assert!(leaves[0]["bounds"].is_null());
        // Second show starts after x + space + Tw = 9.5; its TJ adjustment of -1000 adds 10 between glyphs.
        assert_eq!(
            leaves[1]["textMatrix"],
            json!([1., 0., 0., 1., 109.5, 200.])
        );
        // A TJ array keeps one run per string, as separate content items.
        assert_eq!(
            leaves[1]["textRuns"],
            json!([[109.5, 198., 114.5, 208.], [124.5, 198., 129.5, 208.]])
        );
        // Identity-H: two-byte CIDs, /W list and range forms; word spacing never applies.
        assert_eq!(leaves[2]["textRuns"], json!([[0., -2., 10., 8.]]));
    }
    #[test]
    fn identity_v_text_follows_vertical_writing_metrics() {
        // ISO 32000-1, 9.7.4.3: DW2 [880 -1000] places each 600-wide glyph centred on the origin.
        let mut doc = fixture();
        let page = doc.get_pages()[&1];
        let descriptor=doc.add_object(dictionary!{"Type"=>"FontDescriptor","FontName"=>"Custom","Ascent"=>800,"Descent"=>-200});
        let cid=doc.add_object(dictionary!{"Type"=>"Font","Subtype"=>"CIDFontType2","BaseFont"=>"CustomCID","FontDescriptor"=>descriptor,"W"=>vec![5.into(),vec![600.into()].into()],"DW"=>1000});
        let type0=doc.add_object(dictionary!{"Type"=>"Font","Subtype"=>"Type0","BaseFont"=>"Composite","Encoding"=>"Identity-V","DescendantFonts"=>vec![Object::Reference(cid)]});
        let content = doc.add_object(lopdf::Stream::new(
            Dictionary::new(),
            b"BT /F0 10 Tf 1 0 0 1 100 200 Tm [<0005> -500 <0005>] TJ ET".to_vec(),
        ));
        let node = doc.get_object_mut(page).unwrap().as_dict_mut().unwrap();
        node.set("Contents", content);
        node.set("Resources", dictionary! {"Font"=>dictionary!{"F0"=>type0}});
        let runs = |doc: &Document| leaves_of(doc, page)[0]["textRuns"].clone();
        assert_eq!(
            runs(&doc),
            json!([[97., 189.2, 103., 199.2], [97., 184.2, 103., 194.2]])
        );
        // /W2 (range form): CID 5 advances 900 down, origin vector (300, 700).
        let w2 = vec![5.into(), 5.into(), (-900).into(), 300.into(), 700.into()];
        doc.get_object_mut(cid)
            .unwrap()
            .as_dict_mut()
            .unwrap()
            .set("W2", w2);
        assert_eq!(
            runs(&doc),
            json!([[97., 191., 103., 201.], [97., 187., 103., 197.]])
        );
        // A damaged /W2 entry ends the list: CID 5 keeps the /DW2 metrics.
        doc.get_object_mut(cid)
            .unwrap()
            .as_dict_mut()
            .unwrap()
            .set("W2", vec![5.into(), "x".into()]);
        assert_eq!(
            runs(&doc),
            json!([[97., 189.2, 103., 199.2], [97., 184.2, 103., 194.2]])
        );
    }
    #[test]
    fn embedded_cmaps_index_w_by_cid_and_type3_widths_ignore_the_font_matrix() {
        let mut doc = fixture();
        let page = doc.get_pages()[&1];
        let descriptor=doc.add_object(dictionary!{"Type"=>"FontDescriptor","FontName"=>"Custom","Ascent"=>800,"Descent"=>-200});
        // /W keyed like character codes (65 -> 500) is not used: the CMap maps <0041> to CID 3
        // (W[3] = 250) and <0042> to CID 2 (no entry: DW 1000).
        let cid=doc.add_object(dictionary!{"Type"=>"Font","Subtype"=>"CIDFontType2","BaseFont"=>"Custom","FontDescriptor"=>descriptor,"W"=>vec![65.into(),vec![500.into()].into(),3.into(),vec![250.into()].into()],"DW"=>1000});
        let cmap=doc.add_object(lopdf::Stream::new(dictionary!{"Type"=>"CMap"},
            b"1 begincodespacerange <0000> <ffff> endcodespacerange 1 begincidchar <0041> 3 endcidchar 1 begincidrange <0042> <0043> 2 endcidrange".to_vec()));
        let type0=doc.add_object(dictionary!{"Type"=>"Font","Subtype"=>"Type0","BaseFont"=>"Custom","Encoding"=>cmap,"DescendantFonts"=>vec![Object::Reference(cid)]});
        // Type3: Widths / 1000 whatever the FontMatrix, height from the raw FontBBox.
        let type3=doc.add_object(dictionary!{"Type"=>"Font","Subtype"=>"Type3","FontMatrix"=>vec![0.012.into(),0.into(),0.into(),(-0.012).into(),0.into(),0.into()],"FontBBox"=>vec![0.into(),0.into(),1000.into(),1000.into()],"FirstChar"=>1,"LastChar"=>1,"Widths"=>vec![71.into()],"CharProcs"=>Dictionary::new()});
        let content=doc.add_object(lopdf::Stream::new(Dictionary::new(),
            b"BT /F0 10 Tf 1 0 0 1 0 0 Tm <0041> Tj <0042> Tj ET BT /F3 10 Tf 1 0 0 1 0 50 Tm <01> Tj ET".to_vec()));
        let node = doc.get_object_mut(page).unwrap().as_dict_mut().unwrap();
        node.set("Contents", content);
        node.set(
            "Resources",
            dictionary! {"Font"=>dictionary!{"F0"=>type0,"F3"=>type3}},
        );
        let leaves = leaves_of(&doc, page);
        assert_eq!(leaves[0]["textRuns"], json!([[0., -2., 2.5, 8.]]));
        assert_eq!(leaves[1]["textRuns"], json!([[2.5, -2., 12.5, 8.]]));
        assert_eq!(leaves[2]["textRuns"], json!([[0., 50., 0.71, 60.]]));
    }
    #[test]
    fn tj_numbers_fold_into_the_string_step_and_curves_are_bounded_by_their_extrema() {
        let mut doc = fixture();
        let page = doc.get_pages()[&1];
        let descriptor=doc.add_object(dictionary!{"Type"=>"FontDescriptor","FontName"=>"Custom","Ascent"=>800,"Descent"=>-200});
        // Codes 54 ('6') and 100 ('d'), both 500 wide.
        let mut widths = vec![Object::Integer(0); 47];
        widths[0] = 500.into();
        widths[46] = 500.into();
        let font=doc.add_object(dictionary!{"Type"=>"Font","Subtype"=>"TrueType","BaseFont"=>"Custom","FirstChar"=>54,"Widths"=>widths,"FontDescriptor"=>descriptor});
        let content=doc.add_object(lopdf::Stream::new(Dictionary::new(),
            b"BT /F1 1 Tf 0.2 80.6 -13.3 0 118.2 176.6 Tm [(6) 500 (6) 500 (d)] TJ ET 0 0 m 0 100 100 100 100 0 c S".to_vec()));
        let node = doc.get_object_mut(page).unwrap().as_dict_mut().unwrap();
        node.set("Contents", content);
        node.set("Resources", dictionary! {"Font"=>dictionary!{"F1"=>font}});
        let leaves = leaves_of(&doc, page);
        let runs = leaves[0]["textRuns"].as_array().unwrap();
        for run in runs {
            assert_eq!(run[1].as_f64(), Some(176.6));
        }
        assert_eq!(leaves[1]["bounds"], json!([0., 0., 100., 75.]));
    }
    #[test]
    fn painted_paths_have_their_subpaths_in_device_space() {
        let mut doc = fixture();
        let page = doc.get_pages()[&1];
        let content = doc.add_object(lopdf::Stream::new(
            Dictionary::new(),
            b"2 0 0 2 0 0 cm 10 20 m 30 40 l h 30 0 m 40 0 l 0 0 5 5 re B".to_vec(),
        ));
        doc.get_object_mut(page)
            .unwrap()
            .as_dict_mut()
            .unwrap()
            .set("Contents", content);
        let leaf = &leaves_of(&doc, page)[0];
        let subpaths = json!([
            [[20., 40.], [60., 80.]],
            [[60., 0.], [80., 0.]],
            [[0., 0.], [10., 0.], [10., 10.], [0., 10.]]
        ]);
        assert_eq!(leaf["subpaths"], subpaths);
        assert_eq!(leaf["strokeSubpaths"], subpaths);
        assert_eq!(leaf["strokeClosed"], json!([true, false, true]));
        assert_eq!(leaf["bounds"], json!([0., 0., 80., 80.]));
    }
    #[test]
    fn a_string_advance_scales_by_tz_over_100_last() {
        let mut doc = fixture();
        let page = doc.get_pages()[&1];
        let descriptor=doc.add_object(dictionary!{"Type"=>"FontDescriptor","FontName"=>"Custom","Ascent"=>750,"Descent"=>-250});
        let mut widths = vec![Object::Integer(0); 22];
        widths[0] = 494.into();
        widths[4] = 503.into();
        widths[11] = 246.into();
        widths[21] = 473.into();
        let font=doc.add_object(dictionary!{"Type"=>"Font","Subtype"=>"TrueType","BaseFont"=>"Custom","FirstChar"=>97,"Widths"=>widths,"FontDescriptor"=>descriptor});
        let content=doc.add_object(lopdf::Stream::new(Dictionary::new(),
            b"BT /F1 1 Tf -0.0036000000000000003 Tc 0 24 -24 0 200.1 396.65999999999997 Tm [(ev) 12 (al)] TJ ET BT /F1 1 Tf -0.0036000000000000003 Tc 0 24 -24 0 200.1 396.66 Tm [(ev) 12 (al)] TJ ET".to_vec()));
        let node = doc.get_object_mut(page).unwrap().as_dict_mut().unwrap();
        node.set("Contents", content);
        node.set("Resources", dictionary! {"Font"=>dictionary!{"F1"=>font}});
        let leaves = leaves_of(&doc, page);
        assert_eq!(
            leaves[0]["textRuns"][1][1].as_f64(),
            Some(419.62319999999994)
        );
        assert_eq!(leaves[1]["textRuns"][1][1].as_f64(), Some(419.6232));
    }
    #[test]
    fn embedded_truetype_hhea_overrides_descriptor_ascent_and_descent() {
        let mut doc = fixture();
        // sfnt with head (unitsPerEm 2048) and hhea (ascender 1536, descender -512).
        let mut font = vec![0, 1, 0, 0, 0, 2, 0, 0, 0, 0, 0, 0];
        for (tag, offset) in [(b"head", 44u32), (b"hhea", 98u32)] {
            font.extend_from_slice(tag);
            font.extend_from_slice(&[0; 4]);
            font.extend_from_slice(&offset.to_be_bytes());
            font.extend_from_slice(&[0; 4]);
        }
        font.resize(98 + 36, 0);
        font[44 + 18..44 + 20].copy_from_slice(&2048u16.to_be_bytes());
        font[98 + 4..98 + 6].copy_from_slice(&1536i16.to_be_bytes());
        font[98 + 6..98 + 8].copy_from_slice(&(-512i16).to_be_bytes());
        let program = doc.add_object(lopdf::Stream::new(Dictionary::new(), font));
        let descriptor = dictionary! {"Type"=>"FontDescriptor","FontName"=>"Calibri","Ascent"=>1026,"Descent"=>-312,"FontFile2"=>program};
        assert_eq!(
            FontValues::default().embedded_extent(&doc, &descriptor, Some("TrueType")),
            Some((750., -250.))
        );
        let cff = doc.add_object(lopdf::Stream::new(
            Dictionary::new(),
            vec![1, 0, 4, 1, 0, 0, 0, 0],
        ));
        assert_eq!(
            FontValues::default().embedded_extent(
                &doc,
                &dictionary! {"FontFile3"=>cff},
                Some("Type1")
            ),
            None
        );
        assert_eq!(
            FontValues::default().embedded_extent(
                &doc,
                &dictionary! {"FontFile3"=>program},
                Some("Type1")
            ),
            None
        );
    }

    #[test]
    fn direct_leafcode_writers_match_serde_bit_for_bit() {
        let subpaths = vec![vec![[1.5, -2.25], [3.0, 4.0]], vec![[0.0, f64::NAN]]];
        let mut a = Vec::new();
        encode_subpaths(&subpaths, &mut a);
        let mut b = Vec::new();
        crate::leafcode::encode_serialize(&subpaths, &mut b);
        assert_eq!(a, b);

        let mut rec_direct = Record::default();
        rec_direct.set_bool("b", true);
        rec_direct.set_null("n");
        rec_direct.set_f64("f", 2.5);
        rec_direct.set_opt_f64("of", None);
        rec_direct.set_opt_i64("oi", Some(-7));
        rec_direct.set_i64("i", -42);
        rec_direct.set_u64("u", 300);
        rec_direct.set_str("s", "hi");
        rec_direct.set_f64_slice("sl", &[1.0, 2.0]);

        let mut rec_serde = Record::default();
        rec_serde.set("b", &true);
        rec_serde.set("n", &Option::<i32>::None);
        rec_serde.set("f", &2.5f64);
        rec_serde.set("of", &Option::<f64>::None);
        rec_serde.set("oi", &Some(-7i64));
        rec_serde.set("i", &-42i64);
        rec_serde.set("u", &300u64);
        rec_serde.set("s", "hi");
        rec_serde.set("sl", &[1.0f64, 2.0]);
        assert_eq!(rec_direct.to_value(), rec_serde.to_value());

        let rects = Some(vec![[1.0, 2.0, 3.0, 4.0], [-0.5, 0.0, f64::NAN, 9.25]]);
        a.clear();
        b.clear();
        encode_opt_rects(rects.as_deref(), &mut a);
        crate::leafcode::encode_serialize(&rects, &mut b);
        assert_eq!(a, b);

        let rect_runs = Some(vec![vec![[1.0, 2.0, 3.0, 4.0]], vec![]]);
        a.clear();
        b.clear();
        encode_opt_rect_runs(rect_runs.as_deref(), &mut a);
        crate::leafcode::encode_serialize(&rect_runs, &mut b);
        assert_eq!(a, b);

        let usizes = Some(vec![0usize, 5, 300]);
        a.clear();
        b.clear();
        encode_opt_usizes(usizes.as_deref(), &mut a);
        crate::leafcode::encode_serialize(&usizes, &mut b);
        assert_eq!(a, b);

        // An inline image: its abbreviations written out and its colour space looked up.
        let doc = Document::with_version("1.7");
        let resources = dictionary! {
            "ColorSpace" => dictionary! { "CS1" => Object::Name(b"DeviceRGB".to_vec()) }
        };
        let raw_dict = dictionary! {
            "W" => 2,
            "H" => 1,
            "BPC" => 8,
            "CS" => "CS1",
            "F" => vec![Object::Name(b"A85".to_vec()), Object::Name(b"Fl".to_vec())],
            "IM" => false,
            "D" => vec![Object::Integer(0), Object::Integer(1)],
        };
        let expected = json!({
            "data": "01abff",
            "dict": {
                "Width": 2,
                "Height": 1,
                "BitsPerComponent": 8,
                "ColorSpace": {"name": "DeviceRGB"},
                "Filter": [{"name": "ASCII85Decode"}, {"name": "FlateDecode"}],
                "ImageMask": false,
                "Decode": [0, 1]
            }
        });
        a.clear();
        b.clear();
        encode_inline_image(&raw_dict, &resources, &doc, &[0x01, 0xab, 0xff], &mut a);
        assert_eq!(crate::leafcode::decode(&mut a.as_slice()), expected);
        // Verify `encode_inline_image_fast` matches `encode_inline_image` bit-for-bit across
        // unfiltered device colorspaces, filtered + `/DP <<...>>` sub-dictionaries, stencil masks,
        // and `/Resources/ColorSpace` resolution.
        let fast_streams: &[&[u8]] = &[
            b"BI /W 2 /H 1 /BPC 8 /CS /G ID \x00\xff EI",
            b"BI /CS/CMYK /W 7 /H 1 /BPC 8 /F/Fl /DP<</Predictor 15 /Columns 7 /Colors 4>> ID \x78\x9c\x01\xab\nEI ",
            b"BI /W 2 /H 1 /BPC 8 /CS /CS1 /IM false /I true /F /Fl ID \x01\xab\xff EI\n",
            b"BI /Width 2 /W 4 /H 1 /BPC 1 /IM true ID \xf0 EI",
        ];
        for &stream in fast_streams {
            let flat = Operations::decode_strict(stream).expect("decode_strict inline");
            let flat_stream = flat.iter().next().expect("inline op").operands[0]
                .as_stream()
                .expect("inline stream");
            let mut expected_bytes = Vec::new();
            encode_inline_image(
                &flat_stream.dict,
                &resources,
                &doc,
                &flat_stream.content,
                &mut expected_bytes,
            );
            let mut fast_hits = 0usize;
            let mut fast_bytes = Vec::new();
            Operations::for_each_strict_fast(stream, |fast_op| {
                if let lopdf::content::FastOp::InlineImage(img) = fast_op {
                    fast_hits += 1;
                    encode_inline_image_fast(
                        img,
                        &resources,
                        &doc,
                        img.data,
                        None,
                        &mut fast_bytes,
                    );
                }
                Ok::<(), ()>(())
            })
            .expect("for_each_strict_fast inline");
            assert_eq!(fast_hits, 1, "expected fast inline image path");
            assert_eq!(fast_bytes, expected_bytes);
        }
    }

    #[test]
    fn content_after_unmatched_q_and_emc_is_read() {
        let mut doc = fixture();
        let page = doc.get_pages()[&1];
        let content = doc.add_object(lopdf::Stream::new(
            Dictionary::new(),
            b"q 0 0 10 10 re f Q 20 20 10 10 re f Q EMC 40 40 10 10 re f".to_vec(),
        ));
        doc.get_object_mut(page)
            .unwrap()
            .as_dict_mut()
            .unwrap()
            .set("Contents", content);
        let leaves = leaves_of(&doc, page);
        assert_eq!(leaves.len(), 3);
        assert!(leaves.iter().all(|leaf| leaf["kind"] == "path"));
    }

    #[test]
    fn fast_content_stream_matches_decode_strict_bit_for_bit() {
        let streams: &[&[u8]] = &[
            b"",
            b"   % trailing comment",
            b"q 1 0 0 1 10 20 cm 0 0 m 100.5 -20.25 l -0 -0.0 l 1 2 3 4 5 6 c h f* S Q\n% end",
            b"1234567890123456789 0.1234567890123456789 m 1 2 3 4 5 6 7 l null f true S false Q",
            b"1 J 0 j 2 Tr 10 M [] 0 d [3 2] 0.5 d /CS1 cs 0.5 scn BT /F1 12 Tf [(Hi) -20 (There)] TJ ET",
            b"BI /W 2 /H 2 /CS /G /BPC 8 ID \x00\xFF\xFF\x00 EI q 1 0 0 rg 0 0 10 10 re W* n Q",
        ];
        for &stream in streams {
            let flat = Operations::decode_strict(stream).expect("decode_strict");
            let expected: Vec<(String, Vec<f64>)> = flat
                .iter()
                .map(|op| {
                    (
                        op.operator.to_string(),
                        op.operands
                            .iter()
                            .map(|o| match o {
                                Object::Integer(i) => *i as f64,
                                Object::Real(r) => *r,
                                _ => f64::NAN,
                            })
                            .collect(),
                    )
                })
                .collect();
            let mut got = Vec::new();
            Operations::for_each_strict_fast(stream, |fast_op| {
                match fast_op {
                    lopdf::content::FastOp::Numeric {
                        operator,
                        nums,
                        len,
                    } => got.push((operator.to_string(), nums[..len as usize].to_vec())),
                    lopdf::content::FastOp::InlineImage(_) => {
                        got.push(("BI".to_string(), vec![f64::NAN]));
                    }
                    lopdf::content::FastOp::General(op) => got.push((
                        op.operator.to_string(),
                        op.operands
                            .iter()
                            .map(|o| match o {
                                Object::Integer(i) => *i as f64,
                                Object::Real(r) => *r,
                                _ => f64::NAN,
                            })
                            .collect(),
                    )),
                }
                Ok::<(), ()>(())
            })
            .expect("for_each_strict_fast");
            assert_eq!(got.len(), expected.len());
            for ((gop, gv), (eop, ev)) in got.iter().zip(expected.iter()) {
                assert_eq!(gop, eop);
                assert_eq!(gv.len(), ev.len());
                for (a, b) in gv.iter().zip(ev.iter()) {
                    if a.is_nan() && b.is_nan() {
                        continue;
                    }
                    assert_eq!(a.to_bits(), b.to_bits(), "mismatch on {gop}: {a} vs {b}");
                }
            }
        }
    }

    #[test]
    fn content_stream_joiner_preserves_split_strings_and_separates_tokens() {
        // Split literal string across /Contents array: must NOT inject LF inside `(...)`.
        let mut j = ContentStreamJoiner::new();
        j.push_owned(b"BT /F1 12 Tf (Pot".to_vec());
        j.push_owned(b"ato) Tj ET".to_vec());
        assert_eq!(j.into_bytes(), b"BT /F1 12 Tf (Potato) Tj ET");

        // Split nested / escaped literal string: must NOT inject LF.
        let mut j = ContentStreamJoiner::new();
        j.push_owned(b"BT (a\\(".to_vec());
        j.push_owned(b"b\\".to_vec());
        j.push_owned(b")c) Tj ET".to_vec());
        assert_eq!(j.into_bytes(), b"BT (a\\(b\\)c) Tj ET");

        // Split inline image binary stream: must NOT inject LF inside `ID ... EI`.
        let mut j = ContentStreamJoiner::new();
        j.push_owned(b"BI /W 2 /H 1 /CS /G /BPC 8 ID \x00".to_vec());
        j.push_owned(b"\xFF\nEI".to_vec());
        assert_eq!(
            j.into_bytes(),
            b"BI /W 2 /H 1 /CS /G /BPC 8 ID \x00\xFF\nEI"
        );

        // Token boundary and `% comment` splits MUST insert LF; `/ID` name must NOT trigger inline image.
        let mut j = ContentStreamJoiner::new();
        j.push_owned(b"/Span <</ID (x)>> BDC % trailing comment".to_vec());
        j.push_owned(b"q".to_vec());
        j.push_owned(b"BT ET Q EMC".to_vec());
        assert_eq!(
            j.into_bytes(),
            b"/Span <</ID (x)>> BDC % trailing comment\nq\nBT ET Q EMC"
        );
    }
}
