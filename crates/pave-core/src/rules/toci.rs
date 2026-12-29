// Copyright 2026 Matias Miranda Noriega (NullPtrError)
// SPDX-License-Identifier: MPL-2.0

//! `toc-target` (Quality): checks that each `TOCI`'s link annotation resolves to a destination
//! that shows a heading or caption with the title in the entry: on the page, if the link goes
//! to the page or its top, else within 20 pt or the first one below. If it shows such a text
//! that is no heading, the finding is about its tag and not about the link.

use crate::collector::IssueCollector;
use crate::content_model::PageContent;
use crate::fasthash::FastMap;
use crate::pdf_utils::{get_dict_entry, get_str};
use crate::rules::destinations::{Destinations, Target};
use crate::rules::text::{is_unchecked, page_by_number};
use crate::structure_model::StructureModel;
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

/// Looks for the titles of entries in the text at their targets. All of it together takes at most
/// `MOST_STEPS`, so that a file with very many entries cannot take long.
#[derive(Default)]
struct AtTarget {
    steps: usize,
}

impl AtTarget {
    const MOST_STEPS: usize = 50_000_000;
    /// How far above and below a target the text starts that it shows.
    const ABOVE: f64 = 20.0;
    const BELOW: f64 = 50.0;
    /// The longest title and text that are compared.
    const LONGEST: [usize; 2] = [200, 1_000];
    /// One character of so many can be another one.
    const SAME: usize = 10;

    /// Whether the page shows one of `titles` at the height `top`, or nearly the same words.
    fn shows(&mut self, page: &PageContent, top: f64, titles: &[Vec<char>]) -> bool {
        self.steps += page.leaves.len();
        if self.steps > Self::MOST_STEPS {
            return false;
        }
        let mut shown = String::new();
        for leaf in &page.leaves {
            for (string, bounds) in leaf.rects.iter().enumerate() {
                let is_there = bounds.is_some_and(|text| {
                    let below = top - text.top.max(text.bottom);
                    (-Self::ABOVE..Self::BELOW).contains(&below)
                });
                if is_there {
                    let glyphs = leaf.strings.get(string).unwrap_or_default().iter();
                    shown.extend(glyphs.filter_map(|glyph| glyph.text.as_deref()));
                }
            }
        }
        let shown = normalize(&shown);
        let [title, text] = Self::LONGEST;
        let shown = &shown[..shown.len().min(text)];
        titles.iter().any(|words| {
            let words = &words[..words.len().min(title)];
            self.steps += words.len() * shown.len();
            !words.is_empty() && fewest_differences(shown, words) <= words.len() / Self::SAME
        })
    }
}

/// How many characters are more, less or other ones where `text` is most like `words`.
fn fewest_differences(text: &[char], words: &[char]) -> usize {
    let mut before: Vec<usize> = (0..=words.len()).collect();
    let mut fewest = words.len();
    for c in text {
        let mut now = vec![0; before.len()];
        for (at, word) in words.iter().enumerate() {
            let other = before[at] + usize::from(c != word);
            now[at + 1] = other.min(before[at + 1] + 1).min(now[at] + 1);
        }
        fewest = fewest.min(now[words.len()]);
        before = now;
    }
    fewest
}

/// The first link of the entry `index`, without those of a table of contents in it.
fn toci_link(model: &StructureModel, index: usize) -> Option<usize> {
    let mut left = vec![index];
    while let Some(next) = left.pop() {
        match model.elements[next].mapped.as_str() {
            "Link" => return Some(next),
            "TOC" => {}
            _ => {
                let first = left.len();
                left.extend(model.kid_elements(next));
                left[first..].reverse();
            }
        }
    }
    None
}

/// The first local link checked for each visible entry. Other links, even in the
/// same entry, still need the ordinary link check.
pub(super) fn entry_targets<'a, 'm>(
    model: &'m StructureModel<'a>,
    catalog: &'a lopdf::Dictionary,
) -> impl Iterator<Item = (usize, usize, &'a lopdf::Dictionary, Option<Target>)> + 'm {
    let destinations = Destinations::new(model.doc, catalog);
    (0..model.elements.len()).filter_map(move |toci| {
        if model.elements[toci].mapped != "TOCI" || model.first_page(toci).is_none() {
            return None;
        }
        let link = toci_link(model, toci)?;
        model
            .annotations(link)
            .find_map(|a| Some((toci, link, a, destinations.of_link(model, a)?)))
    })
}

pub fn check_toci_destinations(
    model: &StructureModel,
    catalog: &lopdf::Dictionary,
    pages: &[PageContent],
    collector: &mut IssueCollector,
) {
    let headings: Vec<(u32, f64, Vec<char>)> = (0..model.elements.len())
        .filter(|&i| HEADINGS.contains(&model.elements[i].mapped.as_str()))
        .filter_map(|i| {
            let page = model.first_page(i)?;
            let bounds = model.pages(i).bounds_on(page)?;
            Some((
                page,
                bounds.top.max(bounds.bottom),
                normalize(&crate::rules::text::element_text(model, i, pages)),
            ))
        })
        .collect();
    let mut texts: FastMap<u32, String> = Default::default();
    let mut at_target = AtTarget::default();
    for (toci, link, annot, target) in entry_targets(model, catalog) {
        let Some(Target { page, top, .. }) = target else {
            collector.add_element_issue(
                model,
                toci,
                &format!("{CHECK}/invalid"),
                "Link of this table of contents entry has no valid target",
                "warning",
                &["quality"],
            );
            continue;
        };
        let titles = titles(model, toci, link, annot, pages);
        let titles = titles.iter().map(|t| normalize(without_page_number(t)));
        let titles: Vec<Vec<char>> = titles.collect();
        if titles.is_empty() {
            continue;
        }
        let on_page = || headings.iter().filter(|h| h.0 == page);
        // The top of the page shows all of it, and a target above a heading shows the heading.
        let page_top = page_by_number(pages, page).and_then(|p| p.crop_box.or(p.media_box));
        let page_top = page_top.map_or(f64::INFINITY, |b| b.top.max(b.bottom) - 1.0);
        let first_below = top.map_or(f64::INFINITY, |top| {
            let tops = on_page().map(|h| h.1).filter(|&heading| heading <= top);
            tops.fold(f64::NEG_INFINITY, f64::max)
        });
        let shown = |heading: f64| {
            top.is_none_or(|top| {
                (top - heading).abs() <= 20.0 || top >= page_top || heading == first_below
            })
        };
        let named = |heading: &[char]| {
            !heading.is_empty()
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
        if is_unchecked(pages, page) {
            continue;
        }
        // The entry itself may be on that page.
        let is_own_page = model.location(toci).page_number == Some(page);
        let place = top.zip(page_by_number(pages, page).filter(|_| !is_own_page));
        let is_there = place.is_some_and(|(top, page)| at_target.shows(page, top, &titles));
        let untagged = is_there
            || !on_page().any(|h| named(&h.2)) && {
                let text = texts.entry(page).or_insert_with(|| page_text(pages, page));
                let own = usize::from(is_own_page);
                let titles = titles.iter().map(|t| t.iter().collect::<String>());
                let mut titles = titles.filter(|title| !title.is_empty());
                titles.any(|title| text.matches(&title).count() > own)
            };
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
    use super::{fewest_differences, without_page_number};

    #[test]
    fn titles_are_found_with_a_few_differences() {
        for (text, words, differences) in [
            ("see oaks and elms here", "oaks and elms", 0),
            ("see oaks and the elms here", "oaks and elms", 4),
            ("see oak and elms", "oaks and elms", 1),
            ("birds", "oaks", 3),
            ("", "oaks", 4),
        ] {
            let [text, words] = [text, words].map(|s| s.chars().collect::<Vec<_>>());
            assert_eq!(fewest_differences(&text, &words), differences);
        }
    }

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
