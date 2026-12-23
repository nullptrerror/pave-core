// Copyright 2026 Matias Miranda Noriega (NullPtrError)
// SPDX-License-Identifier: MPL-2.0

//! Content-stream walker extracting painted text runs, paths, images, shadings,
//! Form XObjects, marked-content stacks, and geometry from PDF pages.

use crate::cmap::{CMap, CMaps};
use crate::color::{is_cmyk_based, space_from_resource, to_rgb_with_hooks, Space};
use crate::font_values::{simple_widths, CidWidths, FontValues, VerticalWidths};
use crate::function::Functions;
use crate::hooks::{CustomCMap, DefaultHooks, OperandKind, ScanHooks};
use crate::leafcode::{Record, RecordBatch, RecordWriter};
use crate::page_budget::{self, PageShare};
use crate::pdf_utils::ReadOnce;
use crate::standard_fonts::*;
use lopdf::{content::Operations, dictionary, Dictionary, Document, Object, ObjectId};
use serde_json::{json, Value};
use std::collections::{HashMap, HashSet};
use std::sync::Arc;

static DEFAULT_HOOKS: DefaultHooks = DefaultHooks;

const MAX_DEPTH: usize = 64;
/// `/Parent` links followed up from a page: a page tree may be as deep as the document's
/// page count; a visited set prevents cycles.
pub(crate) const MAX_PAGE_TREE_DEPTH: usize = 1 << 16;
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
/// Estimated bytes for a point of the path that is being built: it is kept in up to four forms.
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

/// Part of a page's content that could not be analysed.
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Unread {
    pub reason: String,
    /// Whether another finding names the cause.
    pub reported: bool,
}

pub(crate) fn error(e: impl std::fmt::Display) -> String {
    format!("SEMANTIC_PDF_INVALID: {e}")
}
/// Walk error for `Do` naming an XObject absent from `/Resources /XObject`.
pub const XOBJECT_MISSING: &str = "XObject not in the resources:";
/// Walk error for `Do` naming an XObject entry that is not a stream.
pub const XOBJECT_NOT_STREAM: &str = "XObject no stream:";
/// Walk error for `gs` naming an ExtGState with an unreadable function entry (when enabled by policy).
pub const EXTGSTATE_FUNCTION: &str = "ExtGState function no dictionary or stream:";
/// Walk error for `gs` naming an ExtGState that is a stream rather than a dictionary (when enabled by policy).
pub const EXTGSTATE_STREAM: &str = "ExtGState a stream:";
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
    let mut seen = HashSet::new();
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
fn text_string(doc: &Document, d: &Dictionary, key: &[u8]) -> Option<String> {
    d.get(key)
        .ok()
        .and_then(|o| resolve(doc, o).ok())
        .and_then(|o| lopdf::decode_text_string(o).ok())
}
fn resolved_name(doc: &Document, d: &Dictionary, key: &[u8]) -> Option<String> {
    d.get(key)
        .ok()
        .and_then(|o| resolve(doc, o).ok())
        .and_then(|o| o.as_name().ok())
        .map(|n| String::from_utf8_lossy(n).into_owned())
}

/// A font's fields in a text leaf (`font_metadata` and three of its entries), encoded once
/// for every leaf of the font.
struct FontFields {
    metadata: Vec<u8>,
    base_font_name: Vec<u8>,
    bbox: Vec<u8>,
    matrix: Vec<u8>,
}

impl FontFields {
    fn new(metadata: &Value) -> FontFields {
        let encoded = |value: &Value| {
            let mut bytes = Vec::new();
            crate::leafcode::encode(value, &mut bytes);
            bytes
        };
        FontFields {
            metadata: encoded(metadata),
            base_font_name: encoded(&metadata["baseFontName"]),
            bbox: encoded(&metadata["fontBBox"]),
            matrix: encoded(&metadata["fontMatrix"]),
        }
    }
    fn write(&self, r: &mut RecordWriter<'_>) {
        r.set_encoded("fontMetadata", &self.metadata);
        r.set_encoded("baseFontName", &self.base_font_name);
        r.set_encoded("fontBBox", &self.bbox);
        r.set_encoded("fontMatrix", &self.matrix);
    }
}

/// Preserve source font metrics without inventing standard-font replacements.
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
    let bbox_source = descriptor
        .filter(|d| d.has(b"FontBBox"))
        .or_else(|| metrics_font.has(b"FontBBox").then_some(metrics_font));
    let font_bbox = bbox_source
        .and_then(|d| d.get_opt(b"FontBBox"))
        .map(|o| numbers::<4>(doc, o))
        .transpose()?;
    let matrix_source = font
        .get_opt(b"FontMatrix")
        .or_else(|| metrics_font.get_opt(b"FontMatrix"));
    let font_matrix = matrix_source.map(|o| numbers::<6>(doc, o)).transpose()?;
    let optional_metric = |key: &[u8]| -> Result<Option<f64>, String> {
        descriptor
            .and_then(|d| d.get(key).ok())
            .map(|o| number(doc, o))
            .transpose()
    };
    Ok(
        json!({"resourceName":resource_name,"objectId":object_id(font_object),"subtype":subtype,"baseFontName":resolved_name(doc,font,b"BaseFont"),"descendantBaseFontName":resolved_name(doc,metrics_font,b"BaseFont"),"fontDescriptorObjectId":descriptor_object.and_then(object_id),"hasFontDescriptor":descriptor.is_some(),"fontBBox":font_bbox,"fontMatrix":font_matrix,"metricsSource":if descriptor.is_some_and(|d|d.has(b"FontBBox")){Some("FontDescriptor")}else if font_bbox.is_some(){Some("fontDictionary")}else{None},"ascent":optional_metric(b"Ascent")?,"descent":optional_metric(b"Descent")?,"capHeight":optional_metric(b"CapHeight")?,"fontWeight":optional_metric(b"FontWeight")?,"fontName":descriptor.and_then(|d|resolved_name(doc,d,b"FontName")),"embedded":descriptor.is_some_and(|d|d.has(b"FontFile")||d.has(b"FontFile2")||d.has(b"FontFile3"))}),
    )
}
/// Glyph advances and vertical extent declared by a font dictionary.
#[derive(Clone)]
struct FontWidths {
    two_byte: bool,
    cmap: Arc<CMap>,
    custom_cmap: Option<&'static dyn CustomCMap>,
    first_char: i64,
    widths: Vec<f64>,
    cid_widths: CidWidths,
    missing: f64,
    ascent: f64,
    descent: f64,
    vertical: bool,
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
        if self.vertical {
            return 0.;
        }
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
        match self.custom_cmap {
            Some(cmap) => cmap.cid(code, length).unwrap_or(0),
            None => self.cmap.cid(code, length),
        }
    }
    /// `(code, byte length)` of each character code of a string.
    fn codes(&self, bytes: &[u8]) -> Vec<(u32, usize)> {
        let mut codes = Vec::new();
        self.codes_into(bytes, &mut codes);
        codes
    }
    /// `codes` into `codes` (cleared first), reusing allocation across strings.
    fn codes_into(&self, bytes: &[u8], codes: &mut Vec<(u32, usize)>) {
        if let Some(cmap) = self.custom_cmap {
            codes.clear();
            codes.extend(cmap.split_codes(bytes));
            return;
        }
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
    font_widths_with_hooks(doc, resources, resource_name, &DEFAULT_HOOKS)
}
#[cfg(test)]
fn font_widths_with_hooks(
    doc: &Document,
    resources: &Dictionary,
    resource_name: Option<&str>,
    hooks: &dyn ScanHooks,
) -> Result<Option<FontWidths>, String> {
    let Some(font_object) = font_resource(doc, resources, resource_name)? else {
        return Ok(None);
    };
    font_object_widths(doc, font_object, &FontValues::default(), hooks)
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
type CompositeCMap = (Arc<CMap>, Option<&'static dyn CustomCMap>);
fn composite_cmap(
    doc: &Document,
    font: &Dictionary,
    cmaps: &CMaps,
    hooks: &dyn ScanHooks,
) -> Result<Option<CompositeCMap>, String> {
    let custom = |n: &[u8]| {
        std::str::from_utf8(n)
            .ok()
            .and_then(|s| hooks.custom_cmap(s))
    };
    let adobe = |n: &[u8]| std::str::from_utf8(n).ok().and_then(crate::cjk::predefined);
    let allow_cjk = !hooks.rule_policy().disable_cjk_collection_fallback;
    let cmap = match font
        .get_opt(b"Encoding")
        .map(|o| resolve(doc, o))
        .transpose()?
    {
        Some(Object::Name(n)) if n.as_slice() == b"Identity-H" || n.as_slice() == b"Identity-V" => {
            Arc::new(CMap::identity())
        }
        Some(Object::Name(n)) if custom(n).is_some() => {
            return Ok(Some((Arc::default(), custom(n))));
        }
        Some(Object::Name(n)) if allow_cjk && adobe(n).is_some() => {
            Arc::new(CMap::predefined(adobe(n).expect("checked")))
        }
        Some(Object::Stream(_)) => match cmaps.embedded(doc, font, b"Encoding") {
            Some(cmap) => cmap,
            None => return Ok(None),
        },
        _ => return Ok(None),
    };
    Ok(Some((cmap, None)))
}
/// Finds the CID for a character code of a composite font, 0 if the Encoding CMap has none.
/// `None` if the font has no Encoding CMap that is known and can be read.
pub(crate) fn cid_finder(
    doc: &Document,
    font: &Dictionary,
    cmaps: &CMaps,
    hooks: &dyn ScanHooks,
) -> Option<impl Fn(u32) -> u32> {
    let (cmap, custom) = composite_cmap(doc, font, cmaps, hooks).ok()??;
    if custom.is_none() && !cmap.readable {
        return None;
    }
    Some(move |code: u32| {
        if let Some(custom) = custom {
            return (1..=4).find_map(|n| custom.cid(code, n)).unwrap_or(0);
        }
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
    hooks: &dyn ScanHooks,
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
            custom_cmap: None,
            first_char,
            widths,
            cid_widths: CidWidths::default(),
            missing,
            ascent,
            descent,
            vertical: false,
            writing: None,
        }));
    }
    let two_byte = subtype.as_deref() == Some("Type0");
    let mut cmap = Arc::default();
    let mut custom_cmap = None;
    let mut metrics_id = None;
    let metrics_font = if two_byte {
        let Some(found) = composite_cmap(doc, font, &values.cmaps, hooks)? else {
            return Ok(None);
        };
        (cmap, custom_cmap) = found;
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
        custom_cmap,
        first_char: 0,
        widths: Vec::new(),
        cid_widths: CidWidths::default(),
        missing: 0.,
        ascent,
        descent,
        vertical: false,
        writing: None,
    };
    if !hooks.walker_policy().vertical_writing {
        result.vertical =
            two_byte && resolved_name(doc, font, b"Encoding").as_deref() == Some("Identity-V");
    } else if two_byte && writes_vertically(doc, font, &result.cmap)? {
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
            result.widths = standard_widths(doc, font, index, hooks)?;
            return Ok(Some(result));
        }
        let Ok(widths) = font.get(b"Widths") else {
            return Ok(None);
        };
        let legacy_std14 = hooks.walker_policy().legacy_standard14_widths
            && (descriptor.is_none()
                || (matches!(subtype.as_deref(), Some("Type1" | "MMType1"))
                    && resolved_name(doc, font, b"BaseFont")
                        .is_some_and(|name| STANDARD_FONTS.contains(&name.as_str()))));
        let first_char = if legacy_std14 {
            0
        } else {
            font.get_opt(b"FirstChar")
                .map(|o| number(doc, o))
                .transpose()?
                .unwrap_or(0.) as i64
        };
        (result.first_char, result.widths) = simple_widths(doc, widths, first_char, usize::MAX)?;
        result.missing = if legacy_std14 {
            0.
        } else {
            metric(b"MissingWidth")?.unwrap_or(0.)
        };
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
/// 9.6.2.2 and Annex D), with optional override via `ScanHooks::custom_standard_widths`.
fn standard_widths(
    doc: &Document,
    font: &Dictionary,
    index: usize,
    hooks: &dyn ScanHooks,
) -> Result<Vec<f64>, String> {
    if let Some(widths) = hooks.custom_standard_widths(doc, font, index) {
        return widths;
    }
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
        let find = |g: &str| {
            STANDARD_WIDTHS
                .binary_search_by(|(f, n, _)| f.cmp(&font_index).then_with(|| (*n).cmp(g)))
                .ok()
                .map(|i| STANDARD_WIDTHS[i].2 as f64)
        };
        find("*").or_else(|| find(glyph)).unwrap_or(0.)
    };
    Ok(glyphs.iter().map(|g| width(g)).collect())
}
type RunSpan = (Matrix, Vec<[f64; 2]>);
type RunGlyphs = (Vec<[f64; 4]>, Vec<[f64; 4]>, RunSpan);
type GlyphCellsResult = Result<
    (
        Vec<Vec<[f64; 4]>>,
        Vec<Vec<[f64; 4]>>,
        f64,
        Matrix,
        Vec<RunSpan>,
    ),
    String,
>;

/// Text-space glyph cells of one show operator (`[x0, bottom, x1, top]`), grouped per string
type FastGlyphCellsResult = Result<
    (
        Vec<[f64; 4]>,
        Vec<Vec<[f64; 4]>>,
        Option<Vec<usize>>,
        Matrix,
    ),
    String,
>;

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

/// Fast path for horizontal text under identity Form placement when inventory-only fields
/// (`glyphOrigins`, `textBounds`, `textRunFlips`) are not requested: computes `run_rects`
/// and device-space `glyph_rects` in one pass without allocating intermediate `runs` or
/// `spans` nested vectors.
fn glyph_cells_fast(
    font: &FontWidths,
    show: &Object,
    state: &State,
    codes: &mut Vec<(u32, usize)>,
) -> FastGlyphCellsResult {
    let (size, scale) = (state.font_size, state.horizontal_scale);
    let (bottom, top) = (
        state.rise + font.descent / 1000. * size,
        state.rise + font.ascent / 1000. * size,
    );
    let mut tm = state.text_matrix;
    let init_runs = match show {
        Object::Array(items) => items.len(),
        _ => 1,
    };
    let mut run_rects: Vec<[f64; 4]> = Vec::with_capacity(init_runs);
    let mut glyph_rects: Vec<Vec<[f64; 4]>> = Vec::with_capacity(init_runs);
    let mut kept: Vec<usize> = Vec::with_capacity(init_runs);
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

        let mut device: Vec<[f64; 4]> = Vec::with_capacity(codes.len().max(1));
        let mut has_glyph = false;
        let mut first_t0 = 0.0;
        let mut last_t1 = 0.0;

        if codes.is_empty() && !bytes.is_empty() && (font.two_byte || font.custom_cmap.is_some()) {
            let w = -state.char_space * scale;
            let p0 = point(start, 0., bottom);
            let p1 = point(start, w, bottom);
            let p2 = point(start, w, top);
            let p3 = point(start, 0., top);
            device.push(bbox4(
                point(state.ctm, p0[0], p0[1]),
                point(state.ctm, p1[0], p1[1]),
                point(state.ctm, p2[0], p2[1]),
                point(state.ctm, p3[0], p3[1]),
            ));
            has_glyph = true;
            first_t0 = 0.0;
            last_t1 = w;
        }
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
            device.push(bbox4(
                point(state.ctm, p0[0], p0[1]),
                point(state.ctm, p1[0], p1[1]),
                point(state.ctm, p2[0], p2[1]),
                point(state.ctm, p3[0], p3[1]),
            ));
            if !has_glyph {
                first_t0 = t;
                has_glyph = true;
            }
            last_t1 = t + advance + wide_spaces * state.word_space * scale;
            if font.custom_cmap.is_some() {
                wide_spaces += (font.cid(code, length) == 32) as u8 as f64
                    - (length == 1 && code == 32) as u8 as f64;
            } else if length != 1 && code == 32 {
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
            run_rects.push(bbox4(
                point(m, first_t0, bottom),
                point(m, last_t1, bottom),
                point(m, last_t1, top),
                point(m, first_t0, top),
            ));
            glyph_rects.push(device);
            kept.push(run_idx);
        }
    };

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
            let after_string =
                |k: usize| k > 0 && matches!(&items[k - 1], Object::String(b, _) if !b.is_empty());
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
                                && matches!(&items[k - 1], Object::Integer(_) | Object::Real(_)))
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
    let kept_opt = if kept.len() == orig_run_count {
        None
    } else {
        Some(kept)
    };
    Ok((run_rects, glyph_rects, kept_opt, tm))
}

/// (a `TJ` array yields one group per string element), plus device-space cells, total advance,
/// resulting text matrix, and per-run start matrices and glyph spans.
fn glyph_cells(
    font: &FontWidths,
    show: &Object,
    state: &State,
    codes: &mut Vec<(u32, usize)>,
) -> GlyphCellsResult {
    if let Some(writing) = &font.writing {
        return vertical_glyph_cells(font, writing, show, state);
    }
    let (size, scale) = (state.font_size, state.horizontal_scale);
    let (bottom, top) = (
        state.rise + font.descent / 1000. * size,
        state.rise + font.ascent / 1000. * size,
    );
    let mut x = 0.;
    let mut runs = Vec::new();
    let mut devices = Vec::new();
    let mut spans = Vec::new();
    let mut tm = state.text_matrix;
    let mut glyphs = |bytes: &[u8], x: &mut f64, tm: &mut Matrix, fold: Option<f64>| -> RunGlyphs {
        font.codes_into(bytes, codes);
        let n = codes.len().max(1);
        let mut cells = Vec::with_capacity(n);
        let mut device = Vec::with_capacity(n);
        let mut span = Vec::with_capacity(n);
        let start = *tm;
        let (mut widths, mut t, mut count, mut spaces) = (0., 0., 0., 0.);
        let mut wide_spaces = 0.;
        let bm2 = start[2] * bottom;
        let bm3 = start[3] * bottom;
        let tm2 = start[2] * top;
        let tm3 = start[3] * top;
        if codes.is_empty() && !bytes.is_empty() && (font.two_byte || font.custom_cmap.is_some()) {
            let w = -state.char_space * scale;
            cells.push([*x, bottom, *x + w, top]);
            let corners = [
                point(start, 0., bottom),
                point(start, w, bottom),
                point(start, w, top),
                point(start, 0., top),
            ]
            .map(|p| point(state.ctm, p[0], p[1]));
            device.push(bbox(&corners).unwrap());
            span.push([0., w]);
        }
        for &(code, length) in codes.iter() {
            let w_units = font.width(code, length);
            let w_em = w_units / 1000.;
            let w_scaled = w_em * size;
            let advance = w_scaled * scale;
            cells.push([*x, bottom, *x + advance, top]);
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
            let corners = [p0, p1, p2, p3].map(|p| point(state.ctm, p[0], p[1]));
            device.push(bbox(&corners).unwrap());
            span.push([t, t + advance + wide_spaces * state.word_space * scale]);
            if font.custom_cmap.is_some() {
                wide_spaces += (font.cid(code, length) == 32) as u8 as f64
                    - (length == 1 && code == 32) as u8 as f64;
            } else if length != 1 && code == 32 {
                wide_spaces += 1.;
            }
            // Word spacing applies to the single-byte code 32 (ISO 32000-1, 9.3.3).
            let word = if length == 1 && code == 32 {
                state.word_space
            } else {
                0.
            };
            *x += advance + (state.char_space + word) * scale;
            t += (w_scaled + state.char_space + word) * scale;
            widths += w_em;
            count += 1.;
            if length == 1 && code == 32 {
                spaces += 1.;
            }
        }
        // Advance text matrix in one translation, scaling by `tz / 100.0` last to preserve precision.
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
        (cells, device, (start, span))
    };
    match show {
        Object::String(bytes, _) => {
            let (c, d, g) = glyphs(bytes, &mut x, &mut tm, None);
            runs.push(c);
            devices.push(d);
            spans.push(g);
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
            let after_string =
                |k: usize| k > 0 && matches!(&items[k - 1], Object::String(b, _) if !b.is_empty());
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
                        let (c, d, g) = glyphs(bytes, &mut x, &mut tm, fold);
                        runs.push(c);
                        devices.push(d);
                        spans.push(g);
                    }
                    Object::Integer(_) | Object::Real(_) => {
                        let n = decimal(item.as_float().map_err(error)?);
                        x -= n / 1000. * size * scale;
                        if !after_string(k)
                            && !(k > 0
                                && matches!(&items[k - 1], Object::Integer(_) | Object::Real(_)))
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
    Ok((runs, devices, x, tm, spans))
}
/// `glyph_cells` for a font that writes vertically (ISO 32000-1, 9.7.4.3): each glyph's box
/// lies around its vertical origin (x from -vx to w0 - vx, horizontal scaling applied; y from
/// Descent - vy to Ascent - vy, plus the rise), and the origin moves by ty = w1y Tfs / 1000 +
/// Tc (+ Tw for the single-byte code 32); a TJ number moves it by -n Tfs / 1000. The cells and
/// spans are in a line frame running down the column (u, v) = (-y, x): each run's start
/// matrix is followed by that turn, so a run's box and its glyph boxes map as for horizontal
/// text; its cells span the run's widest glyph across the column.
fn vertical_glyph_cells(
    font: &FontWidths,
    writing: &VerticalMetrics,
    show: &Object,
    state: &State,
) -> GlyphCellsResult {
    const LINE: Matrix = [0., -1., 1., 0., 0., 0.];
    let (s, scale) = (state.font_size / 1000., state.horizontal_scale);
    let mut u = 0.;
    let mut tm = state.text_matrix;
    let (mut runs, mut devices, mut spans) = (Vec::new(), Vec::new(), Vec::new());
    let string = |bytes: &[u8], u: &mut f64, tm: &mut Matrix| {
        let start = *tm;
        let (mut cells, mut device, mut span) = (Vec::new(), Vec::new(), Vec::new());
        let (mut lo, mut hi) = (f64::INFINITY, f64::NEG_INFINITY);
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
                (font.descent - vy) * s + state.rise,
                (font.ascent - vy) * s + state.rise,
            );
            cells.push([*u - y1, x0, *u - y0, x1]);
            span.push([t - y1, t - y0]);
            let corners = [
                point(start, x0, y0 - t),
                point(start, x1, y0 - t),
                point(start, x1, y1 - t),
                point(start, x0, y1 - t),
            ]
            .map(|p| point(state.ctm, p[0], p[1]));
            device.push(bbox(&corners).unwrap());
            lo = f64::min(lo, x0);
            hi = f64::max(hi, x1);
            let word = if length == 1 && code == 32 {
                state.word_space
            } else {
                0.
            };
            let ty = w1 * s + state.char_space + word;
            t -= ty;
            *u -= ty;
        }
        for c in &mut cells {
            c[1] = lo;
            c[3] = hi;
        }
        *tm = [
            start[0],
            start[1],
            start[2],
            start[3],
            -t * start[2] + start[4],
            -t * start[3] + start[5],
        ];
        (cells, device, (multiply(start, LINE), span))
    };
    let number = |n: f64, u: &mut f64, tm: &mut Matrix| {
        let ty = -n / 1000. * state.font_size;
        *u -= ty;
        *tm = [
            tm[0],
            tm[1],
            tm[2],
            tm[3],
            ty * tm[2] + tm[4],
            ty * tm[3] + tm[5],
        ];
    };
    match show {
        Object::String(bytes, _) => {
            let (c, d, g) = string(bytes, &mut u, &mut tm);
            runs.push(c);
            devices.push(d);
            spans.push(g);
        }
        Object::Array(items) => {
            for item in items {
                match item {
                    Object::String(bytes, _) => {
                        let (c, d, g) = string(bytes, &mut u, &mut tm);
                        runs.push(c);
                        devices.push(d);
                        spans.push(g);
                    }
                    Object::Integer(_) | Object::Real(_) => {
                        number(decimal(item.as_float().map_err(error)?), &mut u, &mut tm)
                    }
                    _ => {}
                }
            }
        }
        _ => return Err(error("invalid text show string")),
    }
    Ok((runs, devices, u, tm, spans))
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
    fn type_name(self, hooks: &dyn ScanHooks) -> &'static str {
        let kind = match self {
            Operand::Number => Some((OperandKind::Number, "number")),
            Operand::Integer => Some((OperandKind::Integer, "integer")),
            Operand::Name => Some((OperandKind::Name, "name")),
            Operand::Str => Some((OperandKind::String, "string")),
            Operand::Array => Some((OperandKind::Array, "array")),
            Operand::Any => None,
        };
        match kind {
            Some((k, default)) => hooks.operand_type_name(k).unwrap_or(default),
            None => "",
        }
    }
}

/// Validates operator operand count and types per ISO 32000-1 Annex A.
fn operand_violation(operator: &str, operands: &[Object], hooks: &dyn ScanHooks) -> Option<String> {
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
                kinds[i].type_name(hooks)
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
fn inherited(doc: &Document, page: ObjectId) -> Result<Dictionary, String> {
    let mut output = Dictionary::new();
    let mut current = page;
    let mut seen = HashSet::new();
    loop {
        if seen.len() >= MAX_PAGE_TREE_DEPTH || !seen.insert(current) {
            return Err(error("cyclic or deep page tree"));
        }
        let node = doc.get_dictionary(current).map_err(error)?;
        for key in [b"Resources".as_slice(), b"MediaBox", b"CropBox", b"Rotate"] {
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
    Ok(output)
}

fn inherited_resources_owner(doc: &Document, page: ObjectId) -> Option<ResourceOwner> {
    let mut current = page;
    let mut seen = HashSet::new();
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

/// Isolate a page without applying a category filter or changing its content.
pub fn page_pdf(source: &Document, pages: &[ObjectId], page_index: u32) -> Result<Vec<u8>, String> {
    let page = *pages
        .get(page_index as usize)
        .ok_or("MASK_PAGE_INVALID: page index out of range")?;
    let attrs = inherited(source, page)?;
    let mut doc = source.clone();
    let parent = doc.add_object(
        dictionary! { "Type" => "Pages", "Kids" => vec![Object::Reference(page)], "Count" => 1 },
    );
    let node = doc
        .get_object_mut(page)
        .and_then(Object::as_dict_mut)
        .map_err(error)?;
    for (k, v) in attrs.iter() {
        node.set(k.clone(), v.clone());
    }
    node.set("Parent", parent);
    let catalog = doc.catalog_mut().map_err(error)?;
    catalog.set("Pages", parent);
    catalog.remove(b"StructTreeRoot");
    // The source inventory remains authoritative. A rendering-only page must
    // not retain an entire source page tree through logical structure refs.
    doc.prune_objects();
    let mut bytes = Vec::new();
    doc.save_to(&mut bytes).map_err(error)?;
    Ok(bytes)
}

/// Reads a number tree. `nodes` holds the nodes that were read, each with its number of keys, or
/// `None` while its kids are read.
fn tree(
    doc: &Document,
    value: &Object,
    output: &mut HashMap<i64, Object>,
    nodes: &mut HashMap<ObjectId, Option<usize>>,
    depth: usize,
) -> Result<(), String> {
    if depth >= MAX_DEPTH {
        return Err(error("deep ParentTree"));
    }
    let id = value.as_reference().ok();
    if let Some(id) = id {
        match nodes.insert(id, None) {
            None => {}
            Some(None) => return Err(error("cyclic ParentTree")),
            Some(Some(0)) => {
                nodes.insert(id, Some(0));
                return Ok(());
            }
            Some(Some(_)) => return Err(error("duplicate ParentTree key")),
        }
    }
    let keys_before = output.len();
    let node = dict(doc, value)?;
    if let Ok(nums) = node.get(b"Nums") {
        let nums = resolve(doc, nums)?.as_array().map_err(error)?;
        if nums.len() % 2 != 0 {
            return Err(error("odd ParentTree Nums"));
        }
        for pair in nums.as_chunks::<2>().0 {
            if output.len() >= MAX_ITEMS {
                return Err(error("ParentTree item limit"));
            }
            let key = resolve(doc, &pair[0])?.as_i64().map_err(error)?;
            if output.insert(key, pair[1].clone()).is_some() {
                return Err(error("duplicate ParentTree key"));
            }
        }
    }
    if let Ok(kids) = node.get(b"Kids") {
        for kid in resolve(doc, kids)?.as_array().map_err(error)? {
            tree(doc, kid, output, nodes, depth + 1)?;
        }
    }
    if let Some(id) = id {
        nodes.insert(id, Some(output.len() - keys_before));
    }
    Ok(())
}

/// Every /Nums pair of a number tree (any depth) with an integer key, the first for each key.
fn lenient_tree(
    doc: &Document,
    value: &Object,
    output: &mut HashMap<i64, Object>,
    visited: &mut HashSet<usize>,
    depth: usize,
) {
    if depth > 32 || output.len() >= MAX_ITEMS {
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
            lenient_tree(doc, kid, output, visited, depth + 1);
        }
    }
}

struct Structure<'a> {
    doc: &'a Document,
    role_map: HashMap<String, String>,
    nodes: Vec<Value>,
    references: Vec<Value>,
    active: HashSet<ObjectId>,
    visited: HashSet<ObjectId>,
}
impl Structure<'_> {
    fn role_chain(&self, role: &str) -> Result<Vec<String>, String> {
        let mut chain = vec![role.to_owned()];
        while let Some(next) = self.role_map.get(chain.last().unwrap()) {
            if chain.len() >= MAX_DEPTH || chain.contains(next) {
                return Err(error("cyclic or deep RoleMap"));
            }
            chain.push(next.clone());
        }
        Ok(chain)
    }
    fn kids(
        &mut self,
        value: &Object,
        owner: Option<&str>,
        page: Option<String>,
        path: &str,
        depth: usize,
    ) -> Result<(), String> {
        if depth >= MAX_DEPTH || self.nodes.len() + self.references.len() >= MAX_ITEMS {
            return Err(error("structure traversal limit"));
        }
        if let Object::Array(items) = resolve(self.doc, value)? {
            let items = items.clone();
            for (i, item) in items.iter().enumerate() {
                self.kids(item, owner, page.clone(), &format!("{path}/{i}"), depth + 1)?;
            }
            return Ok(());
        }
        let id = value.as_reference().ok();
        if let Some(id) = id {
            if self.active.contains(&id) {
                return Err(error("cyclic logical structure"));
            }
        }
        match resolve(self.doc,value)? {
            Object::Integer(mcid) => self.references.push(json!({"kind":"mcid","ownerId":owner,"pageObjectId":page,"streamObjectId":null,"mcid":mcid})),
            Object::Dictionary(node) => {
                let node = node.clone();
                let local_page = node.get_opt(b"Pg").and_then(object_id).or(page);
                match name(&node,b"Type").as_deref() {
                    Some("MCR") => {
                        let mcid = node.get_opt(b"MCID").and_then(|o| o.as_i64().ok());
                        self.references.push(json!({"kind":"mcid","ownerId":owner,"pageObjectId":local_page,"streamObjectId":node.get_opt(b"Stm").and_then(object_id),"mcid":mcid}));
                    },
                    Some("OBJR") => self.references.push(json!({"kind":"object","ownerId":owner,"pageObjectId":local_page,"objectId":node.get_opt(b"Obj").and_then(object_id)})),
                    _ => {
                        let Some(role) = name(&node,b"S") else { return Err(error("structure child lacks role or reference type")); };
                        if let Some(id) = id { if !self.visited.insert(id) { return Err(error("structure element has multiple parents")); } self.active.insert(id); }
                        let node_id = object_id(value).unwrap_or_else(|| format!("direct:{path}"));
                        let chain = self.role_chain(&role)?;
                        self.nodes.push(json!({"id":node_id,"parentId":owner,"role":role,"mappedRole":chain.last(),"roleMappingChain":chain,"pageObjectId":local_page,"title":text_string(self.doc,&node,b"T"),"language":text_string(self.doc,&node,b"Lang"),"actualText":text_string(self.doc,&node,b"ActualText"),"alternateText":text_string(self.doc,&node,b"Alt"),"expansionText":text_string(self.doc,&node,b"E")}));
                        if let Ok(k) = node.get(b"K") { self.kids(k,Some(&node_id),local_page,&format!("{path}/K"),depth+1)?; }
                        if let Some(id) = id { self.active.remove(&id); }
                    }
                }
            },
            Object::Null => (),
            _ => return Err(error("unsupported logical structure child")),
        }
        Ok(())
    }
}

/// Writes the bytes `leafcode::encode` writes for `object_json(value)`, without making the
/// `Value` (a text operator's operands or an inline image dictionary).
fn encode_object(value: &Object, out: &mut Vec<u8>) {
    encode_object_inline(value, false, out);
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

fn encode_object_inline(value: &Object, expand_names: bool, out: &mut Vec<u8>) {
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
                encode_object_inline(item, expand_names, out);
            }
        }
        Object::Dictionary(d) => {
            let mut entries: Vec<(std::borrow::Cow<'_, str>, &Object)> = d
                .iter()
                .map(|(k, v)| (String::from_utf8_lossy(k), v))
                .collect();
            entries.sort_by(|a, b| a.0.as_ref().cmp(b.0.as_ref()));
            out.push(9);
            length(entries.len(), out);
            for (k, v) in entries {
                length(k.len(), out);
                out.extend_from_slice(k.as_bytes());
                encode_object_inline(v, false, out);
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
#[cfg(test)]
fn encode_inline_image_fast(
    img: &lopdf::content::InlineImageFast<'_>,
    resources: &Dictionary,
    doc: &Document,
    data: &[u8],
    compact_data: bool,
    out: &mut Vec<u8>,
) {
    encode_inline_image_fast_cached(img, resources, doc, data, compact_data, None, out);
}

fn encode_inline_image_fast_cached(
    img: &lopdf::content::InlineImageFast<'_>,
    resources: &Dictionary,
    doc: &Document,
    data: &[u8],
    compact_data: bool,
    dict_cache: Option<&mut (Vec<u8>, Vec<u8>)>,
    out: &mut Vec<u8>,
) {
    use crate::leafcode::{length, signed, string};
    use lopdf::content::{InlineAtom, InlineValue};
    const DIGITS: &[u8; 16] = b"0123456789abcdef";
    const HEX_PAIRS: [[u8; 2]; 256] = {
        let mut table = [[0u8; 2]; 256];
        let mut i = 0usize;
        while i < 256 {
            table[i] = [DIGITS[i >> 4], DIGITS[i & 15]];
            i += 1;
        }
        table
    };

    out.push(9);
    length(2, out);
    length(4, out);
    out.extend_from_slice(b"data");
    if compact_data {
        crate::leafcode::hex_bytes(data, out);
    } else {
        out.push(7);
        length(2 * data.len(), out);
        out.reserve(2 * data.len());
        for &b in data {
            out.extend_from_slice(&HEX_PAIRS[b as usize]);
        }
    }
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
        slice.sort_unstable_by(|a, b| a.0.cmp(b.0));
    } else {
        slice.sort_by(|a, b| String::from_utf8_lossy(a.0).cmp(&String::from_utf8_lossy(b.0)));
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
            FastVal::Resolved(obj) => encode_object_inline(obj, expand, out),
            FastVal::Inline(InlineValue::Atom(atom)) => encode_atom(*atom, expand, out),
            FastVal::Inline(InlineValue::SubDict(len)) => {
                let mut sub_buf = img.sub_entries;
                let sub = &mut sub_buf[..*len as usize];
                let sub_ascii = sub.iter().all(|(sk, _)| sk.is_ascii());
                if sub_ascii {
                    sub.sort_unstable_by(|a, b| a.0.cmp(b.0));
                } else {
                    sub.sort_by(|a, b| {
                        String::from_utf8_lossy(a.0).cmp(&String::from_utf8_lossy(b.0))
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

/// Encodes `{"data": hex(data), "dict": object_json(inline_image_dict(dict))}` directly
/// into `leafcode` bytes without allocating any `Dictionary`, `Value`, or hex `String`.
fn encode_inline_image(
    dict_in: &Dictionary,
    resources: &Dictionary,
    doc: &Document,
    data: &[u8],
    compact_data: bool,
    out: &mut Vec<u8>,
) {
    use crate::leafcode::length;
    const DIGITS: &[u8; 16] = b"0123456789abcdef";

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
        slice.sort_unstable_by(|a, b| a.0.cmp(b.0));
    } else {
        slice.sort_by(|a, b| String::from_utf8_lossy(a.0).cmp(&String::from_utf8_lossy(b.0)));
    }

    // Outer object: keys "data", "dict" in sorted BTreeMap order.
    out.push(9);
    length(2, out);
    // "data": lowercase hex string written directly into `out` via a 2-byte LUT.
    const HEX_PAIRS: [[u8; 2]; 256] = {
        let mut table = [[0u8; 2]; 256];
        let mut i = 0usize;
        while i < 256 {
            table[i] = [DIGITS[i >> 4], DIGITS[i & 15]];
            i += 1;
        }
        table
    };
    length(4, out);
    out.extend_from_slice(b"data");
    if compact_data {
        crate::leafcode::hex_bytes(data, out);
    } else {
        out.push(7);
        length(2 * data.len(), out);
        out.reserve(2 * data.len());
        for &b in data {
            out.extend_from_slice(&HEX_PAIRS[b as usize]);
        }
    }
    // "dict": expanded inline-image dictionary.
    length(4, out);
    out.extend_from_slice(b"dict");
    out.push(9);
    length(slice.len(), out);
    if all_ascii {
        for &(k, v, expand) in slice.iter() {
            length(k.len(), out);
            out.extend_from_slice(k);
            encode_object_inline(v, expand, out);
        }
    } else {
        for &(k, v, expand) in slice.iter() {
            let ks = String::from_utf8_lossy(k);
            length(ks.len(), out);
            out.extend_from_slice(ks.as_bytes());
            encode_object_inline(v, expand, out);
        }
    }
}
/// `encode_object` of an array of these objects.
fn encode_objects(values: &[Object], out: &mut Vec<u8>) {
    out.push(8);
    crate::leafcode::length(values.len(), out);
    for value in values {
        encode_object(value, out);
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
/// Expands abbreviated inline-image dictionary keys and colour-space/filter names per ISO 32000-1, Table 93-94.
pub fn inline_image_dict(dict: &Dictionary) -> Dictionary {
    let key = |k: &[u8]| -> Vec<u8> {
        match k {
            b"BPC" => b"BitsPerComponent".to_vec(),
            b"CS" => b"ColorSpace".to_vec(),
            b"D" => b"Decode".to_vec(),
            b"DP" => b"DecodeParms".to_vec(),
            b"F" => b"Filter".to_vec(),
            b"H" => b"Height".to_vec(),
            b"IM" => b"ImageMask".to_vec(),
            b"I" => b"Interpolate".to_vec(),
            b"W" => b"Width".to_vec(),
            k => k.to_vec(),
        }
    };
    let name = |n: &[u8]| -> Vec<u8> {
        match n {
            b"CMYK" => b"DeviceCMYK".to_vec(),
            b"G" => b"DeviceGray".to_vec(),
            b"RGB" => b"DeviceRGB".to_vec(),
            b"I" => b"Indexed".to_vec(),
            b"AHx" => b"ASCIIHexDecode".to_vec(),
            b"A85" => b"ASCII85Decode".to_vec(),
            b"CCF" => b"CCITTFaxDecode".to_vec(),
            b"DCT" => b"DCTDecode".to_vec(),
            b"Fl" => b"FlateDecode".to_vec(),
            b"LZW" => b"LZWDecode".to_vec(),
            b"RL" => b"RunLengthDecode".to_vec(),
            n => n.to_vec(),
        }
    };
    let mut out = Dictionary::new();
    for (k, v) in dict.iter() {
        let v = match v {
            Object::Name(n) => Object::Name(name(n)),
            Object::Array(a) => Object::Array(
                a.iter()
                    .map(|o| match o {
                        Object::Name(n) => Object::Name(name(n)),
                        o => o.clone(),
                    })
                    .collect(),
            ),
            v => v.clone(),
        };
        let full = key(k);
        if full != *k || !out.has(&full) {
            out.set(full, v);
        }
    }
    out
}

/// Bytes as lower-case hexadecimal.
#[cfg(test)]
fn hex(bytes: &[u8]) -> String {
    const DIGITS: &[u8; 16] = b"0123456789abcdef";
    let mut out = String::with_capacity(2 * bytes.len());
    for b in bytes {
        out.push(DIGITS[(b >> 4) as usize] as char);
        out.push(DIGITS[(b & 15) as usize] as char);
    }
    out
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
fn invert(m: Matrix) -> Option<Matrix> {
    let det = m[0] * m[3] - m[1] * m[2];
    if det.abs() < 1e-12 {
        return None;
    }
    let (a, b, c, d) = (m[3] / det, -m[1] / det, -m[2] / det, m[0] / det);
    Some([a, b, c, d, -(a * m[4] + c * m[5]), -(b * m[4] + d * m[5])])
}
/// Returns whether an axis-aligned clip rectangle spans at least 1.5 units on both axes
/// on a 1/64-unit quantized grid.
pub fn clip_rect_rounds_out(r: [f64; 4]) -> bool {
    let grid = |v: f64| ((v as f32) * 64. + 0.5) as i64;
    let (w, h) = (
        (grid(r[2]) - grid(r[0])).abs(),
        (grid(r[3]) - grid(r[1])).abs(),
    );
    w >= 96 && h >= 96
}

/// A fresh clip identity (unique in the process; 0 is a content stream's initial clip).
fn next_clip_id() -> u64 {
    static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);
    NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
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
/// Axis extrema of a cubic Bezier curve (`B'(t) = 0`, quadratic formula in user space).
/// Returns `(points, len)` on the stack (at most 4 points).
fn cubic_extrema(p0: [f64; 2], p1: [f64; 2], p2: [f64; 2], p3: [f64; 2]) -> ([[f64; 2]; 4], usize) {
    let at = |t: f64| {
        let u = 1.0 - t;
        let (u2, t2) = (u * u, t * t);
        let (u3, t3) = (u2 * u, t2 * t);
        [0, 1].map(|k| u3 * p0[k] + 3.0 * t * u2 * p1[k] + 3.0 * t2 * u * p2[k] + t3 * p3[k])
    };
    let mut out = [[0.0; 2]; 4];
    let mut len = 0usize;
    for k in 0..2 {
        let (a0, a1, a2, a3) = (p0[k], p1[k], p2[k], p3[k]);
        let d = (0.0 - a0) * (a2 - a3) + a1 * a1 - a1 * (a2 + a3) + a2 * a2;
        if d < 0.0 {
            continue;
        }
        let a = a0 - 3.0 * a1 + 3.0 * a2 - a3;
        if a == 0.0 {
            continue;
        }
        let s = d.sqrt();
        for t in [
            (s + a0 - 2.0 * a1 + a2) / a,
            (0.0 - s + a0 - 2.0 * a1 + a2) / a,
        ] {
            if (0.0..=1.0).contains(&t) {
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

#[derive(Default)]
struct Group {
    fragments: Vec<usize>,
    bounds: Option<[f64; 4]>,
    complete: bool,
}
impl Group {
    fn add(&mut self, leaf: &Value) {
        let Some(index) = leaf["index"].as_u64().map(|n| n as usize) else {
            return;
        };
        if self.fragments.contains(&index) {
            return;
        }
        if self.fragments.is_empty() {
            self.complete = true;
        }
        self.fragments.push(index);
        let bounds = leaf["bounds"].as_array().and_then(|a| {
            if a.len() != 4 {
                return None;
            }
            Some([
                a[0].as_f64()?,
                a[1].as_f64()?,
                a[2].as_f64()?,
                a[3].as_f64()?,
            ])
        });
        if let Some(b) = bounds {
            self.bounds = Some(match self.bounds {
                Some(a) => [
                    a[0].min(b[0]),
                    a[1].min(b[1]),
                    a[2].max(b[2]),
                    a[3].max(b[3]),
                ],
                None => b,
            });
        }
        self.complete &= bounds.is_some()
            && leaf["clippingPresent"] != true
            && leaf["stroked"] != true
            && leaf["geometryKind"] != "path-curve-extrema";
    }
    fn value(&self) -> Value {
        json!({"fragmentIndices":self.fragments,"bounds":self.bounds,"boundsComplete":self.complete})
    }
}

fn groups(leaves: &[Value], nodes: &[Value]) -> (Vec<Value>, Vec<Value>) {
    let parents = nodes
        .iter()
        .filter_map(|n| {
            Some((
                n["id"].as_str()?.to_owned(),
                n["parentId"].as_str().map(str::to_owned),
            ))
        })
        .collect::<HashMap<_, _>>();
    let mut mcids: HashMap<String, (Value, Group)> = HashMap::new();
    let mut elements: HashMap<String, Group> = HashMap::new();
    for leaf in leaves {
        // A Form's declared bounding rectangle is not its descendants' ink.
        if leaf["kind"] == "form" {
            continue;
        }
        if let Some(marks) = leaf["markedContent"].as_array() {
            for mark in marks {
                if !mark["mcid"].is_null() {
                    let key = format!(
                        "{}:{}:{}",
                        mark["streamObjectId"], mark["mcid"], mark["ownerId"]
                    );
                    mcids
                        .entry(key)
                        .or_insert_with(|| (mark.clone(), Group::default()))
                        .1
                        .add(leaf);
                }
                let mut owner = mark["ownerId"].as_str().map(str::to_owned);
                let mut seen = HashSet::new();
                while let Some(id) = owner {
                    if !seen.insert(id.clone()) {
                        break;
                    }
                    elements.entry(id.clone()).or_default().add(leaf);
                    owner = parents.get(&id).cloned().flatten();
                }
            }
        }
    }
    let mut mcids = mcids.into_iter().collect::<Vec<_>>();
    mcids.sort_by(|a, b| a.0.cmp(&b.0));
    let mcids = mcids
        .into_iter()
        .map(|(_, (mut identity, group))| {
            if let Some(m) = identity.as_object_mut() {
                m.extend(group.value().as_object().unwrap().clone());
            }
            identity
        })
        .collect();
    let mut elements = elements.into_iter().collect::<Vec<_>>();
    elements.sort_by(|a, b| a.0.cmp(&b.0));
    let elements=elements.into_iter().map(|(id,group)|{
        let mut value=group.value();
        let mut refs=Vec::new();let mut keys=HashSet::new();
        for index in &group.fragments {
            if let Some(marks)=leaves[*index]["markedContent"].as_array(){for mark in marks{
                if mark["mcid"].is_null(){continue;}
                let reference=json!({"mcid":mark["mcid"],"streamObjectId":mark["streamObjectId"],"ownerId":mark["ownerId"]});
                if keys.insert(reference.to_string()){refs.push(reference);}
            }}
        }
        value["id"]=json!(id);value["ownerId"]=json!(id);value["mcids"]=json!(refs);value
    }).collect();
    (mcids, elements)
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
            Space::Cmyk | Space::IccCmyk(_) => Self::Inline([0.0, 0.0, 0.0, 1.0], 4),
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
    alt: Option<[f64; 3]>,
    sampled_tint: bool,
    from_cmyk: bool,
    gray: bool,
    short: bool,
}

#[derive(Clone, Copy)]
struct CachedStroke {
    rgb: Option<[f64; 3]>,
    alt: Option<[f64; 3]>,
    gray: bool,
    short: bool,
}

static SPACE_GRAY: Space = Space::Gray;
static SPACE_RGB: Space = Space::Rgb;
static SPACE_CMYK: Space = Space::Cmyk;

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
            Space::Cmyk => Self::Cmyk,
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
}

/// A clip path as JSON. Its size counts for the page as long as something keeps it.
struct ClipShape {
    value: Value,
    _size: ClipSize,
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
    raster_line_cap: i64,
    line_join: i64,
    miter_limit: f64,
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
    clip_shapes: Option<std::rc::Rc<Vec<std::rc::Rc<ClipShape>>>>,
    /// Enclosing transparency groups (11.6.6): the soft masks, product of constant fill
    /// alphas and whether a blend mode was current when each was painted. They apply to
    /// the group's result, while its content starts without them.
    group_masks: Option<std::rc::Rc<Vec<Value>>>,
    group_masks_encoded: Option<std::rc::Rc<[u8]>>,
    group_alpha: f64,
    group_blend: bool,
    /// The current non-Normal blend mode, and those of enclosing transparency groups.
    blend_mode: Option<std::rc::Rc<str>>,
    group_blend_modes: Option<std::rc::Rc<Vec<String>>>,
    /// Enclosing transparency groups, outermost first, as the rasterizer composites them:
    /// id, blend mode, constant alpha, isolation, soft mask and device bounds.
    groups: Option<std::rc::Rc<Vec<Value>>>,
    groups_encoded: Option<std::rc::Rc<[u8]>>,
}

impl Default for RareState {
    fn default() -> Self {
        Self {
            line_cap: 0,
            raster_line_cap: 0,
            line_join: 0,
            miter_limit: 10.,
            dashed: false,
            dash: None,
            dash_phase: 0.,
            fill_pattern: None,
            stroke_pattern: None,
            soft_mask_group: None,
            soft_mask: false,
            blend: false,
            clip_shapes: None,
            group_masks: None,
            group_masks_encoded: None,
            group_alpha: 1.,
            group_blend: false,
            blend_mode: None,
            group_blend_modes: None,
            groups: None,
            groups_encoded: None,
        }
    }
}

/// The colour in RGB, or `None` once the page has used up its work for colours.
fn rgb_within_limit(
    space: &Space,
    components: &[f64],
    hooks: &dyn ScanHooks,
    work: &mut u64,
) -> Option<crate::color::Rgb> {
    *work = work.saturating_add(space.cost());
    if *work > MAX_COLOR_WORK {
        return None;
    }
    to_rgb_with_hooks(space, components, hooks)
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
    /// CTM relative to the current content stream's start (`cm` operators from the identity).
    local_ctm: Matrix,
    clipped: bool,
    line_width: f64,
    raster_line_width: f64,
    fill_space: StateSpace,
    fill: ColorValues,
    fill_cache: std::cell::Cell<Option<CachedFill>>,
    stroke_space: StateSpace,
    stroke: ColorValues,
    stroke_cache: std::cell::Cell<Option<CachedStroke>>,
    fill_alpha: f64,
    stroke_alpha: f64,
    /// The identity of the clip in effect: a new one whenever a clipping path (or a form's
    /// /BBox) is intersected in, the old one again after Q. The rasterizer keeps its clips
    /// as objects and compares them by identity (see the leaves' `clipId`).
    clip_id: u64,
    /// True when a new clip was intersected into an already-empty clip region.
    clip_null: bool,
    /// Opaque colour-space tags passed to `ScanHooks::encode_alpha_byte` for fill/stroke alpha.
    fill_alpha_tag: u8,
    stroke_alpha_tag: u8,
    /// Bounds of the clipping region (intersection of clip path bounds), when clipped.
    clip: Option<[f64; 4]>,
    rare: Option<std::rc::Rc<RareState>>,
}
impl State {
    fn new(hooks: &dyn ScanHooks) -> Self {
        let gray_tag = hooks.color_alpha_tag_device(b"DeviceGray");
        Self {
            fill_alpha_tag: gray_tag,
            stroke_alpha_tag: gray_tag,
            ..Self::default()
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
    fn resolved_fill(&self, doc: &Document, hooks: &dyn ScanHooks, work: &mut u64) -> CachedFill {
        if let Some(cached) = self.fill_cache.get() {
            return cached;
        }
        let sp = self.fill_space.as_space();
        let cached = CachedFill {
            rgb: rgb_within_limit(sp, &self.fill, hooks, work),
            alt: hooks.convert_alt_color(doc, sp, &self.fill),
            sampled_tint: crate::color::is_sampled_tint(sp),
            from_cmyk: is_cmyk_based(sp),
            gray: matches!(sp, Space::Gray),
            short: !matches!(sp, Space::Pattern(_) | Space::Unknown(_))
                && self.fill.len() < sp.components(),
        };
        self.fill_cache.set(Some(cached));
        cached
    }

    #[inline]
    fn resolved_stroke(
        &self,
        doc: &Document,
        hooks: &dyn ScanHooks,
        work: &mut u64,
    ) -> CachedStroke {
        if let Some(cached) = self.stroke_cache.get() {
            return cached;
        }
        let sp = self.stroke_space.as_space();
        let cached = CachedStroke {
            rgb: rgb_within_limit(sp, &self.stroke, hooks, work),
            alt: hooks.convert_alt_color(doc, sp, &self.stroke),
            gray: matches!(sp, Space::Gray),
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
            local_ctm: IDENTITY,
            clipped: false,
            line_width: 1.,
            raster_line_width: 1.,
            fill_space: StateSpace::Gray,
            fill: ColorValues::Inline([0., 0., 0., 0.], 1),
            fill_cache: std::cell::Cell::new(None),
            stroke_space: StateSpace::Gray,
            stroke: ColorValues::Inline([0., 0., 0., 0.], 1),
            stroke_cache: std::cell::Cell::new(None),
            fill_alpha: 1.,
            stroke_alpha: 1.,
            clip_id: 0,
            clip_null: false,
            fill_alpha_tag: 0,
            stroke_alpha_tag: 0,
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
    on: HashSet<ObjectId>,
    off: HashSet<ObjectId>,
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
        let ids = |key: &[u8]| -> HashSet<ObjectId> {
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

fn encode_stroke_curves(segments: &[Vec<Segment>], out: &mut Vec<u8>) {
    let total_segs: usize = segments.iter().map(Vec::len).sum();
    out.reserve(5 + segments.len() * 5 + total_segs * 23);
    out.push(8);
    crate::leafcode::length(segments.len(), out);
    for sub in segments {
        out.push(8);
        crate::leafcode::length(sub.len(), out);
        for &seg in sub {
            match seg {
                Segment::Point(p) => encode_point_2d(p, out),
                Segment::Cubic(c) => {
                    out.push(8);
                    crate::leafcode::length(3, out);
                    encode_point_2d(c[0], out);
                    encode_point_2d(c[1], out);
                    encode_point_2d(c[2], out);
                }
            }
        }
    }
}

fn encode_path_ops(uops: &[PathOp], out: &mut Vec<u8>) {
    out.reserve(5 + uops.len() * 29);
    out.push(8);
    crate::leafcode::length(uops.len(), out);
    for &op in uops {
        match op {
            PathOp::Move(p) | PathOp::Line(p) if p[0].is_finite() && p[1].is_finite() => {
                let mut buf = [0u8; 29];
                buf[0] = 8;
                buf[1..5].copy_from_slice(&3u32.to_le_bytes());
                buf[5] = 7;
                buf[6..10].copy_from_slice(&1u32.to_le_bytes());
                buf[10] = if matches!(op, PathOp::Move(_)) {
                    b'm'
                } else {
                    b'l'
                };
                buf[11] = 6;
                buf[12..20].copy_from_slice(&p[0].to_bits().to_le_bytes());
                buf[20] = 6;
                buf[21..29].copy_from_slice(&p[1].to_bits().to_le_bytes());
                out.extend_from_slice(&buf);
            }
            PathOp::Curve(c) if c.iter().all(|v| v.is_finite()) => {
                let mut buf = [0u8; 65];
                buf[0] = 8;
                buf[1..5].copy_from_slice(&7u32.to_le_bytes());
                buf[5] = 7;
                buf[6..10].copy_from_slice(&1u32.to_le_bytes());
                buf[10] = b'c';
                let mut pos = 11usize;
                for &v in &c {
                    buf[pos] = 6;
                    buf[pos + 1..pos + 9].copy_from_slice(&v.to_bits().to_le_bytes());
                    pos += 9;
                }
                out.extend_from_slice(&buf);
            }
            PathOp::Close => {
                out.extend_from_slice(&[8, 1, 0, 0, 0, 7, 1, 0, 0, 0, b'h']);
            }
            _ => {
                let (name, nums): (&str, &[f64]) = match op {
                    PathOp::Move(ref p) => ("m", p),
                    PathOp::Line(ref p) => ("l", p),
                    PathOp::Curve(ref c) => ("c", c),
                    PathOp::Close => ("h", &[]),
                };
                out.push(8);
                crate::leafcode::length(1 + nums.len(), out);
                crate::leafcode::string(name, out);
                for &n in nums {
                    crate::leafcode::float(n, out);
                }
            }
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

/// Encodes `{"closed": [...], "points": [...]}` in exact BTreeMap sorted key order (`"closed"`, `"points"`),
/// matching `serde_json::json!({"points": &user, "closed": c})` without heap-allocating any `Value`.
fn encode_fill_shape(
    points: &[Vec<[f64; 2]>],
    closed: &[bool],
    force_last_true: bool,
    out: &mut Vec<u8>,
) {
    out.push(9);
    crate::leafcode::length(2, out);
    crate::leafcode::length(6, out);
    out.extend_from_slice(b"closed");
    encode_bools(closed, force_last_true, out);
    crate::leafcode::length(6, out);
    out.extend_from_slice(b"points");
    encode_subpaths(points, out);
}

#[inline]
fn encode_rect_4(r: [f64; 4], out: &mut Vec<u8>) {
    out.push(8);
    crate::leafcode::length(4, out);
    for v in r {
        crate::leafcode::float(v, out);
    }
}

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

fn encode_opt_flips(flips: Option<&[[bool; 2]]>, out: &mut Vec<u8>) {
    let Some(flips) = flips else {
        out.push(0);
        return;
    };
    out.push(8);
    crate::leafcode::length(flips.len(), out);
    for &[fx, fy] in flips {
        out.push(8);
        crate::leafcode::length(2, out);
        out.push(if fx { 2 } else { 1 });
        out.push(if fy { 2 } else { 1 });
    }
}

fn encode_opt_f64_runs(runs: Option<&[Vec<f64>]>, out: &mut Vec<u8>) {
    let Some(runs) = runs else {
        out.push(0);
        return;
    };
    out.push(8);
    crate::leafcode::length(runs.len(), out);
    for run in runs {
        out.push(8);
        crate::leafcode::length(run.len(), out);
        for &v in run {
            crate::leafcode::float(v, out);
        }
    }
}

/// The current marked-content stack in `leafcode`, with its flags. `BMC`, `BDC`, and `EMC` add or
/// drop one mark, whatever the depth.
struct MarksCache {
    encoded: Vec<u8>,
    artifact: bool,
    oc_hidden: bool,
    /// For each mark, what `pop` goes back to: the encoded length and the two flags.
    before: Vec<(usize, bool, bool)>,
}

impl MarksCache {
    fn from_marks(marks: &[Value]) -> Self {
        let mut cache = Self {
            encoded: Vec::with_capacity(64),
            artifact: false,
            oc_hidden: false,
            before: Vec::with_capacity(marks.len() + 4),
        };
        cache.encoded.push(8);
        crate::leafcode::length(0, &mut cache.encoded);
        for mark in marks {
            cache.push(mark);
        }
        cache
    }

    fn is_empty(&self) -> bool {
        self.before.is_empty()
    }

    fn push(&mut self, mark: &Value) {
        self.before
            .push((self.encoded.len(), self.artifact, self.oc_hidden));
        self.artifact |= mark["tag"] == "Artifact";
        self.oc_hidden |= mark["ocHidden"] == true;
        crate::leafcode::encode(mark, &mut self.encoded);
        self.write_count();
    }

    fn pop(&mut self) {
        if let Some((length, artifact, oc_hidden)) = self.before.pop() {
            self.encoded.truncate(length);
            (self.artifact, self.oc_hidden) = (artifact, oc_hidden);
            self.write_count();
        }
    }

    /// Writes the number of marks where `leafcode::length` put it, after the list's tag byte.
    fn write_count(&mut self) {
        let count = (self.before.len() as u32).to_le_bytes();
        self.encoded[1..5].copy_from_slice(&count);
    }
}

/// Flat sidecar buffer holding raw PDF text-show string operands and group indices for
/// validator batch mode, avoiding `leafcode` per-byte encoding and per-leaf heap allocations.
#[derive(Default)]
pub(crate) struct TextOperands {
    bytes: Vec<u8>,
    /// `(byte_start, byte_len, group_index)` for each string operand of a text operator.
    entries: Vec<(u32, u32, u32)>,
    /// `(leaf_batch_index, entry_start, entry_end)` in ascending leaf index order.
    leaves: Vec<(u32, u32, u32)>,
}

impl TextOperands {
    fn push_show(&mut self, leaf_index: usize, show: &Object) {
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
        self.leaves
            .push((leaf_index as u32, entry_start, entry_end));
    }

    #[cfg(not(target_arch = "wasm32"))]
    #[inline]
    pub(crate) fn cursor_at(&self, start_leaf: usize) -> usize {
        self.leaves
            .partition_point(|&(idx, _, _)| (idx as usize) < start_leaf)
    }

    #[inline]
    pub(crate) fn next_for_leaf(
        &self,
        leaf_index: usize,
        cursor: &mut usize,
    ) -> Option<(usize, usize)> {
        while *cursor < self.leaves.len() && (self.leaves[*cursor].0 as usize) < leaf_index {
            *cursor += 1;
        }
        if *cursor < self.leaves.len() && self.leaves[*cursor].0 as usize == leaf_index {
            let (_, s, e) = self.leaves[*cursor];
            *cursor += 1;
            Some((s as usize, e as usize))
        } else {
            None
        }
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

/// A path operator in user space as the rasterizer builds the path (`rasterPath`): m, l
/// and c (v and y written out) with their numbers, and h; as JSON `["c", x1, y1, ...]`.
#[derive(Clone, Copy)]
enum PathOp {
    Move([f64; 2]),
    Line([f64; 2]),
    Curve([f64; 6]),
    Close,
}
impl serde::Serialize for PathOp {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        use serde::ser::SerializeSeq;
        let (name, numbers): (&str, &[f64]) = match self {
            PathOp::Move(p) => ("m", p),
            PathOp::Line(p) => ("l", p),
            PathOp::Curve(c) => ("c", c),
            PathOp::Close => ("h", &[]),
        };
        let mut seq = serializer.serialize_seq(Some(1 + numbers.len()))?;
        seq.serialize_element(name)?;
        for n in numbers {
            seq.serialize_element(n)?;
        }
        seq.end()
    }
}
/// A device-space subpath's start point or segment with its curve kept (`strokeCurves`): a
/// point (`[x, y]`), or a cubic's two control points and end (`[[x, y] x 3]`).
#[derive(Clone, Copy)]
enum Segment {
    Point([f64; 2]),
    Cubic([[f64; 2]; 3]),
}
impl serde::Serialize for Segment {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        match self {
            Segment::Point(p) => p.serialize(serializer),
            Segment::Cubic(c) => c.serialize(serializer),
        }
    }
}

/// The lists of a path's subpaths kept when it is painted, for the subpaths of the paths
/// after it: not three lists of a few points made per subpath (a map has millions).
#[derive(Default)]
struct Subpaths {
    points: Vec<Vec<[f64; 2]>>,
    segments: Vec<Vec<Segment>>,
}

impl Subpaths {
    /// Lists kept, of each kind, and the most room a kept list may have.
    const KEPT: usize = 64;
    const ROOM: usize = 256;

    /// A subpath's list of points, starting with `first`.
    fn points(&mut self, first: [f64; 2]) -> Vec<[f64; 2]> {
        match self.points.pop() {
            Some(mut list) => {
                list.push(first);
                list
            }
            None => vec![first],
        }
    }

    /// A subpath's list of segments, starting with `first`.
    fn segments(&mut self, first: Segment) -> Vec<Segment> {
        match self.segments.pop() {
            Some(mut list) => {
                list.push(first);
                list
            }
            None => vec![first],
        }
    }

    /// Takes back a painted path's lists, emptied (those with much room are dropped).
    fn keep(
        &mut self,
        shape: &mut Vec<Vec<[f64; 2]>>,
        user: &mut Vec<Vec<[f64; 2]>>,
        segments: &mut Vec<Vec<Segment>>,
    ) {
        for mut list in shape.drain(..).chain(user.drain(..)) {
            if self.points.len() < Self::KEPT && list.capacity() <= Self::ROOM {
                list.clear();
                self.points.push(list);
            }
        }
        for mut list in segments.drain(..) {
            if self.segments.len() < Self::KEPT && list.capacity() <= Self::ROOM {
                list.clear();
                self.segments.push(list);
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

type FontCacheEntry = (Option<std::sync::Arc<FontWidths>>, std::rc::Rc<FontFields>);
type DocumentFontsCache = HashMap<(ObjectId, u8), Option<std::sync::Arc<FontWidths>>>;
type ColorSpaceCacheEntry = (StateSpace, ColorValues, u8);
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
    transfer: bool,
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
    line_join: Option<i64>,
    miter_limit: Option<f64>,
    dash: Option<CachedDash>,
    smask: CachedSMask,
    blend: Option<(bool, Option<std::rc::Rc<str>>)>,
}

#[derive(Clone)]
enum ExtGStateCacheEntry {
    Missing,
    StreamErr,
    FunctionErr(&'static str),
    Dict(std::rc::Rc<ParsedExtGState>),
}

struct Walker<'a> {
    oc: &'a OcConfig,
    doc: &'a Document,
    parents: &'a HashMap<i64, Object>,
    hooks: &'a dyn ScanHooks,
    leaves: RecordBatch,
    /// Deduplicated table of non-rectangular clip shapes referenced by `clipShapeIds` on leaves.
    clip_table: Vec<std::rc::Rc<ClipShape>>,
    /// Estimated size of the clip paths that are kept.
    clip_bytes: std::rc::Rc<std::cell::Cell<u64>>,
    /// How often objects refer to clip paths: an object to every one that applies to it.
    clip_uses: usize,
    clip_ids: HashMap<usize, usize>,
    /// Enclosing stream depth where an extension hook stopped painting subsequent operations.
    stream_unpainted: usize,
    /// Enclosing Form/Image XObject depth hidden by `/OC` (ISO 32000-1, 8.11.3.3).
    xobject_oc_hidden: usize,
    limitations: HashSet<String>,
    active_forms: HashSet<ObjectId>,
    operations: usize,
    decoded_bytes: usize,
    /// Approximate size of the marks kept, in `sequences` as well.
    mark_bytes: usize,
    /// Bytes of the strings shown, which is about the number of glyphs.
    glyphs: u64,
    /// Strings shown.
    strings: u64,
    /// Points of the path that is being built.
    path_points: u64,
    /// The page's part of what is read at the same time.
    share: Option<&'a PageShare<'a>>,
    /// Work done for colours, up to `MAX_COLOR_WORK`.
    color_work: u64,
    /// Whether optional content is hidden, by the address of the dictionary that has the property
    /// and the property's name in it.
    oc_hidden: HashMap<(usize, Vec<u8>), bool>,
    /// Per font resource (resources pointer, name): cached widths and metadata record fields.
    fonts: HashMap<(usize, String), FontCacheEntry>,
    /// Per indirect font object selected via `ExtGState` `/Font`: cached widths and metadata.
    fonts_by_id: HashMap<ObjectId, FontCacheEntry>,
    /// Last font resource lookup (`(resources_ptr, font_name)` -> entry) for O(1) text show hits.
    last_font: Option<(usize, Option<std::rc::Rc<str>>, FontCacheEntry)>,
    /// Per colour-space resource `(resources_ptr, name)`: cached space, initial color, alpha tag.
    color_spaces: HashMap<(usize, Vec<u8>), ColorSpaceCacheEntry>,
    /// Last colour-space resource lookup for O(1) repeated `cs`/`CS` hits.
    last_cs: Option<(usize, Vec<u8>, ColorSpaceCacheEntry)>,
    /// Per pattern resource `(resources_ptr, name)`: cached `(objectId, matrix, encoded_identity)`.
    patterns: HashMap<(usize, Vec<u8>), PatternCacheEntry>,
    /// Last pattern resource lookup for zero-allocation repeated `scn`/`SCN` hits.
    last_pattern: Option<(usize, Vec<u8>, PatternCacheEntry)>,
    /// Per ExtGState resource `(resources_ptr, name)`: cached graphics state attributes.
    ext_gstates: HashMap<(usize, Vec<u8>), ExtGStateCacheEntry>,
    /// Last ExtGState resource lookup for O(1) repeated `gs` hits.
    last_gs: Option<(usize, Vec<u8>, ExtGStateCacheEntry)>,
    /// True if any emitted leaf had `state.clipped == true`.
    any_clipped: bool,
    /// Pooled subpath vectors reused across path operators.
    subpaths: Subpaths,
    /// Reusable character-code scratch buffer for `glyph_cells`.
    codes_scratch: Vec<(u32, usize)>,
    /// Whether leaves include JSON inventory-only fields (index, operationIndex, glyphOrigins, etc.).
    inventory_fields: bool,
    /// When true, capture raw text-show string operands into `text_operands` instead of
    /// leafcode-encoding `"operands"` onto each text leaf record.
    sidecar_operands: bool,
    /// Flat sidecar buffer of raw text-show operands for validator batch mode.
    text_operands: TextOperands,
    /// Document-level cached readings shared across pages (`DocumentReading`).
    reading: Option<&'a DocumentReading>,
    functions: &'a Functions,
    /// Every marked-content sequence with an MCID, painted or not: `(stream, mcid)`.
    sequences: Vec<Value>,
    /// First operator state or operand violation encountered (ISO 32000-2, Figure 9 / Annex A).
    state_violation: Option<String>,
    /// What the walk left out, see [`Unread`].
    unread: Vec<Unread>,
    /// First ISO 32000-1 content-stream syntax/operator defect per walked stream (`""` = page).
    stream_syntax_defects: HashMap<String, String>,
    /// Validator mode: allow content streams ending with open graphics states or marked-content
    /// sequences to close implicitly at stream end.
    lenient: bool,
    /// Marked-content sequences begun so far (numbers each sequence instance).
    sequence_count: u64,
    /// Colour operators whose operand count does not match their colour space (ISO 32000-1,
    /// 8.6.8): the first ones as messages, and how many there were.
    invalid_colours: Vec<String>,
    invalid_colour_count: usize,
}
impl Walker<'_> {
    /// Cached `font_widths` per document for indirect font objects, partitioned by policy cache namespace.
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
            let widths = font_object_widths(self.doc, font_object, values, self.hooks);
            Ok::<_, String>(widths?.map(Arc::new))
        };
        let Some(reading) = self.reading else {
            return read(&FontValues::default());
        };
        let Object::Reference(id) = font_object else {
            return read(&reading.font_values);
        };
        let key = (*id, self.hooks.walker_policy().cache_namespace);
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
    /// Estimates what the content that was read takes in memory.
    fn kept_bytes(&self) -> u64 {
        self.leaves.len() as u64 * page_budget::RECORD_BYTES
            + self.glyphs * page_budget::GLYPH_BYTES
            + self.strings * page_budget::STRING_BYTES
            + self.mark_bytes as u64
            + self.clip_bytes.get()
            + self.clip_uses as u64 * page_budget::CLIP_USE_BYTES
            + self.path_points * PATH_POINT_BYTES
    }
    /// Waits for other pages if there is no room for what the page takes by now. An error if it
    /// takes too much.
    fn check_size(&self) -> Result<(), String> {
        let kept = self.kept_bytes();
        if kept > page_budget::MAX_PAGE_BYTES {
            return Err(error(PAGE_LIMIT));
        }
        if let Some(share) = self.share {
            // The records are decoded while they are still kept.
            let bytes = kept + (self.decoded_bytes + 2 * self.leaves.byte_len()) as u64;
            if !share.need(bytes) {
                return Err(error(page_budget::DOCUMENT_LIMIT));
            }
        }
        Ok(())
    }
    /// Notes that part of the page was not read. `reported` says whether a syntax defect names
    /// the cause.
    fn leave_out(&mut self, reason: String, reported: bool) {
        let unread = Unread { reason, reported };
        if self.unread.len() < MAX_REASONS && !self.unread.contains(&unread) {
            self.unread.push(unread);
        }
    }
    /// Maximum outline vertices retained on a leaf (subpaths, stroke outlines, clip shapes).
    fn outline_cap(&self) -> usize {
        if self.lenient {
            1 << 20
        } else {
            4096
        }
    }
    fn owner(&self, key: Option<i64>, mcid: i64) -> Result<Option<String>, String> {
        let Some(entry) = key.and_then(|k| self.parents.get(&k)) else {
            return Ok(None);
        };
        let entry = match resolve(self.doc, entry) {
            Err(_) if self.lenient => return Ok(None),
            entry => entry?,
        };
        let Object::Array(items) = entry else {
            return if self.lenient {
                Ok(None)
            } else {
                Err(error("MCID ParentTree entry is not an array"))
            };
        };
        Ok(usize::try_from(mcid)
            .ok()
            .and_then(|i| items.get(i))
            .and_then(object_id))
    }
    /// The clip shapes table (`clipShapeIds` of a leaf index it).
    fn clip_values(&self) -> Vec<Value> {
        self.clip_table.iter().map(|s| s.value.clone()).collect()
    }
    /// Notes a limitation of the inventory (deduplicated).
    #[inline]
    fn limitation(&mut self, note: &'static str) {
        if !self.inventory_fields {
            return;
        }
        if !self.limitations.contains(note) {
            self.limitations.insert(note.to_owned());
        }
    }
    /// Records a painted object (a leaf): common graphics state fields plus per-kind `extra`.
    /// `paint_flags`: bit 0 = fill used, bit 1 = stroke used (ignored when `full_fields` is true).
    #[allow(clippy::too_many_arguments)]
    fn leaf(
        &mut self,
        kind: &str,
        stream: Option<&str>,
        marks: &MarksCache,
        state: &State,
        bounds: Option<[f64; 4]>,
        geometry: &str,
        paint_flags: u8,
        extra: impl FnOnce(&mut RecordWriter<'_>),
    ) {
        let artifact = marks.artifact;
        let in_off_oc = marks.oc_hidden || self.xobject_oc_hidden > 0;
        let oc_hidden =
            (kind != "shading" || self.hooks.walker_policy().hide_shadings_in_off_oc) && in_off_oc;
        if state.clipped {
            self.any_clipped = true;
        }
        let doc = self.doc;
        let hooks = self.hooks;
        let inventory_fields = self.inventory_fields;
        let full_fields = inventory_fields || hooks.retain_path_details();
        let need_fill = full_fields || (paint_flags & 1) != 0;
        let need_stroke = full_fields || (paint_flags & 2) != 0;
        let stream_unpainted = self.stream_unpainted;
        let leaf_index = self.leaves.len() as u64;
        let fill_c = if need_fill {
            Some(state.resolved_fill(doc, hooks, &mut self.color_work))
        } else {
            None
        };
        let stroke_c = if need_stroke {
            Some(state.resolved_stroke(doc, hooks, &mut self.color_work))
        } else {
            None
        };
        let fill_alpha_byte = if need_fill {
            hooks.encode_alpha_byte(state.fill_alpha_tag, state.fill_alpha)
        } else {
            None
        };
        let stroke_alpha_byte = if need_stroke {
            hooks.encode_alpha_byte(state.stroke_alpha_tag, state.stroke_alpha)
        } else {
            None
        };
        let clip_ids = &mut self.clip_ids;
        let clip_table = &mut self.clip_table;
        let clip_uses = &mut self.clip_uses;
        self.leaves.push_with(|r| {
            if full_fields || oc_hidden {
                r.set_bool("ocHidden", oc_hidden);
            }
            if inventory_fields {
                r.set_u64("index", leaf_index);
            }
            r.set_str("kind", kind);
            if inventory_fields || stream.is_some() {
                r.set_opt_str("streamObjectId", stream);
            }
            if inventory_fields || !marks.is_empty() {
                r.set_encoded("markedContent", &marks.encoded);
            }
            r.set_bool("artifact", artifact);
            let path_needs_ctm = stream.is_some()
                || ((paint_flags & 2) != 0 && state.rare.as_deref().is_some_and(|r| r.dashed));
            if full_fields || kind != "path" || path_needs_ctm {
                r.set_f64_slice("ctm", &state.ctm);
            }
            if inventory_fields || bounds.is_some() {
                r.set_opt_f64_slice("bounds", bounds.as_ref().map(|b| b.as_slice()));
            }
            if inventory_fields {
                r.set_str("geometryKind", geometry);
            }
            if full_fields {
                r.set_bool("clippingPresent", state.clipped);
            }
            if let Some(fill_c) = &fill_c {
                if inventory_fields || fill_c.rgb.is_some() {
                    r.set_opt_f64_slice("fillColor", fill_c.rgb.as_ref().map(|c| c.as_slice()));
                }
                if let Some(alt) = &fill_c.alt {
                    r.set_f64_slice("fillColorAlt", alt);
                }
            }
            if let Some(stroke_c) = &stroke_c {
                if let Some(alt) = &stroke_c.alt {
                    r.set_f64_slice("strokeColorAlt", alt);
                }
            }
            if full_fields {
                let fc = fill_c.as_ref().expect("full_fields computes fill");
                let sc = stroke_c.as_ref().expect("full_fields computes stroke");
                r.set_bool("fillSampledTint", fc.sampled_tint);
                r.set_bool("fillFromCmyk", fc.from_cmyk);
                r.set_bool("fillGray", fc.gray);
                r.set_bool("strokeGray", sc.gray);
            }
            if let Some(stroke_c) = &stroke_c {
                if inventory_fields || stroke_c.rgb.is_some() {
                    r.set_opt_f64_slice("strokeColor", stroke_c.rgb.as_ref().map(|c| c.as_slice()));
                }
            }
            if let Some(rare) = state.rare.as_deref() {
                let fill_pat = if need_fill && state.fill_space.is_pattern() {
                    rare.fill_pattern.as_deref()
                } else {
                    None
                };
                if let Some(bytes) = fill_pat {
                    r.set_encoded("fillPattern", bytes);
                } else if inventory_fields {
                    r.set_null("fillPattern");
                }
                let stroke_pat = if need_stroke && state.stroke_space.is_pattern() {
                    rare.stroke_pattern.as_deref()
                } else {
                    None
                };
                if let Some(bytes) = stroke_pat {
                    r.set_encoded("strokePattern", bytes);
                } else if inventory_fields {
                    r.set_null("strokePattern");
                }
                let eff_fill_alpha = state.fill_alpha * rare.group_alpha;
                let eff_stroke_alpha = state.stroke_alpha * rare.group_alpha;
                if full_fields || (need_fill && eff_fill_alpha != 1.0) {
                    r.set_f64("fillAlpha", eff_fill_alpha);
                }
                if full_fields || (need_stroke && eff_stroke_alpha != 1.0) {
                    r.set_f64("strokeAlpha", eff_stroke_alpha);
                }
                let has_group_masks = rare.group_masks.as_deref().is_some_and(|v| !v.is_empty());
                if full_fields {
                    r.set_bool("softMask", rare.soft_mask || has_group_masks);
                }
                if full_fields || rare.soft_mask {
                    r.set_bool("ownSoftMask", rare.soft_mask);
                }
                let smask_grp = if rare.soft_mask {
                    rare.soft_mask_group.as_deref()
                } else {
                    None
                };
                if inventory_fields || smask_grp.is_some() {
                    r.set_option("softMaskGroup", smask_grp);
                }
                if let Some(enc) = rare.group_masks_encoded.as_deref() {
                    r.set_encoded("groupMasks", enc);
                } else if inventory_fields {
                    r.set_values("groupMasks", &[]);
                }
                if full_fields {
                    r.set_bool("blendMode", rare.blend || rare.group_blend);
                }
                if inventory_fields || rare.blend_mode.is_some() {
                    r.set_opt_str("blendModeName", rare.blend_mode.as_deref());
                }
                if inventory_fields {
                    r.set(
                        "groupBlendModes",
                        rare.group_blend_modes
                            .as_deref()
                            .map_or(&[][..], Vec::as_slice),
                    );
                }
                if let Some(enc) = rare.groups_encoded.as_deref() {
                    r.set_encoded("groups", enc);
                } else if inventory_fields {
                    r.set_values("groups", &[]);
                }
            } else {
                if inventory_fields {
                    r.set_null("fillPattern");
                    r.set_null("strokePattern");
                }
                if full_fields || (need_fill && state.fill_alpha != 1.0) {
                    r.set_f64("fillAlpha", state.fill_alpha);
                }
                if full_fields || (need_stroke && state.stroke_alpha != 1.0) {
                    r.set_f64("strokeAlpha", state.stroke_alpha);
                }
                if full_fields {
                    r.set_bool("softMask", false);
                    r.set_bool("ownSoftMask", false);
                }
                if inventory_fields {
                    r.set_option("softMaskGroup", None);
                    r.set_values("groupMasks", &[]);
                }
                if full_fields {
                    r.set_bool("blendMode", false);
                }
                if inventory_fields {
                    r.set_opt_str("blendModeName", None);
                    r.set("groupBlendModes", &[] as &[String]);
                    r.set_values("groups", &[]);
                }
            }
            if full_fields {
                r.set_u64("clipId", state.clip_id);
            }
            if full_fields || state.clip_null {
                r.set_bool("clipNull", state.clip_null);
            }
            if full_fields || (need_fill && state.fill_alpha != 1.0) {
                r.set_f64("ownFillAlpha", state.fill_alpha);
            }
            if full_fields || (need_stroke && state.stroke_alpha != 1.0) {
                r.set_f64("ownStrokeAlpha", state.stroke_alpha);
            }
            if let Some(byte) = fill_alpha_byte {
                r.set_u64("fillAlphaByte", byte as u64);
            }
            if let Some(byte) = stroke_alpha_byte {
                r.set_u64("strokeAlphaByte", byte as u64);
            }
            if inventory_fields || state.clip.is_some() {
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
            if kind != "text" {
                if let Some(cs) = state
                    .rare
                    .as_deref()
                    .and_then(|r| r.clip_shapes.as_deref())
                    .filter(|v| !v.is_empty())
                {
                    *clip_uses += cs.len();
                    r.set_written("clipShapeIds", |out| {
                        out.push(8);
                        crate::leafcode::length(cs.len(), out);
                        for s in cs.iter() {
                            let key = std::rc::Rc::as_ptr(s) as usize;
                            let id = *clip_ids.entry(key).or_insert_with(|| {
                                clip_table.push(s.clone());
                                clip_table.len() - 1
                            });
                            crate::leafcode::unsigned(id as u64, out);
                        }
                    });
                }
            }
            // A Form XObject's content: the matrix from its space to the page (Matrix x CTM at Do).
            if state.base_ctm != IDENTITY {
                r.set_f64_slice("placement", &state.base_ctm);
            }
        });
    }
    /// Records a colour operator whose operand count does not match its colour space.
    fn invalid_colour(&mut self, operator: &str, given: usize, space: &Space) {
        self.invalid_colour_count += 1;
        if self.invalid_colours.len() >= 100 {
            return;
        }
        let name = match space {
            Space::Gray => "DeviceGray",
            Space::Rgb => "DeviceRGB",
            Space::CalRgb(_) => "CalRGB",
            Space::Cmyk => "DeviceCMYK",
            Space::IccCmyk(_) | Space::IccRgb(_) | Space::IccGray(_) => "ICCBased",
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
        inherited_marks: &[Value],
        depth: usize,
    ) -> Result<(), String> {
        if depth >= MAX_DEPTH {
            return Err(error("Form nesting limit"));
        }
        let cleaned = nul_as_whitespace(bytes);
        let defect_key = stream.as_deref().unwrap_or("");
        let mut check_syntax = !self.stream_syntax_defects.contains_key(defect_key);
        let mut compatibility = 0usize;
        let mut state = initial;
        let inventory_fields = self.inventory_fields;
        let retain_path_details = inventory_fields || self.hooks.retain_path_details();
        state.base_ctm = state.ctm;
        state.local_ctm = IDENTITY;
        let track_user_path = retain_path_details || state.base_ctm != IDENTITY;
        let mut stack = Vec::new();
        let mut marks = inherited_marks.to_vec();
        let mut marks_cache = MarksCache::from_marks(&marks);
        let mut path_box: Option<[f64; 4]> = None;
        // The path in user space (points, rectangles' corners, curves' extrema): its box.
        let mut upath_box: Option<[f64; 4]> = None;
        // ISO 32000-1 Table 59: consecutive `m` overrides the previous `m` leaving no vestige.
        // Defer extending `path_box`/`upath_box` until a segment, close, or paint commits it.
        let mut pending_move: Option<([f64; 2], [f64; 2])> = None;
        let mut ucur: [f64; 2] = [0., 0.];
        // Device-space subpaths with flattened curves, for filled-area hit tests.
        let mut shape: Vec<Vec<[f64; 2]>> = Vec::new();
        // Per subpath of `shape`: whether it is closed (h, re, or s/b/b* for the last one).
        let mut closed: Vec<bool> = Vec::new();
        // The same subpaths in user space (before the CTM), for the renderer's thin-rectangle rule.
        let mut user: Vec<Vec<[f64; 2]>> = Vec::new();
        // The same device-space subpaths with their curves kept: a start point, then per
        // segment its end ([x, y]) or a cubic's two control points and end ([[x, y] x 3]).
        let mut segments: Vec<Vec<Segment>> = Vec::new();
        let mut curves = false;
        // The path's operators in user space (m, l, c with v and y written out, h; re as
        // m l l l h), as the rasterizer builds it.
        let mut uops: Vec<PathOp> = Vec::new();
        let mut clip_pending = false;
        let mut clip_even_odd = false;
        let mut objects = ObjectState::PAGE;
        // Identifiers of marked content that this painting of the stream has used.
        let mut identifiers: HashSet<i64> = HashSet::new();
        let (mut stream_stopped, mut stream_stop_pending) = (false, false);
        let tolerant = self.lenient;
        let stream_mode = tolerant || self.state_violation.is_none();
        let predecoded = if !stream_mode {
            let content = Operations::decode_strict(&cleaned).map_err(error)?;
            self.operations += content.len();
            if self.operations > MAX_ITEMS {
                return Err(error(OPERATION_LIMIT));
            }
            Some(content)
        } else {
            None
        };
        /// Why an operator failed. A `Skip` costs only that operator in lenient mode.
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
         -> Result<(), StepErr> {
            if stream_mode {
                self.operations += 1;
                if self.operations > MAX_ITEMS {
                    return Err(StepErr::Stop(error(OPERATION_LIMIT)));
                }
            }
            if op_index.is_multiple_of(1024) {
                crate::wasm_memory::grow_ahead();
            }
            if self.leaves.byte_len() + self.mark_bytes > MAX_RECORD_BYTES {
                // What was recorded would take several times its size to decode.
                if let Some(share) = self.share {
                    share.add_extra(self.kept_bytes() - self.clip_bytes.get());
                }
                self.leaves = RecordBatch::default();
                self.sequences = Vec::new();
                return Err(StepErr::Stop(error("page record limit")));
            }
            if op_index.is_multiple_of(64) {
                self.check_size().map_err(StepErr::Stop)?;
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
                        if self.hooks.walker_policy().check_inline_ei_state {
                            let d = img.data;
                            let n = d.len();
                            let white =
                                |b: u8| matches!(b, b' ' | b'\n' | b'\r' | b'\t' | b'\x0c' | 0);
                            if n >= 2
                                && (n.saturating_sub(3)..=n - 2).any(|i| {
                                    d[i] == b'E'
                                        && d[i + 1] == b'I'
                                        && (i + 2 == n || white(d[i + 2]))
                                })
                            {
                                self.state_violation.get_or_insert_with(||"Operator 'EI' is not permitted at this point (ISO 32000-2, Figure 9)".to_string());
                            }
                        }
                        let mut stencil = false;
                        let mut suppress_smask = false;
                        let mut inline_data_len = 0usize;
                        if self.lenient {
                            let im_val = img.entries[..img.len as usize]
                                .iter()
                                .find(|(k, _)| *k == b"IM")
                                .or_else(|| {
                                    img.entries[..img.len as usize]
                                        .iter()
                                        .find(|(k, _)| *k == b"ImageMask")
                                })
                                .map(|(_, v)| *v);
                            stencil = matches!(
                                im_val,
                                Some(lopdf::content::InlineValue::Atom(
                                    lopdf::content::InlineAtom::Bool(true)
                                ))
                            );
                            if !self.hooks.walker_policy().apply_soft_mask_to_masked_images
                                && state.rare.as_deref().is_some_and(|r| r.soft_mask)
                                && stencil
                            {
                                suppress_smask = true;
                            }
                            let early = self.hooks.custom_inline_image_end(img.data);
                            inline_data_len = early.map_or(img.data.len(), |t| t.0);
                            if early.is_some_and(|t| t.1) && !stream_stopped {
                                stream_stopped = true;
                                stream_stop_pending = true;
                            }
                        }
                        let doc_ref = self.doc;
                        let skip_inline_payload = !inventory_fields
                            && !self.hooks.retain_path_details()
                            && (state.clip_null
                                || self.stream_unpainted > 0
                                || marks_cache.oc_hidden
                                || self.xobject_oc_hidden > 0);
                        let emit_payload = self.lenient && !skip_inline_payload;
                        self.leaf(
                            "image",
                            stream.as_deref(),
                            &marks_cache,
                            &state,
                            Some(rectangle(state.ctm, [0., 0., 1., 1.])),
                            "transformed-image-unit-square",
                            1,
                            |r| {
                                r.set_bool("inline", true);
                                if inventory_fields {
                                    r.set_u64("operationIndex", op_index as u64);
                                }
                                if stencil {
                                    r.set_bool("stencil", true);
                                }
                                if suppress_smask {
                                    r.set_bool("ownSoftMask", false);
                                    r.set_bool(
                                        "softMask",
                                        state
                                            .rare
                                            .as_deref()
                                            .and_then(|r| r.group_masks.as_deref())
                                            .is_some_and(|v| !v.is_empty()),
                                    );
                                    r.set_null("softMaskGroup");
                                }
                                if emit_payload {
                                    r.set_written("inlineImage", |out| {
                                        encode_inline_image_fast_cached(
                                            img,
                                            resources,
                                            doc_ref,
                                            &img.data[..inline_data_len],
                                            !inventory_fields,
                                            Some(&mut inline_dict_cache),
                                            out,
                                        );
                                    });
                                }
                            },
                        );
                        if stream_stop_pending {
                            stream_stop_pending = false;
                            self.stream_unpainted += 1;
                        }
                        return Ok(());
                    }
                    lopdf::content::FastOp::General(op) => (op.operator, None, Some(op.operands)),
                };
            self.path_points += match operator.as_bytes() {
                b"m" | b"l" | b"h" => 1,
                b"re" => 5,
                b"c" | b"v" | b"y" => 8,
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
                                if let Some((mp, mu)) = pending_move.take() {
                                    extend_bbox(&mut path_box, mp);
                                    if track_user_path {
                                        extend_bbox(&mut upath_box, mu);
                                    }
                                }
                                let p = point(state.ctm, x, y);
                                extend_bbox(&mut path_box, p);
                                if track_user_path {
                                    extend_bbox(&mut upath_box, [x, y]);
                                    ucur = [x, y];
                                }
                                if retain_path_details {
                                    uops.push(PathOp::Line([x, y]));
                                }
                                if closed.last() == Some(&true) {
                                    let start =
                                        shape.last().and_then(|s| s.first()).copied().unwrap_or(p);
                                    shape.push(self.subpaths.points(start));
                                    closed.push(false);
                                    if retain_path_details {
                                        let u = user
                                            .last()
                                            .and_then(|s| s.first())
                                            .copied()
                                            .unwrap_or([x, y]);
                                        user.push(self.subpaths.points(u));
                                        segments
                                            .push(self.subpaths.segments(Segment::Point(start)));
                                    }
                                }
                                if shape.is_empty() {
                                    shape.push(self.subpaths.points(p));
                                    closed.push(false);
                                    if retain_path_details {
                                        user.push(self.subpaths.points([x, y]));
                                        segments.push(self.subpaths.segments(Segment::Point(p)));
                                    }
                                } else {
                                    shape.last_mut().unwrap().push(p);
                                    if retain_path_details {
                                        if let Some(u) = user.last_mut() {
                                            u.push([x, y]);
                                        }
                                        if let Some(g) = segments.last_mut() {
                                            g.push(Segment::Point(p));
                                        }
                                    }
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
                                if track_user_path {
                                    ucur = [x, y];
                                }
                                if pending_move.is_some() {
                                    if let Some(last) = shape.last_mut() {
                                        last[0] = p;
                                    }
                                    if retain_path_details {
                                        if let Some(u) = user.last_mut() {
                                            u[0] = [x, y];
                                        }
                                        if let Some(g) = segments.last_mut() {
                                            g[0] = Segment::Point(p);
                                        }
                                        if let Some(last_op) = uops.last_mut() {
                                            *last_op = PathOp::Move([x, y]);
                                        }
                                    }
                                } else {
                                    if retain_path_details {
                                        uops.push(PathOp::Move([x, y]));
                                    }
                                    shape.push(self.subpaths.points(p));
                                    closed.push(false);
                                    if retain_path_details {
                                        user.push(self.subpaths.points([x, y]));
                                        segments.push(self.subpaths.segments(Segment::Point(p)));
                                    }
                                }
                                pending_move = Some((p, [x, y]));
                                return Ok(());
                            }
                        }
                    }
                    "h" => {
                        if num0(fast_nums, general_ops) {
                            if let Some((mp, mu)) = pending_move.take() {
                                extend_bbox(&mut path_box, mp);
                                if track_user_path {
                                    extend_bbox(&mut upath_box, mu);
                                }
                            }
                            if retain_path_details {
                                uops.push(PathOp::Close);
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
                                if let Some((mp, mu)) = pending_move.take() {
                                    extend_bbox(&mut path_box, mp);
                                    if track_user_path {
                                        extend_bbox(&mut upath_box, mu);
                                    }
                                }
                                if retain_path_details {
                                    uops.extend([
                                        PathOp::Move([x, y]),
                                        PathOp::Line([x + w, y]),
                                        PathOp::Line([x + w, y + h]),
                                        PathOp::Line([x, y + h]),
                                        PathOp::Close,
                                    ]);
                                }
                                if track_user_path {
                                    extend_bbox(&mut upath_box, [x, y]);
                                    extend_bbox(&mut upath_box, [x + w, y + h]);
                                    ucur = [x, y];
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
                                if retain_path_details {
                                    let mut segs =
                                        self.subpaths.segments(Segment::Point(corners[0]));
                                    segs.extend(corners[1..].iter().map(|&p| Segment::Point(p)));
                                    segments.push(segs);
                                    let mut own = self.subpaths.points([x, y]);
                                    own.extend_from_slice(&[
                                        [x + w, y],
                                        [x + w, y + h],
                                        [x, y + h],
                                    ]);
                                    user.push(own);
                                }
                                return Ok(());
                            }
                        }
                    }
                    "c" => {
                        if objects.0 & 8 != 0 {
                            if let Some([x1, y1, x2, y2, x3, y3]) = num6(fast_nums, general_ops) {
                                if let Some((mp, mu)) = pending_move.take() {
                                    extend_bbox(&mut path_box, mp);
                                    if track_user_path {
                                        extend_bbox(&mut upath_box, mu);
                                    }
                                }
                                curves = true;
                                let p0 = point(state.ctm, x1, y1);
                                let p1 = point(state.ctm, x2, y2);
                                let end = point(state.ctm, x3, y3);
                                if track_user_path {
                                    let u0 = [x1, y1];
                                    let u1 = [x2, y2];
                                    let uend = [x3, y3];
                                    if retain_path_details {
                                        uops.push(PathOp::Curve([x1, y1, x2, y2, x3, y3]));
                                    }
                                    extend_bbox(&mut upath_box, uend);
                                    let (ext, elen) = cubic_extrema(ucur, u0, u1, uend);
                                    for &ep in &ext[..elen] {
                                        extend_bbox(&mut upath_box, ep);
                                    }
                                    ucur = uend;
                                }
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
                                        if retain_path_details {
                                            if let Some(g) = segments.last_mut() {
                                                g.push(Segment::Cubic([p0, p1, end]));
                                            }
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
                                state.local_ctm = multiply(state.local_ctm, n);
                                return Ok(());
                            }
                        }
                    }
                    "w" => {
                        if objects.0 & 11 != 0 {
                            if let Some(w) = num1(fast_nums, general_ops) {
                                state.line_width = w;
                                state.raster_line_width = w;
                                return Ok(());
                            }
                        }
                    }
                    "g" | "G" => {
                        if objects.0 & 3 != 0 {
                            if let Some(v) = num1(fast_nums, general_ops) {
                                let tag = self.hooks.color_alpha_tag_device(b"DeviceGray");
                                let col = ColorValues::Inline([v, 0.0, 0.0, 0.0], 1);
                                if operator == "g" {
                                    state.fill_space = StateSpace::Gray;
                                    state.fill = col;
                                    state.fill_cache.set(None);
                                    state.fill_alpha_tag = tag;
                                } else {
                                    state.stroke_space = StateSpace::Gray;
                                    state.stroke = col;
                                    state.stroke_cache.set(None);
                                    state.stroke_alpha_tag = tag;
                                }
                                return Ok(());
                            }
                        }
                    }
                    "rg" | "RG" => {
                        if objects.0 & 3 != 0 {
                            if let Some((r, g, bl)) = num3(fast_nums, general_ops) {
                                let tag = self.hooks.color_alpha_tag_device(b"DeviceRGB");
                                let col = ColorValues::Inline([r, g, bl, 0.0], 3);
                                if operator == "rg" {
                                    state.fill_space = StateSpace::Rgb;
                                    state.fill = col;
                                    state.fill_cache.set(None);
                                    state.fill_alpha_tag = tag;
                                } else {
                                    state.stroke_space = StateSpace::Rgb;
                                    state.stroke = col;
                                    state.stroke_cache.set(None);
                                    state.stroke_alpha_tag = tag;
                                }
                                return Ok(());
                            }
                        }
                    }
                    "k" | "K" => {
                        if objects.0 & 3 != 0 {
                            if let Some((c0, c1, c2, c3)) = num4(fast_nums, general_ops) {
                                let tag = self.hooks.color_alpha_tag_device(b"DeviceCMYK");
                                let col = ColorValues::Inline([c0, c1, c2, c3], 4);
                                if operator == "k" {
                                    state.fill_space = StateSpace::Cmyk;
                                    state.fill = col;
                                    state.fill_cache.set(None);
                                    state.fill_alpha_tag = tag;
                                } else {
                                    state.stroke_space = StateSpace::Cmyk;
                                    state.stroke = col;
                                    state.stroke_cache.set(None);
                                    state.stroke_alpha_tag = tag;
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
                            state.text_matrix = IDENTITY;
                            state.text_line = IDENTITY;
                            state.text_known = true;
                            return Ok(());
                        }
                    }
                    "ET" => {
                        if objects.0 & 2 != 0 && num0(fast_nums, general_ops) {
                            objects.0 = 1;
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
                        self.state_violation =
                            operand_violation(op.operator, op.operands, self.hooks);
                    }
                    if op.operator == "BI" && self.hooks.walker_policy().check_inline_ei_state {
                        if let Some(Object::Stream(image)) = op.operands.first() {
                            let d = &image.content;
                            let n = d.len();
                            let white =
                                |b: u8| matches!(b, b' ' | b'\n' | b'\r' | b'\t' | b'\x0c' | 0);
                            if n >= 2
                                && (n.saturating_sub(3)..=n - 2).any(|i| {
                                    d[i] == b'E'
                                        && d[i + 1] == b'I'
                                        && (i + 2 == n || white(d[i + 2]))
                                })
                            {
                                self.state_violation.get_or_insert_with(||"Operator 'EI' is not permitted at this point (ISO 32000-2, Figure 9)".to_string());
                            }
                        }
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
                    "Q" => match stack.pop() {
                        Some(prev) => state = prev,
                        None if self.lenient => {}
                        None => return Err(error("unmatched Q").into()),
                    },
                    "cm" => {
                        let Some(n) = operand_numbers::<6>(self.doc, op.operands)? else {
                            return Err(error("invalid cm").into());
                        };
                        state.ctm = multiply(state.ctm, n);
                        state.local_ctm = multiply(state.local_ctm, n);
                    }
                    "BMC" | "BDC" => {
                        if marks.len() >= MAX_NESTING {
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
                        let mcid = properties
                            .and_then(|o| dict(self.doc, o).ok())
                            .and_then(|d| d.get_opt(b"MCID"))
                            .and_then(|o| o.as_i64().ok());
                        let owner = match mcid {
                            Some(m) => self.owner(key, m)?,
                            None => None,
                        };
                        // Language and replacement texts carried by the sequence's property list.
                        let property = |key: &[u8]| {
                            properties
                                .and_then(|o| dict(self.doc, o).ok())
                                .and_then(|d| d.get(key).ok())
                                .and_then(|o| resolve(self.doc, o).ok())
                                .and_then(|o| lopdf::decode_text_string(o).ok())
                        };
                        // Artifact kind (/Type Pagination, Layout, Page, Background; /Subtype Header, Footer, Watermark...).
                        let name_property = |key: &[u8]| {
                            properties
                                .and_then(|o| dict(self.doc, o).ok())
                                .and_then(|d| d.get(key).ok())
                                .and_then(|o| resolve(self.doc, o).ok())
                                .and_then(|o| o.as_name().ok())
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
                        let mark = json!({"seq":self.sequence_count+1,"ocHidden":oc_hidden,"tag":String::from_utf8_lossy(tag),"mcid":mcid,"ownerId":owner,"streamObjectId":stream,"lang":property(b"Lang"),"actualText":property(b"ActualText"),"alt":property(b"Alt"),"expansionText":property(b"E"),"type":name_property(b"Type"),"subtype":name_property(b"Subtype"),"placement":(state.base_ctm!=IDENTITY).then_some(state.base_ctm)});
                        // A sequence with replacement texts keeps its mark stack (enclosing marks, then its
                        // own): the validator evaluates those of sequences that paint nothing too.
                        let keeps_stack = !mark["alt"].is_null()
                            || !mark["actualText"].is_null()
                            || !mark["expansionText"].is_null();
                        let tagged_owners: Vec<Value> = marks
                            .iter()
                            .filter(|m| mcid.is_none() && !m["mcid"].is_null())
                            .map(|m| m["ownerId"].clone())
                            .collect();
                        // About 1 KB for each mark kept as JSON and its texts, 64 bytes for each
                        // owner's name.
                        let enclosing = marks_cache.encoded.len();
                        marks_cache.push(&mark);
                        let texts = marks_cache.encoded.len() - enclosing;
                        self.mark_bytes += 1024 + 2 * texts + 64 * tagged_owners.len();
                        if keeps_stack {
                            self.mark_bytes += 1024 * (marks.len() + 1) + marks_cache.encoded.len();
                        }
                        let stack = || {
                            keeps_stack.then(|| {
                                marks
                                    .iter()
                                    .cloned()
                                    .chain(std::iter::once(mark.clone()))
                                    .collect::<Vec<_>>()
                            })
                        };
                        if let Some(m) = mcid {
                            let mut sequence = json!({"mcid":m,"tag":String::from_utf8_lossy(tag),"streamObjectId":stream,"ownerId":owner,"seq":self.sequence_count+1,
                        "inArtifact":tag==b"Artifact" || marks_cache.artifact,"alt":property(b"Alt"),"actualText":property(b"ActualText"),"marks":stack()});
                            if !identifiers.insert(m) {
                                sequence["repeated"] = true.into();
                            }
                            self.sequences.push(sequence);
                        }
                        // The validator also needs sequences without an MCID (artifact nesting), empty ones included.
                        else if self.lenient {
                            self.sequences.push(json!({"mcid":null,"tag":String::from_utf8_lossy(tag),"streamObjectId":stream,"seq":self.sequence_count+1,
                        "taggedOwners":tagged_owners,"marks":stack()}));
                        }
                        self.sequence_count += 1;
                        marks.push(mark);
                    }
                    "EMC" => {
                        if marks.len() <= inherited_marks.len() {
                            if !self.lenient {
                                return Err(error("unmatched EMC").into());
                            }
                        } else {
                            marks.pop();
                            marks_cache.pop();
                        }
                    }
                    "m" | "l" => {
                        let Some(n) = operand_numbers::<2>(self.doc, op.operands)? else {
                            return Err(error("invalid path point").into());
                        };
                        let p = point(state.ctm, n[0], n[1]);
                        if op.operator == "m" {
                            if track_user_path {
                                ucur = [n[0], n[1]];
                            }
                            if pending_move.is_some() {
                                if let Some(last) = shape.last_mut() {
                                    last[0] = p;
                                }
                                if retain_path_details {
                                    if let Some(u) = user.last_mut() {
                                        u[0] = [n[0], n[1]];
                                    }
                                    if let Some(g) = segments.last_mut() {
                                        g[0] = Segment::Point(p);
                                    }
                                    if let Some(last_op) = uops.last_mut() {
                                        *last_op = PathOp::Move([n[0], n[1]]);
                                    }
                                }
                            } else {
                                if retain_path_details {
                                    uops.push(PathOp::Move([n[0], n[1]]));
                                }
                                shape.push(self.subpaths.points(p));
                                closed.push(false);
                                if retain_path_details {
                                    user.push(self.subpaths.points([n[0], n[1]]));
                                    segments.push(self.subpaths.segments(Segment::Point(p)));
                                }
                            }
                            pending_move = Some((p, [n[0], n[1]]));
                        } else {
                            if let Some((mp, mu)) = pending_move.take() {
                                extend_bbox(&mut path_box, mp);
                                if track_user_path {
                                    extend_bbox(&mut upath_box, mu);
                                }
                            }
                            extend_bbox(&mut path_box, p);
                            if track_user_path {
                                extend_bbox(&mut upath_box, [n[0], n[1]]);
                                ucur = [n[0], n[1]];
                            }
                            if retain_path_details {
                                uops.push(PathOp::Line([n[0], n[1]]));
                            }
                            // After h, a segment starts a new subpath at the closed one's start (8.5.2.1).
                            if closed.last() == Some(&true) {
                                let start =
                                    shape.last().and_then(|s| s.first()).copied().unwrap_or(p);
                                shape.push(self.subpaths.points(start));
                                closed.push(false);
                                if retain_path_details {
                                    let u = user
                                        .last()
                                        .and_then(|s| s.first())
                                        .copied()
                                        .unwrap_or([n[0], n[1]]);
                                    user.push(self.subpaths.points(u));
                                    segments.push(self.subpaths.segments(Segment::Point(start)));
                                }
                            }
                            if shape.is_empty() {
                                shape.push(self.subpaths.points(p));
                                closed.push(false);
                                if retain_path_details {
                                    user.push(self.subpaths.points([n[0], n[1]]));
                                    segments.push(self.subpaths.segments(Segment::Point(p)));
                                }
                            } else {
                                shape.last_mut().unwrap().push(p);
                                if retain_path_details {
                                    if let Some(u) = user.last_mut() {
                                        u.push([n[0], n[1]]);
                                    }
                                    if let Some(g) = segments.last_mut() {
                                        g.push(Segment::Point(p));
                                    }
                                }
                            }
                        }
                    }
                    "h" => {
                        if let Some((mp, mu)) = pending_move.take() {
                            extend_bbox(&mut path_box, mp);
                            if track_user_path {
                                extend_bbox(&mut upath_box, mu);
                            }
                        }
                        if retain_path_details {
                            uops.push(PathOp::Close);
                        }
                        if let Some(c) = closed.last_mut() {
                            *c = true;
                        }
                    }
                    "c" | "v" | "y" => {
                        if let Some((mp, mu)) = pending_move.take() {
                            extend_bbox(&mut path_box, mp);
                            if track_user_path {
                                extend_bbox(&mut upath_box, mu);
                            }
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
                        curves = true;
                        let (mut device, mut own) = ([[0.; 2]; 3], [[0.; 2]; 3]);
                        let (all_points, all_own);
                        let (points, u): (&[[f64; 2]], &[[f64; 2]]) = if listed {
                            all_points = n
                                .as_chunks::<2>()
                                .0
                                .iter()
                                .map(|n| point(state.ctm, n[0], n[1]))
                                .collect::<Vec<_>>();
                            all_own = n
                                .as_chunks::<2>()
                                .0
                                .iter()
                                .map(|n| [n[0], n[1]])
                                .collect::<Vec<_>>();
                            (&all_points, &all_own)
                        } else {
                            for (k, n) in n.as_chunks::<2>().0.iter().enumerate() {
                                device[k] = point(state.ctm, n[0], n[1]);
                                own[k] = [n[0], n[1]];
                            }
                            (&device[..n.len() / 2], &own[..n.len() / 2])
                        };
                        if track_user_path {
                            if let Some(&end) = u.last() {
                                let (c1, c2) = match (op.operator, u.len()) {
                                    ("c", 3) => (u[0], u[1]),
                                    ("v", 2) => (ucur, u[0]),
                                    ("y", 2) => (u[0], end),
                                    _ => (ucur, end),
                                };
                                if retain_path_details {
                                    uops.push(PathOp::Curve([
                                        c1[0], c1[1], c2[0], c2[1], end[0], end[1],
                                    ]));
                                }
                                extend_bbox(&mut upath_box, end);
                                let (ext, elen) = cubic_extrema(ucur, c1, c2, end);
                                for &ep in &ext[..elen] {
                                    extend_bbox(&mut upath_box, ep);
                                }
                                ucur = end;
                            }
                        }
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
                                if retain_path_details {
                                    if let Some(g) = segments.last_mut() {
                                        g.push(Segment::Cubic([c1, c2, end]));
                                    }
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
                        if let Some((mp, mu)) = pending_move.take() {
                            extend_bbox(&mut path_box, mp);
                            if track_user_path {
                                extend_bbox(&mut upath_box, mu);
                            }
                        }
                        if retain_path_details {
                            uops.extend([
                                PathOp::Move([n[0], n[1]]),
                                PathOp::Line([n[0] + n[2], n[1]]),
                                PathOp::Line([n[0] + n[2], n[1] + n[3]]),
                                PathOp::Line([n[0], n[1] + n[3]]),
                                PathOp::Close,
                            ]);
                        }
                        if track_user_path {
                            extend_bbox(&mut upath_box, [n[0], n[1]]);
                            extend_bbox(&mut upath_box, [n[0] + n[2], n[1] + n[3]]);
                            ucur = [n[0], n[1]];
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
                        if retain_path_details {
                            let mut segs = self.subpaths.segments(Segment::Point(corners[0]));
                            segs.extend(corners[1..].iter().map(|&p| Segment::Point(p)));
                            segments.push(segs);
                            let mut own = self.subpaths.points([n[0], n[1]]);
                            own.extend_from_slice(&[
                                [n[0] + n[2], n[1]],
                                [n[0] + n[2], n[1] + n[3]],
                                [n[0], n[1] + n[3]],
                            ]);
                            user.push(own);
                        }
                    }
                    "W" | "W*" => {
                        clip_pending = true;
                        clip_even_odd = op.operator == "W*";
                    }
                    "w" => {
                        if let Some(first) = op.operands.first() {
                            let w = number(self.doc, first)?;
                            state.line_width = w;
                            state.raster_line_width = w;
                        }
                    }
                    "J" => {
                        if let Some(first) = op.operands.first() {
                            let c = number(self.doc, first)? as i64;
                            if c != 0 || state.rare.is_some() {
                                let rare = state.rare_mut();
                                rare.line_cap = c;
                                rare.raster_line_cap = c;
                            }
                        }
                    }
                    // Join, miter limit, and dash operators (ISO 32000-1, Table 57).
                    "j" => {
                        if let Some(first) = op.operands.first() {
                            let j = number(self.doc, first)? as i64;
                            if j != 0 || state.rare.is_some() {
                                state.rare_mut().line_join = j;
                            }
                        }
                    }
                    "M" => {
                        if let Some(first) = op.operands.first() {
                            let m = number(self.doc, first)?;
                            if m != 10. || state.rare.is_some() {
                                state.rare_mut().miter_limit = m;
                            }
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
                        let (space, dev_name) = match op.operator {
                            "g" | "G" => (StateSpace::Gray, b"DeviceGray".as_slice()),
                            "rg" | "RG" => (StateSpace::Rgb, b"DeviceRGB".as_slice()),
                            _ => (StateSpace::Cmyk, b"DeviceCMYK".as_slice()),
                        };
                        let need = space.as_space().components();
                        let tag = self.hooks.color_alpha_tag_device(dev_name);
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
                                state.fill_alpha_tag = tag;
                            } else {
                                state.stroke_space = space;
                                state.stroke = col;
                                state.stroke_cache.set(None);
                                state.stroke_alpha_tag = tag;
                            }
                        } else {
                            let n = numeric()?;
                            self.invalid_colour(op.operator, n.len(), space.as_space());
                        }
                    }
                    "cs" | "CS" => {
                        if let Some(name) = op.operands.first().and_then(|o| o.as_name().ok()) {
                            let res_ptr = resources as *const Dictionary as usize;
                            let (space, initial, tag) = match &self.last_cs {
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
                                            self.functions,
                                            self.hooks,
                                        );
                                        let initial = ColorValues::initial_for(&space_raw);
                                        let space = StateSpace::from_space(space_raw);
                                        let tag = self
                                            .hooks
                                            .color_alpha_tag_resource(self.doc, resources, name);
                                        let e = (space, initial, tag);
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
                                state.fill_alpha_tag = tag;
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
                                state.stroke_alpha_tag = tag;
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
                                                rgb_within_limit(base, col_vals, self.hooks, &mut self.color_work)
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
                            let strict_gs = self.reading.is_some()
                                && self
                                    .hooks
                                    .walker_policy()
                                    .strict_xobject_and_extgstate_errors;
                            let apply_line_state =
                                self.hooks.walker_policy().apply_extgstate_line_state;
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
                                        let built = if strict_gs
                                            && matches!(
                                                raw_entry.map(|o| resolve(self.doc, o)),
                                                Some(Ok(Object::Stream(_)))
                                            ) {
                                            ExtGStateCacheEntry::StreamErr
                                        } else if let Some(gs) =
                                            raw_entry.and_then(|o| dict(self.doc, o).ok())
                                        {
                                            if let Some(key) = strict_gs
                                                .then(|| {
                                                    self.hooks
                                                        .check_extgstate_function(self.doc, gs)
                                                })
                                                .flatten()
                                            {
                                                ExtGStateCacheEntry::FunctionErr(key)
                                            } else {
                                                let font = gs
                                                    .get_opt(b"Font")
                                                    .and_then(|o| resolve(self.doc, o).ok())
                                                    .and_then(|o| o.as_array().ok())
                                                    .and_then(|font_arr| {
                                                        Some((
                                                            font_arr
                                                                .first()?
                                                                .as_reference()
                                                                .ok()?,
                                                            number(self.doc, font_arr.get(1)?)
                                                                .ok()?,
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
                                                let (line_join, miter_limit, dash) =
                                                    if apply_line_state {
                                                        let lj = gs
                                                            .get_opt(b"LJ")
                                                            .and_then(|o| o.as_i64().ok());
                                                        let ml = gs
                                                            .get_opt(b"ML")
                                                            .and_then(|o| number(self.doc, o).ok());
                                                        let d = gs
                                                            .get_opt(b"D")
                                                            .and_then(|o| resolve(self.doc, o).ok())
                                                            .and_then(|o| o.as_array().ok())
                                                            .map(|dash| {
                                                                let array: Vec<f64> = dash
                                                                    .first()
                                                                    .and_then(|o| {
                                                                        resolve(self.doc, o).ok()
                                                                    })
                                                                    .and_then(|o| o.as_array().ok())
                                                                    .map(|a| {
                                                                        a.iter()
                                                                            .take(MAX_DASHES)
                                                                            .filter_map(|v| {
                                                                                number(self.doc, v)
                                                                                    .ok()
                                                                            })
                                                                            .collect()
                                                                    })
                                                                    .unwrap_or_default();
                                                                let dashed = !array.is_empty();
                                                                let rc = dashed.then(|| {
                                                                    std::rc::Rc::from(array)
                                                                });
                                                                let phase = dash
                                                                    .get(1)
                                                                    .and_then(|o| {
                                                                        number(self.doc, o).ok()
                                                                    })
                                                                    .unwrap_or(0.);
                                                                CachedDash {
                                                                    dashed,
                                                                    array: rc,
                                                                    phase,
                                                                }
                                                            });
                                                        (lj, ml, d)
                                                    } else {
                                                        (None, None, None)
                                                    };
                                                let smask = match gs.get(b"SMask") {
                                                    Ok(mask) => {
                                                        if mask.as_name().ok() == Some(b"None") {
                                                            CachedSMask::None
                                                        } else {
                                                            let meta = dict(self.doc, mask)
                                                                .ok()
                                                                .and_then(|m| {
                                                                    let group = object_id(
                                                                        m.get_opt(b"G")?,
                                                                    )?;
                                                                    let backdrop: Option<Vec<f64>> =
                                                                        m.get_opt(b"BC")
                                                                            .and_then(|o| {
                                                                                resolve(self.doc, o)
                                                                                    .ok()
                                                                            })
                                                                            .and_then(|o| {
                                                                                o.as_array().ok()
                                                                            })
                                                                            .map(|a| {
                                                                                a.iter()
                                                                                    .filter_map(
                                                                                        |v| {
                                                                                            number(
                                                                                                self.doc,
                                                                                                v,
                                                                                            )
                                                                                            .ok()
                                                                                        },
                                                                                    )
                                                                                    .collect()
                                                                            });
                                                                    Some(Box::new(
                                                                        CachedSMaskMeta {
                                                                            group,
                                                                            subtype: resolved_name(
                                                                                self.doc, m, b"S",
                                                                            ),
                                                                            backdrop,
                                                                            transfer: m
                                                                                .get_opt(b"TR")
                                                                                .is_some_and(|t| {
                                                                                    t.as_name().ok()
                                                                                        != Some(
                                                                                            b"Identity",
                                                                                        )
                                                                                }),
                                                                            transfer_function: m
                                                                                .get_opt(b"TR")
                                                                                .and_then(
                                                                                    object_id,
                                                                                ),
                                                                        },
                                                                    ))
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
                                                        Some(b"Normal")
                                                            | Some(b"Compatible")
                                                            | None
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
                                                        line_join,
                                                        miter_limit,
                                                        dash,
                                                        smask,
                                                        blend,
                                                    },
                                                ))
                                            }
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
                                ExtGStateCacheEntry::StreamErr => {
                                    return Err(error(format!(
                                        "{EXTGSTATE_STREAM} /{}",
                                        String::from_utf8_lossy(name)
                                    ))
                                    .into());
                                }
                                ExtGStateCacheEntry::FunctionErr(key) => {
                                    return Err(error(format!(
                                        "{EXTGSTATE_FUNCTION} /{} /{key}",
                                        String::from_utf8_lossy(name)
                                    ))
                                    .into());
                                }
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
                                    if apply_line_state {
                                        state.raster_line_width = state.line_width;
                                    }
                                    let needs_rare = gs.line_cap.is_some()
                                        || (apply_line_state
                                            && (state
                                                .rare
                                                .as_deref()
                                                .is_some_and(|r| r.raster_line_cap != r.line_cap)
                                                || gs.line_join.is_some()
                                                || gs.miter_limit.is_some()
                                                || gs.dash.is_some()))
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
                                        if apply_line_state {
                                            rare.raster_line_cap = rare.line_cap;
                                            if let Some(j) = gs.line_join {
                                                rare.line_join = j;
                                            }
                                            if let Some(m) = gs.miter_limit {
                                                rare.miter_limit = m;
                                            }
                                            if let Some(ref d) = gs.dash {
                                                rare.dashed = d.dashed;
                                                rare.dash = d.array.clone();
                                                rare.dash_phase = d.phase;
                                            }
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
                                                        "transfer": m.transfer,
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
                            if let Some((mp, mu)) = pending_move.take() {
                                extend_bbox(&mut path_box, mp);
                                if track_user_path {
                                    extend_bbox(&mut upath_box, mu);
                                }
                            }
                        }
                        if op.operator != "n" {
                            let stroke = matches!(op.operator, "S" | "s" | "B" | "B*" | "b" | "b*");
                            let cap = self.outline_cap();
                            let points = shape.iter().map(Vec::len).sum::<usize>();
                            let fills = !matches!(op.operator, "S" | "s");
                            let skip_unpainted_geom = !inventory_fields
                                && !retain_path_details
                                && (state.clip_null
                                    || self.stream_unpainted > 0
                                    || marks_cache.oc_hidden
                                    || self.xobject_oc_hidden > 0);
                            self.leaf(
                                "path",
                                stream.as_deref(),
                                &marks_cache,
                                &state,
                                path_box,
                                if curves {
                                    "path-curve-extrema"
                                } else {
                                    "path-centerline-or-fill"
                                },
                                u8::from(fills) | (u8::from(stroke) << 1),
                                |r| {
                                    r.set_str("operator", op.operator);
                                    if inventory_fields {
                                        r.set_u64("operationIndex", op_index as u64);
                                    }
                                    if track_user_path {
                                        if inventory_fields || upath_box.is_some() {
                                            r.set_opt_f64_slice(
                                                "userBounds",
                                                upath_box.as_ref().map(|b| b.as_slice()),
                                            );
                                        }
                                    } else if inventory_fields {
                                        r.set_null("userBounds");
                                    }
                                    r.set_bool("stroked", stroke);
                                    if state.base_ctm != IDENTITY {
                                        r.set_f64_slice("localCtm", &state.local_ctm);
                                    }
                                    if stroke {
                                        let scale = (state.ctm[0] * state.ctm[3]
                                            - state.ctm[1] * state.ctm[2])
                                            .abs()
                                            .sqrt();
                                        if inventory_fields
                                            || retain_path_details
                                            || stream.is_some()
                                        {
                                            r.set_f64("userLineWidth", state.line_width);
                                        }
                                        r.set_f64("lineWidth", state.line_width * scale);
                                        if state.raster_line_width != state.line_width {
                                            r.set_f64(
                                                "rasterLineWidth",
                                                state.raster_line_width * scale,
                                            );
                                        } else if inventory_fields {
                                            r.set_null("rasterLineWidth");
                                        }
                                        let (
                                            line_cap,
                                            raster_line_cap,
                                            line_join,
                                            miter_limit,
                                            dashed,
                                        ) = match state.rare.as_deref() {
                                            Some(rare) => (
                                                rare.line_cap,
                                                rare.raster_line_cap,
                                                rare.line_join,
                                                rare.miter_limit,
                                                rare.dashed,
                                            ),
                                            None => (0, 0, 0, 10., false),
                                        };
                                        if raster_line_cap != line_cap {
                                            r.set_i64("rasterLineCap", raster_line_cap);
                                        } else if inventory_fields {
                                            r.set_null("rasterLineCap");
                                        }
                                        if retain_path_details || line_cap != 0 {
                                            r.set_i64("lineCap", line_cap);
                                        }
                                        if retain_path_details {
                                            r.set_i64("rasterLineJoin", line_join);
                                        }
                                        r.set_f64("rasterUserLineWidth", state.raster_line_width);
                                        if retain_path_details {
                                            r.set_f64("rasterMiterLimit", miter_limit);
                                        }
                                        if retain_path_details || dashed {
                                            r.set_bool("rasterDash", dashed);
                                        }
                                        if dashed {
                                            let rare = state.rare.as_deref().unwrap();
                                            r.set_f64_slice(
                                                "rasterDashArray",
                                                rare.dash.as_deref().unwrap_or(&[]),
                                            );
                                            r.set_f64("rasterDashPhase", rare.dash_phase);
                                        } else if inventory_fields {
                                            r.set_null("rasterDashArray");
                                            r.set_null("rasterDashPhase");
                                        }
                                    } else if inventory_fields {
                                        r.set_null("userLineWidth");
                                        r.set_null("lineWidth");
                                        r.set_null("rasterLineWidth");
                                        r.set_null("rasterLineCap");
                                        r.set_null("lineCap");
                                        r.set_null("rasterLineJoin");
                                        r.set_null("rasterUserLineWidth");
                                        r.set_null("rasterMiterLimit");
                                        r.set_null("rasterDash");
                                        r.set_null("rasterDashArray");
                                        r.set_null("rasterDashPhase");
                                    }
                                    if fills && points <= cap && !skip_unpainted_geom {
                                        r.set_written("subpaths", |out| {
                                            if inventory_fields
                                                || !crate::leafcode::encode_packed_subpaths(
                                                    &shape, out,
                                                )
                                            {
                                                encode_subpaths(&shape, out);
                                            }
                                        });
                                    } else if inventory_fields {
                                        r.set_null("subpaths");
                                    }
                                    // Stroked outlines (centre lines, flattened) and which are closed.
                                    if stroke && points <= cap && !skip_unpainted_geom {
                                        r.set_written("strokeSubpaths", |out| {
                                            if inventory_fields
                                                || !crate::leafcode::encode_packed_subpaths(
                                                    &shape, out,
                                                )
                                            {
                                                encode_subpaths(&shape, out);
                                            }
                                        });
                                    } else if inventory_fields {
                                        r.set_null("strokeSubpaths");
                                    }
                                    // The stroked subpaths with their curves (renderers subdivide them their own way).
                                    if retain_path_details && stroke && curves && points <= cap {
                                        r.set_written("strokeCurves", |out| {
                                            encode_stroke_curves(&segments, out)
                                        });
                                    } else if inventory_fields {
                                        r.set_null("strokeCurves");
                                    }
                                    // Small line-only fills in user space, with their closed flags (renderers adjust thin rectangles).
                                    if retain_path_details
                                        && fills
                                        && !curves
                                        && (4..=10)
                                            .contains(&user.iter().map(Vec::len).sum::<usize>())
                                    {
                                        let close_last = matches!(op.operator, "b" | "b*");
                                        r.set_written("fillShape", |out| {
                                            encode_fill_shape(&user, &closed, close_last, out)
                                        });
                                    } else if inventory_fields {
                                        r.set_null("fillShape");
                                    }
                                    if retain_path_details && uops.len() <= cap {
                                        r.set_written("rasterPath", |out| {
                                            encode_path_ops(&uops, out)
                                        });
                                    } else if inventory_fields {
                                        r.set_null("rasterPath");
                                    }
                                    if stroke {
                                        let close_last = matches!(op.operator, "s" | "b" | "b*");
                                        r.set_written("strokeClosed", |out| {
                                            encode_bools(&closed, close_last, out)
                                        });
                                    } else if inventory_fields {
                                        r.set_null("strokeClosed");
                                    }
                                },
                            );
                            if stroke {
                                self.limitation(
                                    "Stroke bounds exclude cap, join and line-width expansion.",
                                );
                            }
                        }
                        if clip_pending {
                            if retain_path_details {
                                state.clip_id = next_clip_id();
                            }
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
                                && only_area.is_some_and(|a| {
                                    is_axis_rectangle(a) && (!retain_path_details || !narrow(a))
                                });
                            if !rectangle
                                && !shape.is_empty()
                                && shape.iter().map(Vec::len).sum::<usize>() <= self.outline_cap()
                            {
                                let ctm = state.ctm;
                                let list = state
                                    .rare_mut()
                                    .clip_shapes
                                    .get_or_insert_with(|| std::rc::Rc::new(Vec::new()));
                                let points = shape.iter().map(Vec::len).sum();
                                let _size = ClipSize::new(points, &self.clip_bytes);
                                self.check_size().map_err(StepErr::Stop)?;
                                let value = json!({"evenOdd":clip_even_odd,"subpaths":&shape,"path":if retain_path_details && uops.len()<=self.outline_cap() {Some(&uops)} else {None},"ctm":ctm});
                                std::rc::Rc::make_mut(list)
                                    .push(std::rc::Rc::new(ClipShape { value, _size }));
                            }
                        }
                        path_box = None;
                        upath_box = None;
                        pending_move = None;
                        self.subpaths.keep(&mut shape, &mut user, &mut segments);
                        closed.clear();
                        uops.clear();
                        self.path_points = 0;
                        curves = false;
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
                                let suppress_smask =
                                    !self.hooks.walker_policy().apply_soft_mask_to_masked_images
                                        && state.rare.as_deref().is_some_and(|r| r.soft_mask)
                                        && (stencil
                                            || x.dict.has(b"SMask")
                                            || x.dict
                                                .get_opt(b"Mask")
                                                .and_then(|m| resolve(self.doc, m).ok())
                                                .is_some_and(|m| m.as_stream().is_ok()));
                                if xobj_oc_hidden {
                                    self.xobject_oc_hidden += 1;
                                }
                                self.leaf(
                                    "image",
                                    stream.as_deref(),
                                    &marks_cache,
                                    &state,
                                    Some(rectangle(state.ctm, [0., 0., 1., 1.])),
                                    "transformed-image-unit-square",
                                    1,
                                    |r| {
                                        r.set_opt_str("objectId", x_id.as_deref());
                                        if inventory_fields {
                                            r.set_u64("operationIndex", op_index as u64);
                                        }
                                        if stencil {
                                            r.set_bool("stencil", true);
                                        }
                                        if suppress_smask {
                                            r.set_bool("ownSoftMask", false);
                                            r.set_bool(
                                                "softMask",
                                                state
                                                    .rare
                                                    .as_deref()
                                                    .and_then(|r| r.group_masks.as_deref())
                                                    .is_some_and(|v| !v.is_empty()),
                                            );
                                            r.set_null("softMaskGroup");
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
                                let group_dict = x
                                    .dict
                                    .get_opt(b"Group")
                                    .and_then(|g| dict(self.doc, g).ok())
                                    .filter(|g| name(g, b"S").as_deref() == Some("Transparency"));
                                let group = group_dict.is_some();
                                let state_rare = state.rare.as_deref();
                                if let Some(g) = group_dict {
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
                                }
                                if group {
                                    let child_rare = child.rare_mut();
                                    if state_rare.is_some_and(|r| r.soft_mask) {
                                        let masks_rc = child_rare
                                            .group_masks
                                            .get_or_insert_with(|| std::rc::Rc::new(Vec::new()));
                                        std::rc::Rc::make_mut(masks_rc).push(
                                            state_rare
                                                .and_then(|r| r.soft_mask_group.as_deref())
                                                .cloned()
                                                .unwrap_or(Value::Null),
                                        );
                                        let mut enc = Vec::with_capacity(64);
                                        enc.push(8);
                                        crate::leafcode::length(masks_rc.len(), &mut enc);
                                        for v in masks_rc.iter() {
                                            crate::leafcode::encode(v, &mut enc);
                                        }
                                        child_rare.group_masks_encoded =
                                            Some(std::rc::Rc::from(enc));
                                    }
                                    child_rare.group_alpha *= state.fill_alpha;
                                    child_rare.group_blend |= state_rare.is_some_and(|r| r.blend);
                                    if let Some(mode) =
                                        state_rare.and_then(|r| r.blend_mode.as_ref())
                                    {
                                        if inventory_fields {
                                            let modes_rc =
                                                child_rare.group_blend_modes.get_or_insert_with(
                                                    || std::rc::Rc::new(Vec::new()),
                                                );
                                            std::rc::Rc::make_mut(modes_rc).push(mode.to_string());
                                        }
                                    }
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
                                    &marks_cache,
                                    &child,
                                    bounds,
                                    "declared-form-bbox",
                                    0,
                                    |r| {
                                        r.set("objectId", &x_id);
                                        if inventory_fields {
                                            r.set("operationIndex", &op_index);
                                        }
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
                                self.decoded_bytes += child_bytes.len();
                                if !complete {
                                    self.leave_out(error(DAMAGED_DATA), false);
                                }
                                if retain_path_details {
                                    child.clip_id = next_clip_id();
                                }
                                if child.clip.is_some_and(|c| !(c[2] > c[0] && c[3] > c[1])) {
                                    child.clip_null = true;
                                }
                                child.clipped = true; // Form BBox is an implicit clipping boundary.
                                child.clip = intersect(child.clip, bounds);
                                self.active_forms.extend(form_id);
                                let walk_res = self.walk(
                                    &child_bytes,
                                    child_resources,
                                    child_resources_owner,
                                    child_key,
                                    x_id,
                                    child,
                                    &marks,
                                    depth + 1,
                                );
                                if let Some(id) = form_id {
                                    self.active_forms.remove(&id);
                                }
                                if xobj_oc_hidden {
                                    self.xobject_oc_hidden -= 1;
                                }
                                walk_res.map_err(StepErr::Stop)?;
                            }
                            _ => {
                                self.limitation("Unknown XObject subtype was not classified.");
                            }
                        }
                    }
                    "BT" => {
                        state.text_matrix = IDENTITY;
                        state.text_line = IDENTITY;
                        state.text_known = true;
                    }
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
                                if !self.lenient {
                                    return Err(error("invalid TJ element").into());
                                }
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
                                self.fonts_by_id.insert(
                                    font_id,
                                    (widths, std::rc::Rc::new(FontFields::new(&metadata))),
                                );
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
                                        self.fonts.insert(
                                            font_key.clone(),
                                            (widths, std::rc::Rc::new(FontFields::new(&metadata))),
                                        );
                                    }
                                    let entry = self.fonts[&font_key].clone();
                                    self.last_font =
                                        Some((res_ptr, state.font.clone(), entry.clone()));
                                    entry
                                }
                            }
                        };
                        let (font_widths_opt, metadata) = font_entry;
                        // Declared-width glyph cells (advance x Ascent/Descent), including spaces.
                        // Each string of a TJ array produces its own run; textBounds is their union.
                        let mut end_matrix: Option<Matrix> = None;
                        let (text_bounds, text_runs, advance) =
                            match (&font_widths_opt, state.text_known) {
                                (Some(font), true)
                                    if !inventory_fields
                                        && state.base_ctm == IDENTITY
                                        && font.writing.is_none() =>
                                {
                                    let (run_rects, glyph_rects, kept_opt, after) =
                                        glyph_cells_fast(
                                            font,
                                            show,
                                            &state,
                                            &mut self.codes_scratch,
                                        )?;
                                    end_matrix = Some(after);
                                    (
                                        None,
                                        Some((
                                            run_rects,
                                            Vec::new(),
                                            None,
                                            glyph_rects,
                                            kept_opt,
                                            None,
                                        )),
                                        Some(0.0),
                                    )
                                }
                                (Some(font), true) => {
                                    let (runs, mut devices, advance, after, spans) =
                                        glyph_cells(font, show, &state, &mut self.codes_scratch)?;
                                    end_matrix = Some(after);
                                    let union = |rects: &[[f64; 4]]| {
                                        bbox(
                                            &rects
                                                .iter()
                                                .flat_map(|r| [[r[0], r[1]], [r[2], r[3]]])
                                                .collect::<Vec<_>>(),
                                        )
                                    };
                                    // Map each run's text-space span through its stream-local CTM and Form placement.
                                    let placement = state.base_ctm;
                                    let identity_placement = placement == IDENTITY;
                                    let local = if identity_placement {
                                        state.ctm
                                    } else {
                                        invert(placement).map_or(state.ctm, |inverse| {
                                            multiply(inverse, state.ctm)
                                        })
                                    };
                                    let oblique = !identity_placement
                                        && ((placement[0].abs() > 1e-9
                                            && placement[1].abs() > 1e-9)
                                            || (placement[2].abs() > 1e-9
                                                && placement[3].abs() > 1e-9));
                                    let extent = |k: usize, n: usize| -> Option<(f64, f64)> {
                                        let c = &runs[k][..n];
                                        Some((c.first()?[0], c.last()?[2]))
                                    };
                                    let device = |k: usize, n: usize| -> Option<[f64; 4]> {
                                        extent(k, n)?;
                                        let (b, t) = (runs[k][0][1], runs[k][0][3]);
                                        if oblique {
                                            let (start, span) = &spans[k];
                                            let (t0, t1) = (span[0][0], span[n - 1][1]);
                                            let m = multiply(local, *start);
                                            let own = bbox(
                                                &[[t0, b], [t1, b], [t1, t], [t0, t]]
                                                    .map(|p| point(m, p[0], p[1])),
                                            )?;
                                            return bbox(&[
                                                point(placement, own[0], own[1]),
                                                point(placement, own[2], own[3]),
                                            ]);
                                        }
                                        let (start, span) = &spans[k];
                                        let (t0, t1) = (span[0][0], span[n - 1][1]);
                                        let m = multiply(state.ctm, *start);
                                        bbox(
                                            &[[t0, b], [t1, b], [t1, t], [t0, t]]
                                                .map(|p| point(m, p[0], p[1])),
                                        )
                                    };
                                    let orig_run_count = runs.len();
                                    let mut kept = Vec::with_capacity(orig_run_count);
                                    let mut run_rects = Vec::with_capacity(orig_run_count);
                                    for (k, run) in runs.iter().enumerate() {
                                        if let Some(rect) = device(k, run.len()) {
                                            kept.push(k);
                                            run_rects.push(rect);
                                        }
                                    }
                                    // Under an oblique Form placement, preserve each run's box in form-local space.
                                    let owns: Option<Vec<[f64; 4]>> = oblique.then(|| {
                                        kept.iter()
                                            .filter_map(|&k| {
                                                let n = runs[k].len();
                                                let (b, t) = (runs[k][0][1], runs[k][0][3]);
                                                let (start, span) = &spans[k];
                                                let (t0, t1) = (span[0][0], span[n - 1][1]);
                                                let m = multiply(local, *start);
                                                bbox(
                                                    &[[t0, b], [t1, b], [t1, t], [t0, t]]
                                                        .map(|p| point(m, p[0], p[1])),
                                                )
                                            })
                                            .collect()
                                    });
                                    // Glyph origins along the text line (text space, from the operator's start).
                                    let origins: Vec<Vec<f64>> = if inventory_fields {
                                        kept.iter()
                                            .map(|&k| runs[k].iter().map(|c| c[0]).collect())
                                            .collect()
                                    } else {
                                        Vec::new()
                                    };
                                    // Per-glyph cells in device space, mapping form-local bounds under oblique placements.
                                    let glyph_rects: Vec<Vec<[f64; 4]>> = kept
                                        .iter()
                                        .map(|&k| {
                                            if oblique {
                                                let (start, span) = &spans[k];
                                                let m = multiply(local, *start);
                                                runs[k]
                                                    .iter()
                                                    .zip(span)
                                                    .zip(&devices[k])
                                                    .map(|((cell, s), device)| {
                                                        let (t0, t1, b, t) = (
                                                            s[0],
                                                            s[0] + cell[2] - cell[0],
                                                            cell[1],
                                                            cell[3],
                                                        );
                                                        bbox(
                                                            &[[t0, b], [t1, b], [t1, t], [t0, t]]
                                                                .map(|p| point(m, p[0], p[1])),
                                                        )
                                                        .and_then(|own| {
                                                            bbox(&[
                                                                point(placement, own[0], own[1]),
                                                                point(placement, own[2], own[3]),
                                                            ])
                                                        })
                                                        .unwrap_or(*device)
                                                    })
                                                    .collect()
                                            } else {
                                                std::mem::take(&mut devices[k])
                                            }
                                        })
                                        .collect();
                                    // Track per-run axis flips introduced by Form placement rotation or mirroring.
                                    // Under identity placement (page-level text), flips are always `[false, false]`.
                                    let flips: Option<Vec<[bool; 2]>> = if identity_placement
                                        && !inventory_fields
                                    {
                                        None
                                    } else if identity_placement || font.writing.is_some() {
                                        Some(vec![[false, false]; kept.len()])
                                    } else {
                                        Some(
                                            kept.iter()
                                                .map(|&k| &runs[k])
                                                .map(|cells| {
                                                    let (x0, x1) =
                                                        (cells[0][0], cells[cells.len() - 1][2]);
                                                    let (x0, x1) = (x0.min(x1), x0.max(x1));
                                                    let user = rectangle(
                                                        state.text_matrix,
                                                        [x0, cells[0][1], x1, cells[0][3]],
                                                    );
                                                    let (p, q) = (
                                                        point(local, user[0], user[1]),
                                                        point(local, user[2], user[3]),
                                                    );
                                                    let (lo, hi) = (
                                                        [p[0].min(q[0]), p[1].min(q[1])],
                                                        [p[0].max(q[0]), p[1].max(q[1])],
                                                    );
                                                    let (first, second) = (
                                                        point(placement, lo[0], lo[1]),
                                                        point(placement, hi[0], hi[1]),
                                                    );
                                                    [first[0] > second[0], first[1] > second[1]]
                                                })
                                                .collect(),
                                        )
                                    };
                                    let kept_opt =
                                        if !inventory_fields && kept.len() == orig_run_count {
                                            None
                                        } else {
                                            Some(kept)
                                        };
                                    // (The text's bounds only for the inventory read as JSON: not in the validator's records.)
                                    (
                                        if inventory_fields {
                                            union(&run_rects)
                                        } else {
                                            None
                                        },
                                        Some((
                                            run_rects,
                                            origins,
                                            flips,
                                            glyph_rects,
                                            kept_opt,
                                            owns,
                                        )),
                                        Some(advance),
                                    )
                                }
                                _ => (None, None, None),
                            };
                        // Which of the operator's strings each run is (strings without glyphs make none).
                        let (
                            text_runs,
                            glyph_origins,
                            text_run_flips,
                            glyph_rects,
                            text_run_strings,
                            text_runs_own,
                        ) = match text_runs {
                            Some((r, o, f, g, k, w)) => (Some(r), Some(o), f, Some(g), k, w),
                            None => (None, None, None, None, None, None),
                        };
                        let sidecar_operands = self.sidecar_operands;
                        if sidecar_operands {
                            let leaf_idx = self.leaves.len();
                            self.text_operands.push_show(leaf_idx, show);
                        }
                        self.leaf(
                            "text",
                            stream.as_deref(),
                            &marks_cache,
                            &state,
                            None,
                            "requires-glyph-decoder",
                            3,
                            |r| {
                                if inventory_fields {
                                    r.set_u64("operationIndex", op_index as u64);
                                }
                                r.set_str("operator", op.operator);
                                if !sidecar_operands {
                                    r.set_written("operands", |out| {
                                        encode_objects(op.operands, out)
                                    });
                                }
                                if inventory_fields || state.font.is_some() {
                                    r.set_opt_str("fontName", state.font.as_deref());
                                }
                                metadata.write(r);
                                r.set_f64("fontSize", state.font_size);
                                if inventory_fields || state.text_known {
                                    r.set_opt_f64_slice(
                                        "textMatrix",
                                        state.text_known.then_some(state.text_matrix.as_slice()),
                                    );
                                }
                                if inventory_fields {
                                    r.set_f64_slice("textLineMatrix", &state.text_line);
                                    r.set_f64("charSpacing", state.char_space);
                                    r.set_f64("wordSpacing", state.word_space);
                                }
                                r.set_f64("horizontalScale", state.horizontal_scale);
                                r.set_f64("textRise", state.rise);
                                r.set_i64("renderMode", state.render_mode);
                                if inventory_fields {
                                    r.set_opt_f64_slice(
                                        "textBounds",
                                        text_bounds.as_ref().map(|b| b.as_slice()),
                                    );
                                }
                                if inventory_fields || text_runs.is_some() {
                                    r.set_written("textRuns", |out| {
                                        encode_opt_rects(text_runs.as_deref(), out)
                                    });
                                }
                                if inventory_fields || text_runs_own.is_some() {
                                    r.set_written("textRunsOwn", |out| {
                                        encode_opt_rects(text_runs_own.as_deref(), out)
                                    });
                                }
                                if inventory_fields || text_run_strings.is_some() {
                                    r.set_written("textRunStrings", |out| {
                                        encode_opt_usizes(text_run_strings.as_deref(), out)
                                    });
                                }
                                if inventory_fields || text_run_flips.is_some() {
                                    r.set_written("textRunFlips", |out| {
                                        encode_opt_flips(text_run_flips.as_deref(), out)
                                    });
                                }
                                if inventory_fields {
                                    r.set_written("glyphOrigins", |out| {
                                        encode_opt_f64_runs(glyph_origins.as_deref(), out)
                                    });
                                }
                                if inventory_fields || glyph_rects.is_some() {
                                    r.set_written("glyphRects", |out| {
                                        encode_opt_rect_runs(glyph_rects.as_deref(), out)
                                    });
                                }
                                if inventory_fields {
                                    r.set_opt_str(
                                        "textBoundsSource",
                                        text_bounds.map(|_| "declared-widths"),
                                    );
                                }
                            },
                        );
                        match (advance, end_matrix) {
                            (Some(_), Some(after)) => state.text_matrix = after,
                            _ => state.text_known = false,
                        }
                        self.limitation("Text bounds and Unicode require font/glyph decoding; raw PDF strings are not Unicode text.");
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
                        // A shading with a /BBox is bounded by it (shading space, under the CTM).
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
                            &marks_cache,
                            &state,
                            bbox,
                            if bbox.is_some() {
                                "shading-bbox"
                            } else {
                                "requires-shading-bounds"
                            },
                            0,
                            |r| {
                                if inventory_fields {
                                    r.set("operationIndex", &op_index);
                                }
                                r.set("shadingId", &shading);
                                if let Some(res) = &shading_resource {
                                    r.set("shadingResource", res);
                                }
                            },
                        );
                        if bbox.is_none() {
                            self.limitation(
                                "Shading bounds require the shading domain and clipping geometry.",
                            );
                        }
                    }
                    // lopdf decodes BI...ID...EI into one operation; like an image XObject it paints the unit square.
                    // The validator's renderer also gets the image itself (when lopdf kept its data).
                    "BI" => {
                        let inline_stream = op
                            .operands
                            .first()
                            .and_then(|o| o.as_stream().ok())
                            .filter(|_| self.lenient);
                        let mut stencil = false;
                        let mut suppress_smask = false;
                        let mut inline_data_len = 0usize;
                        if let Some(s) = inline_stream {
                            stencil = s
                                .dict
                                .get_opt(b"IM")
                                .or_else(|| s.dict.get_opt(b"ImageMask"))
                                .and_then(|v| v.as_bool().ok())
                                == Some(true);
                            if !self.hooks.walker_policy().apply_soft_mask_to_masked_images
                                && state.rare.as_deref().is_some_and(|r| r.soft_mask)
                                && stencil
                            {
                                suppress_smask = true;
                            }
                            let early = self.hooks.custom_inline_image_end(&s.content);
                            inline_data_len = early.map_or(s.content.len(), |t| t.0);
                            if early.is_some_and(|t| t.1) && !stream_stopped {
                                stream_stopped = true;
                                stream_stop_pending = true;
                            }
                        }
                        let doc_ref = self.doc;
                        let skip_inline_payload = !inventory_fields
                            && !self.hooks.retain_path_details()
                            && (state.clip_null
                                || self.stream_unpainted > 0
                                || marks_cache.oc_hidden
                                || self.xobject_oc_hidden > 0);
                        self.leaf(
                            "image",
                            stream.as_deref(),
                            &marks_cache,
                            &state,
                            Some(rectangle(state.ctm, [0., 0., 1., 1.])),
                            "transformed-image-unit-square",
                            1,
                            |r| {
                                r.set_bool("inline", true);
                                if inventory_fields {
                                    r.set_u64("operationIndex", op_index as u64);
                                }
                                if stencil {
                                    r.set_bool("stencil", true);
                                }
                                if suppress_smask {
                                    r.set_bool("ownSoftMask", false);
                                    r.set_bool(
                                        "softMask",
                                        state
                                            .rare
                                            .as_deref()
                                            .and_then(|r| r.group_masks.as_deref())
                                            .is_some_and(|v| !v.is_empty()),
                                    );
                                    r.set_null("softMaskGroup");
                                }
                                if !skip_inline_payload {
                                    if let Some(s) = inline_stream {
                                        r.set_written("inlineImage", |out| {
                                            encode_inline_image(
                                                &s.dict,
                                                resources,
                                                doc_ref,
                                                &s.content[..inline_data_len],
                                                !inventory_fields,
                                                out,
                                            );
                                        });
                                    }
                                }
                            },
                        );
                        if stream_stop_pending {
                            stream_stop_pending = false;
                            self.stream_unpainted += 1;
                        }
                    }
                    _ => (),
                }
                Ok(())
            })();
            match res {
                Err(StepErr::Skip(reason)) if self.lenient => {
                    self.xobject_oc_hidden = hidden;
                    // Operands that do not fit the operator are reported as such.
                    let zeros = vec![Object::Real(0.); fast_nums.map_or(0, <[f64]>::len)];
                    let operands = general_ops.unwrap_or(&zeros);
                    if operand_violation(operator, operands, self.hooks).is_none() {
                        self.leave_out(reason, false);
                    }
                    Ok(())
                }
                other => other,
            }
        };
        if stream_mode {
            let mut op_index = 0usize;
            let (mut damage, mut lost) = (None, None);
            let mut on_damage = |found, rest_lost: bool| {
                damage.get_or_insert(found);
                if rest_lost {
                    lost = Some(found);
                }
            };
            // (One call for both modes, so that the compiler can put `step` into the loop.)
            let read = Operations::for_each_fast(
                &cleaned,
                if tolerant { Some(&mut on_damage) } else { None },
                |op| {
                    let r = step(op_index, op);
                    op_index += 1;
                    r
                },
            );
            if let Some(damage) = damage {
                self.stream_syntax_defects.insert(
                    defect_key.to_string(),
                    crate::content_model::syntax_error(damage),
                );
                // The stream can lose its rest, or be no content at all. The page that draws it
                // keeps the rest of its content.
                if let Some(damage) = lost {
                    self.leave_out(error(damage), true);
                } else if mostly_unreadable(&cleaned) {
                    self.leave_out(error("the content stream is mostly unreadable"), true);
                }
            }
            match read {
                Ok(()) => {}
                Err(lopdf::content::ContentEachError::Parse(e)) => {
                    self.state_violation = None;
                    return Err(error(e));
                }
                Err(lopdf::content::ContentEachError::Callback(StepErr::Stop(reason), _)) => {
                    if !self.lenient {
                        self.state_violation = None;
                    }
                    return Err(reason);
                }
                Err(lopdf::content::ContentEachError::Callback(StepErr::Skip(reason), rest)) => {
                    if self.state_violation.is_some() {
                        if let Err(parse_err) = Operations::validate_strict_tail(rest) {
                            self.state_violation = None;
                            return Err(error(parse_err));
                        }
                    }
                    return Err(reason);
                }
            }
        } else if let Some(content) = predecoded {
            for (op_index, op) in content.iter().enumerate() {
                if let Err(StepErr::Skip(reason) | StepErr::Stop(reason)) =
                    step(op_index, lopdf::content::FastOp::General(op))
                {
                    return Err(reason);
                }
            }
        }
        if stream_stopped {
            self.stream_unpainted -= 1;
        }
        if !self.lenient && (!stack.is_empty() || marks.len() != inherited_marks.len()) {
            return Err(error("unbalanced graphics or marked content"));
        }
        Ok(())
    }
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

/// Content leaves of a Form XObject painted with `ctm` (using default hooks).
pub fn form_leaves(
    doc: &Document,
    form: ObjectId,
    ctm: Matrix,
) -> Result<(Vec<Value>, Vec<Value>), String> {
    form_leaves_with_hooks(doc, form, ctm, &DEFAULT_HOOKS)
}

/// Content leaves of a Form XObject painted with `ctm` and `hooks`.
pub fn form_leaves_with_hooks(
    doc: &Document,
    form: ObjectId,
    ctm: Matrix,
    hooks: &dyn ScanHooks,
) -> Result<(Vec<Value>, Vec<Value>), String> {
    stream_leaves(doc, form, ctm, true, hooks)
}

/// What a form or a pattern's cell paints, as `validator_inventory_records` has it for a page.
pub(crate) struct Painted {
    pub leaves: RecordBatch,
    pub clips: Vec<Value>,
}

/// What reading a form or a pattern's cell takes, also if it fails.
#[derive(Default)]
pub(crate) struct PaintCost {
    pub bytes: usize,
    pub operations: usize,
    pub record_bytes: usize,
}

/// `form_leaves` for the renderer, for a form that uses the fonts and functions of others.
pub(crate) fn form_painted(
    doc: &Document,
    form: ObjectId,
    ctm: Matrix,
    reading: &DocumentReading,
    cost: &mut PaintCost,
) -> Result<Painted, String> {
    stream_painted(
        doc,
        form,
        ctm,
        true,
        false,
        Some(reading),
        &DEFAULT_HOOKS,
        cost,
    )
}

/// Leaves of a tiling pattern's cell (ISO 32000-1, 8.7.3.1) painted with `matrix` (default hooks).
pub fn pattern_leaves(
    doc: &Document,
    pattern: ObjectId,
    matrix: Matrix,
) -> Result<(Vec<Value>, Vec<Value>), String> {
    pattern_leaves_with_hooks(doc, pattern, matrix, &DEFAULT_HOOKS)
}

/// Leaves of a tiling pattern's cell painted with `matrix` and `hooks`.
pub fn pattern_leaves_with_hooks(
    doc: &Document,
    pattern: ObjectId,
    matrix: Matrix,
    hooks: &dyn ScanHooks,
) -> Result<(Vec<Value>, Vec<Value>), String> {
    stream_leaves(doc, pattern, matrix, false, hooks)
}

/// `pattern_leaves` for the renderer, for a pattern that uses the fonts and functions of others.
pub(crate) fn pattern_painted(
    doc: &Document,
    pattern: ObjectId,
    matrix: Matrix,
    reading: &DocumentReading,
    cost: &mut PaintCost,
) -> Result<Painted, String> {
    stream_painted(
        doc,
        pattern,
        matrix,
        false,
        false,
        Some(reading),
        &DEFAULT_HOOKS,
        cost,
    )
}

/// Content leaves parsed from raw stream bytes without resources, painted with `ctm` and clipped
/// to `clip` (using default hooks).
pub fn content_leaves(
    doc: &Document,
    bytes: &[u8],
    ctm: Matrix,
    clip: [f64; 4],
    name: &str,
) -> Result<(Vec<Value>, Vec<Value>), String> {
    content_leaves_with_hooks(doc, bytes, ctm, clip, name, &DEFAULT_HOOKS)
}

/// Content leaves parsed from raw stream bytes with `ctm`, `clip`, and `hooks`.
pub fn content_leaves_with_hooks(
    doc: &Document,
    bytes: &[u8],
    ctm: Matrix,
    clip: [f64; 4],
    name: &str,
    hooks: &dyn ScanHooks,
) -> Result<(Vec<Value>, Vec<Value>), String> {
    let resources = Dictionary::new();
    let mut state = State {
        ctm,
        ..State::new(hooks)
    };
    state.clipped = true;
    state.clip = intersect(None, Some(rectangle(ctm, clip)));
    let parents = HashMap::new();
    let oc = OcConfig::from_doc(doc);
    let functions = Functions::default();
    let mut walker = Walker {
        oc: &oc,
        doc,
        parents: &parents,
        hooks,
        leaves: RecordBatch::default(),
        clip_table: Vec::new(),
        clip_ids: HashMap::new(),
        clip_uses: 0,
        stream_unpainted: 0,
        xobject_oc_hidden: 0,
        limitations: HashSet::new(),
        active_forms: HashSet::new(),
        operations: 0,
        decoded_bytes: bytes.len(),
        mark_bytes: 0,
        glyphs: 0,
        strings: 0,
        path_points: 0,
        clip_bytes: Default::default(),
        share: None,
        color_work: 0,
        oc_hidden: HashMap::new(),
        fonts: HashMap::new(),
        fonts_by_id: HashMap::new(),
        last_font: None,
        color_spaces: HashMap::new(),
        last_cs: None,
        patterns: HashMap::new(),
        last_pattern: None,
        ext_gstates: HashMap::new(),
        last_gs: None,
        any_clipped: false,
        subpaths: Default::default(),
        codes_scratch: Vec::new(),
        inventory_fields: true,
        sidecar_operands: false,
        text_operands: TextOperands::default(),
        sequences: Vec::new(),
        state_violation: None,
        unread: Vec::new(),
        stream_syntax_defects: HashMap::new(),
        sequence_count: 0,
        lenient: true,
        invalid_colours: Vec::new(),
        invalid_colour_count: 0,
        reading: None,
        functions: &functions,
    };
    walker.walk(
        bytes,
        &resources,
        None,
        None,
        Some(name.to_string()),
        state,
        &[],
        0,
    )?;
    let clips = walker.clip_values();
    Ok((walker.leaves.iter().map(|r| r.to_value()).collect(), clips))
}

fn stream_leaves(
    doc: &Document,
    form: ObjectId,
    ctm: Matrix,
    apply_matrix: bool,
    hooks: &dyn ScanHooks,
) -> Result<(Vec<Value>, Vec<Value>), String> {
    let mut cost = PaintCost::default();
    let painted = stream_painted(doc, form, ctm, apply_matrix, true, None, hooks, &mut cost)?;
    let leaves = painted.leaves.iter().map(|r| r.to_value()).collect();
    Ok((leaves, painted.clips))
}

#[allow(clippy::too_many_arguments)]
fn stream_painted(
    doc: &Document,
    form: ObjectId,
    ctm: Matrix,
    apply_matrix: bool,
    inventory_fields: bool,
    reading: Option<&DocumentReading>,
    hooks: &dyn ScanHooks,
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
        .transpose()?
        .cloned()
        .unwrap_or_default();
    let mut state = State {
        ctm,
        ..State::new(hooks)
    };
    if let (true, Ok(matrix)) = (apply_matrix, stream.dict.get(b"Matrix")) {
        state.ctm = multiply(ctm, numbers::<6>(doc, matrix)?);
    }
    let bounds = stream
        .dict
        .get_opt(b"BBox")
        .map(|o| numbers::<4>(doc, o))
        .transpose()?
        .map(|b| rectangle(state.ctm, b));
    state.clipped = true;
    state.clip = intersect(None, bounds);
    // What cannot be read may be as long as any other.
    cost.bytes = MAX_BYTES;
    let bytes = stream
        .get_plain_content_with_limit(MAX_BYTES)
        .map_err(error)?;
    cost.bytes = bytes.len();
    let parents = HashMap::new();
    let unshared = DocumentReading::default();
    let shared = reading.unwrap_or(&unshared);
    let mut walker = Walker {
        oc: shared.oc(doc),
        doc,
        parents: &parents,
        hooks,
        leaves: RecordBatch::default(),
        clip_table: Vec::new(),
        clip_ids: HashMap::new(),
        clip_uses: 0,
        stream_unpainted: 0,
        xobject_oc_hidden: 0,
        limitations: HashSet::new(),
        active_forms: HashSet::from([form]),
        operations: 0,
        decoded_bytes: bytes.len(),
        mark_bytes: 0,
        glyphs: 0,
        strings: 0,
        path_points: 0,
        clip_bytes: Default::default(),
        share: None,
        color_work: 0,
        oc_hidden: HashMap::new(),
        fonts: HashMap::new(),
        fonts_by_id: HashMap::new(),
        last_font: None,
        color_spaces: HashMap::new(),
        last_cs: None,
        patterns: HashMap::new(),
        last_pattern: None,
        ext_gstates: HashMap::new(),
        last_gs: None,
        any_clipped: false,
        subpaths: Default::default(),
        codes_scratch: Vec::new(),
        inventory_fields,
        sidecar_operands: false,
        text_operands: TextOperands::default(),
        sequences: Vec::new(),
        state_violation: None,
        unread: Vec::new(),
        stream_syntax_defects: HashMap::new(),
        sequence_count: 0,
        lenient: true,
        invalid_colours: Vec::new(),
        invalid_colour_count: 0,
        reading,
        functions: &shared.functions,
    };
    let resources_owner = match stream.dict.get_opt(b"Resources") {
        Some(Object::Reference(id)) => Some(ResourceOwner::ResourcesDict(*id)),
        Some(_) => Some(ResourceOwner::ObjectWithResources(form)),
        None => None,
    };
    let walked = walker.walk(
        &bytes,
        &resources,
        resources_owner,
        None,
        Some(format!("{}:{}", form.0, form.1)),
        state,
        &[],
        0,
    );
    *cost = PaintCost {
        bytes: walker.decoded_bytes,
        operations: walker.operations,
        record_bytes: walker.leaves.byte_len(),
    };
    walked?;
    Ok(Painted {
        clips: walker.clip_values(),
        leaves: walker.leaves,
    })
}

pub fn inventory(doc: &Document, pages: &[ObjectId], page_index: u32) -> Result<Value, String> {
    inventory_with(
        doc,
        pages,
        page_index,
        true,
        false,
        false,
        &DocumentReading::default(),
        None,
        &DEFAULT_HOOKS,
    )
    .map(|(inventory, _, _)| inventory)
}

pub fn inventory_with_hooks(
    doc: &Document,
    pages: &[ObjectId],
    page_index: u32,
    hooks: &dyn ScanHooks,
) -> Result<Value, String> {
    inventory_with(
        doc,
        pages,
        page_index,
        true,
        false,
        false,
        &DocumentReading::default(),
        None,
        hooks,
    )
    .map(|(inventory, _, _)| inventory)
}

/// `inventory` for document-wide validation: an unreadable ParentTree leaves MCIDs unowned
/// (recording `parentTreeError`) instead of rejecting the page.
pub fn validator_inventory(
    doc: &Document,
    pages: &[ObjectId],
    page_index: u32,
) -> Result<Value, String> {
    inventory_with(
        doc,
        pages,
        page_index,
        false,
        false,
        false,
        &DocumentReading::default(),
        None,
        &DEFAULT_HOOKS,
    )
    .map(|(inventory, _, _)| inventory)
}

/// `validator_inventory` returning content leaves as packed `leafcode::Record` values alongside
/// the page metadata inventory.
pub fn validator_inventory_records(
    doc: &Document,
    pages: &[ObjectId],
    page_index: u32,
) -> Result<(Value, Vec<Record>), String> {
    validator_inventory_records_with_hooks(
        doc,
        pages,
        page_index,
        &DocumentReading::default(),
        &DEFAULT_HOOKS,
    )
}

/// `validator_inventory_records` sharing document-wide cached readings across pages.
pub fn validator_inventory_records_with(
    doc: &Document,
    pages: &[ObjectId],
    page_index: u32,
    reading: &DocumentReading,
) -> Result<(Value, Vec<Record>), String> {
    validator_inventory_records_with_hooks(doc, pages, page_index, reading, &DEFAULT_HOOKS)
}

/// `validator_inventory_records_with` parameterized by `ScanHooks`.
pub fn validator_inventory_records_with_hooks(
    doc: &Document,
    pages: &[ObjectId],
    page_index: u32,
    reading: &DocumentReading,
    hooks: &dyn ScanHooks,
) -> Result<(Value, Vec<Record>), String> {
    inventory_with(
        doc, pages, page_index, false, true, false, reading, None, hooks,
    )
    .map(|(inventory, batch, _)| (inventory, batch.into_records()))
}

/// Internal batch variant avoiding per-leaf `Record` allocations when packing immediately.
pub(crate) fn validator_inventory_batch_with_hooks(
    doc: &Document,
    pages: &[ObjectId],
    page_index: u32,
    reading: &DocumentReading,
    share: &PageShare<'_>,
    hooks: &dyn ScanHooks,
) -> Result<(Value, RecordBatch, TextOperands), String> {
    let share = Some(share);
    inventory_with(
        doc, pages, page_index, false, true, true, reading, share, hooks,
    )
}

/// Document-wide cached readings shared across threads walking pages of the same document:
/// optional-content config, lenient ParentTree, indirect font width tables partitioned by
/// `WalkerPolicy::cache_namespace`, the values that fonts share, and the functions.
#[derive(Default)]
pub struct DocumentReading {
    oc: std::sync::OnceLock<OcConfig>,
    parent_tree: std::sync::OnceLock<(u8, ParentTree)>,
    fonts: std::sync::Mutex<DocumentFontsCache>,
    pub(crate) font_values: FontValues,
    pub(crate) functions: Functions,
}

/// A ParentTree's entries by key, and any error encountered while reading it strictly.
type ParentTree = (HashMap<i64, Object>, Option<String>);

impl DocumentReading {
    fn oc(&self, doc: &Document) -> &OcConfig {
        self.oc.get_or_init(|| OcConfig::from_doc(doc))
    }
}

/// Reads a ParentTree for validation: tries strict traversal first, then falls back to either
/// `ScanHooks::walker_parent_tree` (when `strict_parent_tree` policy is set) or `lenient_tree`.
fn lenient_parent_tree(doc: &Document, parent_tree: &Object, hooks: &dyn ScanHooks) -> ParentTree {
    let mut parents = HashMap::new();
    let Err(e) = tree(doc, parent_tree, &mut parents, &mut HashMap::new(), 0) else {
        return (parents, None);
    };
    parents.clear();
    if hooks.walker_policy().strict_parent_tree {
        if let Some(custom) = hooks.walker_parent_tree(doc, parent_tree) {
            return (custom, Some(e));
        }
    }
    lenient_tree(doc, parent_tree, &mut parents, &mut HashSet::new(), 0);
    (parents, Some(e))
}

#[allow(clippy::too_many_arguments)]
fn inventory_with(
    doc: &Document,
    pages: &[ObjectId],
    page_index: u32,
    strict_parent_tree: bool,
    records: bool,
    sidecar_operands: bool,
    reading: &DocumentReading,
    share: Option<&PageShare<'_>>,
    hooks: &dyn ScanHooks,
) -> Result<(Value, RecordBatch, TextOperands), String> {
    let page = *pages
        .get(page_index as usize)
        .ok_or("MASK_PAGE_INVALID: page index out of range")?;
    let page_id = format!("{}:{}", page.0, page.1);
    let page_dict = doc.get_dictionary(page).map_err(error)?;
    let attrs = inherited(doc, page)?;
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
        None if !strict_parent_tree => match crop_raw {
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
        None => return Err(error("missing MediaBox")),
    };
    let crop = crop_raw.or(media);
    let rotation = attrs
        .get_opt(b"Rotate")
        .and_then(|o| o.as_i64().ok())
        .unwrap_or(0);
    let user_unit = page_dict
        .get_opt(b"UserUnit")
        .filter(|o| !matches!(resolve(doc, o), Ok(Object::Null)))
        .map(|o| number(doc, o))
        .transpose()?
        .unwrap_or(1.);
    let mut read_here: Option<ParentTree> = None;
    let mut read_before: Option<&ParentTree> = None;
    let mut structure = Structure {
        doc,
        role_map: HashMap::new(),
        nodes: Vec::new(),
        references: Vec::new(),
        active: HashSet::new(),
        visited: HashSet::new(),
    };
    let mut structure_error = None;
    if let Ok(root) = doc.catalog().and_then(|c| c.get(b"StructTreeRoot")) {
        // ISO 32000-1, 7.3.9: specifying null as a dictionary entry's value is equivalent
        // to omitting the entry.
        if !matches!(resolve(doc, root), Ok(Object::Null)) {
            let root = dict(doc, root)?;
            let logical = if !strict_parent_tree {
                Ok(())
            } else {
                (|structure: &mut Structure| -> Result<(), String> {
                    if let Ok(map) = root.get(b"RoleMap") {
                        if !matches!(resolve(doc, map), Ok(Object::Null)) {
                            for (k, v) in dict(doc, map)?.iter() {
                                let target = resolve(doc, v)?.as_name().map_err(error)?;
                                structure.role_map.insert(
                                    String::from_utf8_lossy(k).into_owned(),
                                    String::from_utf8_lossy(target).into_owned(),
                                );
                            }
                        }
                    }
                    if let Ok(k) = root.get(b"K") {
                        if !matches!(resolve(doc, k), Ok(Object::Null)) {
                            structure.kids(k, None, None, "root/K", 0)?;
                        }
                    }
                    Ok(())
                })(&mut structure)
            };
            if let Err(e) = logical {
                if strict_parent_tree {
                    return Err(e);
                }
                structure.nodes.clear();
                structure.references.clear();
                structure_error = Some(e);
            }
            if let Ok(parent_tree) = root.get(b"ParentTree") {
                if !matches!(resolve(doc, parent_tree), Ok(Object::Null)) {
                    if strict_parent_tree {
                        let mut parents = HashMap::new();
                        tree(doc, parent_tree, &mut parents, &mut HashMap::new(), 0)?;
                        read_here = Some((parents, None));
                    } else {
                        let ns = hooks.walker_policy().cache_namespace;
                        let (mode, read) = reading
                            .parent_tree
                            .get_or_init(|| (ns, lenient_parent_tree(doc, parent_tree, hooks)));
                        if *mode == ns {
                            read_before = Some(read);
                        } else {
                            read_here = Some(lenient_parent_tree(doc, parent_tree, hooks));
                        }
                    }
                }
            }
        }
    }
    let no_tree: ParentTree = (HashMap::new(), None);
    let (parents, parent_tree_error) = match (read_before, &read_here) {
        (Some(read), _) | (None, Some(read)) => (&read.0, read.1.clone()),
        (None, None) => (&no_tree.0, None),
    };
    let resources = attrs
        .get_opt(b"Resources")
        .filter(|o| !matches!(resolve(doc, o), Ok(Object::Null)))
        .map(|o| dict(doc, o))
        .transpose();
    let (resources, resources_error) = match resources {
        Err(reason) if !strict_parent_tree => (Dictionary::new(), Some(reason)),
        resources => (resources?.cloned().unwrap_or_default(), None),
    };
    let (bytes, complete) = checked_page_content(doc, page, share)?;
    let key = page_dict
        .get_opt(b"StructParents")
        .and_then(|o| o.as_i64().ok());
    let mut walker = Walker {
        oc: reading.oc(doc),
        doc,
        parents,
        hooks,
        leaves: RecordBatch::with_capacity_hint(bytes.len()),
        clip_table: Vec::new(),
        clip_ids: HashMap::new(),
        clip_uses: 0,
        stream_unpainted: 0,
        xobject_oc_hidden: 0,
        limitations: HashSet::new(),
        active_forms: HashSet::new(),
        operations: 0,
        decoded_bytes: bytes.len(),
        mark_bytes: 0,
        glyphs: 0,
        strings: 0,
        path_points: 0,
        clip_bytes: Default::default(),
        color_work: 0,
        oc_hidden: HashMap::new(),
        fonts: HashMap::new(),
        fonts_by_id: HashMap::new(),
        last_font: None,
        color_spaces: HashMap::new(),
        last_cs: None,
        patterns: HashMap::new(),
        last_pattern: None,
        ext_gstates: HashMap::new(),
        last_gs: None,
        any_clipped: false,
        subpaths: Default::default(),
        codes_scratch: Vec::new(),
        inventory_fields: !records,
        sidecar_operands,
        text_operands: TextOperands::default(),
        sequences: Vec::new(),
        state_violation: None,
        unread: Vec::new(),
        stream_syntax_defects: HashMap::new(),
        sequence_count: 0,
        lenient: !strict_parent_tree,
        invalid_colours: Vec::new(),
        invalid_colour_count: 0,
        reading: Some(reading),
        share,
        functions: &reading.functions,
    };
    if let Some(reason) = resources_error {
        walker.leave_out(reason, false);
    }
    if !complete {
        walker.leave_out(error(DAMAGED_DATA), false);
    }
    let resources_owner = inherited_resources_owner(doc, page);
    match walker.walk(
        &bytes,
        &resources,
        resources_owner,
        key,
        None,
        State::new(hooks),
        &[],
        0,
    ) {
        // What was read before a limit was reached stays.
        Err(reason) if walker.lenient => walker.leave_out(reason, false),
        Err(_) if walker.state_violation.is_some() => {}
        result => result?,
    }
    if walker.color_work > MAX_COLOR_WORK {
        walker.leave_out(error("colour function limit"), false);
    }
    if let Some(share) = share {
        share.add_work(page_budget::work(0, walker.operations));
        share.add_extra(walker.clip_bytes.get());
    }
    let mut annotations = Vec::new();
    if let Ok(annots) = page_dict.get(b"Annots") {
        if let Ok(arr) = resolve(doc, annots).and_then(|o| o.as_array().map_err(error)) {
            for annotation in arr {
                if annotations.len() >= MAX_ITEMS {
                    return Err(error("annotation item limit"));
                }
                // A reference to an object that is missing or could not be read is null (ISO 32000
                // 7.3.10): no annotation, not a page whose content cannot be analysed.
                let Ok(d) = dict(doc, annotation) else {
                    continue;
                };
                // Likewise, an annotation lacking a valid 4-number /Rect (ISO 32000-1, 12.5.2)
                // must not abort page content walking and discard text/path leaves.
                let Ok(bounds) = d
                    .get(b"Rect")
                    .map_err(error)
                    .and_then(|r| numbers::<4>(doc, r))
                else {
                    continue;
                };
                let normalized = [
                    bounds[0].min(bounds[2]),
                    bounds[1].min(bounds[3]),
                    bounds[0].max(bounds[2]),
                    bounds[1].max(bounds[3]),
                ];
                let key = d.get_opt(b"StructParent").and_then(|o| o.as_i64().ok());
                annotations.push(json!({"id":object_id(annotation),"subtype":name(d,b"Subtype"),"bounds":normalized,"ownerId":key.and_then(|k|parents.get(&k)).and_then(object_id),"flags":d.get_opt(b"F").and_then(|o|o.as_i64().ok()),"geometryKind":"annotation-rect"}));
            }
        }
    }
    if walker.any_clipped {
        walker
            .limitations
            .insert("Geometric bounds do not apply clipping intersections or soft masks.".into());
    }
    let (leaves, records) = if records {
        (Vec::new(), std::mem::take(&mut walker.leaves))
    } else {
        (
            walker
                .leaves
                .iter()
                .map(|r| r.to_value())
                .collect::<Vec<_>>(),
            RecordBatch::default(),
        )
    };
    let (mcid_groups, element_groups) = groups(&leaves, &structure.nodes);
    let artifact_indices = leaves
        .iter()
        .filter(|v| v["artifact"] == true)
        .map(|v| v["index"].clone())
        .collect::<Vec<_>>();
    let unowned_indices = leaves
        .iter()
        .filter(|v| {
            v["kind"] != "form"
                && !v["markedContent"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .any(|m| !m["ownerId"].is_null())
        })
        .map(|v| v["index"].clone())
        .collect::<Vec<_>>();
    let mut limitations = walker.limitations.into_iter().collect::<Vec<_>>();
    limitations.sort();
    let owners = key
        .and_then(|k| parents.get(&k))
        .map(|o| resolve(doc, o))
        .transpose()?
        .and_then(|o| o.as_array().ok())
        .map(|entries| {
            entries
                .iter()
                .enumerate()
                .map(|(mcid, o)| json!({"mcid":mcid,"ownerId":object_id(o)}))
                .collect::<Vec<_>>()
        })
        .unwrap_or_default();
    let clip_shapes: Vec<Value> = walker
        .clip_table
        .into_iter()
        .map(|s| std::rc::Rc::try_unwrap(s).map_or_else(|r| r.value.clone(), |s| s.value))
        .collect();
    let mut inventory = json!({"version":1,"pageIndex":page_index,"pageObjectId":page_id,"page":{"pageIndex":page_index,"pageObjectId":page_id,"mediaBox":media,"cropBox":crop,"rotation":rotation,"userUnit":user_unit},"coordinateSystem":"PDF user space; unrotated left/bottom/right/top; no UserUnit scaling","mediaBox":media,"cropBox":crop,"rotation":rotation,"userUnit":user_unit,"roleMap":structure.role_map,"mcidOwners":owners,"operatorStateViolation":walker.state_violation,"unread":walker.unread,"streamSyntaxDefects":walker.stream_syntax_defects,"invalidColourOperands":walker.invalid_colours,"invalidColourOperandCount":walker.invalid_colour_count,"limitations":limitations,"glyphBoundsComplete":false,"parentTreeError":parent_tree_error,"structureError":structure_error});
    // The arrays of values are moved in (json! would serialize each into a copy of itself).
    let object = inventory.as_object_mut().expect("an object");
    for (key, values) in [
        ("clipShapes", clip_shapes),
        ("structureNodes", structure.nodes),
        ("structureReferences", structure.references),
        ("mcidGroups", mcid_groups),
        ("structureGroups", element_groups),
        ("contentLeaves", leaves),
        ("markedSequences", walker.sequences),
        ("artifactFragmentIndices", artifact_indices),
        ("unownedFragmentIndices", unowned_indices),
        ("annotations", annotations),
    ] {
        object.insert(key.to_string(), Value::Array(values));
    }
    Ok((inventory, records, walker.text_operands))
}

/// Concatenates `/Contents` array streams per ISO 32000-1, 7.7.3.3 (Table 30):
/// separates adjacent streams with LF when between lexical tokens or after a `%` comment,
/// while preserving split literal strings `(...)`, hex strings `<...>`, and inline-image
/// `BI ... ID ... EI` payloads without injecting corrupting newline bytes.
pub(crate) struct ContentStreamJoiner {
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

    pub(crate) fn push_owned(&mut self, part: Vec<u8>) {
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
    share: Option<&PageShare<'_>>,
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
        part = limit.min(4 * part);
        // A buffer that grows is copied to one of twice the size.
        if !share.need(held + 2 * part as u64) {
            break;
        }
        decoded = stream.plain_content_and_completeness(part);
    }
    share.shrink(held + decoded.as_ref().map_or(0, |(content, _)| content.len()) as u64);
    share.add_work(page_budget::work(size(&decoded, limit), 0));
    decoded
}

/// The content of a page, and whether it is complete.
fn checked_page_content(
    doc: &Document,
    page: ObjectId,
    share: Option<&PageShare<'_>>,
) -> Result<(Vec<u8>, bool), String> {
    fn collect(
        doc: &Document,
        o: &Object,
        (joiner, complete): (&mut ContentStreamJoiner, &mut bool),
        active: &mut HashSet<ObjectId>,
        depth: usize,
        share: Option<&PageShare<'_>>,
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
        collect(doc, contents, into, &mut HashSet::new(), 0, share)?;
    }
    Ok((joiner.into_bytes(), complete))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::hooks::{RulePolicy, WalkerPolicy};

    struct NoCjkHooks;
    impl ScanHooks for NoCjkHooks {
        fn rule_policy(&self) -> RulePolicy {
            RulePolicy {
                disable_cjk_collection_fallback: true,
                ..RulePolicy::default()
            }
        }
    }

    struct HorizontalIdentityVHooks;
    impl ScanHooks for HorizontalIdentityVHooks {
        fn walker_policy(&self) -> WalkerPolicy {
            WalkerPolicy {
                vertical_writing: false,
                cache_namespace: 1,
                ..WalkerPolicy::default()
            }
        }
    }

    struct CustomParentTreeHooks;
    impl ScanHooks for CustomParentTreeHooks {
        fn walker_policy(&self) -> WalkerPolicy {
            WalkerPolicy {
                strict_parent_tree: true,
                cache_namespace: 1,
                ..WalkerPolicy::default()
            }
        }
        fn walker_parent_tree(
            &self,
            doc: &Document,
            parent_tree: &Object,
        ) -> Option<HashMap<i64, Object>> {
            let mut map = HashMap::new();
            lenient_tree(doc, parent_tree, &mut map, &mut HashSet::new(), 0);
            Some(map)
        }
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
            encode_object(object, &mut direct);
            crate::leafcode::encode(&object_json(object), &mut via);
            assert_eq!(direct, via, "{object:?}");
        }
        let (mut direct, mut via) = (Vec::new(), Vec::new());
        encode_objects(&objects, &mut direct);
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
        assert!(
            font_widths_with_hooks(&doc, &resources, Some("F1"), &NoCjkHooks)
                .unwrap()
                .is_none()
        );
    }
    /// Three pages with marked content owned through a ParentTree whose two kids hold keys 0
    /// and 1, and 1 again with 2 when `duplicate` (a tree that cannot be read whole).
    fn owned_pages(duplicate: bool) -> (Document, Vec<ObjectId>) {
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
        (doc, pages)
    }
    #[test]
    fn fonts_read_once_for_the_document_are_read_in_each_policy_namespace() {
        let mut doc = Document::with_version("1.7");
        let descriptor=doc.add_object(dictionary!{"Type"=>"FontDescriptor","FontName"=>"Mincho","Ascent"=>880,"Descent"=>-120,"Flags"=>4,"FontBBox"=>vec![0.into(),(-120).into(),1000.into(),880.into()],"ItalicAngle"=>0,"StemV"=>80,"CapHeight"=>700});
        let cid=doc.add_object(dictionary!{"Type"=>"Font","Subtype"=>"CIDFontType2","BaseFont"=>"Mincho","CIDSystemInfo"=>dictionary!{"Registry"=>"Adobe","Ordering"=>"Identity","Supplement"=>0},"FontDescriptor"=>descriptor,"DW"=>1000});
        let font=doc.add_object(dictionary!{"Type"=>"Font","Subtype"=>"Type0","BaseFont"=>"Mincho","Encoding"=>"Identity-V","DescendantFonts"=>vec![Object::Reference(cid)]});
        let tree_id = doc.new_object_id();
        let pages:Vec<ObjectId>=(0..2).map(|_|{
            let content=doc.add_object(lopdf::Stream::new(dictionary!{},b"BT /F1 12 Tf 10 50 Td <00010002> Tj ET".to_vec()));
            doc.add_object(dictionary!{"Type"=>"Page","Parent"=>tree_id,"MediaBox"=>vec![0.into(),0.into(),100.into(),100.into()],"Contents"=>content,"Resources"=>dictionary!{"Font"=>dictionary!{"F1"=>font}}})
        }).collect();
        doc.objects.insert(tree_id,Object::Dictionary(dictionary!{"Type"=>"Pages","Kids"=>pages.iter().map(|&p|Object::Reference(p)).collect::<Vec<_>>(),"Count"=>2}));
        let catalog = doc.add_object(dictionary! {"Type"=>"Catalog","Pages"=>tree_id});
        doc.trailer.set("Root", catalog);
        let alt = HorizontalIdentityVHooks;
        let runs = |i: u32, reading: Option<&DocumentReading>, hooks: &dyn ScanHooks| {
            let fresh = DocumentReading::default();
            let records = validator_inventory_records_with_hooks(
                &doc,
                &pages,
                i,
                reading.unwrap_or(&fresh),
                hooks,
            )
            .unwrap()
            .1;
            records
                .iter()
                .map(Record::to_value)
                .find(|l| l["kind"] == "text")
                .map(|l| l["textRuns"].clone())
                .unwrap()
        };
        let std_runs = [runs(0, None, &DEFAULT_HOOKS), runs(1, None, &DEFAULT_HOOKS)];
        let alt_runs = [runs(0, None, &alt), runs(1, None, &alt)];
        assert_ne!(std_runs, alt_runs);
        for first_alt in [false, true] {
            let reading = DocumentReading::default();
            for use_alt in [first_alt, !first_alt] {
                let h: &dyn ScanHooks = if use_alt { &alt } else { &DEFAULT_HOOKS };
                let expected = if use_alt { &alt_runs } else { &std_runs };
                for i in 0..2 {
                    assert_eq!(
                        runs(i, Some(&reading), h),
                        expected[i as usize],
                        "first_alt {first_alt}, use_alt {use_alt}, page {i}"
                    );
                }
            }
        }
    }
    #[test]
    fn pages_walked_with_a_shared_reading_are_walked_alike() {
        let alt = CustomParentTreeHooks;
        let walk = |doc: &Document,
                    pages: &[ObjectId],
                    i: u32,
                    reading: Option<&DocumentReading>,
                    hooks: &dyn ScanHooks| {
            let fresh = DocumentReading::default();
            let (inventory, records) = validator_inventory_records_with_hooks(
                doc,
                pages,
                i,
                reading.unwrap_or(&fresh),
                hooks,
            )
            .unwrap();
            (
                inventory,
                records.iter().map(Record::to_value).collect::<Vec<_>>(),
            )
        };
        for duplicate in [false, true] {
            let (doc, pages) = owned_pages(duplicate);
            let mut alone = Vec::new();
            for use_alt in [false, true] {
                let h: &dyn ScanHooks = if use_alt { &alt } else { &DEFAULT_HOOKS };
                let reading = DocumentReading::default();
                let pages_alone: Vec<_> = (0..3).map(|i| walk(&doc, &pages, i, None, h)).collect();
                for i in 0..3 {
                    assert_eq!(
                        walk(&doc, &pages, i, Some(&reading), h),
                        pages_alone[i as usize],
                        "duplicate {duplicate}, use_alt {use_alt}, page {i}"
                    );
                }
                alone.push(pages_alone);
            }
            let reading = DocumentReading::default();
            walk(&doc, &pages, 0, Some(&reading), &alt);
            for i in 0..3 {
                assert_eq!(
                    walk(&doc, &pages, i, Some(&reading), &DEFAULT_HOOKS),
                    alone[0][i as usize],
                    "duplicate {duplicate}, page {i} after alternate reading"
                );
            }
            let owner = |w: &(Value, Vec<Value>)| w.1[0]["markedContent"][0]["ownerId"].clone();
            let first = |idx: usize| alone[idx].iter().map(owner).collect::<Vec<_>>();
            assert!(first(0).iter().all(|o| !o.is_null()), "{:?}", first(0));
            if duplicate {
                assert_eq!(
                    alone[0][0].0["parentTreeError"],
                    json!("SEMANTIC_PDF_INVALID: duplicate ParentTree key")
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
    fn original_page_keeps_content_appearances_and_inheritance() {
        let source = fixture();
        let pages = source.get_pages().into_values().collect::<Vec<_>>();
        let result = Document::load_mem(&page_pdf(&source, &pages, 0).unwrap()).unwrap();
        let selected = result.get_pages()[&1];
        assert_eq!(
            source.get_page_content(pages[0]),
            result.get_page_content(selected)
        );
        assert_eq!(
            result
                .get_dictionary(selected)
                .unwrap()
                .get(b"Annots")
                .unwrap()
                .as_array()
                .unwrap()
                .len(),
            3
        );
        assert!(result.catalog().unwrap().has(b"AcroForm"));
        assert!(page_pdf(&source, &pages, 1)
            .unwrap_err()
            .starts_with("MASK_PAGE_INVALID"));
    }
    #[test]
    fn inventory_preserves_mcid_owner_and_never_invents_glyph_bounds() {
        let source = fixture();
        let pages = source.get_pages().into_values().collect::<Vec<_>>();
        let result = inventory(&source, &pages, 0).unwrap();
        assert_eq!(result["annotations"].as_array().unwrap().len(), 3);
        assert!(!result["structureNodes"].as_array().unwrap().is_empty());
        let texts = result["contentLeaves"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|v| v["kind"] == "text")
            .collect::<Vec<_>>();
        assert!(!texts.is_empty());
        assert!(texts.iter().all(|v| v["bounds"].is_null()));
        assert!(texts.iter().any(|v| v["artifact"] == true));
        assert!(result["mcidOwners"]
            .as_array()
            .unwrap()
            .iter()
            .any(|v| !v["ownerId"].is_null()));
        assert_eq!(result["glyphBoundsComplete"], false);
        assert!(result["limitations"]
            .as_array()
            .unwrap()
            .iter()
            .any(|v| v.as_str().unwrap().contains("glyph")));
    }
    #[test]
    fn role_map_chains_and_cycles_are_explicit() {
        let source = fixture();
        let mut structure = Structure {
            doc: &source,
            role_map: HashMap::from([
                ("Custom".into(), "Intermediate".into()),
                ("Intermediate".into(), "P".into()),
            ]),
            nodes: vec![],
            references: vec![],
            active: HashSet::new(),
            visited: HashSet::new(),
        };
        assert_eq!(
            structure.role_chain("Custom").unwrap(),
            ["Custom", "Intermediate", "P"]
        );
        structure.role_map.insert("P".into(), "Custom".into());
        assert!(structure.role_chain("Custom").is_err());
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
        let result = inventory(&doc, &[page], 0).unwrap();
        let leaf = result["contentLeaves"]
            .as_array()
            .unwrap()
            .iter()
            .find(|v| v["kind"] == "path")
            .unwrap();
        assert_eq!(leaf["bounds"], json!([18., 35., 22., 47.]));
        assert_eq!(
            leaf["markedContent"][0]["ownerId"],
            format!("{}:{}", owner.0, owner.1)
        );
        assert_eq!(
            leaf["markedContent"][0]["streamObjectId"],
            format!("{}:{}", form.0, form.1)
        );
        assert_eq!(result["structureNodes"][0]["mappedRole"], "P");
        assert_eq!(
            result["mcidGroups"][0]["bounds"],
            json!([18., 35., 22., 47.])
        );
        assert_eq!(result["mcidGroups"][0]["boundsComplete"], false); // Form clipping is explicit.
    }
    #[test]
    fn malformed_text_or_parent_tree_is_rejected() {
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
        let result = inventory(&doc, &[page], 0).unwrap();
        assert_eq!(
            result["operatorStateViolation"],
            "Operator 'Tj' has operand 1 of the wrong type; expected string"
        );
        let mut map = HashMap::new();
        let bad = dictionary! {"Nums"=>vec![1.into(),Object::Null,1.into(),Object::Null]};
        assert!(tree(&doc, &bad.into(), &mut map, &mut HashMap::new(), 0)
            .unwrap_err()
            .contains("duplicate"));
    }
    #[test]
    fn text_leaves_preserve_font_descriptor_bbox_without_guessing_ink_bounds() {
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
        let result = inventory(&doc, &[page], 0).unwrap();
        let leaf = &result["contentLeaves"][0];
        assert_eq!(leaf["baseFontName"], "Helvetica");
        assert_eq!(leaf["fontBBox"], json!([-166., -225., 1000., 931.]));
        assert_eq!(leaf["fontMetadata"]["metricsSource"], "FontDescriptor");
        assert_eq!(leaf["fontMetadata"]["ascent"], 718.);
        assert_eq!(leaf["fontMetadata"]["fontName"], "Helvetica");
        assert!(leaf["fontMetadata"]["fontWeight"].is_null());
        assert!(leaf["fontMatrix"].is_null());
        assert!(leaf["bounds"].is_null());
        let cid=doc.add_object(dictionary!{"Type"=>"Font","Subtype"=>"CIDFontType2","BaseFont"=>"CustomCID","FontDescriptor"=>descriptor});
        let type0=doc.add_object(dictionary!{"Type"=>"Font","Subtype"=>"Type0","BaseFont"=>"Composite","DescendantFonts"=>vec![Object::Reference(cid)]});
        let resources = dictionary! {"Font"=>dictionary!{"F0"=>type0}};
        let metadata = font_metadata(&doc, &resources, Some("F0")).unwrap();
        assert_eq!(metadata["fontBBox"], json!([-166., -225., 1000., 931.]));
        assert_eq!(metadata["baseFontName"], "Composite");
        assert_eq!(metadata["descendantBaseFontName"], "CustomCID");
        let plain = dictionary! {"Font"=>dictionary!{"F1"=>dictionary!{"Subtype"=>"Type1","BaseFont"=>"Helvetica"}}};
        let metadata = font_metadata(&doc, &plain, Some("F1")).unwrap();
        assert_eq!(metadata["baseFontName"], "Helvetica");
        assert!(metadata["fontBBox"].is_null());
        assert!(metadata["fontMatrix"].is_null());
        assert!(metadata["metricsSource"].is_null());
        // Standard 14 without /Widths: AFM width of 'x' (500) with the descriptor's Ascent/Descent.
        assert_eq!(
            leaf["textBounds"],
            json!([0., 385. - 0.207 * 18., 9., 385. + 0.718 * 18.])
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
    fn unreadable_structure_tree_keeps_validator_content() {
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
        assert!(inventory(&doc, &[page], 0).is_err());
        let result = validator_inventory(&doc, &[page], 0).unwrap();
        assert!(!result["contentLeaves"].as_array().unwrap().is_empty());
        assert!(result["structureError"].is_null());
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
        let right = inventory(&doc, &[page], 0).unwrap()["contentLeaves"][0]["textRuns"][0][2]
            .as_f64()
            .unwrap();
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
        let result = inventory(&doc, &[page], 0).unwrap();
        let leaves = result["contentLeaves"].as_array().unwrap();
        // Descriptor Ascent/Descent, not FontBBox; the trailing space (2.5 + word spacing) moves the cursor.
        assert_eq!(leaves[0]["textBounds"], json!([100., 198., 107.5, 208.]));
        assert_eq!(leaves[0]["textBoundsSource"], "declared-widths");
        assert!(leaves[0]["bounds"].is_null());
        // Second show starts after x + space + Tw = 9.5; its TJ adjustment of -1000 adds 10 between glyphs.
        assert_eq!(
            leaves[1]["textMatrix"],
            json!([1., 0., 0., 1., 109.5, 200.])
        );
        assert_eq!(leaves[1]["textBounds"], json!([109.5, 198., 129.5, 208.]));
        // A TJ array keeps one run per string, as separate content items.
        assert_eq!(
            leaves[1]["textRuns"],
            json!([[109.5, 198., 114.5, 208.], [124.5, 198., 129.5, 208.]])
        );
        // Identity-H: two-byte CIDs, /W list and range forms; word spacing never applies.
        assert_eq!(leaves[2]["textBounds"], json!([0., -2., 10., 8.]));
    }
    #[test]
    fn identity_v_text_follows_vertical_writing_metrics_and_policy() {
        // Default ISO 32000-1 9.7.4.3 vertical writing: DW2 [880 -1000] places each 600-wide
        // glyph centred on the origin; when WalkerPolicy::vertical_writing is false, Identity-V
        // yields zero horizontal advance.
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
        let runs = |doc: &Document, hooks: &dyn ScanHooks| {
            let result = inventory_with_hooks(doc, &[page], 0, hooks).unwrap();
            result["contentLeaves"][0]["textRuns"].clone()
        };
        assert_eq!(
            runs(&doc, &HorizontalIdentityVHooks),
            json!([[100., 198., 100., 208.], [105., 198., 105., 208.]])
        );
        assert_eq!(
            runs(&doc, &DEFAULT_HOOKS),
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
            runs(&doc, &DEFAULT_HOOKS),
            json!([[97., 191., 103., 201.], [97., 187., 103., 197.]])
        );
        // A damaged /W2 entry ends the list: CID 5 keeps the /DW2 metrics.
        doc.get_object_mut(cid)
            .unwrap()
            .as_dict_mut()
            .unwrap()
            .set("W2", vec![5.into(), "x".into()]);
        assert_eq!(
            runs(&doc, &DEFAULT_HOOKS),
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
        let result = inventory(&doc, &[page], 0).unwrap();
        let leaves = result["contentLeaves"].as_array().unwrap();
        assert_eq!(leaves[0]["textBounds"], json!([0., -2., 2.5, 8.]));
        assert_eq!(leaves[1]["textBounds"], json!([2.5, -2., 12.5, 8.]));
        assert_eq!(leaves[2]["textBounds"], json!([0., 50., 0.71, 60.]));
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
        let result = inventory(&doc, &[page], 0).unwrap();
        let leaves = result["contentLeaves"].as_array().unwrap();
        let runs = leaves[0]["textRuns"].as_array().unwrap();
        for run in runs {
            assert_eq!(run[1].as_f64(), Some(176.6));
        }
        assert_eq!(leaves[1]["bounds"], json!([0., 0., 100., 75.]));
    }
    #[test]
    fn path_operators_and_curves_are_written_as_json_arrays() {
        let mut doc = fixture();
        let page = doc.get_pages()[&1];
        let content = doc.add_object(lopdf::Stream::new(
            Dictionary::new(),
            b"2 0 0 2 0 0 cm 10 20 m 30 40 l 1 2 3 4 5 6 c 7 8 9 10 v h 0 0 5 5 re B".to_vec(),
        ));
        doc.get_object_mut(page)
            .unwrap()
            .as_dict_mut()
            .unwrap()
            .set("Contents", content);
        let result = inventory(&doc, &[page], 0).unwrap();
        let leaf = &result["contentLeaves"][0];
        assert_eq!(
            leaf["rasterPath"],
            json!([
                ["m", 10., 20.],
                ["l", 30., 40.],
                ["c", 1., 2., 3., 4., 5., 6.],
                ["c", 5., 6., 7., 8., 9., 10.],
                ["h"],
                ["m", 0., 0.],
                ["l", 5., 0.],
                ["l", 5., 5.],
                ["l", 0., 5.],
                ["h"]
            ])
        );
        assert_eq!(
            leaf["strokeCurves"],
            json!([
                [
                    [20., 40.],
                    [60., 80.],
                    [[2., 4.], [6., 8.], [10., 12.]],
                    [[10., 12.], [14., 16.], [18., 20.]]
                ],
                [[0., 0.], [10., 0.], [10., 10.], [0., 10.]]
            ])
        );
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
        let result = inventory(&doc, &[page], 0).unwrap();
        let leaves = result["contentLeaves"].as_array().unwrap();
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

        let segs = vec![vec![
            Segment::Point([1.0, 2.0]),
            Segment::Cubic([[3.0, 4.0], [5.0, 6.0], [7.0, 8.0]]),
        ]];
        a.clear();
        b.clear();
        encode_stroke_curves(&segs, &mut a);
        crate::leafcode::encode_serialize(&segs, &mut b);
        assert_eq!(a, b);

        let ops = vec![
            PathOp::Move([0.0, 1.0]),
            PathOp::Line([2.0, 3.0]),
            PathOp::Curve([1.0, 2.0, 3.0, 4.0, 5.0, 6.0]),
            PathOp::Close,
        ];
        a.clear();
        b.clear();
        encode_path_ops(&ops, &mut a);
        crate::leafcode::encode_serialize(&ops, &mut b);
        assert_eq!(a, b);

        let closed = vec![true, false];
        a.clear();
        b.clear();
        encode_fill_shape(&subpaths, &closed, true, &mut a);
        crate::leafcode::encode(
            &json!({"points": &subpaths, "closed": [true, true]}),
            &mut b,
        );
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

        let flips = Some(vec![[true, false], [false, true]]);
        a.clear();
        b.clear();
        encode_opt_flips(flips.as_deref(), &mut a);
        crate::leafcode::encode_serialize(&flips, &mut b);
        assert_eq!(a, b);

        let origins = Some(vec![vec![0.0, 12.5], vec![]]);
        a.clear();
        b.clear();
        encode_opt_f64_runs(origins.as_deref(), &mut a);
        crate::leafcode::encode_serialize(&origins, &mut b);
        assert_eq!(a, b);

        // Verify direct `encode_inline_image` matches `inline_image_dict` + `object_json` + `hex` bit-for-bit.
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
        let mut expanded = inline_image_dict(&raw_dict);
        expanded.set("ColorSpace", Object::Name(b"DeviceRGB".to_vec()));
        let expected_val = json!({"dict": object_json(&Object::Dictionary(expanded)), "data": hex(&[0x01, 0xab, 0xff])});
        a.clear();
        b.clear();
        encode_inline_image(
            &raw_dict,
            &resources,
            &doc,
            &[0x01, 0xab, 0xff],
            false,
            &mut a,
        );
        crate::leafcode::encode(&expected_val, &mut b);
        assert_eq!(a, b);
        let mut compact_a = Vec::new();
        encode_inline_image(
            &raw_dict,
            &resources,
            &doc,
            &[0x01, 0xab, 0xff],
            true,
            &mut compact_a,
        );
        assert_eq!(
            crate::leafcode::decode(&mut compact_a.as_slice()),
            expected_val
        );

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
                false,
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
                        false,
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
    fn validator_walk_preserves_leaves_across_unmatched_q_and_emc() {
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
        // Strict inventory still rejects unmatched Q.
        assert!(inventory(&doc, &[page], 0).is_err());
        // Lenient validator mode preserves all three painted paths before and after stray Q/EMC.
        let val = validator_inventory(&doc, &[page], 0).unwrap();
        let paths: Vec<_> = val["contentLeaves"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|v| v["kind"] == "path")
            .collect();
        assert_eq!(paths.len(), 3);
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
