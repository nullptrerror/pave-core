// Copyright 2026 Matias Miranda Noriega (NullPtrError)
// SPDX-License-Identifier: MPL-2.0

//! `heading-text` (Quality): a heading element holds one heading, neither a whole paragraph nor
//! only one line of a heading, and a paragraph holds no heading. People who use a screen reader go
//! from heading to heading.

use std::collections::{BTreeMap, HashMap};

use crate::collector::IssueCollector;
use crate::content_model::{LeafKind, PageContent};
use crate::models::{Bounds, Occurrence};
use crate::rules::lists::{start_of_text, trimmed};
use crate::rules::text::page_by_number;
use crate::rules::texts::Texts;
use crate::rules::type_names::is_heading_name;
use crate::rules::untagged_headings::{
    check_headings_in_text, check_list_headings, check_untagged_headings, is_only_item,
    starts_of_parts,
};
use crate::structure_model::{ContentRef, Kid, StructureModel};

const QUALITY: &[&str] = &["quality"];
/// The longest titles of laws and forms have fewer characters.
const LONGEST: usize = 200;
/// How much of the next heading to quote.
const QUOTED: usize = 40;
/// A paragraph that is a heading without its tag has at most as many characters as this, and more if
/// only the size of its letters says that it is one.
const LONGEST_TITLE: usize = 150;
const LONGEST_ALIKE: usize = 120;
/// How much larger than the text of most paragraphs such a heading is at least.
const LARGER: f64 = 1.15;
/// A title is on one of the first pages.
const FIRST_PAGES: u32 = 3;
/// Text in these elements has a reason to look like a heading.
const APART: &[&str] = &[
    "P", "Table", "TOC", "TOCI", "L", "Index", "Figure", "Caption", "Formula", "Form", "Annot",
    "Note", "BibEntry", "Title", "Aside",
];
/// How many strings, characters of a string, and elements to look at for the font and size of an
/// element.
const LOOKED_AT: usize = 200;

/// The place and the font of a line of text.
struct Line<'a> {
    page: u32,
    bounds: Bounds,
    font: Option<&'a str>,
}

/// The pieces of text that are directly in element `index`, with `None` for what is no text.
fn pieces<'a>(
    model: &'a StructureModel,
    index: usize,
    pages: &'a [PageContent],
) -> impl Iterator<Item = Option<Line<'a>>> {
    let pieces = model.elements[index].content.iter().filter_map(|content| {
        let ContentRef::Mcid {
            page: Some(page),
            stream,
            mcid,
            ..
        } = content
        else {
            return None;
        };
        let content = page_by_number(pages, *page)?;
        let stream = stream.map(|(n, g)| format!("{n}:{g}"));
        let leaves = content.sequences.get(&(stream, *mcid))?;
        let leaves = leaves.iter().map(|&leaf| &content.leaves[leaf]);
        Some(leaves.flat_map(move |leaf| {
            let strings = leaf.rects.iter().enumerate();
            strings.map(move |(i, rect)| {
                let glyphs = leaf.strings.get(i).unwrap_or_default().iter();
                let mut text = glyphs.take(LOOKED_AT).filter_map(|g| g.text.as_deref());
                let is_blank = text.all(|t| t.chars().all(char::is_whitespace));
                let bounds = rect.filter(|_| leaf.kind == LeafKind::Text && !is_blank)?;
                Some(Line {
                    page: *page,
                    bounds,
                    font: leaf.font_object.as_deref(),
                })
            })
        }))
    });
    pieces.flatten()
}

/// The first and the last piece of text that is directly in element `index`.
fn ends<'a>(
    model: &'a StructureModel,
    index: usize,
    pages: &'a [PageContent],
) -> Option<(Line<'a>, Line<'a>)> {
    let mut texts = pieces(model, index, pages).flatten();
    let first = texts.next()?;
    let last = texts.last();
    let last = last.unwrap_or(Line {
        page: first.page,
        bounds: first.bounds,
        font: first.font,
    });
    Some((first, last))
}

/// Whether `next` is the line right below `line` in the same writing.
fn goes_on(line: &Line, next: &Line) -> bool {
    let (height, next_height) = (line.bounds.height(), next.bounds.height());
    let gap = line.bounds.bottom - next.bounds.top;
    line.page == next.page
        && line.font == next.font
        && (height - next_height).abs() <= 1.0
        && next.bounds.bottom < line.bounds.bottom - 0.5 * height
        && gap.abs() <= 0.5 * height
}

/// A font and the height of its text in tenths of a point.
type Style<'a> = (&'a str, i64);

/// The font and size of all text in element `index`, if there is only one. `see` gets each piece.
fn style<'a>(
    model: &'a StructureModel,
    index: usize,
    pages: &'a [PageContent],
    mut see: impl FnMut(&Line),
) -> Option<Style<'a>> {
    let mut style = None;
    let mut is_one = true;
    let (mut elements, mut looked_at) = (vec![index], 0);
    while let Some(element) = elements.pop() {
        for line in pieces(model, element, pages) {
            looked_at += 1;
            if looked_at > LOOKED_AT {
                return None;
            }
            let Some(line) = line else {
                continue;
            };
            see(&line);
            let tenths = (10.0 * line.bounds.height()).round() as i64;
            let own = line.font.map(|font| (font, tenths));
            is_one &= own.is_some() && *style.get_or_insert(own) == own;
        }
        elements.extend(model.kid_elements(element).take(LOOKED_AT));
        looked_at += 1;
        if looked_at > LOOKED_AT {
            return None;
        }
    }
    style.flatten().filter(|_| is_one)
}

/// Whether the type of an element has the name of a title. This is a right tag for the title of the
/// document, also if it is mapped to `P`.
fn is_title_name(role: &str) -> bool {
    role.to_lowercase().contains("title")
}

/// The paragraphs that are set like headings of the document, or as its title, each with what it
/// looks like, plus top-level single-item list elements that may act as untagged headings.
fn untagged_headings(
    model: &StructureModel,
    pages: &[PageContent],
    texts: &Texts,
    is_heading: impl Fn(usize) -> bool,
) -> (Vec<(usize, String)>, Vec<usize>) {
    // How many headings have a style, and the first of them.
    let mut headings: HashMap<Style, (usize, usize)> = HashMap::new();
    // The first heading with a text, and the height of the largest one.
    let (mut start, mut largest) = (usize::MAX, 0.0_f64);
    for index in (0..model.elements.len()).filter(|&i| is_heading(i)) {
        let style = style(model, index, pages, |line| {
            start = start.min(index);
            largest = largest.max(line.bounds.height());
        });
        if let Some(style) = style {
            headings.entry(style).or_insert((0, index)).0 += 1;
        }
    }
    // The largest paragraph before all headings, and its height. Of two that are about the same, it
    // is the first one.
    let mut title: Option<(usize, f64)> = None;
    let is_apart = |index: usize| {
        let element = &model.elements[index];
        let is_among = |tag| APART.contains(&tag);
        is_heading(index) || is_among(&element.mapped) || element.pdf2_type().is_some_and(is_among)
    };
    let mut inside = vec![false; model.elements.len()];
    let mut widths: BTreeMap<i64, f64> = BTreeMap::new();
    let mut titles = Vec::new();
    let mut paragraphs = Vec::new();
    let mut list_items = Vec::new();
    for index in 0..model.elements.len() {
        // An element comes after the one that it is in.
        let parent = model.elements[index].parent;
        inside[index] = parent.is_some_and(|p| inside[p] || is_apart(p));
        let element = &model.elements[index];
        if element.mapped == "LI"
            && parent.is_some_and(|p| model.elements[p].mapped == "L" && !inside[p])
            && is_only_item(model, pages, index)
        {
            list_items.push(index);
        }
        // `role-map-meaning` reports those whose type has the name of a heading.
        let is_other = element.pdf2_type() == Some("Title") || is_heading_name(&element.role);
        if element.mapped != "P" || is_other {
            continue;
        }
        let mut own = 0.0_f64;
        let style = style(model, index, pages, |line| {
            let height = line.bounds.height();
            own = own.max(height);
            *widths.entry(height.round() as i64).or_default() += line.bounds.width().max(0.0);
        });
        if inside[index] {
            continue;
        }
        paragraphs.push(index);
        let is_on_top = || (model.first_page(index)).is_some_and(|page| page <= FIRST_PAGES);
        let is_largest = own > title.map_or(LARGER * largest, |(_, before)| before + 1.0);
        if index < start && largest > 0.0 && is_largest && is_on_top() {
            title = Some((index, own));
        }
        let Some((font, tenths)) = style else {
            continue;
        };
        // The same size can differ in the last digit.
        let same = [tenths, tenths - 1, tenths + 1];
        let Some(&(count, first)) = same.iter().find_map(|&t| headings.get(&(font, t))) else {
            continue;
        };
        // A title page has the size of a heading by chance.
        if count > 1 || first < index {
            titles.push((index, tenths, first));
        }
    }
    let most = widths.iter().max_by(|a, b| a.1.total_cmp(b.1));
    let usual = most.map_or(f64::MAX, |(&height, _)| height as f64);
    let is_larger = |tenths: i64| tenths as f64 / 10.0 >= LARGER * usual;
    // Bold letters in the size of the text can also be a name or a term, so there has to be more.
    let is_alike = |index: usize| titles.binary_search_by_key(&index, |title| title.0).is_ok();
    let starts = starts_of_parts(texts, &paragraphs, is_alike);
    let mut found: BTreeMap<usize, String> = (starts
        .into_iter()
        .map(|(index, how)| (index, how.to_string())))
    .collect();
    let is_long = |index: usize| {
        let text = start_of_text(model, index, pages, 4 * LONGEST_ALIKE + 4);
        trimmed(&text).chars().nth(LONGEST_ALIKE).is_some()
    };
    for (index, tenths, first) in titles {
        if is_larger(tenths) && !is_long(index) || found.contains_key(&index) {
            let tag = model.elements[first].mapped.as_str();
            found.insert(index, format!("looks like an {tag} heading"));
        }
    }
    let title = title.filter(|&(index, _)| !is_title_name(&model.elements[index].role));
    if let Some((index, _)) = title {
        found.insert(index, "is larger than all headings".to_string());
    }
    let found = found.into_iter();
    let found = found.filter(|(index, _)| !texts.entries.contains(index));
    let texts = found.filter_map(|(index, how)| {
        let text = start_of_text(model, index, pages, 4 * LONGEST_TITLE + 4);
        let text = trimmed(&text);
        let is_title = text.chars().nth(LONGEST_TITLE).is_none()
            && text.chars().filter(|c| c.is_alphabetic()).nth(2).is_some();
        let text: String = text.chars().take(QUOTED).collect();
        is_title.then(|| (index, format!("\"{text}\" {how}")))
    });
    (texts.collect(), list_items)
}

/// The first heading of level 1 and the number of the others, if it is larger than all of them.
fn title_among_headings(model: &StructureModel, pages: &[PageContent]) -> Option<(usize, usize)> {
    let height = |index: usize| {
        let mut height = 0.0_f64;
        style(model, index, pages, |line| {
            height = height.max(line.bounds.height());
        });
        height
    };
    let mut first = (0..model.elements.len()).filter(|&i| model.elements[i].mapped == "H1");
    let title = first.next()?;
    let limit = height(title) / LARGER;
    let mut others = 0;
    for index in first {
        let height = height(index);
        if height > limit {
            return None;
        }
        others += usize::from(height > 0.0);
    }
    // One other heading can be a second title, or a name for a part that the document has twice.
    (others > 1).then_some((title, others))
}

/// Whether a long heading is a question, which is the heading of its answer.
fn is_question(model: &StructureModel, index: usize, pages: &[PageContent]) -> bool {
    /// So many times as long as another heading.
    const LONGER: usize = 4;
    let text = start_of_text(model, index, pages, 4 * LONGER * LONGEST + 4);
    let text = trimmed(&text);
    let end = text.trim_end_matches([')', '"', '\u{201D}', '\u{BB}', ' ']);
    end.ends_with(['?', '\u{FF1F}', '\u{61F}']) && text.chars().nth(LONGER * LONGEST).is_none()
}

/// Whether two texts start with the same word.
fn is_same_word(a: &str, b: &str) -> bool {
    let first = |text: &str| Some(text.split_whitespace().next()?.to_lowercase());
    first(a).is_some_and(|word| word.chars().all(char::is_alphabetic) && first(b) == Some(word))
}

pub(crate) fn check_heading_text(
    model: &StructureModel,
    pages: &[PageContent],
    texts: &Texts,
    collector: &mut IssueCollector,
) {
    check_headings_in_text(model, texts, collector);
    let is_heading = |index: usize| {
        let tag = model.elements[index].mapped.as_str();
        matches!(tag, "H" | "H1" | "H2" | "H3" | "H4" | "H5" | "H6")
    };
    let mut report = |index: usize, id: &str, caption: &str, context: String| {
        let place = Occurrence {
            context: Some(context),
            ..model.location(index)
        };
        let place = model.named(index, place);
        collector.add_issue(id, caption, "warning", QUALITY, place);
    };
    for index in (0..model.elements.len()).filter(|&i| is_heading(i)) {
        // Each character has up to four bytes.
        let text = start_of_text(model, index, pages, 4 * LONGEST + 4);
        let is_long = trimmed(&text).chars().nth(LONGEST).is_some();
        if is_long && !is_question(model, index, pages) {
            report(
                index,
                "heading-text/paragraph",
                "Heading holds a whole paragraph of text",
                format!("The heading has more than {LONGEST} characters"),
            );
        }
    }
    // A heading without a text helps nobody.
    let has_text = |index: usize| !trimmed(&start_of_text(model, index, pages, 40)).is_empty();
    if !(0..model.elements.len()).any(|i| is_heading(i) && has_text(i)) {
        check_untagged_headings(model, pages, texts, collector);
        return;
    }
    let (paragraphs, list_items) = untagged_headings(model, pages, texts, is_heading);
    for (index, context) in paragraphs {
        report(
            index,
            "heading-text/in-paragraph",
            "Paragraph looks like a heading but is not tagged as one",
            context,
        );
    }
    if let Some((title, others)) = title_among_headings(model, pages) {
        let text = start_of_text(model, title, pages, 4 * QUOTED);
        let text: String = trimmed(&text).chars().take(QUOTED).collect();
        report(
            title,
            "heading-text/title-level",
            "Title has the same heading level as the parts of the document",
            format!("\"{text}\" is larger than the {others} other H1 headings"),
        );
    }
    let roots: Vec<Kid> = model.roots.iter().map(|&r| Kid::Element(r)).collect();
    let inner = model.elements.iter().map(|e| e.kids.as_slice());
    for kids in std::iter::once(roots.as_slice()).chain(inner) {
        for pair in kids.windows(2) {
            let &[Kid::Element(heading), Kid::Element(next)] = pair else {
                continue;
            };
            let level = |index: usize| model.elements[index].mapped.as_str();
            if !is_heading(heading) || level(heading) != level(next) {
                continue;
            }
            let (Some((_, line)), Some((below, _))) =
                (ends(model, heading, pages), ends(model, next, pages))
            else {
                continue;
            };
            let text = start_of_text(model, next, pages, 4 * QUOTED);
            let text = trimmed(&text);
            // A number starts a heading of its own, and so does the word that the one before starts
            // with: "Part G", "Part H".
            let own = start_of_text(model, heading, pages, 4 * QUOTED);
            let is_next = text.starts_with(char::is_numeric) || is_same_word(trimmed(&own), text);
            if !goes_on(&line, &below) || is_next {
                continue;
            }
            let quoted: String = text.chars().take(QUOTED).collect();
            report(
                heading,
                "heading-text/split",
                "Heading goes on in a separate heading element",
                format!("The next heading goes on with {quoted}"),
            );
        }
    }
    check_list_headings(texts, &list_items, collector);
}
