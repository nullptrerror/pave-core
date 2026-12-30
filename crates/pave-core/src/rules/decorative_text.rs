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

fn same_visual_line(a: Bounds, b: Bounds) -> bool {
    let min_h = a.height().min(b.height());
    if min_h <= 0.0 {
        return false;
    }
    let v_overlap = a.top.min(b.top) - a.bottom.max(b.bottom);
    v_overlap >= 0.35 * min_h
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
}

impl BlockState {
    fn start_string(&mut self, rect: Option<Bounds>) {
        if let Some(r) = rect {
            self.bounds = union(self.bounds, r);
            if let Some(prev) = self.last_line_rect {
                if !same_visual_line(prev, r) {
                    self.underscore_run = 0;
                    self.dot_run = 0;
                    self.spaces_since_dot = 0;
                }
            }
            self.last_line_rect = Some(r);
        }
    }

    fn push(&mut self, c: char) {
        if c == '\n' || c == '\r' {
            self.underscore_run = 0;
            self.dot_run = 0;
            self.spaces_since_dot = 0;
            return;
        }
        if c.is_whitespace() || matches!(c, '\0' | '\u{ad}' | '\u{200b}'..='\u{200f}' | '\u{feff}')
        {
            self.underscore_run = 0;
            if self.dot_run > 0 {
                self.spaces_since_dot += 1;
                if self.spaces_since_dot > MAX_DOT_SPACES {
                    self.dot_run = 0;
                }
            }
            return;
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
            for i in 0..leaf.string_count() {
                state.start_string(leaf.bounds(i).map(Bounds::in_order));
                for chunk in text(leaf, i) {
                    for c in chunk.chars() {
                        state.push(c);
                    }
                }
            }
        }

        for block_idx in order {
            let Some(state) = states.get(&block_idx) else {
                continue;
            };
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
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn feed_lines(lines: &[(&str, f64)]) -> BlockState {
        let mut s = BlockState::default();
        for &(line, y) in lines {
            s.start_string(Some(Bounds::new(72.0, y, 400.0, y + 12.0)));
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
}
