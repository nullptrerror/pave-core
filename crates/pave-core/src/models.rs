// Copyright 2026 Matias Miranda Noriega (NullPtrError)
// SPDX-License-Identifier: MPL-2.0

use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ScanReport {
    pub schema_version: String,
    pub detail: String,
    pub document: DocumentInfo,
    pub scan: ScanInfo,
    pub results: StandardResults,
    pub issues: Vec<IssueGroup>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DocumentInfo {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub path: Option<String>,
    pub file_name: String,
    pub pages: usize,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub size_bytes: Option<u64>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ScanInfo {
    pub status: String,
    /// Whether every check could be finished. `errors` says what was not checked, and an issue with
    /// the status `not-checked` which standards that is about.
    pub engine_completed: bool,
    pub duration_seconds: f64,
    #[serde(skip_serializing_if = "Vec::is_empty", default)]
    pub errors: Vec<String>,
    /// Optional extension diagnostics populated by `ScanHooks::post_report`.
    #[serde(flatten, default, skip_serializing_if = "BTreeMap::is_empty")]
    pub extensions: BTreeMap<String, serde_json::Value>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct StandardResults {
    /// The part of PDF/UA that `pdfua` is about: 2 if the metadata of the file names it. Left out
    /// of the JSON report for part 1.
    #[serde(skip_serializing_if = "is_part_1", default = "part_1")]
    pub pdfua_part: u32,
    pub pdfua: StandardSummary,
    pub wcag: StandardSummary,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub quality: Option<StandardSummary>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct StandardSummary {
    /// `failed`, `not-checked`, `warning`, or `passed`: the first of them that a finding has.
    pub status: String,
    /// The version of the standard that the result is about, and the level, for WCAG.
    #[serde(skip_serializing_if = "Option::is_none", default)]
    pub version: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none", default)]
    pub level: Option<String>,
    pub counts: SummaryCounts,
    /// Which success criteria of WCAG the scan looked at.
    #[serde(skip_serializing_if = "Option::is_none", default)]
    pub coverage: Option<crate::wcag::Coverage>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SummaryCounts {
    pub passed: usize,
    pub warned: usize,
    pub failed: usize,
    /// Findings that say that something could not be checked.
    #[serde(skip_serializing_if = "is_zero", default)]
    pub not_checked: usize,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct IssueGroup {
    pub id: String,
    pub caption: String,
    /// `failed`, `warning`, or `not-checked`, which is no fault of the document for all we know.
    pub status: String,
    pub standards: Vec<String>,
    /// Standards clauses behind the rule (see [`crate::issues`]).
    #[serde(skip_serializing_if = "Vec::is_empty", default)]
    pub references: Vec<String>,
    pub occurrence_count: usize,
    #[serde(skip_serializing_if = "BTreeMap::is_empty", default)]
    pub pages: BTreeMap<String, usize>,
    /// Findings without a page (document-level occurrences).
    #[serde(skip_serializing_if = "is_zero", default)]
    pub document_occurrences: usize,
    /// The distinct places found, in order. A report lists at most a million for all issues
    /// together; `occurrence_count` and `pages` count every finding.
    pub occurrences: Vec<Occurrence>,
}

fn is_zero(value: &usize) -> bool {
    *value == 0
}

fn is_part_1(part: &u32) -> bool {
    *part == 1
}

fn part_1() -> u32 {
    1
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Occurrence {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub page_number: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub bounds: Option<Bounds>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub context: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub snippet: Option<Box<ElementSnippet>>,
    /// The structure element that the finding is about.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub element: Option<Box<ElementPlace>>,
    /// Its index until the report is written.
    #[serde(skip)]
    pub(crate) element_index: Option<u32>,
}

/// Which structure element a finding is about, and where the rest of it is.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ElementPlace {
    /// The types from the root of the structure tree to the element, each with its number among the
    /// kids of the same type if there are several: `Document/Table[2]/TR[5]`. Of a longer path, only
    /// the last eight types, after `...`.
    pub path: String,
    /// The number of its object. Only an element that is no object of its own has none.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub object_number: Option<u32>,
    /// How many pages it is on, if there are several.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub page_count: Option<u32>,
    /// The pages apart from that of the finding. Not all of them if there are many.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub other_pages: Vec<PagePlace>,
}

/// Where something is on a page.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PagePlace {
    pub page_number: u32,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub bounds: Option<Bounds>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ElementSnippet {
    pub kind: String, // "path" | "image" | "text"
    #[serde(skip_serializing_if = "Option::is_none")]
    pub svg: Option<String>,
    /// The image as a `data:` URL, if it is a JPEG. Only at the first of its places, and only as long
    /// as the images of a report have at most 12 MiB together.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub image_data: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub text: Option<String>,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Bounds {
    pub left: f64,
    pub bottom: f64,
    pub right: f64,
    pub top: f64,
}

impl Occurrence {
    pub fn document() -> Self {
        Self::at(None, None)
    }
    pub fn page(page_number: u32) -> Self {
        Self::at(Some(page_number), None)
    }
    #[inline(never)]
    pub fn at(page_number: Option<u32>, bounds: Option<Bounds>) -> Self {
        Self {
            page_number,
            bounds,
            context: None,
            snippet: None,
            element: None,
            element_index: None,
        }
    }

    /// The same place, in the structure element `index`.
    #[inline(never)]
    pub(crate) fn in_element(mut self, index: usize) -> Self {
        self.element_index = u32::try_from(index).ok();
        self
    }

    /// The same place, with what a reader has to know to find or fix the problem.
    #[inline(never)]
    pub fn about(mut self, context: String) -> Self {
        self.context = Some(context);
        self
    }
}

/// `text` in quotation marks for a report: on one line, and cut if it is long.
#[inline(never)]
pub fn quoted(text: &str) -> String {
    const LONGEST: usize = 100;
    let mut quoted = String::from("\"");
    let mut length = 0;
    for word in text.split(|c: char| c.is_whitespace() || c.is_control()) {
        if word.is_empty() {
            continue;
        }
        if length >= LONGEST {
            quoted.push_str("...\"");
            return quoted;
        }
        if length > 0 {
            quoted.push(' ');
            length += 1;
        }
        for c in word.chars() {
            if length >= LONGEST {
                quoted.push_str("...\"");
                return quoted;
            }
            quoted.push(c);
            length += 1;
        }
    }
    quoted.push('"');
    quoted
}

impl Bounds {
    pub fn new(left: f64, bottom: f64, right: f64, top: f64) -> Self {
        Self {
            left,
            bottom,
            right,
            top,
        }
    }

    /// Whether all coordinates are numbers that a report can hold.
    pub fn is_finite(&self) -> bool {
        let sides = [self.left, self.bottom, self.right, self.top];
        sides.iter().all(|side| side.is_finite())
    }

    /// The same box with its sides in order.
    pub fn in_order(self) -> Self {
        Self::new(
            self.left.min(self.right),
            self.bottom.min(self.top),
            self.right.max(self.left),
            self.top.max(self.bottom),
        )
    }

    /// The box as a report has it, if it can: with its sides in order and three decimals.
    pub(crate) fn for_report(self) -> Option<Self> {
        let round = |side: f64| {
            let rounded = (side * 1000.0).round() / 1000.0;
            // A huge number stays as it is, and there is no negative zero.
            (if rounded.is_finite() { rounded } else { side }) + 0.0
        };
        self.is_finite().then(|| {
            let b = self.in_order();
            Self::new(round(b.left), round(b.bottom), round(b.right), round(b.top))
        })
    }

    pub fn width(&self) -> f64 {
        (self.right - self.left).abs()
    }

    pub fn height(&self) -> f64 {
        (self.top - self.bottom).abs()
    }
}

#[cfg(not(target_arch = "wasm32"))]
#[inline]
fn write_f64_json(buf: &mut Vec<u8>, value: f64, zmij_buf: &mut zmij::Buffer) {
    if value.is_finite() {
        buf.extend_from_slice(zmij_buf.format_finite(value).as_bytes());
    } else {
        buf.extend_from_slice(b"null");
    }
}

#[cfg(not(target_arch = "wasm32"))]
#[inline(always)]
fn json_escape_mask(w: u64) -> u64 {
    const LO: u64 = 0x0101_0101_0101_0101;
    const HI: u64 = 0x8080_8080_8080_8080;
    const QUOT: u64 = 0x2222_2222_2222_2222;
    const BSLS: u64 = 0x5C5C_5C5C_5C5C_5C5C;
    // For each byte b: if b >= 0x80, (w & HI) has bit 7 = 1; if 0x20 <= b <= 0x7F,
    // (b & 0x7F) + 0x60 is in 0x80..=0xDF (bit 7 = 1, no carry into next lane);
    // only b <= 0x1F leaves bit 7 = 0 in both terms.
    let ctrl = !(w | ((w & !HI) + 0x6060_6060_6060_6060)) & HI;
    let q = w ^ QUOT;
    let b = w ^ BSLS;
    ctrl | (q.wrapping_sub(LO) & !q & HI) | (b.wrapping_sub(LO) & !b & HI)
}

#[cfg(not(target_arch = "wasm32"))]
#[inline(always)]
fn has_json_escape(w: u64) -> bool {
    json_escape_mask(w) != 0
}

#[cfg(not(target_arch = "wasm32"))]
#[inline]
fn escape_json_byte(b: u8) -> Option<[u8; 6]> {
    const HEX: &[u8; 16] = b"0123456789abcdef";
    match b {
        b'"' => Some([b'\\', b'"', 0, 0, 0, 2]),
        b'\\' => Some([b'\\', b'\\', 0, 0, 0, 2]),
        0x08 => Some([b'\\', b'b', 0, 0, 0, 2]),
        0x0C => Some([b'\\', b'f', 0, 0, 0, 2]),
        b'\n' => Some([b'\\', b'n', 0, 0, 0, 2]),
        b'\r' => Some([b'\\', b'r', 0, 0, 0, 2]),
        b'\t' => Some([b'\\', b't', 0, 0, 0, 2]),
        0x00..=0x1F => Some([
            b'\\',
            b'u',
            b'0',
            b'0',
            HEX[(b >> 4) as usize],
            HEX[(b & 0x0f) as usize],
        ]),
        _ => None,
    }
}

#[cfg(not(target_arch = "wasm32"))]
#[inline]
fn write_json_str(buf: &mut Vec<u8>, s: &str) {
    buf.push(b'"');
    let bytes = s.as_bytes();
    let len = bytes.len();
    let mut start = 0usize;
    let mut i = 0usize;
    while i < len {
        while i + 32 <= len {
            let w0 = u64::from_ne_bytes(bytes[i..i + 8].try_into().unwrap());
            let w1 = u64::from_ne_bytes(bytes[i + 8..i + 16].try_into().unwrap());
            let w2 = u64::from_ne_bytes(bytes[i + 16..i + 24].try_into().unwrap());
            let w3 = u64::from_ne_bytes(bytes[i + 24..i + 32].try_into().unwrap());
            if (json_escape_mask(w0)
                | json_escape_mask(w1)
                | json_escape_mask(w2)
                | json_escape_mask(w3))
                == 0
            {
                i += 32;
            } else {
                break;
            }
        }
        while i + 8 <= len {
            let w = u64::from_ne_bytes(bytes[i..i + 8].try_into().unwrap());
            if !has_json_escape(w) {
                i += 8;
            } else {
                break;
            }
        }
        if i >= len {
            break;
        }
        let b = bytes[i];
        if let Some(esc) = escape_json_byte(b) {
            if start < i {
                buf.extend_from_slice(&bytes[start..i]);
            }
            if b < 0x20 && !matches!(b, 0x08 | 0x0C | b'\n' | b'\r' | b'\t') {
                buf.extend_from_slice(&esc);
            } else {
                buf.extend_from_slice(&esc[..2]);
            }
            start = i + 1;
        }
        i += 1;
    }
    if start < len {
        buf.extend_from_slice(&bytes[start..]);
    }
    buf.push(b'"');
}

#[cfg(not(target_arch = "wasm32"))]
#[inline]
fn write_json_str_to<W: std::io::Write>(out: &mut W, s: &str) -> std::io::Result<()> {
    out.write_all(b"\"")?;
    let bytes = s.as_bytes();
    let len = bytes.len();
    let mut start = 0usize;
    let mut i = 0usize;
    while i < len {
        while i + 32 <= len {
            let w0 = u64::from_ne_bytes(bytes[i..i + 8].try_into().unwrap());
            let w1 = u64::from_ne_bytes(bytes[i + 8..i + 16].try_into().unwrap());
            let w2 = u64::from_ne_bytes(bytes[i + 16..i + 24].try_into().unwrap());
            let w3 = u64::from_ne_bytes(bytes[i + 24..i + 32].try_into().unwrap());
            if (json_escape_mask(w0)
                | json_escape_mask(w1)
                | json_escape_mask(w2)
                | json_escape_mask(w3))
                == 0
            {
                i += 32;
            } else {
                break;
            }
        }
        while i + 8 <= len {
            let w = u64::from_ne_bytes(bytes[i..i + 8].try_into().unwrap());
            if !has_json_escape(w) {
                i += 8;
            } else {
                break;
            }
        }
        if i >= len {
            break;
        }
        let b = bytes[i];
        if let Some(esc) = escape_json_byte(b) {
            if start < i {
                out.write_all(&bytes[start..i])?;
            }
            if b < 0x20 && !matches!(b, 0x08 | 0x0C | b'\n' | b'\r' | b'\t') {
                out.write_all(&esc)?;
            } else {
                out.write_all(&esc[..2])?;
            }
            start = i + 1;
        }
        i += 1;
    }
    if start < len {
        out.write_all(&bytes[start..])?;
    }
    out.write_all(b"\"")
}

#[cfg(not(target_arch = "wasm32"))]
fn write_element(
    buf: &mut Vec<u8>,
    occ: &Occurrence,
    need_comma: bool,
) -> Result<(), serde_json::Error> {
    let Some(element) = &occ.element else {
        return Ok(());
    };
    if need_comma {
        buf.push(b',');
    }
    buf.extend_from_slice(b"\"element\":");
    serde_json::to_writer(buf, element)
}

#[cfg(not(target_arch = "wasm32"))]
fn write_occurrence_streaming<W: std::io::Write>(
    out: &mut W,
    buf: &mut Vec<u8>,
    occ: &Occurrence,
    itoa_buf: &mut itoa::Buffer,
    zmij_buf: &mut zmij::Buffer,
) -> std::io::Result<()> {
    const LONG_STR_BYTES: usize = 256;
    #[inline]
    fn write_field_str<W: std::io::Write>(
        out: &mut W,
        buf: &mut Vec<u8>,
        s: &str,
    ) -> std::io::Result<()> {
        if s.len() > LONG_STR_BYTES {
            if !buf.is_empty() {
                out.write_all(buf)?;
                buf.clear();
            }
            write_json_str_to(out, s)
        } else {
            write_json_str(buf, s);
            Ok(())
        }
    }

    buf.push(b'{');
    let mut need_comma = false;
    if let Some(pg) = occ.page_number {
        buf.extend_from_slice(b"\"pageNumber\":");
        buf.extend_from_slice(itoa_buf.format(pg).as_bytes());
        need_comma = true;
    }
    if let Some(b) = occ.bounds {
        if need_comma {
            buf.push(b',');
        }
        buf.extend_from_slice(b"\"bounds\":{\"left\":");
        write_f64_json(buf, b.left, zmij_buf);
        buf.extend_from_slice(b",\"bottom\":");
        write_f64_json(buf, b.bottom, zmij_buf);
        buf.extend_from_slice(b",\"right\":");
        write_f64_json(buf, b.right, zmij_buf);
        buf.extend_from_slice(b",\"top\":");
        write_f64_json(buf, b.top, zmij_buf);
        buf.push(b'}');
        need_comma = true;
    }
    if let Some(ref ctx) = occ.context {
        if need_comma {
            buf.push(b',');
        }
        buf.extend_from_slice(b"\"context\":");
        write_field_str(out, buf, ctx)?;
        need_comma = true;
    }
    if let Some(ref snip) = occ.snippet {
        if need_comma {
            buf.push(b',');
        }
        buf.extend_from_slice(b"\"snippet\":{\"kind\":");
        write_json_str(buf, &snip.kind);
        if let Some(ref svg) = snip.svg {
            buf.extend_from_slice(b",\"svg\":");
            write_field_str(out, buf, svg)?;
        }
        if let Some(ref img) = snip.image_data {
            buf.extend_from_slice(b",\"imageData\":");
            write_field_str(out, buf, img)?;
        }
        if let Some(ref text) = snip.text {
            buf.extend_from_slice(b",\"text\":");
            write_field_str(out, buf, text)?;
        }
        buf.push(b'}');
        need_comma = true;
    }
    write_element(buf, occ, need_comma)?;
    buf.push(b'}');
    Ok(())
}

#[cfg(not(target_arch = "wasm32"))]
#[inline]
fn write_occurrence_minified(
    buf: &mut Vec<u8>,
    occ: &Occurrence,
    itoa_buf: &mut itoa::Buffer,
    zmij_buf: &mut zmij::Buffer,
) -> Result<(), serde_json::Error> {
    buf.push(b'{');
    let mut need_comma = false;
    if let Some(pg) = occ.page_number {
        buf.extend_from_slice(b"\"pageNumber\":");
        buf.extend_from_slice(itoa_buf.format(pg).as_bytes());
        need_comma = true;
    }
    if let Some(b) = occ.bounds {
        if need_comma {
            buf.push(b',');
        }
        buf.extend_from_slice(b"\"bounds\":{\"left\":");
        write_f64_json(buf, b.left, zmij_buf);
        buf.extend_from_slice(b",\"bottom\":");
        write_f64_json(buf, b.bottom, zmij_buf);
        buf.extend_from_slice(b",\"right\":");
        write_f64_json(buf, b.right, zmij_buf);
        buf.extend_from_slice(b",\"top\":");
        write_f64_json(buf, b.top, zmij_buf);
        buf.push(b'}');
        need_comma = true;
    }
    if let Some(ref ctx) = occ.context {
        if need_comma {
            buf.push(b',');
        }
        buf.extend_from_slice(b"\"context\":");
        write_json_str(buf, ctx);
        need_comma = true;
    }
    if let Some(ref snip) = occ.snippet {
        if need_comma {
            buf.push(b',');
        }
        buf.extend_from_slice(b"\"snippet\":{\"kind\":");
        write_json_str(buf, &snip.kind);
        if let Some(ref svg) = snip.svg {
            buf.extend_from_slice(b",\"svg\":");
            write_json_str(buf, svg);
        }
        if let Some(ref img) = snip.image_data {
            buf.extend_from_slice(b",\"imageData\":");
            write_json_str(buf, img);
        }
        if let Some(ref text) = snip.text {
            buf.extend_from_slice(b",\"text\":");
            write_json_str(buf, text);
        }
        buf.push(b'}');
        need_comma = true;
    }
    write_element(buf, occ, need_comma)?;
    buf.push(b'}');
    Ok(())
}

impl ScanReport {
    /// Serializes this report as JSON to `out`, matching `serde_json::to_writer` /
    /// `serde_json::to_writer_pretty` byte-for-byte. For large minified reports on native
    /// targets, formats `IssueGroup::occurrences` via a fast writer (parallelized across CPU
    /// threads for large groups).
    pub fn write_json<W: std::io::Write>(&self, mut out: W, minify: bool) -> Result<(), String> {
        #[cfg(not(target_arch = "wasm32"))]
        if minify {
            const PAR_THRESHOLD: usize = 2_048;
            const FAST_GROUP_THRESHOLD: usize = 256;
            if self.issues.iter().any(|g| {
                g.occurrences.len() >= FAST_GROUP_THRESHOLD
                    || g.occurrences.iter().take(8).any(|o| o.snippet.is_some())
            }) {
                let threads = std::thread::available_parallelism()
                    .map_or(1, usize::from)
                    .min(16);
                self.write_minified_fast(&mut out, threads, PAR_THRESHOLD)
                    .map_err(|e| e.to_string())?;
                return out.flush().map_err(|e| e.to_string());
            }
        }
        let serialized = if minify {
            serde_json::to_writer(&mut out, self)
        } else {
            serde_json::to_writer_pretty(&mut out, self)
        };
        serialized.map_err(|e| e.to_string())?;
        out.flush().map_err(|e| e.to_string())
    }

    #[cfg(not(target_arch = "wasm32"))]
    fn write_minified_fast<W: std::io::Write>(
        &self,
        out: &mut W,
        threads: usize,
        par_threshold: usize,
    ) -> std::io::Result<()> {
        use std::sync::atomic::{AtomicUsize, Ordering};
        use std::sync::{mpsc, Mutex};

        const CHUNK_OCCS: usize = 4_096;
        const SEQ_FLUSH_BYTES: usize = 64 * 1024;
        let map_json = |e: serde_json::Error| std::io::Error::other(e.to_string());

        out.write_all(b"{\"schemaVersion\":")?;
        serde_json::to_writer(&mut *out, &self.schema_version).map_err(map_json)?;
        out.write_all(b",\"detail\":")?;
        serde_json::to_writer(&mut *out, &self.detail).map_err(map_json)?;
        out.write_all(b",\"document\":")?;
        serde_json::to_writer(&mut *out, &self.document).map_err(map_json)?;
        out.write_all(b",\"scan\":")?;
        serde_json::to_writer(&mut *out, &self.scan).map_err(map_json)?;
        out.write_all(b",\"results\":")?;
        serde_json::to_writer(&mut *out, &self.results).map_err(map_json)?;
        out.write_all(b",\"issues\":[")?;

        let mut seq_buf = Vec::new();
        let mut seq_itoa = itoa::Buffer::new();
        let mut seq_zmij = zmij::Buffer::new();

        for (gi, group) in self.issues.iter().enumerate() {
            if gi > 0 {
                out.write_all(b",")?;
            }
            let has_large_snippets = group.occurrences.iter().take(8).any(|o| {
                o.snippet
                    .as_ref()
                    .is_some_and(|s| s.image_data.is_some() || s.svg.is_some())
            });
            if group.occurrences.len() < 64 && !has_large_snippets {
                serde_json::to_writer(&mut *out, group).map_err(map_json)?;
                continue;
            }
            out.write_all(b"{\"id\":")?;
            serde_json::to_writer(&mut *out, &group.id).map_err(map_json)?;
            out.write_all(b",\"caption\":")?;
            serde_json::to_writer(&mut *out, &group.caption).map_err(map_json)?;
            out.write_all(b",\"status\":")?;
            serde_json::to_writer(&mut *out, &group.status).map_err(map_json)?;
            out.write_all(b",\"standards\":")?;
            serde_json::to_writer(&mut *out, &group.standards).map_err(map_json)?;
            if !group.references.is_empty() {
                out.write_all(b",\"references\":")?;
                serde_json::to_writer(&mut *out, &group.references).map_err(map_json)?;
            }
            out.write_all(b",\"occurrenceCount\":")?;
            serde_json::to_writer(&mut *out, &group.occurrence_count).map_err(map_json)?;
            if !group.pages.is_empty() {
                out.write_all(b",\"pages\":")?;
                serde_json::to_writer(&mut *out, &group.pages).map_err(map_json)?;
            }
            if group.document_occurrences != 0 {
                out.write_all(b",\"documentOccurrences\":")?;
                serde_json::to_writer(&mut *out, &group.document_occurrences).map_err(map_json)?;
            }
            out.write_all(b",\"occurrences\":[")?;

            let occs = group.occurrences.as_slice();
            if threads < 2 || occs.len() < par_threshold || has_large_snippets {
                seq_buf.clear();
                for (idx, occ) in occs.iter().enumerate() {
                    if idx > 0 {
                        seq_buf.push(b',');
                    }
                    write_occurrence_streaming(
                        &mut *out,
                        &mut seq_buf,
                        occ,
                        &mut seq_itoa,
                        &mut seq_zmij,
                    )?;
                    if seq_buf.len() >= SEQ_FLUSH_BYTES {
                        out.write_all(&seq_buf)?;
                        seq_buf.clear();
                    }
                }
                if !seq_buf.is_empty() {
                    out.write_all(&seq_buf)?;
                    seq_buf.clear();
                }
                out.write_all(b"]}")?;
                continue;
            }

            // Persistent worker pool overlapped with in-order sequential writes to `out`,
            // recycling chunk buffers so multi-hundred-megabyte reports avoid wave barriers
            // and repeated allocation churn.
            let occs = group.occurrences.as_slice();
            let total_chunks = occs.len().div_ceil(CHUNK_OCCS);
            let workers = threads.min(total_chunks);
            let next_chunk = AtomicUsize::new(0);
            let (done_tx, done_rx) =
                mpsc::sync_channel::<(usize, Result<Vec<u8>, serde_json::Error>)>(workers * 2);
            let (recycle_tx, recycle_rx) = mpsc::sync_channel::<Vec<u8>>(workers * 2);
            let recycle_rx = Mutex::new(recycle_rx);

            let write_res: std::io::Result<()> = std::thread::scope(|scope| {
                for _ in 0..workers {
                    let tx = done_tx.clone();
                    let next_chunk = &next_chunk;
                    let recycle_rx = &recycle_rx;
                    scope.spawn(move || {
                        let mut itoa_buf = itoa::Buffer::new();
                        let mut zmij_buf = zmij::Buffer::new();
                        loop {
                            let ci = next_chunk.fetch_add(1, Ordering::Relaxed);
                            if ci >= total_chunks {
                                break;
                            }
                            let start = ci * CHUNK_OCCS;
                            let end = (start + CHUNK_OCCS).min(occs.len());
                            let slice = &occs[start..end];
                            let mut buf = recycle_rx
                                .lock()
                                .ok()
                                .and_then(|rx| rx.try_recv().ok())
                                .unwrap_or_else(|| Vec::with_capacity(slice.len() * 128));
                            buf.clear();
                            let mut err = None;
                            for (idx, occ) in slice.iter().enumerate() {
                                if idx > 0 {
                                    buf.push(b',');
                                }
                                if let Err(e) = write_occurrence_minified(
                                    &mut buf,
                                    occ,
                                    &mut itoa_buf,
                                    &mut zmij_buf,
                                ) {
                                    err = Some(e);
                                    break;
                                }
                            }
                            let payload = match err {
                                Some(e) => Err(e),
                                None => Ok(buf),
                            };
                            if tx.send((ci, payload)).is_err() {
                                break;
                            }
                        }
                    });
                }
                drop(done_tx);

                let mut pending: BTreeMap<usize, Vec<u8>> = BTreeMap::new();
                let mut next_write = 0usize;
                for (ci, res) in done_rx {
                    let buf = res.map_err(map_json)?;
                    pending.insert(ci, buf);
                    while let Some(chunk_buf) = pending.remove(&next_write) {
                        if next_write > 0 {
                            out.write_all(b",")?;
                        }
                        out.write_all(&chunk_buf)?;
                        let _ = recycle_tx.try_send(chunk_buf);
                        next_write += 1;
                    }
                }
                Ok(())
            });
            write_res?;
            out.write_all(b"]}")?;
        }
        out.write_all(b"]}")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn quoted_text_is_one_short_line() {
        assert_eq!(
            quoted(" Annual\r\n\treport\0 2026 "),
            "\"Annual report 2026\""
        );
        assert_eq!(quoted(""), "\"\"");
        let long = "\u{e9}".repeat(100);
        assert_eq!(quoted(&long), format!("\"{long}\""));
        assert_eq!(
            quoted(&format!("{long} and more")),
            format!("\"{long}...\"")
        );
        let words = quoted(&"word ".repeat(1000));
        assert!(words.len() <= 110 && words.ends_with("...\""), "{words}");
    }

    #[test]
    fn write_json_matches_serde_json_byte_for_byte() {
        let mut extensions = BTreeMap::new();
        extensions.insert("note".to_string(), serde_json::json!("ext"));
        let mut pages = BTreeMap::new();
        pages.insert("1".to_string(), 10_000);
        pages.insert("2".to_string(), 7_000);

        let mut occurrences: Vec<Occurrence> = (0..17_000)
            .map(|i| Occurrence {
                page_number: Some((i / 10_000 + 1) as u32),
                bounds: Some(Bounds::new(
                    i as f64 * 0.25,
                    12.5,
                    i as f64 * 0.25 + 10.0,
                    24.75,
                )),
                context: (i % 3 == 0).then(|| format!("ctx \"{}\"", i)),
                snippet: (i % 5 == 0).then(|| {
                    Box::new(ElementSnippet {
                        kind: "text".to_string(),
                        svg: None,
                        image_data: None,
                        text: Some(format!("line\n{i}")),
                    })
                }),
                ..Occurrence::document()
            })
            .collect();
        // Cover special float and optional-field cases through the fast occurrence writer.
        occurrences.extend([
            Occurrence {
                page_number: Some(1),
                bounds: Some(Bounds::new(-0.0, 0.0, f64::NAN, f64::INFINITY)),
                context: None,
                snippet: None,
                ..Occurrence::document()
            },
            Occurrence {
                page_number: Some(2),
                bounds: Some(Bounds::new(f64::NEG_INFINITY, 1e-12, 1e20, -123456.789)),
                context: None,
                snippet: None,
                element: Some(Box::new(ElementPlace {
                    path: "Document/\"P\"[2]".to_string(),
                    object_number: Some(12),
                    page_count: Some(3),
                    other_pages: vec![
                        PagePlace {
                            page_number: 2,
                            bounds: Some(Bounds::new(1.0, 2.5, 3.0, 4.0)),
                        },
                        PagePlace {
                            page_number: 3,
                            bounds: None,
                        },
                    ],
                })),
                ..Occurrence::document()
            },
            Occurrence {
                page_number: Some(2),
                bounds: None,
                context: None,
                snippet: None,
                ..Occurrence::document()
            },
            Occurrence {
                page_number: None,
                bounds: Some(Bounds::new(1.0, 2.0, 3.0, 4.0)),
                context: None,
                snippet: None,
                element: Some(Box::new(ElementPlace {
                    path: "Document/\"P\"[2]".to_string(),
                    object_number: Some(12),
                    page_count: Some(3),
                    other_pages: vec![
                        PagePlace {
                            page_number: 2,
                            bounds: Some(Bounds::new(1.0, 2.5, 3.0, 4.0)),
                        },
                        PagePlace {
                            page_number: 3,
                            bounds: None,
                        },
                    ],
                })),
                ..Occurrence::document()
            },
            Occurrence {
                page_number: Some(1),
                bounds: Some(Bounds::new(0.0, 0.0, 100.0, 100.0)),
                context: Some(
                    (0u8..=0x7f)
                        .map(char::from)
                        .chain(['\u{00e9}', '\u{2028}', '\u{2029}', '\u{4e2d}', '\u{1f600}'])
                        .collect(),
                ),
                snippet: None,
                ..Occurrence::document()
            },
            Occurrence {
                page_number: None,
                bounds: None,
                context: Some(
                    "doc-only \"quoted\" \\path\\ \x08\x0c\n\r\t\x00\x1f/slash".to_string(),
                ),
                snippet: None,
                ..Occurrence::document()
            },
            Occurrence {
                page_number: Some(1),
                bounds: Some(Bounds::new(0.0, 0.0, 100.0, 100.0)),
                context: Some("plain-ascii/utf8-\u{00e9}-\u{4e2d}".to_string()),
                snippet: Some(Box::new(ElementSnippet {
                    kind: "image".to_string(),
                    svg: Some("<svg viewBox=\"0 0 1 1\"/>".to_string()),
                    image_data: Some("data:image/jpeg;base64,AAAA/9j/4AAQSkZJRgABAQ==".repeat(200)),
                    text: Some("tab\tctrl\x07slash\\quote\"".to_string()),
                })),
                ..Occurrence::document()
            },
            Occurrence::document(),
        ]);

        let medium_occs: Vec<Occurrence> = (0..300)
            .map(|i| Occurrence {
                page_number: Some(1),
                bounds: Some(Bounds::new(1.0, 2.0, 3.0 + i as f64, 4.0)),
                context: Some(format!("Contrast ratio {i}.00:1 (minimum 4.5:1)")),
                snippet: None,
                ..Occurrence::document()
            })
            .collect();

        let report = ScanReport {
            schema_version: "2.0".to_string(),
            detail: "compact".to_string(),
            document: DocumentInfo {
                path: Some("C:\\docs\\sample.pdf".to_string()),
                file_name: "sample.pdf".to_string(),
                pages: 2,
                size_bytes: Some(12345),
            },
            scan: ScanInfo {
                status: "completed".to_string(),
                engine_completed: true,
                duration_seconds: 0.125,
                errors: vec!["minor".to_string()],
                extensions,
            },
            results: StandardResults {
                pdfua_part: 1,
                pdfua: StandardSummary {
                    status: "failed".to_string(),
                    version: None,
                    level: None,
                    counts: SummaryCounts {
                        passed: 10,
                        warned: 1,
                        failed: 17_001,
                        not_checked: 0,
                    },
                    coverage: None,
                },
                wcag: StandardSummary {
                    status: "failed".to_string(),
                    version: None,
                    level: None,
                    counts: SummaryCounts {
                        passed: 10,
                        warned: 1,
                        failed: 17_001,
                        not_checked: 0,
                    },
                    coverage: None,
                },
                quality: Some(StandardSummary {
                    status: "passed".to_string(),
                    version: None,
                    level: None,
                    counts: SummaryCounts {
                        passed: 4,
                        warned: 0,
                        failed: 0,
                        not_checked: 0,
                    },
                    coverage: None,
                }),
            },
            issues: vec![
                IssueGroup {
                    id: "small/one".to_string(),
                    caption: "Small \"issue\"".to_string(),
                    status: "failed".to_string(),
                    standards: vec!["pdfua".to_string()],
                    references: vec!["Matterhorn 01-005".to_string()],
                    occurrence_count: 1,
                    pages: BTreeMap::new(),
                    document_occurrences: 1,
                    occurrences: vec![Occurrence::document()],
                },
                IssueGroup {
                    id: "medium/context".to_string(),
                    caption: "Medium issue".to_string(),
                    status: "warning".to_string(),
                    standards: vec!["wcag".to_string()],
                    references: vec!["Matterhorn 01-005".to_string()],
                    occurrence_count: medium_occs.len(),
                    pages: BTreeMap::new(),
                    document_occurrences: 0,
                    occurrences: medium_occs,
                },
                IssueGroup {
                    id: "snippet/images".to_string(),
                    caption: "Image snippets".to_string(),
                    status: "failed".to_string(),
                    standards: vec!["pdfua".to_string()],
                    references: vec!["Matterhorn 01-005".to_string()],
                    occurrence_count: 3,
                    pages: BTreeMap::new(),
                    document_occurrences: 0,
                    occurrences: vec![
                        Occurrence {
                            page_number: Some(1),
                            bounds: Some(Bounds::new(1.0, 2.0, 300.0, 400.0)),
                            context: None,
                            snippet: Some(Box::new(ElementSnippet {
                                kind: "image".to_string(),
                                svg: None,
                                image_data: Some(format!(
                                    "data:image/jpeg;base64,{}",
                                    "ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/"
                                        .repeat(120)
                                )),
                                text: None,
                            })),
            ..Occurrence::document()
},
                        Occurrence {
                            page_number: Some(2),
                            bounds: None,
                            context: Some("a".repeat(300) + "\"\\\x00\x1f\n\t\u{4e2d}"),
                            snippet: Some(Box::new(ElementSnippet {
                                kind: "path".to_string(),
                                svg: Some(format!("<svg>{}</svg>", "\"\\<path/>".repeat(60))),
                                image_data: None,
                                text: Some(
                                    (0u8..=0x7f)
                                        .map(char::from)
                                        .chain(['\u{00e9}', '\u{1f600}'])
                                        .collect::<String>()
                                        .repeat(3),
                                ),
                            })),
            ..Occurrence::document()
},
                        Occurrence::document(),
                    ],
                },
                IssueGroup {
                    id: "large/many".to_string(),
                    caption: "Large issue".to_string(),
                    status: "failed".to_string(),
                    standards: vec!["pdfua".to_string(), "wcag".to_string()],
                    references: vec!["Matterhorn 01-005".to_string()],
                    occurrence_count: 17_000,
                    pages,
                    document_occurrences: 0,
                    occurrences,
                },
            ],
        };

        let expected = serde_json::to_vec(&report).unwrap();
        let mut actual = Vec::new();
        report.write_json(&mut actual, true).unwrap();
        assert_eq!(actual, expected);

        let expected_pretty = serde_json::to_vec_pretty(&report).unwrap();
        let mut actual_pretty = Vec::new();
        report.write_json(&mut actual_pretty, false).unwrap();
        assert_eq!(actual_pretty, expected_pretty);
    }

    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn swar_has_json_escape_matches_every_byte_and_lane() {
        for lane in 0..8usize {
            for b in 0u8..=255 {
                let mut arr = [b'A'; 8];
                arr[lane] = b;
                let w = u64::from_ne_bytes(arr);
                let expected = b < 0x20 || b == b'"' || b == b'\\';
                assert_eq!(has_json_escape(w), expected, "lane={lane} byte=0x{b:02x}");
            }
        }
    }
}
