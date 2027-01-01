// Copyright 2026 Matias Miranda Noriega (NullPtrError)
// SPDX-License-Identifier: MPL-2.0

//! Paragraphs whose text does not go together with their tags. `reading-order` (ISO 14289-1, 7.2;
//! WCAG 2.2, 1.3.2): the parts of a paragraph have the order in which they are on the page, and
//! columns are read one after the other.
//! `paragraph-text` (Quality): a sentence does not go on in the next paragraph, and one element
//! does not hold several paragraphs.

use crate::collector::IssueCollector;
use crate::content_model::{union, Leaf, LeafKind, PageContent};
use crate::context::ValidationContext;
use crate::fasthash::FastSet;
use crate::models::{quoted, Bounds, Occurrence};
use crate::pdf_utils::{get_dict, get_dict_entry, get_rect_resolved, inherited_field_entry};
use crate::rules::annotations::{is_type, shown_on_page};
use crate::rules::artifacted::text;
use crate::rules::contrast::{effective_font_size_pt, is_bold_font, is_drawn_bold};
use crate::rules::lists::starts_with_label;
use crate::rules::reading_order::{can_stand_anywhere, each_sequence, is_in_a_line};
use crate::script::Script;
use crate::structure_model::{ContentRef, Kid, StructureModel};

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
/// A new paragraph starts at least so much further below than a line of the same one, if the text
/// around it has the usual distance at least `LEAST_USUAL` times.
const BREAK: f64 = 1.35;
const LEAST_USUAL: usize = 2;
/// So many lines above and below are around it.
const NEAR: usize = 10;
/// Distances between lines differ by this factor at most if they are the same.
const SAME: f64 = 1.1;
/// So many lines below each other have to go on after the same gap to look like two columns. Two
/// can be those for signatures.
const LEAST_ROWS: usize = 3;
/// Each side of the gap has at least as many words. Names with their values, and chapters with
/// their pages, have fewer on one side.
const LEAST_WORDS: usize = 3;

/// A string on a page.
#[derive(Clone, Copy)]
struct Piece<'a> {
    page: usize,
    leaf: &'a Leaf,
    string: usize,
    /// The way in which its text runs
    direction: Direction,
    /// The place of its visible characters if this way is the one to the right
    bounds: Bounds,
    /// The widest gap between them
    gap: f64,
}

/// A vector with the length 1.
#[derive(Clone, Copy, PartialEq)]
struct Direction(f64, f64);

/// Inline storage for a single-string line (avoiding heap allocation on the common case while
/// keeping `Line` compact), spilling to a `Vec` when a line has 2 or more pieces.
#[derive(Clone)]
enum LineStrings<'a> {
    One((bool, &'a Leaf, usize)),
    Many(Vec<(bool, &'a Leaf, usize)>),
}

impl<'a> LineStrings<'a> {
    #[inline]
    fn one(item: (bool, &'a Leaf, usize)) -> Self {
        Self::One(item)
    }

    #[inline]
    fn push(&mut self, item: (bool, &'a Leaf, usize)) {
        match self {
            Self::One(first) => {
                let first = *first;
                *self = Self::Many(vec![first, item]);
            }
            Self::Many(v) => v.push(item),
        }
    }
}

impl<'a> std::ops::Deref for LineStrings<'a> {
    type Target = [(bool, &'a Leaf, usize)];

    #[inline]
    fn deref(&self) -> &Self::Target {
        match self {
            Self::One(item) => std::slice::from_ref(item),
            Self::Many(v) => v,
        }
    }
}

/// Strings next to each other.
#[derive(Clone)]
struct Line<'a> {
    first: Piece<'a>,
    last: Piece<'a>,
    bounds: Bounds,
    has_columns: bool,
    /// The first string after a wide gap, and where it starts
    after_gap: Option<(usize, f64)>,
    /// The first string after a second wide gap on the same line (3+ columns), and where it starts
    second_gap: Option<(usize, f64)>,
    /// Each string, and whether there is a gap in front of it. Few lines need their text.
    strings: LineStrings<'a>,
    /// The number of the gap between it and the end of a sentence, if it starts another one
    starts_after: Option<usize>,
}

struct Paragraph<'a> {
    element: usize,
    /// The first line, and the last one if there are several
    first: Line<'a>,
    last: Option<Line<'a>>,
    /// The right edge of the column in which its last line is
    right: f64,
    /// The width of the widest line
    width: f64,
    /// The largest distance between two lines, if there are several below each other
    distance: Option<f64>,
    has_several_strings: bool,
    /// Whether it has a text that is read from the right to the left
    is_from_right: bool,
    /// The first string that is read after one that it is above or in front of
    wrong: Option<(Occurrence, String)>,
    /// The height of each line of a page that is below one of the same height, and how far
    gaps: Vec<(f64, f64)>,
    /// The least of these distances
    least: f64,
    /// Those lines that may start another paragraph, without the last line
    starts: Vec<Line<'a>>,
    /// The first line of a second paragraph on each page that has one
    seconds: Vec<Line<'a>>,
    /// Run of consecutive aligned prose lines read strictly upwards (bottom to top)
    upward_run: Option<UpwardRun<'a>>,
    /// First detected run of 4+ consecutive aligned prose lines read strictly upwards
    upward_found: Option<(Occurrence, String)>,
    /// Active run of aligned standalone question lines on the current page
    question_run: Option<QuestionRun<'a>>,
    /// Second line of a 4+ stacked standalone question run on the current page
    question_second: Option<Line<'a>>,
    /// Immediately preceding sentence-ending line (without a checkbox beside it) on a checkbox page
    prev_sentence_line: Option<(usize, Bounds, bool)>,
    /// Bold or outdented checkbox-option label line following a sentence line in the same paragraph
    checkbox_second: Option<Line<'a>>,
    /// Hanging-indent paragraph state across consecutive lines on the current page
    hanging: Option<HangingState<'a>>,
    /// Outdented first line of a second hanging-indent paragraph on the current page
    hanging_second: Option<Line<'a>>,
    /// Whether this element needs bottom-to-top prose-run tracking (non-`P` top-level containers)
    track_upward: bool,
}

struct HangingState<'a> {
    page: usize,
    direction: Direction,
    height: f64,
    prev_bounds: Bounds,
    prev_ended: bool,
    /// `(indent_left, prev_right, outdented_line)` once an outdented line follows an indented
    /// sentence-ending line; confirmed when the next line returns to `indent_left`.
    candidate: Option<(f64, f64, Line<'a>)>,
}

struct UpwardRun<'a> {
    page: usize,
    direction: Direction,
    last_bounds: Bounds,
    last_height: f64,
    union_bounds: Bounds,
    count: usize,
    first_line: Line<'a>,
}

/// Consecutive aligned single-line standalone questions stacked inside one paragraph element.
struct QuestionRun<'a> {
    page: usize,
    direction: Direction,
    last_bounds: Bounds,
    last_height: f64,
    count: usize,
    second: Option<Line<'a>>,
}

impl Piece<'_> {
    fn text(&self) -> String {
        text(self.leaf, self.string).collect()
    }

    /// First non-whitespace character of this piece without iterator-chain overhead on ASCII.
    #[inline]
    fn first_non_ws_char(&self) -> Option<char> {
        let glyphs = self.leaf.strings.get(self.string)?;
        for glyph in glyphs {
            let Some(t) = &glyph.text else {
                continue;
            };
            let bytes = t.as_bytes();
            if bytes.len() == 1 && bytes[0] < 0x80 {
                if !bytes[0].is_ascii_whitespace() {
                    return Some(bytes[0] as char);
                }
            } else if bytes.is_ascii() {
                for &b in bytes {
                    if !b.is_ascii_whitespace() {
                        return Some(b as char);
                    }
                }
            } else if let Some(c) = t.as_str().chars().find(|c| !c.is_whitespace()) {
                return Some(c);
            }
        }
        None
    }

    /// Whether its first character is a small letter.
    #[inline]
    fn is_lowercase(&self) -> bool {
        self.first_non_ws_char().is_some_and(|c| {
            if c.is_ascii() {
                c.is_ascii_lowercase()
            } else {
                c.is_lowercase()
            }
        })
    }

    /// Whether a sentence can start with its first character: with a capital, or in a script that
    /// has none.
    #[inline]
    fn starts_sentence(&self) -> bool {
        self.first_non_ws_char().is_some_and(|c| {
            if c.is_ascii() {
                c.is_ascii_uppercase()
            } else {
                c.is_uppercase() || Script::of(c).is_some_and(Script::has_syllables)
            }
        })
    }

    /// Whether its first visible character could begin a bare first numbered item (`1.`, `1)`, `(1)`).
    #[inline]
    fn starts_first_item(&self) -> bool {
        matches!(self.first_non_ws_char(), Some('1' | '('))
    }

    fn height(&self) -> f64 {
        self.bounds.height()
    }

    /// Whether a gap is one between the columns of a table.
    fn is_wide(&self, gap: f64) -> bool {
        gap > WIDEST_GAP * self.height()
    }
}

impl<'a> Line<'a> {
    fn new(piece: Piece<'a>) -> Self {
        Line {
            first: piece,
            last: piece,
            bounds: piece.bounds,
            has_columns: piece.is_wide(piece.gap),
            after_gap: None,
            second_gap: None,
            strings: LineStrings::one((false, piece.leaf, piece.string)),
            starts_after: None,
        }
    }

    fn add(&mut self, piece: Piece<'a>) {
        let gap = piece.bounds.left - self.bounds.right;
        // Many programs leave out the spaces.
        let has_space = gap > 0.15 * piece.height();
        if piece.is_wide(gap) {
            if self.after_gap.is_none() {
                self.after_gap = Some((self.strings.len(), piece.bounds.left));
            } else if self.second_gap.is_none() {
                self.second_gap = Some((self.strings.len(), piece.bounds.left));
            }
        }
        self.strings.push((has_space, piece.leaf, piece.string));
        self.has_columns |= piece.is_wide(gap.max(piece.gap));
        self.bounds = union(Some(self.bounds), piece.bounds).unwrap_or(self.bounds);
        self.last = piece;
    }

    /// Its text, without white space around it.
    fn text(&self) -> String {
        Self::text_of(&self.strings)
    }

    /// Last non-whitespace character of `strings` without allocating a `String`.
    #[inline]
    fn last_non_ws_char(strings: &[(bool, &Leaf, usize)]) -> Option<char> {
        for &(_, leaf, string) in strings.iter().rev() {
            let Some(glyphs) = leaf.strings.get(string) else {
                continue;
            };
            for glyph in glyphs.iter().rev() {
                let Some(t) = &glyph.text else {
                    continue;
                };
                let bytes = t.as_bytes();
                if bytes.len() == 1 && bytes[0] < 0x80 {
                    if !bytes[0].is_ascii_whitespace() {
                        return Some(bytes[0] as char);
                    }
                } else if bytes.is_ascii() {
                    for &b in bytes.iter().rev() {
                        if !b.is_ascii_whitespace() {
                            return Some(b as char);
                        }
                    }
                } else if let Some(c) = t.as_str().chars().rev().find(|c| !c.is_whitespace()) {
                    return Some(c);
                }
            }
        }
        None
    }

    /// Zero-allocation necessary check before `ends_sentence(&self.text())`: true whenever the
    /// last non-whitespace, non-closing-quote character is sentence-ending punctuation.
    #[inline]
    fn may_end_sentence(&self) -> bool {
        let mut seen_non_ws = false;
        for &(_, leaf, string) in self.strings.iter().rev() {
            let Some(glyphs) = leaf.strings.get(string) else {
                continue;
            };
            for glyph in glyphs.iter().rev() {
                let Some(t) = &glyph.text else {
                    continue;
                };
                let bytes = t.as_bytes();
                if bytes.len() == 1 && bytes[0] < 0x80 {
                    let b = bytes[0];
                    if !seen_non_ws {
                        if b.is_ascii_whitespace() {
                            continue;
                        }
                        seen_non_ws = true;
                    }
                    if matches!(b, b'"' | b'\'' | b')' | b']') {
                        continue;
                    }
                    return matches!(b, b'.' | b'!' | b'?');
                }
                for c in t.as_str().chars().rev() {
                    if !seen_non_ws {
                        if c.is_whitespace() {
                            continue;
                        }
                        seen_non_ws = true;
                    }
                    if is_closing_quote(c) {
                        continue;
                    }
                    return matches!(c, '.' | '!' | '?' | '…' | '。' | '！' | '？');
                }
            }
        }
        false
    }

    fn text_of(strings: &[(bool, &Leaf, usize)]) -> String {
        let mut line = String::new();
        for &(has_space, leaf, string) in strings {
            let end = line.len();
            line.extend(text(leaf, string));
            let is_blank = |c: char| c.is_whitespace();
            if has_space && !line[..end].ends_with(is_blank) && !line[end..].starts_with(is_blank) {
                line.insert(end, ' ');
            }
        }
        line.trim().to_string()
    }

    /// How far it is below another line of the same column.
    fn distance_from(&self, above: &Line) -> Option<f64> {
        let (a, b) = (&above.bounds, &self.bounds);
        let is_below = self.first.page == above.first.page
            && self.first.direction.is_like(above.first.direction)
            && b.bottom < a.bottom
            && b.left < a.right
            && a.left < b.right;
        is_below.then_some(a.bottom - b.bottom)
    }
}

impl<'a> Paragraph<'a> {
    fn new(element: usize, piece: Piece<'a>, is_from_right: bool, track_upward: bool) -> Self {
        Paragraph {
            element,
            first: Line::new(piece),
            last: None,
            right: piece.bounds.right,
            width: piece.bounds.width(),
            distance: None,
            has_several_strings: false,
            is_from_right,
            wrong: None,
            gaps: Vec::new(),
            least: f64::MAX,
            starts: Vec::new(),
            seconds: Vec::new(),
            upward_run: None,
            upward_found: None,
            question_run: None,
            question_second: None,
            prev_sentence_line: None,
            checkbox_second: None,
            hanging: None,
            hanging_second: None,
            track_upward,
        }
    }

    /// Detects a sentence-ending paragraph/hint line combined in the same `P` element with a
    /// following bold or outdented label line sitting immediately beside a `/Btn` checkbox/radio
    /// widget (e.g. a field hint followed by a checkbox label in one `P`).
    fn record_checkbox_last(&mut self, model: &StructureModel, page_checkboxes: &[Vec<Bounds>]) {
        if page_checkboxes.is_empty() || model.elements[self.element].mapped != "P" {
            self.prev_sentence_line = None;
            return;
        }
        let line = self.last.as_ref().unwrap_or(&self.first);
        let page = line.first.page;
        let checkboxes = page_checkboxes.get(page).map_or(&[][..], Vec::as_slice);
        if checkboxes.is_empty() || !line.first.direction.is_along_side() || line.has_columns {
            self.prev_sentence_line = None;
            return;
        }
        let b = line.bounds;
        let h = line.first.height().max(1.0);
        let has_left_checkbox = |bounds: Bounds| {
            checkboxes.iter().any(|cb| {
                cb.right <= bounds.left + 3.0
                    && bounds.left - cb.right <= 2.2 * h
                    && cb.top >= bounds.bottom - 2.0
                    && cb.bottom <= bounds.top + 2.0
            })
        };
        let cur_has_cb = has_left_checkbox(b);
        let prev = self.prev_sentence_line.take();
        let need_match = self.checkbox_second.is_none()
            && cur_has_cb
            && prev.is_some_and(|(prev_page, prev_b, _)| {
                prev_page == page
                    && b.top <= prev_b.bottom + 2.0
                    && prev_b.bottom - b.bottom <= 3.0 * h
            })
            && line.first.starts_sentence();
        let need_prev = !cur_has_cb && line.may_end_sentence();
        if !need_match && !need_prev {
            return;
        }
        let leaf = line.first.leaf;
        let cur_bold =
            is_bold_font(model.doc, leaf) || is_drawn_bold(leaf, effective_font_size_pt(leaf));
        let txt = line.text();
        if need_match {
            if let Some((_, prev_b, prev_bold)) = prev {
                let outdented = prev_b.left - b.left >= 1.5 * h;
                let weight_jump = !prev_bold && cur_bold;
                if (outdented || weight_jump) && txt.chars().count() <= 60 && !ends_sentence(&txt) {
                    self.checkbox_second = Some(line.clone());
                }
            }
        }
        self.prev_sentence_line =
            if need_prev && ends_sentence(&txt) && words(&txt).take(3).count() == 3 {
                Some((page, b, cur_bold))
            } else {
                None
            };
    }

    /// Detects a hanging-indent paragraph break inside one paragraph element: an indented line
    /// ending a sentence, followed by an outdented sentence-starting line whose next continuation
    /// line returns to the same hanging-indent left margin (such as bibliographies or transcript
    /// appearance entries merged in one `P` without extra vertical spacing).
    fn record_hanging_last(&mut self, next_line: Option<&Line<'a>>) {
        if self.hanging_second.is_some() || self.is_from_right {
            self.hanging = None;
            return;
        }
        let line = self.last.as_ref().unwrap_or(&self.first);
        if !line.first.direction.is_along_side() || line.has_columns {
            self.hanging = None;
            return;
        }
        let h = line.first.height();
        let page = line.first.page;
        let dir = line.first.direction;
        let b = line.bounds;

        if let Some(state) = &mut self.hanging {
            if let Some((indent_left, prev_right, cand_line)) = state.candidate.take() {
                let dist = cand_line.bounds.bottom - b.bottom;
                let indent = indent_left - cand_line.bounds.left;
                let same_geom = state.page == page
                    && state.direction.is_like(dir)
                    && (h - state.height).abs() <= 1.0
                    && dist > 0.0
                    && dist <= FURTHEST[1] * h;
                let returns_to_indent = same_geom
                    && (b.left - indent_left).abs() <= 0.35 * h.max(2.0)
                    && b.left - cand_line.bounds.left >= 0.8 * h;
                if returns_to_indent && line.first.is_lowercase() {
                    let cand_mid = 0.5 * (cand_line.bounds.left + cand_line.bounds.right);
                    let cur_mid = 0.5 * (b.left + b.right);
                    let prev_mid = 0.5 * (indent_left + prev_right);
                    let is_centered = (cur_mid - cand_mid).abs() <= 0.5 * indent
                        && (prev_mid - cand_mid).abs() <= 0.5 * indent;
                    let is_right_aligned = (b.right - cand_line.bounds.right).abs()
                        <= 0.35 * h.max(2.0)
                        && (prev_right - cand_line.bounds.right).abs() <= 0.35 * h.max(2.0);
                    if !is_centered && !is_right_aligned {
                        self.hanging_second = Some(cand_line);
                        self.hanging = None;
                        return;
                    }
                }
            }
        }

        let Some(nl) = next_line else {
            self.hanging = None;
            return;
        };

        let cand_geom_ok = self.hanging.as_ref().is_some_and(|state| {
            if !state.prev_ended {
                return false;
            }
            let dist = state.prev_bounds.bottom - b.bottom;
            let indent = state.prev_bounds.left - b.left;
            state.page == page
                && state.direction.is_like(dir)
                && (h - state.height).abs() <= 1.0
                && dist > 0.0
                && dist <= FURTHEST[1] * h
                && indent >= 0.8 * h
                && indent <= 6.0 * h
                && line.first.starts_sentence()
        });
        let next_may_outdent = {
            let nh = nl.first.height();
            let indent = b.left - nl.bounds.left;
            indent >= 0.8 * nh
                && indent <= 6.0 * nh
                && nl.first.page == page
                && !nl.has_columns
                && nl.first.direction.is_along_side()
                && dir.is_like(nl.first.direction)
                && (nh - h).abs() <= 1.0
                && {
                    let dist = b.bottom - nl.bounds.bottom;
                    dist > 0.0 && dist <= FURTHEST[1] * nh
                }
                && nl.first.starts_sentence()
        };

        let mut txt: Option<String> = None;
        let (ends, ends_sent) = if (cand_geom_ok || next_may_outdent) && line.may_end_sentence() {
            let t = txt.get_or_insert_with(|| line.text());
            let es = ends_sentence(t);
            (es && words(t).take(2).count() == 2, es)
        } else {
            (false, false)
        };
        let next_candidate = if cand_geom_ok && !ends && !ends_sent {
            self.hanging.as_ref().and_then(|state| {
                let t = txt.get_or_insert_with(|| line.text());
                let ok = !starts_with_label(t) && words(t).take(3).count() == 3;
                ok.then(|| {
                    (
                        state.prev_bounds.left,
                        state.prev_bounds.right,
                        line.clone(),
                    )
                })
            })
        } else {
            None
        };
        self.hanging = Some(HangingState {
            page,
            direction: dir,
            height: h,
            prev_bounds: b,
            prev_ended: ends,
            candidate: next_candidate,
        });
    }

    /// Tracks consecutive left-aligned single-line questions stacked inside one paragraph element
    /// (such as form questionnaires where each row ends with `?` before response options),
    /// inspecting the current last line without cloning it unless a run reaches its second line.
    fn record_question_last(&mut self) {
        if self.question_second.is_some() {
            self.question_run = None;
            return;
        }
        let line = self.last.as_ref().unwrap_or(&self.first);
        if !line.first.direction.is_along_side() || !line.first.starts_sentence() {
            self.question_run = None;
            return;
        }
        let slice = match line.after_gap {
            Some((at, _)) => &line.strings[..at],
            None => &line.strings[..],
        };
        if !matches!(Line::last_non_ws_char(slice), Some('?' | '\u{FF1F}')) {
            self.question_run = None;
            return;
        }
        let left = Line::text_of(slice);
        let is_question = left.ends_with(['?', '\u{FF1F}'])
            && words(&left).take(4).count() == 4
            && !starts_with_label(&left);
        if !is_question {
            self.question_run = None;
            return;
        }
        let h = line.first.height();
        let page = line.first.page;
        let dir = line.first.direction;
        let b = line.bounds;
        let continues = self.question_run.as_ref().is_some_and(|run| {
            let dist = run.last_bounds.bottom - b.bottom;
            run.page == page
                && run.direction.is_like(dir)
                && (h - run.last_height).abs() <= 1.0
                && (b.left - run.last_bounds.left).abs() <= 0.5 * h.max(2.0)
                && dist > 0.0
                && dist <= FURTHEST[1] * h
        });
        if continues {
            let need_second = self.question_run.as_ref().is_some_and(|r| r.count == 1);
            let second_clone = need_second.then(|| line.clone());
            if let Some(run) = &mut self.question_run {
                run.last_bounds = b;
                run.last_height = h;
                run.count += 1;
                if let Some(sec) = second_clone {
                    run.second = Some(sec);
                } else if run.count >= 4 {
                    self.question_second = run.second.clone();
                }
            }
        } else {
            self.question_run = Some(QuestionRun {
                page,
                direction: dir,
                last_bounds: b,
                last_height: h,
                count: 1,
                second: None,
            });
        }
    }

    /// Updates the upward-reading aligned prose run with the current last line (non-`P` only).
    fn record_upward_last(&mut self, pages: &[PageContent]) {
        if !self.track_upward {
            return;
        }
        let line = self.last.as_ref().unwrap_or(&self.first);
        if !line.first.direction.is_along_side() || line.has_columns {
            self.upward_run = None;
            return;
        }
        // Fast zero-allocation lower bound: skip short lines without materializing `line.text()`.
        let mut approx_chars = 0usize;
        for &(_, leaf, s) in line.strings.iter() {
            for part in text(leaf, s) {
                approx_chars += part.len();
                if approx_chars >= 20 {
                    break;
                }
            }
            if approx_chars >= 20 {
                break;
            }
        }
        if approx_chars < 20 {
            self.upward_run = None;
            return;
        }
        let h = line.first.height();
        let page = line.first.page;
        let dir = line.first.direction;
        let b = line.bounds;
        let continues = self.upward_run.as_ref().is_some_and(|run| {
            let step = b.bottom - run.last_bounds.top;
            run.page == page
                && run.direction.is_like(dir)
                && (h - run.last_height).abs() <= 1.0
                && (b.left - run.last_bounds.left).abs() <= h.max(2.0)
                && step > 0.0
                && step <= 4.0 * h
        });
        let raw_bounds = line
            .strings
            .iter()
            .filter_map(|&(_, leaf, s)| leaf.bounds(s).map(Bounds::in_order))
            .fold(None, union);
        let Some(raw_bounds) = raw_bounds else {
            self.upward_run = None;
            return;
        };
        if continues {
            let txt = line.text();
            if txt.chars().count() < 20 || words(&txt).take(3).count() < 3 {
                self.upward_run = None;
                return;
            }
            // Validate first_line text lazily when the run first advances from 1 -> 2.
            let first_ok = if self.upward_run.as_ref().is_some_and(|r| r.count == 1) {
                let first_txt = self.upward_run.as_ref().unwrap().first_line.text();
                first_txt.chars().count() >= 20 && words(&first_txt).take(3).count() >= 3
            } else {
                true
            };
            if !first_ok {
                self.upward_run = Some(UpwardRun {
                    page,
                    direction: dir,
                    last_bounds: b,
                    last_height: h,
                    union_bounds: raw_bounds,
                    count: 1,
                    first_line: line.clone(),
                });
                return;
            }
            if let Some(run) = &mut self.upward_run {
                run.last_bounds = b;
                run.last_height = h;
                run.union_bounds = union(Some(run.union_bounds), raw_bounds).unwrap_or(raw_bounds);
                run.count += 1;
                if run.count >= 4 {
                    let first_text = run.first_line.text();
                    let place =
                        Occurrence::at(Some(pages[page].page_number), Some(run.union_bounds))
                            .in_element(self.element);
                    let context = format!(
                        "{} consecutive lines are read from the bottom to the top, from {} up to {}",
                        run.count,
                        quoted(&first_text),
                        quoted(&txt)
                    );
                    self.upward_found = Some((place, context));
                }
            }
        } else {
            self.upward_run = Some(UpwardRun {
                page,
                direction: dir,
                last_bounds: b,
                last_height: h,
                union_bounds: raw_bounds,
                count: 1,
                first_line: line.clone(),
            });
        }
    }

    /// Ends the last line, and starts `next`.
    fn start_line(
        &mut self,
        mut next: Line<'a>,
        distance: Option<f64>,
        model: &StructureModel,
        page_checkboxes: &[Vec<Bounds>],
    ) {
        if self.last().first.page != next.first.page {
            self.end_page(model, page_checkboxes);
        } else {
            self.record_question_last();
            self.record_checkbox_last(model, page_checkboxes);
            self.record_hanging_last(Some(&next));
        }
        let line = self.last();
        let height = next.first.height();
        let is_as_high = (line.first.height() - height).abs() <= 1.0;
        if let Some(distance) = distance.filter(|_| is_as_high) {
            if distance > BREAK * self.least || self.gaps.is_empty() {
                let is_start = !line.has_columns
                    && (next.first.starts_sentence() || next.first.starts_first_item())
                    && line.may_end_sentence()
                    && ends_sentence(&line.text());
                next.starts_after = is_start.then_some(self.gaps.len());
            }
            self.gaps.push((height, distance));
            self.least = self.least.min(distance);
        }
        let line = self.last.replace(next);
        self.starts
            .extend(line.filter(|line| line.starts_after.is_some()));
    }

    /// Looks for the first line of a second paragraph on the page that ends here. It is further
    /// below than the lines near to it are from each other.
    fn end_page(&mut self, model: &StructureModel, page_checkboxes: &[Vec<Bounds>]) {
        self.record_question_last();
        self.record_checkbox_last(model, page_checkboxes);
        if self.hanging.as_ref().is_some_and(|s| s.candidate.is_some()) {
            self.record_hanging_last(None);
        }
        let is_second = |line: &&Line| {
            let Some(at) = line.starts_after.filter(|_| !line.has_columns) else {
                return false;
            };
            let (height, distance) = self.gaps[at];
            let near = at.saturating_sub(NEAR)..self.gaps.len().min(at + NEAR + 1);
            let near = self.gaps[near].iter();
            let near = near.filter(|(other, _)| (other - height).abs() <= 1.0);
            let near = near.map(|&(_, distance)| distance);
            if line.first.starts_sentence() {
                near.clone().any(|usual| {
                    let same = near
                        .clone()
                        .filter(|gap| (usual..=SAME * usual).contains(gap));
                    distance >= BREAK * usual && same.count() >= LEAST_USUAL
                })
            } else {
                let t = line.text();
                let is_bare_first = matches!(t.as_str(), "1." | "1)" | "(1)");
                is_bare_first
                    && distance >= 1.8 * height
                    && near
                        .clone()
                        .any(|usual| usual <= 1.5 * height && distance >= 1.5 * usual)
            }
        };
        let starts = self.starts.iter().filter(is_second);
        // The one that is furthest below, or the first of them.
        let distance = |line: &&Line| line.starts_after.map(|at| self.gaps[at].1);
        let furthest = starts.reduce(|a, b| if distance(&b) > distance(&a) { b } else { a });
        let second = furthest.or(self.last.as_ref().filter(is_second));
        let question_second = self.question_second.take();
        let checkbox_second = self.checkbox_second.take();
        let hanging_second = self.hanging_second.take();
        self.seconds.extend(
            second
                .cloned()
                .or(question_second)
                .or(checkbox_second)
                .or(hanging_second),
        );
        if let Some(last) = &mut self.last {
            last.starts_after = None;
        }
        self.gaps.clear();
        self.starts.clear();
        self.least = f64::MAX;
        self.question_run = None;
        self.prev_sentence_line = None;
        self.hanging = None;
    }

    fn last(&self) -> &Line<'a> {
        self.last.as_ref().unwrap_or(&self.first)
    }

    #[allow(clippy::too_many_arguments)]
    fn add(
        &mut self,
        piece: Piece<'a>,
        is_from_right: bool,
        page: u32,
        pages: &[PageContent],
        model: &StructureModel,
        page_checkboxes: &[Vec<Bounds>],
        rows: Option<&mut Rows>,
    ) {
        self.has_several_strings = true;
        self.is_from_right |= is_from_right;
        let line = self.last.as_mut().unwrap_or(&mut self.first);
        let (before, now) = (line.last.bounds, piece.bounds);
        let is_near =
            line.first.page == piece.page && line.first.direction.is_like(piece.direction);
        let height = before.height().min(now.height());
        let is_beside =
            is_near && 2.0 * (before.top.min(now.top) - before.bottom.max(now.bottom)) >= height;
        let shared = line.bounds.right.min(now.right) - line.bounds.left.max(now.left);
        let is_above = is_near
            && now.bottom >= before.top - 0.25 * height
            && 2.0 * shared >= line.bounds.width().min(now.width());
        let is_in_front = is_beside && now.right <= before.left;
        if (is_above || is_in_front) && self.wrong.is_none() {
            let [text, before] = [&piece, &line.last].map(Piece::text);
            if has_word(&text) && has_word(&before) {
                let place = piece.leaf.bounds(piece.string).map(Bounds::in_order);
                let place = Occurrence::at(Some(page), place).in_element(self.element);
                let context = format!("{} is read after {}", quoted(&text), quoted(&before));
                self.wrong = Some((place, context));
            }
        }
        if is_beside && !is_in_front {
            line.add(piece);
            self.right = self.right.max(line.bounds.right);
        } else {
            self.record_upward_last(pages);
            if let Some(rows) = rows {
                rows.see(self.last(), self.element);
            }
            let edge = if is_near && shared > 0.0 {
                self.right
            } else {
                f64::MIN
            };
            self.right = edge.max(now.right);
            let line = Line::new(piece);
            let distance = line.distance_from(self.last());
            self.distance = match (self.distance, distance) {
                (Some(a), Some(b)) => Some(a.max(b)),
                (a, b) => a.or(b),
            };
            self.start_line(line, distance, model, page_checkboxes);
        }
        self.width = self.width.max(self.last().bounds.width());
    }

    /// Whether the text of `next` is the rest of a sentence of this paragraph. `is_parted` says
    /// whether a figure or the like is between them.
    fn goes_on_in(&self, next: &Paragraph, is_parted: bool) -> bool {
        let (line, below) = (self.last(), &next.first);
        let (end, start) = (&line.last, &below.first);
        // It may go on in another column or on another page.
        let [lines, heights] = FURTHEST;
        let usual = self.distance.or(next.distance);
        let furthest = usual.map_or(heights * end.height(), |usual| lines * usual);
        let is_far = !is_parted && below.distance_from(line).is_some_and(|d| d > furthest);
        if is_far
            || self.is_from_right
            || next.is_from_right
            || line.has_columns
            || below.has_columns
            || end.leaf.font_object != start.leaf.font_object
            || (end.height() - start.height()).abs() > 1.0
            || !start.is_lowercase()
        {
            return false;
        }

        let below_text = below.text();
        let word = below_text.split_whitespace().next().unwrap_or_default();
        let is_symbol = |c: char| matches!(c, '\u{1d400}'..='\u{1d7ff}');
        let is_word = word.starts_with(char::is_lowercase)
            && word.chars().all(|c| {
                c.is_alphabetic() && !is_symbol(c) || matches!(c, '-' | '\'' | '’' | ',' | '.')
            });
        // Such as the "or" between two boxes
        let is_label =
            next.last.is_none() && word == below_text && word.ends_with(char::is_alphanumeric);
        if !is_word || is_label || !has_word(&below_text) || starts_with_label(&below_text) {
            return false;
        }

        // A line ends where its next word has no place.
        let letter = below.bounds.width() / below_text.chars().count() as f64;
        let needed = letter * (word.chars().count() + 1) as f64;
        let right = self.right.max(line.bounds.left + next.width);
        if line.bounds.right + needed <= right {
            return false;
        }

        let text = line.text();
        let ends_within = |c: char| {
            c.is_alphanumeric() || matches!(c, ',' | '-' | '\u{ad}' | '\u{2010}'..='\u{2015}')
        };
        let least = if self.last.is_some() {
            LEAST_OF_LAST
        } else if text.ends_with(',')
            && words(&text).take(4).count() == 4
            && words(&below_text).take(4).count() == 4
            && ends_sentence(&below_text)
        {
            20
        } else {
            LEAST
        };
        // Two entries of an index, each with the number of its page
        let is_index = [&text, &below_text]
            .iter()
            .all(|text| text.ends_with(|c: char| c.is_ascii_digit()));
        text.ends_with(ends_within) && !is_index && text.chars().count() >= least
    }
}

/// Lines that are read one after the other, are below each other, and go on after the same gap.
#[derive(Default)]
struct Rows {
    open: Option<Row>,
    open_three: Option<RowThree>,
    found: Vec<Row>,
    found_three: Vec<Row>,
}

struct RowThree {
    row: Row,
    /// Where the third column starts.
    second_start: f64,
}

struct Row {
    /// The first of the lines, and what is read across its gap
    element: usize,
    place: Option<Bounds>,
    sides: [String; 2],
    page: usize,
    direction: Direction,
    /// Where the first line starts and the last line ends
    top: f64,
    bottom: f64,
    /// Where the text after the gap starts
    start: f64,
    count: usize,
}

impl Rows {
    fn see(&mut self, line: &Line, element: usize) {
        self.see_two(line, element);
        self.see_three(line, element);
    }

    fn see_two(&mut self, line: &Line, element: usize) {
        let height = line.first.height();
        let is_below = |row: &Row| {
            let distance = row.bottom - line.bounds.bottom;
            row.page == line.first.page
                && row.direction.is_like(line.first.direction)
                && distance > 0.0
                && distance <= FURTHEST[1] * height
        };
        let mut open = self.open.take();
        if !open.as_ref().is_some_and(is_below) {
            self.finish(open.take());
        }
        let is_at = |row: &Row, x: f64| (row.start - x).abs() <= 0.5 * height;
        let Some((at, start)) = line.after_gap else {
            // One of the columns can have an empty line, or end first.
            let is_in_column =
                |row: &Row| line.bounds.right < row.start || is_at(row, line.bounds.left);
            match open {
                Some(mut row) if is_in_column(&row) => {
                    row.bottom = line.bounds.bottom;
                    self.open = Some(row);
                }
                open => self.finish(open),
            }
            return;
        };
        let (before, after) = line.strings.split_at(at);
        let sides = [before, after].map(Line::text_of);
        // A short label ending in a blank to fill in belongs to the question on the left.
        let answer = sides[1].ends_with("______") && words(&sides[1]).nth(5).is_none();
        let is_text = !answer && sides.iter().all(|side| words(side).count() >= LEAST_WORDS);
        match open {
            Some(mut row) if is_at(&row, start) => {
                row.bottom = line.bounds.bottom;
                row.count += usize::from(is_text);
                self.open = Some(row);
            }
            open => {
                self.finish(open);
                if is_text {
                    let places = line.strings.iter();
                    let places = places.filter_map(|&(_, leaf, string)| leaf.bounds(string));
                    self.open = Some(Row {
                        element,
                        place: places.map(Bounds::in_order).fold(None, union),
                        sides,
                        page: line.first.page,
                        direction: line.first.direction,
                        top: line.bounds.top,
                        bottom: line.bounds.bottom,
                        start,
                        count: 1,
                    });
                }
            }
        }
    }

    /// Detects 3+ aligned non-numeric text columns read horizontally across the page (such as
    /// side-by-side contact cards or 3-column text blocks where each column holds 2-word phrases).
    fn see_three(&mut self, line: &Line, element: usize) {
        let height = line.first.height();
        let is_below = |r: &RowThree| {
            let distance = r.row.bottom - line.bounds.bottom;
            r.row.page == line.first.page
                && r.row.direction.is_like(line.first.direction)
                && distance > 0.0
                && distance <= FURTHEST[1] * height
        };
        let mut open = self.open_three.take();
        if !open.as_ref().is_some_and(is_below) {
            self.finish_three(open.take());
        }
        let (Some((at1, start1)), Some((at2, start2))) = (line.after_gap, line.second_gap) else {
            self.finish_three(open);
            return;
        };
        let cols = [
            Line::text_of(&line.strings[..at1]),
            Line::text_of(&line.strings[at1..at2]),
            Line::text_of(&line.strings[at2..]),
        ];
        let is_column_cell = |text: &str| {
            if text.contains("___") || text.ends_with(':') {
                return false;
            }
            let has_email = text.contains('@') && text.contains('.');
            let tokens = text
                .split_whitespace()
                .filter(|t| t.chars().filter(|c| c.is_alphanumeric()).nth(1).is_some())
                .count();
            has_word(text) && (tokens >= 2 || has_email)
        };
        let is_text = cols.iter().all(|c| is_column_cell(c));
        let aligned = |r: &RowThree| {
            (r.row.start - start1).abs() <= 0.75 * height
                && (r.second_start - start2).abs() <= 0.75 * height
        };
        match open {
            Some(mut r) if aligned(&r) => {
                r.row.bottom = line.bounds.bottom;
                r.row.count += usize::from(is_text);
                self.open_three = Some(r);
            }
            open => {
                self.finish_three(open);
                if is_text {
                    let places = line.strings.iter();
                    let places = places.filter_map(|&(_, leaf, string)| leaf.bounds(string));
                    self.open_three = Some(RowThree {
                        row: Row {
                            element,
                            place: places.map(Bounds::in_order).fold(None, union),
                            sides: [cols[0].clone(), cols[1].clone()],
                            page: line.first.page,
                            direction: line.first.direction,
                            top: line.bounds.top,
                            bottom: line.bounds.bottom,
                            start: start1,
                            count: 1,
                        },
                        second_start: start2,
                    });
                }
            }
        }
    }

    fn finish(&mut self, open: Option<Row>) {
        self.found
            .extend(open.filter(|row| row.count >= LEAST_ROWS));
    }

    fn finish_three(&mut self, open: Option<RowThree>) {
        self.found_three
            .extend(open.map(|r| r.row).filter(|row| row.count >= LEAST_ROWS));
    }
}

impl Direction {
    /// The direction of a string with several characters.
    #[inline]
    fn of(leaf: &Leaf, string: usize) -> Option<Self> {
        let [first, .., last] = leaf.glyph_rects.get(string)? else {
            return None;
        };
        let x = (last.left - first.left) + (last.right - first.right);
        let y = (last.bottom - first.bottom) + (last.top - first.top);
        if y == 0.0 {
            return (x.is_finite() && x.abs() >= 0.01).then(|| Direction(x.signum(), 0.0));
        }
        if x == 0.0 {
            return (y.is_finite() && y.abs() >= 0.01).then(|| Direction(0.0, y.signum()));
        }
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

    /// Whether the text runs along a side of the page.
    fn is_along_side(self) -> bool {
        self.0 == 0.0 || self.1 == 0.0
    }

    fn is_like(self, other: Self) -> bool {
        self.0 * other.0 + self.1 * other.1 > 0.99
    }

    /// A box on the page, turned so that a text that runs this way runs to the right. Text of
    /// `size` points is in it.
    #[inline]
    fn turn(self, b: &Bounds, size: f64) -> Bounds {
        if self.0 == 1.0 && self.1 == 0.0 {
            return b.in_order();
        }
        let Direction(x, y) = self;
        let turned = |a: f64, b: f64| (a * x + b * y, b * x - a * y);
        if self.is_along_side() {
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

/// The place of the visible characters of a string, turned so that the text runs to the right,
/// the widest gap between them, and whether the string contains any RTL characters.
fn ink_and_rtl(leaf: &Leaf, string: usize, direction: Direction) -> Option<(Bounds, f64, bool)> {
    let cells = leaf.glyph_rects.get(string)?;
    let glyphs = leaf.strings.get(string)?;
    let len = cells.len().min(glyphs.len());
    let mut first = None;
    let mut last = 0usize;
    let mut last_right = 0.0_f64;
    let mut gap = 0.0_f64;
    let mut rtl = false;
    if direction.0 == 1.0 && direction.1 == 0.0 {
        for (idx, glyph) in glyphs.iter().enumerate().take(len) {
            let Some(t) = &glyph.text else {
                continue;
            };
            let bytes = t.as_bytes();
            let Some(&b) = bytes.first() else {
                continue;
            };
            if bytes.len() == 1 && b < 0x80 {
                if !b.is_ascii_graphic() && glyph.is_blank() {
                    continue;
                }
            } else {
                if !rtl && (b >= 0x80 || !bytes.is_ascii()) {
                    rtl = is_from_right(t.as_str());
                }
                if !b.is_ascii_graphic() && glyph.is_blank() {
                    continue;
                }
            }
            let c = cells[idx];
            let (c_left, c_right) = if c.left <= c.right {
                (c.left, c.right)
            } else {
                (c.right, c.left)
            };
            if first.is_none() {
                first = Some(idx);
            } else if idx > last + 1 {
                gap = gap.max(c_left - last_right);
            }
            last = idx;
            last_right = c_right;
        }
        let first = first?;
        if !rtl && glyphs.len() > len {
            rtl = glyphs[len..]
                .iter()
                .filter_map(|g| g.text.as_deref())
                .any(is_from_right);
        }
        let first_b = cells[first].in_order();
        let bounds = if last == first {
            first_b
        } else {
            union(Some(first_b), cells[last].in_order())?
        };
        return bounds.is_finite().then_some((bounds, gap, rtl));
    }
    // It takes time to find the size, and only slanted texts need it.
    let size = if direction.is_along_side() {
        0.0
    } else {
        effective_font_size_pt(leaf)
    };
    let place = |cell: usize| direction.turn(&cells[cell], size);
    for (idx, glyph) in glyphs.iter().enumerate().take(len) {
        let Some(t) = &glyph.text else {
            continue;
        };
        let bytes = t.as_bytes();
        let Some(&b) = bytes.first() else {
            continue;
        };
        if !(bytes.len() == 1 && b < 0x80) && !rtl && (b >= 0x80 || !bytes.is_ascii()) {
            rtl = is_from_right(t.as_str());
        }
        if !b.is_ascii_graphic() && glyph.is_blank() {
            continue;
        }
        if first.is_none() {
            first = Some(idx);
        } else if idx > last + 1 {
            gap = gap.max(place(idx).left - place(last).right);
        }
        last = idx;
    }
    let first = first?;
    if !rtl && glyphs.len() > len {
        rtl = glyphs[len..]
            .iter()
            .filter_map(|g| g.text.as_deref())
            .any(is_from_right);
    }
    let first_b = place(first);
    let bounds = if last == first {
        first_b
    } else {
        union(Some(first_b), place(last))?
    };
    bounds.is_finite().then_some((bounds, gap, rtl))
}

fn is_closing_quote(c: char) -> bool {
    matches!(
        c,
        '"' | '\'' | ')' | ']' | '”' | '’' | '»' | '“' | '」' | '』' | '）'
    )
}

/// Whether the last sentence of a text is complete.
fn ends_sentence(text: &str) -> bool {
    let text = text.trim_end_matches(is_closing_quote);
    text.ends_with(['.', '!', '?', '…', '。', '！', '？']) && has_word(text)
}

/// The words of a text that are more than single letters.
fn words(text: &str) -> impl Iterator<Item = &str> {
    let words = text.split_whitespace();
    words.filter(|word| word.chars().filter(|c| c.is_alphabetic()).nth(1).is_some())
}

/// Require several words and a sentence ending before treating a line in
/// the margin as possible prose. Short labels and dates are common there.
pub(super) fn looks_like_prose(text: &str) -> bool {
    const MIN_WORDS: usize = 5;
    words(text).take(MIN_WORDS).count() == MIN_WORDS && ends_sentence(text.trim_end())
}

fn has_word(text: &str) -> bool {
    words(text).next().is_some()
}

pub(super) fn is_from_right(text: &str) -> bool {
    let is_from_right =
        |c| matches!(c, '\u{590}'..='\u{8ff}' | '\u{fb1d}'..='\u{fdff}' | '\u{fe70}'..='\u{fefc}');
    // Such a character has more than one byte and is non-ASCII.
    !text.is_ascii() && text.chars().any(is_from_right)
}

/// Feeds one marked-content sequence into the running paragraph state, finishing and reporting
/// closed paragraphs via `finish`.
#[allow(clippy::too_many_arguments)]
fn feed_sequence<'a>(
    model: &StructureModel,
    pages: &'a [PageContent],
    page_checkboxes: &[Vec<Bounds>],
    number: usize,
    leaves: &[usize],
    element: usize,
    open: &mut Option<Paragraph<'a>>,
    last: &mut Option<Paragraph<'a>>,
    mut rows: Option<&mut Rows>,
    mut finish: impl FnMut(&mut Option<Paragraph<'a>>, Paragraph<'a>, Option<&mut Rows>),
) {
    let page = &pages[number];
    if !holds_text(&model.elements[element].mapped) {
        if let Some(paragraph) = open.take() {
            finish(last, paragraph, rows);
        }
        *last = None;
        return;
    }
    // What is painted again with the same identifier has a finding of its own.
    let sequence = |leaf: &Leaf| leaf.mcid_mark().and_then(|mark| mark.seq);
    let first = leaves.first().map(|&leaf| sequence(&page.leaves[leaf]));
    let leaves = leaves.iter().map(|&leaf| &page.leaves[leaf]);
    let leaves = leaves.take_while(|leaf| Some(sequence(leaf)) == first);
    let texts = leaves.filter(|leaf| leaf.kind == LeafKind::Text && !leaf.artifact);
    for (leaf, i) in texts.flat_map(|leaf| (0..leaf.string_count()).map(move |i| (leaf, i))) {
        let previous = open.as_ref().map(|paragraph| paragraph.last().last);
        let usual = || match previous {
            Some(previous) if previous.page == number => previous.direction,
            _ => Direction::of_page(page.rotation),
        };
        let direction = Direction::of(leaf, i).unwrap_or_else(usual);
        let Some((bounds, gap, is_from_right)) = ink_and_rtl(leaf, i, direction) else {
            continue;
        };
        let piece = Piece {
            page: number,
            leaf,
            string: i,
            direction,
            bounds,
            gap,
        };
        match open {
            Some(paragraph) if paragraph.element == element => {
                paragraph.add(
                    piece,
                    is_from_right,
                    page.page_number,
                    pages,
                    model,
                    page_checkboxes,
                    rows.as_deref_mut(),
                );
            }
            _ => {
                if let Some(paragraph) = open.take() {
                    finish(last, paragraph, rows.as_deref_mut());
                }
                let track_upward = rows.is_some() && model.elements[element].mapped != "P";
                *open = Some(Paragraph::new(element, piece, is_from_right, track_upward));
            }
        }
    }
}

/// Collects small non-push-button `/Btn` checkbox/radio widget boxes per page (in `pages` index
/// order) on upright pages, returning empty vectors on pages without checkbox widgets.
fn collect_page_checkboxes(ctx: &ValidationContext, pages: &[PageContent]) -> Vec<Vec<Bounds>> {
    const PUSH_BUTTON: i64 = 1 << 16;
    let doc = ctx.doc;
    let result: Vec<Vec<Bounds>> = pages
        .iter()
        .map(|page| {
            if page.rotation % 360 != 0 {
                return Vec::new();
            }
            let Some(&page_id) = ctx.pages.get(&page.page_number) else {
                return Vec::new();
            };
            let Some(page_dict) = doc.get_object(page_id).ok().and_then(|o| get_dict(doc, o))
            else {
                return Vec::new();
            };
            let mut boxes = Vec::new();
            for item in ctx.page_annotations(page_dict) {
                let Some(annot) = get_dict(doc, item) else {
                    continue;
                };
                if !is_type(doc, annot, b"Widget") || !shown_on_page(ctx, annot, page_id) {
                    continue;
                }
                let ft = inherited_field_entry(doc, annot, b"FT").and_then(|o| o.as_name().ok());
                if ft != Some(b"Btn") {
                    continue;
                }
                let ff = inherited_field_entry(doc, annot, b"Ff")
                    .and_then(|o| o.as_i64().ok())
                    .unwrap_or(0);
                if (ff & PUSH_BUTTON) != 0 {
                    continue;
                }
                let Some(r) =
                    get_dict_entry(doc, annot, b"Rect").and_then(|o| get_rect_resolved(doc, o))
                else {
                    continue;
                };
                let b = Bounds::new(r[0], r[1], r[2], r[3]).in_order();
                if (4.0..=28.0).contains(&b.width()) && (4.0..=28.0).contains(&b.height()) {
                    boxes.push(b);
                }
            }
            boxes
        })
        .collect();
    if result.iter().all(Vec::is_empty) {
        Vec::new()
    } else {
        result
    }
}

pub fn check_paragraphs<'a>(
    ctx: &ValidationContext,
    model: &StructureModel,
    pages: &'a [PageContent],
    part: u32,
    collector: &mut IssueCollector,
) {
    let page_checkboxes = collect_page_checkboxes(ctx, pages);
    let mut last: Option<Paragraph> = None;
    let mut open: Option<Paragraph> = None;
    let mut rows = Rows::default();
    let mut finish = |last: &mut Option<Paragraph<'a>>,
                      mut paragraph: Paragraph<'a>,
                      rows: Option<&mut Rows>| {
        paragraph.end_page(model, &page_checkboxes);
        paragraph.record_upward_last(pages);
        if let Some(rows) = rows {
            rows.see(paragraph.last(), paragraph.element);
        }
        report(model, pages, part, last.as_ref(), &paragraph, collector);
        *last = Some(paragraph);
    };
    each_sequence(model, pages, |number, leaves, element| {
        feed_sequence(
            model,
            pages,
            &page_checkboxes,
            number,
            leaves,
            element,
            &mut open,
            &mut last,
            Some(&mut rows),
            &mut finish,
        );
    });
    if let Some(paragraph) = open.take() {
        finish(&mut last, paragraph, Some(&mut rows));
    }
    let end = rows.open.take();
    rows.finish(end);
    let end_three = rows.open_three.take();
    rows.finish_three(end_three);
    let overlaps_two = |three: &Row| {
        rows.found
            .iter()
            .any(|two| two.page == three.page && two.bottom <= three.top && three.bottom <= two.top)
    };
    let extra_three: Vec<Row> = rows
        .found_three
        .into_iter()
        .filter(|row| !overlaps_two(row))
        .collect();
    for row in rows.found.into_iter().chain(extra_three) {
        let [before, after] = row.sides.each_ref().map(|side| quoted(side));
        let context = format!(
            "{} lines go on after a gap, the first from {before} to {after}",
            row.count
        );
        let place = Occurrence::at(Some(pages[row.page].page_number), row.place);
        collector.add_issue(
            "reading-order/across-columns",
            "Lines go on after a gap like the one between two columns or in a table; a person has to check the reading order",
            "warning",
            standards(part),
            place.in_element(row.element).about(context),
        );
    }
    check_table_cell_paragraphs(model, pages, collector);
}

/// Precomputes for each structure element whether it lies inside a `Table` and not inside another
/// skipped floating container (`Figure`, `Note`, `Form`, `Artifact`, etc.), so it was skipped by
/// `each_sequence`. Elements in `StructureModel` are in pre-order (every parent precedes its
/// children), so one O(N) pass classifies the entire tree.
fn table_only_mask(model: &StructureModel) -> Vec<bool> {
    let n = model.elements.len();
    // 0 = not in table, 1 = inside Table (no floating ancestor), 2 = blocked by floating ancestor.
    let mut state = vec![0u8; n];
    let mut result = vec![false; n];
    for (i, el) in model.elements.iter().enumerate() {
        let inherited = el.parent.map_or(0u8, |p| state[p]);
        result[i] = inherited == 1;
        state[i] = if inherited == 2 {
            2
        } else if el.mapped == "Table" {
            1
        } else if can_stand_anywhere(el) {
            2
        } else {
            inherited
        };
    }
    result
}

/// Checks `paragraph-text/split` and `paragraph-text/several` inside each table data cell (`TD`),
/// isolated per cell so adjacent rows and `TH` headers never merge or trigger column warnings.
fn check_table_cell_paragraphs<'a>(
    model: &StructureModel,
    pages: &'a [PageContent],
    collector: &mut IssueCollector,
) {
    if !model.elements.iter().any(|e| e.mapped == "TD") {
        return;
    }
    let in_table_only = table_only_mask(model);
    let mut seen_sequences: FastSet<*const usize> = Default::default();
    let mut seen_nodes: FastSet<usize> = Default::default();
    let mut stack: Vec<(usize, usize, usize)> = Vec::new();

    // Checks whether a leaf-only element (`children.is_empty()`) has at most 1 non-artifact text
    // string across its unseen MCIDs. A cell containing a single paragraph with <= 1 text string
    // can never trigger `paragraph-text/several` (needs >= 2 lines) or `paragraph-text/split`
    // (needs >= 2 paragraphs).
    let single_block_has_at_most_one_string = |elem_idx: usize,
                                               seen_sequences: &mut FastSet<*const usize>|
     -> bool {
        let el = &model.elements[elem_idx];
        if !holds_text(&el.mapped) {
            // Still mark sequences seen to keep shared-sequence deduplication identical.
            for kid in &el.kids {
                let Kid::Content(ci) = *kid else { continue };
                let ContentRef::Mcid {
                    page: Some(page_num),
                    stream,
                    mcid,
                    ..
                } = &el.content[ci]
                else {
                    continue;
                };
                if let Some(number) = crate::rules::text::page_index_by_number(pages, *page_num) {
                    if let Some(leaves) = pages[number].sequence_leaves(*stream, *mcid) {
                        seen_sequences.insert(leaves.as_ptr());
                    }
                }
            }
            return true;
        }
        if el.kids.len() == 1 {
            if let Kid::Content(ci) = el.kids[0] {
                if let ContentRef::Mcid {
                    page: Some(page_num),
                    stream,
                    mcid,
                    ..
                } = &el.content[ci]
                {
                    let Some(number) = crate::rules::text::page_index_by_number(pages, *page_num)
                    else {
                        return true;
                    };
                    let page = &pages[number];
                    let Some(leaves) = page.sequence_leaves(*stream, *mcid) else {
                        return true;
                    };
                    let mut strings = 0usize;
                    let first_seq = leaves
                        .first()
                        .map(|&l| page.leaves[l].mcid_mark().and_then(|m| m.seq));
                    for &l in leaves {
                        let leaf = &page.leaves[l];
                        if Some(leaf.mcid_mark().and_then(|m| m.seq)) != first_seq {
                            break;
                        }
                        if leaf.kind == LeafKind::Text && !leaf.artifact {
                            strings += leaf.string_count();
                            if strings >= 2 {
                                return false;
                            }
                        }
                    }
                    seen_sequences.insert(leaves.as_ptr());
                    return true;
                }
                return true;
            }
        }
        false
    };

    for (cell_idx, el) in model.elements.iter().enumerate() {
        if el.mapped != "TD" || !in_table_only[cell_idx] || el.kids.is_empty() {
            continue;
        }
        // Fast path: 90%+ of table cells in data-heavy PDFs are either direct 1-MCID `TD` cells or
        // `TD -> P` cells holding a single short string (<= 1 string), which cannot form 2 lines
        // or 2 paragraphs.
        if el.children.is_empty() {
            if single_block_has_at_most_one_string(cell_idx, &mut seen_sequences) {
                continue;
            }
            let mut last: Option<Paragraph<'a>> = None;
            let mut open: Option<Paragraph<'a>> = None;
            let mut finish = |last: &mut Option<Paragraph<'a>>,
                              mut paragraph: Paragraph<'a>,
                              _: Option<&mut Rows>| {
                paragraph.end_page(model, &[]);
                emit_several_paragraphs(pages, &paragraph, collector);
                emit_split_paragraph(model, last.as_ref(), &paragraph, collector, false);
                *last = Some(paragraph);
            };
            for kid in &el.kids {
                let Kid::Content(ci) = *kid else { continue };
                let ContentRef::Mcid {
                    page: Some(page_num),
                    stream,
                    mcid,
                    ..
                } = &el.content[ci]
                else {
                    continue;
                };
                let Some(number) = crate::rules::text::page_index_by_number(pages, *page_num)
                else {
                    continue;
                };
                let page = &pages[number];
                let Some(leaves) = page
                    .sequence_leaves(*stream, *mcid)
                    .filter(|leaves| seen_sequences.insert(leaves.as_ptr()))
                else {
                    continue;
                };
                feed_sequence(
                    model,
                    pages,
                    &[],
                    number,
                    leaves,
                    cell_idx,
                    &mut open,
                    &mut last,
                    None,
                    &mut finish,
                );
            }
            if let Some(paragraph) = open.take() {
                finish(&mut last, paragraph, None);
            }
            continue;
        }

        if el.kids.len() == 1 {
            if let Kid::Element(only_child) = el.kids[0] {
                let child = &model.elements[only_child];
                if child.children.is_empty()
                    && !can_stand_anywhere(child)
                    && single_block_has_at_most_one_string(only_child, &mut seen_sequences)
                {
                    continue;
                }
            }
        }

        let mut last: Option<Paragraph<'a>> = None;
        let mut open: Option<Paragraph<'a>> = None;
        let mut finish = |last: &mut Option<Paragraph<'a>>,
                          mut paragraph: Paragraph<'a>,
                          _: Option<&mut Rows>| {
            paragraph.end_page(model, &[]);
            emit_several_paragraphs(pages, &paragraph, collector);
            emit_split_paragraph(model, last.as_ref(), &paragraph, collector, false);
            *last = Some(paragraph);
        };

        seen_nodes.clear();
        stack.clear();
        seen_nodes.insert(cell_idx);
        stack.push((cell_idx, 0, cell_idx));

        while let Some(top) = stack.last_mut() {
            let (index, next, block) = *top;
            let element = &model.elements[index];
            let Some(&kid) = element.kids.get(next) else {
                stack.pop();
                continue;
            };
            top.1 = next + 1;
            let content = match kid {
                Kid::Element(kid_idx) => {
                    let child = &model.elements[kid_idx];
                    if seen_nodes.insert(kid_idx) && !can_stand_anywhere(child) {
                        let child_block = if is_in_a_line(&child.mapped) {
                            block
                        } else {
                            kid_idx
                        };
                        stack.push((kid_idx, 0, child_block));
                    }
                    continue;
                }
                Kid::Content(ci) => &element.content[ci],
            };
            let ContentRef::Mcid {
                page: Some(page_num),
                stream,
                mcid,
                ..
            } = content
            else {
                continue;
            };
            let Some(number) = crate::rules::text::page_index_by_number(pages, *page_num) else {
                continue;
            };
            let page = &pages[number];
            let Some(leaves) = page
                .sequence_leaves(*stream, *mcid)
                .filter(|leaves| seen_sequences.insert(leaves.as_ptr()))
            else {
                continue;
            };
            feed_sequence(
                model,
                pages,
                &[],
                number,
                leaves,
                block,
                &mut open,
                &mut last,
                None,
                &mut finish,
            );
        }
        if let Some(paragraph) = open.take() {
            finish(&mut last, paragraph, None);
        }
    }
}

/// Whether an element of this type holds text with paragraphs, whether it should or not. A type
/// that is none of the standard ones can stand for anything.
fn holds_text(mapped: &str) -> bool {
    match mapped {
        "P" | "Document" | "DocumentFragment" | "Part" | "Art" | "Sect" | "Div" | "Aside"
        | "BlockQuote" | "NonStruct" | "Private" | "Note" | "FENote" | "LBody" | "TD" => true,
        _ => !crate::role_map::is_standard(mapped),
    }
}

/// The clause about the order of the tags is one of PDF/UA-1.
fn standards(part: u32) -> &'static [&'static str] {
    if part == 1 {
        &["pdfua", "wcag"]
    } else {
        &["wcag"]
    }
}

fn emit_several_paragraphs(
    pages: &[PageContent],
    paragraph: &Paragraph,
    collector: &mut IssueCollector,
) {
    let seconds = (!paragraph.is_from_right).then_some(&paragraph.seconds);
    for line in seconds.into_iter().flatten() {
        let piece = &line.first;
        let place = piece.leaf.bounds(piece.string).map(Bounds::in_order);
        let place = Occurrence::at(Some(pages[piece.page].page_number), place)
            .in_element(paragraph.element);
        collector.add_issue(
            "paragraph-text/several",
            "One element holds more than one paragraph",
            "warning",
            &["quality"],
            place.about(format!(
                "Another paragraph starts with {}",
                quoted(&line.text())
            )),
        );
    }
}

fn emit_split_paragraph(
    model: &StructureModel,
    before: Option<&Paragraph>,
    paragraph: &Paragraph,
    collector: &mut IssueCollector,
    record_pass: bool,
) {
    let is_paragraph = |index: usize| model.elements[index].mapped == "P";
    let parent = model.elements[paragraph.element].parent;
    let is_next = |before: &&Paragraph| {
        let both = is_paragraph(before.element) && is_paragraph(paragraph.element);
        both && model.elements[before.element].parent == parent
    };
    let Some(before) = before.filter(is_next) else {
        return;
    };
    let between = model.elements.get(before.element..paragraph.element);
    let is_parted = between
        .unwrap_or_default()
        .iter()
        .any(|element| element.parent == parent && can_stand_anywhere(element));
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
                quoted(&paragraph.first.text())
            ),
        );
    } else if record_pass {
        collector.record_pass(&["quality"]);
    }
}

fn report(
    model: &StructureModel,
    pages: &[PageContent],
    part: u32,
    before: Option<&Paragraph>,
    paragraph: &Paragraph,
    collector: &mut IssueCollector,
) {
    let standards = standards(part);
    let is_paragraph = |index: usize| model.elements[index].mapped == "P";
    match &paragraph.wrong {
        _ if !is_paragraph(paragraph.element) => {
            if !paragraph.is_from_right {
                if let Some((place, context)) = &paragraph.upward_found {
                    collector.add_issue(
                        "reading-order/upwards",
                        "The tags of a page mostly lead from the bottom to the top; a person has to check the reading order",
                        "warning",
                        standards,
                        place.clone().about(context.clone()),
                    );
                }
            }
        }
        // There is no order to check, or one that is not known.
        _ if !paragraph.has_several_strings || paragraph.is_from_right => {}
        Some((place, context)) => collector.add_issue(
            "reading-order/in-paragraph",
            "Text of a paragraph is read after text that it is above or in front of; a person has to check the reading order",
            "warning",
            standards,
            place.clone().about(context.clone()),
        ),
        None => collector.record_pass_of("reading-order", standards),
    }
    emit_several_paragraphs(pages, paragraph, collector);
    emit_split_paragraph(model, before, paragraph, collector, true);
}
