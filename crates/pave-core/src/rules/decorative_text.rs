// Copyright 2026 Matias Miranda Noriega (NullPtrError)
// SPDX-License-Identifier: MPL-2.0

//! `decorative-text` (Quality): purely decorative horizontal rules, fill-in underscore lines, or
//! dot leaders tagged as real content without `/ActualText` or `/Alt` so screen readers announce
//! repeated punctuation characters (Matterhorn 01-006; WCAG 2.2, 1.1.1).

use crate::collector::IssueCollector;
use crate::content_model::{union, LeafKind, Mark, PageContent};
use crate::fasthash::FastMap;
use crate::models::{Bounds, Occurrence};
use crate::rules::artifacted::text;
use crate::rules::fonts::invisible;
use crate::rules::readable::is_shown;
use crate::rules::reading_order::is_in_a_line;
use crate::script::Script;
use crate::structure_model::StructureModel;
use std::sync::Arc;

const QUALITY: &[&str] = &["quality"];
/// Minimum repeated rule characters in a standalone rule/fill-in element.
const MIN_RULE_CHARS: usize = 8;
/// Minimum consecutive underscores inside a mixed-text fill-in line.
const MIN_INLINE_UNDERSCORES: usize = 10;
/// Minimum dots in a single-line dot-leader sequence (excluding 3- or 4-dot ellipses).
const MIN_LEADER_DOTS: usize = 7;
/// Maximum spaces tolerated between consecutive dots of a spaced dot leader (e.g. `. . .`).
const MAX_DOT_SPACES: usize = 2;

/// Minimum consecutive single-letter tokens separated by whitespace or line breaks to warn
/// about text read letter-by-letter (e.g. "C O N F I D E N T I A L").
const MIN_SPACED_LETTERS: usize = 6;

fn is_non_syllabic_letter(c: char) -> bool {
    c.is_alphabetic() && Script::of(c).is_some_and(|s| !s.has_syllables())
}

fn is_vowel(c: char) -> bool {
    matches!(
        c.to_lowercase().next().unwrap_or(c),
        'a' | 'e'
            | 'i'
            | 'o'
            | 'u'
            | 'y'
            | 'à'
            | 'á'
            | 'â'
            | 'ä'
            | 'å'
            | 'è'
            | 'é'
            | 'ê'
            | 'ë'
            | 'ì'
            | 'í'
            | 'î'
            | 'ï'
            | 'ò'
            | 'ó'
            | 'ô'
            | 'ö'
            | 'ù'
            | 'ú'
            | 'û'
            | 'ü'
            | 'а'
            | 'е'
            | 'ё'
            | 'и'
            | 'о'
            | 'у'
            | 'ы'
            | 'э'
            | 'ю'
            | 'я'
            | 'α'
            | 'ε'
            | 'η'
            | 'ι'
            | 'ο'
            | 'υ'
            | 'ω'
    )
}

fn is_spaced_word_run(chars: &[char]) -> bool {
    if chars.len() < MIN_SPACED_LETTERS {
        return false;
    }
    let all_upper = chars.iter().all(|c| c.is_uppercase());
    let all_lower = chars.iter().all(|c| c.is_lowercase());
    let title_case = chars[0].is_uppercase() && chars[1..].iter().all(|c| c.is_lowercase());
    if !(all_upper || all_lower || title_case) {
        return false;
    }
    let mut distinct: Vec<char> = Vec::new();
    let mut vowels = 0usize;
    let mut step_up = 0usize;
    let mut step_down = 0usize;
    for (i, &c) in chars.iter().enumerate() {
        let lc = c.to_lowercase().next().unwrap_or(c);
        if !distinct.contains(&lc) {
            distinct.push(lc);
        }
        if is_vowel(lc) {
            vowels += 1;
        }
        if i > 0 {
            let prev = chars[i - 1].to_lowercase().next().unwrap_or(chars[i - 1]);
            let diff = lc as i32 - prev as i32;
            if diff == 1 {
                step_up += 1;
            } else if diff == -1 {
                step_down += 1;
            }
        }
    }
    if distinct.len() < 4 || vowels < 2 {
        return false;
    }
    // Reject alphabetical bars (A B C D E F ...) or reverse sequences.
    let pairs = chars.len() - 1;
    if step_up * 4 >= pairs * 3 || step_down * 4 >= pairs * 3 {
        return false;
    }
    true
}
fn is_rule_char(c: char) -> bool {
    matches!(
        c,
        '_' | '-' | '\u{2500}' | '\u{2501}' | '\u{2550}' | '\u{2013}' | '\u{2014}'
    )
}

fn char_label(c: char) -> &'static str {
    match c {
        '_' => "underscores",
        '-' | '\u{2013}' | '\u{2014}' => "dashes",
        '\u{2500}' | '\u{2501}' | '\u{2550}' => "line-drawing characters",
        _ => "repeated characters",
    }
}

/// Text baseline direction in device space from `Tm * CTM` (ISO 32000-1, 9.4.4).
#[derive(Clone, Copy, PartialEq, Eq, Default)]
enum Baseline {
    #[default]
    Right,
    Left,
    Up,
    Down,
}

impl Baseline {
    fn of(ctm: [f64; 6], tm: [f64; 6]) -> Self {
        let ax = ctm[0] * tm[0] + ctm[2] * tm[1];
        let ay = ctm[1] * tm[0] + ctm[3] * tm[1];
        if ay.abs() > ax.abs() {
            if ay >= 0.0 {
                Self::Up
            } else {
                Self::Down
            }
        } else if ax < 0.0 {
            Self::Left
        } else {
            Self::Right
        }
    }

    fn same_visual_line(self, a: Bounds, b: Bounds) -> bool {
        match self {
            Self::Right | Self::Left => {
                let min_h = a.height().min(b.height());
                min_h > 0.0 && (a.top.min(b.top) - a.bottom.max(b.bottom)) >= 0.35 * min_h
            }
            Self::Up | Self::Down => {
                let min_w = a.width().min(b.width());
                min_w > 0.0 && (a.right.min(b.right) - a.left.max(b.left)) >= 0.35 * min_w
            }
        }
    }

    fn has_word_gap(self, prev: Bounds, next: Bounds) -> bool {
        match self {
            Self::Right => {
                let min_h = prev.height().min(next.height());
                min_h > 0.0 && (next.left - prev.right) > 0.15 * min_h
            }
            Self::Left => {
                let min_h = prev.height().min(next.height());
                min_h > 0.0 && (prev.left - next.right) > 0.15 * min_h
            }
            Self::Up => {
                let min_w = prev.width().min(next.width());
                min_w > 0.0 && (next.bottom - prev.top) > 0.15 * min_w
            }
            Self::Down => {
                let min_w = prev.width().min(next.width());
                min_w > 0.0 && (prev.bottom - next.top) > 0.15 * min_w
            }
        }
    }
}

#[derive(Default)]
struct BlockState {
    bounds: Option<Bounds>,
    non_ws: usize,
    /// `None` = empty; `Some(Some(c))` = all non-whitespace chars equal `c`; `Some(None)` = mixed.
    only_char: Option<Option<char>>,
    underscore_run: usize,
    max_underscore_run: usize,
    dot_run: usize,
    spaces_since_dot: usize,
    max_dot_run: usize,
    last_line_rect: Option<Bounds>,
    last_baseline: Baseline,
    tok_len: usize,
    tok_char: char,
    tok_is_letter: bool,
    single_run: Vec<char>,
    best_single_run: Vec<char>,
    single_run_bounds: Option<Bounds>,
    best_single_bounds: Option<Bounds>,
    cur_rect: Option<Bounds>,
}

impl BlockState {
    fn flush_token(&mut self) {
        if self.tok_len == 0 {
            return;
        }
        if self.tok_len == 1 && self.tok_is_letter {
            self.single_run.push(self.tok_char);
            if let Some(r) = self.cur_rect {
                self.single_run_bounds = union(self.single_run_bounds, r);
            }
        } else {
            self.flush_single_run();
        }
        self.tok_len = 0;
        self.tok_is_letter = false;
    }

    fn flush_single_run(&mut self) {
        if is_spaced_word_run(&self.single_run)
            && self.single_run.len() > self.best_single_run.len()
        {
            self.best_single_run = self.single_run.clone();
            self.best_single_bounds = self.single_run_bounds;
        }
        self.single_run.clear();
        self.single_run_bounds = None;
    }

    fn finish(&mut self) {
        self.flush_token();
        self.flush_single_run();
    }

    fn start_string(&mut self, rect: Option<Bounds>, baseline: Baseline) {
        self.cur_rect = rect;
        if let Some(r) = rect {
            self.bounds = union(self.bounds, r);
            if let Some(prev) = self.last_line_rect {
                if self.last_baseline != baseline || !baseline.same_visual_line(prev, r) {
                    self.underscore_run = 0;
                    self.dot_run = 0;
                    self.spaces_since_dot = 0;
                    self.flush_token();
                } else if baseline.has_word_gap(prev, r) {
                    self.flush_token();
                }
            }
            self.last_line_rect = Some(r);
            self.last_baseline = baseline;
        }
    }

    fn push(&mut self, c: char) {
        if c == '\n' || c == '\r' {
            self.underscore_run = 0;
            self.dot_run = 0;
            self.spaces_since_dot = 0;
            self.flush_token();
            return;
        }
        if c.is_whitespace() || matches!(c, '\0' | '\u{ad}' | '\u{200b}'..='\u{200f}' | '\u{feff}')
        {
            self.underscore_run = 0;
            self.flush_token();
            if self.dot_run > 0 {
                self.spaces_since_dot += 1;
                if self.spaces_since_dot > MAX_DOT_SPACES {
                    self.dot_run = 0;
                }
            }
            return;
        }
        self.tok_len += 1;
        if self.tok_len == 1 {
            self.tok_char = c;
            self.tok_is_letter = is_non_syllabic_letter(c);
        } else {
            self.tok_is_letter = false;
        }
        self.non_ws += 1;
        match self.only_char {
            None => self.only_char = Some(is_rule_char(c).then_some(c)),
            Some(Some(prev)) if prev == c => {}
            _ => self.only_char = Some(None),
        }
        if c == '_' {
            self.underscore_run += 1;
            self.max_underscore_run = self.max_underscore_run.max(self.underscore_run);
        } else {
            self.underscore_run = 0;
        }
        if c == '.' {
            self.dot_run += 1;
            self.spaces_since_dot = 0;
            self.max_dot_run = self.max_dot_run.max(self.dot_run);
        } else {
            self.dot_run = 0;
            self.spaces_since_dot = 0;
        }
    }
}

/// Precomputes for each structure element whether it lies inside an excluded role (`Code`,
/// `Figure`, `Formula`, `Artifact`) or has an `/ActualText` or `/Alt` replacement on itself or
/// an ancestor, plus its enclosing non-inline block element.
fn element_blocks(model: &StructureModel) -> Vec<Option<usize>> {
    let n = model.elements.len();
    let mut skip = vec![false; n];
    let mut block = vec![None; n];
    for i in 0..n {
        let el = &model.elements[i];
        let parent_skip = el.parent.is_some_and(|p| skip[p]);
        let own_skip = matches!(
            el.mapped.as_str(),
            "Code" | "Figure" | "Formula" | "Artifact"
        ) || model.has_text_entry(i, b"ActualText")
            || model.has_visible_text(i, b"Alt");
        skip[i] = parent_skip || own_skip;
        if skip[i] {
            continue;
        }
        let b = if is_in_a_line(&el.mapped) {
            el.parent.and_then(|p| block[p]).unwrap_or(i)
        } else {
            i
        };
        block[i] = Some(b);
    }
    block
}

fn marks_have_replacement(marks: &[Arc<Mark>]) -> bool {
    marks
        .iter()
        .any(|m| m.actual_text.is_some() || m.alt.as_deref().is_some_and(|a| !a.trim().is_empty()))
}

pub fn check_decorative_text(
    model: &StructureModel,
    pages: &[PageContent],
    collector: &mut IssueCollector,
) {
    if !model.has_root() || model.elements.is_empty() {
        return;
    }
    let blocks = element_blocks(model);
    for page in pages {
        let mut states: FastMap<usize, BlockState> = Default::default();
        let mut order: Vec<usize> = Vec::new();
        let mut last_marks: Option<(*const [Arc<Mark>], Option<usize>)> = None;

        for leaf in &page.leaves {
            if leaf.kind != LeafKind::Text
                || leaf.artifact
                || !is_shown(leaf)
                || invisible(leaf)
                || leaf.marks.is_empty()
            {
                continue;
            }
            let ptr = Arc::as_ptr(&leaf.marks);
            let target = match last_marks {
                Some((cached, target)) if std::ptr::eq(cached, ptr) => target,
                _ => {
                    let resolved = if marks_have_replacement(&leaf.marks) {
                        None
                    } else {
                        leaf.mcid_mark()
                            .and_then(|m| m.owner.as_deref())
                            .and_then(|owner| model.index_of(owner))
                            .and_then(|idx| blocks[idx])
                    };
                    last_marks = Some((ptr, resolved));
                    resolved
                }
            };
            let Some(block_idx) = target else {
                continue;
            };
            let state = states.entry(block_idx).or_insert_with(|| {
                order.push(block_idx);
                BlockState::default()
            });
            const IDENTITY: [f64; 6] = [1.0, 0.0, 0.0, 1.0, 0.0, 0.0];
            let baseline = Baseline::of(
                leaf.raw.get_mat("ctm").unwrap_or(IDENTITY),
                leaf.raw.get_mat("textMatrix").unwrap_or(IDENTITY),
            );
            for i in 0..leaf.string_count() {
                state.start_string(leaf.bounds(i).map(Bounds::in_order), baseline);
                for chunk in text(leaf, i) {
                    for c in chunk.chars() {
                        state.push(c);
                    }
                }
            }
        }

        for block_idx in order {
            let Some(state) = states.get_mut(&block_idx) else {
                continue;
            };
            state.finish();
            let place = || {
                model.named(
                    block_idx,
                    Occurrence::at(Some(page.page_number), state.bounds).in_element(block_idx),
                )
            };
            if let Some(Some(ch)) = state.only_char {
                if state.non_ws >= MIN_RULE_CHARS {
                    collector.add_issue(
                        "decorative-text/rule",
                        "Decorative line of repeated characters is tagged as content",
                        "warning",
                        QUALITY,
                        place().about(format!(
                            "{} repeated {} tagged as text",
                            state.non_ws,
                            char_label(ch)
                        )),
                    );
                    continue;
                }
            }
            if state.max_underscore_run >= MIN_INLINE_UNDERSCORES {
                collector.add_issue(
                    "decorative-text/fill-in",
                    "Fill-in blank of repeated underscores is tagged as content",
                    "warning",
                    QUALITY,
                    place().about(format!(
                        "Run of {} underscores tagged as text",
                        state.max_underscore_run
                    )),
                );
            }
            if state.max_dot_run >= MIN_LEADER_DOTS {
                collector.add_issue(
                    "decorative-text/leaders",
                    "Row of repeated dots (leader) is tagged as content",
                    "warning",
                    QUALITY,
                    place().about(format!(
                        "Sequence of {} leader dots tagged as text",
                        state.max_dot_run
                    )),
                );
            }
            if !state.best_single_run.is_empty() {
                let sample: String = state
                    .best_single_run
                    .iter()
                    .take(24)
                    .map(|c| c.to_string())
                    .collect::<Vec<_>>()
                    .join(" ");
                let bounds = state.best_single_bounds.or(state.bounds);
                let sp_place = model.named(
                    block_idx,
                    Occurrence::at(Some(page.page_number), bounds).in_element(block_idx),
                );
                collector.add_issue(
                    "spaced-text/letters",
                    "Words are broken into single letters separated by spaces or line breaks, so screen readers spell them out",
                    "warning",
                    QUALITY,
                    sp_place.about(format!(
                        "{} consecutive spaced single letters starting with \"{}\"",
                        state.best_single_run.len(),
                        sample
                    )),
                );
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn feed_lines(lines: &[(&str, f64)]) -> BlockState {
        let mut s = BlockState::default();
        for &(line, y) in lines {
            s.start_string(Some(Bounds::new(72.0, y, 400.0, y + 12.0)), Baseline::Right);
            for c in line.chars() {
                s.push(c);
            }
        }
        s
    }

    #[test]
    fn classifies_rules_fill_ins_leaders_and_controls() {
        let rule = feed_lines(&[("____________________", 700.0)]);
        assert_eq!(rule.only_char, Some(Some('_')));
        assert!(rule.non_ws >= MIN_RULE_CHARS);

        let eq_banner = feed_lines(&[("====================", 700.0)]);
        assert_eq!(eq_banner.only_char, Some(None));
        assert_eq!(eq_banner.max_underscore_run, 0);
        assert_eq!(eq_banner.max_dot_run, 0);

        let fill_in = feed_lines(&[("Signature: ________________", 700.0)]);
        assert_eq!(fill_in.only_char, Some(None));
        assert_eq!(fill_in.max_underscore_run, 16);

        let spaced_leader = feed_lines(&[("Chapter 1 . . . . . . . . 12", 700.0)]);
        assert_eq!(spaced_leader.max_dot_run, 8);

        let standalone_dots = feed_lines(&[(". . . . . . . . .", 700.0)]);
        assert_eq!(standalone_dots.only_char, Some(None));
        assert_eq!(standalone_dots.max_dot_run, 9);

        // Two ellipses on consecutive visual lines must not merge into a dot leader.
        let multiline_ellipsis =
            feed_lines(&[("First line...", 700.0), ("....second line", 684.0)]);
        assert_eq!(multiline_ellipsis.max_dot_run, 4);

        // Two short underscore runs on consecutive visual lines must not merge into a fill-in.
        let multiline_underscores = feed_lines(&[("a _____", 700.0), ("_____ b", 684.0)]);
        assert_eq!(multiline_underscores.max_underscore_run, 5);
    }

    #[test]
    fn classifies_spaced_letters_and_rotations() {
        let mut spaced = feed_lines(&[("C O N F I D E N T I A L", 700.0)]);
        spaced.finish();
        assert_eq!(spaced.best_single_run.len(), 12);

        // Alphabetical and weekday bars must stay quiet.
        let mut alpha = feed_lines(&[("A B C D E F G H", 700.0)]);
        alpha.finish();
        assert!(alpha.best_single_run.is_empty());

        let mut days = feed_lines(&[("S M T W T F S", 700.0)]);
        days.finish();
        assert!(days.best_single_run.is_empty());

        // 90-degree CW rotated single-glyph runs touching along -Y stay joined as one word.
        let mut rotated = BlockState::default();
        let baseline = Baseline::of(
            [1.0, 0.0, 0.0, 1.0, 0.0, 0.0],
            [0.0, -1.0, 1.0, 0.0, 0.0, 0.0],
        );
        assert!(baseline == Baseline::Down);
        for (i, ch) in "Option".chars().enumerate() {
            let top = 500.0 - (i as f64) * 6.0;
            rotated.start_string(Some(Bounds::new(360.0, top - 6.0, 372.0, top)), baseline);
            rotated.push(ch);
        }
        rotated.finish();
        assert!(rotated.best_single_run.is_empty());
    }
}
