// Copyright 2026 Matias Miranda Noriega (NullPtrError)
// SPDX-License-Identifier: MPL-2.0

//! `heading-text` (Quality): short lines in bold or larger letters with text below them look like
//! headings. In a document without heading tags, nothing else says where a part starts, so people
//! who use a screen reader have to read it from the start to the end. In one with some, they go
//! from heading to heading and miss the others.

use crate::collector::IssueCollector;
use crate::content_model::{union, union_all, LeafKind, PageContent};
use crate::context::ValidationContext;
use crate::fasthash::{FastMap, FastSet};
use crate::models::{quoted, Bounds, Occurrence};
use crate::pdf_utils::{get_dict, get_dict_entry, get_rect_resolved};
use crate::rules::annotations::{is_type, shown_on_page};
use crate::rules::artifacted::{body, intersects, text as leaf_text};
use crate::rules::contrast::{effective_font_size_pt, is_bold_font, is_drawn_bold};
use crate::rules::link_color::link_areas;
use crate::rules::lists::{start_of_text, trimmed};
use crate::rules::readable::is_shown;
use crate::rules::text::{page_by_number, page_index_by_number};
use crate::rules::texts::{
    same_rgb, Block, RowColumnSegment, Texts, Usual, LARGER, LONGEST, PLAIN, SMALLER,
};
use crate::rules::type_names::is_heading_name;
use crate::structure_model::{ContentRef, Kid, StructureModel};

const MOST_LINES: usize = 3;
/// Fewer letters are a number or a sign.
const LEAST_LETTERS: usize = 3;
/// The text below a heading has at least as many characters. Shorter lines are often an address.
const LEAST_BELOW: usize = 25;
/// How many short lines can be between a heading and the text, such as the name of the author.
const BETWEEN: usize = 3;
/// How far below a line the next one can be, in heights of the line.
const FURTHEST: f64 = 4.0;
/// How many horizontally disjoint blocks (same-line side badges or neighbouring columns) may sit
/// between a heading and the paragraph directly below it.
const MAX_SKIP: usize = 16;
/// Maximum non-whitespace character count of a short parenthetical badge beside a heading.
const MAX_BADGE_CHARS: usize = 30;
/// Side-by-side column headings must stay within this many font sizes of their column's left edge.
const MAX_COLUMN_OFFSET: f64 = 3.0;

/// So many texts in the order of the alphabet are terms.
const LEAST_TERMS: usize = 6;

/// With a number after them, these words start the text of a figure or table.
const CAPTIONS: &[&str] = &[
    "figure",
    "fig",
    "table",
    "tab",
    "chart",
    "exhibit",
    "abbildung",
    "abb",
    "tabelle",
    "tableau",
    "figura",
    "tabla",
    "tabela",
    "tabella",
    "figuur",
    "tabel",
];

/// Whether a text starts like that of a figure or table: "Figure 2: Trees".
pub(super) fn is_caption(text: &str) -> bool {
    let mut words = text.split_whitespace();
    let is_word = words.next().is_some_and(|word| {
        let word = word.trim_end_matches('.').to_lowercase();
        CAPTIONS.contains(&word.as_str())
    });
    let mut is_number = || (words.next()).is_some_and(|word| word.starts_with(char::is_numeric));
    is_word && is_number() && words.next().is_some()
}

/// Whether a short text in large or bold letters is something else than a heading: the text of a
/// figure, a line of a table of contents, a term or a source that is explained, a name or a date.
fn is_other(text: &str) -> bool {
    let words: Vec<&str> = text.split_whitespace().collect();
    let letters = |word: &str| word.chars().filter(|c| c.is_alphabetic()).count();
    let is_term = text.starts_with('[')
        || text.starts_with(char::is_lowercase) && !text.contains(char::is_uppercase);
    let is_year = |word: &&str| word.len() == 4 && word.bytes().all(|b| b.is_ascii_digit());
    let is_date = words.last().is_some_and(is_year)
        && words.iter().filter(|word| letters(word) > 0).count() == 1;
    // "Paul A. David", or "Ada Miller, PhD"
    let is_initial = |word: &&str| word.len() == 2 && word.ends_with('.') && letters(word) == 1;
    let has_initial = words.len() == 3 && is_initial(&words[1]) && letters(words[0]) > 1;
    let is_degree = |word: &str| {
        let capitals = word.chars().filter(|c| c.is_uppercase()).count();
        capitals >= 2 && letters(word) <= 5
    };
    let has_degree = text
        .split_once(", ")
        .is_some_and(|(name, rest)| !name.contains(',') && rest.split(", ").all(is_degree));
    let is_reference = text.starts_with("See ");
    let is_name = has_initial || has_degree;
    is_caption(text) || is_term || is_date || is_name || is_reference || text.contains("....")
}

/// Whether a text is likely to be an address or an entry of an index, such as "Fire doors  2.4" or
/// "See also Doors". In bold letters, the line above it is a name or a term.
fn is_entry(text: &str) -> bool {
    // Not the address of a website, or words without the blanks between them.
    let is_number = |word: &&str| {
        let digits = word.chars().filter(char::is_ascii_digit).count();
        digits > 0 && 2 * digits >= word.chars().filter(|c| c.is_alphabetic()).count()
    };
    let words = text.split_whitespace();
    let count = words.clone().count();
    let has_many_numbers = count > 3 && 4 * words.clone().filter(is_number).count() >= count;
    let text = trimmed(text);
    let ends_with_number =
        words.last().as_ref().is_some_and(is_number) && !text.ends_with(['.', ':', ')', ']']);
    let is_short = text.chars().count() <= LONGEST;
    let is_reference = text.starts_with("See ");
    has_many_numbers || is_short && (ends_with_number || is_reference)
}

impl Block {
    /// Whether the text alone can be a heading.
    fn is_title(&self) -> bool {
        self.is_title_with_period(false)
    }

    /// Whether the text alone can be a heading, optionally permitting a trailing period for
    /// explicit numbered/step headings followed directly by matching sub-items.
    fn is_title_with_period(&self, allow_period: bool) -> bool {
        let raw = trimmed(&self.text);
        let text = if allow_period {
            raw.strip_suffix('.').map_or(raw, trimmed)
        } else {
            raw
        };
        let letters = text.chars().filter(|c| c.is_alphabetic()).count();
        self.characters <= LONGEST
            && self.lines <= MOST_LINES
            && letters >= LEAST_LETTERS
            && !text.ends_with(['.', ',', ';'])
            && !is_other(text)
    }

    /// Whether a box is right below this text.
    fn is_above(&self, below: &Bounds, height: f64) -> bool {
        let gap = self.bounds.bottom - below.top;
        let shared = self.bounds.right.min(below.right) - self.bounds.left.max(below.left);
        shared > 0.0
            && gap >= -0.5 * self.last.height()
            && gap <= FURTHEST * self.last.height().max(height)
    }
}

fn overlaps_x(a: &Bounds, b: &Bounds) -> bool {
    a.right.min(b.right) - a.left.max(b.left) > 0.0
}

fn on_same_row(a: &Bounds, b: &Bounds) -> bool {
    let min_h = a.height().min(b.height());
    min_h > 0.0 && a.top.min(b.top) - a.bottom.max(b.bottom) > 0.5 * min_h
}

fn is_side_badge(block: &Block, other: &Block) -> bool {
    let text = trimmed(&other.text);
    other.lines == 1
        && other.characters <= MAX_BADGE_CHARS
        && other.bounds.left >= block.bounds.right
        && text.starts_with('(')
        && text.ends_with(')')
}

/// Whether `text` is a running-header page indicator such as `"Page 2"` or `"Seite 2"`, which
/// should not pair with a left-aligned header text as a pair of column headings.
fn is_page_label(text: &str) -> bool {
    const PAGE_WORDS: &[&str] = &["page", "seite", "página", "pagina", "strona"];
    let mut words = trimmed(text).split_whitespace();
    let Some(first) = words.next() else {
        return false;
    };
    let Some(second) = words.next() else {
        return false;
    };
    PAGE_WORDS.contains(&first.to_lowercase().as_str())
        && second.bytes().all(|b| b.is_ascii_digit())
}

/// Whether `blocks[at]` belongs to a row of side-by-side column headings: at least one other
/// heading-styled block with matching boldness and size sits on the same horizontal row on the
/// same page, and no plain (non-badge) body text sits on that row (which would indicate a form or
/// key-value row rather than column headings).
fn has_side_column_peer(blocks: &[Block], at: usize, usual: &Usual) -> bool {
    let block = &blocks[at];
    let start = at.saturating_sub(MAX_SKIP);
    let end = (at + MAX_SKIP + 1).min(blocks.len());
    let mut has_peer = false;
    for (idx, other) in blocks[start..end].iter().enumerate() {
        if start + idx == at
            || other.page != block.page
            || overlaps_x(&block.bounds, &other.bounds)
            || !on_same_row(&block.bounds, &other.bounds)
        {
            continue;
        }
        if is_side_badge(block, other) {
            continue;
        }
        if !usual.is_unlike(other) {
            return false;
        }
        if other.is_bold == block.is_bold
            && (other.size - block.size).abs() <= 0.5
            && other.is_title()
            && !is_page_label(&other.text)
        {
            has_peer = true;
        }
    }
    has_peer
}

/// The first of the next blocks that can be the text of a part that starts with `blocks[at]`.
/// Other headings, some short lines, a short parenthetical badge on the same line, or neighbouring
/// columns can be between them.
fn text_below<'a>(blocks: &'a [Block], at: usize, usual: &Usual) -> Option<&'a Block> {
    let block = &blocks[at];
    let next = &blocks[at + 1..];
    let (mut above, mut between) = (block, 0);
    let mut skipped_columns: Vec<Bounds> = Vec::new();
    let mut skipped_badges: usize = 0;
    let mut allow_columns: Option<bool> = None;
    for below in next {
        if above.page != below.page {
            return None;
        }
        if !above.is_above(&below.bounds, below.last.height()) {
            if !std::ptr::eq(above, block)
                || overlaps_x(&above.bounds, &below.bounds)
                || overlaps_x(&block.bounds, &below.bounds)
                || skipped_columns.len() + skipped_badges >= MAX_SKIP
            {
                return None;
            }
            if on_same_row(&block.bounds, &below.bounds) {
                if skipped_badges == 0 && is_side_badge(block, below) {
                    skipped_badges += 1;
                    continue;
                }
                if usual.is_unlike(below)
                    && *allow_columns.get_or_insert_with(|| has_side_column_peer(blocks, at, usual))
                {
                    skipped_columns.push(below.bounds);
                    continue;
                }
                return None;
            }
            if below.bounds.top <= block.bounds.top + block.bounds.height()
                && *allow_columns.get_or_insert_with(|| has_side_column_peer(blocks, at, usual))
            {
                skipped_columns.push(below.bounds);
                continue;
            }
            return None;
        }
        let is_regular_body = !usual.is_unlike(below)
            || (!below.is_bold
                && !usual.is_smaller_than(below)
                && (block.is_bold || usual.is_smaller_than(block)))
            || (block.element == below.element
                && (block.is_bold && !below.is_bold
                    || block.weight >= below.weight.saturating_add(200) && block.weight >= 500)
                && block.size >= 0.95 * below.size
                && below.lines >= 2
                && below.characters >= LEAST_BELOW);
        if is_regular_body {
            if below.characters >= LEAST_BELOW {
                if !skipped_columns.is_empty() {
                    let shared = block.bounds.right.min(below.bounds.right)
                        - block.bounds.left.max(below.bounds.left);
                    let min_w = block.bounds.width().min(below.bounds.width());
                    let aligned_left = (block.bounds.left - below.bounds.left).abs()
                        <= MAX_COLUMN_OFFSET * block.size;
                    let spans_skipped =
                        skipped_columns.iter().any(|c| overlaps_x(c, &below.bounds));
                    if spans_skipped
                        || !aligned_left
                        || shared < 0.5 * min_w
                        || block.size < 0.95 * below.size
                        || below.lines <= 1
                        || below.characters < LEAST_BELOW * below.lines
                    {
                        return None;
                    }
                }
                // The text of a drawing or a table is often smaller.
                let is_usual = block.size.max(below.size) >= SMALLER * usual.size;
                let is_text = usual.is_smaller_than(block)
                    || below.characters > LONGEST
                    || !is_entry(&below.text);
                return (is_usual && is_text).then_some(below);
            }
            between += 1;
            if between > BETWEEN {
                return None;
            }
        } else if !skipped_columns.is_empty() {
            // Once neighbouring columns were skipped, do not bridge through another heading or
            // emphasised block to claim a paragraph further down.
            return None;
        }
        above = below;
    }
    None
}

/// How the text of a heading differs from the rest of the document.
fn how(block: &Block, usual: &Usual) -> &'static str {
    match (usual.is_smaller_than(block), usual.is_less_bold_than(block)) {
        (true, true) => "is larger than most of the text, and bold",
        (true, false) => "is larger than most of the text",
        _ => "is bold",
    }
}

/// Whether a heading can start with this sign.
fn is_opening(c: char) -> bool {
    matches!(
        c,
        '"' | '\'' | '“' | '‘' | '„' | '«' | '(' | '[' | '¿' | '¡' | '§'
    )
}

/// Whether each block is one of several in a row whose first letters are in the order of the
/// alphabet: the terms of a glossary, each with its explanation below it.
fn are_terms(blocks: &[&Block]) -> Vec<bool> {
    let texts = blocks
        .iter()
        .map(|block| trimmed(&block.text).to_lowercase());
    let texts: Vec<String> = texts.collect();
    let first = |at: usize| texts[at].chars().next().filter(|c| c.is_alphabetic());
    let mut are_terms = vec![false; blocks.len()];
    let mut start = 0;
    for at in 1..=blocks.len() {
        let goes_on = at < blocks.len()
            && first(at - 1).is_some()
            && first(at).is_some()
            && texts[at - 1] <= texts[at]
            && blocks[at].page.saturating_sub(blocks[at - 1].page) <= 1;
        if !goes_on {
            let mut letters: Vec<_> = (start..at).map(first).collect();
            letters.dedup();
            let is_list = at - start >= LEAST_TERMS && letters.len() >= LEAST_TERMS / 2;
            are_terms[start..at].fill(is_list);
            start = at;
        }
    }
    are_terms
}

/// Whether a `Table` element contains at least two `TR` rows (excluding single-row decorative
/// divider lines or callout boxes).
fn has_multiple_rows(model: &StructureModel, table: usize) -> bool {
    let mut rows = 0usize;
    for child in model.kid_elements(table) {
        match model.elements[child].mapped.as_str() {
            "TR" => {
                rows += 1;
                if rows >= 2 {
                    return true;
                }
            }
            "THead" | "TBody" | "TFoot" => {
                for grand in model.kid_elements(child) {
                    if model.elements[grand].mapped == "TR" {
                        rows += 1;
                        if rows >= 2 {
                            return true;
                        }
                    }
                }
            }
            _ => {}
        }
    }
    false
}

/// Lazily caches thin horizontal path boxes and link annotation boxes per upright page to detect
/// standalone underlined subsection headings without scanning paths on pages that have no
/// candidates.
struct UnderlineCache<'a> {
    ctx: &'a ValidationContext<'a>,
    pages: &'a [PageContent],
    lines: Vec<Option<Option<Vec<Bounds>>>>,
    links: Vec<Option<Vec<Bounds>>>,
    widgets: Vec<Option<Vec<Bounds>>>,
}

impl<'a> UnderlineCache<'a> {
    fn new(ctx: &'a ValidationContext<'a>, pages: &'a [PageContent]) -> Self {
        Self {
            ctx,
            pages,
            lines: Vec::new(),
            links: Vec::new(),
            widgets: Vec::new(),
        }
    }

    /// Whether `block` is a small bold form-field sub-caption (strictly smaller than the body
    /// paragraph below it and not larger than usual text) sitting tightly directly underneath a
    /// visible interactive `/Widget` annotation box on an upright page (for example
    /// `"Don’t enter all zeros"` centered directly below a PIN input box).
    fn is_widget_subcaption(&mut self, block: &Block, below: &Block, usual: &Usual) -> bool {
        if usual.is_smaller_than(block)
            || block.lines > 2
            || block.size + 0.5 >= below.size
            || !block.size.is_finite()
            || block.size <= 0.0
        {
            return false;
        }
        let Some(idx) = page_index_by_number(self.pages, block.page) else {
            return false;
        };
        if self.pages[idx].rotation % 360 != 0 {
            return false;
        }
        if self.widgets.is_empty() {
            self.widgets.resize_with(self.pages.len(), || None);
        }
        let widgets = self.widgets[idx].get_or_insert_with(|| {
            let mut out = Vec::new();
            let Some(&page_id) = self.ctx.pages.get(&block.page) else {
                return out;
            };
            let Some(page_dict) = self
                .ctx
                .doc
                .get_object(page_id)
                .ok()
                .and_then(|o| get_dict(self.ctx.doc, o))
            else {
                return out;
            };
            for item in self.ctx.page_annotations(page_dict) {
                let Some(annot) = get_dict(self.ctx.doc, item) else {
                    continue;
                };
                if !is_type(self.ctx.doc, annot, b"Widget")
                    || !shown_on_page(self.ctx, annot, page_id)
                {
                    continue;
                }
                if let Some(r) = get_dict_entry(self.ctx.doc, annot, b"Rect")
                    .and_then(|r| get_rect_resolved(self.ctx.doc, r))
                {
                    let b = Bounds::new(r[0], r[1], r[2], r[3]).in_order();
                    if b.is_finite() && b.width() >= 20.0 && b.height() > 0.0 {
                        out.push(b);
                    }
                }
            }
            out
        });
        let max_gap = 0.8 * block.size.max(6.0);
        widgets.iter().any(|w| {
            let gap = w.bottom - block.bounds.top;
            (-2.0..=max_gap).contains(&gap)
                && block.bounds.left >= w.left - 8.0
                && block.bounds.right <= w.right + 8.0
        })
    }

    fn has_link_relation(model: &StructureModel, element: usize) -> bool {
        if std::iter::once(element)
            .chain(model.ancestors(element))
            .any(|idx| model.elements[idx].mapped == "Link")
        {
            return true;
        }
        let mut stack = vec![element];
        let mut seen = 0usize;
        while let Some(idx) = stack.pop() {
            seen += 1;
            if seen > 64 {
                return true;
            }
            if model.elements[idx].mapped == "Link" {
                return true;
            }
            stack.extend(model.kid_elements(idx));
        }
        false
    }

    fn page_lines(&mut self, page_num: u32) -> Option<&[Bounds]> {
        let idx = page_index_by_number(self.pages, page_num)?;
        if self.lines.is_empty() {
            self.lines.resize_with(self.pages.len(), || None);
        }
        let slot = &mut self.lines[idx];
        let entry = slot.get_or_insert_with(|| {
            let page = &self.pages[idx];
            if page.rotation % 360 != 0 {
                return None;
            }
            let mut rules = Vec::new();
            for leaf in page.painted() {
                if leaf.kind != LeafKind::Path || !is_shown(leaf) {
                    continue;
                }
                let before = rules.len();
                for key in ["subpaths", "strokeSubpaths"] {
                    let Some(paths) = leaf.raw.view(key).and_then(|v| v.packed_subpaths()) else {
                        continue;
                    };
                    for pts in paths {
                        let pts = pts.map(|[x, y]| Bounds::new(x, y, x, y));
                        if let Some(area) = union_all(pts) {
                            let b = area.in_order();
                            if b.height() <= 3.0 && b.width() >= 12.0 {
                                rules.push(b);
                            }
                        }
                    }
                }
                if rules.len() == before {
                    if let Some(area) = leaf.union() {
                        let b = area.in_order();
                        if b.height() <= 3.0 && b.width() >= 12.0 {
                            rules.push(b);
                        }
                    }
                }
            }
            Some(rules)
        });
        entry.as_deref()
    }

    fn overlaps_link(&mut self, page_num: u32, bounds: &Bounds) -> bool {
        let Some(idx) = page_index_by_number(self.pages, page_num) else {
            return false;
        };
        if self.links.is_empty() {
            self.links.resize_with(self.pages.len(), || None);
        }
        let links = self.links[idx].get_or_insert_with(|| link_areas(self.ctx, &self.pages[idx]));
        links.iter().any(|l| {
            let l = l.in_order();
            l.left < bounds.right
                && bounds.left < l.right
                && l.bottom < bounds.top
                && bounds.bottom < l.top
        })
    }

    fn is_in_margin(&self, page_num: u32, bounds: &Bounds) -> bool {
        let Some(page) = page_by_number(self.pages, page_num) else {
            return false;
        };
        let Some(area) = page.crop_box.or(page.media_box).map(Bounds::in_order) else {
            return false;
        };
        !intersects(bounds, &body(&area))
    }

    /// Whether `block` is a standalone single-line underlined subsection heading directly above
    /// multi-line regular body prose `below`.
    fn is_underlined_heading(
        &mut self,
        model: &StructureModel,
        block: &Block,
        below: &Block,
        usual: &Usual,
        repeated: &FastSet<&str>,
    ) -> bool {
        if block.lines != 1 || block.is_part || usual.is_unlike(block) || !block.is_title() {
            return false;
        }
        if block.size < SMALLER * usual.size
            || usual.is_unlike(below)
            || below.lines < 2
            || below.characters < LEAST_BELOW * below.lines
            || block.bounds.bottom < below.bounds.top
            || (block.bounds.left - below.bounds.left).abs() > 2.0 * block.size
        {
            return false;
        }
        let text = trimmed(&block.text);
        if (repeated.contains(text) && self.is_in_margin(block.page, &block.bounds))
            || text.ends_with(':')
            || !text.starts_with(|c: char| c.is_alphanumeric() || is_opening(c))
            || text.chars().filter(|c| c.is_alphabetic()).count() < 4
            || text.contains("://")
            || text.contains('@')
            || text.to_ascii_lowercase().contains("www.")
            || Self::has_link_relation(model, block.element)
        {
            return false;
        }
        if self.overlaps_link(block.page, &block.bounds) {
            return false;
        }
        let Some(rules) = self.page_lines(block.page) else {
            return false;
        };
        let max_h = (0.25 * block.size).clamp(0.5, 2.5);
        let x_tol = 0.6 * block.size;
        let y_tol = 0.35 * block.size;
        let has_underline = rules.iter().any(|r| {
            r.height() <= max_h
                && r.bottom >= block.bounds.bottom - y_tol
                && r.top <= block.bounds.bottom + y_tol
                && (r.left - block.bounds.left).abs() <= x_tol
                && (r.right - block.bounds.right).abs() <= x_tol
        });
        if !has_underline {
            return false;
        }
        // Reject when the body paragraph underneath also carries underline/ruled lines.
        let body_underlined = rules.iter().any(|r| {
            r.height() <= max_h
                && r.top >= below.bounds.bottom - y_tol
                && r.bottom <= below.bounds.top + y_tol
                && r.right > below.bounds.left
                && r.left < below.bounds.right
        });
        !body_underlined
    }

    /// Whether `blocks[at]` is a standalone non-bold, body-sized heading distinguished by a vivid
    /// chromatic colour directly above a multi-line body paragraph in the document's usual colour.
    #[allow(clippy::too_many_arguments)]
    fn is_colored_heading(
        &mut self,
        model: &StructureModel,
        blocks: &[Block],
        at: usize,
        below: &Block,
        usual: &Usual,
        repeated: &FastSet<&str>,
        allow_part: bool,
    ) -> bool {
        let block = &blocks[at];
        if block.lines > 2
            || (!allow_part && block.is_part)
            || block.has_gap
            || usual.is_unlike(block)
            || !usual.is_distinct_color(block)
            || !block.is_title()
        {
            return false;
        }
        let (Some(u_rgb), Some(b_rgb)) = (usual.color, block.color) else {
            return false;
        };
        if usual.is_unlike(below)
            || below.lines < 2
            || below.characters < LEAST_BELOW * below.lines
            || below.color.is_none_or(|c| !same_rgb(c, u_rgb, 15))
            || block.bounds.bottom < below.bounds.top
        {
            return false;
        }
        let aligned_left = (block.bounds.left - below.bounds.left).abs() <= 2.5 * block.size;
        let aligned_center = ((block.bounds.left + block.bounds.right) / 2.0
            - (below.bounds.left + below.bounds.right) / 2.0)
            .abs()
            <= 2.0 * block.size;
        if !aligned_left && !aligned_center {
            return false;
        }
        // Reject multi-paragraph coloured callouts/quotes where the preceding block shares the
        // same accent colour nearby on the same page.
        if at > 0 {
            let prev = &blocks[at - 1];
            if prev.page == block.page
                && prev.color.is_some_and(|c| same_rgb(c, b_rgb, 15))
                && prev.bounds.bottom >= block.bounds.top - 0.5 * block.size
                && prev.bounds.bottom - block.bounds.top <= 2.5 * block.size
            {
                return false;
            }
        }
        // Reject side-by-side coloured labels on the same horizontal row.
        let has_row_peer = blocks.iter().enumerate().any(|(idx, other)| {
            idx != at
                && other.page == block.page
                && on_same_row(&block.bounds, &other.bounds)
                && !is_side_badge(block, other)
        });
        if has_row_peer {
            return false;
        }
        let text = trimmed(&block.text);
        if (repeated.contains(text) && self.is_in_margin(block.page, &block.bounds))
            || text.ends_with([':', '?', '!'])
            || !text.starts_with(|c: char| c.is_alphanumeric() || is_opening(c))
            || text.chars().filter(|c| c.is_alphabetic()).count() < 4
            || text.contains("://")
            || text.contains('@')
            || text.to_ascii_lowercase().contains("www.")
            || Self::has_link_relation(model, block.element)
        {
            return false;
        }
        !self.overlaps_link(block.page, &block.bounds)
    }
}

/// Lazily caches non-white filled horizontal banner rectangles per upright page to locate
/// standalone bold headings centered or placed inside shaded section header bars.
struct BannerCache<'a> {
    pages: &'a [PageContent],
    banners: Vec<Option<Option<Vec<Bounds>>>>,
}

impl<'a> BannerCache<'a> {
    fn new(pages: &'a [PageContent]) -> Self {
        Self {
            pages,
            banners: Vec::new(),
        }
    }

    fn page_banners(&mut self, page_num: u32) -> Option<&[Bounds]> {
        let idx = page_index_by_number(self.pages, page_num)?;
        if self.banners.is_empty() {
            self.banners.resize_with(self.pages.len(), || None);
        }
        let slot = &mut self.banners[idx];
        let entry = slot.get_or_insert_with(|| {
            let page = &self.pages[idx];
            if page.rotation % 360 != 0 {
                return None;
            }
            let mut rects = Vec::new();
            for leaf in page.painted() {
                if leaf.kind != LeafKind::Path || !is_shown(leaf) {
                    continue;
                }
                let filled = leaf
                    .operator
                    .as_deref()
                    .is_some_and(|op| matches!(op, "f" | "F" | "f*" | "B" | "B*" | "b" | "b*"));
                if !filled || leaf.raw.get_f64("fillAlpha").unwrap_or(1.0) < 0.1 {
                    continue;
                }
                let Some([r, g, b]) = leaf.raw.get_rgb("fillColor") else {
                    continue;
                };
                if r >= 0.94 && g >= 0.94 && b >= 0.94 {
                    continue;
                }
                let before = rects.len();
                if let Some(paths) = leaf.raw.view("subpaths").and_then(|v| v.packed_subpaths()) {
                    for pts in paths {
                        let pts = pts.map(|[x, y]| Bounds::new(x, y, x, y));
                        if let Some(area) = union_all(pts) {
                            let b = area.in_order();
                            if b.width() >= 200.0 && (10.0..=60.0).contains(&b.height()) {
                                rects.push(b);
                            }
                        }
                    }
                }
                if rects.len() == before {
                    if let Some(area) = leaf.union() {
                        let b = area.in_order();
                        if b.width() >= 200.0 && (10.0..=60.0).contains(&b.height()) {
                            rects.push(b);
                        }
                    }
                }
            }
            Some(rects)
        });
        entry.as_deref()
    }

    /// Whether `blocks[at]` is a standalone bold section heading sitting alone inside a wide
    /// non-white shaded banner rectangle directly above regular-weight body or form prose.
    fn is_shaded_banner_heading(
        &mut self,
        blocks: &[Block],
        at: usize,
        usual: &Usual,
        repeated: &FastSet<&str>,
    ) -> bool {
        let block = &blocks[at];
        if block.is_part
            || !block.is_bold
            || block.lines > 2
            || !block.is_title()
            || block.size < 0.75 * usual.size
        {
            return false;
        }
        let text = trimmed(&block.text);
        if text.ends_with(':')
            || !text.starts_with(|c: char| c.is_alphanumeric() || is_opening(c))
            || text.split_whitespace().count() < 2
            || text.chars().filter(|c| c.is_alphabetic()).count() < 8
            || repeated.contains(text)
        {
            return false;
        }
        let Some(banners) = self.page_banners(block.page) else {
            return false;
        };
        let mut enclosing: Option<Bounds> = None;
        for &banner in banners {
            let contains = banner.left <= block.bounds.left + 2.0
                && banner.right >= block.bounds.right - 2.0
                && banner.bottom <= block.bounds.bottom + 2.0
                && banner.top >= block.bounds.top - 2.0;
            if !contains
                || banner.width() < 1.5 * block.bounds.width()
                || banner.height() > block.bounds.height() + 2.5 * block.size
            {
                continue;
            }
            let has_other_text = blocks.iter().enumerate().any(|(j, other)| {
                j != at
                    && other.page == block.page
                    && other.bounds.right > banner.left + 1.0
                    && other.bounds.left < banner.right - 1.0
                    && other.bounds.top > banner.bottom + 1.0
                    && other.bounds.bottom < banner.top - 1.0
            });
            if !has_other_text {
                enclosing = Some(banner);
                break;
            }
        }
        let Some(banner) = enclosing else {
            return false;
        };
        let closest = blocks
            .iter()
            .enumerate()
            .filter(|&(j, other)| {
                j != at
                    && other.page == block.page
                    && other.bounds.top <= banner.bottom + 0.5 * block.last.height()
                    && overlaps_x(&banner, &other.bounds)
            })
            .max_by(|(_, a), (_, b)| a.bounds.top.total_cmp(&b.bounds.top));
        let Some((_, below)) = closest else {
            return false;
        };
        let gap = banner.bottom - below.bounds.top;
        let row_chars: usize = blocks
            .iter()
            .enumerate()
            .filter(|&(j, other)| {
                j != at
                    && other.page == block.page
                    && !usual.is_unlike(other)
                    && on_same_row(&below.bounds, &other.bounds)
                    && overlaps_x(&banner, &other.bounds)
            })
            .map(|(_, other)| other.characters)
            .sum();
        !usual.is_unlike(below)
            && row_chars >= LEAST_BELOW
            && gap >= -0.5 * block.last.height()
            && gap <= FURTHEST * block.last.height().max(below.last.height())
            && below.size >= SMALLER * usual.size
            && (row_chars > LONGEST || !is_entry(&below.text))
    }
}

/// Parses a leading keyword + section/step number (e.g. `"Step 4 (optional)."` -> `("step", 4)`).
fn keyword_section_stem(text: &str) -> Option<(String, u32, usize)> {
    const KEYWORDS: &[&str] = &[
        "step",
        "part",
        "section",
        "article",
        "chapter",
        "phase",
        "stage",
        "schedule",
        "appendix",
        "etapa",
        "parte",
        "sección",
        "seccion",
        "kapitel",
        "abschnitt",
        "teil",
        "schritt",
        "étape",
        "etape",
    ];
    let s = trimmed(text);
    let mut parts = s.split_whitespace();
    let kw = parts.next()?;
    let lower = kw.to_lowercase();
    if !KEYWORDS.contains(&lower.as_str()) {
        return None;
    }
    let after_kw = s[kw.len()..].trim_start();
    let digits_end = after_kw
        .find(|c: char| !c.is_ascii_digit())
        .unwrap_or(after_kw.len());
    if digits_end == 0 || digits_end > 3 {
        return None;
    }
    let n: u32 = after_kw[..digits_end].parse().ok()?;
    if n == 0 {
        return None;
    }
    let consumed = s.len() - after_kw.len() + digits_end;
    Some((lower, n, consumed))
}

/// Whether `block` is a bold single-line keyword-numbered section/step heading ending with a
/// period (such as `"Step 4 (optional)."`) directly above a regular body paragraph beginning with
/// a matching sub-step label (such as `"Step 4(a)."` or `"Step 4.1."`).
fn is_substep_period_heading(block: &Block, below: &Block, usual: &Usual) -> bool {
    if block.is_part
        || !block.is_bold
        || block.lines != 1
        || block.has_gap
        || !usual.is_unlike(block)
        || usual.is_unlike(below)
        || below.lines < 2
        || below.characters < LEAST_BELOW * below.lines
    {
        return false;
    }
    let text = trimmed(&block.text);
    if !text.ends_with('.')
        || !block.is_title_with_period(true)
        || text.split_whitespace().count() > 6
    {
        return false;
    }
    let Some((kw, n, consumed)) = keyword_section_stem(text) else {
        return false;
    };
    // The heading itself must end the number cleanly (space, period, or parenthetical note, not a
    // sub-step like "Step 4(a).").
    let rest = &text[consumed..];
    if !(rest == "." || rest.starts_with(char::is_whitespace)) {
        return false;
    }
    let below_text = trimmed(&below.text);
    let Some((b_kw, b_n, b_consumed)) = keyword_section_stem(below_text) else {
        return false;
    };
    if b_kw != kw || b_n != n {
        return false;
    }
    let b_rest = &below_text[b_consumed..];
    // Match sub-step markers: "(a)", "(1)", ".1", "-1", "a." / "a)"
    if let Some(after_paren) = b_rest.strip_prefix('(') {
        let mut chars = after_paren.chars();
        return chars.next().is_some_and(|c| c.is_ascii_alphanumeric())
            && chars.next() == Some(')');
    }
    if let Some(after_dot) = b_rest.strip_prefix('.') {
        return after_dot.chars().next().is_some_and(|c| c.is_ascii_digit());
    }
    if let Some(after_dash) = b_rest.strip_prefix('-') {
        return after_dash
            .chars()
            .next()
            .is_some_and(|c| c.is_ascii_alphanumeric());
    }
    let mut chars = b_rest.chars();
    chars.next().is_some_and(|c| c.is_ascii_alphabetic())
        && chars
            .next()
            .is_some_and(|c| matches!(c, '.' | ')' | ' ' | '\t'))
}

/// Those of `paragraphs`, which are sorted, whose text starts a part of the document, each with how
/// it differs from the rest of the text. For those that look like the tagged headings (`is_alike`),
/// a line below them is enough. The others can also be a line of a title page or a box of a chart.
pub(super) fn starts_of_parts(
    ctx: &ValidationContext,
    model: &StructureModel,
    pages: &[PageContent],
    Texts { blocks, usual, .. }: &Texts,
    paragraphs: &[usize],
    is_alike: impl Fn(usize) -> bool,
) -> Vec<(usize, &'static str)> {
    #[derive(Default)]
    struct PageHeadingInfo {
        tables: Vec<Bounds>,
        blocks: Vec<usize>,
        headed: bool,
        y_range: Option<(f64, f64)>,
        body_top: Option<f64>,
    }
    let mut page_info: Vec<PageHeadingInfo> = (0..pages.len())
        .map(|_| PageHeadingInfo::default())
        .collect();
    for i in 0..model.elements.len() {
        if model.elements[i].mapped == "Table" && has_multiple_rows(model, i) {
            for &(pg, bounds) in model.pages(i).iter() {
                if let (Some(b), Some(idx)) = (bounds, page_index_by_number(pages, pg)) {
                    page_info[idx].tables.push(b);
                }
            }
        }
    }
    let repeated = repeated(blocks);
    for (idx, elem) in model.elements.iter().enumerate() {
        let m = elem.mapped.as_str();
        let is_h = m == "H"
            || (m.starts_with('H') && m.len() == 2 && m.as_bytes()[1].is_ascii_digit())
            || elem.pdf2_type() == Some("Title");
        if is_h {
            if let Some(pg) = model.first_page(idx) {
                if let Some(pidx) = page_index_by_number(pages, pg) {
                    page_info[pidx].headed = true;
                }
            }
        }
    }
    for (idx, b) in blocks.iter().enumerate() {
        let Some(pidx) = page_index_by_number(pages, b.page) else {
            continue;
        };
        let info = &mut page_info[pidx];
        info.blocks.push(idx);
        info.y_range = Some(match info.y_range {
            Some((min_b, max_t)) => (min_b.min(b.bounds.bottom), max_t.max(b.bounds.top)),
            None => (b.bounds.bottom, b.bounds.top),
        });
        if !usual.is_unlike(b) && b.characters >= LEAST_BELOW && b.lines >= 2 {
            info.body_top = Some(match info.body_top {
                Some(top) => top.max(b.bounds.top),
                None => b.bounds.top,
            });
        }
    }
    let chapter_banner = |at: usize, block: &Block| {
        let Some(pidx) = page_index_by_number(pages, block.page) else {
            return false;
        };
        let info = &page_info[pidx];
        let text = trimmed(&block.text);
        if block.page < 2
            || info.headed
            || !block.is_bold
            || block.size < 2.2 * usual.size
            || repeated.contains(text)
            || text.split_whitespace().count() < 2
            || text.chars().filter(|c| c.is_alphabetic()).count() < 8
            || text.starts_with(|c: char| {
                c.is_ascii_digit() || matches!(c, '$' | '€' | '£' | '¥' | '“' | '"' | '‘' | '\'')
            })
        {
            return false;
        }
        let Some((min_b, max_t)) = info.y_range else {
            return false;
        };
        let Some(body_top) = info.body_top else {
            return false;
        };
        if block.bounds.bottom < (min_b + max_t) / 2.0 || body_top >= block.bounds.bottom {
            return false;
        }
        !info.blocks.iter().any(|&idx| {
            let other = &blocks[idx];
            idx != at
                && on_same_row(&block.bounds, &other.bounds)
                && (other.size - block.size).abs() <= 0.25 * block.size
                && !is_side_badge(block, other)
        })
    };
    let above_table = |at: usize, block: &Block| {
        let Some(pidx) = page_index_by_number(pages, block.page) else {
            return false;
        };
        let info = &page_info[pidx];
        if info.tables.is_empty()
            || !usual.is_smaller_than(block)
            || repeated.contains(trimmed(&block.text))
        {
            return false;
        }
        // Reject side-by-side column header rows placed outside a table.
        let has_row_peer = info.blocks.iter().any(|&idx| {
            let other = &blocks[idx];
            idx != at && on_same_row(&block.bounds, &other.bounds) && !is_side_badge(block, other)
        });
        !has_row_peer && info.tables.iter().any(|table| block.is_above(table, 0.0))
    };
    let mut underline_cache = UnderlineCache::new(ctx, pages);
    let mut extra_starts: Vec<(usize, &'static str)> = Vec::new();
    for (at, block) in blocks.iter().enumerate() {
        if paragraphs.binary_search(&block.element).is_ok() {
            if let Some(below) = text_below(blocks, at, usual) {
                if underline_cache.is_underlined_heading(model, block, below, usual, &repeated) {
                    extra_starts.push((block.element, "is underlined"));
                } else if !block.is_part
                    && !usual.is_unlike(block)
                    && usual.is_distinct_color(block)
                    && underline_cache
                        .is_colored_heading(model, blocks, at, below, usual, &repeated, false)
                {
                    extra_starts.push((block.element, "is in a distinct colour"));
                }
            }
        }
    }
    let mut starts: Vec<&Block> = Vec::new();
    for (at, block) in blocks.iter().enumerate() {
        let text = trimmed(&block.text);
        let is_paragraph = |below: &Block| {
            let is_full = below.characters >= LEAST_BELOW * below.lines;
            below.lines > 1 && is_full || text.starts_with(char::is_numeric)
        };
        let below = text_below(blocks, at, usual);
        let substep_period =
            below.is_some_and(|below| is_substep_period_heading(block, below, usual));
        let widget_caption =
            below.is_some_and(|below| underline_cache.is_widget_subcaption(block, below, usual));
        if paragraphs.binary_search(&block.element).is_ok()
            && !block.is_part
            && !widget_caption
            && usual.is_unlike(block)
            && (block.is_title() || substep_period)
            && text.starts_with(|c: char| c.is_alphanumeric() || is_opening(c))
            // This can be the label of a field or of a list.
            && !text.ends_with(':')
            && (substep_period
                || below.is_some_and(|below| is_alike(block.element) || is_paragraph(below))
                || above_table(at, block)
                || chapter_banner(at, block))
        {
            starts.push(block);
        }
    }
    // The headings of a list from A to Z are larger than its terms.
    let (larger, bold): (Vec<&Block>, Vec<&Block>) = starts
        .into_iter()
        .partition(|block| usual.is_smaller_than(block));
    let are_terms = are_terms(&bold);
    let bold = bold.into_iter().zip(are_terms);
    let bold = bold.filter(|&(_, is_term)| !is_term);
    let starts = larger.into_iter().chain(bold.map(|(block, _)| block));
    let mut starts: Vec<_> = starts
        .map(|block| (block.element, how(block, usual)))
        .chain(extra_starts)
        .collect();
    starts.sort_unstable();
    starts.dedup_by_key(|&mut (element, _)| element);
    starts
}

/// The texts that at least three pages have, such as a page header.
fn repeated(blocks: &[Block]) -> FastSet<&str> {
    let mut pages: FastMap<&str, (u32, usize)> = FastMap::default();
    for block in blocks {
        let (last, count) = pages.entry(trimmed(&block.text)).or_default();
        *count += usize::from(*last != block.page);
        *last = block.page;
    }
    let repeated = pages.into_iter().filter(|(_, (_, count))| *count >= 3);
    repeated.map(|(text, _)| text).collect()
}

/// The title at the start of a document: the largest text of the first page, or its first bold one
/// if no other is larger. Fields, a table or a picture can be below it.
fn title(blocks: &[Block], usual: &Usual) -> Option<usize> {
    let page = blocks.first()?.page;
    let first = blocks.iter().take_while(|block| block.page == page);
    let all = first.clone().map(|block| block.bounds);
    let all = all.reduce(|a, b| union(Some(a), b).unwrap_or(a))?;
    let largest = first.clone().map(|block| block.size).fold(0.0, f64::max);
    let mut large = first
        .enumerate()
        .filter(|(_, block)| usual.is_unlike(block) && block.size > largest - 0.5);
    let (at, title) = large.next()?;
    let is_on_top = title.bounds.bottom > (all.top + all.bottom) / 2.0;
    // The headers of a table are beside each other.
    let is_beside = large.any(|(_, block)| {
        let (a, b) = (&title.bounds, &block.bounds);
        a.top.min(b.top) - a.bottom.max(b.bottom) > 0.5 * a.height().min(b.height())
    });
    let is_label = trimmed(&title.text).ends_with(':');
    (is_on_top && title.is_title() && !title.has_gap && !is_beside && !is_label).then_some(at)
}

/// Whether a sibling `LI` holds any visible text, embedded object, or non-text structure.
fn has_item_content(model: &StructureModel, pages: &[PageContent], index: usize) -> bool {
    if !trimmed(&start_of_text(model, index, pages, 16)).is_empty() {
        return true;
    }
    let mut stack = vec![index];
    let mut seen = 0usize;
    while let Some(elem) = stack.pop() {
        seen += 1;
        if seen > 500 {
            return true;
        }
        let element = &model.elements[elem];
        if matches!(
            element.mapped.as_str(),
            "L" | "Figure" | "Table" | "Form" | "Formula"
        ) || element
            .content
            .iter()
            .any(|content| matches!(content, ContentRef::Objr { .. }))
        {
            return true;
        }
        stack.extend(model.kid_elements(elem));
    }
    false
}

/// Parses a leading numeric section number (e.g. `"8.0 Related..."` -> `[8, 0]`,
/// `"8.5 Running..."` -> `[8, 5]`, `"8.5.1 Dilute..."` -> `[8, 5, 1]`,
/// `"6.1.1.Equilibrate..."` -> `[6, 1, 1]`, `"3. Title"` -> `[3]`), returning the parsed numeric
/// segments. Rejects numbers starting with `0` and measurements such as `"2.5ml"`.
fn section_number(text: &str) -> Option<Vec<u32>> {
    let s = trimmed(text);
    let prefix_end = s
        .find(|c: char| !(c.is_ascii_digit() || c == '.'))
        .unwrap_or(s.len());
    let token = &s[..prefix_end];
    let rest = &s[prefix_end..];
    let next_ok = rest.is_empty()
        || rest.starts_with(char::is_whitespace)
        || (token.ends_with('.') && rest.starts_with(char::is_alphabetic));
    if !next_ok || !token.contains('.') {
        return None;
    }
    let core = token.trim_end_matches('.');
    if core.is_empty() {
        return None;
    }
    let mut parts = Vec::new();
    for seg in core.split('.') {
        if seg.is_empty() || seg.len() > 3 || !seg.bytes().all(|b| b.is_ascii_digit()) {
            return None;
        }
        let n: u32 = seg.parse().ok()?;
        parts.push(n);
    }
    if parts.is_empty() || parts.len() > 4 || parts[0] == 0 {
        return None;
    }
    Some(parts)
}

/// Normalizes a section number to its hierarchical stem (`8.0` -> `[8]`, `8.5` -> `[8, 5]`).
fn section_stem(parts: &[u32]) -> &[u32] {
    if parts.len() == 2 && parts[1] == 0 {
        &parts[..1]
    } else {
        parts
    }
}

/// Whether `child` is a direct hierarchical sub-section number under `parent`
/// (for example `8.1` under `8.0`, or `8.5.1` under `8.5`).
fn is_child_section(parent: &[u32], child: &[u32]) -> bool {
    let stem = section_stem(parent);
    child.len() == stem.len() + 1 && child[..stem.len()] == *stem && child[stem.len()] >= 1
}

/// Finds a nested `L` element inside `li` (directly or under its `LBody`).
fn nested_list_in(model: &StructureModel, li: usize) -> Option<usize> {
    for kid in model.kid_elements(li) {
        match model.elements[kid].mapped.as_str() {
            "L" => return Some(kid),
            "LBody" => {
                if let Some(l) = model
                    .kid_elements(kid)
                    .find(|&c| model.elements[c].mapped == "L")
                {
                    return Some(l);
                }
            }
            _ => {}
        }
    }
    None
}

/// Finds a following sibling `L` element immediately after `li`'s parent `L` (skipping empty
/// paragraphs) when `li` is the last non-empty `LI` in its parent list.
fn following_sibling_list(
    model: &StructureModel,
    pages: &[PageContent],
    li: usize,
) -> Option<usize> {
    let parent_l = model.elements[li].parent?;
    if model.elements[parent_l].mapped != "L" {
        return None;
    }
    let has_later_li = model
        .kid_elements(parent_l)
        .skip_while(|&k| k != li)
        .skip(1)
        .any(|k| model.elements[k].mapped == "LI" && has_item_content(model, pages, k));
    if has_later_li {
        return None;
    }
    let container = model.elements[parent_l].parent?;
    for sib in model
        .kid_elements(container)
        .skip_while(|&k| k != parent_l)
        .skip(1)
    {
        if model.elements[sib].mapped == "L" {
            return Some(sib);
        }
        if has_item_content(model, pages, sib) {
            return None;
        }
    }
    None
}

/// Whether `blocks[at]` is a heading-styled numbered section `LI` in a multi-item list whose
/// body holds a nested sub-list (or is immediately followed by a sibling sub-list) of matching
/// sub-section items (e.g. `8.0 Related Procedures` wrapping `8.1 ...`, or `3. DEFINITIONS.`
/// followed by `3.1. ...`).
fn is_nested_section_heading(
    model: &StructureModel,
    pages: &[PageContent],
    blocks: &[Block],
    at: usize,
) -> bool {
    let block = &blocks[at];
    if block.is_part || model.elements[block.element].mapped != "LI" {
        return false;
    }
    let text = trimmed(&block.text);
    if text.ends_with(':') {
        return false;
    }
    let Some(parent_num) = section_number(text) else {
        return false;
    };
    let sub_l = nested_list_in(model, block.element)
        .or_else(|| following_sibling_list(model, pages, block.element));
    let Some(nested_l) = sub_l else {
        return false;
    };
    for next in blocks[at + 1..].iter().take(6) {
        if next.page > block.page + 1 {
            break;
        }
        if model.elements[next.element].mapped != "LI" {
            continue;
        }
        if model.elements[next.element].parent != Some(nested_l) {
            continue;
        }
        if let Some(child_num) = section_number(&next.text) {
            if is_child_section(&parent_num, &child_num) {
                return true;
            }
        }
        break;
    }
    false
}

/// Whether `index` is the only non-empty `LI` in its parent `L` list. Export tools sometimes leave
/// a trailing empty `LI` after a single-item numbered heading.
pub(super) fn is_only_item(model: &StructureModel, pages: &[PageContent], index: usize) -> bool {
    let Some(list) = model.elements[index].parent else {
        return false;
    };
    if model.elements[list].mapped != "L" {
        return false;
    }
    model
        .kid_elements(list)
        .filter(|&kid| model.elements[kid].mapped == "LI")
        .filter(|&kid| kid == index || has_item_content(model, pages, kid))
        .count()
        == 1
}

/// Single-item list elements in a headed document whose text starts a section, requiring a full
/// multi-line paragraph below so genuine single-item lists (such as bullet notes or slide URLs)
/// stay quiet.
pub(super) fn check_list_headings(
    texts: &Texts,
    list_items: &[usize],
    collector: &mut IssueCollector,
) {
    if list_items.is_empty() {
        return;
    }
    let Texts {
        blocks,
        usual,
        entries,
        ..
    } = texts;
    let starts = blocks.iter().enumerate().filter(|(at, block)| {
        let text = trimmed(&block.text);
        let is_paragraph =
            |below: &Block| below.lines > 1 && below.characters >= LEAST_BELOW * below.lines;
        list_items.binary_search(&block.element).is_ok()
            && !block.is_part
            && !entries.contains(&block.element)
            && usual.is_unlike(block)
            && block.is_title()
            && text.starts_with(|c: char| c.is_alphanumeric() || is_opening(c))
            && !text.ends_with(':')
            && !text.contains("://")
            && text_below(blocks, *at, usual).is_some_and(is_paragraph)
    });
    let starts: Vec<&Block> = starts.map(|(_, block)| block).collect();
    let (larger, bold): (Vec<&Block>, Vec<&Block>) = starts
        .into_iter()
        .partition(|block| usual.is_smaller_than(block));
    let are_terms = are_terms(&bold);
    let bold = bold.into_iter().zip(are_terms);
    let bold = bold.filter(|&(_, is_term)| !is_term);
    let mut found: Vec<&Block> = larger
        .into_iter()
        .chain(bold.map(|(block, _)| block))
        .collect();
    found.sort_unstable_by_key(|block| block.element);
    found.dedup_by_key(|block| block.element);
    for block in found {
        let how = how(block, usual);
        let place = Occurrence::at(Some(block.page), Some(block.bounds)).in_element(block.element);
        let context = format!("{} {how}", quoted(trimmed(&block.text)));
        collector.add_issue(
            "heading-text/in-list",
            "List item looks like a heading but is not tagged as one",
            "warning",
            &["quality"],
            place.about(context),
        );
    }
}

/// Parses a standalone two-token structural section label such as `"Section 10"`, `"Part 2"`,
/// `"Article 3"`, or `"Chapter 4"` (without trailing punctuation or extra prose).
fn side_section_key(text: &str) -> Option<(u8, u32)> {
    let mut parts = text.split_whitespace();
    let keyword = parts.next()?;
    let number = parts.next()?;
    if parts.next().is_some() || number.is_empty() || !number.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    let num: u32 = number.parse().ok()?;
    if !(1..=99).contains(&num) {
        return None;
    }
    let canonical = if keyword.eq_ignore_ascii_case("section") {
        0
    } else if keyword.eq_ignore_ascii_case("part") {
        1
    } else if keyword.eq_ignore_ascii_case("article") {
        2
    } else if keyword.eq_ignore_ascii_case("chapter") {
        3
    } else {
        return None;
    };
    Some((canonical, num))
}

/// Identifies bold or larger standalone `P` headings stacked in a narrow left-gutter column on
/// the same page (e.g. `Section 10`, `Section 11`, `Section 12`) beside multi-line right-hand
/// form or prose content.
fn side_section_headings(
    model: &StructureModel,
    pages: &[PageContent],
    blocks: &[Block],
    usual: &Usual,
    entries: &FastSet<usize>,
) -> FastSet<usize> {
    let mut grouped: Vec<((u32, u8), usize, u32)> = Vec::new();
    for (at, block) in blocks.iter().enumerate() {
        if model.elements[block.element].mapped != "P"
            || block.is_part
            || !usual.is_unlike(block)
            || !block.is_title()
            || block.lines > 2
            || entries.contains(&block.element)
        {
            continue;
        }
        let Some((kw, num)) = side_section_key(trimmed(&block.text)) else {
            continue;
        };
        let Some(page) = page_by_number(pages, block.page) else {
            continue;
        };
        if page.rotation % 360 != 0 {
            continue;
        }
        let Some(area) = page.crop_box.or(page.media_box).map(Bounds::in_order) else {
            continue;
        };
        let page_w = area.width();
        if page_w <= 0.0
            || block.bounds.left < area.left
            || block.bounds.right > area.left + 0.25 * page_w
            || block.bounds.width() > 0.18 * page_w
        {
            continue;
        }
        grouped.push(((block.page, kw), at, num));
    }

    let mut found = FastSet::default();
    if grouped.len() < 3 {
        return found;
    }
    // Small per-page list; sort in place without instantiating another slice::sort monomorph.
    for i in 1..grouped.len() {
        let mut j = i;
        while j > 0 && grouped[j].0 < grouped[j - 1].0 {
            grouped.swap(j, j - 1);
            j -= 1;
        }
    }
    for chunk in grouped.chunk_by(|a, b| a.0 == b.0) {
        if chunk.len() < 3 {
            continue;
        }
        let page_num = chunk[0].0 .0;
        let mut items: Vec<(usize, u32)> = chunk.iter().map(|&(_, at, num)| (at, num)).collect();
        for i in 1..items.len() {
            let mut j = i;
            while j > 0
                && blocks[items[j].0]
                    .bounds
                    .top
                    .total_cmp(&blocks[items[j - 1].0].bounds.top)
                    .is_gt()
            {
                items.swap(j, j - 1);
                j -= 1;
            }
        }
        // Group into horizontally aligned left-gutter columns.
        let mut columns: Vec<Vec<(usize, u32)>> = Vec::new();
        for item in items {
            let b = &blocks[item.0];
            if let Some(col) = columns.iter_mut().find(|col| {
                let first = &blocks[col[0].0];
                (first.bounds.left - b.bounds.left).abs() <= first.size.max(b.size)
            }) {
                col.push(item);
            } else {
                columns.push(vec![item]);
            }
        }
        for col in columns {
            if col.len() < 3 {
                continue;
            }
            let strictly_ordered = col.windows(2).all(|w| {
                let (top_b, bot_b) = (&blocks[w[0].0], &blocks[w[1].0]);
                w[0].1 < w[1].1 && top_b.bounds.bottom >= bot_b.bounds.top - 1.0
            });
            if !strictly_ordered {
                continue;
            }
            let has_section_gap = col.windows(2).any(|w| {
                let (top_b, bot_b) = (&blocks[w[0].0], &blocks[w[1].0]);
                let line_h = top_b.last.height().max(bot_b.last.height());
                top_b.bounds.bottom - bot_b.bounds.top >= 2.0 * line_h
            });
            if !has_section_gap {
                continue;
            }
            let max_right = col
                .iter()
                .map(|&(at, _)| blocks[at].bounds.right)
                .fold(f64::NEG_INFINITY, f64::max);
            let mut right_chars = 0usize;
            let mut has_substantial_right = false;
            for other in blocks
                .iter()
                .filter(|other| other.page == page_num && other.bounds.left > max_right + 4.0)
            {
                right_chars += other.characters;
                if other.lines >= 2 || other.characters >= 40 {
                    has_substantial_right = true;
                }
            }
            if right_chars < 100 || !has_substantial_right {
                continue;
            }
            let all_have_right_content = col.iter().all(|&(at, _)| {
                let b = &blocks[at];
                let pad = 2.0 * b.last.height();
                blocks.iter().any(|other| {
                    other.page == page_num
                        && other.bounds.left > max_right + 4.0
                        && other.bounds.top >= b.bounds.bottom - pad
                        && other.bounds.bottom <= b.bounds.top + pad
                })
            });
            if all_have_right_content {
                for (at, _) in col {
                    found.insert(at);
                }
            }
        }
    }
    found
}

/// Parses a standalone two-token numbered structural section heading such as `"Amendment 101"`,
/// `"Article 4"`, `"Chapter 2"`, `"Section 3"`, or `"Annex 1"` (without trailing punctuation or
/// extra words). Explicitly excludes caption/list nouns such as `Table`, `Figure`, `Page`, `Step`.
fn section_series_key(text: &str) -> Option<(u8, u32)> {
    let mut parts = text.split_whitespace();
    let keyword = parts.next()?;
    let number = parts.next()?;
    if parts.next().is_some() || number.is_empty() || !number.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    let num: u32 = number.parse().ok()?;
    if !(1..=9999).contains(&num) {
        return None;
    }
    let canonical = if keyword.eq_ignore_ascii_case("amendment") {
        0
    } else if keyword.eq_ignore_ascii_case("section") {
        1
    } else if keyword.eq_ignore_ascii_case("article") {
        2
    } else if keyword.eq_ignore_ascii_case("chapter") {
        3
    } else if keyword.eq_ignore_ascii_case("part") {
        4
    } else if keyword.eq_ignore_ascii_case("clause") {
        5
    } else if keyword.eq_ignore_ascii_case("annex") {
        6
    } else if keyword.eq_ignore_ascii_case("appendix") {
        7
    } else if keyword.eq_ignore_ascii_case("schedule") {
        8
    } else if keyword.eq_ignore_ascii_case("division") {
        9
    } else if keyword.eq_ignore_ascii_case("rule") {
        10
    } else if keyword.eq_ignore_ascii_case("regulation") {
        11
    } else {
        return None;
    };
    Some((canonical, num))
}

/// Identifies documents without heading tags that repeat a strictly ascending numbered structural
/// section series across multiple pages (for example `Amendment 1`, `Amendment 2`, ...,
/// `Amendment 101` above subtitle lines and a multi-row comparison table).
fn numbered_section_series(
    model: &StructureModel,
    blocks: &[Block],
    tables: &[usize],
    usual: &Usual,
    entries: &FastSet<usize>,
    repeated: &FastSet<&str>,
) -> FastSet<usize> {
    let mut candidates: Vec<(u8, bool, usize, u32)> = Vec::new();
    for (at, block) in blocks.iter().enumerate() {
        if model.elements[block.element].mapped != "P"
            || block.is_part
            || block.has_gap
            || block.lines != 1
            || !(block.is_bold || usual.is_smaller_than(block))
            || (!usual.is_unlike(block) && tables.is_empty())
            || block.size < SMALLER * usual.size
            || entries.contains(&block.element)
        {
            continue;
        }
        let text = trimmed(&block.text);
        if repeated.contains(text) {
            continue;
        }
        let Some((kw, num)) = section_series_key(text) else {
            continue;
        };
        let has_row_peer = blocks.iter().enumerate().any(|(idx, other)| {
            idx != at
                && other.page == block.page
                && on_same_row(&block.bounds, &other.bounds)
                && !is_side_badge(block, other)
        });
        if has_row_peer {
            continue;
        }
        candidates.push((kw, block.is_bold, at, num));
    }

    let mut found = FastSet::default();
    if candidates.len() < 3 {
        return found;
    }

    let mut multi_row_tables: FastMap<u32, Vec<Bounds>> = FastMap::default();
    for &t in tables {
        if !has_multiple_rows(model, t) {
            continue;
        }
        for &(pg, bounds) in model.pages(t).iter() {
            if let Some(b) = bounds {
                multi_row_tables.entry(pg).or_default().push(b);
            }
        }
    }

    let has_content_below = |at: usize| -> bool {
        let start = &blocks[at];
        let need_table = !usual.is_unlike(start);
        let page_tables = multi_row_tables
            .get(&start.page)
            .map(Vec::as_slice)
            .unwrap_or_default();
        let mut above = start;
        if page_tables.iter().any(|tb| above.is_above(tb, 0.0)) {
            return true;
        }
        for (bridged, next) in blocks[at + 1..].iter().enumerate() {
            if next.page != start.page {
                break;
            }
            if !above.is_above(&next.bounds, next.last.height()) {
                break;
            }
            if !need_table && !usual.is_unlike(next) && next.characters >= LEAST_BELOW {
                return true;
            }
            if bridged >= 4
                || next.lines > 2
                || next.characters > LONGEST
                || section_series_key(trimmed(&next.text)).is_some()
            {
                break;
            }
            above = next;
            if page_tables.iter().any(|tb| above.is_above(tb, 0.0)) {
                return true;
            }
        }
        false
    };

    // Group by (keyword, is_bold) while preserving document order within each group.
    let mut keys: Vec<(u8, bool)> = Vec::new();
    for &(kw, bold, _, _) in &candidates {
        if !keys.contains(&(kw, bold)) {
            keys.push((kw, bold));
        }
    }
    for (kw, bold) in keys {
        let group: Vec<(usize, u32)> = candidates
            .iter()
            .filter(|&&(k, b, at, _)| k == kw && b == bold && has_content_below(at))
            .map(|&(_, _, at, num)| (at, num))
            .collect();
        if group.len() < 3 {
            continue;
        }
        let first_size = blocks[group[0].0].size;
        let same_size: Vec<(usize, u32)> = group
            .into_iter()
            .filter(|&(at, _)| (blocks[at].size - first_size).abs() <= 1.0)
            .collect();
        if same_size.len() < 3 {
            continue;
        }
        let strictly_ascending = same_size.windows(2).all(|w| w[0].1 < w[1].1);
        if !strictly_ascending {
            continue;
        }
        let first_page = blocks[same_size[0].0].page;
        let multi_page = same_size
            .iter()
            .any(|&(at, _)| blocks[at].page != first_page);
        if !multi_page {
            continue;
        }
        for (at, _) in same_size {
            found.insert(at);
        }
    }
    found
}

pub(super) fn check_untagged_headings(
    ctx: &ValidationContext,
    model: &StructureModel,
    pages: &[PageContent],
    texts: &Texts,
    collector: &mut IssueCollector,
) {
    let Texts { blocks, usual, .. } = texts;
    let is = |index: usize, tag: &str| model.elements[index].mapped == tag;
    let tables: Vec<usize> = (0..model.elements.len())
        .filter(|&i| is(i, "Table"))
        .collect();
    // The text above a table is often its caption, which is rarely larger. A single-item list
    // above a table is a section heading rather than a table caption.
    let has_table = |block: &Block, is_list_item: bool| {
        let mut places = tables
            .iter()
            .filter_map(|&t| model.pages(t).bounds_on(block.page));
        let style_ok = usual.is_smaller_than(block)
            || is_list_item && !block.is_part && {
                let text = trimmed(&block.text);
                !text.ends_with(':')
                    && text.starts_with(|c: char| c.is_alphanumeric() || is_opening(c))
            };
        style_ok && places.any(|table| block.is_above(&table, 0.0))
    };
    let title = title(blocks, usual);
    let repeated = repeated(blocks);
    let side_sections = side_section_headings(model, pages, blocks, usual, &texts.entries);
    let section_series =
        numbered_section_series(model, blocks, &tables, usual, &texts.entries, &repeated);
    let has_styled_p = blocks.iter().any(|b| {
        is(b.element, "P") && !b.is_part && usual.is_unlike(b) && b.characters >= 5 && b.lines <= 2
    });
    let mut underline_cache = UnderlineCache::new(ctx, pages);
    let mut banner_cache = BannerCache::new(pages);
    for (at, block) in blocks.iter().enumerate() {
        let (id, caption, is_list_item, is_nested_section) = if is(block.element, "P")
            && !block.is_part
        {
            (
                "heading-text/in-paragraph",
                "Paragraph looks like a heading but is not tagged as one",
                false,
                false,
            )
        } else if is(block.element, "LI") && is_nested_section_heading(model, pages, blocks, at) {
            (
                "heading-text/in-list",
                "List item looks like a heading but is not tagged as one",
                true,
                true,
            )
        } else if is(block.element, "LI") && is_only_item(model, pages, block.element) {
            (
                "heading-text/in-list",
                "List item looks like a heading but is not tagged as one",
                true,
                false,
            )
        } else {
            continue;
        };
        let below_block = text_below(blocks, at, usual);
        let is_underlined = !is_list_item
            && !is_nested_section
            && !texts.entries.contains(&block.element)
            && below_block.is_some_and(|below| {
                underline_cache.is_underlined_heading(model, block, below, usual, &repeated)
            });
        let shaded_banner = !is_list_item
            && !is_nested_section
            && !texts.entries.contains(&block.element)
            && banner_cache.is_shaded_banner_heading(blocks, at, usual, &repeated);
        let is_side_section = !is_list_item && !is_nested_section && side_sections.contains(&at);
        let is_section_series = !is_list_item && !is_nested_section && section_series.contains(&at);
        let heading_styled = usual.is_unlike(block)
            || is_underlined
            || shaded_banner
            || is_section_series
            || is_nested_section && usual.is_less_bold_after_prefix(block);
        let colored = !heading_styled
            && !is_list_item
            && !is_nested_section
            && !texts.entries.contains(&block.element)
            && below_block.is_some_and(|below| {
                underline_cache
                    .is_colored_heading(model, blocks, at, below, usual, &repeated, false)
            });
        let visual_below = || {
            if is_list_item || is_nested_section {
                return false;
            }
            let text = trimmed(&block.text);
            if text.ends_with(':')
                || text.split_whitespace().count() < 2
                || text.chars().filter(|c| c.is_alphabetic()).count() < 8
                || repeated.contains(text)
            {
                return false;
            }
            // Only rescue headings whose visual body paragraph sits out of tag order on the same
            // page (e.g., form titles tagged at the end of the structure tree).
            let closest = blocks
                .iter()
                .enumerate()
                .filter(|&(j, other)| {
                    j != at
                        && other.page == block.page
                        && other.bounds.top < block.bounds.bottom + 0.5 * block.last.height()
                        && overlaps_x(&block.bounds, &other.bounds)
                })
                .max_by(|(_, a), (_, b)| a.bounds.top.total_cmp(&b.bounds.top));
            let Some((j, below)) = closest else {
                return false;
            };
            j < at
                && !usual.is_unlike(below)
                && below.characters >= LEAST_BELOW
                && block.is_above(&below.bounds, below.last.height())
                && block.size.max(below.size) >= SMALLER * usual.size
                && (usual.is_smaller_than(block)
                    || below.characters > LONGEST
                    || !is_entry(&below.text))
        };
        let substep_period = !is_list_item
            && !is_nested_section
            && below_block.is_some_and(|below| is_substep_period_heading(block, below, usual));
        let period_display_title = !is_list_item
            && !is_nested_section
            && block.page == 1
            && title.is_none()
            && block.is_bold
            && block.size >= 1.25 * usual.size
            && block.lines <= 2
            && !block.has_gap
            && below_block.is_some_and(|below| {
                !usual.is_unlike(below)
                    && below.lines >= 2
                    && below.characters >= LEAST_BELOW * below.lines
            })
            && {
                let t = trimmed(&block.text);
                let p1_range = blocks
                    .iter()
                    .take_while(|b| b.page == 1)
                    .map(|b| b.bounds)
                    .reduce(|a, b| union(Some(a), b).unwrap_or(a));
                let on_top =
                    p1_range.is_some_and(|all| block.bounds.bottom > (all.top + all.bottom) / 2.0);
                let is_largest = blocks
                    .iter()
                    .take_while(|b| b.page == 1)
                    .all(|b| b.size <= block.size + 0.5);
                let no_same_row = !blocks.iter().enumerate().any(|(j, other)| {
                    j != at
                        && other.page == 1
                        && on_same_row(&block.bounds, &other.bounds)
                        && !is_side_badge(block, other)
                });
                on_top
                    && is_largest
                    && no_same_row
                    && t.ends_with('.')
                    && t.split_whitespace().count() <= 12
                    && !t.strip_suffix('.').unwrap_or(t).contains(". ")
                    && block.is_title_with_period(true)
            };
        let question_above_link = !is_list_item
            && !is_nested_section
            && below_block.is_none()
            && block.is_bold
            && block.size >= LARGER * usual.size
            && block.lines <= 2
            && !block.has_gap
            && block.is_title()
            && {
                let t = trimmed(&block.text);
                t.ends_with(['?', '\u{FF1F}'])
                    && t.split_whitespace().count() >= 3
                    && !UnderlineCache::has_link_relation(model, block.element)
                    && !underline_cache.overlaps_link(block.page, &block.bounds)
            }
            && blocks.get(at + 1).is_some_and(|next| {
                next.page == block.page
                    && block.is_above(&next.bounds, next.last.height())
                    && next.characters >= LEAST_BELOW
                    && (UnderlineCache::has_link_relation(model, next.element)
                        || underline_cache.overlaps_link(next.page, &next.bounds))
            });
        let all_caps_section = is_nested_section && {
            let t = trimmed(&block.text);
            !t.contains(char::is_lowercase)
                && t.chars().filter(|c| c.is_uppercase()).count() >= LEAST_LETTERS
        };
        let centered_caps = !has_styled_p
            && !heading_styled
            && !colored
            && !is_list_item
            && !is_nested_section
            && !texts.entries.contains(&block.element)
            && !block.has_gap
            && block.lines == 1
            && below_block.is_some_and(|below| {
                let t = trimmed(&block.text);
                let char_len = t.chars().count();
                let upper_letters = t.chars().filter(|c| c.is_uppercase()).count();
                let digits = t.chars().filter(|c| c.is_ascii_digit()).count();
                let upper_words = t
                    .split_whitespace()
                    .filter(|w| w.chars().any(char::is_uppercase))
                    .count();
                let block_w = block.bounds.width();
                let below_w = below.bounds.width();
                let block_mid = 0.5 * (block.bounds.left + block.bounds.right);
                let below_mid = 0.5 * (below.bounds.left + below.bounds.right);
                !repeated.contains(t)
                    && (10..=80).contains(&char_len)
                    && !t.chars().any(char::is_lowercase)
                    && upper_letters >= 10
                    && upper_letters > digits
                    && upper_words >= 2
                    && !t.ends_with(['.', '?', '!', ':', ',', ';', '-'])
                    && !t.contains("--")
                    && !t.contains('@')
                    && !t.contains("://")
                    && block.page == below.page
                    && !usual.is_unlike(below)
                    && below.characters >= 80
                    && below.text.chars().any(char::is_lowercase)
                    && below_w >= 240.0
                    && block_w > 0.0
                    && below_w >= 1.8 * block_w
                    && block.bounds.left >= below.bounds.left + 40.0
                    && block.bounds.right <= below.bounds.right - 40.0
                    && (block_mid - below_mid).abs() <= 24.0
                    && !blocks.iter().enumerate().any(|(j, o)| {
                        j != at && o.page == block.page && on_same_row(&block.bounds, &o.bounds)
                    })
            });
        if !colored
            && !centered_caps
            && (!heading_styled
                || (!is_underlined
                    && !shaded_banner
                    && !is_section_series
                    && title != Some(at)
                    && below_block.is_some_and(|below| {
                        underline_cache.is_widget_subcaption(block, below, usual)
                    }))
                || !block.is_title_with_period(
                    all_caps_section || substep_period || period_display_title,
                )
                || texts.entries.contains(&block.element)
                || block.size < SMALLER * usual.size && repeated.contains(trimmed(&block.text))
                || !is_nested_section
                    && !is_underlined
                    && !shaded_banner
                    && !substep_period
                    && !period_display_title
                    && !question_above_link
                    && !is_side_section
                    && !is_section_series
                    && below_block.is_none()
                    && !has_table(block, is_list_item)
                    && title != Some(at)
                    && !visual_below())
        {
            continue;
        }
        let how = if is_underlined {
            "is underlined"
        } else if colored {
            "is in a distinct colour"
        } else if centered_caps {
            "is centred in capital letters"
        } else {
            how(block, usual)
        };
        let place = Occurrence::at(Some(block.page), Some(block.bounds)).in_element(block.element);
        let context = format!("{} {how}", quoted(trimmed(&block.text)));
        collector.add_issue(id, caption, "warning", &["quality"], place.about(context));
    }
    check_layout_table_headings(model, pages, texts, title.is_some(), collector);
}

struct CellSummary {
    element: usize,
    page: u32,
    bounds: Bounds,
    lines: usize,
    text: String,
    characters: usize,
    min_size: f64,
    all_bold: bool,
    bold_before_paren: bool,
}

fn is_layout_section_marker(text: &str) -> bool {
    let t = trimmed(text);
    let Some(stem) = t.strip_suffix(['.', ')']) else {
        return false;
    };
    if stem.is_empty() || stem.len() > 3 {
        return false;
    }
    let single_upper = stem.len() == 1 && stem.as_bytes()[0].is_ascii_uppercase();
    let short_digits =
        stem.len() <= 2 && stem.bytes().all(|b| b.is_ascii_digit()) && !stem.starts_with('0');
    let short_roman = matches!(
        stem,
        "I" | "II" | "III" | "IV" | "V" | "VI" | "VII" | "VIII"
    );
    single_upper || short_digits || short_roman
}

fn is_bold_title_with_paren(sum: &CellSummary) -> bool {
    if sum.all_bold || !sum.bold_before_paren || sum.lines != 1 {
        return false;
    }
    let t = trimmed(&sum.text);
    if !t.ends_with(')') {
        return false;
    }
    let Some((lead, rest)) = t.split_once('(') else {
        return false;
    };
    if rest.contains('(') {
        return false;
    }
    let paren = &rest[..rest.len() - 1];
    let lead = lead.trim_end();
    let letters = lead.chars().filter(|c| c.is_alphabetic()).count();
    let words = lead.split_whitespace().count();
    letters >= 8
        && words >= 2
        && paren.len() >= 3
        && paren.len() <= 45
        && !paren.ends_with(['.', '?', '!'])
        && !lead.ends_with(['.', ',', ';', ':', '?', '!'])
        && !is_other(lead)
}

fn summarize_layout_cell(
    model: &StructureModel,
    pages: &[PageContent],
    cell: usize,
) -> Option<CellSummary> {
    let mut stack = vec![(cell, 0usize)];
    let mut visited = 0usize;
    let mut page_num: Option<u32> = None;
    let mut bounds: Option<Bounds> = None;
    let mut prev_line_bottom: Option<f64> = None;
    let mut prev_line_h: f64 = 0.0;
    let mut prev_right: f64 = f64::NEG_INFINITY;
    let mut lines = 0usize;
    let mut text = String::new();
    let mut characters = 0usize;
    let mut min_size = f64::INFINITY;
    let mut all_bold = true;
    let mut seen_paren = false;
    let mut bold_before_paren = true;
    let mut single_p: Option<Option<usize>> = None;

    for kid in model.kid_elements(cell) {
        if model.elements[kid].mapped == "P" {
            single_p = match single_p {
                None => Some(Some(kid)),
                Some(_) => Some(None),
            };
        }
    }
    let report_elem = single_p.flatten().unwrap_or(cell);

    while let Some((el, next)) = stack.pop() {
        let element = &model.elements[el];
        let Some(&kid) = element.kids.get(next) else {
            continue;
        };
        stack.push((el, next + 1));
        match kid {
            Kid::Element(child) => {
                visited += 1;
                if visited > 200 {
                    break;
                }
                if model.elements[child].mapped != "Table" {
                    stack.push((child, 0));
                }
            }
            Kid::Content(ci) => {
                let Some(&ContentRef::Mcid {
                    page: Some(pg),
                    stream,
                    mcid,
                    ..
                }) = element.content.get(ci)
                else {
                    continue;
                };
                if let Some(p0) = page_num {
                    if pg != p0 {
                        continue;
                    }
                }
                let Some(page) = page_by_number(pages, pg) else {
                    continue;
                };
                if page.rotation % 360 != 0 {
                    return None;
                }
                let Some(leaf_ids) = page.sequence_leaves(stream, mcid) else {
                    continue;
                };
                for &leaf_id in leaf_ids {
                    let leaf = &page.leaves[leaf_id];
                    if leaf.kind != LeafKind::Text || leaf.artifact {
                        continue;
                    }
                    let fs = effective_font_size_pt(leaf);
                    if fs <= 0.0 {
                        continue;
                    }
                    let bold = is_bold_font(model.doc, leaf) || is_drawn_bold(leaf, fs);
                    for i in 0..leaf.string_count() {
                        let Some(rect) = leaf.bounds(i).map(Bounds::in_order) else {
                            continue;
                        };
                        let piece: String = leaf_text(leaf, i).collect();
                        let non_ws = piece.chars().filter(|c| !c.is_whitespace()).count();
                        if non_ws == 0 {
                            continue;
                        }
                        page_num.get_or_insert(pg);
                        bounds = union(bounds, rect);
                        let h = rect.height().max(fs);
                        match prev_line_bottom {
                            None => {
                                lines = 1;
                                prev_line_bottom = Some(rect.bottom);
                                prev_line_h = h;
                                prev_right = rect.right;
                            }
                            Some(pb) => {
                                if rect.top < pb + 0.45 * prev_line_h.min(h) {
                                    lines += 1;
                                    prev_line_bottom = Some(rect.bottom);
                                    prev_line_h = h;
                                    prev_right = rect.right;
                                    if text.len() <= LONGEST + 32
                                        && !text.ends_with(char::is_whitespace)
                                    {
                                        text.push(' ');
                                    }
                                } else {
                                    if rect.left - prev_right > 0.15 * h
                                        && text.len() <= LONGEST + 32
                                        && !text.ends_with(char::is_whitespace)
                                        && !piece.starts_with(char::is_whitespace)
                                    {
                                        text.push(' ');
                                    }
                                    prev_line_bottom = Some(pb.min(rect.bottom));
                                    prev_line_h = prev_line_h.max(h);
                                    prev_right = prev_right.max(rect.right);
                                }
                            }
                        }
                        if text.len() <= LONGEST + 32 {
                            text.push_str(&piece);
                        }
                        characters += non_ws;
                        min_size = min_size.min(fs);
                        all_bold &= bold;
                        if !seen_paren {
                            if let Some((before, _)) = piece.split_once('(') {
                                if before.chars().any(|c| !c.is_whitespace()) {
                                    bold_before_paren &= bold;
                                }
                                seen_paren = true;
                            } else {
                                bold_before_paren &= bold;
                            }
                        }
                    }
                }
            }
        }
    }
    let (Some(page), Some(bounds)) = (page_num, bounds) else {
        return None;
    };
    if characters == 0 || !min_size.is_finite() {
        return None;
    }
    Some(CellSummary {
        element: report_elem,
        page,
        bounds,
        lines,
        text,
        characters,
        min_size,
        all_bold,
        bold_before_paren: seen_paren && bold_before_paren,
    })
}

/// Detects untagged page-1 document titles and section headings inside headerless (`TH`-free)
/// layout tables in documents that have no tagged headings.
fn check_layout_table_headings(
    model: &StructureModel,
    pages: &[PageContent],
    texts: &Texts,
    has_outside_title: bool,
    collector: &mut IssueCollector,
) {
    let usual = &texts.usual;
    if usual.size <= 0.0 || !usual.size.is_finite() {
        return;
    }
    let max_outside_p1 = texts
        .blocks
        .iter()
        .filter(|b| b.page == 1)
        .map(|b| b.size)
        .fold(0.0f64, f64::max);
    let p1_mid_y = page_by_number(pages, 1)
        .and_then(|p| p.crop_box.or(p.media_box).map(Bounds::in_order))
        .map(|a| (a.bottom + a.top) / 2.0);
    let mut emitted_p1_title = has_outside_title;

    for table_idx in 0..model.elements.len() {
        if model.elements[table_idx].mapped != "Table" {
            continue;
        }
        if model
            .ancestors(table_idx)
            .any(|a| model.elements[a].mapped == "Table")
        {
            continue;
        }
        let mut rows: Vec<usize> = Vec::new();
        for kid in model.kid_elements(table_idx) {
            match model.elements[kid].mapped.as_str() {
                "TR" => rows.push(kid),
                "THead" | "TBody" | "TFoot" => {
                    rows.extend(
                        model
                            .kid_elements(kid)
                            .filter(|&r| model.elements[r].mapped == "TR"),
                    );
                }
                _ => {}
            }
        }
        if rows.len() < 4 {
            continue;
        }
        let mut has_th = false;
        let mut row_cells: Vec<Vec<usize>> = Vec::with_capacity(rows.len());
        let mut single_cell_rows = 0usize;
        let mut multi_cell_rows = 0usize;
        for &r in &rows {
            let mut cells = Vec::new();
            for c in model.kid_elements(r) {
                match model.elements[c].mapped.as_str() {
                    "TH" => {
                        has_th = true;
                        break;
                    }
                    "TD" => cells.push(c),
                    _ => {}
                }
            }
            if has_th {
                break;
            }
            if cells.len() == 1 {
                single_cell_rows += 1;
            } else if cells.len() >= 2 {
                multi_cell_rows += 1;
            }
            row_cells.push(cells);
        }
        if has_th || single_cell_rows == 0 {
            continue;
        }

        // Track A: page-1 document title in a 1-cell row of an irregular headerless layout table.
        if !emitted_p1_title && multi_cell_rows >= 1 {
            if let Some(mid_y) = p1_mid_y {
                let mut non_empty_seen = 0usize;
                for cells in &row_cells {
                    if non_empty_seen >= 5 {
                        break;
                    }
                    if cells.len() != 1 {
                        if cells
                            .iter()
                            .any(|&c| !trimmed(&start_of_text(model, c, pages, 8)).is_empty())
                        {
                            non_empty_seen += 1;
                        }
                        continue;
                    }
                    let Some(sum) = summarize_layout_cell(model, pages, cells[0]) else {
                        continue;
                    };
                    non_empty_seen += 1;
                    if sum.page != 1 || sum.bounds.bottom <= mid_y {
                        continue;
                    }
                    let larger = sum.min_size >= 1.5 * usual.size
                        || (sum.all_bold && sum.min_size >= 1.35 * usual.size);
                    if !larger || sum.min_size < max_outside_p1 - 0.5 {
                        continue;
                    }
                    let t = trimmed(&sum.text);
                    let letters = t.chars().filter(|c| c.is_alphabetic()).count();
                    let words = t.split_whitespace().count();
                    if sum.lines <= MOST_LINES
                        && sum.characters <= LONGEST
                        && letters >= 6
                        && words >= 2
                        && !t.ends_with(['.', ',', ';', ':'])
                        && !is_other(t)
                    {
                        let how_str = if sum.all_bold {
                            "is larger than most of the text, and bold"
                        } else {
                            "is larger than most of the text"
                        };
                        let place = Occurrence::at(Some(sum.page), Some(sum.bounds))
                            .in_element(sum.element)
                            .about(format!("{} {how_str}", quoted(t)));
                        collector.add_issue(
                            "heading-text/in-paragraph",
                            "Paragraph looks like a heading but is not tagged as one",
                            "warning",
                            &["quality"],
                            model.named(sum.element, place),
                        );
                        emitted_p1_title = true;
                        break;
                    }
                }
            }
        }

        // Track B: bold section headings directly above multi-line regular narrative paragraphs in
        // single-column Word-style layout tables (`> 50%` 1-cell rows, `>= 3` 1-cell rows).
        if single_cell_rows >= 3 && single_cell_rows * 2 > rows.len() {
            let mut single_summaries: Vec<(usize, CellSummary)> = Vec::new();
            let mut has_narrative = false;
            for (ri, cells) in row_cells.iter().enumerate() {
                let sum = if cells.len() == 1 {
                    summarize_layout_cell(model, pages, cells[0])
                } else if cells.len() == 2 {
                    match (
                        summarize_layout_cell(model, pages, cells[0]),
                        summarize_layout_cell(model, pages, cells[1]),
                    ) {
                        // Indented row with a blank left spacer TD.
                        (None, Some(right)) => Some(right),
                        // Section-marker row (`["A.", "Children residing..."]`).
                        (Some(left), Some(right))
                            if left.all_bold
                                && right.all_bold
                                && left.lines == 1
                                && left.page == right.page
                                && is_layout_section_marker(&left.text)
                                && on_same_row(&left.bounds, &right.bounds)
                                && left.bounds.right <= right.bounds.left + 2.0
                                && right.bounds.left - left.bounds.right
                                    <= 4.0 * right.min_size =>
                        {
                            let merged_bounds =
                                union(Some(left.bounds), right.bounds).unwrap_or(right.bounds);
                            let merged_text =
                                format!("{} {}", trimmed(&left.text), trimmed(&right.text));
                            let merged_chars = left.characters + right.characters;
                            Some(CellSummary {
                                element: right.element,
                                page: right.page,
                                bounds: merged_bounds,
                                lines: right.lines,
                                text: merged_text,
                                characters: merged_chars,
                                min_size: left.min_size.min(right.min_size),
                                all_bold: true,
                                bold_before_paren: false,
                            })
                        }
                        _ => None,
                    }
                } else {
                    None
                };
                let Some(sum) = sum else {
                    continue;
                };
                if !sum.all_bold
                    && sum.lines >= 2
                    && sum.characters >= 80
                    && sum.min_size >= SMALLER * usual.size
                    && sum.min_size <= 1.3 * usual.size
                {
                    has_narrative = true;
                }
                single_summaries.push((ri, sum));
            }
            if !has_narrative {
                continue;
            }
            for pair in single_summaries.windows(2) {
                let ((ri0, head), (ri1, body)) = (&pair[0], &pair[1]);
                // Allow at most one blank spacer row between heading and narrative body row.
                if *ri1 > *ri0 + 2 || head.page != body.page {
                    continue;
                }
                if !head.all_bold
                    || head.min_size < SMALLER * usual.size
                    || head.lines > 2
                    || head.characters > LONGEST
                {
                    continue;
                }
                if body.all_bold
                    || body.lines < 2
                    || body.characters < 80
                    || body.min_size < SMALLER * usual.size
                    || body.min_size > 1.3 * usual.size
                {
                    continue;
                }
                let h = head.min_size.max(body.min_size);
                let gap = head.bounds.bottom - body.bounds.top;
                if gap < -0.5 * h || gap > FURTHEST * h {
                    continue;
                }
                let t = trimmed(&head.text);
                let letters = t.chars().filter(|c| c.is_alphabetic()).count();
                let words = t.split_whitespace().count();
                if letters < 8
                    || words < 2
                    || t.ends_with(['.', ',', ';'])
                    || !t.starts_with(|c: char| c.is_alphanumeric() || is_opening(c))
                    || is_other(t)
                {
                    continue;
                }
                let how_str = if head.min_size >= LARGER * usual.size {
                    "is larger than most of the text, and bold"
                } else {
                    "is bold"
                };
                let place = Occurrence::at(Some(head.page), Some(head.bounds))
                    .in_element(head.element)
                    .about(format!("{} {how_str}", quoted(t)));
                collector.add_issue(
                    "heading-text/in-paragraph",
                    "Paragraph looks like a heading but is not tagged as one",
                    "warning",
                    &["quality"],
                    model.named(head.element, place),
                );
            }

            // Track B2: a trailing 1-cell bold (or bold lead-in + regular parenthetical) section
            // heading at the bottom of a layout table immediately above a following sibling
            // multi-row headerless form table (e.g. `Child Information (at time of incident)` above
            // the fields table).
            if let Some(&(last_ri, ref last)) = single_summaries.last() {
                let is_trailing_single = row_cells[last_ri].len() == 1
                    && row_cells[last_ri + 1..].iter().all(|c| {
                        c.iter()
                            .all(|&cell| summarize_layout_cell(model, pages, cell).is_none())
                    });
                let heading_bold = last.all_bold || is_bold_title_with_paren(last);
                let t = trimmed(&last.text);
                let letters = t.chars().filter(|c| c.is_alphabetic()).count();
                let words = t.split_whitespace().count();
                if is_trailing_single
                    && heading_bold
                    && last.lines == 1
                    && last.characters <= LONGEST
                    && last.min_size >= SMALLER * usual.size
                    && letters >= 8
                    && words >= 2
                    && !t.ends_with(['.', ',', ';', ':'])
                    && t.starts_with(|c: char| c.is_alphanumeric() || is_opening(c))
                    && !is_other(t)
                {
                    let next_table = model.elements[table_idx].parent.and_then(|parent| {
                        model
                            .kid_elements(parent)
                            .skip_while(|&k| k != table_idx)
                            .skip(1)
                            .find(|&k| {
                                model.elements[k].mapped == "Table"
                                    || !trimmed(&start_of_text(model, k, pages, 8)).is_empty()
                            })
                            .filter(|&k| model.elements[k].mapped == "Table")
                    });
                    if let Some(next_tbl) = next_table {
                        if has_multiple_rows(model, next_tbl) {
                            if let Some(tb) = model.pages(next_tbl).bounds_on(last.page) {
                                let gap = last.bounds.bottom - tb.top;
                                if overlaps_x(&last.bounds, &tb)
                                    && gap >= -0.5 * last.min_size
                                    && gap <= FURTHEST * last.min_size
                                {
                                    let how_str = if last.min_size >= LARGER * usual.size {
                                        "is larger than most of the text, and bold"
                                    } else {
                                        "is bold"
                                    };
                                    let place = Occurrence::at(Some(last.page), Some(last.bounds))
                                        .in_element(last.element)
                                        .about(format!("{} {how_str}", quoted(t)));
                                    collector.add_issue(
                                        "heading-text/in-paragraph",
                                        "Paragraph looks like a heading but is not tagged as one",
                                        "warning",
                                        &["quality"],
                                        model.named(last.element, place),
                                    );
                                }
                            }
                        }
                    }
                }
            }
        }
    }
}

/// Whether a stroked square checkbox sits immediately to the left of the first line of `block`,
/// indicating a print-form check box option label rather than an untagged section heading.
fn has_checkbox_left(pages: &[PageContent], block: &Block) -> bool {
    let Some(page) = page_by_number(pages, block.page) else {
        return false;
    };
    let line_h = block.last.height().max(block.size);
    let first_top = block.bounds.top;
    let first_bottom = if block.lines <= 1 {
        block.bounds.bottom
    } else {
        (first_top - 1.3 * line_h).max(block.bounds.bottom)
    };
    let first_h = (first_top - first_bottom).max(1.0);
    for leaf in &page.leaves {
        if leaf.kind != LeafKind::Path
            || leaf.points > 0
            || !is_shown(leaf)
            || !leaf.raw.is_true("stroked")
        {
            continue;
        }
        let Some(r) = leaf.union().map(Bounds::in_order) else {
            continue;
        };
        let (w, h) = (r.width(), r.height());
        if !(8.0..=24.0).contains(&w)
            || !(8.0..=24.0).contains(&h)
            || w < 0.75 * h
            || w > 1.35 * h
            || h < 0.65 * block.size
            || h > 2.2 * block.size
        {
            continue;
        }
        let gap = block.bounds.left - r.right;
        if !(1.0..=2.2 * block.size).contains(&gap) {
            continue;
        }
        let overlap = r.top.min(first_top) - r.bottom.max(first_bottom);
        if overlap >= 0.5 * first_h.min(h) {
            return true;
        }
    }
    false
}

/// Whether `block` (a larger-than-body heading inside a mixed container) sits directly above at
/// least two consecutive lines of untagged, non-artifact, regular-weight body prose in the same
/// column (which `texts::lines` skips because untagged leaves have no marked-content owner).
fn has_untagged_body_below(
    model: &StructureModel,
    pages: &[PageContent],
    block: &Block,
    usual: &Usual,
) -> bool {
    if !usual.is_smaller_than(block) || !usual.size.is_finite() || usual.size <= 0.0 {
        return false;
    }
    let Some(page) = page_by_number(pages, block.page) else {
        return false;
    };
    if page.rotation % 360 != 0 {
        return false;
    }
    let min_y = block.bounds.bottom - 6.0 * block.size;
    let max_top = block.bounds.bottom + 0.5 * block.last.height();
    let mut pieces: Vec<(Bounds, usize)> = Vec::new();
    for leaf in &page.leaves {
        if leaf.kind != LeafKind::Text
            || leaf.artifact
            || leaf.mcid_mark().is_some()
            || !is_shown(leaf)
        {
            continue;
        }
        let fs = effective_font_size_pt(leaf);
        if fs < SMALLER * usual.size || fs > 1.05 * usual.size || block.size < LARGER * fs {
            continue;
        }
        if is_bold_font(model.doc, leaf) || is_drawn_bold(leaf, fs) {
            continue;
        }
        for i in 0..leaf.string_count() {
            let Some(r) = leaf.bounds(i).map(Bounds::in_order) else {
                continue;
            };
            if r.top > max_top
                || r.bottom < min_y
                || !overlaps_x(&block.bounds, &r)
                || r.left < block.bounds.left - 2.0 * block.size
            {
                continue;
            }
            let chars = leaf_text(leaf, i)
                .flat_map(str::chars)
                .filter(|c| !c.is_whitespace())
                .count();
            if chars > 0 {
                pieces.push((r, chars));
            }
        }
    }
    if pieces.is_empty() {
        return false;
    }
    crate::fasthash::shell_sort_by(&mut pieces, |a, b| {
        b.0.top
            .total_cmp(&a.0.top)
            .then_with(|| a.0.left.total_cmp(&b.0.left))
    });
    let mut lines: Vec<(Bounds, usize)> = Vec::new();
    for (r, chars) in pieces {
        if let Some((last_b, last_c)) = lines.last_mut() {
            let min_h = last_b.height().min(r.height());
            let v_ov = last_b.top.min(r.top) - last_b.bottom.max(r.bottom);
            if min_h > 0.0 && v_ov >= 0.4 * min_h {
                *last_b = union(Some(*last_b), r).unwrap_or(*last_b);
                *last_c += chars;
                continue;
            }
        }
        lines.push((r, chars));
    }
    if lines.len() < 2 {
        return false;
    }
    let (first_b, first_c) = lines[0];
    let (second_b, second_c) = lines[1];
    let gap0 = block.bounds.bottom - first_b.top;
    let gap1 = first_b.bottom - second_b.top;
    let line_h = first_b.height().max(second_b.height()).max(usual.size);
    first_c >= LEAST_BELOW
        && second_c >= LEAST_BELOW
        && gap0 >= -0.5 * block.last.height()
        && gap0 <= 2.5 * block.size
        && gap1 >= -0.5 * line_h
        && gap1 <= 2.5 * line_h
}

/// Headings that are in one element with other text.
pub(super) fn check_headings_in_text(
    ctx: &ValidationContext,
    model: &StructureModel,
    pages: &[PageContent],
    texts: &Texts,
    collector: &mut IssueCollector,
) {
    let is_plain = |index: usize| {
        let mut around = std::iter::successors(Some(index), |&at| model.elements[at].parent);
        around.all(|at| {
            let el = &model.elements[at];
            PLAIN.contains(&el.mapped.as_str())
                || (el.standard.is_none()
                    && el.role != "Chart"
                    && !is_heading_name(&el.role)
                    && !el.role.to_ascii_lowercase().contains("title"))
        })
    };
    let Texts { blocks, usual, .. } = texts;
    let title = title(blocks, usual);
    let repeated = repeated(blocks);
    let mut color_cache = UnderlineCache::new(ctx, pages);
    for (at, block) in blocks.iter().enumerate().filter(|(_, block)| block.is_part) {
        let text = trimmed(&block.text);
        let below = text_below(blocks, at, usual);
        let colored = !usual.is_unlike(block)
            && !texts.entries.contains(&block.element)
            && is_plain(block.element)
            && below.is_some_and(|below| {
                color_cache.is_colored_heading(model, blocks, at, below, usual, &repeated, true)
            });
        let is_heading = colored
            || (usual.is_unlike(block)
                && block.is_title()
                && !block.has_gap
                && text.starts_with(|c: char| c.is_alphanumeric() || is_opening(c))
                && !text.ends_with(':')
                && !texts.entries.contains(&block.element)
                && is_plain(block.element));
        if !is_heading {
            continue;
        }
        if !usual.is_smaller_than(block) && has_checkbox_left(pages, block) {
            continue;
        }
        if below.is_some_and(|below| color_cache.is_widget_subcaption(block, below, usual)) {
            continue;
        }
        let is_paragraph = below.is_some_and(|below| {
            let is_full = below.characters >= LEAST_BELOW * below.lines;
            let is_sentence = below.text.trim_end().ends_with(['.', ':', '?', '!']);
            let is_text = is_full && (below.lines > 1 || is_sentence);
            is_text || text.starts_with(char::is_numeric)
        });
        if !colored
            && !is_paragraph
            && title != Some(at)
            && !has_untagged_body_below(model, pages, block, usual)
        {
            continue;
        }
        let how = if colored {
            "is in a distinct colour"
        } else {
            how(block, usual)
        };
        let place = Occurrence::at(Some(block.page), Some(block.bounds)).in_element(block.element);
        let context = format!("{} {how}", quoted(text));
        collector.add_issue(
            "heading-text/in-text",
            "Heading is in one element with other text",
            "warning",
            &["quality"],
            place.about(context),
        );
    }
    check_column_merged_headings(model, texts, &repeated, &is_plain, collector);
}

/// Detects bold or larger section headings trapped inside multi-column `P` elements that merge
/// horizontally disjoint text columns on the same visual row (for example two-column lists or
/// directories tagged line-by-line across columns). Requires independent multi-section column
/// flow (at least one mid-column heading beside regular text or below prior regular rows) so
/// two-column tables with a single top header row stay quiet.
fn check_column_merged_headings(
    model: &StructureModel,
    texts: &Texts,
    repeated: &FastSet<&str>,
    is_plain: &impl Fn(usize) -> bool,
    collector: &mut IssueCollector,
) {
    if texts.row_columns.is_empty()
        || texts.usual.is_bold_style()
        || !texts.usual.size.is_finite()
        || texts.usual.size <= 0.0
    {
        return;
    }
    let usual = &texts.usual;
    let mut by_page: std::collections::BTreeMap<u32, Vec<&RowColumnSegment>> =
        std::collections::BTreeMap::new();
    for seg in &texts.row_columns {
        if !is_plain(seg.element)
            || texts
                .tables
                .iter()
                .any(|t| t.overlaps(seg.page, &seg.bounds))
        {
            continue;
        }
        // Skip paragraphs inside non-plain ancestors already covered by other rules.
        if model.elements[seg.element].mapped != "P" {
            continue;
        }
        by_page.entry(seg.page).or_default().push(seg);
    }

    let is_alpha_text = |s: &str| -> bool {
        let mut alpha = 0usize;
        let mut digits = 0usize;
        for c in s.chars() {
            if c.is_alphabetic() {
                alpha += 1;
            } else if c.is_ascii_digit() {
                digits += 1;
            }
        }
        alpha >= 3 && alpha > digits
    };

    for (page, segs) in by_page {
        // Step 1: Discover 2..=3 dominant column-left anchors from split-row segments.
        let mut split_lefts: Vec<f64> = segs
            .iter()
            .filter(|s| s.from_split_row)
            .map(|s| s.bounds.left)
            .collect();
        if split_lefts.len() < 8 {
            continue;
        }
        split_lefts.sort_by(f64::total_cmp);
        let bucket_tol = 2.5 * usual.size;
        let mut buckets: Vec<(f64, usize)> = Vec::new();
        for x in split_lefts {
            if let Some(last) = buckets.last_mut() {
                if x - last.0 <= bucket_tol {
                    last.1 += 1;
                    continue;
                }
            }
            buckets.push((x, 1));
        }
        let min_col_sep = (6.0 * usual.size).max(60.0);
        let mut anchors: Vec<(f64, usize)> = Vec::new();
        for (x, count) in buckets.into_iter().filter(|&(_, c)| c >= 4) {
            if let Some(last) = anchors.last_mut() {
                if x - last.0 < min_col_sep {
                    if count > last.1 {
                        *last = (x, count);
                    }
                    continue;
                }
            }
            anchors.push((x, count));
        }
        if !(2..=3).contains(&anchors.len()) {
            continue;
        }
        let col_starts: Vec<f64> = anchors.iter().map(|&(x, _)| x).collect();

        // Step 2: Assign non-spanning segments on this page to their column.
        let mut cols: Vec<Vec<&RowColumnSegment>> = vec![Vec::new(); col_starts.len()];
        for &seg in &segs {
            let mut chosen = None;
            for c in 0..col_starts.len() {
                let left_ok = seg.bounds.left >= col_starts[c] - 2.0;
                let right_ok = if c + 1 < col_starts.len() {
                    seg.bounds.right <= col_starts[c + 1] - 1.5 * usual.size
                } else {
                    true
                };
                if left_ok && right_ok {
                    chosen = Some(c);
                    break;
                }
            }
            if let Some(c) = chosen {
                cols[c].push(seg);
            }
        }

        // Step 3: Verify at least 2 qualifying non-numeric, non-key-value prose/list columns.
        let mut qualifying_cols = 0usize;
        let mut col_ok = vec![false; cols.len()];
        for (c, col) in cols.iter().enumerate() {
            if col.len() < 6 {
                continue;
            }
            let mut unlike = 0usize;
            let mut reg = 0usize;
            let mut reg_alpha = 0usize;
            for seg in col {
                if usual.is_unlike_segment(seg) {
                    unlike += 1;
                } else {
                    reg += 1;
                    if is_alpha_text(&seg.text) {
                        reg_alpha += 1;
                    }
                }
            }
            if reg_alpha >= 5 && reg_alpha * 4 >= reg * 3 && unlike * 5 <= col.len() * 2 {
                col_ok[c] = true;
                qualifying_cols += 1;
            }
        }
        if qualifying_cols < 2 {
            continue;
        }

        // Step 4: Find 1..=2 line heading runs directly above >= 3 regular alphabetic lines.
        struct Candidate {
            element: usize,
            bounds: Bounds,
            text: String,
            how: &'static str,
            mid_column: bool,
        }
        let mut candidates: Vec<Candidate> = Vec::new();
        for (c, col) in cols.iter_mut().enumerate() {
            if !col_ok[c] {
                continue;
            }
            col.sort_by(|a, b| {
                b.bounds
                    .top
                    .total_cmp(&a.bounds.top)
                    .then_with(|| a.bounds.left.total_cmp(&b.bounds.left))
            });
            let mut reg_above = 0usize;
            let mut i = 0usize;
            while i < col.len() {
                let seg = col[i];
                if !usual.is_unlike_segment(seg) {
                    if is_alpha_text(&seg.text) {
                        reg_above += 1;
                    }
                    i += 1;
                    continue;
                }
                if seg.bounds.left > col_starts[c] + 2.0 * usual.size {
                    i += 1;
                    continue;
                }
                // Merge up to MOST_LINES immediately-following bold continuation lines in the same
                // column.
                let mut run_end = i + 1;
                let mut merged_lines = 1usize;
                let mut combined = trimmed(&seg.text).to_string();
                let mut area = seg.bounds;
                let mut from_split = seg.from_split_row;
                let mut has_reg_peer = seg.has_regular_peer;
                let mut min_size = seg.size;
                let mut all_bold = seg.is_bold || seg.weight >= usual.weight.saturating_add(200);
                while run_end < col.len() && merged_lines < MOST_LINES {
                    let prev = col[run_end - 1];
                    let next = col[run_end];
                    let h = prev.bounds.height().max(next.bounds.height()).max(1.0);
                    let gap = prev.bounds.bottom - next.bounds.top;
                    if usual.is_unlike_segment(next)
                        && next.bounds.left <= col_starts[c] + 2.0 * usual.size
                        && gap >= -0.35 * h
                        && gap <= 1.5 * h
                        && combined.chars().count() + 1 + next.characters <= LONGEST
                    {
                        combined.push(' ');
                        combined.push_str(trimmed(&next.text));
                        area = union(Some(area), next.bounds).unwrap_or(area);
                        from_split |= next.from_split_row;
                        has_reg_peer |= next.has_regular_peer;
                        min_size = min_size.min(next.size);
                        all_bold &= next.is_bold || next.weight >= usual.weight.saturating_add(200);
                        run_end += 1;
                        merged_lines += 1;
                    } else {
                        break;
                    }
                }
                let letters = combined.chars().filter(|ch| ch.is_alphabetic()).count();
                let valid_title = from_split
                    && letters >= LEAST_LETTERS
                    && combined.chars().count() <= LONGEST
                    && !combined.ends_with(['.', ',', ';', ':'])
                    && combined.starts_with(|ch: char| ch.is_alphanumeric() || is_opening(ch))
                    && !is_other(&combined)
                    && !repeated.contains(combined.as_str());
                if !valid_title {
                    i = run_end;
                    continue;
                }
                // Count consecutive regular alphabetic lines directly below in the same column.
                let mut reg_below = 0usize;
                let mut prev_bottom = area.bottom;
                let mut prev_h = col[run_end - 1].bounds.height().max(1.0);
                for &below in &col[run_end..] {
                    if usual.is_unlike_segment(below) || !is_alpha_text(&below.text) {
                        break;
                    }
                    let bh = below.bounds.height().max(1.0);
                    let gap = prev_bottom - below.bounds.top;
                    if gap < -0.5 * prev_h || gap > 2.5 * prev_h.max(bh) {
                        break;
                    }
                    reg_below += 1;
                    prev_bottom = below.bounds.bottom;
                    prev_h = bh;
                    if reg_below >= 3 {
                        break;
                    }
                }
                if reg_below >= 3 {
                    let how = match (min_size >= LARGER * usual.size, all_bold) {
                        (true, true) => "is larger than most of the text, and bold",
                        (true, false) => "is larger than most of the text",
                        (false, _) => "is bold",
                    };
                    candidates.push(Candidate {
                        element: seg.element,
                        bounds: area,
                        text: combined,
                        how,
                        mid_column: has_reg_peer || reg_above >= 3,
                    });
                }
                i = run_end;
            }
        }

        // Step 5: Emit only when independent multi-section column flow is evidenced on this page.
        if candidates.iter().any(|c| c.mid_column) {
            for cand in candidates {
                let place = Occurrence::at(Some(page), Some(cand.bounds)).in_element(cand.element);
                let context = format!("{} {}", quoted(&cand.text), cand.how);
                collector.add_issue(
                    "heading-text/in-text",
                    "Heading is in one element with other text",
                    "warning",
                    &["quality"],
                    place.about(context),
                );
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_hierarchical_section_numbers() {
        assert_eq!(section_number("8.0 Related Procedures"), Some(vec![8, 0]));
        assert_eq!(section_number("8.5 Running the Marker"), Some(vec![8, 5]));
        assert_eq!(section_number("8.5.1 Dilute stock"), Some(vec![8, 5, 1]));
        assert_eq!(
            section_number("6.1.1.Equilibrate tubes"),
            Some(vec![6, 1, 1])
        );
        assert_eq!(section_number("3. References"), Some(vec![3]));
        assert_eq!(section_number("2.5ml reagent"), None);
        assert_eq!(section_number("0.5 Start"), None);
        assert_eq!(section_number("Purpose"), None);

        assert!(is_child_section(&[8, 0], &[8, 1]));
        assert!(is_child_section(&[8, 5], &[8, 5, 1]));
        assert!(is_child_section(&[3], &[3, 1]));
        assert!(!is_child_section(&[8, 0], &[9, 1]));
        assert!(!is_child_section(&[8, 5], &[8, 6]));
        assert!(!is_child_section(&[8, 0], &[8, 0]));
    }

    #[test]
    fn parses_numbered_section_series_keys() {
        assert_eq!(section_series_key("Amendment 1"), Some((0, 1)));
        assert_eq!(section_series_key("Amendment 101"), Some((0, 101)));
        assert_eq!(section_series_key("SECTION 4"), Some((1, 4)));
        assert_eq!(section_series_key("Article 12"), Some((2, 12)));
        assert_eq!(section_series_key("Annex 3"), Some((6, 3)));
        assert_eq!(section_series_key("Table 1"), None);
        assert_eq!(section_series_key("Figure 2"), None);
        assert_eq!(section_series_key("Page 3"), None);
        assert_eq!(section_series_key("Amendment 1:"), None);
        assert_eq!(section_series_key("Amendment 1 extra"), None);
        assert_eq!(section_series_key("Amendment 0"), None);
    }

    #[test]
    fn parses_layout_section_markers() {
        assert!(is_layout_section_marker("A."));
        assert!(is_layout_section_marker("B)"));
        assert!(is_layout_section_marker("1."));
        assert!(is_layout_section_marker("12)"));
        assert!(is_layout_section_marker("II."));
        assert!(!is_layout_section_marker("A"));
        assert!(!is_layout_section_marker("0."));
        assert!(!is_layout_section_marker("Code."));
        assert!(!is_layout_section_marker("Section 1."));
    }
}
