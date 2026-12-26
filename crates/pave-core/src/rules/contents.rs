// Copyright 2026 Matias Miranda Noriega (NullPtrError)
// SPDX-License-Identifier: MPL-2.0

//! `toc-tagging` (Quality): lines that end with a page number, one after the other, are a table of
//! contents. Without its tags, a screen reader reads it as a row of paragraphs, and people cannot
//! go to it or skip it.

use crate::collector::IssueCollector;
use crate::content_model::union;
use crate::fasthash::FastMap;
use crate::models::{quoted, Bounds, Occurrence};
use crate::rules::lists::trimmed;
use crate::rules::texts::{Block, Line, Texts, PLAIN};
use crate::structure_model::StructureModel;

/// So many lines have dots or a gap before their number, and so many of them are on one page. Fewer
/// can be anything, such as the footers of several pages.
const LEAST: usize = 5;
const LEAST_ON_PAGE: usize = 3;
/// So many other lines can be between two entries: the first lines of a long one, or the name of a
/// part.
const BETWEEN: usize = 3;
/// And so many where the page changes, with its footer and header.
const BETWEEN_PAGES: usize = 8;
/// The most digits that a page number has.
const DIGITS: usize = 4;

/// A table of contents that has no tags of its own.
pub(crate) struct Contents {
    page: u32,
    /// The part of it on its first page.
    bounds: Bounds,
    text: String,
    entries: usize,
    /// How many entries with dots or a gap its pages have.
    on_pages: FastMap<u32, usize>,
    /// How many entries have the same number in front of them.
    lines_of_form: usize,
    /// The first and the last number.
    numbers: (u32, u32),
    last_page: u32,
    /// The elements of the entries.
    pub(super) elements: Vec<usize>,
    /// The entries since the last one with dots or a gap before the number, each with its number.
    /// They count if another one follows.
    open: Vec<(u32, usize)>,
}

impl Contents {
    fn starting_with(line: &Block, bounds: Bounds, number: u32) -> Self {
        Self {
            page: line.page,
            bounds,
            text: line.text.clone(),
            entries: 0,
            on_pages: FastMap::default(),
            lines_of_form: 0,
            numbers: (number, number),
            last_page: line.page,
            elements: Vec::new(),
            open: Vec::new(),
        }
    }

    /// Whether an entry can follow, after so many other lines.
    fn goes_on(&self, line: &Block, number: u32, others: usize) -> bool {
        let most = match self.last_page == line.page {
            true => BETWEEN,
            false => BETWEEN_PAGES,
        };
        others <= most && self.numbers.1 <= number
    }

    fn add(&mut self, line: &Block, bounds: Bounds, number: u32) {
        for (at, element) in self.open.drain(..) {
            if at <= number {
                self.entries += 1;
                self.elements.push(element);
            }
        }
        self.entries += 1;
        self.elements.push(line.element);
        *self.on_pages.entry(line.page).or_default() += 1;
        self.numbers.1 = number;
        self.last_page = line.page;
        if self.page == line.page {
            self.bounds = union(Some(self.bounds), bounds).unwrap_or(self.bounds);
        }
    }

    fn is_long_enough(&self) -> bool {
        let on_pages = || self.on_pages.values();
        on_pages().sum::<usize>() >= LEAST
            && on_pages().any(|&on| on >= LEAST_ON_PAGE)
            && self.numbers.0 < self.numbers.1
            && 2 * self.lines_of_form <= self.entries
    }

    /// The text of the first entry, without the dots and the number.
    fn first_text(&self) -> &str {
        let dots = ["...", ". . .", "\u{2026}", "\u{B7}\u{B7}"];
        let end = dots.iter().filter_map(|dots| self.text.find(dots)).min();
        trimmed(&self.text[..end.unwrap_or(self.text.len())])
    }
}

/// The number at the end of a line, and the characters before it. If this is a range of pages, or the
/// number of a chapter and a page in it, the first one counts.
fn number(line: &Block) -> Option<(u32, &[char])> {
    let digits = |text: &[char]| text.iter().rev().take_while(|c| c.is_ascii_digit()).count();
    let mut end = line.end();
    let mut length = digits(end);
    if let (true, [before @ .., '-' | '\u{2013}']) = (length > 0, &end[..end.len() - length]) {
        if digits(before) > 0 {
            (end, length) = (before, digits(before));
        }
    }
    let (before, number) = end.split_at(end.len() - length);
    let number: String = number.iter().collect();
    let is_number = (1..=DIGITS).contains(&length);
    is_number.then_some((number.parse().ok()?, before))
}

/// Whether a line is to the right of the one before it.
fn is_beside(line: &Block, last: &Block) -> bool {
    let middle = line.bounds.bottom + 0.5 * line.bounds.height();
    line.page == last.page
        && (last.last.bottom..last.last.top).contains(&middle)
        && line.bounds.left > last.last.right
}

/// Whether a text is only a number.
fn is_number(line: &Block) -> bool {
    number(line).is_some_and(|(_, before)| before.iter().all(|&c| c == '\0'))
}

fn has_letters(line: &Block) -> bool {
    line.text.chars().filter(|c| c.is_alphabetic()).count() >= 3
}

/// The number at the end of an entry, and whether there are dots or a gap before it.
fn entry(line: &Block, beside: Option<&Block>) -> Option<(u32, bool)> {
    if let Some((number, _)) = beside.and_then(number) {
        return has_letters(line).then_some((number, true));
    }
    let (number, before) = number(line)?;
    let is_dot = |c: &&char| matches!(c, '.' | '\u{B7}' | '\u{2026}');
    let dots = before.iter().rev().take_while(is_dot).count();
    // Not much text can be left for the last line of a long entry.
    if dots >= 3 || before.ends_with(&['\u{2026}']) {
        return Some((number, true));
    }
    let word = trimmed(&line.text).split_whitespace().next_back()?;
    let is_apart = word.starts_with(|c: char| c.is_ascii_digit());
    (is_apart && has_letters(line)).then_some((number, false))
}

/// The tables of contents of a document that are tagged as paragraphs.
pub(super) fn contents(model: &StructureModel, lines: &[Line]) -> Vec<Contents> {
    let is_plain = |index: usize| {
        let mut around = std::iter::successors(Some(index), |&at| model.elements[at].parent);
        around.all(|at| PLAIN.contains(&model.elements[at].mapped.as_str()))
    };
    let mut found = Vec::new();
    // The last one, and how many lines after its last entry are none.
    let mut open: Option<Contents> = None;
    let mut others = 0;
    // How many entries with dots or a gap each page has.
    let mut all: FastMap<u32, usize> = FastMap::default();
    let mut lines = lines.iter().map(|line| &line.block).peekable();
    let mut before: Option<&Block> = None;
    while let Some(line) = lines.next() {
        // The lines of a form have a number, and often the same one again in front of their field.
        // That one can also be in another element.
        let own = before
            .replace(line)
            .filter(|b| is_number(b) && is_beside(line, b));
        let own = own.and_then(number).map(|(own, _)| own);
        let beside = lines.next_if(|next| {
            next.element == line.element && is_number(next) && is_beside(next, line)
        });
        let last = beside.unwrap_or(line);
        let has_more_columns = lines.peek().is_some_and(|next| is_beside(next, last));
        let entry = entry(line, beside).filter(|_| !has_more_columns && is_plain(line.element));
        match entry {
            Some((number, true)) if open.is_some() || has_letters(line) => {
                *all.entry(line.page).or_default() += 1;
                let bounds = union(Some(line.bounds), last.bounds).unwrap_or(line.bounds);
                if !(open.as_ref()).is_some_and(|open| open.goes_on(line, number, others)) {
                    found.extend(open.take());
                }
                let contents =
                    open.get_or_insert_with(|| Contents::starting_with(line, bounds, number));
                contents.add(line, bounds, number);
                contents.lines_of_form += usize::from(own == Some(number));
                others = 0;
            }
            Some((number, false)) if open.as_ref().is_some_and(|o| o.numbers.1 <= number) => {
                open.iter_mut()
                    .for_each(|open| open.open.push((number, line.element)));
            }
            _ => others += 1,
        }
    }
    found.extend(open);
    found.retain(Contents::is_long_enough);
    // In an index or in a table, some numbers follow each other by chance.
    let mut inside: FastMap<u32, usize> = FastMap::default();
    for (&page, entries) in found.iter().flat_map(|contents| &contents.on_pages) {
        *inside.entry(page).or_default() += entries;
    }
    found.retain(|contents| {
        let on_pages = |entries: &FastMap<u32, usize>| -> usize {
            contents.on_pages.keys().map(|page| entries[page]).sum()
        };
        4 * on_pages(&inside) >= 3 * on_pages(&all)
    });
    found
}

pub(crate) fn check_contents_tagging(texts: &Texts, collector: &mut IssueCollector) {
    for contents in &texts.contents {
        let place = Occurrence::at(Some(contents.page), Some(contents.bounds));
        let place = place.in_element(contents.elements[0]);
        let first = quoted(contents.first_text());
        let count = contents.entries;
        collector.add_issue(
            "toc-tagging/paragraphs",
            "Table of contents is not tagged as one",
            "warning",
            &["quality"],
            place.about(format!(
                "{count} lines end with a page number, the first is {first}"
            )),
        );
    }
}
