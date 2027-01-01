// Copyright 2026 Matias Miranda Noriega (NullPtrError)
// SPDX-License-Identifier: MPL-2.0

//! `struck-text` (Quality / WCAG 1.3.1): warns when tagged prose has a thin horizontal
//! strikethrough line drawn across the middle of its letters without `/ActualText` or `/Alt`
//! explaining the deletion to assistive technology.

use crate::collector::IssueCollector;
use crate::content_model::{union, Leaf, LeafKind, Mark, PageContent};
use crate::fasthash::FastMap;
use crate::models::{quoted, Bounds, Occurrence};
use crate::packed::PageKeySlots;
use crate::rules::artifacted::text;
use crate::rules::fonts::invisible;
use crate::rules::readable::is_shown;
use crate::rules::reading_order::is_in_a_line;
use crate::structure_model::StructureModel;
use std::borrow::Cow;
use std::sync::Arc;

const QUALITY: &[&str] = &["quality"];

/// Minimum horizontal width (in pt) for a strikethrough line segment.
const MIN_STRIKE_WIDTH: f64 = 10.0;
/// Maximum vertical thickness (in pt) for a strikethrough line segment.
const MAX_STRIKE_HEIGHT: f64 = 2.0;
/// Minimum aspect ratio (`width / height`) for a horizontal strikethrough line.
const MIN_ASPECT: f64 = 4.0;
/// Fractional vertical band of a glyph box where a strikethrough line crosses (`0` = bottom,
/// `1` = top), cleanly separating strikes from underlines (`~0.05..0.20`) and overlines (`> 0.80`).
const MIN_FRAC_Y: f64 = 0.28;
const MAX_FRAC_Y: f64 = 0.66;
/// Minimum share of the strike line's width covered by struck non-whitespace glyphs.
const MIN_COVERAGE: f64 = 0.70;
/// Minimum alphabetic characters struck within a block before warning.
const MIN_ALPHA_CHARS: usize = 3;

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

fn is_near_white(rgb: [f64; 3]) -> bool {
    rgb[0] >= 0.96 && rgb[1] >= 0.96 && rgb[2] >= 0.96
}

const S_STROKE_ALPHA: usize = 0;
const S_STROKE_COLOR: usize = 1;
const S_FILL_ALPHA: usize = 2;
const S_FILL_COLOR: usize = 3;
const S_CLIP_BOUNDS: usize = 4;
const S_SUBPATHS: usize = 5;
const S_STROKE_SUBPATHS: usize = 6;
const PATH_KEYS: &[&str] = &[
    "strokeAlpha",
    "strokeColor",
    "fillAlpha",
    "fillColor",
    "clipBounds",
    "subpaths",
    "strokeSubpaths",
];

/// Whether `leaf` paints a visible (non-transparent, non-clip-only) stroke or fill.
fn path_is_visible(leaf: &Leaf, slots: &mut PageKeySlots) -> Option<[f64; 3]> {
    let op = leaf.operator.as_deref().unwrap_or("");
    let strokes = matches!(op, "S" | "s" | "B" | "B*" | "b" | "b*");
    let fills = matches!(op, "f" | "F" | "f*" | "B" | "B*" | "b" | "b*");
    if !strokes && !fills {
        return None;
    }
    if strokes && slots.get_f64(&leaf.raw, S_STROKE_ALPHA).unwrap_or(1.0) > 0.1 {
        if let Some(rgb) = slots.get_rgb(&leaf.raw, S_STROKE_COLOR) {
            return Some(rgb);
        }
        return Some([0.0, 0.0, 0.0]);
    }
    if fills && slots.get_f64(&leaf.raw, S_FILL_ALPHA).unwrap_or(1.0) > 0.1 {
        if let Some(rgb) = slots.get_rgb(&leaf.raw, S_FILL_COLOR) {
            return Some(rgb);
        }
        return Some([0.0, 0.0, 0.0]);
    }
    None
}

#[derive(Clone, Copy)]
struct StrikeSegment {
    leaf_idx: usize,
    bounds: Bounds,
    mid_y: f64,
    rgb: [f64; 3],
}

fn collect_strike_segments(page: &PageContent) -> Vec<StrikeSegment> {
    let mut out = Vec::new();
    let page_box = page.crop_box.or(page.media_box).map(Bounds::in_order);
    let mut slots = PageKeySlots::new(PATH_KEYS);
    for (leaf_idx, leaf) in page.leaves.iter().enumerate() {
        if leaf.kind != LeafKind::Path || !is_shown(leaf) || leaf.points > 0 {
            continue;
        }
        let leaf_union = leaf.union();
        if let Some(u) = leaf_union {
            let u = u.in_order();
            if u.width() < MIN_STRIKE_WIDTH {
                continue;
            }
        }
        let Some(rgb) = path_is_visible(leaf, &mut slots) else {
            continue;
        };
        let clip = slots
            .get_rect(&leaf.raw, S_CLIP_BOUNDS)
            .map(|r| Bounds::new(r[0], r[1], r[2], r[3]).in_order());
        let push_if_strike = |raw_b: Bounds, out: &mut Vec<StrikeSegment>| {
            let mut b = raw_b.in_order();
            if let Some(c) = clip {
                b.left = b.left.max(c.left);
                b.right = b.right.min(c.right);
                b.bottom = b.bottom.max(c.bottom);
                b.top = b.top.min(c.top);
            }
            if let Some(pb) = page_box {
                b.left = b.left.max(pb.left);
                b.right = b.right.min(pb.right);
                b.bottom = b.bottom.max(pb.bottom);
                b.top = b.top.min(pb.top);
            }
            if !b.is_finite() {
                return;
            }
            let w = b.width();
            let h = b.height();
            if w >= MIN_STRIKE_WIDTH && h <= MAX_STRIKE_HEIGHT && w >= MIN_ASPECT * h.max(0.25) {
                out.push(StrikeSegment {
                    leaf_idx,
                    bounds: b,
                    mid_y: 0.5 * (b.bottom + b.top),
                    rgb,
                });
            }
        };

        let before = out.len();
        let mut had_subpaths = false;
        for slot in [S_SUBPATHS, S_STROKE_SUBPATHS] {
            let Some(paths) = slots
                .encoded(&leaf.raw, slot)
                .and_then(|b| crate::leafcode::View::new(b).packed_subpaths())
            else {
                continue;
            };
            had_subpaths = true;
            for pts in paths {
                let mut count = 0usize;
                let mut area: Option<Bounds> = None;
                for [x, y] in pts {
                    count += 1;
                    if count > 8 {
                        break;
                    }
                    area = union(area, Bounds::new(x, y, x, y));
                }
                if (2..=8).contains(&count) {
                    if let Some(a) = area {
                        push_if_strike(a, &mut out);
                    }
                }
            }
        }
        if !had_subpaths && out.len() == before {
            if let Some(area) = leaf_union {
                push_if_strike(area, &mut out);
            }
        }
    }
    out
}

struct StruckGlyph<'a> {
    block_idx: usize,
    cell: Bounds,
    text: Cow<'a, str>,
}

#[derive(Default)]
struct BlockHit {
    bounds: Option<Bounds>,
    sample: String,
    alpha_chars: usize,
}

/// Checks tagged, non-artifact prose on upright pages for visual strikethrough lines drawn
/// across the vertical middle of words without `/ActualText` or `/Alt` semantics.
pub fn check_struck_text<'a>(
    model: &StructureModel,
    pages: &'a [PageContent],
    collector: &mut IssueCollector,
) {
    if !model.has_root() || model.elements.is_empty() {
        return;
    }
    let mut blocks: Option<Vec<Option<usize>>> = None;

    for page in pages {
        if page.rotation % 360 != 0 {
            continue;
        }
        let strikes = collect_strike_segments(page);
        if strikes.is_empty() {
            continue;
        }
        let max_strike_leaf = strikes.iter().map(|s| s.leaf_idx).max().unwrap_or(0);
        if max_strike_leaf == 0 {
            continue;
        }

        // Index strikes sorted by `mid_y` so each string and glyph only probes strike segments
        // near its vertical band instead of scanning every rule/border on the page.
        let mut strikes_by_y: Vec<usize> = (0..strikes.len()).collect();
        strikes_by_y.sort_unstable_by(|&a, &b| {
            strikes[a]
                .mid_y
                .total_cmp(&strikes[b].mid_y)
                .then_with(|| a.cmp(&b))
        });
        let min_sy = strikes[strikes_by_y[0]].mid_y;
        let max_sy = strikes[strikes_by_y[strikes_by_y.len() - 1]].mid_y;

        let blocks = blocks.get_or_insert_with(|| element_blocks(model));
        let mut glyphs: Vec<StruckGlyph<'a>> = Vec::new();
        let mut strike_matches: FastMap<usize, Vec<(usize, f64, f64)>> = FastMap::default();
        let mut last_marks: Option<(*const [Arc<Mark>], Option<usize>)> = None;
        let mut crossing_indices: Vec<usize> = Vec::new();

        let mut inspect_cell = |leaf_idx: usize,
                                block_idx: usize,
                                cell: Bounds,
                                text_white: bool,
                                cell_text: Cow<'a, str>| {
            let h = cell.height();
            let cw = cell.width();
            if !(5.0..=36.0).contains(&h) || cw <= 0.0 || cell.top < min_sy || cell.bottom > max_sy
            {
                return;
            }
            let eps = 1e-9 * h.max(1.0);
            let lo_y = cell.bottom + MIN_FRAC_Y * h - eps;
            let hi_y = cell.bottom + MAX_FRAC_Y * h + eps;
            let start = strikes_by_y.partition_point(|&si| strikes[si].mid_y < lo_y);
            if start >= strikes_by_y.len() || strikes[strikes_by_y[start]].mid_y > hi_y {
                return;
            }
            crossing_indices.clear();
            for &si in &strikes_by_y[start..] {
                let s = &strikes[si];
                if s.mid_y > hi_y {
                    break;
                }
                if s.leaf_idx <= leaf_idx {
                    continue;
                }
                if is_near_white(s.rgb) && !text_white {
                    continue;
                }
                if s.bounds.right <= cell.left || s.bounds.left >= cell.right {
                    continue;
                }
                let frac = (s.mid_y - cell.bottom) / h;
                if (MIN_FRAC_Y..=MAX_FRAC_Y).contains(&frac) && s.bounds.height() <= 0.22 * h {
                    crossing_indices.push(si);
                }
            }
            if crossing_indices.is_empty() {
                return;
            }
            if crossing_indices.len() > 1 {
                crossing_indices.sort_unstable();
            }
            // Count distinct horizontal heights crossing this glyph cell to reject hatched fills.
            let mut heights = [0.0f64; 3];
            let mut height_count = 0usize;
            for &si in &crossing_indices {
                let mid_y = strikes[si].mid_y;
                if !heights[..height_count]
                    .iter()
                    .any(|&y| (y - mid_y).abs() <= 1.0)
                {
                    heights[height_count] = mid_y;
                    height_count += 1;
                    if height_count >= 3 {
                        return;
                    }
                }
            }
            let mut cell_text = Some(cell_text);
            let mut gi: Option<usize> = None;
            for &si in &crossing_indices {
                let s = &strikes[si];
                let sw = s.bounds.width();
                let ov_l = s.bounds.left.max(cell.left);
                let ov_r = s.bounds.right.min(cell.right);
                if ov_r - ov_l < 0.5 * cw.min(sw) {
                    continue;
                }
                let glyph_idx = *gi.get_or_insert_with(|| {
                    let idx = glyphs.len();
                    glyphs.push(StruckGlyph {
                        block_idx,
                        cell,
                        text: cell_text.take().unwrap_or_default(),
                    });
                    idx
                });
                strike_matches
                    .entry(si)
                    .or_default()
                    .push((glyph_idx, ov_l, ov_r));
            }
        };

        let mut fill_slots = PageKeySlots::new(&["fillColor"]);
        for (leaf_idx, leaf) in page.leaves[..max_strike_leaf].iter().enumerate() {
            if leaf.kind != LeafKind::Text
                || leaf.artifact
                || !is_shown(leaf)
                || invisible(leaf)
                || leaf.marks.is_empty()
                || leaf.string_count() == 0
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
            let mut text_white: Option<bool> = None;

            for s_idx in 0..leaf.string_count() {
                let Some(s_rect) = leaf.bounds(s_idx).map(Bounds::in_order) else {
                    continue;
                };
                if s_rect.top < min_sy || s_rect.bottom > max_sy {
                    continue;
                }
                // Skip the whole string if no strike segment's `mid_y` lies within its vertical span.
                let str_start =
                    strikes_by_y.partition_point(|&si| strikes[si].mid_y < s_rect.bottom - 1.0);
                if str_start >= strikes_by_y.len()
                    || strikes[strikes_by_y[str_start]].mid_y > s_rect.top + 1.0
                {
                    continue;
                }
                let is_white = *text_white.get_or_insert_with(|| {
                    fill_slots.get_rgb(&leaf.raw, 0).is_some_and(is_near_white)
                });

                let (Some(g_list), Some(c_list)) =
                    (leaf.strings.get(s_idx), leaf.glyph_rects.get(s_idx))
                else {
                    continue;
                };
                if g_list.len() == c_list.len() && !g_list.is_empty() {
                    for (g, raw_cell) in g_list.iter().zip(c_list.iter()) {
                        let Some(t) = g.text.as_deref() else {
                            continue;
                        };
                        if t.chars().all(char::is_whitespace) || !raw_cell.is_finite() {
                            continue;
                        }
                        let cell = raw_cell.in_order();
                        inspect_cell(leaf_idx, block_idx, cell, is_white, Cow::Borrowed(t));
                    }
                } else {
                    let h = s_rect.height();
                    if !(5.0..=36.0).contains(&h) || s_rect.width() <= 0.0 {
                        continue;
                    }
                    let piece: String = text(leaf, s_idx).collect();
                    let trimmed = piece.trim();
                    if trimmed.is_empty() {
                        continue;
                    }
                    inspect_cell(
                        leaf_idx,
                        block_idx,
                        s_rect,
                        is_white,
                        Cow::Owned(trimmed.to_string()),
                    );
                }
            }
        }
        if strike_matches.is_empty() {
            continue;
        }

        let mut active_strikes: Vec<usize> = strike_matches.keys().copied().collect();
        active_strikes.sort_unstable();

        let mut hits: FastMap<usize, BlockHit> = FastMap::default();
        let mut hit_order: Vec<usize> = Vec::new();
        let mut intervals: Vec<(f64, f64)> = Vec::new();
        let mut matched: Vec<usize> = Vec::new();

        for si in active_strikes {
            let s = &strikes[si];
            let sw = s.bounds.width();
            let entries = &strike_matches[&si];
            intervals.clear();
            matched.clear();
            let mut min_x = f64::INFINITY;
            let mut max_x = f64::NEG_INFINITY;
            let mut max_h = 0.0f64;

            for &(gi, ov_l, ov_r) in entries {
                let g = &glyphs[gi];
                intervals.push((ov_l, ov_r));
                matched.push(gi);
                min_x = min_x.min(g.cell.left);
                max_x = max_x.max(g.cell.right);
                max_h = max_h.max(g.cell.height());
            }
            if matched.is_empty() {
                continue;
            }
            // Reject rules/gridlines extending far past the struck text into empty space.
            let overhang_tol = (0.6 * max_h).max(4.0);
            if s.bounds.left < min_x - overhang_tol || s.bounds.right > max_x + overhang_tol {
                continue;
            }
            crate::fasthash::shell_sort_by(&mut intervals, |a, b| a.0.total_cmp(&b.0));
            let mut covered = 0.0f64;
            let (mut cur_l, mut cur_r) = intervals[0];
            for &(l, r) in &intervals[1..] {
                if l <= cur_r + 0.5 * max_h {
                    cur_r = cur_r.max(r);
                } else {
                    covered += cur_r - cur_l;
                    cur_l = l;
                    cur_r = r;
                }
            }
            covered += cur_r - cur_l;
            if covered < MIN_COVERAGE * sw {
                continue;
            }

            // Sort matched glyphs left-to-right to assemble a clean quote and attribute to block(s).
            crate::fasthash::shell_sort_by(&mut matched, |&a, &b| {
                glyphs[a]
                    .cell
                    .left
                    .total_cmp(&glyphs[b].cell.left)
                    .then_with(|| a.cmp(&b))
            });
            let mut alpha_on_seg = 0usize;
            for &gi in &matched {
                alpha_on_seg += glyphs[gi]
                    .text
                    .chars()
                    .filter(|c| c.is_alphabetic())
                    .count();
            }
            if alpha_on_seg == 0 {
                continue;
            }

            let mut seg_boxes: FastMap<usize, Option<Bounds>> = FastMap::default();
            let mut seg_order: Vec<usize> = Vec::new();
            for &gi in &matched {
                let g = &glyphs[gi];
                let entry = seg_boxes.entry(g.block_idx).or_insert_with(|| {
                    seg_order.push(g.block_idx);
                    None
                });
                *entry = union(*entry, g.cell);
            }
            for b_idx in seg_order {
                let hit = hits.entry(b_idx).or_insert_with(|| {
                    hit_order.push(b_idx);
                    BlockHit::default()
                });
                if let Some(sb) = seg_boxes[&b_idx] {
                    hit.bounds = union(hit.bounds, sb);
                }
                let mut prev_right: Option<f64> = None;
                for &gi in &matched {
                    let g = &glyphs[gi];
                    if g.block_idx != b_idx {
                        continue;
                    }
                    hit.alpha_chars += g.text.chars().filter(|c| c.is_alphabetic()).count();
                    if hit.sample.len() < 80 {
                        if let Some(pr) = prev_right {
                            if g.cell.left - pr > 0.15 * g.cell.height()
                                && !hit.sample.ends_with(' ')
                            {
                                hit.sample.push(' ');
                            }
                        } else if !hit.sample.is_empty() && !hit.sample.ends_with(' ') {
                            hit.sample.push(' ');
                        }
                        hit.sample.push_str(&g.text);
                    }
                    prev_right = Some(g.cell.right);
                }
            }
        }

        for b_idx in hit_order {
            let hit = &hits[&b_idx];
            if hit.alpha_chars < MIN_ALPHA_CHARS {
                continue;
            }
            let sample = hit.sample.trim();
            let place = model.named(
                b_idx,
                Occurrence::at(Some(page.page_number), hit.bounds)
                    .in_element(b_idx)
                    .about(format!(
                        "Struck-out text {} has no replacement text for assistive technology",
                        quoted(sample)
                    )),
            );
            collector.add_issue(
                "struck-text/unmarked",
                "Text is visually struck out without replacement text or semantic markup",
                "warning",
                QUALITY,
                place,
            );
        }
    }
}
