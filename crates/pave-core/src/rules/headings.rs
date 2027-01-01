// Copyright 2026 Matias Miranda Noriega (NullPtrError)
// SPDX-License-Identifier: MPL-2.0

//! `heading-text` (Quality): a heading element holds one heading, neither a whole paragraph nor
//! only one line of a heading, and a paragraph holds no heading. People who use a screen reader go
//! from heading to heading.

use crate::fasthash::{FastMap, FastSet};
use std::collections::BTreeMap;

use crate::collector::IssueCollector;
use crate::content_model::{union, LeafKind, PageContent};
use crate::context::ValidationContext;
use crate::models::{quoted, Bounds, Occurrence};
use crate::rules::artifacted::text as leaf_text;
use crate::rules::link_color::link_areas;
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
        let leaves = content.sequence_leaves(*stream, *mcid)?;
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

/// Whether `right` continues `left` horizontally on the same visual line.
/// When `same_style` is true (inline section prefix in a preceding `P`), requires matching font,
/// height, and baseline with a word/tab gap up to 2.5x height. When false (same-level headings
/// split side by side on a banner), requires touching/tight spacing (<= 0.35x height) and at least
/// 50% vertical overlap.
fn continues_beside(left: &Line, right: &Line, same_style: bool) -> bool {
    if left.page != right.page {
        return false;
    }
    let (hl, hr) = (left.bounds.height(), right.bounds.height());
    let min_h = hl.min(hr);
    if min_h <= 0.0 || right.bounds.right <= left.bounds.right {
        return false;
    }
    let gap = right.bounds.left - left.bounds.right;
    if same_style {
        left.font.is_some()
            && left.font == right.font
            && (hl - hr).abs() <= 1.0
            && (left.bounds.bottom - right.bounds.bottom).abs() <= 0.35 * min_h
            && gap >= -0.35 * min_h
            && gap <= 2.5 * min_h
    } else {
        let overlap =
            left.bounds.top.min(right.bounds.top) - left.bounds.bottom.max(right.bounds.bottom);
        overlap >= 0.5 * min_h && gap >= -0.35 * min_h && gap <= 0.35 * min_h
    }
}

/// Whether an element already known to have no visible text holds no non-text structural content
/// (no forms, figures, tables, or annotations) and can safely be skipped when pairing consecutive
/// sibling elements.
fn is_ignorable_empty(model: &StructureModel, element: usize) -> bool {
    let mut stack = vec![element];
    let mut seen = 0usize;
    while let Some(el) = stack.pop() {
        seen += 1;
        if seen > LOOKED_AT {
            return false;
        }
        let mapped = model.elements[el].mapped.as_str();
        if matches!(
            mapped,
            "Form" | "Figure" | "Formula" | "Table" | "Annot" | "Link"
        ) || model.annotations(el).next().is_some()
        {
            return false;
        }
        stack.extend(model.kid_elements(el));
    }
    true
}

/// Whether a heading text is already a complete declarative sentence (multiple words ending with
/// `.`), so a following heading is a separate statement rather than a continuation.
fn ends_complete_sentence(text: &str) -> bool {
    let trimmed =
        text.trim_end_matches(['"', '\'', ')', ']', '\u{201D}', '\u{2019}', '\u{BB}', ' ']);
    trimmed.ends_with('.') && trimmed.split_whitespace().nth(1).is_some()
}

/// Unwraps single-child `Div` / `NonStruct` wrappers (up to 4 levels deep) when they hold no direct
/// content of their own.
fn unwrap_single_wrapper(model: &StructureModel, mut index: usize) -> usize {
    for _ in 0..4 {
        let elem = &model.elements[index];
        if !matches!(elem.mapped.as_str(), "Div" | "NonStruct") || !elem.content.is_empty() {
            break;
        }
        let mut kids = model.kid_elements(index);
        let Some(only) = kids.next() else { break };
        if kids.next().is_some() {
            break;
        }
        index = only;
    }
    index
}

/// Whether `element` holds two non-blank text pieces on the same horizontal visual line separated
/// by a wide column gap (`> 3x` text height), such as side-by-side form column headers
/// (`"Taxpayer A"` / `"Taxpayer B"`).
fn has_column_gap(model: &StructureModel, element: usize, pages: &[PageContent]) -> bool {
    let mut prev: Option<Line> = None;
    let mut stack = vec![element];
    let mut seen = 0usize;
    while let Some(el) = stack.pop() {
        seen += 1;
        if seen > LOOKED_AT {
            break;
        }
        for line in pieces(model, el, pages).flatten() {
            if let Some(last) = &prev {
                if last.page == line.page {
                    let min_h = last.bounds.height().min(line.bounds.height());
                    let v_ov = last.bounds.top.min(line.bounds.top)
                        - last.bounds.bottom.max(line.bounds.bottom);
                    if min_h > 0.0
                        && v_ov >= 0.5 * min_h
                        && line.bounds.left - last.bounds.right > 3.0 * min_h
                    {
                        return true;
                    }
                }
            }
            prev = Some(line);
        }
        let span_kids: Vec<usize> = model
            .kid_elements(el)
            .filter(|&k| model.elements[k].mapped == "Span")
            .collect();
        stack.extend(span_kids.into_iter().rev());
    }
    false
}

/// First and last visible text piece in `index`, falling back into `Span` children when `index`
/// holds no direct text MCIDs.
fn text_ends<'a>(
    model: &'a StructureModel,
    index: usize,
    pages: &'a [PageContent],
) -> Option<(Line<'a>, Line<'a>)> {
    if let Some(pair) = ends(model, index, pages) {
        return Some(pair);
    }
    let mut first: Option<Line<'a>> = None;
    let mut last: Option<Line<'a>> = None;
    let mut stack = vec![index];
    let mut seen = 0usize;
    while let Some(el) = stack.pop() {
        seen += 1;
        if seen > LOOKED_AT {
            break;
        }
        for line in pieces(model, el, pages).flatten() {
            if first.is_none() {
                first = Some(Line {
                    page: line.page,
                    bounds: line.bounds,
                    font: line.font,
                });
            }
            last = Some(line);
        }
        let span_kids: Vec<usize> = model
            .kid_elements(el)
            .filter(|&k| model.elements[k].mapped == "Span")
            .collect();
        stack.extend(span_kids.into_iter().rev());
    }
    Some((first?, last?))
}

/// Whether `text` is a standalone section/numbering prefix label (such as `"C."`, `"1."`, `"1.2"`,
/// `"(a)"`, `"IV."`) rather than a prose word.
fn is_heading_prefix(text: &str) -> bool {
    let s = trimmed(text);
    if s.is_empty() || s.len() > 12 || s.chars().any(char::is_whitespace) {
        return false;
    }
    let core = s
        .trim_start_matches(['(', '['])
        .trim_end_matches(['.', ')', ']', ':']);
    if core.is_empty() {
        return false;
    }
    let has_punct = core.len() < s.len();
    // Numeric or dotted/dashed section number: "1.", "1.2", "1.2.3.", "2)", "(1)", "A-1."
    let numeric = core
        .bytes()
        .all(|b| b.is_ascii_digit() || matches!(b, b'.' | b'-'))
        && core.bytes().next().is_some_and(|b| b.is_ascii_digit())
        && core.bytes().last().is_some_and(|b| b.is_ascii_digit())
        && !core.contains("..")
        && (has_punct || core.contains('.'));
    if numeric {
        return true;
    }
    if !has_punct {
        return false;
    }
    // Single letter label: "A.", "C.", "a)", "(b)", "D:"
    if core.len() == 1 && core.bytes().all(|b| b.is_ascii_alphabetic()) {
        return true;
    }
    // Short Roman numeral label: "II.", "IV.", "(iii)"
    let all_upper = core.bytes().all(|b| matches!(b, b'I' | b'V' | b'X' | b'L'));
    let all_lower = core.bytes().all(|b| matches!(b, b'i' | b'v' | b'x' | b'l'));
    (all_upper || all_lower) && (2..=5).contains(&core.len())
}

/// Whether `token` (after trimming enclosing punctuation) is a short section designator code such
/// as `"1"`, `"2.1"`, `"A"`, `"I"`, `"IV"`, `"I-A"`, `"II-B"`, or `"2A"`.
fn is_designator_code(token: &str) -> bool {
    let core = token
        .trim_start_matches(['(', '['])
        .trim_end_matches(['.', ')', ']', ':', '-', '–', '—']);
    if core.is_empty() || core.len() > 8 || core.contains("..") || core.contains("--") {
        return false;
    }
    if !core
        .bytes()
        .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'-'))
    {
        return false;
    }
    let is_roman = |s: &str| {
        !s.is_empty()
            && s.len() <= 5
            && (s.bytes().all(|b| matches!(b, b'I' | b'V' | b'X' | b'L'))
                || s.bytes().all(|b| matches!(b, b'i' | b'v' | b'x' | b'l')))
    };
    let is_single_letter = |s: &str| s.len() == 1 && s.bytes().all(|b| b.is_ascii_alphabetic());
    let is_number = |s: &str| !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit());
    let is_num_letter = |s: &str| {
        s.len() >= 2
            && s.bytes().next().is_some_and(|b| b.is_ascii_digit())
            && s.bytes().last().is_some_and(|b| b.is_ascii_alphabetic())
            && s[..s.len() - 1].bytes().all(|b| b.is_ascii_digit())
    };
    core.split(['.', '-']).all(|part| {
        is_number(part) || is_roman(part) || is_single_letter(part) || is_num_letter(part)
    })
}

/// Whether `text` is a standalone section/part designator heading such as `"Part I"`, `"Part I-A"`,
/// `"Section 2"`, `"Chapter 4"`, or `"Appendix B"` with no trailing title words.
fn is_section_designator(text: &str) -> bool {
    const KEYWORDS: &[&str] = &[
        "part",
        "section",
        "sec",
        "chapter",
        "ch",
        "article",
        "art",
        "step",
        "schedule",
        "appendix",
        "annex",
        "exhibit",
        "module",
        "unit",
        "phase",
        "stage",
        "partie",
        "chapitre",
        "teil",
        "kapitel",
        "abschnitt",
        "parte",
        "sección",
        "seccion",
        "sezione",
        "capítulo",
        "capitulo",
        "capitolo",
    ];
    let s = trimmed(text);
    if s.is_empty() || s.len() > 20 {
        return false;
    }
    let mut parts = s.split_whitespace();
    let (Some(kw), Some(code), None) = (parts.next(), parts.next(), parts.next()) else {
        return false;
    };
    let kw_clean = kw.trim_end_matches('.').to_lowercase();
    KEYWORDS.contains(&kw_clean.as_str()) && is_designator_code(code)
}

/// Whether two single-line same-level headings sit on the same horizontal row within a section
/// badge/tab gap (`<= 3.0x` height) with compatible line heights, where the left heading is a
/// standalone prefix/designator (such as `"Part I"` or `"Part I-A"`).
fn continues_beside_prefix(left: &Line, right: &Line) -> bool {
    if left.page != right.page {
        return false;
    }
    let (hl, hr) = (left.bounds.height(), right.bounds.height());
    let min_h = hl.min(hr);
    let max_h = hl.max(hr);
    if min_h <= 0.0 || right.bounds.right <= left.bounds.right || (max_h - min_h) > 0.4 * max_h {
        return false;
    }
    let overlap =
        left.bounds.top.min(right.bounds.top) - left.bounds.bottom.max(right.bounds.bottom);
    let gap = right.bounds.left - left.bounds.right;
    overlap >= 0.5 * min_h && gap >= -0.35 * min_h && gap <= 3.0 * min_h
}

/// Checks whether a large heading (`>= 14 pt` and `>= 1.3x` body size) has an immediately preceding
/// line directly above it on the same page in the exact same font and size belonging to a different
/// non-heading element (e.g. a two-line title whose first line was left in a `P` or `Figure`).
fn preceding_line_above(
    model: &StructureModel,
    pages: &[PageContent],
    heading: usize,
    first: &Line,
    usual_size: f64,
    is_heading: &impl Fn(usize) -> bool,
) -> Option<String> {
    const MIN_LARGE_PT: f64 = 14.0;
    const LARGE_RATIO: f64 = 1.3;
    let h = first.bounds.height();
    let font = first.font?;
    if h < MIN_LARGE_PT
        || !usual_size.is_finite()
        || usual_size <= 0.0
        || h < LARGE_RATIO * usual_size
    {
        return None;
    }
    let page = page_by_number(pages, first.page)?;
    let mut by_owner: FastMap<usize, Vec<(Bounds, String)>> = FastMap::default();
    for leaf in &page.leaves {
        if leaf.kind != LeafKind::Text || leaf.artifact || leaf.font_object.as_deref() != Some(font)
        {
            continue;
        }
        let owner = leaf
            .mcid_mark()
            .and_then(|m| m.owner.as_deref())
            .and_then(|o| model.index_of(o));
        let Some(owner) = owner else { continue };
        if owner == heading {
            continue;
        }
        for i in 0..leaf.string_count() {
            let Some(rect) = leaf.bounds(i).map(Bounds::in_order) else {
                continue;
            };
            if (rect.height() - h).abs() > 1.0 {
                continue;
            }
            let gap = rect.bottom - first.bounds.top;
            if gap < -0.25 * h || gap > 0.5 * h {
                continue;
            }
            let s: String = leaf_text(leaf, i).collect();
            if s.trim().is_empty() {
                continue;
            }
            by_owner.entry(owner).or_default().push((rect, s));
        }
    }
    let mut best: Option<(f64, String)> = None;
    for (owner, mut pieces) in by_owner {
        // Skip headings, Title elements, ancestors/descendants of `heading`, and tables/forms/links/notes.
        let excluded = std::iter::once(owner)
            .chain(model.ancestors(owner))
            .any(|idx| {
                idx == heading
                    || is_heading(idx)
                    || is_title_name(&model.elements[idx].role)
                    || model.elements[idx].pdf2_type() == Some("Title")
                    || matches!(
                        model.elements[idx].mapped.as_str(),
                        "Table"
                            | "Form"
                            | "Link"
                            | "TOC"
                            | "TOCI"
                            | "Note"
                            | "FENote"
                            | "Caption"
                            | "Artifact"
                    )
            })
            || model.ancestors(heading).any(|idx| idx == owner);
        if excluded {
            continue;
        }
        crate::fasthash::shell_sort_by(&mut pieces, |a, b| {
            a.0.left
                .total_cmp(&b.0.left)
                .then_with(|| a.0.bottom.total_cmp(&b.0.bottom))
        });
        let band_bottom = pieces[0].0.bottom;
        let mut line_bounds: Option<Bounds> = None;
        let mut line_text = String::new();
        let mut prev_right: Option<f64> = None;
        for (rect, s) in pieces {
            if (rect.bottom - band_bottom).abs() > 0.35 * h {
                continue;
            }
            if let Some(pr) = prev_right {
                if rect.left - pr > 0.15 * h
                    && !line_text.ends_with(char::is_whitespace)
                    && !s.starts_with(char::is_whitespace)
                {
                    line_text.push(' ');
                }
            }
            line_text.push_str(&s);
            prev_right = Some(prev_right.map_or(rect.right, |pr| pr.max(rect.right)));
            line_bounds = union(line_bounds, rect);
        }
        let Some(bounds) = line_bounds else { continue };
        let overlap = bounds.right.min(first.bounds.right) - bounds.left.max(first.bounds.left);
        let min_w = bounds.width().min(first.bounds.width());
        let aligned = (bounds.left - first.bounds.left).abs() <= 1.5 * h
            || (min_w > 0.0 && overlap >= 0.5 * min_w);
        if !aligned {
            continue;
        }
        let text = trimmed(&line_text);
        let has_letters = text.chars().filter(|c| c.is_alphabetic()).nth(2).is_some();
        let ends_sentence = text.ends_with(['.', '!', '?', ':', ';']);
        if !has_letters || ends_sentence {
            continue;
        }
        let gap = (bounds.bottom - first.bounds.top).abs();
        if best.as_ref().is_none_or(|(b_gap, _)| gap < *b_gap) {
            best = Some((gap, text.chars().take(QUOTED).collect()));
        }
    }
    best.map(|(_, text)| text)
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
    ctx: &ValidationContext,
    model: &StructureModel,
    pages: &[PageContent],
    texts: &Texts,
    is_heading: impl Fn(usize) -> bool,
) -> (Vec<(usize, String)>, Vec<usize>) {
    // How many headings have a style, and the first of them.
    let mut headings: FastMap<Style, (usize, usize)> = FastMap::default();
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
    let starts = starts_of_parts(ctx, model, pages, texts, &paragraphs, is_alike);
    let mut found: BTreeMap<usize, String> = (starts
        .into_iter()
        .map(|(index, how)| (index, how.to_string())))
    .collect();
    let is_long = |index: usize| {
        let text = start_of_text(model, index, pages, 4 * LONGEST_ALIKE + 4);
        trimmed(&text).chars().nth(LONGEST_ALIKE).is_some()
    };
    let mut page_links: FastMap<u32, Vec<Bounds>> = FastMap::default();
    let is_covered_by_link = |index: usize, page_links: &mut FastMap<u32, Vec<Bounds>>| -> bool {
        let loc = model.location(index);
        let (Some(pg), Some(b)) = (loc.page_number, loc.bounds.map(Bounds::in_order)) else {
            return false;
        };
        let area = b.width() * b.height();
        if area <= 0.0 {
            return false;
        }
        let areas = page_links.entry(pg).or_insert_with(|| {
            page_by_number(pages, pg).map_or_else(Vec::new, |p| link_areas(ctx, p))
        });
        areas.iter().any(|l| {
            let l = l.in_order();
            let iw = (b.right.min(l.right) - b.left.max(l.left)).max(0.0);
            let ih = (b.top.min(l.top) - b.bottom.max(l.bottom)).max(0.0);
            iw * ih >= 0.8 * area
        })
    };
    for (index, tenths, first) in titles {
        if (is_larger(tenths) && !is_long(index) || found.contains_key(&index))
            && !is_covered_by_link(index, &mut page_links)
        {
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

/// Whether `text` begins with a numbered FAQ item prefix such as `"65. "` or `"Q12: "`.
fn starts_with_question_number(text: &str) -> bool {
    let s = text.strip_prefix(['Q', 'q']).unwrap_or(text);
    let digits = s.bytes().take_while(u8::is_ascii_digit).count();
    if !(1..=4).contains(&digits) {
        return false;
    }
    let rest = &s[digits..];
    rest.starts_with(". ") || rest.starts_with(") ") || rest.starts_with(": ")
}

/// Whether `text` contains a complete question sentence before additional clarifying text
/// (requiring whitespace, closing punctuation, or a capitalized sentence start after the question
/// mark so URL query strings do not match).
fn has_interior_question(text: &str) -> bool {
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        if matches!(c, '?' | '\u{FF1F}' | '\u{61F}')
            && chars.peek().is_some_and(|next| {
                next.is_whitespace()
                    || next.is_uppercase()
                    || matches!(next, ')' | '"' | '\u{201D}')
            })
        {
            return true;
        }
    }
    false
}

/// Whether a long heading is a question, which is the heading of its answer.
fn is_question(model: &StructureModel, index: usize, pages: &[PageContent]) -> bool {
    /// So many times as long as another heading.
    const LONGER: usize = 4;
    let text = start_of_text(model, index, pages, 4 * LONGER * LONGEST + 4);
    let text = trimmed(&text);
    if text.chars().nth(LONGER * LONGEST).is_some() {
        return false;
    }
    let end = text.trim_end_matches([')', '"', '\u{201D}', '\u{BB}', ' ']);
    if end.ends_with(['?', '\u{FF1F}', '\u{61F}']) {
        return true;
    }
    if !starts_with_question_number(text) || !has_interior_question(text) {
        return false;
    }
    let tag = model.elements[index].mapped.as_str();
    let parent = model.elements[index].parent;
    let mut sibling_questions = 0usize;
    for (other, el) in model.elements.iter().enumerate() {
        if other == index || el.parent != parent || el.mapped != tag {
            continue;
        }
        let s = start_of_text(model, other, pages, 4 * LONGER * LONGEST + 4);
        let s = trimmed(&s);
        let s_end = s.trim_end_matches([')', '"', '\u{201D}', '\u{BB}', ' ']);
        if s_end.ends_with(['?', '\u{FF1F}', '\u{61F}']) {
            sibling_questions += 1;
            if sibling_questions >= 2 {
                return true;
            }
        }
    }
    false
}

/// Whether two texts start with the same word.
fn is_same_word(a: &str, b: &str) -> bool {
    let first = |text: &str| Some(text.split_whitespace().next()?.to_lowercase());
    first(a).is_some_and(|word| word.chars().all(char::is_alphabetic) && first(b) == Some(word))
}

/// Whether a short heading is actually a form symbol legend (such as `"* = required"` or
/// `"* = mandatory"`) rather than a section title.
fn is_legend_key(text: &str) -> bool {
    let t = trimmed(text);
    if t.chars().count() > 40 {
        return false;
    }
    let Some(rest) = t.strip_prefix(['*', '\u{2020}', '\u{2021}']) else {
        return false;
    };
    let rest = rest.trim_start();
    let Some(after) = rest.strip_prefix('=') else {
        return false;
    };
    after.chars().filter(|c| c.is_alphabetic()).count() >= 3
}

/// Summarizes the painted text style (min/max font size, whether any leaf is bold, and whether
/// any leaf uses chromatic colour) of structure element `index` across `pages`.
fn heading_leaf_style(
    model: &StructureModel,
    index: usize,
    pages: &[PageContent],
) -> Option<(f64, f64, bool, bool)> {
    let mut min_pt = f64::INFINITY;
    let mut max_pt = 0.0_f64;
    let mut any_bold = false;
    let mut any_chromatic = false;
    let mut any_leaf = false;
    for pg in pages {
        if model.pages(index).bounds_on(pg.page_number).is_none() {
            continue;
        }
        for content in &model.elements[index].content {
            let crate::structure_model::ContentRef::Mcid {
                page: Some(pnum),
                stream,
                mcid,
                ..
            } = *content
            else {
                continue;
            };
            if pnum != pg.page_number {
                continue;
            }
            let Some(leaves) = pg.sequence_leaves(stream, mcid) else {
                continue;
            };
            for &li in leaves {
                let leaf = &pg.leaves[li];
                if leaf.kind != LeafKind::Text || leaf.artifact {
                    continue;
                }
                any_leaf = true;
                let pt = crate::rules::contrast::effective_font_size_pt(leaf);
                if pt.is_finite() && pt > 0.0 {
                    min_pt = min_pt.min(pt);
                    max_pt = max_pt.max(pt);
                }
                if crate::rules::contrast::is_bold_font(model.doc, leaf)
                    || crate::rules::contrast::is_drawn_bold(leaf, pt)
                {
                    any_bold = true;
                }
                if let Some([r, g, b]) = leaf.raw.get_rgb("fillColor") {
                    let spread = r.max(g).max(b) - r.min(g).min(b);
                    if spread >= 0.12 {
                        any_chromatic = true;
                    }
                }
            }
        }
    }
    (any_leaf && max_pt > 0.0).then_some((min_pt, max_pt, any_bold, any_chromatic))
}

/// Whether `index` is a regular-weight, body-sized, single complete sentence tagged as a heading
/// that has no subsequent prose, list, table, or figure content anywhere after it in the document
/// (for example, a closing confirmation note before a Submit button, or a plain paragraph wrongly
/// tagged as `H2`–`H6` under a larger styled heading when no `P` body text exists yet).
fn is_closing_sentence_heading(
    model: &StructureModel,
    index: usize,
    pages: &[PageContent],
    texts: &Texts,
    text: &str,
) -> bool {
    let t = trimmed(text);
    let chars = t.chars().count();
    let word_count = t.split_whitespace().count();
    if !(16..=140).contains(&chars)
        || !t.ends_with('.')
        || !t.starts_with(char::is_uppercase)
        || crate::rules::lists::starts_with_label(t)
    {
        return false;
    }
    // Check that no prose/table/list/heading content follows this heading in document order.
    let has_later_content = (index + 1..model.elements.len()).any(|j| {
        let role = model.elements[j].mapped.as_str();
        !matches!(
            role,
            "Form" | "Annot" | "Link" | "Artifact" | "NonStruct" | "Div" | "Sect" | "Part" | "Art"
        ) && !trimmed(&start_of_text(model, j, pages, 24)).is_empty()
    });
    if has_later_content {
        return false;
    }
    let Some((_, max_pt, any_bold, any_chromatic)) = heading_leaf_style(model, index, pages) else {
        return false;
    };
    if any_bold {
        return false;
    }
    // Branch 1: document has established non-heading body prose.
    let has_non_heading_block = texts.blocks.iter().any(|b| {
        !matches!(
            model.elements[b.element].mapped.as_str(),
            "H" | "H1" | "H2" | "H3" | "H4" | "H5" | "H6"
        )
    });
    let usual = &texts.usual;
    if has_non_heading_block && usual.size > 0.0 && usual.size.is_finite() {
        return chars >= 20 && word_count >= 5 && max_pt <= 1.05 * usual.size;
    }
    // Branch 2: document has no `P` body prose (e.g. a minimal document whose only paragraph was
    // tagged as `H2`..`H6` directly under a larger styled heading). Require an unstyled dark
    // sentence (`<= 13 pt`, `>= 4` words) below a strictly larger styled higher-level heading,
    // and ensure other headings in the document do not also end with a full stop.
    let own_level = match model.elements[index].mapped.as_str() {
        "H2" => 2u8,
        "H3" => 3,
        "H4" => 4,
        "H5" => 5,
        "H6" => 6,
        _ => return false,
    };
    if word_count < 4 || max_pt > 13.0 || any_chromatic {
        return false;
    }
    let mut has_styled_parent_heading = false;
    for prev in 0..index {
        let prev_level = match model.elements[prev].mapped.as_str() {
            "H1" => Some(1u8),
            "H2" => Some(2),
            "H3" => Some(3),
            "H4" => Some(4),
            "H5" => Some(5),
            "H6" => Some(6),
            _ => None,
        };
        let Some(pl) = prev_level else {
            continue;
        };
        let prev_text = start_of_text(model, prev, pages, 4 * LONGEST + 4);
        if trimmed(&prev_text).ends_with('.') {
            return false;
        }
        if pl < own_level {
            if let Some((_, prev_max_pt, prev_bold, prev_chromatic)) =
                heading_leaf_style(model, prev, pages)
            {
                if prev_max_pt >= 1.2 * max_pt
                    && (prev_bold || prev_chromatic || prev_max_pt >= 1.35 * max_pt)
                {
                    has_styled_parent_heading = true;
                }
            }
        }
    }
    has_styled_parent_heading
}

pub(crate) fn check_heading_text(
    ctx: &ValidationContext,
    model: &StructureModel,
    pages: &[PageContent],
    texts: &Texts,
    collector: &mut IssueCollector,
) {
    check_headings_in_text(ctx, model, pages, texts, collector);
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
        } else if is_legend_key(&text) {
            report(
                index,
                "heading-text/paragraph",
                "Heading holds a whole paragraph of text",
                format!(
                    "{} is a symbol legend rather than a heading",
                    quoted(trimmed(&text))
                ),
            );
        } else if is_closing_sentence_heading(model, index, pages, texts, &text) {
            report(
                index,
                "heading-text/paragraph",
                "Heading holds a whole paragraph of text",
                format!(
                    "{} is a plain body-sized sentence with no section content below it",
                    quoted(trimmed(&text))
                ),
            );
        }
    }
    // A heading without a text helps nobody.
    let has_text = |index: usize| !trimmed(&start_of_text(model, index, pages, 40)).is_empty();
    if !(0..model.elements.len()).any(|i| is_heading(i) && has_text(i)) {
        check_untagged_headings(ctx, model, pages, texts, collector);
        return;
    }
    let (paragraphs, list_items) = untagged_headings(ctx, model, pages, texts, is_heading);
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
    let mut split_reported: FastSet<usize> = FastSet::default();
    for kids in std::iter::once(roots.as_slice()).chain(inner) {
        // Both split-heading sibling cases require the second element of the pair (`next_el`) to
        // be a heading with text. Scanning backwards only from each heading kid skips containers
        // with no headings and avoids walking non-adjacent siblings.
        for i in 1..kids.len() {
            let Kid::Element(el) = kids[i] else {
                continue;
            };
            let next_el = unwrap_single_wrapper(model, el);
            if !is_heading(next_el) || !has_text(next_el) {
                continue;
            }
            let mut first_el = None;
            for prev in kids[..i].iter().rev() {
                let Kid::Element(p) = *prev else {
                    break;
                };
                let unwrapped = unwrap_single_wrapper(model, p);
                if has_text(unwrapped) {
                    first_el = Some(unwrapped);
                    break;
                }
                if !is_ignorable_empty(model, unwrapped) {
                    break;
                }
            }
            let Some(first_el) = first_el else {
                continue;
            };
            let level = |index: usize| model.elements[index].mapped.as_str();
            // Case 1: Inline section numbering prefix in a preceding `P` right beside a heading.
            if level(first_el) == "P" && is_heading(next_el) && !texts.entries.contains(&next_el) {
                let prev_text = start_of_text(model, first_el, pages, 4 * 16);
                let prev_trimmed = trimmed(&prev_text);
                if is_heading_prefix(prev_trimmed) {
                    if let (Some((p_first, p_last)), Some((h_first, _))) = (
                        text_ends(model, first_el, pages),
                        text_ends(model, next_el, pages),
                    ) {
                        let single_line = p_first.page == p_last.page
                            && (p_first.bounds.bottom - p_last.bounds.bottom).abs()
                                <= 0.25 * p_first.bounds.height().max(1.0);
                        if single_line && continues_beside(&p_last, &h_first, true) {
                            split_reported.insert(next_el);
                            report(
                                next_el,
                                "heading-text/split",
                                "Heading goes on in a separate heading element",
                                format!(
                                    "The prefix {} before this heading is in a separate paragraph",
                                    quoted(prev_trimmed)
                                ),
                            );
                        }
                    }
                }
                continue;
            }
            if !is_heading(first_el) || level(first_el) != level(next_el) {
                continue;
            }
            let (Some((first_start, line)), Some((below, _))) = (
                text_ends(model, first_el, pages),
                text_ends(model, next_el, pages),
            ) else {
                continue;
            };
            let text = start_of_text(model, next_el, pages, 4 * QUOTED);
            let text = trimmed(&text);
            let own = start_of_text(model, first_el, pages, 4 * QUOTED);
            let own_trimmed = trimmed(&own);
            let own_full = start_of_text(model, first_el, pages, 4 * LONGEST);
            let own_full_trimmed = trimmed(&own_full);
            let single_line_first = first_start.page == line.page
                && (first_start.bounds.bottom - line.bounds.bottom).abs()
                    <= 0.25 * line.bounds.height().max(1.0);
            let own_is_prefix =
                is_heading_prefix(own_full_trimmed) || is_section_designator(own_full_trimmed);
            let text_is_prefix = is_heading_prefix(text) || is_section_designator(text);
            let vertical = goes_on(&line, &below);
            let horizontal = !vertical
                && (continues_beside(&line, &below, false)
                    || (single_line_first
                        && own_is_prefix
                        && !text_is_prefix
                        && text.chars().filter(|c| c.is_alphabetic()).count() >= 2
                        && continues_beside_prefix(&line, &below)));
            if !vertical && !horizontal {
                continue;
            }
            // A number starts a heading of its own on a new line, and so does a repeated opening
            // word: "Part G", "Part H". Complete sentences ending in '.', '!', or '?' also do not
            // continue into a second heading. On the same touching line ("Form" + "1040"), a
            // number continues the title unless both halves are standalone prefixes.
            let is_next = is_same_word(own_trimmed, text)
                || (!own_is_prefix && ends_complete_sentence(own_full_trimmed))
                || (vertical
                    && (text.starts_with(char::is_numeric)
                        || text.contains('\t')
                        || has_column_gap(model, next_el, pages)))
                || (horizontal && own_is_prefix && text_is_prefix);
            if is_next {
                continue;
            }
            let quoted_text: String = text.chars().take(QUOTED).collect();
            split_reported.insert(first_el);
            split_reported.insert(next_el);
            report(
                first_el,
                "heading-text/split",
                "Heading goes on in a separate heading element",
                format!("The next heading goes on with {quoted_text}"),
            );
        }
    }
    // Case 3: Large heading whose first line sits immediately above it in a different non-heading
    // element with the exact same font and size.
    for index in
        (0..model.elements.len()).filter(|&i| is_heading(i) && !split_reported.contains(&i))
    {
        let Some((first_line, _)) = text_ends(model, index, pages) else {
            continue;
        };
        let own = start_of_text(model, index, pages, 4 * QUOTED);
        let own_trimmed = trimmed(&own);
        if own_trimmed.is_empty() || own_trimmed.starts_with(char::is_numeric) {
            continue;
        }
        if let Some(above_text) = preceding_line_above(
            model,
            pages,
            index,
            &first_line,
            texts.usual.size,
            &is_heading,
        ) {
            if !is_same_word(&above_text, own_trimmed) {
                report(
                    index,
                    "heading-text/split",
                    "Heading goes on in a separate heading element",
                    format!(
                        "The line above starts this heading with {}",
                        quoted(&above_text)
                    ),
                );
            }
        }
    }
    check_list_headings(texts, &list_items, collector);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn heading_prefix_matches_section_markers_only() {
        for ok in [
            "A.", "C.", "D.", "1.", "1.2", "1.2.3.", "2)", "(a)", "(1)", "IV.", "ii.",
        ] {
            assert!(is_heading_prefix(ok), "expected prefix: {ok}");
        }
        for no in [
            "",
            "Note:",
            "Tip:",
            "Step",
            "1",
            "A",
            "Part 1",
            "1.2.3.4.5.6.7",
            "A..B",
        ] {
            assert!(!is_heading_prefix(no), "expected non-prefix: {no}");
        }
    }

    #[test]
    fn section_designator_matches_prefix_labels_only() {
        for ok in [
            "Part I",
            "Part I-A",
            "Part I-B",
            "Part II:",
            "Part 1.",
            "Section 2",
            "Sec. 3.1",
            "Chapter IV",
            "Appendix A",
            "Step 2A",
            "Schedule B",
            "Teil 2",
            "Partie I",
        ] {
            assert!(is_section_designator(ok), "expected designator: {ok}");
        }
        for no in [
            "",
            "Part",
            "Part Time",
            "Section Chief",
            "Article Summary",
            "Part I Overview",
            "Step by Step",
            "Overview",
            "Form 8879",
        ] {
            assert!(!is_section_designator(no), "expected non-designator: {no}");
        }
    }
}
