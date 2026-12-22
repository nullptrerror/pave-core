// Copyright 2026 Matias Miranda Noriega (NullPtrError)
// SPDX-License-Identifier: MPL-2.0

//! `toc-target` (Quality): checks that each `TOCI`'s link annotation resolves to a destination
//! that shows a heading or caption with the title in the entry: on the page, if the link goes
//! to the page or its top, else within 20 pt or the first one below.

use crate::collector::IssueCollector;
use crate::content_model::PageContent;
use crate::fasthash::FastMap;
use crate::pdf_utils::{get_array, get_dict, get_dict_entry, get_name_string, get_number, get_str};
use crate::rules::text::{is_unchecked, page_by_number};
use crate::structure_model::{ContentRef, Kid, StructureModel};
use lopdf::Object;
use unicode_normalization::UnicodeNormalization;

const CHECK: &str = "toc-target";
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

/// The text of a table of contents entry without the page number at its end: `12`, `iv`, or
/// `5-4` and `B-2` if chapters count their own pages.
fn without_page_number(text: &str) -> &str {
    let text = text.trim_end();
    let apart = |rest: &str| rest.ends_with(|c: char| c == '.' || c.is_whitespace());
    let digits = text.trim_end_matches(|c: char| c.is_ascii_digit());
    let roman = text.trim_end_matches(|c: char| "ivxl".contains(c));
    let number = if digits.len() < text.len() {
        digits
    } else {
        roman
    };
    if let Some(chapter) = number.strip_suffix(['-', '\u{2010}', '\u{2011}', '\u{2013}']) {
        let title = chapter.trim_end_matches(|c: char| c.is_ascii_alphanumeric());
        if number.len() < text.len() && apart(title) {
            return title;
        }
    }
    if digits.len() < text.len() || apart(roman) {
        number
    } else {
        text
    }
}

/// What an entry calls its target: the visible text of its link, or of the whole entry if the
/// link has no words, and the description of the link.
fn titles(
    model: &StructureModel,
    toci: usize,
    link: usize,
    annot: &lopdf::Dictionary,
    pages: &[PageContent],
) -> Vec<String> {
    let words = |text: &String| text.chars().any(char::is_alphabetic);
    let of = |index| crate::rules::text::element_text(model, index, pages);
    let visible = Some(of(link)).filter(words).unwrap_or_else(|| {
        let kids = model.kid_elements(toci);
        kids.filter(|&kid| model.elements[kid].mapped != "TOC")
            .map(of)
            .collect()
    });
    let contents = get_dict_entry(model.doc, annot, b"Contents").and_then(get_str);
    let titles = [Some(visible), contents].into_iter().flatten();
    titles.filter(words).collect()
}

/// The text of a page for matching, or none if there is no such page.
fn page_text(pages: &[PageContent], page: u32) -> String {
    let leaves = page_by_number(pages, page).into_iter();
    let glyphs = leaves
        .flat_map(|p| &p.leaves)
        .flat_map(|l| l.strings.items());
    let text: String = glyphs.filter_map(|g| g.text.as_deref()).collect();
    normalize(&text).into_iter().collect()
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
            let bounds = model.pages(i).bounds_on(page)?;
            Some((
                page,
                bounds.top.max(bounds.bottom),
                normalize(&crate::rules::text::element_text(model, i, pages)),
            ))
        })
        .collect();
    let mut texts: FastMap<u32, String> = Default::default();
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
        let titles: Vec<Vec<char>> = if strict_top {
            let contents = get_dict_entry(doc, annot, b"Contents").and_then(get_str);
            vec![normalize(&contents.unwrap_or_else(|| {
                crate::rules::text::element_text(model, link, pages)
            }))]
        } else {
            let titles = titles(model, toci, link, annot, pages);
            let titles = titles.iter().map(|t| normalize(without_page_number(t)));
            titles.collect()
        };
        if titles.is_empty() {
            continue;
        }
        let explicit = match resolve_destination(doc, catalog, destination) {
            Destination::Named => {
                collector.add_element_issue(
                    model,
                    toci,
                    &format!("{CHECK}/unsupported"),
                    "Target of this table of contents entry could not be checked",
                    "warning",
                    &["quality"],
                );
                continue;
            }
            Destination::Missing => {
                collector.add_element_issue(
                    model,
                    toci,
                    &format!("{CHECK}/invalid"),
                    "Link of this table of contents entry has no valid target",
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
                    &format!("{CHECK}/invalid"),
                    "Link of this table of contents entry has no valid target",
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
        let on_page = || headings.iter().filter(|h| Some(h.0) == page);
        // The top of the page shows all of it, and a target above a heading shows the heading.
        let page_top = page.and_then(|page| page_by_number(pages, page));
        let page_top = page_top.and_then(|p| p.crop_box.or(p.media_box));
        let page_top = page_top.map_or(f64::INFINITY, |b| b.top.max(b.bottom) - 1.0);
        let first_below = top.map_or(f64::INFINITY, |top| {
            let tops = on_page().map(|h| h.1).filter(|&heading| heading <= top);
            tops.fold(f64::NEG_INFINITY, f64::max)
        });
        let shown = |heading: f64| {
            top.is_none_or(|top| {
                (top - heading).abs() <= 20.0
                    || (!strict_top && (top >= page_top || heading == first_below))
            })
        };
        let named = |heading: &[char]| {
            (strict_top || !heading.is_empty())
                && titles.iter().any(|text| {
                    contains(heading, text)
                        || contains(text, heading)
                        || common_substring(heading, text) as f64
                            >= (heading.len() as f64 * 0.4).ceil()
                })
        };
        if on_page().any(|(_, top, text)| shown(*top) && named(text)) {
            collector.record_pass(&["quality"]);
            continue;
        }
        if page.is_some_and(|page| is_unchecked(pages, page)) {
            continue;
        }
        let page = page.filter(|_| !strict_top && !on_page().any(|h| named(&h.2)));
        let untagged = page.is_some_and(|page| {
            let text = texts.entry(page).or_insert_with(|| page_text(pages, page));
            // The entry itself may be on that page.
            let own = usize::from(model.location(toci).page_number == Some(page));
            let titles = titles.iter().map(|t| t.iter().collect::<String>());
            let mut titles = titles.filter(|title| !title.is_empty());
            titles.any(|title| text.matches(&title).count() > own)
        });
        let (finding, caption) = if untagged {
            (
                "not-a-heading",
                "Title that this table of contents entry leads to is not tagged as a heading or caption",
            )
        } else {
            (
                "wrong-heading",
                "Table of contents entry does not lead to the matching heading",
            )
        };
        collector.add_element_issue(
            model,
            toci,
            &format!("{CHECK}/{finding}"),
            caption,
            "warning",
            &["quality"],
        );
    }
}

#[cfg(test)]
mod tests {
    use super::without_page_number;

    #[test]
    fn page_numbers_are_told_from_the_title() {
        for (entry, title) in [
            ("1 Introduction . . . 12", "1 Introduction . . . "),
            ("Introduction12", "Introduction"),
            ("Preface iv", "Preface "),
            ("5.1 Mitigation measures 5-4", "5.1 Mitigation measures "),
            ("Tables B\u{2013}2 ", "Tables "),
            ("Table of contents 5-i", "Table of contents "),
            ("How to mix", "How to mix"),
            ("Civil", "Civil"),
            ("Part I", "Part I"),
            ("Follow-up", "Follow-up"),
            ("Phase-2", "Phase-"),
        ] {
            assert_eq!(without_page_number(entry), title, "{entry}");
        }
    }
}
