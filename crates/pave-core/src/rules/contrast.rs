// Copyright 2026 Matias Miranda Noriega (NullPtrError)
// SPDX-License-Identifier: MPL-2.0

//! Clean-room WCAG 2.1/2.2 contrast validation (SC 1.4.3 Contrast (Minimum) AA and
//! SC 1.4.6 Contrast (Enhanced) AAA) built on `crate::render::BackdropScene`.

use crate::collector::IssueCollector;
use crate::content_model::{each_parallel, Leaf, LeafKind, PageContent, IDENTITY};
use crate::models::{Bounds, Occurrence};
use crate::pdf_utils::{get_dict, get_dict_entry};
use crate::render::{BackdropScene, SharedImageCache, TextPaintStyle};
use lopdf::{Document, ObjectId};
use std::collections::HashMap;
use std::sync::{Arc, OnceLock};

const WCAG: &[&str] = &["wcag"];

/// WCAG 2.1/2.2 SC 1.4.3 (AA) minimum contrast ratios.
const AA_NORMAL_RATIO: f64 = 4.5;
const AA_LARGE_RATIO: f64 = 3.0;

/// WCAG 2.1/2.2 SC 1.4.6 (AAA) enhanced contrast ratios.
const AAA_NORMAL_RATIO: f64 = 7.0;
const AAA_LARGE_RATIO: f64 = 4.5;

/// WCAG 2.1/2.2 large-scale text thresholds (in PDF points, 1/72 inch).
const LARGE_REGULAR_PT: f64 = 18.0;
const LARGE_BOLD_PT: f64 = 14.0;
const PT_EPSILON: f64 = 1e-2;
const RATIO_EPSILON: f64 = 1e-4;

/// Deterministic 3x3 interior sample coordinates inside a glyph cell.
/// Vertical fractions focus on the core glyph body above the baseline (avoiding false hits
/// on underlines and table borders below the baseline in the font descent band).
const SAMPLE_U: [f64; 3] = [0.25, 0.50, 0.75];
const SAMPLE_V: [f64; 3] = [0.40, 0.55, 0.70];

#[inline]
fn wcag_linearize_exact(c: f64) -> f64 {
    if c <= 0.04045 {
        c / 12.92
    } else {
        ((c + 0.055) / 1.055).powf(2.4)
    }
}

#[inline]
fn srgb_u8_linear() -> &'static [f64; 256] {
    static LUT: OnceLock<[f64; 256]> = OnceLock::new();
    LUT.get_or_init(|| std::array::from_fn(|i| wcag_linearize_exact(i as f64 / 255.0)))
}

/// Linearizes one sRGB component (`0.0..=1.0`) per WCAG 2.1/2.2 relative luminance definition
/// (using the updated `0.04045` piecewise threshold from IEC 61966-2-1 / WCAG 2.1).
#[inline]
pub fn wcag_linearize(channel: f64) -> f64 {
    let c = channel.clamp(0.0, 1.0);
    let q = (c * 255.0 + 0.5) as usize;
    if q <= 255 && (q as f64 / 255.0) == c {
        return srgb_u8_linear()[q];
    }
    wcag_linearize_exact(c)
}

/// Relative luminance `L` of an sRGB colour (`0.0..=1.0`) per WCAG 2.1/2.2.
#[inline]
pub fn wcag_luminance(rgb: [f64; 3]) -> f64 {
    0.2126 * wcag_linearize(rgb[0])
        + 0.7152 * wcag_linearize(rgb[1])
        + 0.0722 * wcag_linearize(rgb[2])
}

#[inline]
fn contrast_from_lums(la: f64, lb: f64) -> f64 {
    let (hi, lo) = if la >= lb { (la, lb) } else { (lb, la) };
    (hi + 0.05) / (lo + 0.05)
}

/// Contrast ratio `(L1 + 0.05) / (L2 + 0.05)` per WCAG 2.1/2.2 (`1.0..=21.0`).
#[inline]
pub fn wcag_contrast_ratio(a: [f64; 3], b: [f64; 3]) -> f64 {
    contrast_from_lums(wcag_luminance(a), wcag_luminance(b))
}

/// Why the contrast of a text is unknown.
const TOO_COMPLEX: &str = "Text contrast could not be fully checked: the background is too complex";
const LOST_IMAGE: &str =
    "Text contrast could not be checked: an image behind the text cannot be read";
const LOST_COLOR: &str =
    "Text contrast could not be checked: the colour of the text cannot be read";

#[derive(Default)]
struct PageContrastOutput {
    passes: usize,
    issues: Vec<(bool, Occurrence)>,
    /// Texts whose contrast is unknown, and why.
    unchecked: Vec<(&'static str, Occurrence)>,
    /// Whether the page needs too much work. What follows the last unchecked text is unknown.
    gave_up: bool,
}

impl PageContrastOutput {
    #[allow(clippy::too_many_arguments)]
    fn record(
        &mut self,
        page_number: u32,
        bounds: Option<Bounds>,
        ratio: f64,
        aa_min: f64,
        aaa_min: f64,
        large: bool,
        pt_size: f64,
    ) {
        let scale = if large { "large" } else { "normal" };
        if ratio + RATIO_EPSILON < aa_min {
            let mut occ = Occurrence::at(Some(page_number), bounds);
            occ.context = Some(format!(
                "Contrast ratio {ratio:.2}:1 (minimum {aa_min:.1}:1 for {scale} text, {pt_size:.1} pt)"
            ));
            self.issues.push((true, occ));
        } else if ratio + RATIO_EPSILON < aaa_min {
            self.passes += 1;
            let mut occ = Occurrence::at(Some(page_number), bounds);
            occ.context = Some(format!(
                "Contrast ratio {ratio:.2}:1 (enhanced {aaa_min:.1}:1 recommended for {scale} text, {pt_size:.1} pt)"
            ));
            self.issues.push((false, occ));
        } else {
            self.passes += 1;
        }
    }
}

#[cfg(not(target_arch = "wasm32"))]
fn stream_decode_weight(doc: &Document, id: ObjectId) -> usize {
    let Some(stream) = doc.get_object(id).ok().and_then(|o| o.as_stream().ok()) else {
        return 2048;
    };
    let mut mult = 1usize;
    if let Some(filter) = get_dict_entry(doc, &stream.dict, b"Filter") {
        let mut check_name = |name: &[u8]| {
            if name == b"JPXDecode" {
                mult = mult.max(4);
            } else if name == b"JBIG2Decode" {
                mult = mult.max(2);
            }
        };
        match filter {
            lopdf::Object::Name(n) => check_name(n),
            lopdf::Object::Array(arr) => {
                for item in arr {
                    if let Some(n) =
                        crate::pdf_utils::resolve(doc, item).and_then(|o| o.as_name().ok())
                    {
                        check_name(n);
                    }
                }
            }
            _ => {}
        }
    }
    stream
        .content
        .len()
        .saturating_mul(mult)
        .saturating_add(1024)
}

/// Evaluates WCAG 2.1/2.2 SC 1.4.3 (AA) and SC 1.4.6 (AAA) contrast for all visible painted
/// text runs across `pages`.
pub fn check_contrast(doc: &Document, pages: &[PageContent], collector: &mut IssueCollector) {
    let active_pages: Vec<usize> = pages
        .iter()
        .enumerate()
        .filter(|(_, p)| p.leaves.iter().any(|l| l.kind == LeafKind::Text))
        .map(|(i, _)| i)
        .collect();

    if active_pages.is_empty() {
        return;
    }

    #[cfg(not(target_arch = "wasm32"))]
    let threads = std::thread::available_parallelism()
        .map_or(1, usize::from)
        .saturating_sub(2)
        .clamp(1, 32)
        .min(active_pages.len());
    #[cfg(target_arch = "wasm32")]
    let threads = 1usize;

    // Schedule heaviest pages first (LPT), weighting unique Image XObjects by compressed
    // stream size and codec cost (JPX/JBIG2) to prevent tail stalls on multi-image pages.
    #[cfg_attr(target_arch = "wasm32", allow(unused_mut))]
    let mut order: Vec<usize> = (0..active_pages.len()).collect();
    #[cfg(not(target_arch = "wasm32"))]
    if threads > 1 {
        let mut seen_on_page: crate::fasthash::FastSet<ObjectId> = Default::default();
        let page_cost: Vec<usize> = active_pages
            .iter()
            .map(|&pi| {
                let leaves = &pages[pi].leaves;
                let mut cost = leaves.len();
                seen_on_page.clear();
                for leaf in leaves {
                    if leaf.kind != LeafKind::Image {
                        continue;
                    }
                    if let Some(id) = leaf
                        .raw
                        .get_str("objectId")
                        .and_then(crate::render::parse_object_id)
                    {
                        if seen_on_page.insert(id) {
                            cost = cost.saturating_add(stream_decode_weight(doc, id));
                        }
                    } else {
                        cost = cost.saturating_add(2048);
                    }
                }
                cost
            })
            .collect();
        order.sort_by(|&a, &b| page_cost[b].cmp(&page_cost[a]).then_with(|| a.cmp(&b)));
    }

    let shared_images = Arc::new(SharedImageCache::new());
    let weights = vec![1usize; order.len()];
    let scheduled = each_parallel(order.len(), threads, &weights, threads.max(1), &|pos| {
        let page = &pages[active_pages[order[pos]]];
        evaluate_page_contrast(doc, page, Arc::clone(&shared_images))
    });
    let mut results: Vec<Option<PageContrastOutput>> =
        (0..active_pages.len()).map(|_| None).collect();
    for (pos, res) in scheduled.into_iter().enumerate() {
        results[order[pos]] = Some(res);
    }

    for res in results.into_iter().flatten() {
        collector.record_passes_of("text-contrast", WCAG, res.passes);
        for (reason, place) in res.unchecked {
            collector.add_unchecked("text-contrast/not-checked", reason, WCAG, place);
        }
        for (is_aa_fail, occ) in res.issues {
            if is_aa_fail {
                collector.add_issue(
                    "text-contrast/below-aa",
                    "Text contrast is below the WCAG AA minimum",
                    "failed",
                    WCAG,
                    occ,
                );
            } else {
                collector.add_issue(
                    "text-contrast/below-aaa",
                    "Text contrast is below the WCAG AAA level",
                    "warning",
                    &["quality"],
                    occ,
                );
            }
        }
    }
}

fn page_text_roi(page: &PageContent, page_box: Option<Bounds>) -> Option<[f64; 4]> {
    let mut roi: Option<[f64; 4]> = None;
    let mut add = |b: Bounds| {
        let x0 = b.left.min(b.right);
        let y0 = b.bottom.min(b.top);
        let x1 = b.left.max(b.right);
        let y1 = b.bottom.max(b.top);
        if !(x1 > x0 && y1 > y0) {
            return;
        }
        roi = Some(match roi {
            None => [x0, y0, x1, y1],
            Some(cur) => [
                cur[0].min(x0),
                cur[1].min(y0),
                cur[2].max(x1),
                cur[3].max(y1),
            ],
        });
    };
    for leaf in &page.leaves {
        if leaf.kind != LeafKind::Text
            || leaf.artifact
            || leaf.raw.is_true("ocHidden")
            || leaf.raw.is_true("streamUnpainted")
            || leaf.raw.is_true("clipNull")
            || matches!(leaf.raw.get_i64("renderMode"), Some(3 | 7))
        {
            continue;
        }
        for r in leaf.rects.iter().flatten() {
            add(*r);
        }
        for g in leaf.glyph_rects.items() {
            add(*g);
        }
    }
    roi.map(|mut r| {
        if let Some(pb) = page_box {
            r[0] = r[0].max(pb.left.min(pb.right));
            r[1] = r[1].max(pb.bottom.min(pb.top));
            r[2] = r[2].min(pb.left.max(pb.right));
            r[3] = r[3].min(pb.bottom.max(pb.top));
        }
        // Small conservative padding for floating-point boundary queries.
        [r[0] - 1.0, r[1] - 1.0, r[2] + 1.0, r[3] + 1.0]
    })
}

fn evaluate_page_contrast(
    doc: &Document,
    page: &PageContent,
    shared_images: Arc<SharedImageCache>,
) -> PageContrastOutput {
    let mut out = PageContrastOutput::default();
    let first_backdrop_idx = page
        .leaves
        .iter()
        .position(|l| matches!(l.kind, LeafKind::Path | LeafKind::Image | LeafKind::Shading));
    // Construct BackdropScene lazily only if a visible text leaf actually appears after a
    // backdrop leaf, culling backdrop entries outside the page's text ROI.
    let mut scene: Option<BackdropScene<'_>> = None;
    let page_box = page.crop_box.or(page.media_box);
    let mut text_roi: Option<Option<[f64; 4]>> = None;
    let mut bold_cache: HashMap<usize, bool> = HashMap::new();
    let mut run_entries: Vec<u32> = Vec::new();
    let mut cell_entries: Vec<u32> = Vec::new();

    for (leaf_idx, leaf) in page.leaves.iter().enumerate() {
        if leaf.kind != LeafKind::Text {
            continue;
        }
        check_text_leaf(
            doc,
            page,
            &mut scene,
            &mut text_roi,
            &shared_images,
            first_backdrop_idx,
            &mut bold_cache,
            &mut run_entries,
            &mut cell_entries,
            page_box,
            leaf_idx,
            leaf,
            &mut out,
        );
        if out.gave_up {
            break;
        }
    }
    out
}

/// Tight bounding box of the 3x3 interior sample coordinates (`SAMPLE_U` x `SAMPLE_V`) inside `cell`.
#[inline]
fn cell_sample_box(cell: Bounds) -> Option<Bounds> {
    let x0 = cell.left.min(cell.right);
    let x1 = cell.left.max(cell.right);
    let y0 = cell.bottom.min(cell.top);
    let y1 = cell.bottom.max(cell.top);
    let w = x1 - x0;
    let h = y1 - y0;
    if w <= 1e-6 || h <= 1e-6 {
        return None;
    }
    Some(Bounds {
        left: x0 + w * SAMPLE_U[0],
        bottom: y0 + h * SAMPLE_V[0],
        right: x0 + w * SAMPLE_U[2],
        top: y0 + h * SAMPLE_V[2],
    })
}

/// Tight union of `cell_sample_box` across every visible non-whitespace glyph in the run.
/// Keeping the check inside the exact sampled `[0.40..0.70]` vertical core avoids false hits
/// against underlines and table-cell border rules while remaining mathematically identical to
/// evaluating every 3x3 sample point.
fn run_sample_envelope(
    page_box: Option<Bounds>,
    clip_rect: Option<[f64; 4]>,
    visible_run: Bounds,
    glyphs: Option<&[crate::text::Glyph]>,
    glyph_rects: Option<&[Bounds]>,
) -> Option<Bounds> {
    if let (Some(gs), Some(rects)) = (glyphs, glyph_rects) {
        let count = gs.len().min(rects.len());
        if count > 0 {
            let mut env: Option<Bounds> = None;
            for k in 0..count {
                if is_whitespace_glyph(gs[k].text.as_deref(), gs[k].nul) {
                    continue;
                }
                let Some(cell) = visible_intersection(rects[k], page_box, clip_rect) else {
                    continue;
                };
                let Some(sb) = cell_sample_box(cell) else {
                    continue;
                };
                env = Some(match env {
                    None => sb,
                    Some(cur) => Bounds {
                        left: cur.left.min(sb.left),
                        bottom: cur.bottom.min(sb.bottom),
                        right: cur.right.max(sb.right),
                        top: cur.top.max(sb.top),
                    },
                });
            }
            return env;
        }
    }
    cell_sample_box(visible_run)
}

#[allow(clippy::too_many_arguments)]
fn check_text_leaf<'a>(
    doc: &'a Document,
    page: &'a PageContent,
    scene_slot: &mut Option<BackdropScene<'a>>,
    text_roi: &mut Option<Option<[f64; 4]>>,
    shared_images: &Arc<SharedImageCache>,
    first_backdrop_idx: Option<usize>,
    bold_cache: &mut HashMap<usize, bool>,
    run_entries: &mut Vec<u32>,
    cell_entries: &mut Vec<u32>,
    page_box: Option<Bounds>,
    leaf_idx: usize,
    leaf: &Leaf,
    out: &mut PageContrastOutput,
) {
    // Skip non-content artifacts, hidden optional content, unpainted streams, and null clips.
    if leaf.artifact
        || leaf.raw.is_true("ocHidden")
        || leaf.raw.is_true("streamUnpainted")
        || leaf.raw.is_true("clipNull")
    {
        return;
    }

    // ISO 32000-1 Table 106 text rendering modes: 3 (invisible) and 7 (clip only) paint no ink.
    let render_mode = leaf.raw.get_i64("renderMode").unwrap_or(0);
    if matches!(render_mode, 3 | 7) {
        return;
    }

    let stroke_only = matches!(render_mode, 1 | 5);
    let fg_pattern_key = if stroke_only {
        "strokePattern"
    } else {
        "fillPattern"
    };
    let style = TextPaintStyle::from_leaf(leaf, fg_pattern_key);
    let fg_solid = if stroke_only {
        leaf.raw.get_rgb("strokeColor")
    } else {
        leaf.raw.get_rgb("fillColor")
    };
    let is_color_lost = leaf.raw.is_true("lostColor");
    if fg_solid.is_none() && !style.has_fg_pattern() && !is_color_lost {
        return;
    }

    let own_alpha = if stroke_only {
        leaf.raw.get_f64("ownStrokeAlpha").unwrap_or(1.0)
    } else {
        leaf.raw.get_f64("ownFillAlpha").unwrap_or(1.0)
    }
    .clamp(0.0, 1.0);
    let eff_alpha = if stroke_only {
        leaf.raw.get_f64("strokeAlpha").unwrap_or(own_alpha)
    } else {
        leaf.raw.get_f64("fillAlpha").unwrap_or(own_alpha)
    }
    .clamp(0.0, 1.0);

    // Zero-opacity text (such as invisible OCR layers using `0 ca` instead of `3 Tr`) paints no ink.
    if own_alpha <= 1e-6 || eff_alpha <= 1e-6 {
        return;
    }

    let pt_size = effective_font_size_pt(leaf);
    let bold = if matches!(render_mode, 2 | 6) {
        is_bold_font(doc, leaf, render_mode)
    } else {
        let font_ptr = Arc::as_ptr(&leaf.font) as usize;
        *bold_cache
            .entry(font_ptr)
            .or_insert_with(|| is_bold_font(doc, leaf, render_mode))
    };
    let large = is_large_scale(pt_size, bold);
    let aa_min = if large {
        AA_LARGE_RATIO
    } else {
        AA_NORMAL_RATIO
    };
    let aaa_min = if large {
        AAA_LARGE_RATIO
    } else {
        AAA_NORMAL_RATIO
    };
    let clip_rect = leaf.raw.get_rect("clipBounds");
    let has_clip_shapes = !leaf.clip_shapes.is_empty();
    let plain_uniform_fg = !has_clip_shapes && style.is_plain_uniform_eligible();
    // Precompute foreground luminance once per leaf when opaque normal-blend solid ink is painted.
    let fixed_fg_lum = if style.is_plain_uniform_eligible()
        && own_alpha >= 1.0 - 1e-12
        && style.blend().is_normal()
    {
        fg_solid.map(wcag_luminance)
    } else {
        None
    };

    let place = |run_idx| Occurrence::at(Some(page.page_number), leaf.reported(run_idx));
    for run_idx in 0..leaf.rects.len() {
        let Some(run_rect) = leaf.rects[run_idx] else {
            continue;
        };
        let Some(visible_run) = visible_intersection(run_rect, page_box, clip_rect) else {
            continue;
        };

        // Determine whether this run contains any visible (non-whitespace) characters.
        let glyphs = leaf.strings.get(run_idx);
        let glyph_rects = leaf.glyph_rects.get(run_idx);
        if let Some(gs) = glyphs {
            if gs.is_empty()
                || gs
                    .iter()
                    .all(|g| is_whitespace_glyph(g.text.as_deref(), g.nul))
            {
                continue;
            }
        }

        if is_color_lost {
            out.unchecked.push((LOST_COLOR, place(run_idx)));
            continue;
        }

        // Fast path: uniform solid backdrop across the exact sampled interior of the text run.
        let has_prior_backdrop = first_backdrop_idx.is_some_and(|first| first < leaf_idx);
        if !has_clip_shapes {
            if let Some(fg) = fg_solid {
                if let Some(env) =
                    run_sample_envelope(page_box, clip_rect, visible_run, glyphs, glyph_rects)
                {
                    if style.is_uniform_backdrop_eligible(env) {
                        let uniform_bg = if !has_prior_backdrop {
                            Some([1.0, 1.0, 1.0])
                        } else {
                            let scene = scene_slot.get_or_insert_with(|| {
                                let roi =
                                    *text_roi.get_or_insert_with(|| page_text_roi(page, page_box));
                                BackdropScene::new_with_cache_and_roi(
                                    doc,
                                    page,
                                    Arc::clone(shared_images),
                                    roi,
                                )
                            });
                            let uniform = scene.uniform_backdrop_for_box(leaf_idx, &style, env);
                            if scene.gave_up() {
                                out.unchecked.push((TOO_COMPLEX, place(run_idx)));
                                out.gave_up = true;
                                return;
                            }
                            if scene.missed_an_image() {
                                out.unchecked.push((LOST_IMAGE, place(run_idx)));
                                continue;
                            }
                            uniform
                        };
                        if let Some(bg) = uniform_bg {
                            let ratio = match fixed_fg_lum {
                                Some(fg_l) => contrast_from_lums(fg_l, wcag_luminance(bg)),
                                None => {
                                    let rendered_fg = style.composite_uniform(bg, fg, own_alpha);
                                    wcag_contrast_ratio(rendered_fg, bg)
                                }
                            };
                            out.record(
                                page.page_number,
                                leaf.reported(run_idx),
                                ratio,
                                aa_min,
                                aaa_min,
                                large,
                                pt_size,
                            );
                            continue;
                        }
                    }
                } else if plain_uniform_fg {
                    continue;
                }
            }
        }

        let scene = scene_slot.get_or_insert_with(|| {
            let roi = *text_roi.get_or_insert_with(|| page_text_roi(page, page_box));
            BackdropScene::new_with_cache_and_roi(doc, page, Arc::clone(shared_images), roi)
        });
        // General per-glyph body sampling path (images, gradients, partial shapes, patterns,
        // non-rectangular clips, soft masks, and transparency groups).
        scene.collect_run_entries(leaf_idx, visible_run, run_entries);
        let worst_ratio = sample_run_contrast(
            scene,
            run_entries,
            cell_entries,
            leaf_idx,
            &style,
            page_box,
            clip_rect,
            visible_run,
            glyphs,
            glyph_rects,
            fg_solid,
            own_alpha,
            has_clip_shapes,
            fixed_fg_lum,
        );
        if scene.gave_up() {
            out.unchecked.push((TOO_COMPLEX, place(run_idx)));
            out.gave_up = true;
            return;
        }
        if scene.missed_an_image() {
            out.unchecked.push((LOST_IMAGE, place(run_idx)));
            continue;
        }

        let Some(ratio) = worst_ratio else {
            continue;
        };
        out.record(
            page.page_number,
            leaf.reported(run_idx),
            ratio,
            aa_min,
            aaa_min,
            large,
            pt_size,
        );
    }
}

#[allow(clippy::too_many_arguments)]
fn sample_run_contrast(
    scene: &BackdropScene<'_>,
    run_entries: &[u32],
    cell_entries: &mut Vec<u32>,
    leaf_idx: usize,
    style: &TextPaintStyle,
    page_box: Option<Bounds>,
    clip_rect: Option<[f64; 4]>,
    visible_run: Bounds,
    glyphs: Option<&[crate::text::Glyph]>,
    glyph_rects: Option<&[Bounds]>,
    fg_solid: Option<[f64; 3]>,
    own_alpha: f64,
    has_clip_shapes: bool,
    fixed_fg_lum: Option<f64>,
) -> Option<f64> {
    let mut worst_glyph_ratio: Option<f64> = None;
    let try_cell_uniform = !has_clip_shapes && fg_solid.is_some();

    if let (Some(gs), Some(rects)) = (glyphs, glyph_rects) {
        let count = gs.len().min(rects.len());
        if count > 0 {
            let filter_cells = run_entries.len() > 8;
            for k in 0..count {
                if is_whitespace_glyph(gs[k].text.as_deref(), gs[k].nul) {
                    continue;
                }
                let Some(cell) = visible_intersection(rects[k], page_box, clip_rect) else {
                    continue;
                };
                let sb = cell_sample_box(cell);
                let active_entries: &[u32] = if filter_cells {
                    if let Some(sb) = sb {
                        scene.filter_entries_for_box(run_entries, sb, cell_entries);
                        cell_entries.as_slice()
                    } else {
                        run_entries
                    }
                } else {
                    run_entries
                };
                if try_cell_uniform {
                    if let Some(sb) = sb {
                        if let Some(bg) =
                            scene.uniform_backdrop_in_entries(active_entries, style, sb)
                        {
                            let ratio = match fixed_fg_lum {
                                Some(fg_l) => contrast_from_lums(fg_l, wcag_luminance(bg)),
                                None => {
                                    let rendered_fg =
                                        style.composite_uniform(bg, fg_solid.unwrap(), own_alpha);
                                    wcag_contrast_ratio(rendered_fg, bg)
                                }
                            };
                            worst_glyph_ratio = Some(match worst_glyph_ratio {
                                Some(prev) => prev.min(ratio),
                                None => ratio,
                            });
                            continue;
                        }
                    }
                }
                if let Some(ratio) = sample_cell_median_ratio(
                    scene,
                    active_entries,
                    leaf_idx,
                    style,
                    cell,
                    fg_solid,
                    own_alpha,
                    has_clip_shapes,
                    fixed_fg_lum,
                ) {
                    worst_glyph_ratio = Some(match worst_glyph_ratio {
                        Some(prev) => prev.min(ratio),
                        None => ratio,
                    });
                }
            }
            return worst_glyph_ratio;
        }
    }

    // Fallback when per-glyph cells are unavailable: sample across the run bounding box.
    sample_cell_median_ratio(
        scene,
        run_entries,
        leaf_idx,
        style,
        visible_run,
        fg_solid,
        own_alpha,
        has_clip_shapes,
        fixed_fg_lum,
    )
}

/// Samples a 3x3 deterministic grid over the core body of `cell` and returns the median
/// contrast ratio (filtering out 1-pixel stray edge grazes while catching dark patches,
/// gradients, and low-contrast backgrounds).
#[allow(clippy::too_many_arguments)]
fn sample_cell_median_ratio(
    scene: &BackdropScene<'_>,
    run_entries: &[u32],
    leaf_idx: usize,
    style: &TextPaintStyle,
    cell: Bounds,
    fg_solid: Option<[f64; 3]>,
    own_alpha: f64,
    has_clip_shapes: bool,
    fixed_fg_lum: Option<f64>,
) -> Option<f64> {
    let x0 = cell.left.min(cell.right);
    let x1 = cell.left.max(cell.right);
    let y0 = cell.bottom.min(cell.top);
    let y1 = cell.bottom.max(cell.top);
    let w = x1 - x0;
    let h = y1 - y0;
    if w <= 1e-6 || h <= 1e-6 {
        return None;
    }

    let mut ratios = [0.0f64; 9];
    let mut n = 0usize;
    let has_fg_pat = style.has_fg_pattern();
    for &fv in &SAMPLE_V {
        let y = y0 + h * fv;
        for &fu in &SAMPLE_U {
            let x = x0 + w * fu;
            if has_clip_shapes && !scene.inside_leaf_clip_shapes(leaf_idx, x, y) {
                continue;
            }
            let (fg, eff_own_alpha) = if has_fg_pat {
                match scene.sample_text_pattern(style, x, y) {
                    Some((rgb, pat_a)) => (rgb, (own_alpha * pat_a).clamp(0.0, 1.0)),
                    None => continue,
                }
            } else {
                match fg_solid {
                    Some(rgb) => (rgb, own_alpha),
                    None => continue,
                }
            };
            let (bg, rendered_fg) = scene.sample_backdrop_and_text_in_entries(
                run_entries,
                style,
                fg,
                eff_own_alpha,
                x,
                y,
            );
            ratios[n] = match fixed_fg_lum {
                Some(fg_l) => contrast_from_lums(fg_l, wcag_luminance(bg)),
                None => wcag_contrast_ratio(rendered_fg, bg),
            };
            n += 1;
        }
    }
    if n == 0 {
        return None;
    }
    let slice = &mut ratios[..n];
    slice.sort_by(|a, b| a.total_cmp(b));
    Some(slice[n / 2])
}

/// Returns whether a decoded glyph represents invisible whitespace or NUL.
fn is_whitespace_glyph(text: Option<&str>, nul: bool) -> bool {
    if nul {
        return true;
    }
    match text {
        Some(t) => t.chars().all(|c| {
            c == '\0' || c.is_whitespace() || matches!(c, '\u{200B}' | '\u{FEFF}' | '\u{00AD}')
        }),
        // Unmapped non-NUL glyph still draws visible ink.
        None => false,
    }
}

/// Effective rendered font size in PDF points (1/72 inch) from `Tf * Tm * CTM` (ISO 32000-1, 9.4.4).
pub fn effective_font_size_pt(leaf: &Leaf) -> f64 {
    let font_size = leaf.raw.get_f64("fontSize").unwrap_or(12.0).abs();
    let ctm = leaf.raw.get_mat("ctm").unwrap_or(IDENTITY);
    let tm = leaf.raw.get_mat("textMatrix").unwrap_or(IDENTITY);
    let m = [
        ctm[0] * tm[0] + ctm[2] * tm[1],
        ctm[1] * tm[0] + ctm[3] * tm[1],
        ctm[0] * tm[2] + ctm[2] * tm[3],
        ctm[1] * tm[2] + ctm[3] * tm[3],
        ctm[0] * tm[4] + ctm[2] * tm[5] + ctm[4],
        ctm[1] * tm[4] + ctm[3] * tm[5] + ctm[5],
    ];
    let scale_y = m[2].hypot(m[3]);
    let scale_x = m[0].hypot(m[1]);
    let scale = if scale_y > 1e-9 { scale_y } else { scale_x };
    font_size * scale
}

/// WCAG 2.1/2.2 large-scale text classification: `>= 18 pt` regular or `>= 14 pt` bold.
#[inline]
pub fn is_large_scale(pt_size: f64, bold: bool) -> bool {
    if bold {
        pt_size + PT_EPSILON >= LARGE_BOLD_PT
    } else {
        pt_size + PT_EPSILON >= LARGE_REGULAR_PT
    }
}

/// Detects bold font weight (>= 700) from PDF `FontDescriptor` entries (`/FontWeight`,
/// `/Flags` bit 19 `ForceBold`), font names, and fill+stroke faux bold (`Tr` 2 or 6).
fn is_bold_font(doc: &Document, leaf: &Leaf, render_mode: i64) -> bool {
    if leaf.font["fontWeight"].as_f64().is_some_and(|w| w >= 700.0) {
        return true;
    }
    if let Some(desc_id) = leaf.font["fontDescriptorObjectId"]
        .as_str()
        .and_then(parse_object_id)
    {
        if let Some(desc) = doc.get_object(desc_id).ok().and_then(|o| get_dict(doc, o)) {
            // ISO 32000-1 Table 123: bit 19 (1 << 18) is ForceBold.
            let flags = get_dict_entry(doc, desc, b"Flags")
                .and_then(|o| o.as_i64().ok())
                .unwrap_or(0);
            if flags & (1 << 18) != 0 {
                return true;
            }
        }
    }
    for key in ["baseFontName", "descendantBaseFontName", "fontName"] {
        if let Some(name) = leaf.font[key].as_str() {
            if font_name_indicates_bold(name) {
                return true;
            }
        }
    }
    // Faux bold: fill+stroke (`2 Tr` / `6 Tr`) with visible matching stroke colour.
    if matches!(render_mode, 2 | 6) {
        if let (Some(f), Some(s)) = (
            leaf.raw.get_rgb("fillColor"),
            leaf.raw.get_rgb("strokeColor"),
        ) {
            let same = (0..3).all(|i| (f[i] - s[i]).abs() < 0.05);
            let lw = leaf.raw.get_f64("lineWidth").unwrap_or(0.0);
            if same && lw > 0.1 {
                return true;
            }
        }
    }
    false
}

/// Inspects a PDF PostScript/TrueType font name (stripping any 6-letter subset prefix)
/// for bold/heavy/black weight tokens at delimiter or CamelCase word boundaries.
pub fn font_name_indicates_bold(raw_name: &str) -> bool {
    // Strip 6-uppercase-letter subset tag (`ABCDEF+FontName`).
    let name = match raw_name.split_once('+') {
        Some((prefix, rest))
            if prefix.len() == 6 && prefix.bytes().all(|b| b.is_ascii_uppercase()) =>
        {
            rest
        }
        _ => raw_name,
    };
    let is_bold_token = |word: &str, idx: usize| -> bool {
        if word.eq_ignore_ascii_case("bold")
            || word.eq_ignore_ascii_case("black")
            || word.eq_ignore_ascii_case("heavy")
            || word.eq_ignore_ascii_case("ultrabold")
            || word.eq_ignore_ascii_case("extrabold")
            || word.eq_ignore_ascii_case("demibold")
            || word.eq_ignore_ascii_case("semibold")
            || word.eq_ignore_ascii_case("bolditalic")
            || word.eq_ignore_ascii_case("boldoblique")
        {
            return true;
        }
        idx > 0
            && (word.eq_ignore_ascii_case("b")
                || word.eq_ignore_ascii_case("bd")
                || word.eq_ignore_ascii_case("blk")
                || word.eq_ignore_ascii_case("hv")
                || word.eq_ignore_ascii_case("demi")
                || word.eq_ignore_ascii_case("semi")
                || word.eq_ignore_ascii_case("sb"))
    };
    // Split into words on delimiters and CamelCase boundaries without allocating.
    let mut word_start: Option<usize> = None;
    let mut word_idx = 0usize;
    let mut prev_lower = false;
    for (byte_idx, ch) in name.char_indices() {
        if matches!(ch, '-' | '_' | ',' | ' ' | '.') {
            if let Some(start) = word_start.take() {
                if is_bold_token(&name[start..byte_idx], word_idx) {
                    return true;
                }
                word_idx += 1;
            }
            prev_lower = false;
        } else {
            if prev_lower && ch.is_ascii_uppercase() {
                if let Some(start) = word_start.replace(byte_idx) {
                    if is_bold_token(&name[start..byte_idx], word_idx) {
                        return true;
                    }
                    word_idx += 1;
                }
            } else if word_start.is_none() {
                word_start = Some(byte_idx);
            }
            prev_lower = ch.is_ascii_lowercase();
        }
    }
    if let Some(start) = word_start {
        if is_bold_token(&name[start..], word_idx) {
            return true;
        }
    }
    false
}

fn visible_intersection(
    rect: Bounds,
    page_box: Option<Bounds>,
    clip_rect: Option<[f64; 4]>,
) -> Option<Bounds> {
    let mut x0 = rect.left.min(rect.right);
    let mut y0 = rect.bottom.min(rect.top);
    let mut x1 = rect.left.max(rect.right);
    let mut y1 = rect.bottom.max(rect.top);
    if let Some(p) = page_box {
        x0 = x0.max(p.left.min(p.right));
        y0 = y0.max(p.bottom.min(p.top));
        x1 = x1.min(p.left.max(p.right));
        y1 = y1.min(p.bottom.max(p.top));
    }
    if let Some(c) = clip_rect {
        x0 = x0.max(c[0]);
        y0 = y0.max(c[1]);
        x1 = x1.min(c[2]);
        y1 = y1.min(c[3]);
    }
    (x1 > x0 && y1 > y0).then(|| Bounds::new(x0, y0, x1, y1))
}

fn parse_object_id(s: &str) -> Option<ObjectId> {
    let (num, gen) = s.split_once(':')?;
    Some((num.parse().ok()?, gen.parse().ok()?))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wcag_luminance_and_contrast_endpoints() {
        assert!((wcag_luminance([0.0, 0.0, 0.0])).abs() < 1e-12);
        assert!((wcag_luminance([1.0, 1.0, 1.0]) - 1.0).abs() < 1e-12);
        assert!((wcag_contrast_ratio([0.0, 0.0, 0.0], [1.0, 1.0, 1.0]) - 21.0).abs() < 1e-9);
        assert!((wcag_contrast_ratio([0.5, 0.5, 0.5], [0.5, 0.5, 0.5]) - 1.0).abs() < 1e-9);

        // #767676 on #FFFFFF is the canonical WCAG AA 4.54:1 threshold gray.
        let gray_aa = [0x76 as f64 / 255.0; 3];
        let r_aa = wcag_contrast_ratio(gray_aa, [1.0; 3]);
        assert!((4.5..4.6).contains(&r_aa), "expected ~4.54, got {r_aa}");

        // #777777 on #FFFFFF is 4.48:1 (fails AA normal, passes AA large).
        let gray_fail = [0x77 as f64 / 255.0; 3];
        let r_fail = wcag_contrast_ratio(gray_fail, [1.0; 3]);
        assert!(r_fail > 4.4 && r_fail < 4.5, "expected ~4.48, got {r_fail}");

        // #595959 on #FFFFFF is 7.00:1 (passes AAA normal).
        let gray_aaa = [0x59 as f64 / 255.0; 3];
        let r_aaa = wcag_contrast_ratio(gray_aaa, [1.0; 3]);
        assert!(r_aaa >= 7.0, "expected >= 7.0, got {r_aaa}");
    }

    #[test]
    fn large_scale_and_bold_detection() {
        assert!(!is_large_scale(12.0, false));
        assert!(!is_large_scale(17.9, false));
        assert!(is_large_scale(18.0, false));
        assert!(!is_large_scale(13.9, true));
        assert!(is_large_scale(14.0, true));

        assert!(font_name_indicates_bold("ABCDEF+Helvetica-Bold"));
        assert!(font_name_indicates_bold("ArialMT-Black"));
        assert!(font_name_indicates_bold("Times-BD"));
        assert!(!font_name_indicates_bold("ABCDEF+Helvetica"));
        assert!(!font_name_indicates_bold("CoboldRegular"));
    }
}
