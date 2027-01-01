// Copyright 2026 Matias Miranda Noriega (NullPtrError)
// SPDX-License-Identifier: MPL-2.0

//! Font checks (ISO 14289-1, 7.21): embedding, TrueType encoding rules, and Type 2 CID
//! font `/CIDToGIDMap`, evaluated once per font at its first painted text string. The checks
//! that need the font program are in `font_programs`.

use crate::cmap::CMaps;
use crate::collector::IssueCollector;
use crate::content_model::{Leaf, PageContent};
use crate::fasthash::FastSet;
use crate::font_values::FontValues;
use crate::models::{quoted, Occurrence};
use crate::pdf_utils::*;
use crate::rules::font_programs::{check_font_programs, OtherLetters};
use lopdf::{Document, ObjectId};
use std::collections::BTreeMap;
use std::sync::{Arc, OnceLock};

const UA: &[&str] = &["pdfua"];

#[inline]
pub(super) fn invisible(leaf: &Leaf) -> bool {
    leaf.invisible
}

/// What a report calls a font.
pub(super) fn font_label(doc: &Document, font: &lopdf::Dictionary) -> String {
    match get_dict_entry(doc, font, b"BaseFont").and_then(get_name_string) {
        Some(name) => format!("Font {name}"),
        None => "Font without a name".to_string(),
    }
}

/// The place of a finding about a font, with more than the name of the font.
fn with_detail(place: &Occurrence, detail: String) -> Occurrence {
    let label = place.context.as_deref().unwrap_or("Font");
    place.clone().about(format!("{label}: {detail}"))
}

pub fn check_fonts(
    doc: &Document,
    pages: &[PageContent],
    part: u32,
    other_letters: &OnceLock<Vec<OtherLetters>>,
    collector: &mut IssueCollector,
) {
    let values = FontValues::default();
    let mut seen_embedded: FastSet<Arc<str>> = FastSet::default();
    let mut seen_symbolic: FastSet<Arc<str>> = FastSet::default();
    let mut seen_type2: FastSet<Arc<str>> = FastSet::default();
    let mut last_done_font: Option<*const str> = None;
    let mut page_ids: Option<BTreeMap<u32, ObjectId>> = None;
    for page in pages {
        for (_, leaf) in page.texts() {
            if leaf.strings.is_empty() {
                continue;
            }
            let (font, font_dict): (Arc<str>, Option<&lopdf::Dictionary>) = match &leaf.font_object
            {
                Some(id_str) => {
                    let ptr = Arc::as_ptr(id_str);
                    if last_done_font.is_some_and(|p| std::ptr::eq(p, ptr)) {
                        continue;
                    }
                    // Fast path: skip parsing ObjectId and touching lopdf/raw once a font has
                    // already completed every per-font check (99.9%+ of text leaves).
                    if seen_type2.contains(id_str)
                        && seen_symbolic.contains(id_str)
                        && (seen_embedded.contains(id_str) || invisible(leaf))
                    {
                        if seen_embedded.contains(id_str) {
                            last_done_font = Some(ptr);
                        }
                        continue;
                    }
                    let dict = id_str
                        .split_once(':')
                        .and_then(|(n, g)| Some((n.parse().ok()?, g.parse().ok()?)))
                        .and_then(|id: ObjectId| doc.get_object(id).ok())
                        .and_then(|o| get_dict(doc, o));
                    (id_str.clone(), dict)
                }
                None => {
                    let pages_map = page_ids.get_or_insert_with(|| doc.get_pages());
                    let Some(direct) =
                        resolve_direct_font(doc, pages_map.get(&page.page_number).copied(), leaf)
                    else {
                        continue;
                    };
                    let key = Arc::<str>::from(format!(
                        "direct:{:x}",
                        direct as *const lopdf::Dictionary as usize
                    ));
                    (key, Some(direct))
                }
            };
            let check_embedded = !invisible(leaf) && seen_embedded.insert(font.clone());
            let check_symbolic = seen_symbolic.insert(font.clone());
            let check_type2 = seen_type2.insert(font);
            let location = Occurrence {
                context: font_dict.map(|font| font_label(doc, font)),
                ..Occurrence::at(Some(page.page_number), leaf.bounds(0))
            };
            let subtype = leaf.font["subtype"].as_str().unwrap_or_default();

            match font_dict
                .filter(|_| check_embedded)
                .map(|f| font_embedded(doc, f))
            {
                Some(true) => collector.record_pass(UA),
                Some(false) => collector.add_issue(
                    "font-embedding/not-embedded",
                    "Font program is not embedded in the file",
                    "failed",
                    UA,
                    location.clone(),
                ),
                None => {}
            }

            // symbolic-truetype & truetype-encoding (ISO 14289-1, 7.21.6).
            if check_symbolic && subtype == "TrueType" {
                let symbolic = font_dict
                    .and_then(|f| get_dict_entry(doc, f, b"FontDescriptor"))
                    .and_then(|d| get_dict(doc, d))
                    .and_then(|d| get_dict_entry(doc, d, b"Flags"))
                    .and_then(|f| f.as_i64().ok())
                    .is_some_and(|f| f & 4 != 0);
                if symbolic {
                    if font_dict.is_some_and(|f| f.has(b"Encoding")) {
                        collector.add_issue(
                            "symbolic-truetype/has-encoding",
                            "Symbolic TrueType font must not have an /Encoding entry",
                            "failed",
                            UA,
                            location.clone(),
                        );
                    } else {
                        collector.record_pass(UA);
                    }
                }
                let nonsymbolic = font_dict
                    .and_then(|f| get_dict_entry(doc, f, b"FontDescriptor"))
                    .and_then(|d| get_dict(doc, d))
                    .and_then(|d| get_dict_entry(doc, d, b"Flags"))
                    .and_then(|f| f.as_i64().ok())
                    .is_some_and(|f| f & 32 != 0);
                if let Some(font) = font_dict.filter(|_| nonsymbolic) {
                    let standard = |o: &lopdf::Object| {
                        matches!(o.as_name(), Ok(b"MacRomanEncoding" | b"WinAnsiEncoding"))
                    };
                    let mut enc_dict_ref: Option<&lopdf::Dictionary> = None;
                    let valid = match get_dict_entry(doc, font, b"Encoding") {
                        None => Some(false),
                        Some(lopdf::Object::Dictionary(encoding)) => {
                            enc_dict_ref = Some(encoding);
                            Some(
                                get_dict_entry(doc, encoding, b"BaseEncoding")
                                    .is_some_and(standard),
                            )
                        }
                        Some(name @ lopdf::Object::Name(_)) => Some(standard(name)),
                        Some(_) => None,
                    };
                    match valid {
                        Some(true) => collector.record_pass(UA),
                        Some(false) => collector.add_issue(
                            "truetype-encoding/unsupported",
                            "Non-symbolic TrueType font is not based on MacRomanEncoding or WinAnsiEncoding",
                            "failed",
                            UA,
                            location.clone(),
                        ),
                        None => {}
                    }

                    // ISO 14289-1, 7.21.6: Every glyph name in a non-symbolic TrueType font's
                    // /Encoding /Differences array shall be listed in the Adobe Glyph List.
                    if let Some(encoding) = enc_dict_ref {
                        const NAMED: usize = 5;
                        let unlisted: Vec<String> = difference_items(doc, encoding)
                            .filter_map(|item| item.as_name().ok())
                            .map(String::from_utf8_lossy)
                            .filter(|name| !crate::text::is_adobe_glyph_list_name(name))
                            .map(|name| quoted(&name))
                            .collect();
                        if !unlisted.is_empty() {
                            let mut names = unlisted[..unlisted.len().min(NAMED)].join(", ");
                            if unlisted.len() > NAMED {
                                names += &format!(" and {} more", unlisted.len() - NAMED);
                            }
                            collector.add_issue(
                                "truetype-glyph-names/unlisted",
                                "TrueType /Differences array uses glyph names outside the Adobe Glyph List",
                                "failed",
                                UA,
                                with_detail(&location, names),
                            );
                        }
                    }
                }
            }

            // cid-to-gid-map (ISO 14289-1, 7.21.3.2) and Type 0 CMap consistency (7.21.3.1, 7.21.3.3).
            if check_type2 {
                if let Some(font) = font_dict.filter(|_| subtype == "Type0") {
                    check_type0_cmap_consistency(
                        doc,
                        font,
                        &values.cmaps,
                        part,
                        &location,
                        collector,
                    );
                }
            }
            // Only an embedded font has glyphs that the map can lead to (ISO 32000-1, Table 117).
            if let Some(descendant) = font_dict
                .filter(|_| check_type2)
                .and_then(|f| type2_descendant(doc, f))
                .filter(|descendant| font_embedded(doc, descendant))
            {
                let map = get_dict_entry(doc, descendant, b"CIDToGIDMap");
                if matches!(map, Some(lopdf::Object::Stream(_)))
                    || map.and_then(get_name_string).as_deref() == Some("Identity")
                {
                    collector.record_pass(UA);
                } else {
                    collector.add_issue(
                        "cid-to-gid-map/invalid",
                        "Embedded TrueType CID font lacks a usable /CIDToGIDMap (a stream or Identity)",
                        "failed",
                        UA,
                        location,
                    );
                }
            }
        }
    }
    let found = check_font_programs(doc, pages, &values, collector);
    let _ = other_letters.set(found);
}

/// Checks whether a font program is embedded per ISO 14289-1, 7.21.4.1 and ISO 32000-1, 9.9.
/// A Type 3 font is embedded if the fonts that its glyphs use are.
pub fn font_embedded(doc: &Document, font: &lopdf::Dictionary) -> bool {
    is_embedded(doc, font, &mut FastSet::default())
}

/// `seen` holds the fonts that are judged already or being judged. Type 3 fonts can use each other.
fn is_embedded<'a>(
    doc: &'a Document,
    font: &'a lopdf::Dictionary,
    seen: &mut FastSet<*const lopdf::Dictionary>,
) -> bool {
    const MOST_NESTED: usize = 256;
    if seen.len() >= MOST_NESTED || !seen.insert(font) {
        return true;
    }
    match get_dict_entry(doc, font, b"Subtype").and_then(|s| s.as_name().ok()) {
        Some(b"Type3") => get_dict_entry(doc, font, b"Resources")
            .and_then(|r| get_dict(doc, r))
            .and_then(|r| get_dict_entry(doc, r, b"Font"))
            .and_then(|f| get_dict(doc, f))
            .is_none_or(|fonts| {
                fonts
                    .iter()
                    .filter_map(|(_, f)| get_dict(doc, f))
                    .all(|f| is_embedded(doc, f, seen))
            }),
        Some(b"Type0") => get_dict_entry(doc, font, b"DescendantFonts")
            .and_then(|d| get_array(doc, d))
            .and_then(|a| a.first())
            .and_then(|d| get_dict(doc, d))
            .is_some_and(|d| is_embedded(doc, d, seen)),
        _ => get_dict_entry(doc, font, b"FontDescriptor")
            .and_then(|d| get_dict(doc, d))
            .is_some_and(|fd| {
                [&b"FontFile"[..], &b"FontFile2"[..], &b"FontFile3"[..]]
                    .into_iter()
                    .any(|k| matches!(get_dict_entry(doc, fd, k), Some(lopdf::Object::Stream(_))))
            }),
    }
}

/// Resolves a direct (inline) `/Font` resource dictionary for a text leaf whose
/// `/Resources /Font /<name>` entry is a direct dictionary rather than an indirect reference
/// (ISO 32000-1, Table 33 & 9.6).
pub(super) fn resolve_direct_font<'a>(
    doc: &'a Document,
    page_id: Option<ObjectId>,
    leaf: &Leaf,
) -> Option<&'a lopdf::Dictionary> {
    let font_name = leaf.raw["fontName"]
        .as_str()
        .or_else(|| leaf.font["resourceName"].as_str())?;
    let form_resources = leaf.raw["streamObjectId"]
        .as_str()
        .and_then(|s| s.split_once(':'))
        .and_then(|(n, g)| Some((n.parse::<u32>().ok()?, g.parse::<u16>().ok()?)))
        .and_then(|id| doc.get_object(id).ok())
        .and_then(|o| o.as_stream().ok())
        .and_then(|s| s.dict.get_opt(b"Resources"))
        .and_then(|r| get_dict(doc, r));
    let resources = form_resources.or_else(|| {
        let mut node = page_id.and_then(|id| doc.get_dictionary(id).ok());
        for _ in 0..64 {
            let dict = node?;
            if let Some(r) = dict.get_opt(b"Resources").and_then(|r| get_dict(doc, r)) {
                return Some(r);
            }
            node = dict
                .get_opt(b"Parent")
                .and_then(|p| p.as_reference().ok())
                .and_then(|p| doc.get_dictionary(p).ok());
        }
        None
    })?;
    match get_dict_entry(doc, resources, b"Font")
        .and_then(|f| get_dict(doc, f))
        .and_then(|f| f.get(font_name.as_bytes()).ok())
    {
        Some(lopdf::Object::Dictionary(d)) => Some(d),
        _ => None,
    }
}

fn type2_descendant<'a>(
    doc: &'a Document,
    font: &'a lopdf::Dictionary,
) -> Option<&'a lopdf::Dictionary> {
    let descendant = get_dict_entry(doc, font, b"DescendantFonts")
        .and_then(|d| get_array(doc, d))?
        .first()?;
    let descendant = get_dict(doc, descendant)?;
    (get_dict_entry(doc, descendant, b"Subtype")
        .and_then(get_name_string)
        .as_deref()
        == Some("CIDFontType2"))
    .then_some(descendant)
}

/// Returns true iff `name` is one of the predefined CMaps listed in ISO 32000-1:2008,
/// Section 9.7.5.2, Table 118 (`Identity-H`, `Identity-V`, or an Adobe CJK Table 118 CMap).
fn is_table118_predefined_cmap(name: &str) -> bool {
    matches!(name, "Identity-H" | "Identity-V") || crate::cjk::collection(name).is_some()
}

/// Checks ISO 14289-1, 7.21.3.1 (CMap/CIDFont CIDSystemInfo Registry, Ordering, Supplement)
/// and 7.21.3.3 (predefined Table 118 / embedded CMap requirement, `/UseCMap` target, and
/// embedded CMap dictionary `/WMode` vs stream body `/WMode`).
fn check_type0_cmap_consistency(
    doc: &Document,
    font: &lopdf::Dictionary,
    cmaps: &CMaps,
    part: u32,
    location: &Occurrence,
    collector: &mut IssueCollector,
) {
    let Some(encoding) = get_dict_entry(doc, font, b"Encoding") else {
        return;
    };
    let cmap_stream = match encoding {
        lopdf::Object::Stream(stream) => stream,
        lopdf::Object::Name(name) => {
            let cmap_name = String::from_utf8_lossy(name);
            if !is_table118_predefined_cmap(&cmap_name) {
                collector.add_issue(
                    "cmap-embedding/not-embedded",
                    "Font uses a CMap that is neither embedded nor predefined (ISO 32000-1, Table 118)",
                    "failed",
                    UA,
                    with_detail(location, format!("CMap {}", quoted(&cmap_name))),
                );
            } else if let Some((reg, ord, sup)) = crate::cjk::predefined_cid_system_info(&cmap_name)
            {
                check_cid_system_info_compatibility(
                    doc,
                    font,
                    (Some(reg.as_bytes()), Some(ord.as_bytes()), Some(sup)),
                    part,
                    location,
                    collector,
                );
            }
            return;
        }
        _ => return,
    };

    // 7.21.3.3: A CMap shall not reference any other CMap except those listed in
    // ISO 32000-1:2008, 9.7.5.2, Table 118 (both non-Table-118 names and indirect
    // custom CMap stream references are forbidden).
    if let Some(used_obj) = get_dict_entry(doc, &cmap_stream.dict, b"UseCMap") {
        let is_valid_predefined = match used_obj {
            lopdf::Object::Name(used) => {
                is_table118_predefined_cmap(&String::from_utf8_lossy(used))
            }
            lopdf::Object::Null => true,
            _ => false,
        };
        if !is_valid_predefined {
            collector.add_issue(
                "cmap-parent/not-predefined",
                "Embedded CMap builds on another CMap that is not predefined (ISO 32000-1, Table 118)",
                "failed",
                UA,
                match used_obj.as_name() {
                    Ok(name) => {
                        let name = quoted(&String::from_utf8_lossy(name));
                        with_detail(location, format!("builds on {name}"))
                    }
                    Err(_) => location.clone(),
                },
            );
        }
    }

    // 7.21.3.3: Compare stream dict /WMode (default 0) with /WMode N def inside stream data.
    let dict_wmode = get_dict_entry(doc, &cmap_stream.dict, b"WMode")
        .and_then(|o| o.as_i64().ok())
        .unwrap_or(0);
    let cmap = cmaps.embedded(doc, font, b"Encoding");
    if let Some(stream_wmode) = cmap.and_then(|cmap| cmap.writing_mode) {
        if stream_wmode != dict_wmode {
            collector.add_issue(
                "cmap-writing-mode/mismatch",
                "Embedded CMap declares one writing mode in its dictionary and another in its data",
                "failed",
                UA,
                with_detail(
                    location,
                    format!("{dict_wmode} in the dictionary and {stream_wmode} in the data"),
                ),
            );
        }
    }

    // 7.21.3.1: Compare CMap /CIDSystemInfo against descendant CIDFont /CIDSystemInfo.
    let cmap_name = get_dict_entry(doc, &cmap_stream.dict, b"CMapName")
        .and_then(get_name_string)
        .unwrap_or_default();
    if matches!(cmap_name.as_str(), "Identity-H" | "Identity-V") {
        return;
    }
    let Some(cmap_csi) =
        get_dict_entry(doc, &cmap_stream.dict, b"CIDSystemInfo").and_then(|o| get_dict(doc, o))
    else {
        return;
    };
    let cmap_reg = get_dict_entry(doc, cmap_csi, b"Registry").and_then(|o| o.as_str().ok());
    let cmap_ord = get_dict_entry(doc, cmap_csi, b"Ordering").and_then(|o| o.as_str().ok());
    let cmap_sup = get_dict_entry(doc, cmap_csi, b"Supplement").and_then(|o| o.as_i64().ok());
    check_cid_system_info_compatibility(
        doc,
        font,
        (cmap_reg, cmap_ord, cmap_sup),
        part,
        location,
        collector,
    );
}

/// Compares a CMap's `(Registry, Ordering, Supplement)` against the descendant CIDFont's
/// `/CIDSystemInfo` dictionary per ISO 14289-1, 7.21.3.1.
fn check_cid_system_info_compatibility(
    doc: &Document,
    font: &lopdf::Dictionary,
    (cmap_reg, cmap_ord, cmap_sup): (Option<&[u8]>, Option<&[u8]>, Option<i64>),
    part: u32,
    location: &Occurrence,
    collector: &mut IssueCollector,
) {
    let Some(cid_csi) = get_dict_entry(doc, font, b"DescendantFonts")
        .and_then(|d| get_array(doc, d))
        .and_then(|a| a.first())
        .and_then(|d| get_dict(doc, d))
        .and_then(|d| get_dict_entry(doc, d, b"CIDSystemInfo"))
        .and_then(|o| get_dict(doc, o))
    else {
        return;
    };

    let cid_reg = get_dict_entry(doc, cid_csi, b"Registry").and_then(|o| o.as_str().ok());
    let names = |font: Option<&[u8]>, cmap: Option<&[u8]>| {
        let name = |name: Option<&[u8]>| quoted(&String::from_utf8_lossy(name.unwrap_or_default()));
        let (font, cmap) = (name(font), name(cmap));
        with_detail(
            location,
            format!("{font} in the font and {cmap} in the CMap"),
        )
    };
    if cmap_reg.is_some() && cid_reg.is_some() && cmap_reg != cid_reg {
        collector.add_issue(
            "cid-registry/mismatch",
            "CID font and its CMap name different character collection registries",
            "failed",
            UA,
            names(cid_reg, cmap_reg),
        );
    }
    let cid_ord = get_dict_entry(doc, cid_csi, b"Ordering").and_then(|o| o.as_str().ok());
    if cmap_ord.is_some() && cid_ord.is_some() && cmap_ord != cid_ord {
        collector.add_issue(
            "cid-ordering/mismatch",
            "CID font and its CMap name different character collection orderings",
            "failed",
            UA,
            names(cid_ord, cmap_ord),
        );
    }
    let cid_sup = get_dict_entry(doc, cid_csi, b"Supplement").and_then(|o| o.as_i64().ok());
    if let (Some(cs), Some(fs)) = (cmap_sup, cid_sup) {
        // Each part of PDF/UA asks for the opposite (ISO 14289-2, 8.4.5.3.1).
        if part == 2 {
            if fs > cs {
                collector.add_issue(
                    "cid-supplement/too-high",
                    "CID font is made for a newer character collection supplement than its CMap",
                    "failed",
                    UA,
                    with_detail(location, format!("{fs} in the font and {cs} in the CMap")),
                );
            }
        } else if fs < cs {
            collector.add_issue(
                "cid-supplement/too-low",
                "CID font supports an older character collection supplement than its CMap needs",
                "failed",
                UA,
                with_detail(location, format!("{fs} in the font and {cs} in the CMap")),
            );
        }
    }
}
