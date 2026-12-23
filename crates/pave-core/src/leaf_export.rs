// Copyright 2026 Matias Miranda Noriega (NullPtrError)
// SPDX-License-Identifier: MPL-2.0

//! Clean-room geometric and typographic page-leaf extraction for layout analysis.
//!
//! Exports compact per-page painted content leaves (text runs, vector paths, images, and
//! shadings) with their ISO 32000-1 user-space bounding boxes, inherited page geometry,
//! colour, font metrics, and `/Artifact` marking flags.

use crate::content_model::{self, LeafKind};
use crate::hooks::DefaultHooks;
use crate::pdf_utils::{get_dict_entry, get_rect_resolved};
use crate::rules::contrast::{effective_font_size_pt, is_bold_font, is_drawn_bold};
use lopdf::{Document, Object, ObjectId};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::{HashMap, HashSet};

/// Upper bound on exported leaves per page to keep serialized payloads bounded on dense drawings.
/// [`PageLeaves::leaves_left_out`] counts the others.
pub const MAX_LEAVES_PER_PAGE: usize = 4096;

/// Document-level response containing extracted geometric/typographic page leaves.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PageLeavesDocument {
    pub page_count: usize,
    pub pages: Vec<PageLeaves>,
}

/// Extracted leaves and inherited ISO 32000-1 geometry for a single 0-indexed PDF page.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PageLeaves {
    pub page: usize,
    pub media_box: [f64; 4],
    pub crop_box: [f64; 4],
    pub rotation: i64,
    /// The length of `leaves`.
    pub leaf_count: usize,
    /// How many more leaves the page has. What is painted last is left out.
    pub leaves_left_out: usize,
    pub leaves: Vec<PageLeaf>,
    /// Why parts of the page could not be read.
    #[serde(skip_serializing_if = "Vec::is_empty", default)]
    pub errors: Vec<String>,
}

/// Compact painted content leaf record.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PageLeaf {
    /// Leaf kind: `0` = text, `1` = path, `2` = image, `3` = shading.
    pub k: u8,
    /// Axis-aligned bounding box `[left, bottom, right, top]` in PDF user space.
    pub b: [f64; 4],
    /// `1` when enclosed in an `/Artifact` marked-content sequence, `0` otherwise.
    pub ar: u8,
    /// Effective sRGB fill or stroke colour `[r, g, b]` in `0.0..=1.0`.
    pub c: [f64; 3],
    /// Effective opacity in `0.0..=1.0` (text leaves).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub a: Option<f64>,
    /// Effective font size in PDF points (text leaves).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub fs: Option<f64>,
    /// `1` when font metadata or name indicates bold weight (text leaves).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub bd: Option<u8>,
    /// Trimmed character count (text leaves).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub len: Option<usize>,
    /// `1` when at least 80% of alphabetic characters are uppercase (text leaves).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub up: Option<u8>,
    /// ASCII digit count (text leaves).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub dg: Option<usize>,
    /// `1` when text begins with a common list bullet marker (text leaves).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub bl: Option<u8>,
    /// `1` when path is stroked (non-text leaves).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub st: Option<u8>,
    /// `1` when path is filled (non-text leaves).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub fl: Option<u8>,
}

/// Loads a PDF from raw bytes and extracts compact geometric/typographic page leaves.
///
/// - When `explicit_pages` is `Some(indices)`, extracts those 0-indexed pages (ignoring out-of-range).
/// - Otherwise, when `max_pages` is `Some(cap)`, selects up to `cap` evenly stratified pages.
/// - Otherwise extracts all pages in order.
pub fn extract_page_leaves(
    bytes: &[u8],
    max_pages: Option<usize>,
    explicit_pages: Option<&[usize]>,
) -> Result<PageLeavesDocument, String> {
    let doc = crate::pdf_utils::load_document_bounded(bytes)
        .map_err(|e| format!("The file cannot be read as a PDF: {e}"))?;
    crate::context::catalog_of(&doc)?;
    Ok(extract_document_page_leaves(
        &doc,
        max_pages,
        explicit_pages,
    ))
}

/// Extracts compact geometric/typographic page leaves from an already-loaded `lopdf::Document`.
pub fn extract_document_page_leaves(
    doc: &Document,
    max_pages: Option<usize>,
    explicit_pages: Option<&[usize]>,
) -> PageLeavesDocument {
    let all_page_ids: Vec<ObjectId> = doc.get_pages().into_values().collect();
    let total = all_page_ids.len();
    let selected = select_pages(total, max_pages, explicit_pages);
    let sel_ids: Vec<ObjectId> = selected.iter().map(|&p| all_page_ids[p]).collect();
    let empty_fail: HashMap<ObjectId, String> = HashMap::new();
    let loaded = content_model::load_with_hooks(doc, &sel_ids, &empty_fail, &DefaultHooks);

    let mut pages = Vec::with_capacity(loaded.len());
    for (&orig_page, pc) in selected.iter().zip(loaded.iter()) {
        let (media_box, crop_box, rotation) = inherited_page_geom(doc, all_page_ids[orig_page]);
        let mut leaves = Vec::new();
        let mut leaves_left_out = 0;
        let mut export = |leaf: PageLeaf| {
            if leaves.len() < MAX_LEAVES_PER_PAGE {
                leaves.push(leaf);
            } else {
                leaves_left_out += 1;
            }
        };
        for leaf in &pc.leaves {
            if leaf.raw["ocHidden"] == true || leaf.raw["clipNull"] == true {
                continue;
            }
            match leaf.kind {
                LeafKind::Form => continue,
                LeafKind::Text => {
                    let render_mode = leaf.raw["renderMode"].as_i64().unwrap_or(0);
                    if matches!(render_mode, 3 | 7) {
                        continue;
                    }
                    let pt_size = (effective_font_size_pt(leaf) * 100.0).round() / 100.0;
                    let bold = is_bold_font(doc, leaf) || is_drawn_bold(leaf, pt_size);
                    let color = rgb_vec(&leaf.raw["fillColor"]);
                    let alpha =
                        (leaf.raw["fillAlpha"].as_f64().unwrap_or(1.0) * 100.0).round() / 100.0;
                    for i in 0..leaf.rects.len() {
                        let Some(r) = leaf.rects[i] else { continue };
                        let text: String = leaf
                            .strings
                            .get(i)
                            .into_iter()
                            .flatten()
                            .filter_map(|g| g.text.as_deref())
                            .collect();
                        let trimmed = text.trim();
                        if trimmed.is_empty() {
                            continue;
                        }
                        let alpha_chars = trimmed.chars().filter(|c| c.is_alphabetic()).count();
                        let upper_chars = trimmed.chars().filter(|c| c.is_uppercase()).count();
                        let digit_chars = trimmed.chars().filter(|c| c.is_ascii_digit()).count();
                        let is_upper = alpha_chars > 0 && upper_chars * 10 >= alpha_chars * 8;
                        let first_char = trimmed.chars().next().unwrap_or(' ');
                        let is_bullet = matches!(
                            first_char,
                            '\u{2022}'
                                | '\u{25E6}'
                                | '\u{25AA}'
                                | '\u{25AB}'
                                | '-'
                                | '*'
                                | '\u{2013}'
                        );
                        export(PageLeaf {
                            k: 0,
                            b: [
                                r.left.min(r.right),
                                r.bottom.min(r.top),
                                r.left.max(r.right),
                                r.bottom.max(r.top),
                            ],
                            ar: u8::from(leaf.artifact),
                            c: color,
                            a: Some(alpha),
                            fs: Some(pt_size),
                            bd: Some(u8::from(bold)),
                            len: Some(trimmed.chars().count()),
                            up: Some(u8::from(is_upper)),
                            dg: Some(digit_chars),
                            bl: Some(u8::from(is_bullet)),
                            st: None,
                            fl: None,
                        });
                    }
                }
                LeafKind::Path | LeafKind::Image | LeafKind::Shading => {
                    let Some(r) = leaf.rects.first().copied().flatten() else {
                        continue;
                    };
                    let (l, b, ri, t) = (
                        r.left.min(r.right),
                        r.bottom.min(r.top),
                        r.left.max(r.right),
                        r.bottom.max(r.top),
                    );
                    if ri <= l && t <= b {
                        continue;
                    }
                    let k = match leaf.kind {
                        LeafKind::Path => 1,
                        LeafKind::Image => 2,
                        _ => 3,
                    };
                    let stroked = leaf.raw["stroked"] == true;
                    let filled = leaf
                        .operator
                        .as_deref()
                        .is_some_and(|op| matches!(op, "f" | "F" | "f*" | "B" | "B*" | "b" | "b*"));
                    let color = if filled || k != 1 {
                        rgb_vec(&leaf.raw["fillColor"])
                    } else {
                        rgb_vec(&leaf.raw["strokeColor"])
                    };
                    export(PageLeaf {
                        k,
                        b: [l, b, ri, t],
                        ar: u8::from(leaf.artifact),
                        c: color,
                        a: None,
                        fs: None,
                        bd: None,
                        len: None,
                        up: None,
                        dg: None,
                        bl: None,
                        st: Some(u8::from(stroked)),
                        fl: Some(u8::from(filled)),
                    });
                }
            }
        }
        let leaf_count = leaves.len();
        pages.push(PageLeaves {
            page: orig_page,
            media_box,
            crop_box,
            rotation,
            leaf_count,
            leaves_left_out,
            leaves,
            errors: pc.unread.clone(),
        });
    }

    PageLeavesDocument {
        page_count: total,
        pages,
    }
}

fn select_pages(total: usize, max_pages: Option<usize>, explicit: Option<&[usize]>) -> Vec<usize> {
    if let Some(list) = explicit {
        return list.iter().copied().filter(|&p| p < total).collect();
    }
    match max_pages {
        Some(cap) if cap < total => {
            if cap == 0 {
                return Vec::new();
            }
            if cap == 1 {
                return vec![0];
            }
            let mut out = Vec::with_capacity(cap);
            for k in 0..cap {
                let idx = (k * (total - 1)) / (cap - 1);
                if out.last() != Some(&idx) {
                    out.push(idx);
                }
            }
            out
        }
        _ => (0..total).collect(),
    }
}

fn inherited_page_geom(doc: &Document, page_id: ObjectId) -> ([f64; 4], [f64; 4], i64) {
    let mut media: Option<[f64; 4]> = None;
    let mut crop: Option<[f64; 4]> = None;
    let mut rotate: Option<i64> = None;
    let mut cur = page_id;
    let mut seen = HashSet::new();
    while seen.insert(cur) && seen.len() < 4096 {
        let Ok(dict) = doc.get_dictionary(cur) else {
            break;
        };
        if media.is_none() {
            media = dict
                .get(b"MediaBox")
                .ok()
                .and_then(|o| get_rect_resolved(doc, o));
        }
        if crop.is_none() {
            crop = dict
                .get(b"CropBox")
                .ok()
                .and_then(|o| get_rect_resolved(doc, o));
        }
        if rotate.is_none() {
            rotate = get_dict_entry(doc, dict, b"Rotate").and_then(|o| o.as_i64().ok());
        }
        match dict.get(b"Parent").and_then(Object::as_reference) {
            Ok(parent) => cur = parent,
            Err(_) => break,
        }
    }
    let m = media.unwrap_or([0.0, 0.0, 612.0, 792.0]);
    let c = crop.unwrap_or(m);
    let rot = rotate.unwrap_or(0).rem_euclid(360);
    let norm_rot = if matches!(rot, 0 | 90 | 180 | 270) {
        rot
    } else {
        0
    };
    (m, c, norm_rot)
}

fn rgb_vec(v: &Value) -> [f64; 3] {
    v.as_array()
        .filter(|a| a.len() >= 3)
        .and_then(|a| {
            Some([
                (a[0].as_f64()? * 100.0).round() / 100.0,
                (a[1].as_f64()? * 100.0).round() / 100.0,
                (a[2].as_f64()? * 100.0).round() / 100.0,
            ])
        })
        .unwrap_or([0.0, 0.0, 0.0])
}

#[cfg(test)]
mod tests {
    use super::*;
    use lopdf::{dictionary, Stream};

    /// A document with one page of `content`.
    fn page_of(content: &[u8]) -> Document {
        let mut doc = Document::with_version("1.7");
        let pages_id = doc.new_object_id();
        let font_id = doc.add_object(dictionary! {
            "Type" => "Font",
            "Subtype" => "Type1",
            "BaseFont" => "Helvetica-Bold",
        });
        let content_id = doc.add_object(Stream::new(dictionary! {}, content.to_vec()));
        let page_id = doc.add_object(dictionary! {
            "Type" => "Page",
            "Parent" => pages_id,
            "MediaBox" => vec![0.into(), 0.into(), 612.into(), 792.into()],
            "Resources" => dictionary! { "Font" => dictionary! { "F1" => font_id } },
            "Contents" => content_id,
        });
        doc.objects.insert(
            pages_id,
            Object::Dictionary(dictionary! {
                "Type" => "Pages",
                "Kids" => vec![page_id.into()],
                "Count" => 1,
            }),
        );
        let catalog_id = doc.add_object(dictionary! {
            "Type" => "Catalog",
            "Pages" => pages_id,
        });
        doc.trailer.set("Root", catalog_id);
        doc
    }

    #[test]
    fn extracts_text_and_path_leaves() {
        let doc = page_of(
            b"0.9 0.9 0.9 rg 50 700 400 40 re f 0 0 0 rg BT /F1 18 Tf 60 715 Td (HELLO 2026) Tj ET",
        );
        let extracted = extract_document_page_leaves(&doc, None, None);
        assert_eq!(extracted.page_count, 1);
        assert_eq!(extracted.pages.len(), 1);
        let page = &extracted.pages[0];
        assert_eq!(page.media_box, [0.0, 0.0, 612.0, 792.0]);
        assert!(page.leaves.iter().any(|l| l.k == 1 && l.fl == Some(1)));
        let txt = page
            .leaves
            .iter()
            .find(|l| l.k == 0)
            .expect("text leaf extracted");
        assert_eq!(txt.bd, Some(1));
        assert_eq!(txt.up, Some(1));
        assert_eq!(txt.dg, Some(4));
        assert_eq!(txt.fs, Some(18.0));
    }

    #[test]
    fn an_export_says_what_it_leaves_out() {
        let export = |content: &[u8]| {
            let mut found = extract_document_page_leaves(&page_of(content), None, None);
            found.pages.remove(0)
        };
        for (painted, left_out) in [(MAX_LEAVES_PER_PAGE, 0), (MAX_LEAVES_PER_PAGE + 3, 3)] {
            // What is not visible does not count.
            let content = "0 0 5 5 re f ".repeat(painted) + "BT /F1 9 Tf 3 Tr (hidden) Tj ET";
            let page = export(content.as_bytes());
            assert_eq!(page.leaves.len(), MAX_LEAVES_PER_PAGE);
            assert_eq!(page.leaf_count, MAX_LEAVES_PER_PAGE);
            assert_eq!(page.leaves_left_out, left_out);
            assert!(page.errors.is_empty());
        }
    }

    #[test]
    fn an_export_says_what_could_not_be_read() {
        let mut doc = page_of(b"0 0 5 5 re f");
        let page = doc.get_pages()[&1];
        let broken = Stream::new(
            dictionary! { "Filter" => "Unknown" },
            b"0 0 5 5 re f".to_vec(),
        );
        let broken = doc.add_object(broken);
        doc.get_dictionary_mut(page)
            .unwrap()
            .set("Contents", broken);
        let found = extract_document_page_leaves(&doc, None, None);
        assert!(found.pages[0].leaves.is_empty());
        assert_eq!(
            found.pages[0].errors.len(),
            1,
            "{:?}",
            found.pages[0].errors
        );
    }
}
