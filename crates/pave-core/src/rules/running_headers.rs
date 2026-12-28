// Copyright 2026 Matias Miranda Noriega (NullPtrError)
// SPDX-License-Identifier: MPL-2.0

//! `running-header` (ISO 14289-1, 7.8): a text that pages repeat in the same place of their margins
//! is most likely a running header or footer, which has to be an artifact. Nothing in the file says
//! so for sure, so this only asks for a look.

use crate::collector::IssueCollector;
use crate::content_model::{union, Leaf, LeafKind, Mark, PageContent};
use crate::fasthash::{FastHasher, FastMap};
use crate::models::{quoted, Bounds, Occurrence};
use crate::rules::artifacted::{body, intersects, text, text_and_place, REPEATED_ON};
use crate::rules::contrast::{effective_font_size_pt, is_checked};
use crate::rules::reading_order::turned;
use crate::rules::text::page_by_number;
use crate::rules::text_runs::neighbours;
use crate::structure_model::StructureModel;
use std::cell::OnceCell;
use std::collections::HashSet;
use std::hash::{Hash, Hasher};

/// How many characters a running header has at most.
const LONGEST: usize = 300;
/// How many of the numbers of a text may be the page number.
const NUMBERS: usize = 4;
/// Left and right pages can have different headers, so that each is on every other page.
const NEXT: u32 = 2;

#[derive(Clone, Copy, PartialEq)]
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
        let characters = self.text.chars().filter(|c| c.is_alphanumeric());
        largest_in_body > 0.0
            && self.points >= LARGER * largest_in_body
            && characters.take(2).count() == 2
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
    if pages.len() < REPEATED_ON as usize {
        return;
    }
    let mut texts: Vec<Text> = Vec::new();
    for page in pages {
        texts_in_margins(model, page, &mut texts, part == 1);
    }
    let copies = {
        let repeated = repeated(&texts);
        let found = texts
            .iter()
            .filter(|text| text.element.is_some() && repeated_on(&repeated, text) > 0);
        copies(pages, &found.map(|text| text.page).collect())
    };
    texts.retain(|text| !copies.contains(&text.page));
    let repeated = repeated(&texts);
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
            let is_outermost = !others
                .iter()
                .any(|other| text.is_inside_of(&turned(&other.bounds, turn)));
            if times == 0
                || !is_outermost
                || text.element.is_some_and(|e| !can_be_running(model, e))
            {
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
                place.in_element(element).about(format!("On {times} pages: {}", quoted(&text.text))),
            );
        }
    }
}

/// The size of the largest characters in the body of a page, or 0.
fn largest_in_body(pages: &[PageContent], page: u32) -> f64 {
    let page = page_by_number(pages, page);
    let body = page.and_then(|p| Some((p, body(&p.crop_box.or(p.media_box)?))));
    let Some((page, body)) = body else { return 0.0 };
    let is_in_body = |leaf: &&Leaf| {
        let mut strings = 0..leaf.string_count();
        let is_word = |i| text(leaf, i).any(|s| s.contains(char::is_alphanumeric));
        let is_there = |i| leaf.bounds(i).is_some_and(|b| intersects(&b, &body));
        leaf.kind == LeafKind::Text && strings.any(|i| is_there(i) && is_word(i))
    };
    let leaves = page.leaves.iter().filter(is_in_body);
    leaves.map(effective_font_size_pt).fold(0.0, f64::max)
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

/// Those of the pages with the numbers `wanted` that show nothing else in their bodies than others
/// do, such as the copies of a form. Their margins say nothing about running headers.
fn copies(pages: &[PageContent], wanted: &HashSet<u32>) -> HashSet<u32> {
    let strings = |page: &PageContent| -> Vec<(u64, usize)> {
        let Some(body) = page.crop_box.or(page.media_box).map(|b| body(&b)) else {
            return Vec::new();
        };
        let leaves = page.leaves.iter().filter(|l| l.kind == LeafKind::Text);
        let strings = leaves.flat_map(|leaf| (0..leaf.string_count()).map(move |i| (leaf, i)));
        let strings = strings.filter_map(|(leaf, i)| {
            let rect = leaf.bounds(i).filter(|rect| intersects(rect, &body))?;
            let letters = text(leaf, i).flat_map(str::chars);
            let letters = letters.filter(|c| c.is_alphanumeric()).count();
            let mut hasher = FastHasher::default();
            text_and_place(leaf, i, &rect).hash(&mut hasher);
            Some((hasher.finish(), letters))
        });
        strings.collect()
    };
    let wanted = pages.iter().filter(|p| wanted.contains(&p.page_number));
    let bodies: Vec<(u32, Vec<(u64, usize)>)> = wanted
        .map(|page| (page.page_number, strings(page)))
        .collect();
    // For each string the last page that has it, and whether another one has it too.
    let mut shared: FastMap<u64, (u32, bool)> = Default::default();
    for (page, strings) in &bodies {
        for (string, _) in strings {
            let (first, is_shared) = shared.entry(*string).or_insert((*page, false));
            *is_shared |= first != page;
        }
    }
    let is_copy = |strings: &[(u64, usize)]| {
        let (mut own, mut common) = (0, 0);
        for (string, letters) in strings {
            *(if shared[string].1 {
                &mut common
            } else {
                &mut own
            }) += letters;
        }
        own <= common
    };
    let copies = bodies.iter().filter(|(_, strings)| is_copy(strings));
    copies.map(|(page, _)| *page).collect()
}

/// Adds what the elements of a page show in its margins.
fn texts_in_margins(
    model: &StructureModel,
    page: &PageContent,
    texts: &mut Vec<Text>,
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
    /// The number of an element in `texts`, and whether it has text in the body.
    #[derive(Default)]
    struct Known {
        number: Option<usize>,
        in_body: bool,
    }
    let mut elements: FastMap<usize, Known> = Default::default();
    let mut last: Option<(*const std::sync::Arc<Mark>, usize)> = None;
    let mut artifacts: Vec<Bounds> = Vec::new();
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
                let word = text(leaf, i).any(|s| s.contains(char::is_alphanumeric));
                if !word && (!missing || text(leaf, i).all(|s| s.trim().is_empty())) {
                    continue;
                }
                let Some(rect) = leaf.bounds(i).map(Bounds::in_order) else {
                    continue;
                };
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
        let element = match last {
            Some((known, element)) if known == marks => element,
            _ => {
                let owner = leaf.mcid_mark().and_then(|mark| mark.owner.as_deref());
                let Some(element) = owner.and_then(|owner| model.index_of(owner)) else {
                    continue;
                };
                last = Some((marks, element));
                element
            }
        };
        let mut points = None;
        for i in 0..leaf.string_count() {
            if text(leaf, i).all(|s| s.trim().is_empty()) {
                continue;
            }
            let Some(rect) = leaf.bounds(i).map(Bounds::in_order) else {
                continue;
            };
            let known = elements.entry(element).or_default();
            if intersects(&rect, &body) {
                known.in_body = true;
                continue;
            }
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
        found.keys = keys(found.page, &found.bounds, &found.text).collect();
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

/// What two texts have in common if they are the same on their pages: the text and the left end,
/// the middle or the right end of its place. A number may count the pages.
fn keys<'t>(page: u32, bounds: &Bounds, text: &'t str) -> impl Iterator<Item = u64> + 't {
    let (left, right, bottom) = (bounds.left, bounds.right, bounds.bottom.round() as i64);
    let across = [left, (left + right) / 2.0, right].map(|x| x.round() as i64);
    let has_letters = text.chars().any(char::is_alphabetic);
    let whole = has_letters.then_some((text.len()..text.len(), None));
    let numbers = numbers(text).map(move |(range, n)| (range, Some(n - i64::from(page))));
    whole
        .into_iter()
        .chain(numbers)
        .flat_map(move |(range, number)| {
            let mut hasher = FastHasher::default();
            for part in [&text[..range.start], &text[range.end..]] {
                for c in part.chars().filter(|c| !c.is_whitespace()) {
                    hasher.write_u32(c.into());
                }
                hasher.write_u32(u32::MAX);
            }
            (number, bottom).hash(&mut hasher);
            let text = hasher.finish();
            across.into_iter().enumerate().map(move |place| {
                let mut hasher = FastHasher::default();
                (text, place).hash(&mut hasher);
                hasher.finish()
            })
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
            keys(page, &bounds, text).collect()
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
}
