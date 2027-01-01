// Copyright 2026 Matias Miranda Noriega (NullPtrError)
// SPDX-License-Identifier: MPL-2.0

//! `struck-text` (Quality / WCAG 1.3.1): warns when tagged prose has a thin horizontal
//! strikethrough line drawn across the middle of its letters without `/ActualText` or `/Alt`
//! explaining the deletion to assistive technology.

use crate::collector::IssueCollector;
use crate::content_model::{union, Leaf, LeafKind, Mark, PageContent};
use crate::fasthash::FastMap;
use crate::models::{quoted, Bounds, Occurrence};
use crate::rules::artifacted::text;
use crate::rules::fonts::invisible;
use crate::rules::readable::is_shown;
use crate::rules::reading_order::is_in_a_line;
use crate::structure_model::StructureModel;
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

/// Whether `leaf` paints a visible (non-transparent, non-clip-only) stroke or fill.
fn path_is_visible(leaf: &Leaf) -> Option<[f64; 3]> {
    let op = leaf.operator.as_deref().unwrap_or("");
    let strokes = matches!(op, "S" | "s" | "B" | "B*" | "b" | "b*");
    let fills = matches!(op, "f" | "F" | "f*" | "B" | "B*" | "b" | "b*");
    if !strokes && !fills {
        return None;
    }
    if strokes && leaf.raw.get_f64("strokeAlpha").unwrap_or(1.0) > 0.1 {
        if let Some(rgb) = leaf.raw.get_rgb("strokeColor") {
            return Some(rgb);
        }
        return Some([0.0, 0.0, 0.0]);
    }
    if fills && leaf.raw.get_f64("fillAlpha").unwrap_or(1.0) > 0.1 {
        if let Some(rgb) = leaf.raw.get_rgb("fillColor") {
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
    for (leaf_idx, leaf) in page.leaves.iter().enumerate() {
        if leaf.kind != LeafKind::Path || !is_shown(leaf) || leaf.points > 0 {
            continue;
        }
        let Some(rgb) = path_is_visible(leaf) else {
            continue;
        };
        let clip = leaf
            .raw
            .get_rect("clipBounds")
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
        for key in ["subpaths", "strokeSubpaths"] {
            let Some(paths) = leaf.raw.view(key).and_then(|v| v.packed_subpaths()) else {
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
            if let Some(area) = leaf.union() {
                push_if_strike(area, &mut out);
            }
        }
    }
    out
}

struct StruckGlyph {
    leaf_idx: usize,
    block_idx: usize,
    cell: Bounds,
    text: String,
    text_white: bool,
}

#[derive(Default)]
struct BlockHit {
    bounds: Option<Bounds>,
    sample: String,
    alpha_chars: usize,
}

/// Checks tagged, non-artifact prose on upright pages for visual strikethrough lines drawn
/// across the vertical middle of words without `/ActualText` or `/Alt` semantics.
pub fn check_struck_text(
    model: &StructureModel,
    pages: &[PageContent],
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
        let blocks = blocks.get_or_insert_with(|| element_blocks(model));

        // Compute overall vertical range of strike segments to skip distant text leaves quickly.
        let mut min_sy = f64::INFINITY;
        let mut max_sy = f64::NEG_INFINITY;
        for s in &strikes {
            min_sy = min_sy.min(s.bounds.bottom);
            max_sy = max_sy.max(s.bounds.top);
        }

        let mut glyphs: Vec<StruckGlyph> = Vec::new();
        let mut last_marks: Option<(*const [Arc<Mark>], Option<usize>)> = None;

        for (leaf_idx, leaf) in page.leaves.iter().enumerate() {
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
            let text_white = leaf.raw.get_rgb("fillColor").is_some_and(is_near_white);

            for s_idx in 0..leaf.string_count() {
                let Some(s_rect) = leaf.bounds(s_idx).map(Bounds::in_order) else {
                    continue;
                };
                if s_rect.top < min_sy || s_rect.bottom > max_sy {
                    continue;
                }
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
                        let h = cell.height();
                        if !(5.0..=36.0).contains(&h)
                            || cell.width() <= 0.0
                            || cell.top < min_sy
                            || cell.bottom > max_sy
                        {
                            continue;
                        }
                        glyphs.push(StruckGlyph {
                            leaf_idx,
                            block_idx,
                            cell,
                            text: t.to_string(),
                            text_white,
                        });
                    }
                } else {
                    let piece: String = text(leaf, s_idx).collect();
                    let trimmed = piece.trim();
                    let h = s_rect.height();
                    if trimmed.is_empty() || !(5.0..=36.0).contains(&h) || s_rect.width() <= 0.0 {
                        continue;
                    }
                    glyphs.push(StruckGlyph {
                        leaf_idx,
                        block_idx,
                        cell: s_rect,
                        text: trimmed.to_string(),
                        text_white,
                    });
                }
            }
        }
        if glyphs.is_empty() {
            continue;
        }

        // Count how many distinct horizontal heights cross each glyph cell to reject hatched fills.
        let mut strike_heights_per_glyph: Vec<Vec<f64>> = vec![Vec::new(); glyphs.len()];
        for s in &strikes {
            for (gi, g) in glyphs.iter().enumerate() {
                if s.leaf_idx <= g.leaf_idx {
                    continue;
                }
                if is_near_white(s.rgb) && !g.text_white {
                    continue;
                }
                if s.bounds.right <= g.cell.left || s.bounds.left >= g.cell.right {
                    continue;
                }
                let frac = (s.mid_y - g.cell.bottom) / g.cell.height();
                if (MIN_FRAC_Y..=MAX_FRAC_Y).contains(&frac)
                    && s.bounds.height() <= 0.22 * g.cell.height()
                {
                    let hs = &mut strike_heights_per_glyph[gi];
                    if hs.len() < 3 && !hs.iter().any(|&y| (y - s.mid_y).abs() <= 1.0) {
                        hs.push(s.mid_y);
                    }
                }
            }
        }

        let mut hits: FastMap<usize, BlockHit> = FastMap::default();
        let mut hit_order: Vec<usize> = Vec::new();

        for s in &strikes {
            let sw = s.bounds.width();
            let mut intervals: Vec<(f64, f64)> = Vec::new();
            let mut matched: Vec<usize> = Vec::new();
            let mut min_x = f64::INFINITY;
            let mut max_x = f64::NEG_INFINITY;
            let mut max_h = 0.0f64;

            for (gi, g) in glyphs.iter().enumerate() {
                if s.leaf_idx <= g.leaf_idx || strike_heights_per_glyph[gi].len() >= 3 {
                    continue;
                }
                if is_near_white(s.rgb) && !g.text_white {
                    continue;
                }
                let ov_l = s.bounds.left.max(g.cell.left);
                let ov_r = s.bounds.right.min(g.cell.right);
                if ov_r - ov_l < 0.5 * g.cell.width().min(sw) {
                    continue;
                }
                let frac = (s.mid_y - g.cell.bottom) / g.cell.height();
                if !(MIN_FRAC_Y..=MAX_FRAC_Y).contains(&frac)
                    || s.bounds.height() > 0.22 * g.cell.height()
                {
                    continue;
                }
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
