// Copyright 2026 Matias Miranda Noriega (NullPtrError)
// SPDX-License-Identifier: MPL-2.0

//! `running-header` (ISO 14289-1, 7.8): a text that pages repeat in the same place of their margins
//! is most likely a running header or footer, which has to be an artifact. Nothing in the file says
//! so for sure, so this only asks for a look.

use crate::collector::IssueCollector;
use crate::content_model::{union, Leaf, LeafKind, Mark, PageContent};
use crate::fasthash::{FastHasher, FastMap, FastSet};
use crate::models::{quoted, Bounds, Occurrence};
use crate::rules::artifacted::{body, intersects, text, REPEATED_ON};
use crate::rules::contrast::{effective_font_size_pt, is_checked};
use crate::rules::fonts::invisible;
use crate::rules::readable::is_shown;
use crate::rules::reading_order::turned;
use crate::rules::text::page_by_number;
use crate::rules::text_runs::neighbours;
use crate::structure_model::StructureModel;
use std::cell::OnceCell;
use std::hash::{Hash, Hasher};

/// How many characters a running header has at most.
const LONGEST: usize = 300;
/// How many of the numbers of a text may be the page number.
const NUMBERS: usize = 4;
/// Left and right pages can have different headers, so that each is on every other page.
const NEXT: u32 = 2;

#[derive(Clone, Copy, PartialEq, Eq, Hash)]
enum Edge {
    Top,
    Bottom,
    Side,
}

/// What one structure element or the pagination artifacts at one edge show on a page.
struct Text {
    page: u32,
    /// Pagination artifacts have no structure element.
    element: Option<usize>,
    bounds: Bounds,
    edge: Edge,
    /// Empty if it cannot be a running header.
    text: String,
    /// The size of its largest characters.
    points: f64,
    /// See [`keys`].
    keys: Vec<u64>,
}

impl Text {
    fn new(page: u32, element: Option<usize>, bounds: Bounds) -> Self {
        Self {
            page,
            element,
            bounds,
            edge: Edge::Side,
            text: String::new(),
            points: 0.0,
            keys: Vec::new(),
        }
    }

    fn add(&mut self, leaf: &Leaf, i: usize, rect: Bounds, points: f64) {
        self.bounds = union(Some(self.bounds), rect).unwrap_or(rect);
        self.points = self.points.max(points);
        if self.text.len() <= LONGEST {
            self.text.extend(text(leaf, i).take(LONGEST + 1));
        }
    }

    /// Whether it is a title, such as that of a slide: its type is clearly larger than all text in
    /// the body of its page. A single letter in large type can be the one of an appendix.
    fn is_title(&self, largest_in_body: f64) -> bool {
        const LARGER: f64 = 1.4;
        const DISPLAY_TOP_PT: f64 = 24.0;
        const DISPLAY_TOP_LARGER: f64 = 1.35;
        let characters = self.text.chars().filter(|c| c.is_alphanumeric());
        let larger = self.points >= LARGER * largest_in_body
            || (self.edge == Edge::Top
                && self.points >= DISPLAY_TOP_PT
                && self.points >= DISPLAY_TOP_LARGER * largest_in_body);
        largest_in_body > 0.0 && larger && characters.take(2).count() == 2
    }

    /// Whether `other` is between this and the edge of the page.
    fn is_inside_of(&self, other: &Bounds) -> bool {
        /// How far the boxes of two lines may overlap.
        const OVERLAP: f64 = 1.0;
        match self.edge {
            Edge::Top => other.bottom >= self.bounds.top - OVERLAP,
            Edge::Bottom => other.top <= self.bounds.bottom + OVERLAP,
            Edge::Side => false,
        }
    }
}

/// The pages that have a text in the same place.
#[derive(Default)]
struct Repeated {
    last: u32,
    pages: u32,
    /// How many of them follow each other, up to the last one and at most.
    run: u32,
    longest_run: u32,
}

impl Repeated {
    fn add(&mut self, page: u32) {
        if self.last == page {
            return;
        }
        let follows = self.pages > 0 && page - self.last <= NEXT;
        self.run = if follows { self.run + 1 } else { 1 };
        self.longest_run = self.longest_run.max(self.run);
        self.pages += 1;
        self.last = page;
    }
}

pub fn check_running_headers(
    model: &StructureModel,
    pages: &[PageContent],
    part: u32,
    collector: &mut IssueCollector,
) {
    if pages.is_empty() {
        return;
    }
    let total_pages = pages.len() as u32;
    let check_repeated = pages.len() >= REPEATED_ON as usize;
    let mut texts: Vec<Text> = Vec::new();
    let mut elements: FastMap<usize, MarginElement> = Default::default();
    let mut artifacts: Vec<Bounds> = Vec::new();
    for page in pages {
        texts_in_margins(
            model,
            page,
            total_pages,
            &mut texts,
            &mut elements,
            &mut artifacts,
            part == 1 && check_repeated,
        );
    }
    let repeated = if check_repeated {
        let first = repeated(&texts);
        let found: FastSet<u32> = texts
            .iter()
            .filter(|text| text.element.is_some() && repeated_on(&first, text) > 0)
            .map(|text| text.page)
            .collect();
        let copies = if found.len() >= 2 {
            copies(pages, &found)
        } else {
            FastSet::default()
        };
        if copies.is_empty() {
            first
        } else {
            texts.retain(|text| !copies.contains(&text.page));
            repeated(&texts)
        }
    } else {
        Repetitions::default()
    };
    // Only PDF/UA-1 has a clause about running headers.
    let standards: &[&str] = if part == 1 { &["pdfua"] } else { &["quality"] };
    for on_page in texts.chunk_by(|a, b| a.page == b.page) {
        let times: Vec<u32> = on_page.iter().map(|t| repeated_on(&repeated, t)).collect();
        let others: Vec<&Text> = on_page
            .iter()
            .zip(&times)
            .filter_map(|(text, &times)| (times == 0 && text.element.is_some()).then_some(text))
            .collect();
        let largest = OnceCell::new();
        let body_chars = OnceCell::new();
        for (text, &times) in on_page.iter().zip(&times) {
            // Pagination lines use the displayed page. Tagged elements keep
            // their original geometry throughout.
            let turn = if text.element.is_none() {
                let Some(page) = page_by_number(pages, text.page) else {
                    continue;
                };
                page.rotation
            } else {
                0
            };
            // The first line under a title can be the same on several pages.
            let is_outermost = !others.iter().any(|other| {
                !std::ptr::eq(text, *other) && text.is_inside_of(&turned(&other.bounds, turn))
            });
            let below_footer = if is_outermost {
                None
            } else if times == 0
                && !check_repeated
                && text.edge == Edge::Bottom
                && text.element.is_some()
                && bare_page_number(&text.text, text.page)
            {
                let mut below = others.iter().copied().filter(|other| {
                    !std::ptr::eq(text, *other) && text.is_inside_of(&other.bounds)
                });
                match (below.next(), below.next()) {
                    (Some(footer), None) => Some(footer),
                    _ => continue,
                }
            } else {
                continue;
            };
            if times > 0 {
                if text.element.is_some_and(|e| !can_be_running(model, e)) {
                    continue;
                }
                let largest = largest.get_or_init(|| largest_in_body(pages, text.page));
                if text.is_title(*largest) {
                    continue;
                }
                // Report coordinates stay in PDF user space, for the viewer to turn once.
                let place = Occurrence::at(Some(text.page), Some(turned(&text.bounds, 360 - turn)));
                let Some(element) = text.element else {
                    let edge = if text.edge == Edge::Top {
                        "Top"
                    } else {
                        "Bottom"
                    };
                    collector.add_issue(
                        "pagination-subtype/missing",
                        "Check whether this repeated pagination artifact needs a header or footer subtype",
                        "warning",
                        &["quality"],
                        place.about(format!("{edge} margin, pattern on {times} pages. This page shows {}", quoted(&text.text))),
                    );
                    continue;
                };
                collector.add_issue(
                    "running-header/tagged",
                    "Text in the margin is the same on several pages but is tagged as content; a running header or footer must be an artifact",
                    "warning",
                    standards,
                    place
                        .in_element(element)
                        .about(format!("On {times} pages: {}", quoted(&text.text))),
                );
                continue;
            }
            let Some(element) = text.element else {
                continue;
            };
            if text.text.is_empty()
                || text.edge == Edge::Side
                || !can_be_page_number(model, element)
            {
                continue;
            }
            let largest = largest.get_or_init(|| largest_in_body(pages, text.page));
            if text.is_title(*largest) {
                continue;
            }
            let is_page_number = (below_footer.is_none()
                && explicit_page_label(&text.text, text.page, total_pages))
                || (!check_repeated
                    && text.edge == Edge::Bottom
                    && bare_page_number(&text.text, text.page)
                    && is_isolated_bottom_page_number(
                        model,
                        pages,
                        text,
                        element,
                        *largest,
                        &body_chars,
                        below_footer,
                    ));
            if is_page_number {
                collector.add_issue(
                    "running-header/page-number",
                    "Page number in the margin is tagged as content; a running header, footer or page number must be an artifact",
                    "warning",
                    standards,
                    Occurrence::at(Some(text.page), Some(text.bounds))
                        .in_element(element)
                        .about(quoted(&text.text)),
                );
            }
        }
    }
    for page in pages {
        check_margin_line_numbers(model, page, standards, collector);
    }
    if pages.len() == 2 {
        check_two_page_running_header(model, pages, &texts, standards, collector);
    }
}

/// Extracts standalone positive integer tokens (excluding 4-digit year-like numbers `1900..=2100`)
/// appearing in the same vertical margin band (`bottom - 6 ..= top + 6`) on `page`, regardless
/// of whether they are tagged, marked as artifacts, or untagged.
fn band_page_numbers(page: &PageContent, bottom: f64, top: f64) -> Vec<u32> {
    let mut nums = Vec::new();
    for leaf in &page.leaves {
        if leaf.kind != LeafKind::Text || !is_shown(leaf) || invisible(leaf) {
            continue;
        }
        for i in 0..leaf.string_count() {
            let Some(rect) = leaf.bounds(i).map(Bounds::in_order) else {
                continue;
            };
            if rect.top < bottom - 6.0 || rect.bottom > top + 6.0 {
                continue;
            }
            let s: String = text(leaf, i).collect();
            for tok in s.split_whitespace() {
                if (1..=5).contains(&tok.len()) && tok.bytes().all(|b| b.is_ascii_digit()) {
                    if let Ok(n) = tok.parse::<u32>() {
                        if n >= 1 && !(1900..=2100).contains(&n) && !nums.contains(&n) {
                            nums.push(n);
                        }
                    }
                }
            }
        }
    }
    nums
}

/// On a 2-page document, detects an identical outermost top- or bottom-margin text repeated at the
/// same vertical position on both pages when not larger than body prose and paired with consecutive
/// page numbers (`N` on page 1, `N + 1` on page 2) in the same margin band (for example, a 2-page
/// excerpt from a numbered report or journal).
fn check_two_page_running_header(
    model: &StructureModel,
    pages: &[PageContent],
    texts: &[Text],
    standards: &[&str],
    collector: &mut IssueCollector,
) {
    let [p1, p2] = pages else { return };
    if p1.rotation % 360 != 0 || p2.rotation % 360 != 0 {
        return;
    }
    let page1_texts: Vec<&Text> = texts
        .iter()
        .filter(|t| t.page == p1.page_number && t.element.is_some())
        .collect();
    let page2_texts: Vec<&Text> = texts
        .iter()
        .filter(|t| t.page == p2.page_number && t.element.is_some())
        .collect();
    let is_outermost = |t: &Text, peers: &[&Text]| {
        !peers
            .iter()
            .any(|o| !std::ptr::eq(t, *o) && t.is_inside_of(&o.bounds))
    };
    let is_plain_running = |el: usize| {
        can_be_running(model, el)
            && !std::iter::once(el)
                .chain(model.ancestors(el))
                .any(|i| matches!(model.elements[i].mapped.as_str(), "Figure" | "Formula"))
    };
    let body1 = largest_in_body(pages, p1.page_number);
    let body2 = largest_in_body(pages, p2.page_number);
    for &t1 in &page1_texts {
        let Some(el1) = t1.element else { continue };
        if !matches!(t1.edge, Edge::Top | Edge::Bottom)
            || t1.text.is_empty()
            || t1.text.len() > 120
            || t1.text.chars().filter(|c| c.is_alphabetic()).count() < 2
            || !is_plain_running(el1)
            || !is_outermost(t1, &page1_texts)
            || (body1 > 0.0 && t1.points > 1.05 * body1)
        {
            continue;
        }
        let norm1 = t1.text.trim();
        let Some(&t2) = page2_texts.iter().find(|&&t2| {
            let Some(el2) = t2.element else { return false };
            t2.edge == t1.edge
                && t2.text.trim() == norm1
                && (t1.bounds.bottom - t2.bounds.bottom).abs() <= 4.0
                && (t1.bounds.top - t2.bounds.top).abs() <= 4.0
                && is_plain_running(el2)
                && is_outermost(t2, &page2_texts)
                && (body2 <= 0.0 || t2.points <= 1.05 * body2)
        }) else {
            continue;
        };
        let Some(el2) = t2.element else { continue };
        let nums1 = band_page_numbers(p1, t1.bounds.bottom, t1.bounds.top);
        if nums1.is_empty() {
            continue;
        }
        let nums2 = band_page_numbers(p2, t2.bounds.bottom, t2.bounds.top);
        if !nums1
            .iter()
            .any(|&n| !nums2.contains(&n) && nums2.contains(&(n + 1)) && !nums1.contains(&(n + 1)))
        {
            continue;
        }
        for (t, el) in [(t1, el1), (t2, el2)] {
            collector.add_issue(
                "running-header/tagged",
                "Text in the margin is the same on several pages but is tagged as content; a running header or footer must be an artifact",
                "warning",
                standards,
                Occurrence::at(Some(t.page), Some(t.bounds))
                    .in_element(el)
                    .about(format!("On 2 pages: {}", quoted(norm1))),
            );
        }
    }
}

/// Whether `element` (or its ancestors) can hold tagged margin line numbers interrupting body prose.
fn can_be_line_number(model: &StructureModel, element: usize) -> bool {
    let mut around = std::iter::once(element).chain(model.ancestors(element));
    !around.any(|index| {
        let role = model.elements[index].mapped.as_str();
        let is_heading = role
            .strip_prefix('H')
            .is_some_and(|level| level.bytes().all(|digit| digit.is_ascii_digit()));
        is_heading
            || matches!(
                role,
                "Table"
                    | "TOC"
                    | "TOCI"
                    | "Form"
                    | "Annot"
                    | "Code"
                    | "Figure"
                    | "Formula"
                    | "Lbl"
                    | "Note"
                    | "FENote"
                    | "BibEntry"
                    | "Index"
                    | "Link"
                    | "Reference"
                    | "Title"
                    | "Artifact"
            )
    })
}

/// Nearest block-level prose ancestor (`P` or `LBody`) for grouping line numbers that interrupt
/// the same tagged paragraph or list body.
fn prose_container(model: &StructureModel, element: usize) -> Option<usize> {
    std::iter::once(element)
        .chain(model.ancestors(element))
        .find(|&index| matches!(model.elements[index].mapped.as_str(), "P" | "LBody"))
}

struct LinePiece {
    element: usize,
    container: Option<usize>,
    bounds: Bounds,
    text: String,
    points: f64,
    order: usize,
}

fn on_same_line(a: &Bounds, b: &Bounds) -> bool {
    let min_h = a.height().min(b.height());
    min_h > 0.0 && a.top.min(b.top) - a.bottom.max(b.bottom) > 0.45 * min_h
}

/// Detects consecutive left-margin line numbers tagged as real content inside body prose
/// (typically exported from word-processor line numbering), which interrupt screen readers
/// mid-sentence and must be marked as artifacts (ISO 14289-1, 7.8).
fn check_margin_line_numbers(
    model: &StructureModel,
    page: &PageContent,
    standards: &[&str],
    collector: &mut IssueCollector,
) {
    const MIN_CHAIN: usize = 5;
    const MIN_UNIT_STEPS: usize = 4;
    const MAX_LEFT_MARGIN_FRAC: f64 = 0.22;
    const ALIGN_TOL: f64 = 5.0;

    if page.rotation % 360 != 0 {
        return;
    }
    let Some(area) = page.crop_box.or(page.media_box).map(Bounds::in_order) else {
        return;
    };
    if !area.is_finite() || area.width() <= 0.0 || area.height() <= 0.0 {
        return;
    }
    let margin_limit = area.left + MAX_LEFT_MARGIN_FRAC * area.width();

    // Fast zero-allocation pre-check: a page cannot form a chain of MIN_CHAIN left-margin
    // integer line numbers unless at least MIN_CHAIN eligible left-margin digit strings exist.
    let mut digit_hits = 0usize;
    let mut pre_mark: Option<(*const std::sync::Arc<Mark>, bool)> = None;
    'pre: for leaf in &page.leaves {
        if leaf.kind != LeafKind::Text || leaf.artifact || !is_shown(leaf) || invisible(leaf) {
            continue;
        }
        let mut leaf_hits = 0usize;
        for (i, rect) in leaf.rects.iter().enumerate() {
            let Some(rect) = *rect else {
                continue;
            };
            if rect.left.max(rect.right) > margin_limit {
                continue;
            }
            let Some(glyphs) = leaf.strings.get(i) else {
                continue;
            };
            let mut has_digit = false;
            let mut all_digit_or_ws = true;
            for glyph in glyphs {
                let Some(t) = &glyph.text else {
                    continue;
                };
                for &b in t.as_bytes() {
                    if b.is_ascii_digit() {
                        has_digit = true;
                    } else if !b.is_ascii_whitespace() {
                        all_digit_or_ws = false;
                        break;
                    }
                }
                if !all_digit_or_ws {
                    break;
                }
            }
            if has_digit && all_digit_or_ws {
                leaf_hits += 1;
            }
        }
        if leaf_hits == 0 {
            continue;
        }
        let marks = leaf.marks.as_ptr();
        let eligible = match pre_mark {
            Some((known, ok)) if known == marks => ok,
            _ => {
                let ok = leaf
                    .mcid_mark()
                    .and_then(|mark| mark.owner.as_deref())
                    .and_then(|owner| model.index_of(owner))
                    .is_some_and(|el| can_be_line_number(model, el));
                pre_mark = Some((marks, ok));
                ok
            }
        };
        if eligible {
            digit_hits += leaf_hits;
            if digit_hits >= MIN_CHAIN {
                break 'pre;
            }
        }
    }
    if digit_hits < MIN_CHAIN {
        return;
    }

    // Collect non-artifact visible text tokens, merging adjacent glyphs/strings on the same row.
    let mut pieces: Vec<LinePiece> = Vec::new();
    let mut last_mark: Option<(*const std::sync::Arc<Mark>, usize, Option<usize>)> = None;
    let mut buf = String::new();
    let mut order = 0usize;
    for leaf in &page.leaves {
        if leaf.kind != LeafKind::Text || leaf.artifact || !is_shown(leaf) || invisible(leaf) {
            continue;
        }
        let marks = leaf.marks.as_ptr();
        let (element, container) = match last_mark {
            Some((known, element, container)) if known == marks => (element, container),
            _ => {
                let owner = leaf.mcid_mark().and_then(|mark| mark.owner.as_deref());
                let Some(element) = owner.and_then(|owner| model.index_of(owner)) else {
                    continue;
                };
                let container = prose_container(model, element);
                last_mark = Some((marks, element, container));
                (element, container)
            }
        };
        let points = effective_font_size_pt(leaf);
        if points <= 0.0 {
            continue;
        }
        for i in 0..leaf.string_count() {
            buf.clear();
            for part in text(leaf, i) {
                buf.push_str(part);
            }
            let trimmed = buf.trim();
            if trimmed.is_empty() {
                continue;
            }
            let Some(rect) = leaf.bounds(i).map(Bounds::in_order) else {
                continue;
            };
            order += 1;
            if let Some(prev) = pieces.last_mut() {
                let gap = rect.left - prev.bounds.right;
                if prev.element == element
                    && on_same_line(&prev.bounds, &rect)
                    && gap >= -0.3 * points
                    && gap <= 0.4 * points
                    && (prev.points - points).abs() <= 1.0
                {
                    prev.bounds = union(Some(prev.bounds), rect).unwrap_or(rect);
                    if prev.text.len() <= 24 {
                        prev.text.push_str(trimmed);
                    }
                    continue;
                }
            }
            pieces.push(LinePiece {
                element,
                container,
                bounds: rect,
                text: trimmed.chars().take(32).collect(),
                points,
                order,
            });
        }
    }
    if pieces.len() < MIN_CHAIN {
        return;
    }

    // Identify pure unsigned integer tokens in the left margin with no text to their left
    // and a clear horizontal gutter before any prose to their right.
    struct MarginNum {
        piece_idx: usize,
        value: u32,
        follows_same_line_prose: bool,
        prose_starts_lower: bool,
    }
    let mut candidates: Vec<MarginNum> = Vec::new();
    for (idx, p) in pieces.iter().enumerate() {
        if p.bounds.right > margin_limit || p.points > 16.0 || !can_be_line_number(model, p.element)
        {
            continue;
        }
        let s = p.text.trim();
        if s.is_empty()
            || s.len() > 5
            || s.starts_with('0')
            || !s.bytes().all(|b| b.is_ascii_digit())
        {
            continue;
        }
        let Ok(value) = s.parse::<u32>() else {
            continue;
        };
        if value == 0 {
            continue;
        }
        let mut blocked_left = false;
        let mut blocked_close_right = false;
        let mut follows_same_line_prose = false;
        let mut right_first_char: Option<(f64, char)> = None;
        for (other_idx, other) in pieces.iter().enumerate() {
            if other_idx == idx || !on_same_line(&p.bounds, &other.bounds) {
                continue;
            }
            if other.bounds.right <= p.bounds.left + 1.0 {
                blocked_left = true;
                break;
            }
            let gap = other.bounds.left - p.bounds.right;
            if gap < 0.6 * p.points {
                blocked_close_right = true;
                break;
            }
            if p.container.is_some()
                && other.container == p.container
                && other.order < p.order
                && other.text.chars().any(char::is_alphabetic)
            {
                follows_same_line_prose = true;
            }
            if let Some(first) = other.text.trim_start().chars().next() {
                if right_first_char.is_none_or(|(x, _)| other.bounds.left < x) {
                    right_first_char = Some((other.bounds.left, first));
                }
            }
        }
        if blocked_left || blocked_close_right {
            continue;
        }
        let prose_starts_lower = right_first_char.is_some_and(|(_, c)| c.is_lowercase());
        candidates.push(MarginNum {
            piece_idx: idx,
            value,
            follows_same_line_prose,
            prose_starts_lower,
        });
    }
    if candidates.len() < MIN_CHAIN {
        return;
    }

    // Sort top-to-bottom and find the longest aligned strictly increasing sequence.
    crate::fasthash::shell_sort_by(&mut candidates, |a, b| {
        pieces[b.piece_idx]
            .bounds
            .top
            .total_cmp(&pieces[a.piece_idx].bounds.top)
            .then_with(|| a.piece_idx.cmp(&b.piece_idx))
    });

    // Dynamic programming for longest valid increasing chain in an aligned left-margin column.
    let n = candidates.len();
    let mut best_len = vec![1usize; n];
    let mut best_unit = vec![0usize; n];
    let mut prev_idx = vec![None::<usize>; n];
    for i in 0..n {
        let cur = &candidates[i];
        let cur_b = &pieces[cur.piece_idx].bounds;
        for j in 0..i {
            let prev = &candidates[j];
            let prev_b = &pieces[prev.piece_idx].bounds;
            if cur.value <= prev.value || cur.value - prev.value > 5 {
                continue;
            }
            if cur_b.top > prev_b.bottom + 0.4 * prev_b.height() {
                continue;
            }
            let aligned = (cur_b.right - prev_b.right).abs() <= ALIGN_TOL
                || (cur_b.left - prev_b.left).abs() <= ALIGN_TOL;
            if !aligned {
                continue;
            }
            let cand_len = best_len[j] + 1;
            let cand_unit = best_unit[j] + usize::from(cur.value == prev.value + 1);
            if (cand_len, cand_unit) > (best_len[i], best_unit[i]) {
                best_len[i] = cand_len;
                best_unit[i] = cand_unit;
                prev_idx[i] = Some(j);
            }
        }
    }
    let Some(end) = (0..n).max_by_key(|&i| (best_len[i], best_unit[i])) else {
        return;
    };
    if best_len[end] < MIN_CHAIN || best_unit[end] < MIN_UNIT_STEPS {
        return;
    }

    let mut chain: Vec<usize> = Vec::with_capacity(best_len[end]);
    let mut cur = Some(end);
    while let Some(i) = cur {
        chain.push(i);
        cur = prev_idx[i];
    }
    chain.reverse();

    // Require that the sequence actually interrupts prose inside at least one shared P/LBody
    // container (distinguishing typographic line numbers from numbered lists and form lines).
    let mut per_container: FastMap<usize, usize> = Default::default();
    let mut follows_prose_count = 0usize;
    let mut continuation_count = 0usize;
    let mut column_right = 0.0f64;
    for &ci in &chain {
        let m = &candidates[ci];
        let p = &pieces[m.piece_idx];
        column_right = column_right.max(p.bounds.right);
        if let Some(c) = p.container {
            *per_container.entry(c).or_default() += 1;
        }
        if m.follows_same_line_prose {
            follows_prose_count += 1;
        }
        if m.prose_starts_lower {
            continuation_count += 1;
        }
    }
    let shared_container_with_prose = per_container.iter().any(|(&container, &count)| {
        if count < 2 {
            return false;
        }
        let alpha_chars: usize = pieces
            .iter()
            .filter(|p| p.container == Some(container) && p.bounds.left > column_right + 2.0)
            .map(|p| p.text.chars().filter(|c| c.is_alphabetic()).count())
            .sum();
        alpha_chars >= 20
    });
    if !shared_container_with_prose || (follows_prose_count == 0 && continuation_count < 2) {
        return;
    }

    let first = &candidates[chain[0]];
    let last = &candidates[*chain.last().unwrap()];
    let mut box_bounds: Option<Bounds> = None;
    for &ci in &chain {
        box_bounds = union(box_bounds, pieces[candidates[ci].piece_idx].bounds);
    }
    let first_el = pieces[first.piece_idx].element;
    let count = chain.len();
    collector.add_issue(
        "running-header/line-numbers",
        "Line numbers in the margin are tagged as content; margin line numbers must be artifacts",
        "warning",
        standards,
        Occurrence::at(Some(page.page_number), box_bounds)
            .in_element(first_el)
            .about(format!(
                "Line numbers {}\u{2013}{} ({count} tagged in the margin)",
                first.value, last.value
            )),
    );
}

/// The size of the largest body text on a page, or 0. Isolated display numerals or drop caps
/// (size buckets with fewer than 6 alphanumeric characters across the body) do not mask a real
/// slide title when the page has normal body prose.
fn largest_in_body(pages: &[PageContent], page: u32) -> f64 {
    const MIN_BUCKET_CHARS: usize = 6;
    let page = page_by_number(pages, page);
    let body = page.and_then(|p| Some((p, body(&p.crop_box.or(p.media_box)?))));
    let Some((page, body)) = body else { return 0.0 };
    let mut buckets: Vec<(u32, f64, usize)> = Vec::new();
    let mut overall = 0.0f64;
    for leaf in &page.leaves {
        if leaf.kind != LeafKind::Text {
            continue;
        }
        let mut chars = 0usize;
        for i in 0..leaf.string_count() {
            if leaf.bounds(i).is_some_and(|b| intersects(&b, &body)) {
                chars += text(leaf, i)
                    .flat_map(str::chars)
                    .filter(|c| c.is_alphanumeric())
                    .count();
            }
        }
        if chars == 0 {
            continue;
        }
        let pt = effective_font_size_pt(leaf);
        if pt <= 0.0 {
            continue;
        }
        overall = overall.max(pt);
        let key = (pt * 2.0).round() as u32;
        if let Some((_, max_pt, count)) = buckets.iter_mut().find(|(k, _, _)| *k == key) {
            *max_pt = max_pt.max(pt);
            *count += chars;
        } else {
            buckets.push((key, pt, chars));
        }
    }
    let substantial = buckets
        .iter()
        .filter(|(_, _, count)| *count >= MIN_BUCKET_CHARS)
        .map(|(_, max_pt, _)| *max_pt)
        .fold(0.0, f64::max);
    if substantial > 0.0 {
        substantial
    } else {
        overall
    }
}

// A tagged line and an artifact must each repeat in their own right.
type Repetitions = FastMap<(bool, u64), Repeated>;

fn repeated(texts: &[Text]) -> Repetitions {
    let mut repeated = Repetitions::default();
    for text in texts {
        for &key in &text.keys {
            repeated
                .entry((text.element.is_some(), key))
                .or_default()
                .add(text.page);
        }
    }
    repeated
}

/// How many pages have a text in the same place, if enough of them follow each other.
fn repeated_on(repeated: &Repetitions, text: &Text) -> u32 {
    let found = text
        .keys
        .iter()
        .filter_map(|&key| repeated.get(&(text.element.is_some(), key)));
    let found = found.filter(|found| found.longest_run >= REPEATED_ON);
    found.map(|found| found.pages).max().unwrap_or(0)
}

/// Strict positive-area rectangle intersection when both boxes are already `in_order()`.
#[inline]
fn intersects_ordered(a: &Bounds, b: &Bounds) -> bool {
    a.right > b.left && a.left < b.right && a.top > b.bottom && a.bottom < b.top
}

/// Those of the pages with the numbers `wanted` that show nothing else in their bodies than others
/// do, such as the copies of a form. Their margins say nothing about running headers.
fn copies(pages: &[PageContent], wanted: &FastSet<u32>) -> FastSet<u32> {
    let mut all_strings: Vec<(u64, u32)> = Vec::new();
    let mut page_ranges: Vec<(u32, std::ops::Range<usize>)> = Vec::with_capacity(wanted.len());
    for page in pages.iter().filter(|p| wanted.contains(&p.page_number)) {
        let start = all_strings.len();
        let Some(body) = page
            .crop_box
            .or(page.media_box)
            .map(|b| body(&b).in_order())
        else {
            page_ranges.push((page.page_number, start..start));
            continue;
        };
        for leaf in &page.leaves {
            if leaf.kind != LeafKind::Text {
                continue;
            }
            for (i, rect) in leaf.rects.iter().enumerate() {
                let Some(rect) = *rect else {
                    continue;
                };
                if !intersects_ordered(&rect.in_order(), &body) {
                    continue;
                }
                let Some(glyphs) = leaf.strings.get(i) else {
                    continue;
                };
                let mut text_hasher = FastHasher::default();
                let mut letters = 0u32;
                for glyph in glyphs {
                    let Some(t) = &glyph.text else {
                        continue;
                    };
                    let bytes = t.as_bytes();
                    if bytes.len() == 1 && bytes[0] < 0x80 {
                        let b = bytes[0];
                        text_hasher.write_u32(u32::from(b));
                        letters += u32::from(b.is_ascii_alphanumeric());
                    } else if bytes.is_ascii() {
                        for &b in bytes {
                            text_hasher.write_u32(u32::from(b));
                            letters += u32::from(b.is_ascii_alphanumeric());
                        }
                    } else {
                        for c in t.as_str().chars() {
                            text_hasher.write_u32(c.into());
                            letters += u32::from(c.is_alphanumeric());
                        }
                    }
                }
                if letters == 0 {
                    continue;
                }
                text_hasher.write_u32(u32::MAX);
                let place =
                    [rect.left, rect.bottom, rect.right, rect.top].map(|n| n.round() as i64);
                place.hash(&mut text_hasher);
                all_strings.push((text_hasher.finish(), letters));
            }
        }
        page_ranges.push((page.page_number, start..all_strings.len()));
    }
    // For each string the last page that has it, and whether another one has it too.
    let mut shared: FastMap<u64, (u32, bool)> =
        FastMap::with_capacity_and_hasher(all_strings.len().min(131_072), Default::default());
    for (page, range) in &page_ranges {
        for &(string, _) in &all_strings[range.clone()] {
            let (first, is_shared) = shared.entry(string).or_insert((*page, false));
            *is_shared |= first != page;
        }
    }
    let is_copy = |strings: &[(u64, u32)]| {
        let (mut own, mut common) = (0usize, 0usize);
        for &(string, letters) in strings {
            *(if shared[&string].1 {
                &mut common
            } else {
                &mut own
            }) += letters as usize;
        }
        own <= common
    };
    let copies = page_ranges
        .iter()
        .filter(|(_, range)| is_copy(&all_strings[range.clone()]));
    copies.map(|(page, _)| *page).collect()
}

/// The number of an element in `texts`, and whether it has text in the body.
#[derive(Default)]
struct MarginElement {
    number: Option<usize>,
    in_body: bool,
}

/// Fast check for whether every glyph text in string `i` of `leaf` is whitespace-only.
#[inline]
fn is_blank_string(leaf: &Leaf, i: usize) -> bool {
    let Some(glyphs) = leaf.strings.get(i) else {
        return true;
    };
    for glyph in glyphs {
        let Some(t) = &glyph.text else {
            continue;
        };
        let bytes = t.as_bytes();
        if bytes.len() == 1 && bytes[0] < 0x80 {
            if !bytes[0].is_ascii_whitespace() {
                return false;
            }
        } else if bytes.iter().any(|&b| b > b' ' && b < 0x7f) || !t.as_str().trim().is_empty() {
            return false;
        }
    }
    true
}

/// Adds what the elements of a page show in its margins.
fn texts_in_margins(
    model: &StructureModel,
    page: &PageContent,
    total_pages: u32,
    texts: &mut Vec<Text>,
    elements: &mut FastMap<usize, MarginElement>,
    artifacts: &mut Vec<Bounds>,
    pagination: bool,
) {
    let Some(area) = page.crop_box.or(page.media_box) else {
        return;
    };
    let pagination = pagination
        && area.is_finite()
        && area.right > area.left
        && area.top > area.bottom
        && matches!(page.rotation, 0 | 90 | 180 | 270);
    let displayed_body = body(&turned(&area, page.rotation));
    let body = body(&area);
    let (mut top, mut bottom) = (None, None);
    let from = texts.len();
    elements.clear();
    artifacts.clear();
    let mut last: Option<(*const std::sync::Arc<Mark>, usize, bool)> = None;
    let body_ordered = body.top > body.bottom;
    for leaf in &page.leaves {
        if leaf.kind != LeafKind::Text {
            continue;
        }
        if leaf.artifact {
            let mut marks = leaf.marks.iter().filter(|m| m.tag == "Artifact");
            let missing = pagination
                && marks.next().is_some_and(|m| {
                    m.kind.as_deref() == Some("Pagination") && m.subtype.is_none()
                })
                && marks.next().is_none()
                && is_checked(leaf)
                && leaf.raw.get_i64("renderMode") != Some(7);
            for i in 0..leaf.string_count() {
                let Some(rect) = leaf.bounds(i).map(Bounds::in_order) else {
                    continue;
                };
                if !missing
                    && body_ordered
                    && rect.bottom < body.top - 1.0
                    && rect.top > body.bottom + 1.0
                {
                    continue;
                }
                let word = text(leaf, i).any(|s| s.contains(char::is_alphanumeric));
                if !word && (!missing || text(leaf, i).all(|s| s.trim().is_empty())) {
                    continue;
                }
                // Only words block a tagged header. The artifact itself needs
                // all its pieces, including a slash between page numbers.
                if word {
                    artifacts.push(rect);
                }
                if !missing || !intersects(&rect, &area) {
                    continue;
                }
                let rect = turned(&rect, page.rotation);
                let line = if rect.bottom >= displayed_body.top {
                    &mut top
                } else if rect.top <= displayed_body.bottom {
                    &mut bottom
                } else {
                    continue;
                };
                let line = line.get_or_insert_with(|| Text::new(page.page_number, None, rect));
                // A page number and date can be separated by position alone.
                if !line.text.is_empty()
                    && line.text.len() <= LONGEST
                    && !line.text.ends_with(char::is_whitespace)
                    && neighbours(&line.bounds, &rect) != Some(false)
                    && !text(leaf, i)
                        .next()
                        .is_some_and(|s| s.starts_with(char::is_whitespace))
                {
                    line.text.push(' ');
                }
                line.add(leaf, i, rect, effective_font_size_pt(leaf));
            }
            continue;
        }
        let marks = leaf.marks.as_ptr();
        let (element, mut in_body) = match last {
            Some((known, element, in_body)) if known == marks => (element, in_body),
            _ => {
                let owner = leaf.mcid_mark().and_then(|mark| mark.owner.as_deref());
                let Some(element) = owner.and_then(|owner| model.index_of(owner)) else {
                    continue;
                };
                let in_body = elements.get(&element).is_some_and(|k| k.in_body);
                last = Some((marks, element, in_body));
                (element, in_body)
            }
        };
        let mut points = None;
        for i in 0..leaf.string_count() {
            let Some(rect) = leaf.bounds(i).map(Bounds::in_order) else {
                continue;
            };
            if intersects_ordered(&rect, &body) {
                if in_body {
                    continue;
                }
                if is_blank_string(leaf, i) {
                    continue;
                }
                elements.entry(element).or_default().in_body = true;
                in_body = true;
                last = Some((marks, element, true));
                continue;
            }
            if is_blank_string(leaf, i) {
                continue;
            }
            let known = elements.entry(element).or_default();
            let number = *known.number.get_or_insert_with(|| {
                texts.push(Text::new(page.page_number, Some(element), rect));
                texts.len() - 1
            });
            let points = *points.get_or_insert_with(|| effective_font_size_pt(leaf));
            texts[number].add(leaf, i, rect, points);
        }
    }
    // Leave isolated stamps and multi-line decorations alone. Without letters,
    // a number must advance with the page to get a match from keys().
    for line in [top, bottom].into_iter().flatten() {
        let words = line
            .text
            .split_whitespace()
            .filter(|s| s.contains(char::is_alphanumeric));
        if line.bounds.height() <= 2.0 * line.points
            && (words.take(2).count() == 2 || !line.text.contains(char::is_alphabetic))
        {
            texts.push(line);
        }
    }
    for found in &mut texts[from..] {
        let body = if found.element.is_none() {
            displayed_body
        } else {
            body
        };
        found.edge = match found.bounds {
            bounds if bounds.bottom >= body.top => Edge::Top,
            bounds if bounds.top <= body.bottom => Edge::Bottom,
            _ => Edge::Side,
        };
        // If there is an artifact further out, that is the running header.
        let blocked = found.element.is_some_and(|element| {
            elements[&element].in_body || artifacts.iter().any(|other| found.is_inside_of(other))
        });
        if blocked || found.text.len() > LONGEST {
            found.text.clear();
        }
        found.text.truncate(found.text.trim_end().len());
        found.keys = keys(
            found.page,
            total_pages,
            &found.bounds,
            found.edge,
            &found.text,
        )
        .collect();
    }
}

/// Whether an element can be a running header. Pages also repeat the header cells of a table that
/// goes on, links to other parts, fields, and the titles of slides.
fn can_be_running(model: &StructureModel, element: usize) -> bool {
    let mut around = std::iter::once(element).chain(model.ancestors(element));
    !around.any(|index| {
        let role = model.elements[index].mapped.as_str();
        let level = role.strip_prefix('H');
        level.is_some_and(|level| level.bytes().all(|digit| digit.is_ascii_digit()))
            || matches!(
                role,
                "Table" | "Link" | "Reference" | "Form" | "Annot" | "Title" | "TOC" | "Artifact"
            )
    })
}

/// Stricter role check for single-page / unrepeated margin page numbers: excludes list labels,
/// notes, captions, figures, formulas, and asides in addition to [`can_be_running`].
fn can_be_page_number(model: &StructureModel, element: usize) -> bool {
    if !can_be_running(model, element) {
        return false;
    }
    let mut around = std::iter::once(element).chain(model.ancestors(element));
    !around.any(|index| {
        matches!(
            model.elements[index].mapped.as_str(),
            "L" | "LI"
                | "Lbl"
                | "LBody"
                | "Note"
                | "FENote"
                | "Caption"
                | "Figure"
                | "Formula"
                | "Aside"
                | "BibEntry"
                | "Code"
                | "Index"
                | "TOCI"
        )
    })
}

/// Strips matching outer brackets, parentheses, or decorative dashes around a pagination label.
fn strip_label_frame(text: &str) -> &str {
    let mut s = text.trim();
    loop {
        let next = if let Some(inner) = s.strip_prefix('[').and_then(|t| t.strip_suffix(']')) {
            inner.trim()
        } else if let Some(inner) = s.strip_prefix('(').and_then(|t| t.strip_suffix(')')) {
            inner.trim()
        } else if let Some(inner) = s.strip_prefix('|').and_then(|t| t.strip_suffix('|')) {
            inner.trim()
        } else if let Some(inner) = s.strip_prefix('-').and_then(|t| t.strip_suffix('-')) {
            inner.trim()
        } else if let Some(inner) = s
            .strip_prefix('\u{2013}')
            .and_then(|t| t.strip_suffix('\u{2013}'))
        {
            inner.trim()
        } else if let Some(inner) = s
            .strip_prefix('\u{2014}')
            .and_then(|t| t.strip_suffix('\u{2014}'))
        {
            inner.trim()
        } else {
            break;
        };
        if next.is_empty() || next.len() == s.len() {
            break;
        }
        s = next;
    }
    s
}

fn is_page_keyword(word: &str) -> bool {
    let lower = word.to_lowercase();
    matches!(
        lower.as_str(),
        "page"
            | "pg"
            | "pg."
            | "p."
            | "seite"
            | "p\u{00e1}gina"
            | "pagina"
            | "sida"
            | "sivu"
            | "side"
            | "strona"
            | "blz"
            | "blz."
    )
}

fn is_of_keyword(word: &str) -> bool {
    let lower = word.to_lowercase();
    matches!(
        lower.as_str(),
        "of" | "von" | "sur" | "de" | "di" | "van" | "av" | "af"
    )
}

/// Whether `prefix` ends with a standalone page keyword immediately before a number
/// (e.g. `"Page "`, `"p. "`, `"Seite "`).
fn has_page_keyword_before(prefix: &str) -> bool {
    let trimmed = prefix.trim_end().trim_end_matches([':', '#']).trim_end();
    if trimmed.is_empty() {
        return false;
    }
    let start = trimmed
        .rfind(|c: char| !c.is_alphabetic() && c != '.')
        .map_or(0, |i| i + trimmed[i..].chars().next().unwrap().len_utf8());
    let token = &trimmed[start..];
    // Reject tokens like "S.p." where another letter and dot precede the keyword.
    if token.matches('.').count() > 1 || (token.contains('.') && !token.ends_with('.')) {
        return false;
    }
    is_page_keyword(token)
}

/// Whether the entire trimmed element text is an explicit `"Page N of M"`, `"Page N / M"`, or
/// `"N of M"` pagination label matching `page` and `total_pages`.
fn explicit_page_label(text: &str, page: u32, total_pages: u32) -> bool {
    let s = strip_label_frame(text).trim_end_matches('.').trim();
    if s.is_empty() || s.len() > 40 {
        return false;
    }
    let tokens: Vec<&str> = s.split_whitespace().collect();
    let parse_num = |tok: &str| -> Option<u32> {
        let digits = tok.trim_end_matches(['.', ',']);
        (!digits.is_empty() && digits.bytes().all(|b| b.is_ascii_digit()))
            .then(|| digits.parse().ok())
            .flatten()
    };
    match tokens.as_slice() {
        // "Page 1 of 1", "Page 1 / 1", "Seite 1 von 2"
        [kw, n, sep, m] if is_page_keyword(kw) && (*sep == "/" || is_of_keyword(sep)) => {
            parse_num(n) == Some(page) && parse_num(m) == Some(total_pages)
        }
        // "Page 1/1"
        [kw, pair] if is_page_keyword(kw) => {
            let Some((n, m)) = pair.split_once('/') else {
                return false;
            };
            parse_num(n) == Some(page) && parse_num(m) == Some(total_pages)
        }
        // "1 of 1", "1 von 2" (no bare "1/1" to avoid dates)
        [n, sep, m] if is_of_keyword(sep) => {
            parse_num(n) == Some(page) && parse_num(m) == Some(total_pages)
        }
        _ => false,
    }
}

/// Whether the entire trimmed element text is just the page number itself (with optional
/// symmetric decorative dashes, e.g. `"1"` or `"- 1 -"`).
fn bare_page_number(text: &str, page: u32) -> bool {
    let s = strip_label_frame(text);
    !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit()) && s.parse::<u32>().ok() == Some(page)
}

/// Counts alphanumeric characters inside the body box of `page`.
fn body_alnum_chars(page: &PageContent) -> usize {
    let Some(area) = page.crop_box.or(page.media_box).map(Bounds::in_order) else {
        return 0;
    };
    let inner = body(&area);
    let mut count = 0usize;
    for leaf in &page.leaves {
        if leaf.kind != LeafKind::Text || leaf.artifact {
            continue;
        }
        for i in 0..leaf.string_count() {
            let Some(rect) = leaf.bounds(i).map(Bounds::in_order) else {
                continue;
            };
            if intersects(&rect, &inner) {
                count += text(leaf, i)
                    .flat_map(str::chars)
                    .filter(|c| c.is_alphanumeric())
                    .count();
            }
        }
    }
    count
}

/// Guards bare bottom-margin page numbers on short (1-2 page) documents: tight bottom margin
/// (lowest 8% of page, or lowest 10% when centered directly above a single short centered footer
/// line with a clear gap above), normal/small font size, substantial body prose, and no other text
/// on the same horizontal band (such as a footnote number followed by note text).
fn is_isolated_bottom_page_number(
    model: &StructureModel,
    pages: &[PageContent],
    found: &Text,
    element: usize,
    largest_body: f64,
    body_chars: &OnceCell<usize>,
    below_footer: Option<&Text>,
) -> bool {
    const BOTTOM_BAND: f64 = 0.08;
    const BOTTOM_BAND_ABOVE_FOOTER: f64 = 0.10;
    const MIN_BODY_CHARS: usize = 200;
    const MAX_FONT_PT: f64 = 14.0;
    if found.points <= 0.0
        || found.points > MAX_FONT_PT
        || (largest_body > 0.0 && found.points >= largest_body * 1.4)
    {
        return false;
    }
    let Some(page) = page_by_number(pages, found.page) else {
        return false;
    };
    if page.rotation % 360 != 0 {
        return false;
    }
    let Some(area) = page.crop_box.or(page.media_box).map(Bounds::in_order) else {
        return false;
    };
    let band = if below_footer.is_some() {
        BOTTOM_BAND_ABOVE_FOOTER
    } else {
        BOTTOM_BAND
    };
    if found.bounds.top > area.bottom + band * area.height() {
        return false;
    }
    if let Some(footer) = below_footer {
        let page_w = area.width();
        let page_cx = 0.5 * (area.left + area.right);
        let found_cx = 0.5 * (found.bounds.left + found.bounds.right);
        let footer_cx = 0.5 * (footer.bounds.left + footer.bounds.right);
        let footer_text = footer.text.trim();
        let gap_below = found.bounds.bottom - footer.bounds.top;
        let footer_ok = page_w > 0.0
            && (found_cx - page_cx).abs() <= 0.08 * page_w
            && (footer_cx - page_cx).abs() <= 0.08 * page_w
            && (found_cx - footer_cx).abs() <= 0.06 * page_w
            && !footer_text.is_empty()
            && footer_text.len() <= 60
            && footer_text.split_whitespace().count() <= 8
            && footer_text.chars().any(char::is_alphabetic)
            && !footer_text.ends_with(['.', '?', '!', ':', ';'])
            && !footer_text.contains("___")
            && footer.points > 0.0
            && footer.points <= MAX_FONT_PT
            && (largest_body == 0.0 || footer.points <= largest_body * 1.1)
            && footer.bounds.height() <= 1.8 * footer.points.max(1.0)
            && footer.element.is_some_and(|e| can_be_page_number(model, e))
            && (-1.0..=3.0 * found.points).contains(&gap_below);
        if !footer_ok {
            return false;
        }
    }
    if *body_chars.get_or_init(|| body_alnum_chars(page)) < MIN_BODY_CHARS {
        return false;
    }
    // Reject if any other non-blank text leaf occupies the same horizontal band (or sits too close
    // above when relying on the slightly taller above-footer band).
    let min_above_gap = if below_footer.is_some() {
        1.5 * found.points
    } else {
        0.0
    };
    for leaf in &page.leaves {
        if leaf.kind != LeafKind::Text {
            continue;
        }
        let same_element = !leaf.artifact
            && leaf
                .mcid_mark()
                .and_then(|m| m.owner.as_deref())
                .and_then(|owner| model.index_of(owner))
                == Some(element);
        if same_element {
            continue;
        }
        for i in 0..leaf.string_count() {
            if text(leaf, i).all(|s| s.trim().is_empty()) {
                continue;
            }
            let Some(rect) = leaf.bounds(i).map(Bounds::in_order) else {
                continue;
            };
            if rect.bottom < found.bounds.top + min_above_gap && rect.top > found.bounds.bottom {
                return false;
            }
        }
    }
    true
}

/// Whether `range` is the first number in a parenthesized continuation/series suffix such as
/// `"Topic Title (3 of 6)"` or `"Topic Title (3/6)"` whose total `M` is smaller than the document
/// page count and which carries no page keyword.
fn is_parenthesized_series_counter(
    text: &str,
    range: &std::ops::Range<usize>,
    total_pages: u32,
) -> bool {
    let before = text[..range.start].trim_end();
    let Some(prefix) = before.strip_suffix('(') else {
        return false;
    };
    let prefix = prefix.trim_end();
    if !prefix.chars().any(char::is_alphabetic) || has_page_keyword_before(prefix) {
        return false;
    }
    let after = text[range.end..].trim_start();
    let rest = if let Some(r) = after.strip_prefix('/') {
        r
    } else {
        let kw_len = after
            .find(|c: char| !c.is_alphabetic())
            .unwrap_or(after.len());
        if kw_len == 0 || !is_of_keyword(&after[..kw_len]) {
            return false;
        }
        &after[kw_len..]
    };
    let rest = rest.trim_start();
    let digits_len = rest
        .find(|c: char| !c.is_ascii_digit())
        .unwrap_or(rest.len());
    if digits_len == 0 || digits_len > 5 {
        return false;
    }
    let Ok(series_total) = rest[..digits_len].parse::<u32>() else {
        return false;
    };
    if series_total < 2 || series_total >= total_pages {
        return false;
    }
    rest[digits_len..].trim_start().starts_with(')')
}

/// What two texts have in common if they are the same on their pages: the text and the left end,
/// the middle or the right end of its place. A number may count the pages. When an explicit page
/// keyword precedes an advancing number in the top or bottom margin, also emit an edge-level key
/// that tolerates small page-to-page position shifts.
fn keys<'t>(
    page: u32,
    total_pages: u32,
    bounds: &Bounds,
    edge: Edge,
    text: &'t str,
) -> impl Iterator<Item = u64> + 't {
    const SHIFTED_PAGE_TAG: u64 = 0x5041_4745_5348_4946;
    let (left, right, bottom) = (bounds.left, bounds.right, bounds.bottom.round() as i64);
    let across = [left, (left + right) / 2.0, right].map(|x| x.round() as i64);
    let has_letters = text.chars().any(char::is_alphabetic);
    let whole = has_letters.then_some((text.len()..text.len(), None, false));
    let numbers = numbers(text)
        .filter(move |(range, _)| !is_parenthesized_series_counter(text, range, total_pages))
        .map(move |(range, n)| {
            let shifted = edge != Edge::Side
                && has_letters
                && n >= 1
                && has_page_keyword_before(&text[..range.start]);
            (range, Some(n - i64::from(page)), shifted)
        });
    whole
        .into_iter()
        .chain(numbers)
        .flat_map(move |(range, number, shifted)| {
            let mut base = FastHasher::default();
            for part in [&text[..range.start], &text[range.end..]] {
                for c in part.chars().filter(|c| !c.is_whitespace()) {
                    base.write_u32(c.into());
                }
                base.write_u32(u32::MAX);
            }
            number.hash(&mut base);
            let template = base.finish();

            let mut exact = FastHasher::default();
            (template, bottom).hash(&mut exact);
            let text_at_y = exact.finish();
            let positioned = across.into_iter().enumerate().map(move |place| {
                let mut hasher = FastHasher::default();
                (text_at_y, place).hash(&mut hasher);
                hasher.finish()
            });
            let edge_key = shifted.then(|| {
                let mut hasher = FastHasher::default();
                (SHIFTED_PAGE_TAG, edge, template).hash(&mut hasher);
                hasher.finish()
            });
            positioned.chain(edge_key)
        })
}

/// The first numbers of a text that can be page numbers, and where they are.
fn numbers(text: &str) -> impl Iterator<Item = (std::ops::Range<usize>, i64)> + '_ {
    let mut from = 0;
    std::iter::from_fn(move || {
        let start = from + text[from..].find(|c: char| c.is_ascii_digit())?;
        let rest = &text[start..];
        let end = rest.find(|c: char| !c.is_ascii_digit());
        from = start + end.unwrap_or(rest.len());
        Some(start..from)
    })
    .take(NUMBERS)
    .filter(|range| range.len() <= 5)
    .filter_map(|range| Some((range.clone(), text[range].parse().ok()?)))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn same(a: (u32, &str, f64), b: (u32, &str, f64)) -> bool {
        let [a, b] = [a, b].map(|(page, text, left)| -> Vec<u64> {
            let bounds = Bounds::new(left, 20.0, left + 6.0 * text.len() as f64, 30.0);
            keys(page, 20, &bounds, Edge::Bottom, text).collect()
        });
        a.iter().any(|key| b.contains(key))
    }

    #[test]
    fn a_number_may_count_the_pages() {
        assert!(same((1, "Annual report", 72.0), (2, "Annual report", 72.0)));
        assert!(same((1, "Page 1 of 12", 72.0), (2, "Page 2 of 12", 72.0)));
        assert!(same((9, "11", 300.0), (12, "14", 300.0)));
        // The longer number begins further to the left, or in the middle.
        assert!(same((9, "9", 500.0), (10, "10", 494.0)));
        assert!(same((9, "9", 300.0), (10, "10", 297.0)));
        assert!(!same((1, "Annual report", 72.0), (2, "Annual plan", 72.0)));
        assert!(!same(
            (1, "Annual report", 72.0),
            (2, "Annual report", 90.0)
        ));
        assert!(!same((1, "12", 72.0), (2, "12", 72.0)));
        assert!(!same((1, "4.50", 72.0), (2, "6.10", 72.0)));
    }

    #[test]
    fn shifted_page_keyword_headers_match_across_edge() {
        let at = |page, x, y, text: &str| -> Vec<u64> {
            let bounds = Bounds::new(x, y, x + 6.0 * text.len() as f64, y + 12.0);
            keys(page, 20, &bounds, Edge::Top, text).collect()
        };
        let a = at(2, 39.0, 735.0, "Page 2. Newsletter November 2006");
        let b = at(4, 48.0, 724.0, "Page 4. Newsletter November 2006");
        assert!(a.iter().any(|k| b.contains(k)));
        // Non-page keywords still require matching positions.
        let s1 = at(1, 72.0, 742.0, "Step 1");
        let s2 = at(2, 84.0, 728.0, "Step 2");
        assert!(!s1.iter().any(|k| s2.contains(k)));
        // Different edges never match.
        let top = at(1, 72.0, 742.0, "Page 1");
        let bot: Vec<u64> = keys(
            2,
            20,
            &Bounds::new(82.0, 20.0, 120.0, 32.0),
            Edge::Bottom,
            "Page 2",
        )
        .collect();
        assert!(!top.iter().any(|k| bot.contains(k)));
        // Parenthesized continuation counters in a multi-slide title are not page numbers.
        let c1 = at(15, 16.0, 366.0, "What Does the New ID Mean? (3 of 6)");
        let c2 = at(16, 16.0, 366.0, "What Does the New ID Mean? (4 of 6)");
        assert!(!c1.iter().any(|k| c2.contains(k)));
        let c1_tight = at(15, 16.0, 366.0, "What Does the New ID Mean? (3of6)");
        let c2_tight = at(16, 16.0, 366.0, "What Does the New ID Mean? (4of6)");
        assert!(!c1_tight.iter().any(|k| c2_tight.contains(k)));
        // Real page counts matching total_pages or carrying a page keyword still match.
        let p1 = at(3, 16.0, 366.0, "Annual Report (3 of 20)");
        let p2 = at(4, 16.0, 366.0, "Annual Report (4 of 20)");
        assert!(p1.iter().any(|k| p2.contains(k)));
        let pk1 = at(3, 16.0, 366.0, "Annual Report Page (3 of 6)");
        let pk2 = at(4, 16.0, 366.0, "Annual Report Page (4 of 6)");
        assert!(pk1.iter().any(|k| pk2.contains(k)));
    }

    #[test]
    fn explicit_and_bare_page_labels() {
        assert!(explicit_page_label("Page 1 of 1", 1, 1));
        assert!(explicit_page_label("Page 2 / 4", 2, 4));
        assert!(explicit_page_label("Page 1/1", 1, 1));
        assert!(explicit_page_label("Seite 1 von 2", 1, 2));
        assert!(explicit_page_label("1 of 1", 1, 1));
        assert!(explicit_page_label("- Page 1 of 1 -", 1, 1));
        assert!(!explicit_page_label("Page 2 of 5", 1, 2));
        assert!(!explicit_page_label("1/1", 1, 1));
        assert!(!explicit_page_label("Part 1 of 1", 1, 1));
        assert!(bare_page_number("1", 1));
        assert!(bare_page_number("- 1 -", 1));
        assert!(!bare_page_number("2", 1));
        assert!(!bare_page_number("1.", 1));
    }
}
