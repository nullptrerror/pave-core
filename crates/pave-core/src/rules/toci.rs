// Copyright 2026 Matias Miranda Noriega (NullPtrError)
// SPDX-License-Identifier: MPL-2.0

//! `TOCILinksPointToCorrectDestination` (Quality): checks that each `TOCI`'s link
//! annotation resolves to a destination on a page whose heading or caption text matches
//! the link text within 20 pt vertically (when a top coordinate is specified).

use crate::collector::IssueCollector;
use crate::content_model::PageContent;
use crate::pdf_utils::{get_array, get_dict, get_dict_entry, get_name_string, get_number, get_str};
use crate::structure_model::{ContentRef, Kid, StructureModel};
use lopdf::Object;
use unicode_normalization::UnicodeNormalization;

const CHECK: &str = "TOCILinksPointToCorrectDestination";
const HEADINGS: &[&str] = &["H", "H1", "H2", "H3", "H4", "H5", "H6", "Caption"];

/// Unicode punctuation categories (`Pc`, `Pd`, `Ps`, `Pe`, `Pi`, `Pf`, `Po`) over common ranges.
fn is_punctuation(c: char) -> bool {
    matches!(
        c as u32,
        0x21..=0x23
            | 0x25..=0x2A
            | 0x2C..=0x2F
            | 0x3A
            | 0x3B
            | 0x3F
            | 0x40
            | 0x5B..=0x5D
            | 0x5F
            | 0x7B
            | 0x7D
            | 0xA1
            | 0xA7
            | 0xAB
            | 0xB6
            | 0xB7
            | 0xBB
            | 0xBF
            | 0x37E
            | 0x387
            | 0x2010..=0x2027
            | 0x2030..=0x2043
            | 0x2045..=0x2051
            | 0x2053..=0x205E
            | 0x2E00..=0x2E4F
            | 0x3001..=0x3003
            | 0x3008..=0x3011
            | 0x3014..=0x301F
            | 0xFE10..=0xFE19
            | 0xFE30..=0xFE52
            | 0xFE54..=0xFE61
            | 0xFE63
            | 0xFE68
            | 0xFE6A
            | 0xFE6B
            | 0xFF01..=0xFF03
            | 0xFF05..=0xFF0A
            | 0xFF0C..=0xFF0F
            | 0xFF1A
            | 0xFF1B
            | 0xFF1F
            | 0xFF20
            | 0xFF3B..=0xFF3D
            | 0xFF3F
            | 0xFF5B
            | 0xFF5D
            | 0xFF5F..=0xFF65
    )
}

/// Normalizes text for heading/link matching: strips whitespace and punctuation, NFKD, uppercase.
fn normalize(text: &str) -> Vec<char> {
    let kept: String = text
        .chars()
        .filter(|&c| !c.is_whitespace() && !is_punctuation(c))
        .collect();
    kept.nfkd()
        .collect::<String>()
        .to_uppercase()
        .chars()
        .collect()
}

fn common_substring(a: &[char], b: &[char]) -> usize {
    if a.is_empty() || b.is_empty() {
        return 0;
    }
    let mut previous = vec![0usize; b.len()];
    let mut best = 0;
    for (i, &ai) in a.iter().enumerate() {
        let mut current = vec![0usize; b.len()];
        for (j, &bj) in b.iter().enumerate() {
            if ai == bj {
                current[j] = if i == 0 || j == 0 {
                    1
                } else {
                    previous[j - 1] + 1
                };
                best = best.max(current[j]);
            }
        }
        previous = current;
    }
    best
}

fn contains(haystack: &[char], needle: &[char]) -> bool {
    needle.is_empty() || haystack.windows(needle.len()).any(|w| w == needle)
}

fn toci_link(model: &StructureModel, index: usize) -> Option<usize> {
    let first = model.elements[index].kids.iter().find_map(|k| match k {
        Kid::Element(e) => Some(*e),
        Kid::Content(_) => None,
    })?;
    if model.elements[first].mapped == "Link" {
        Some(first)
    } else {
        toci_link(model, first)
    }
}

fn named_destination<'a>(
    doc: &'a lopdf::Document,
    catalog: &'a lopdf::Dictionary,
    name: &[u8],
) -> Option<&'a Object> {
    let tree = get_dict_entry(doc, catalog, b"Names")
        .and_then(|n| get_dict(doc, n))
        .and_then(|n| get_dict_entry(doc, n, b"Dests"))
        .and_then(|d| get_dict(doc, d))?;
    let mut stack = vec![tree];
    let mut visited = 0;
    while let Some(node) = stack.pop() {
        visited += 1;
        if visited > 100_000 {
            return None;
        }
        if let Some(names) = get_dict_entry(doc, node, b"Names").and_then(|n| get_array(doc, n)) {
            for pair in names.chunks(2) {
                if let [key, value] = pair {
                    if doc.dereference(key).ok().and_then(|(_, k)| k.as_str().ok()) == Some(name) {
                        return Some(value);
                    }
                }
            }
        }
        if let Some(kids) = get_dict_entry(doc, node, b"Kids").and_then(|k| get_array(doc, k)) {
            stack.extend(kids.iter().rev().filter_map(|k| get_dict(doc, k)));
        }
    }
    None
}

/// Extracts a Link annotation's destination object (a GoTo action's `/D`, else `/Dest`).
pub(crate) fn link_destination_object<'a>(
    doc: &'a lopdf::Document,
    annot: &'a lopdf::Dictionary,
) -> Option<&'a Object> {
    let action = get_dict_entry(doc, annot, b"A").and_then(|a| get_dict(doc, a));
    match action.filter(|a| {
        get_dict_entry(doc, a, b"S")
            .and_then(get_name_string)
            .as_deref()
            == Some("GoTo")
    }) {
        Some(goto) => goto.get_opt(b"D"),
        None => annot.get_opt(b"Dest"),
    }
}

pub(crate) enum Destination<'a> {
    Named,
    Missing,
    Explicit(&'a Vec<Object>),
}

pub(crate) fn resolve_destination<'a>(
    doc: &'a lopdf::Document,
    catalog: &'a lopdf::Dictionary,
    destination: &'a Object,
) -> Destination<'a> {
    let explicit = match doc.dereference(destination).map(|(_, d)| d) {
        Ok(Object::Name(_)) => return Destination::Named,
        Ok(Object::Array(array)) => Some(array),
        Ok(Object::String(name, _)) => named_destination(doc, catalog, name).and_then(|value| {
            match doc.dereference(value).map(|(_, v)| v) {
                Ok(Object::Array(array)) => Some(array),
                Ok(Object::Dictionary(d)) => {
                    get_dict_entry(doc, d, b"D").and_then(|d| get_array(doc, d))
                }
                _ => None,
            }
        }),
        _ => None,
    };
    explicit.map_or(Destination::Missing, Destination::Explicit)
}

/// Extracts `(page, top, left)` from an explicit destination array (`XYZ`, `FitH`, `FitBH`, `FitR`).
pub(crate) fn destination_point(
    model: &StructureModel,
    explicit: &[Object],
) -> Result<Option<(u32, f64, f64)>, ()> {
    let Some(Object::Reference(page_id)) = explicit.first() else {
        return Err(());
    };
    let page = model.page_number(*page_id).ok_or(())?;
    let value = |i: usize| explicit.get(i).and_then(get_number);
    Ok(match explicit.get(1).and_then(get_name_string).as_deref() {
        Some("XYZ") => value(3).zip(value(2)).map(|(top, left)| (page, top, left)),
        Some("FitH" | "FitBH") => value(2).map(|top| (page, top, 0.0)),
        Some("FitR") => value(5).zip(value(2)).map(|(top, left)| (page, top, left)),
        _ => None,
    })
}

pub fn check_toci_destinations(
    model: &StructureModel,
    catalog: &lopdf::Dictionary,
    pages: &[PageContent],
    collector: &mut IssueCollector,
) {
    if collector.is_terminated(CHECK) {
        return;
    }
    let doc = model.doc;
    let strict_top = model.hooks.rule_policy().strict_toci_top;
    let headings: Vec<(u32, f64, Vec<char>)> = (0..model.elements.len())
        .filter(|&i| HEADINGS.contains(&model.elements[i].mapped.as_str()))
        .filter_map(|i| {
            let page = crate::rules::text::first_page(model, i, false)
                .ok()
                .flatten()?;
            let bounds = (*model.pages(i).get(&page)?)?;
            Some((
                page,
                bounds.top.max(bounds.bottom),
                normalize(&crate::rules::text::element_text(model, i, pages)),
            ))
        })
        .collect();
    for toci in (0..model.elements.len()).filter(|&i| model.elements[i].mapped == "TOCI") {
        let Some(link) = toci_link(model, toci) else {
            continue;
        };
        let Some(annot) = model.elements[link]
            .content
            .iter()
            .find_map(|c| match c {
                ContentRef::Objr { object, .. } => Some(*object),
                _ => None,
            })
            .and_then(|id| doc.get_object(id).ok())
            .and_then(|o| get_dict(doc, o))
        else {
            continue;
        };
        if get_dict_entry(doc, annot, b"Subtype")
            .and_then(get_name_string)
            .as_deref()
            != Some("Link")
        {
            continue;
        }
        let Some(destination) = link_destination_object(doc, annot) else {
            continue;
        };
        let text = normalize(
            &get_dict_entry(doc, annot, b"Contents")
                .and_then(get_str)
                .unwrap_or_else(|| crate::rules::text::element_text(model, link, pages)),
        );
        let explicit = match resolve_destination(doc, catalog, destination) {
            Destination::Named => {
                collector.add_element_issue(
                    model,
                    toci,
                    &format!("{CHECK}-UnsupportedSyntax"),
                    "\"TOCI\" element and/or \"Link\" element use an unsupported PDF syntax",
                    "warning",
                    &["quality"],
                );
                continue;
            }
            Destination::Missing => {
                collector.add_element_issue(
                    model,
                    toci,
                    &format!("{CHECK}-FormallyIncorrect"),
                    "\"Link\" element inside of \"TOCI\" element is not formally correct",
                    "warning",
                    &["quality"],
                );
                continue;
            }
            Destination::Explicit(array) => array,
        };
        let Some(page) = (match explicit.first() {
            Some(Object::Reference(page_id)) => model.page_number(*page_id),
            _ => None,
        }) else {
            if !strict_top {
                collector.add_element_issue(
                    model,
                    toci,
                    &format!("{CHECK}-FormallyIncorrect"),
                    "\"Link\" element inside of \"TOCI\" element is not formally correct",
                    "warning",
                    &["quality"],
                );
            }
            continue;
        };
        let top_at = match explicit.get(1).and_then(get_name_string).as_deref() {
            Some("XYZ") => Some(3),
            Some("FitH" | "FitBH") => Some(2),
            Some("FitR") => Some(5),
            _ => None,
        };
        let (top, page) = match top_at.map(|i| explicit.get(i).and_then(get_number)) {
            Some(Some(top)) => (Some(top), Some(page)),
            Some(None) if strict_top => continue,
            None if strict_top => (Some(0.0), None),
            _ => (None, Some(page)),
        };
        let matched = headings
            .iter()
            .any(|(heading_page, heading_top, heading_text)| {
                Some(*heading_page) == page
                    && top.is_none_or(|top| (top - heading_top).abs() <= 20.0)
                    && (contains(heading_text, &text)
                        || contains(&text, heading_text)
                        || common_substring(heading_text, &text) as f64
                            >= (heading_text.len() as f64 * 0.4).ceil())
            });
        if matched {
            collector.record_pass(&["quality"]);
        } else {
            collector.add_element_issue(
                model,
                toci,
                &format!("{CHECK}-IncorrectDestination"),
                "\"TOCI\" element links to an incorrect destination",
                "warning",
                &["quality"],
            );
        }
    }
}
