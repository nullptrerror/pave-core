// Copyright 2026 Matias Miranda Noriega (NullPtrError)
// SPDX-License-Identifier: MPL-2.0

//! Joins the strings of a page that stand next to each other on a line. Many programs paint a word
//! in several strings, down to one for each letter, and a place for each of them helps nobody.

use crate::content_model::{union, Leaf};
use crate::models::{quoted, Bounds, Occurrence};
use crate::rules::artifacted::text;

/// A wider gap, in heights of the text, is one between columns.
const WIDEST_GAP: f64 = 1.0;
/// A wider gap, in heights of the text, stands for a space. Many programs leave out the spaces.
const SPACE: f64 = 0.15;
/// Bytes of a text, more than a report quotes.
const LONGEST: usize = 500;

/// The strings that were joined last.
#[derive(Default)]
pub(super) struct TextRun {
    is_open: bool,
    bounds: Option<Bounds>,
    /// The place of the last string that has one.
    last: Option<Bounds>,
    text: String,
}

/// Whether two strings are next to each other on a line, and whether there is a space between them.
pub(super) fn neighbours(last: &Bounds, next: &Bounds) -> Option<bool> {
    let (low, high) = (
        last.height().min(next.height()),
        last.height().max(next.height()),
    );
    let shared = last.top.min(next.top) - last.bottom.max(next.bottom);
    // Text can also run to the left.
    let gap = (next.left - last.right).max(last.left - next.right);
    (shared >= 0.5 * low && gap <= WIDEST_GAP * high).then_some(gap > SPACE * high)
}

impl TextRun {
    /// At the report limit the last string or later strings might be missing.
    pub(super) fn complete_text(&self) -> Option<&str> {
        (self.text.len() < LONGEST).then_some(&self.text)
    }

    /// Adds a string. If it is not next to the ones before it, these are returned as one place.
    pub(super) fn add(&mut self, page: u32, leaf: &Leaf, string: usize) -> Option<Occurrence> {
        let next = leaf.bounds(string);
        let joined = match (&self.last, &next) {
            (Some(last), Some(next)) => neighbours(last, next),
            // Without a place it goes with what is painted before and after it.
            _ => self.is_open.then_some(false),
        };
        let before = match joined {
            None => self.take(page),
            Some(_) => None,
        };
        self.is_open = true;
        self.last = next.or(self.last);
        self.bounds = next.map_or(self.bounds, |next| union(self.bounds, next));
        if self.text.len() < LONGEST {
            let end = self.text.len();
            let left = LONGEST - end;
            self.text.extend(text(leaf, string).take(left));
            let is_blank = |c: char| c.is_whitespace();
            let (before, added) = self.text.split_at(end);
            if joined == Some(true) && !before.ends_with(is_blank) && !added.starts_with(is_blank) {
                self.text.insert(end, ' ');
            }
        }
        before
    }

    /// The strings since the last place, if there are any.
    pub(super) fn take(&mut self, page: u32) -> Option<Occurrence> {
        if !self.is_open {
            return None;
        }
        let run = std::mem::take(self);
        let place = Occurrence::at(Some(page), run.bounds);
        let text = quoted(&run.text);
        Some(match text.as_str() {
            "\"\"" => place,
            _ => place.about(text),
        })
    }
}
