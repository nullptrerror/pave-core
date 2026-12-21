// Copyright 2026 Matias Miranda Noriega (NullPtrError)
// SPDX-License-Identifier: MPL-2.0

//! Font checks (ISO 14289-1, 7.21): embedding, TrueType encoding rules, and Type 2 CID
//! font `/CIDToGIDMap`, evaluated once per font at its first painted text string.

use crate::collector::IssueCollector;
use crate::content_model::{Leaf, LeafKind, PageContent};
use crate::fasthash::FastSet;
use crate::hooks::ScanHooks;
use crate::models::Occurrence;
use crate::pdf_utils::*;
use lopdf::{Document, ObjectId};
use std::collections::BTreeMap;
use std::sync::Arc;

const UA_WCAG: &[&str] = &["pdfua", "wcag"];

fn invisible(leaf: &Leaf) -> bool {
    leaf.raw.get_i64("renderMode") == Some(3)
}

pub fn check_fonts(
    doc: &Document,
    pages: &[PageContent],
    hooks: &dyn ScanHooks,
    collector: &mut IssueCollector,
) {
    let policy = hooks.rule_policy();
    let mut seen_embedded: FastSet<Arc<str>> = FastSet::default();
    let mut seen_symbolic: FastSet<Arc<str>> = FastSet::default();
    let mut seen_type2: FastSet<Arc<str>> = FastSet::default();
    let mut page_ids: Option<BTreeMap<u32, ObjectId>> = None;
    for page in pages {
        for leaf in page.leaves.iter().filter(|l| l.kind == LeafKind::Text) {
            if leaf.strings.is_empty() {
                continue;
            }
            let (font, font_dict): (Arc<str>, Option<&lopdf::Dictionary>) = match &leaf.font_object
            {
                Some(id_str) => {
                    // Fast path: skip parsing ObjectId and touching lopdf/raw once a font has
                    // already completed every per-font check (99.9%+ of text leaves).
                    if seen_type2.contains(id_str)
                        && seen_symbolic.contains(id_str)
                        && (seen_embedded.contains(id_str) || invisible(leaf))
                    {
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
            let location = Occurrence::at(Some(page.page_number), leaf.reported(0));
            let subtype = leaf.font["subtype"].as_str().unwrap_or_default();

            let embedded = |f: &lopdf::Dictionary| {
                hooks
                    .check_font_embedded(doc, f)
                    .unwrap_or_else(|| Ok(font_embedded(doc, f, 0)))
            };
            match font_dict.filter(|_| check_embedded).map(embedded) {
                Some(Ok(true)) => collector.record_pass(UA_WCAG),
                Some(Ok(false)) => collector.add_issue(
                    "FontsAreEmbedded-FontNotEmbedded",
                    "Font not embedded",
                    "failed",
                    UA_WCAG,
                    location.clone(),
                ),
                _ => {}
            }

            // SymbolicTTFontContainsNoEncoding & NonSymbolicTTFontContainsEncoding (ISO 14289-1, 7.21.6).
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
                            "SymbolicTTFontContainsNoEncoding-ContainsEncoding",
                            "Symbolic TrueType font contains encoding entry",
                            "failed",
                            UA_WCAG,
                            location.clone(),
                        );
                    } else {
                        collector.record_pass(UA_WCAG);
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
                        Some(name @ lopdf::Object::Name(_)) => policy
                            .check_nonsymbolic_tt_encoding_name
                            .then(|| standard(name)),
                        Some(_) => None,
                    };
                    match valid {
                        Some(true) => collector.record_pass(UA_WCAG),
                        Some(false) => collector.add_issue(
                            "NonSymbolicTTFontContainsEncoding-InvalidEncoding",
                            "Non-symbolic TrueType font contains invalid encoding",
                            "failed",
                            UA_WCAG,
                            location.clone(),
                        ),
                        None => {}
                    }

                    // ISO 14289-1, 7.21.6: Every glyph name in a non-symbolic TrueType font's
                    // /Encoding /Differences array shall be listed in the Adobe Glyph List.
                    if let Some(diffs) = enc_dict_ref
                        .and_then(|enc| get_dict_entry(doc, enc, b"Differences"))
                        .and_then(|o| get_array(doc, o))
                    {
                        let has_non_agl = diffs.iter().any(|item| {
                            if let Ok(raw_name) = item.as_name() {
                                let name = std::str::from_utf8(raw_name).unwrap_or("");
                                !crate::text::is_adobe_glyph_list_name(name)
                            } else {
                                false
                            }
                        });
                        if has_non_agl {
                            collector.add_issue(
                                "NonSymbolicTTFontContainsOnlyAdobeGlyphNames-NonSymbolicGlyphNames",
                                "Glyph names in non-symbolic TrueType not listed in Adobe Glyph List",
                                "failed",
                                UA_WCAG,
                                location.clone(),
                            );
                        }
                    }
                }
            }

            // FontType2HasCIDToGIDMap (ISO 14289-1, 7.21.3.2) and Type 0 CMap consistency (7.21.3.1, 7.21.3.3).
            if check_type2 {
                if let Some(font) = font_dict.filter(|_| subtype == "Type0") {
                    check_type0_cmap_consistency(doc, font, &location, collector);
                }
            }
            if let Some(descendant) = font_dict
                .filter(|_| check_type2)
                .and_then(|f| type2_descendant(doc, f))
            {
                let map = get_dict_entry(doc, descendant, b"CIDToGIDMap");
                if matches!(map, Some(lopdf::Object::Stream(_)))
                    || map.and_then(get_name_string).as_deref() == Some("Identity")
                {
                    collector.record_pass(UA_WCAG);
                } else {
                    collector.add_issue(
                        "FontType2HasCIDToGIDMap-InvalidEntryInType2",
                        "Invalid \"CIDToGIDMap\" entry in Type 2 CID font",
                        "failed",
                        UA_WCAG,
                        location,
                    );
                }
            }
        }
    }
}

/// Checks whether a font program is embedded per ISO 14289-1, 7.21.4.1 and ISO 32000-1, 9.9.
pub fn font_embedded(doc: &Document, font: &lopdf::Dictionary, depth: usize) -> bool {
    if depth > 16 {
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
                    .all(|f| font_embedded(doc, f, depth + 1))
            }),
        Some(b"Type0") => get_dict_entry(doc, font, b"DescendantFonts")
            .and_then(|d| get_array(doc, d))
            .and_then(|a| a.first())
            .and_then(|d| get_dict(doc, d))
            .is_some_and(|d| font_embedded(doc, d, depth + 1)),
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
fn resolve_direct_font<'a>(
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
                    "CMapEmbedded-CMapNotEmbedded",
                    "CMap is not embedded and not a predefined CMap from ISO 32000-1 Table 118",
                    "failed",
                    UA_WCAG,
                    location.clone(),
                );
            } else if let Some((reg, ord, sup)) = crate::cjk::predefined_cid_system_info(&cmap_name)
            {
                check_cid_system_info_compatibility(
                    doc,
                    font,
                    Some(reg.as_bytes()),
                    Some(ord.as_bytes()),
                    Some(sup),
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
                "CMapOnlyReferencesToPredefinedCMaps-ReferenceInvalid",
                "CMap references other CMap which is not pre-defined",
                "failed",
                UA_WCAG,
                location.clone(),
            );
        }
    }

    // 7.21.3.3: Compare stream dict /WMode (default 0) with /WMode N def inside stream data.
    let dict_wmode = get_dict_entry(doc, &cmap_stream.dict, b"WMode")
        .and_then(|o| o.as_i64().ok())
        .unwrap_or(0);
    let data = crate::pdf_utils::decompress_stream_or_raw(
        cmap_stream,
        crate::pdf_utils::MAX_AUX_DECOMPRESSED_BYTES,
    );
    if let Some(stream_wmode) = parse_cmap_stream_wmode(&data) {
        if stream_wmode != dict_wmode {
            collector.add_issue(
                "WModeInDictAndStreamIdentical-DifferentCMapDefVsCmapData",
                "\"WMode\" entry different in CMap definition versus CMap data",
                "failed",
                UA_WCAG,
                location.clone(),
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
        doc, font, cmap_reg, cmap_ord, cmap_sup, location, collector,
    );
}

/// Compares a CMap's `(Registry, Ordering, Supplement)` against the descendant CIDFont's
/// `/CIDSystemInfo` dictionary per ISO 14289-1, 7.21.3.1.
fn check_cid_system_info_compatibility(
    doc: &Document,
    font: &lopdf::Dictionary,
    cmap_reg: Option<&[u8]>,
    cmap_ord: Option<&[u8]>,
    cmap_sup: Option<i64>,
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
    if cmap_reg.is_some() && cid_reg.is_some() && cmap_reg != cid_reg {
        collector.add_issue(
            "FontType0RegistryIsIdentical-RegistryNotIdentical",
            "Type 0 font with encoding other than \"Identity-H\" or \"Identity-V\" has differing values for \"Registry\" entries",
            "failed",
            UA_WCAG,
            location.clone(),
        );
    }
    let cid_ord = get_dict_entry(doc, cid_csi, b"Ordering").and_then(|o| o.as_str().ok());
    if cmap_ord.is_some() && cid_ord.is_some() && cmap_ord != cid_ord {
        collector.add_issue(
            "FontType0OrderingIsIdentical-OrderingNotIdentical",
            "Type 0 font with encoding other than \"Identity-H\" or \"Identity-V\" has differing values for \"Ordering\" entries",
            "failed",
            UA_WCAG,
            location.clone(),
        );
    }
    let cid_sup = get_dict_entry(doc, cid_csi, b"Supplement").and_then(|o| o.as_i64().ok());
    if let (Some(cs), Some(fs)) = (cmap_sup, cid_sup) {
        if fs < cs {
            collector.add_issue(
                "FontType0SupplementIsNotLess-CMapSupplementIncompatible",
                "CMap \"Supplement\" entries are incompatible",
                "failed",
                UA_WCAG,
                location.clone(),
            );
        }
    }
}

/// Parses `/WMode <int> def` from a PostScript CMap stream body.
fn parse_cmap_stream_wmode(data: &[u8]) -> Option<i64> {
    let needle = b"/WMode";
    let mut i = 0;
    while i + needle.len() < data.len() {
        if &data[i..i + needle.len()] == needle {
            let after = i + needle.len();
            if data[after].is_ascii_whitespace() {
                let mut j = after;
                while j < data.len() && data[j].is_ascii_whitespace() {
                    j += 1;
                }
                let start = j;
                if j < data.len() && data[j] == b'-' {
                    j += 1;
                }
                while j < data.len() && data[j].is_ascii_digit() {
                    j += 1;
                }
                if j > start {
                    if let Ok(s) = std::str::from_utf8(&data[start..j]) {
                        if let Ok(v) = s.parse::<i64>() {
                            return Some(v);
                        }
                    }
                }
            }
        }
        i += 1;
    }
    None
}
