// Copyright 2026 Matias Miranda Noriega (NullPtrError)
// SPDX-License-Identifier: MPL-2.0

//! Paragraphs whose text does not go together with their tags. `reading-order` (ISO 14289-1, 7.2;
//! WCAG 2.2, 1.3.2): the parts of a paragraph have the order in which they are on the page.
//! `paragraph-text` (Quality): a sentence does not go on in the next paragraph.

use std::sync::Arc;

use crate::collector::IssueCollector;
use crate::content_model::{union, Leaf, LeafKind, PageContent};
use crate::models::{quoted, Bounds, Occurrence};
use crate::rules::artifacted::text;
use crate::rules::contrast::effective_font_size_pt;
use crate::rules::lists::starts_with_label;
use crate::rules::reading_order::{can_stand_anywhere, each_sequence};
use crate::structure_model::StructureModel;

/// A paragraph of one line has at least as many characters if it can be a part of a longer one.
/// Shorter lines are often lists or addresses.
const LEAST: usize = 40;
/// The last line of a longer paragraph has at least as many, so it is a line and not a piece.
const LEAST_OF_LAST: usize = 10;
/// A wider gap in a line, in heights of the text, is one between the columns of a table.
const WIDEST_GAP: f64 = 2.0;
/// The next line of a sentence is not further below, in distances between the other lines or in
/// heights of the text, which can have double spacing.
const FURTHEST: [f64; 2] = [1.5, 2.5];

/// A string on a page.
struct Piece {
    page: usize,
    /// The way in which its text runs
    direction: Direction,
    /// The place of its visible characters if this way is the one to the right
    bounds: Bounds,
    /// The widest gap between them
    gap: f64,
    /// In the space of the page
    place: Bounds,
    font: Option<Arc<str>>,
    text: String,
}

/// A vector with the length 1.
#[derive(Clone, Copy, PartialEq)]
struct Direction(f64, f64);

/// Strings next to each other.
struct Line {
    page: usize,
    bounds: Bounds,
    /// The first and the last font, and the height of the text in it
    fonts: [(Option<Arc<str>>, f64); 2],
    text: String,
    direction: Direction,
    has_columns: bool,
}

struct Paragraph {
    element: usize,
    /// The first line, and the last one if there are several
    first: Line,
    last: Option<Line>,
    /// The right edge of the column in which its last line is
    right: f64,
    /// The width of the widest line
    width: f64,
    /// The largest distance between two lines, if there are several below each other
    distance: Option<f64>,
    /// The last string, and whether there is another one
    previous: Piece,
    has_several: bool,
    /// Whether it has a text that is read from the right to the left
    is_from_right: bool,
    /// The first string that is read after one that it is above or in front of
    wrong: Option<(Occurrence, String)>,
}

impl Piece {
    fn font(&self) -> (Option<Arc<str>>, f64) {
        (self.font.clone(), self.bounds.height())
    }

    /// Whether a gap is one between the columns of a table.
    fn is_wide(&self, gap: f64) -> bool {
        gap > WIDEST_GAP * self.bounds.height()
    }
}

impl Line {
    fn new(piece: &Piece) -> Self {
        Line {
            page: piece.page,
            bounds: piece.bounds,
            fonts: [piece.font(), piece.font()],
            text: piece.text.clone(),
            direction: piece.direction,
            has_columns: piece.is_wide(piece.gap),
        }
    }

    fn add(&mut self, piece: &Piece) {
        let gap = piece.bounds.left - self.bounds.right;
        let has_space =
            self.text.ends_with(char::is_whitespace) || piece.text.starts_with(char::is_whitespace);
        // Many programs leave out the spaces.
        if gap > 0.15 * piece.bounds.height() && !has_space {
            self.text.push(' ');
        }
        self.has_columns |= piece.is_wide(gap.max(piece.gap));
        self.text.push_str(&piece.text);
        self.bounds = union(Some(self.bounds), piece.bounds).unwrap_or(self.bounds);
        self.fonts[1] = piece.font();
    }

    /// How far it is below another line of the same column.
    fn distance_from(&self, above: &Line) -> Option<f64> {
        let (a, b) = (&above.bounds, &self.bounds);
        let is_below = self.page == above.page
            && self.direction.is_like(above.direction)
            && b.bottom < a.bottom
            && b.left < a.right
            && a.left < b.right;
        is_below.then_some(a.bottom - b.bottom)
    }

    fn characters(&self) -> usize {
        self.text.trim().chars().count()
    }

    fn ends_with_digit(&self) -> bool {
        self.text.trim_end().ends_with(|c: char| c.is_ascii_digit())
    }

    fn first_word(&self) -> &str {
        self.text.split_whitespace().next().unwrap_or_default()
    }
}

impl Paragraph {
    fn new(element: usize, piece: Piece) -> Self {
        let first = Line::new(&piece);
        Paragraph {
            element,
            right: first.bounds.right,
            width: first.bounds.width(),
            distance: None,
            first,
            last: None,
            is_from_right: is_from_right(&piece.text),
            previous: piece,
            has_several: false,
            wrong: None,
        }
    }

    fn last(&self) -> &Line {
        self.last.as_ref().unwrap_or(&self.first)
    }

    fn add(&mut self, piece: Piece, page: u32) {
        self.is_from_right |= is_from_right(&piece.text);
        let line = self.last.as_mut().unwrap_or(&mut self.first);
        let (before, now) = (&self.previous.bounds, &piece.bounds);
        let is_near = line.page == piece.page && line.direction.is_like(piece.direction);
        let height = before.height().min(now.height());
        let is_beside =
            is_near && 2.0 * (before.top.min(now.top) - before.bottom.max(now.bottom)) >= height;
        let shared = line.bounds.right.min(now.right) - line.bounds.left.max(now.left);
        let is_above = is_near
            && now.bottom >= before.top - 0.25 * height
            && 2.0 * shared >= line.bounds.width().min(now.width());
        let is_in_front = is_beside && now.right <= before.left;
        let is_wrong =
            (is_above || is_in_front) && has_word(&piece.text) && has_word(&self.previous.text);
        if is_wrong && self.wrong.is_none() {
            let place = Occurrence::at(Some(page), Some(piece.place)).in_element(self.element);
            let [text, before] = [&piece.text, &self.previous.text].map(|text| quoted(text));
            self.wrong = Some((place, format!("{text} is read after {before}")));
        }
        if is_beside && !is_in_front {
            line.add(&piece);
            self.right = self.right.max(line.bounds.right);
        } else {
            let line = Line::new(&piece);
            let is_in_column = is_near && shared > 0.0;
            let edge = if is_in_column { self.right } else { f64::MIN };
            self.right = edge.max(line.bounds.right);
            let distance = line.distance_from(self.last());
            self.distance = match (self.distance, distance) {
                (Some(a), Some(b)) => Some(a.max(b)),
                (a, b) => a.or(b),
            };
            self.last = Some(line);
        }
        self.width = self.width.max(self.last().bounds.width());
        self.previous = piece;
        self.has_several = true;
    }

    /// Whether the text of `next` is the rest of a sentence of this paragraph. `is_parted` says
    /// whether a figure or the like is between them.
    fn goes_on_in(&self, next: &Paragraph, is_parted: bool) -> bool {
        let (line, below) = (self.last(), &next.first);
        let ends_within = |c: char| {
            c.is_alphanumeric() || matches!(c, ',' | '-' | '\u{ad}' | '\u{2010}'..='\u{2015}')
        };
        let word = below.first_word();
        let is_symbol = |c: char| matches!(c, '\u{1d400}'..='\u{1d7ff}');
        let is_word = word.starts_with(char::is_lowercase)
            && word.chars().all(|c| {
                c.is_alphabetic() && !is_symbol(c) || matches!(c, '-' | '\'' | '’' | ',' | '.')
            });
        // Such as the "or" between two boxes
        let is_label = next.last.is_none()
            && word == below.text.trim()
            && word.ends_with(char::is_alphanumeric);
        // Two entries of an index, each with the number of its page
        let is_index = line.ends_with_digit() && below.ends_with_digit();
        let least = if self.last.is_some() {
            LEAST_OF_LAST
        } else {
            LEAST
        };
        let [(font, height), (next_font, next_height)] = [&line.fonts[1], &below.fonts[0]];
        // A line ends where its next word has no place.
        let letter = below.bounds.width() / below.characters().max(1) as f64;
        let needed = letter * (word.chars().count() + 1) as f64;
        let right = self.right.max(line.bounds.left + next.width);
        // It may go on in another column or on another page.
        let [lines, heights] = FURTHEST;
        let usual = self.distance.or(next.distance);
        let furthest = usual.map_or(heights * height, |usual| lines * usual);
        let is_far = !is_parted && below.distance_from(line).is_some_and(|d| d > furthest);
        is_word
            && has_word(&below.text)
            && !is_label
            && !is_index
            && !starts_with_label(&below.text)
            && line.text.trim_end().ends_with(ends_within)
            && !self.is_from_right
            && !next.is_from_right
            && font == next_font
            && (height - next_height).abs() <= 1.0
            && !line.has_columns
            && !below.has_columns
            && !is_far
            && line.characters() >= least
            && line.bounds.right + needed > right
    }
}

impl Direction {
    /// The direction of a string with several characters.
    fn of(leaf: &Leaf, string: usize) -> Option<Self> {
        let [first, .., last] = leaf.glyph_rects.get(string)? else {
            return None;
        };
        let x = (last.left - first.left) + (last.right - first.right);
        let y = (last.bottom - first.bottom) + (last.top - first.top);
        let length = x.hypot(y);
        // Characters may have no width.
        if !(length.is_finite() && length >= 0.01) {
            return None;
        }
        let (x, y) = (x / length, y / length);
        // Most texts run along a side of the page.
        Some(if x.abs() < 0.03 {
            Direction(0.0, y.signum())
        } else if y.abs() < 0.03 {
            Direction(x.signum(), 0.0)
        } else {
            Direction(x, y)
        })
    }

    /// The one to the right for a reader who has the page turned clockwise.
    fn of_page(rotation: i64) -> Self {
        match rotation {
            90 => Direction(0.0, 1.0),
            180 => Direction(-1.0, 0.0),
            270 => Direction(0.0, -1.0),
            _ => Direction(1.0, 0.0),
        }
    }

    fn is_like(self, other: Self) -> bool {
        self.0 * other.0 + self.1 * other.1 > 0.99
    }

    /// A box on the page, turned so that a text that runs this way runs to the right. Text of
    /// `size` points is in it.
    fn turn(self, b: &Bounds, size: f64) -> Bounds {
        let Direction(x, y) = self;
        let turned = |a: f64, b: f64| (a * x + b * y, b * x - a * y);
        if x == 0.0 || y == 0.0 {
            let (a, c) = turned(b.left, b.bottom);
            let (e, f) = turned(b.right, b.top);
            return Bounds::new(a, c, e, f).in_order();
        }
        // A box around a slanted text is larger than the text. Half of a usual character is about a
        // quarter as wide as the text is high.
        let (a, c) = turned((b.left + b.right) / 2.0, (b.bottom + b.top) / 2.0);
        Bounds::new(
            a - size / 4.0,
            c - size / 2.0,
            a + size / 4.0,
            c + size / 2.0,
        )
    }
}

/// The place of the visible characters of a string, turned so that the text runs to the right, and
/// the widest gap between them.
fn ink(leaf: &Leaf, string: usize, direction: Direction) -> Option<(Bounds, f64)> {
    let size = effective_font_size_pt(leaf);
    let glyphs = leaf.strings.get(string)?.iter();
    let cells = glyphs.zip(leaf.glyph_rects.get(string)?);
    let is_visible = |text: &str| !text.trim().is_empty();
    let cells = cells.filter(|(glyph, _)| glyph.text.as_deref().is_some_and(is_visible));
    let mut place: Option<(Bounds, f64)> = None;
    for (_, cell) in cells.filter(|(_, cell)| cell.is_finite()) {
        let cell = direction.turn(cell, size);
        place = Some(match place {
            Some((bounds, gap)) => (
                union(Some(bounds), cell).unwrap_or(bounds),
                gap.max(cell.left - bounds.right),
            ),
            None => (cell, 0.0),
        });
    }
    place
}

/// Whether a text is more than single letters.
fn has_word(text: &str) -> bool {
    let mut words = text.split_whitespace();
    words.any(|word| word.chars().filter(|c| c.is_alphabetic()).nth(1).is_some())
}

fn is_from_right(text: &str) -> bool {
    text.chars().any(
        |c| matches!(c, '\u{590}'..='\u{8ff}' | '\u{fb1d}'..='\u{fdff}' | '\u{fe70}'..='\u{fefc}'),
    )
}

pub fn check_paragraphs(
    model: &StructureModel,
    pages: &[PageContent],
    part: u32,
    collector: &mut IssueCollector,
) {
    let mut last: Option<Paragraph> = None;
    let mut open: Option<Paragraph> = None;
    let mut finish = |last: &mut Option<Paragraph>, paragraph: Paragraph| {
        report(model, part, last.as_ref(), &paragraph, collector);
        *last = Some(paragraph);
    };
    each_sequence(model, pages, |number, leaves, element| {
        let page = &pages[number];
        if model.elements[element].mapped != "P" {
            if let Some(paragraph) = open.take() {
                finish(&mut last, paragraph);
            }
            last = None;
            return;
        }
        // What is painted again with the same identifier has a finding of its own.
        let sequence = |leaf: &Leaf| leaf.mcid_mark().and_then(|mark| mark.seq);
        let first = leaves.first().map(|&leaf| sequence(&page.leaves[leaf]));
        let leaves = leaves.iter().map(|&leaf| &page.leaves[leaf]);
        let leaves = leaves.take_while(|leaf| Some(sequence(leaf)) == first);
        let texts = leaves.filter(|leaf| leaf.kind == LeafKind::Text && !leaf.artifact);
        for (leaf, i) in texts.flat_map(|leaf| (0..leaf.string_count()).map(move |i| (leaf, i))) {
            let string: String = text(leaf, i).collect();
            let Some(place) = leaf.bounds(i).map(Bounds::in_order) else {
                continue;
            };
            let previous = open.as_ref().map(|p| &p.previous);
            let usual = || match previous {
                Some(previous) if previous.page == number => previous.direction,
                _ => Direction::of_page(page.rotation),
            };
            let direction = Direction::of(leaf, i).unwrap_or_else(usual);
            let Some((bounds, gap)) = ink(leaf, i, direction) else {
                continue;
            };
            let piece = Piece {
                page: number,
                direction,
                bounds,
                gap,
                place,
                font: leaf.font_object.clone(),
                text: string,
            };
            match &mut open {
                Some(paragraph) if paragraph.element == element => {
                    paragraph.add(piece, page.page_number);
                }
                _ => {
                    if let Some(paragraph) = open.take() {
                        finish(&mut last, paragraph);
                    }
                    open = Some(Paragraph::new(element, piece));
                }
            }
        }
    });
    if let Some(paragraph) = open.take() {
        finish(&mut last, paragraph);
    }
}

fn report(
    model: &StructureModel,
    part: u32,
    before: Option<&Paragraph>,
    paragraph: &Paragraph,
    collector: &mut IssueCollector,
) {
    // The clause about the order of the tags is one of PDF/UA-1.
    let standards: &[&str] = if part == 1 {
        &["pdfua", "wcag"]
    } else {
        &["wcag"]
    };
    match &paragraph.wrong {
        // There is no order to check, or one that is not known.
        _ if !paragraph.has_several || paragraph.is_from_right => {}
        Some((place, context)) => collector.add_issue(
            "reading-order/in-paragraph",
            "Text of a paragraph is read after text that it is above or in front of; a person has to check the reading order",
            "warning",
            standards,
            place.clone().about(context.clone()),
        ),
        None => collector.record_pass_of("reading-order", standards),
    }
    let parent = model.elements[paragraph.element].parent;
    let Some(before) = before.filter(|b| model.elements[b.element].parent == parent) else {
        return;
    };
    let between = model.elements.get(before.element..paragraph.element);
    let is_parted = between
        .unwrap_or_default()
        .iter()
        .any(|element| element.parent == parent && can_stand_anywhere(&element.mapped));
    if before.goes_on_in(paragraph, is_parted) {
        collector.add_element_issue_with(
            model,
            before.element,
            "paragraph-text/split",
            "Sentence goes on in the next paragraph element",
            "warning",
            &["quality"],
            format!(
                "The next paragraph goes on with {}",
                quoted(&paragraph.first.text)
            ),
        );
    } else {
        collector.record_pass(&["quality"]);
    }
}
