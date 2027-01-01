// Copyright 2026 Matias Miranda Noriega (NullPtrError)
// SPDX-License-Identifier: MPL-2.0

//! `reading-order` (ISO 14289-1, 7.2; WCAG 2.2, 1.3.2): a screen reader reads the texts of a page in
//! the order of their tags. If that mostly leads up the page, it is likely to be wrong. Columns,
//! margins and boxes give a page more than one good order, so this only asks for a look.

use crate::collector::IssueCollector;
use crate::content_model::{union, union_all, LeafKind, PageContent};
use crate::context::ValidationContext;
use crate::fasthash::{FastMap, FastSet};
use crate::models::{quoted, Bounds, Occurrence};
use crate::pdf_utils::{get_dict_entry, get_rect_resolved, get_str, inherited_field_entry};
use crate::rules::annotations::{is_type, shown_on_page, widget_name};
use crate::rules::artifacted::text;
use crate::rules::contrast::effective_font_size_pt;
use crate::rules::lists::start_of_text;
use crate::rules::paragraphs::is_from_right;
use crate::structure_model::{ContentRef, Element, Kid, StructureModel};

const WCAG: &[&str] = &["wcag"];
/// How many steps have to go up. One is common: a footer can come first.
const LEAST: usize = 2;
/// How many blocks before a block are looked at for the one that is above or below it.
const BEFORE: usize = 8;
/// Maximum display length for field and label snippets in form reading-order contexts.
const LABEL_SNIPPET_CHARS: usize = 40;
/// Field flag bit for a push button (ISO 32000-1, Table 226, bit 17).
const PUSH_BUTTON: i64 = 1 << 16;

/// The text that one paragraph, heading or the like has in one place of a page.
struct Block {
    element: usize,
    /// As a reader sees the page, which can be turned
    bounds: Bounds,
    last_line: Bounds,
    /// In the space of the page
    place: Bounds,
    is_rtl: bool,
}

/// The way from one block to a later one that is above or below it.
#[derive(Clone, Copy, PartialEq)]
enum Step {
    Up,
    Down,
}

pub fn check_reading_order(
    ctx: &ValidationContext,
    model: &StructureModel,
    pages: &[PageContent],
    collector: &mut IssueCollector,
) {
    // The clause about the order of the tags is one of PDF/UA-1.
    let standards: &[&str] = if ctx.part == 1 {
        &["pdfua", "wcag"]
    } else {
        WCAG
    };
    for (page, blocks) in pages.iter().zip(blocks(model, pages)) {
        for (at, side) in blocks.iter().enumerate() {
            if let Some(beside) = late_sidebar(model, &blocks, at) {
                let start = start_of_text(model, beside.element, pages, 32);
                let context = format!(
                    "The text in the margin lines up with the paragraph starting {}",
                    quoted(start.trim())
                );
                let place = Occurrence::at(Some(page.page_number), Some(side.place))
                    .in_element(side.element);
                collector.add_issue(
                    "reading-order/sidebar",
                    "Text in the margin is read between later paragraphs",
                    "warning",
                    &["quality"],
                    place.about(context),
                );
            } else if let Some((before, after)) = interrupting_side_box(model, &blocks, at) {
                let a = start_of_text(model, before.element, pages, 32);
                let b = start_of_text(model, after.element, pages, 32);
                let context = format!(
                    "The side box is read between consecutive lines {} and {}",
                    quoted(a.trim()),
                    quoted(b.trim())
                );
                let place = Occurrence::at(Some(page.page_number), Some(side.place))
                    .in_element(side.element);
                collector.add_issue(
                    "reading-order/sidebar",
                    "Text in the margin is read between later paragraphs",
                    "warning",
                    &["quality"],
                    place.about(context),
                );
            }
        }
        check_row_blocks_reading_order(model, page, pages, &blocks, standards, collector);
        check_paired_columns_reading_order(model, page, pages, &blocks, standards, collector);
        check_line_interrupted_reading_order(model, page, pages, &blocks, standards, collector);
        let steps = steps(&blocks);
        let up = || steps.iter().filter(|(_, _, step)| *step == Step::Up);
        let count = up().count();
        let wrong = up().next().filter(|_| {
            count >= LEAST
                && 2 * count >= steps.len()
                && !is_diagram_identifier_page(model, page, pages, &blocks, &steps)
        });
        let Some((from, to, _)) = wrong else {
            collector.record_passes_of("reading-order", standards, usize::from(!steps.is_empty()));
            continue;
        };
        let [from, to] = [from, to].map(|&at| &blocks[at]);
        let start = |block: &Block| quoted(start_of_text(model, block.element, pages, 40).trim());
        let context = format!(
            "{count} of {} steps lead up the page, the first from {} to {}",
            steps.len(),
            start(from),
            start(to)
        );
        let place = Occurrence::at(Some(page.page_number), Some(to.place)).in_element(to.element);
        collector.add_issue(
            "reading-order/upwards",
            "The tags of a page mostly lead from the bottom to the top; a person has to check the reading order",
            "warning",
            standards,
            place.about(context),
        );
    }
    check_form_reading_order(ctx, model, pages, standards, collector);
    check_table_reading_order(model, pages, standards, collector);
    check_list_reading_order(model, pages, standards, collector);
    check_figure_between_headings(model, pages, standards, collector);
    check_image_paragraphs_reading_order(model, pages, standards, collector);
    check_labels_before_values_reading_order(model, pages, standards, collector);
}

/// Checks single non-`P` container elements (such as CAD/drawing title blocks or form header boxes
/// tagged in a single `Part`/`Sect`/`Div`) where five or more small uppercase field labels across
/// at least four distinct vertical rows are all read before any of their corresponding larger
/// adjacent/below values (ISO 14289-1, 7.2; WCAG 2.2, 1.3.2).
#[inline(never)]
fn check_labels_before_values_reading_order(
    model: &StructureModel,
    pages: &[PageContent],
    standards: &[&str],
    collector: &mut IssueCollector,
) {
    struct TextRun {
        order: usize,
        bounds: Bounds,
        place: Bounds,
        fs: f64,
        text: String,
    }

    // Fast zero-allocation pre-pass: a qualifying container needs at least 10 text runs and at
    // least 5 small labels (`fs <= 8.5`). Since merged runs <= raw text strings, counting strings
    // without allocating text or transforming bounds filters out >99% of containers cheaply.
    let mut counts: FastMap<(usize, usize), (u32, u32)> = FastMap::default();
    each_sequence(model, pages, |page_idx, leaves, element| {
        if model.elements[element].mapped == "P" {
            return;
        }
        let page = &pages[page_idx];
        let mut total = 0u32;
        let mut small = 0u32;
        for &li in leaves {
            let leaf = &page.leaves[li];
            if leaf.kind != LeafKind::Text || leaf.artifact || leaf.invisible {
                continue;
            }
            let sc = leaf.string_count();
            if sc == 0 {
                continue;
            }
            let fs = effective_font_size_pt(leaf);
            if !fs.is_finite() || fs < 3.0 {
                continue;
            }
            let sc = sc as u32;
            total = total.saturating_add(sc);
            if fs <= 8.5 {
                small = small.saturating_add(sc);
            }
        }
        if total > 0 {
            let entry = counts.entry((page_idx, element)).or_insert((0, 0));
            entry.0 = entry.0.saturating_add(total);
            entry.1 = entry.1.saturating_add(small);
        }
    });
    let eligible: FastSet<(usize, usize)> = counts
        .into_iter()
        .filter_map(|(k, (total, small))| (total >= 10 && small >= 5).then_some(k))
        .collect();
    if eligible.is_empty() {
        return;
    }

    let mut per_owner: FastMap<(usize, usize), Vec<TextRun>> = FastMap::default();
    let mut seq_order = 0usize;
    let mut raw_buf = String::new();
    each_sequence(model, pages, |page_idx, leaves, element| {
        if !eligible.contains(&(page_idx, element)) {
            return;
        }
        let page = &pages[page_idx];
        let rot = page.rotation;
        let runs = per_owner.entry((page_idx, element)).or_default();
        for &li in leaves {
            let leaf = &page.leaves[li];
            if leaf.kind != LeafKind::Text || leaf.artifact || leaf.invisible {
                continue;
            }
            let fs = effective_font_size_pt(leaf);
            if !fs.is_finite() || fs < 3.0 {
                continue;
            }
            for s in 0..leaf.string_count() {
                let Some(place) = leaf.bounds(s).map(Bounds::in_order) else {
                    continue;
                };
                if !place.is_finite() {
                    continue;
                }
                raw_buf.clear();
                for piece in text(leaf, s) {
                    raw_buf.push_str(piece);
                }
                let trimmed = raw_buf.trim();
                if trimmed.is_empty() {
                    continue;
                }
                let bounds = turned(&place, rot);
                // Merge immediately adjacent pieces on the same line & font size.
                let merged = runs.last_mut().filter(|prev| {
                    (prev.fs - fs).abs() <= 0.35
                        && (prev.bounds.bottom - bounds.bottom).abs() <= 0.4 * fs
                        && bounds.left >= prev.bounds.right - 0.3 * fs
                        && bounds.left - prev.bounds.right <= 0.8 * fs
                });
                if let Some(prev) = merged {
                    if bounds.left - prev.bounds.right > 0.15 * fs
                        && !prev.text.ends_with(' ')
                        && !trimmed.starts_with(' ')
                    {
                        prev.text.push(' ');
                    }
                    prev.text.push_str(trimmed);
                    prev.bounds = union(Some(prev.bounds), bounds).unwrap_or(prev.bounds);
                    prev.place = union(Some(prev.place), place).unwrap_or(prev.place);
                } else {
                    runs.push(TextRun {
                        order: seq_order,
                        bounds,
                        place,
                        fs,
                        text: trimmed.to_string(),
                    });
                    seq_order += 1;
                }
            }
        }
    });

    let is_small_label = |r: &TextRun| -> bool {
        if r.fs > 8.5 {
            return false;
        }
        let non_ws = r.text.chars().filter(|c| !c.is_whitespace()).count();
        if !(2..=22).contains(&non_ws) || r.text.split_whitespace().count() > 3 {
            return false;
        }
        if r.text.ends_with([',', ';', '?', '!']) {
            return false;
        }
        let mut letters = 0usize;
        let mut upper = 0usize;
        for c in r.text.chars() {
            if c.is_alphabetic() {
                letters += 1;
                if c.is_uppercase() {
                    upper += 1;
                }
            }
        }
        letters >= 2 && upper * 4 >= letters * 3
    };

    let mut keys: Vec<(usize, usize)> = per_owner
        .iter()
        .filter(|(_, v)| v.len() >= 10)
        .map(|(&k, _)| k)
        .collect();
    keys.sort_unstable();

    for key @ (page_idx, element) in keys {
        let Some(runs) = per_owner.get(&key) else {
            continue;
        };
        let label_indices: Vec<usize> = runs
            .iter()
            .enumerate()
            .filter(|(_, r)| is_small_label(r))
            .map(|(i, _)| i)
            .collect();
        if label_indices.len() < 5 {
            continue;
        }
        // Build candidate (label, value) pairs where value is clearly larger and placed
        // immediately below or immediately to the right of the label, and read later.
        let mut candidates: Vec<(f64, usize, usize)> = Vec::new();
        for &li in &label_indices {
            let l = &runs[li];
            for (vi, v) in runs.iter().enumerate() {
                if v.order <= l.order || v.fs < 1.2 * l.fs {
                    continue;
                }
                let v_non_ws = v.text.chars().filter(|c| !c.is_whitespace()).count();
                if v_non_ws < 2 || !v.text.chars().any(char::is_alphanumeric) {
                    continue;
                }
                let v_h = v.fs.max(8.0);
                // Directly below label:
                let dy_below = l.bounds.bottom - v.bounds.top;
                let below = (-1.0..=3.5 * v_h).contains(&dy_below)
                    && (v.bounds.left - l.bounds.left).abs() <= 35.0
                    && v.bounds.left < l.bounds.right + 35.0
                    && l.bounds.left < v.bounds.right + 10.0;
                // Immediately to the right of label on the same vertical band:
                let dx_right = v.bounds.left - l.bounds.right;
                let l_mid = 0.5 * (l.bounds.bottom + l.bounds.top);
                let v_mid = 0.5 * (v.bounds.bottom + v.bounds.top);
                let right = (-1.0..=50.0).contains(&dx_right) && (l_mid - v_mid).abs() <= 0.8 * v_h;
                if below || right {
                    let dist = if below {
                        dy_below.max(0.0) + 0.5 * (v.bounds.left - l.bounds.left).abs()
                    } else {
                        dx_right.max(0.0) + 2.0 * (l_mid - v_mid).abs()
                    };
                    candidates.push((dist, li, vi));
                }
            }
        }
        if candidates.len() < 5 {
            continue;
        }
        crate::fasthash::shell_sort_by(&mut candidates, |a, b| {
            a.0.total_cmp(&b.0)
                .then_with(|| a.1.cmp(&b.1))
                .then_with(|| a.2.cmp(&b.2))
        });
        // Greedy 1-to-1 nearest match.
        let mut used_l: FastSet<usize> = FastSet::default();
        let mut used_v: FastSet<usize> = FastSet::default();
        let mut pairs: Vec<(usize, usize)> = Vec::new();
        for (_, li, vi) in candidates {
            if used_l.insert(li) && used_v.insert(vi) {
                pairs.push((li, vi));
            }
        }
        if pairs.len() < 5 {
            continue;
        }
        // Cluster pairs into spatially compact boxes (<= 320 x 480 pt) with matching label font size.
        let mut visited = vec![false; pairs.len()];
        for start in 0..pairs.len() {
            if visited[start] {
                continue;
            }
            let base_fs = runs[pairs[start].0].fs;
            let mut cluster = vec![start];
            visited[start] = true;
            let mut ci = 0;
            while ci < cluster.len() {
                let (la, va) = pairs[cluster[ci]];
                let ba = union(Some(runs[la].bounds), runs[va].bounds).unwrap();
                for other in 0..pairs.len() {
                    if visited[other] {
                        continue;
                    }
                    let (lb, vb) = pairs[other];
                    if (runs[lb].fs - base_fs).abs() > 0.5 {
                        continue;
                    }
                    let bb = union(Some(runs[lb].bounds), runs[vb].bounds).unwrap();
                    let dx = (ba.left - bb.right).max(bb.left - ba.right).max(0.0);
                    let dy = (ba.bottom - bb.top).max(bb.bottom - ba.top).max(0.0);
                    if dx <= 120.0 && dy <= 90.0 {
                        visited[other] = true;
                        cluster.push(other);
                    }
                }
                ci += 1;
            }
            if cluster.len() < 5 {
                continue;
            }
            let mut cluster_pairs: Vec<(usize, usize)> =
                cluster.into_iter().map(|idx| pairs[idx]).collect();
            // Keep maximal subset where every label is read strictly before every value:
            // sort by label order and check if the full cluster has max(label.order) < min(val.order).
            let max_l = cluster_pairs
                .iter()
                .map(|&(li, _)| runs[li].order)
                .max()
                .unwrap();
            let min_v = cluster_pairs
                .iter()
                .map(|&(_, vi)| runs[vi].order)
                .min()
                .unwrap();
            if max_l >= min_v {
                continue;
            }
            let mut box_bounds: Option<Bounds> = None;
            let mut place_bounds: Option<Bounds> = None;
            let mut ys: Vec<f64> = Vec::with_capacity(cluster_pairs.len());
            for &(li, vi) in &cluster_pairs {
                box_bounds = union(box_bounds, runs[li].bounds);
                box_bounds = union(box_bounds, runs[vi].bounds);
                place_bounds = union(place_bounds, runs[li].place);
                place_bounds = union(place_bounds, runs[vi].place);
                ys.push(0.5 * (runs[li].bounds.bottom + runs[li].bounds.top));
            }
            let Some(bb) = box_bounds else { continue };
            if bb.width() > 320.0 || bb.height() > 480.0 {
                continue;
            }
            crate::fasthash::shell_sort_by(&mut ys, |a, b| a.total_cmp(b));
            let mut distinct_rows = 0usize;
            let mut prev_y = f64::NEG_INFINITY;
            for y in ys {
                if y - prev_y >= 6.0 {
                    distinct_rows += 1;
                    prev_y = y;
                }
            }
            if distinct_rows < 4 {
                continue;
            }
            cluster_pairs.sort_by_key(|&(li, _)| runs[li].order);
            let first_l = &runs[cluster_pairs[0].0].text;
            cluster_pairs.sort_by_key(|&(_, vi)| runs[vi].order);
            let first_v = &runs[cluster_pairs[0].1].text;
            let count = cluster_pairs.len();
            let place =
                Occurrence::at(Some(pages[page_idx].page_number), place_bounds).in_element(element);
            collector.add_issue(
                "reading-order/labels-before-values",
                "Field labels are all read before their values; a person has to check the reading order",
                "warning",
                standards,
                place.about(format!(
                    "{count} field labels (starting with {}) are all read before their values (starting with {})",
                    quoted(first_l),
                    quoted(first_v)
                )),
            );
        }
    }
}

/// Checks consecutive sibling `P` elements whose visible content is solely small single-line
/// rasterized text images (not `Figure` elements) aligned in one vertical column on a single page,
/// warning when their tag order jumps mostly from the bottom to the top (ISO 14289-1, 7.2;
/// WCAG 2.2, 1.3.2).
#[inline(never)]
fn check_image_paragraphs_reading_order(
    model: &StructureModel,
    pages: &[PageContent],
    standards: &[&str],
    collector: &mut IssueCollector,
) {
    struct ImgPara {
        element: usize,
        page: u32,
        bounds: Bounds,
        place: Bounds,
    }

    let mut page_by_num: FastMap<u32, &PageContent> = FastMap::default();
    for page in pages {
        page_by_num.insert(page.page_number, page);
    }

    let extract = |mut idx: usize| -> Option<ImgPara> {
        // Unwrap single-child grouping containers (for example `Textbox (= Sect) -> P`).
        let mut depth = 0usize;
        while matches!(
            model.elements[idx].mapped.as_str(),
            "Sect" | "Div" | "Part" | "Art" | "NonStruct"
        ) && model.elements[idx].content.is_empty()
            && depth < 4
        {
            let mut kids = model.kid_elements(idx);
            let only = kids.next()?;
            if kids.next().is_some() {
                return None;
            }
            idx = only;
            depth += 1;
        }
        let el = &model.elements[idx];
        if el.mapped != "P" {
            return None;
        }
        if model.ancestors(idx).any(|a| {
            matches!(
                model.elements[a].mapped.as_str(),
                "Artifact" | "Figure" | "Formula" | "Table" | "Note" | "FENote"
            )
        }) {
            return None;
        }
        let mut stack = vec![idx];
        let mut pg_num: Option<u32> = None;
        let mut img_bounds: Option<Bounds> = None;
        let mut img_count = 0usize;
        while let Some(cur) = stack.pop() {
            let cur_el = &model.elements[cur];
            if matches!(cur_el.mapped.as_str(), "Figure" | "Formula" | "Table") {
                return None;
            }
            for content in &cur_el.content {
                let ContentRef::Mcid {
                    page: Some(pg),
                    stream,
                    mcid,
                    ..
                } = *content
                else {
                    return None;
                };
                if pg_num.is_some_and(|p| p != pg) {
                    return None;
                }
                pg_num = Some(pg);
                let page = page_by_num.get(&pg)?;
                let Some(leaves) = page.sequence_leaves(stream, mcid) else {
                    continue;
                };
                for &li in leaves {
                    let leaf = &page.leaves[li];
                    if leaf.artifact {
                        continue;
                    }
                    match leaf.kind {
                        LeafKind::Text => return None,
                        LeafKind::Image => {
                            let b = leaf.union()?.in_order();
                            img_bounds = union(img_bounds, b);
                            img_count += 1;
                        }
                        LeafKind::Path | LeafKind::Shading | LeafKind::Form => {}
                    }
                }
            }
            stack.extend(model.kid_elements(cur));
        }
        let (page, place) = (pg_num?, img_bounds?);
        if img_count == 0 {
            return None;
        }
        let rot = page_by_num.get(&page)?.rotation;
        let bounds = turned(&place, rot);
        if !(6.0..=28.0).contains(&bounds.height()) || bounds.width() < 20.0 {
            return None;
        }
        Some(ImgPara {
            element: idx,
            page,
            bounds,
            place,
        })
    };

    for (parent_idx, parent) in model.elements.iter().enumerate() {
        if matches!(
            parent.mapped.as_str(),
            "Artifact" | "Figure" | "Formula" | "Table"
        ) {
            continue;
        }
        let kids: Vec<usize> = model.kid_elements(parent_idx).collect();
        if kids.len() < 4 {
            continue;
        }
        let mut run: Vec<ImgPara> = Vec::new();
        let flush = |run: &mut Vec<ImgPara>, collector: &mut IssueCollector| {
            if run.len() >= 4 {
                // Split into maximal x-aligned vertical column runs.
                let mut start = 0usize;
                while start < run.len() {
                    let mut end = start + 1;
                    while end < run.len() {
                        let same_page = run[end].page == run[start].page;
                        let same_col =
                            (run[end].bounds.left - run[start].bounds.left).abs() <= 12.0;
                        let disjoint = (start..end).all(|i| {
                            run[i].bounds.bottom >= run[end].bounds.top - 1.0
                                || run[end].bounds.bottom >= run[i].bounds.top - 1.0
                        });
                        if same_page && same_col && disjoint {
                            end += 1;
                        } else {
                            break;
                        }
                    }
                    let slice = &run[start..end];
                    if slice.len() >= 4 {
                        let steps = slice.len() - 1;
                        let mut up_count = 0usize;
                        let mut first_up: Option<usize> = None;
                        for i in 1..slice.len() {
                            if slice[i].bounds.bottom >= slice[i - 1].bounds.top - 1.0 {
                                up_count += 1;
                                if first_up.is_none() {
                                    first_up = Some(i);
                                }
                            }
                        }
                        if up_count >= 3 && 2 * up_count >= steps {
                            let target = &slice[first_up.unwrap_or(1)];
                            let all_place = slice.iter().fold(target.place, |acc, p| {
                                union(Some(acc), p.place).unwrap_or(acc)
                            });
                            collector.add_issue(
                                "reading-order/upwards",
                                "The tags of a page mostly lead from the bottom to the top; a person has to check the reading order",
                                "warning",
                                standards,
                                Occurrence::at(Some(target.page), Some(all_place))
                                    .in_element(target.element)
                                    .about(format!(
                                        "{up_count} of {steps} stacked image-text paragraphs lead up the page"
                                    )),
                            );
                        }
                    }
                    start = end;
                }
            }
            run.clear();
        };

        for kid in kids {
            if let Some(ip) = extract(kid) {
                run.push(ip);
            } else {
                flush(&mut run, collector);
            }
        }
        flush(&mut run, collector);
    }
}

/// Returns true when every tagged block on `page` is a short single-token technical identifier
/// (no whitespace, `<= 24` chars) alongside vector drawings and every block participating in
/// vertical `steps` (plus at least half of all blocks) contains an underscore (`_`), as in
/// diagram region labels (`ellipse_in`, `st_1_out`, `shape_in`) that have no prose reading order.
fn is_diagram_identifier_page(
    model: &StructureModel,
    page: &PageContent,
    pages: &[PageContent],
    blocks: &[Block],
    steps: &[(usize, usize, Step)],
) -> bool {
    if blocks.is_empty()
        || steps.is_empty()
        || !page.leaves.iter().any(|l| l.kind == LeafKind::Path)
    {
        return false;
    }
    let mut has_underscore: Vec<bool> = Vec::with_capacity(blocks.len());
    let mut underscore_count = 0usize;
    for b in blocks {
        let raw = start_of_text(model, b.element, pages, 48);
        let t = raw.trim();
        if t.is_empty() || t.chars().count() > 24 || t.chars().any(char::is_whitespace) {
            return false;
        }
        let u = t.contains('_');
        if u {
            underscore_count += 1;
        }
        has_underscore.push(u);
    }
    underscore_count * 2 >= blocks.len()
        && steps
            .iter()
            .all(|&(from, to, _)| has_underscore[from] && has_underscore[to])
}

/// Warns when a substantial `Figure` visually sits between two tagged headings (`H_before` above
/// it and `H_after` below it in the same horizontal column on the same page), yet is tagged after
/// `H_after` and its following section content (ISO 14289-1, 7.2; WCAG 2.2, 1.3.2).
#[inline(never)]
fn check_figure_between_headings(
    model: &StructureModel,
    pages: &[PageContent],
    standards: &[&str],
    collector: &mut IssueCollector,
) {
    struct Entry {
        idx: usize,
        tb: Bounds,
        place: Bounds,
    }

    let is_heading_role = |r: &str| {
        r == "H" || (r.starts_with('H') && r.len() == 2 && r.as_bytes()[1].is_ascii_digit())
    };
    let inside_excluded = |idx: usize| {
        model.ancestors(idx).any(|a| {
            matches!(
                model.elements[a].mapped.as_str(),
                "Artifact" | "Table" | "Note" | "FENote" | "Figure"
            )
        })
    };

    // Group headings, figures, and body blocks per page in structure tree (pre-order) sequence.
    let mut page_headings: FastMap<u32, Vec<Entry>> = FastMap::default();
    let mut page_figures: FastMap<u32, Vec<Entry>> = FastMap::default();
    let mut page_bodies: FastMap<u32, Vec<(usize, Bounds)>> = FastMap::default();
    let mut page_rots: FastMap<u32, i64> = FastMap::default();
    for page in pages {
        page_rots.insert(page.page_number, page.rotation);
    }

    for (idx, elem) in model.elements.iter().enumerate() {
        let role = elem.mapped.as_str();
        let is_h = is_heading_role(role);
        let is_f = role == "Figure";
        let is_b = matches!(role, "P" | "L" | "BlockQuote" | "Table");
        if (!is_h && !is_f && !is_b) || inside_excluded(idx) {
            continue;
        }
        if model.pages(idx).len() != 1 {
            continue;
        }
        let loc = model.location(idx);
        let (Some(page_num), Some(place)) = (loc.page_number, loc.bounds) else {
            continue;
        };
        let Some(&rot) = page_rots.get(&page_num) else {
            continue;
        };
        let tb = turned(&place, rot);
        if tb.width() <= 0.0 || tb.height() <= 0.0 {
            continue;
        }
        if is_h {
            page_headings
                .entry(page_num)
                .or_default()
                .push(Entry { idx, tb, place });
        } else if is_f {
            if tb.width() >= 100.0 && tb.height() >= 40.0 {
                page_figures
                    .entry(page_num)
                    .or_default()
                    .push(Entry { idx, tb, place });
            }
        } else {
            page_bodies.entry(page_num).or_default().push((idx, tb));
        }
    }

    let overlaps_col = |a: &Bounds, b: &Bounds| {
        let shared = a.right.min(b.right) - a.left.max(b.left);
        let min_w = a.width().min(b.width());
        min_w > 0.0 && shared >= 0.5 * min_w
    };

    for page in pages {
        let Some(headings) = page_headings.get(&page.page_number) else {
            continue;
        };
        if headings.len() < 2 {
            continue;
        }
        let Some(figures) = page_figures.get(&page.page_number) else {
            continue;
        };
        let bodies = page_bodies
            .get(&page.page_number)
            .map_or(&[][..], Vec::as_slice);

        for fig in figures {
            // Find closest heading visually above fig (tagged before fig) and closest heading
            // visually below fig (tagged after h_before and before fig).
            let h_before = headings
                .iter()
                .filter(|h| {
                    h.idx < fig.idx
                        && h.tb.bottom >= fig.tb.top - 4.0
                        && overlaps_col(&fig.tb, &h.tb)
                })
                .min_by(|a, b| a.tb.bottom.total_cmp(&b.tb.bottom));
            let Some(h_before) = h_before else {
                continue;
            };
            let h_after = headings
                .iter()
                .filter(|h| {
                    h.idx > h_before.idx
                        && h.idx < fig.idx
                        && fig.tb.bottom >= h.tb.top + 8.0
                        && overlaps_col(&fig.tb, &h.tb)
                })
                .max_by(|a, b| a.tb.top.total_cmp(&b.tb.top));
            let Some(h_after) = h_after else {
                continue;
            };
            // Require at least one body block belonging to h_after (tagged between h_after and fig,
            // visually below h_after) so the figure clearly jumped across a distinct later section.
            let has_after_body = bodies.iter().any(|&(b_idx, b_tb)| {
                b_idx > h_after.idx
                    && b_idx < fig.idx
                    && b_tb.top <= h_after.tb.bottom + 4.0
                    && overlaps_col(&h_after.tb, &b_tb)
            });
            if !has_after_body {
                continue;
            }
            let before_txt = start_of_text(model, h_before.idx, pages, 36);
            let after_txt = start_of_text(model, h_after.idx, pages, 36);
            let context = format!(
                "Figure sits visually between headings {} and {} but is read after {}",
                quoted(before_txt.trim()),
                quoted(after_txt.trim()),
                quoted(after_txt.trim())
            );
            let place = Occurrence::at(Some(page.page_number), Some(fig.place)).in_element(fig.idx);
            collector.add_issue(
                "reading-order/figure-section",
                "Figure is read after a later section heading instead of where it appears on the page",
                "warning",
                standards,
                place.about(context),
            );
        }
    }
}

/// Resolves the semantic block element owning `elem`, unwrapping `NonStruct` and inline roles so
/// adjacent word runs wrapped in `NonStruct` inside one `P` never appear as separate row blocks.
fn enclosing_row_block(model: &StructureModel, mut elem: usize) -> usize {
    while model.elements[elem].mapped == "NonStruct" || is_in_a_line(&model.elements[elem].mapped) {
        let Some(parent) = model.elements[elem].parent else {
            break;
        };
        elem = parent;
    }
    elem
}

/// Checks each page for a horizontal row of at least three side-by-side non-table blocks tagged
/// out of visual left-to-right order (ISO 14289-1, 7.2; WCAG 2.2, 1.3.2).
///
/// Every block in a candidate row must be pairwise horizontally disjoint, share a vertical band
/// with every other block in the row, come from a distinct semantic block element, and contain no
/// right-to-left text. Requiring at least one rightward step alongside a strict leftward jump
/// keeps pure right-to-left rows, two-column layouts, and sidebars between column paragraphs quiet.
#[inline(never)]
fn check_row_blocks_reading_order(
    model: &StructureModel,
    page: &PageContent,
    pages: &[PageContent],
    blocks: &[Block],
    standards: &[&str],
    collector: &mut IssueCollector,
) {
    if blocks.len() < 3 {
        return;
    }
    const MIN_VERTICAL_OVERLAP: f64 = 0.25;
    let owners: Vec<usize> = blocks
        .iter()
        .map(|b| enclosing_row_block(model, b.element))
        .collect();
    let same_row = |a: &Bounds, b: &Bounds| {
        let min_h = a.height().min(b.height());
        let v_overlap = a.top.min(b.top) - a.bottom.max(b.bottom);
        let horiz_disjoint = a.right <= b.left + 2.0 || b.right <= a.left + 2.0;
        min_h > 0.0 && v_overlap >= MIN_VERTICAL_OVERLAP * min_h && horiz_disjoint
    };

    let mut start = 0usize;
    while start + 2 < blocks.len() {
        if blocks[start].is_rtl {
            start += 1;
            continue;
        }
        let mut end = start + 1;
        while end < blocks.len() {
            let cand = &blocks[end];
            if cand.is_rtl {
                break;
            }
            let cand_owner = owners[end];
            let fits = (start..end)
                .all(|i| owners[i] != cand_owner && same_row(&blocks[i].bounds, &cand.bounds));
            if fits {
                end += 1;
            } else {
                break;
            }
        }
        if end - start >= 3 {
            let row = &blocks[start..end];
            let mut rightward = 0usize;
            let mut first_leftward: Option<(usize, usize)> = None;
            for i in 1..row.len() {
                let prev = &row[i - 1].bounds;
                let next = &row[i].bounds;
                if next.right <= prev.left {
                    if first_leftward.is_none() {
                        first_leftward = Some((i - 1, i));
                    }
                } else if next.left >= prev.right - 2.0 && next.right > prev.right {
                    rightward += 1;
                }
            }
            if let Some((prev_i, next_i)) = first_leftward.filter(|_| rightward >= 1) {
                let next = &row[next_i];
                let prev_owner = owners[start + prev_i];
                let next_owner = owners[start + next_i];
                let prev_text = compact_snippet(
                    &start_of_text(model, prev_owner, pages, 80),
                    LABEL_SNIPPET_CHARS,
                );
                let next_text = compact_snippet(
                    &start_of_text(model, next_owner, pages, 80),
                    LABEL_SNIPPET_CHARS,
                );
                let context = if !prev_text.is_empty() && !next_text.is_empty() {
                    format!(
                        "{} is read after {}, which is to its right",
                        quoted(&next_text),
                        quoted(&prev_text)
                    )
                } else {
                    "A block in this row is read after a block to its right".to_string()
                };
                let place =
                    Occurrence::at(Some(page.page_number), Some(next.place)).in_element(next_owner);
                collector.add_issue(
                    "reading-order/row-blocks",
                    "Blocks in a horizontal row are read out of left-to-right order; a person has to check the reading order",
                    "warning",
                    standards,
                    place.about(context),
                );
                start = end;
                continue;
            }
        }
        start += 1;
    }
}

/// Checks each page for a vertical stack of at least three left-to-right body blocks tagged
/// immediately before an adjacent column of short left-hand row labels (such as "Step 1".."Step 4")
/// that align row-for-row with those blocks (ISO 14289-1, 7.2; WCAG 2.2, 1.3.2).
#[inline(never)]
fn check_paired_columns_reading_order(
    model: &StructureModel,
    page: &PageContent,
    pages: &[PageContent],
    blocks: &[Block],
    standards: &[&str],
    collector: &mut IssueCollector,
) {
    if blocks.len() < 6 {
        return;
    }
    let owners: Vec<usize> = blocks
        .iter()
        .map(|b| enclosing_row_block(model, b.element))
        .collect();

    let mut min_r_start = 0usize;
    let mut split = 3usize;
    while split < blocks.len() {
        let prev = &blocks[split - 1];
        let curr = &blocks[split];
        if prev.is_rtl
            || curr.is_rtl
            || curr.bounds.right > prev.bounds.left + 2.0
            || curr.bounds.bottom < prev.bounds.top - 0.5 * curr.last_line.height().max(8.0)
        {
            split += 1;
            continue;
        }

        // Grow the right-hand stacked column backwards from split - 1.
        let mut r_start = split - 1;
        while r_start > min_r_start {
            let above = &blocks[r_start - 1];
            let below = &blocks[r_start];
            if above.is_rtl || owners[r_start - 1] == owners[r_start] {
                break;
            }
            let line_h = above
                .last_line
                .height()
                .max(below.last_line.height())
                .max(8.0);
            let gap = above.bounds.bottom - below.bounds.top;
            let shared_x = above.bounds.right.min(below.bounds.right)
                - above.bounds.left.max(below.bounds.left);
            let min_w = above.bounds.width().min(below.bounds.width());
            let stacked = below.bounds.top <= above.bounds.bottom + 0.35 * line_h
                && gap <= 4.0 * line_h
                && min_w > 0.0
                && shared_x >= 0.4 * min_w
                && (above.bounds.left - below.bounds.left).abs() <= 2.5 * line_h;
            if stacked {
                r_start -= 1;
            } else {
                break;
            }
        }
        if split - r_start < 3 {
            split += 1;
            continue;
        }

        let r_slice = &blocks[r_start..split];
        let r_min_left = r_slice
            .iter()
            .map(|b| b.bounds.left)
            .fold(f64::INFINITY, f64::min);
        let r_max_right = r_slice
            .iter()
            .map(|b| b.bounds.right)
            .fold(f64::NEG_INFINITY, f64::max);
        let r_min_bottom = r_slice
            .iter()
            .map(|b| b.bounds.bottom)
            .fold(f64::INFINITY, f64::min);
        let r_max_top = r_slice
            .iter()
            .map(|b| b.bounds.top)
            .fold(f64::NEG_INFINITY, f64::max);
        let r_width = r_max_right - r_min_left;
        let mut r_heights: Vec<f64> = r_slice
            .iter()
            .map(|b| b.last_line.height())
            .filter(|&h| h > 0.0)
            .collect();
        if r_heights.is_empty() || r_width <= 0.0 {
            split += 1;
            continue;
        }
        r_heights.sort_by(f64::total_cmp);
        let r_line_h = r_heights[r_heights.len() / 2].max(8.0);

        // Grow the left-hand label column forwards from split.
        let mut l_end = split;
        while l_end < blocks.len() {
            let cand = &blocks[l_end];
            if cand.is_rtl
                || owners[r_start..split].contains(&owners[l_end])
                || cand.bounds.right > r_min_left + 2.0
                || r_min_left - cand.bounds.left > 16.0 * r_line_h
                || cand.bounds.bottom < r_min_bottom - r_line_h
                || cand.bounds.top > r_max_top + r_line_h
            {
                break;
            }
            l_end += 1;
        }
        if l_end - split < 3 {
            split += 1;
            continue;
        }

        // Merge same-row fragments in the left column (e.g. "Step" + "1") into row bands.
        struct LeftBand {
            first_idx: usize,
            bounds: Bounds,
            place: Bounds,
        }
        let mut bands: Vec<LeftBand> = Vec::new();
        for (offset, b) in blocks[split..l_end].iter().enumerate() {
            let idx = split + offset;
            if let Some(last) = bands.last_mut() {
                let min_h = last.bounds.height().min(b.bounds.height());
                let v_overlap =
                    last.bounds.top.min(b.bounds.top) - last.bounds.bottom.max(b.bounds.bottom);
                let h_gap = (b.bounds.left - last.bounds.right)
                    .max(last.bounds.left - b.bounds.right)
                    .max(0.0);
                if min_h > 0.0 && v_overlap >= 0.4 * min_h && h_gap <= 3.0 * r_line_h {
                    last.bounds = union(Some(last.bounds), b.bounds).unwrap_or(b.bounds);
                    last.place = union(Some(last.place), b.place).unwrap_or(b.place);
                    continue;
                }
            }
            bands.push(LeftBand {
                first_idx: idx,
                bounds: b.bounds,
                place: b.place,
            });
        }

        let l_max_right = bands
            .iter()
            .map(|b| b.bounds.right)
            .fold(f64::NEG_INFINITY, f64::max);
        let h_gap = r_min_left - l_max_right;
        if bands.len() < 3 || h_gap > 3.0 * r_line_h {
            split += 1;
            continue;
        }

        // Match each left-hand row band to a single right-hand block vertically, in top-to-bottom order.
        let mut matched: Vec<usize> = Vec::with_capacity(bands.len());
        let mut valid_labels = true;
        for band in &bands {
            if band.bounds.height() > 1.8 * r_line_h || band.bounds.width() > 0.85 * r_width {
                valid_labels = false;
                break;
            }
            let best = r_slice
                .iter()
                .enumerate()
                .filter_map(|(ri, rb)| {
                    let min_h = band.bounds.height().min(rb.bounds.height());
                    let ov = band.bounds.top.min(rb.bounds.top)
                        - band.bounds.bottom.max(rb.bounds.bottom);
                    (min_h > 0.0
                        && ov >= 0.4 * min_h
                        && band.bounds.top <= rb.bounds.top + 0.6 * r_line_h
                        && band.bounds.bottom >= rb.bounds.bottom - 0.6 * r_line_h)
                        .then_some((ri, ov))
                })
                .max_by(|a, b| a.1.total_cmp(&b.1))
                .map(|(ri, _)| ri);
            let Some(ri) = best else {
                valid_labels = false;
                break;
            };
            if matched.last().is_some_and(|&prev_ri| ri < prev_ri) {
                valid_labels = false;
                break;
            }
            matched.push(ri);
        }
        matched.dedup();
        if !valid_labels || matched.len() < 3 {
            split += 1;
            continue;
        }

        let first_r_owner = owners[r_start + matched[0]];
        let first_l_owner = owners[bands[0].first_idx];
        let left_place = bands.iter().fold(bands[0].place, |acc, b| {
            union(Some(acc), b.place).unwrap_or(acc)
        });
        let r_text = compact_snippet(
            &start_of_text(model, first_r_owner, pages, 80),
            LABEL_SNIPPET_CHARS,
        );
        let l_text = compact_snippet(
            &start_of_text(model, first_l_owner, pages, 80),
            LABEL_SNIPPET_CHARS,
        );
        let count = matched.len();
        let context = if !l_text.is_empty() && !r_text.is_empty() {
            format!(
                "{count} labels on the left (starting with {}) are read after the column to their right (starting with {})",
                quoted(&l_text),
                quoted(&r_text)
            )
        } else {
            format!("{count} labels on the left are read after the column to their right")
        };
        let place =
            Occurrence::at(Some(page.page_number), Some(left_place)).in_element(first_l_owner);
        collector.add_issue(
            "reading-order/paired-columns",
            "Labels on the left are read after the column of items to their right; a person has to check the reading order",
            "warning",
            standards,
            place.about(context),
        );
        min_r_start = l_end;
        split = l_end.saturating_add(3);
    }
}

/// Checks each page for an off-column multi-block sidebar or margin box that interrupts two
/// single-line blocks sitting on the exact same visual horizontal line (ISO 14289-1, 7.2;
/// WCAG 2.2, 1.3.2).
#[inline(never)]
fn check_line_interrupted_reading_order(
    model: &StructureModel,
    page: &PageContent,
    pages: &[PageContent],
    blocks: &[Block],
    standards: &[&str],
    collector: &mut IssueCollector,
) {
    if blocks.len() < 4 {
        return;
    }
    const MAX_SIDE_BLOCKS: usize = 24;
    let owners: Vec<usize> = blocks
        .iter()
        .map(|b| enclosing_row_block(model, b.element))
        .collect();

    let is_single_line = |b: &Block| {
        let lh = b.last_line.height();
        !b.is_rtl && lh >= 5.0 && b.bounds.height() <= 1.5 * lh
    };

    let mut a = 0usize;
    while a + 3 < blocks.len() {
        let left = &blocks[a];
        if !is_single_line(left) {
            a += 1;
            continue;
        }
        let line_h = left.bounds.height().max(left.last_line.height());
        let max_b = (a + MAX_SIDE_BLOCKS + 1).min(blocks.len());
        let mut found: Option<usize> = None;
        for b in (a + 3)..max_b {
            let right = &blocks[b];
            if !is_single_line(right) || owners[b] == owners[a] {
                continue;
            }
            let min_h = left.bounds.height().min(right.bounds.height());
            let same_line = (left.bounds.bottom - right.bounds.bottom).abs() <= 0.4 * min_h
                && (left.bounds.top - right.bounds.top).abs() <= 0.4 * min_h
                && right.bounds.left >= left.bounds.right - 2.0
                && right.bounds.left - left.bounds.right <= 8.0 * min_h.max(8.0);
            if !same_line {
                continue;
            }
            let side = &blocks[(a + 1)..b];
            if side
                .iter()
                .enumerate()
                .any(|(i, _)| owners[a + 1 + i] == owners[a] || owners[a + 1 + i] == owners[b])
            {
                continue;
            }
            let all_left = side
                .iter()
                .all(|s| s.bounds.right <= left.bounds.left - 2.0);
            let all_right = side
                .iter()
                .all(|s| s.bounds.left >= right.bounds.right + 2.0);
            if !all_left && !all_right {
                continue;
            }
            let side_min_b = side
                .iter()
                .map(|s| s.bounds.bottom)
                .fold(f64::INFINITY, f64::min);
            let side_max_t = side
                .iter()
                .map(|s| s.bounds.top)
                .fold(f64::NEG_INFINITY, f64::max);
            let side_min_l = side
                .iter()
                .map(|s| s.bounds.left)
                .fold(f64::INFINITY, f64::min);
            let side_max_r = side
                .iter()
                .map(|s| s.bounds.right)
                .fold(f64::NEG_INFINITY, f64::max);
            let side_width = side_max_r - side_min_l;
            let line_span = right.bounds.right - left.bounds.left;
            let stacked_column = side.windows(2).all(|w| {
                let (above, below) = (&w[0], &w[1]);
                let sh = above
                    .last_line
                    .height()
                    .max(below.last_line.height())
                    .max(6.0);
                let gap = above.bounds.bottom - below.bounds.top;
                let shared_x = above.bounds.right.min(below.bounds.right)
                    - above.bounds.left.max(below.bounds.left);
                let min_w = above.bounds.width().min(below.bounds.width());
                below.bounds.top <= above.bounds.bottom + 0.4 * sh
                    && gap <= 3.0 * sh
                    && min_w > 0.0
                    && shared_x >= 0.3 * min_w
                    && (above.bounds.left - below.bounds.left).abs() <= 2.5 * sh
            });
            let tall_enough = stacked_column
                && side_width < line_span
                && side_min_b <= left.bounds.top + 1.5 * line_h
                && side_max_t >= left.bounds.bottom - 1.5 * line_h
                && side_max_t - side_min_b >= 3.0 * line_h
                && (side_max_t >= left.bounds.top + 2.5 * line_h
                    || side_min_b <= left.bounds.bottom - 2.5 * line_h);
            if !tall_enough {
                continue;
            }
            found = Some(b);
            break;
        }
        let Some(b) = found else {
            a += 1;
            continue;
        };
        let side = &blocks[(a + 1)..b];
        let side_place = side.iter().fold(side[0].place, |acc, s| {
            union(Some(acc), s.place).unwrap_or(acc)
        });
        let side_owner = owners[a + 1];
        let left_text = compact_snippet(
            &start_of_text(model, owners[a], pages, 80),
            LABEL_SNIPPET_CHARS,
        );
        let right_text = compact_snippet(
            &start_of_text(model, owners[b], pages, 80),
            LABEL_SNIPPET_CHARS,
        );
        let context = if !left_text.is_empty() && !right_text.is_empty() {
            format!(
                "Side box interrupts a single line between {} and {}",
                quoted(&left_text),
                quoted(&right_text)
            )
        } else {
            "Side box interrupts a single horizontal line".to_string()
        };
        let place = Occurrence::at(Some(page.page_number), Some(side_place)).in_element(side_owner);
        collector.add_issue(
            "reading-order/line-interrupted",
            "Text in a side box is read in the middle of a single line; a person has to check the reading order",
            "warning",
            standards,
            place.about(context),
        );
        a = b;
    }
}

/// A non-empty table cell on a single page, in visual reading coordinates (`bounds`) and page
/// space (`place`).
struct TableCell {
    element: usize,
    bounds: Bounds,
    place: Bounds,
}

enum CellExtract {
    Empty,
    MultiPage,
    Rtl,
    Cell(usize, TableCell),
}

/// Checks each `Table` row (`TR`) for cells tagged out of left-to-right order (ISO 14289-1, 7.2;
/// WCAG 2.2, 1.3.2).
///
/// Only flags a single-page row with at least three text-bearing cells on the same visual line
/// when at least one adjacent pair steps left-to-right and another jumps strictly right-to-left,
/// so pure right-to-left tables, two-column tables, and vertically wrapped rows are never flagged.
#[inline(never)]
fn check_table_reading_order(
    model: &StructureModel,
    pages: &[PageContent],
    standards: &[&str],
    collector: &mut IssueCollector,
) {
    if !model.elements.iter().any(|e| e.mapped == "Table") {
        return;
    }
    let numbers: FastMap<u32, usize> = pages.iter().map(|page| page.page_number).zip(0..).collect();
    let mut rows: Vec<usize> = Vec::new();
    let mut cell_elems: Vec<usize> = Vec::new();
    let mut cells: Vec<TableCell> = Vec::new();
    let mut seen_nodes: FastSet<usize> = Default::default();
    let mut seen_sequences: FastSet<*const usize> = Default::default();
    let mut stack: Vec<usize> = Vec::new();

    for (table_idx, element) in model.elements.iter().enumerate() {
        if element.mapped != "Table" {
            continue;
        }
        rows.clear();
        collect_table_rows(model, table_idx, &mut rows, &mut seen_nodes, &mut stack);
        for &tr_idx in &rows {
            cell_elems.clear();
            collect_row_cells(model, tr_idx, &mut cell_elems, &mut seen_nodes, &mut stack);
            if cell_elems.len() < 3 {
                continue;
            }
            cells.clear();
            let mut row_page: Option<usize> = None;
            let mut skip_row = false;
            for &cell_idx in &cell_elems {
                match extract_table_cell(
                    model,
                    pages,
                    &numbers,
                    cell_idx,
                    &mut seen_nodes,
                    &mut seen_sequences,
                    &mut stack,
                ) {
                    CellExtract::Empty => {}
                    CellExtract::MultiPage | CellExtract::Rtl => {
                        skip_row = true;
                        break;
                    }
                    CellExtract::Cell(page_idx, cell) => {
                        if row_page.is_some_and(|p| p != page_idx) {
                            skip_row = true;
                            break;
                        }
                        row_page = Some(page_idx);
                        cells.push(cell);
                    }
                }
            }
            let Some(page_idx) = row_page.filter(|_| !skip_row && cells.len() >= 3) else {
                continue;
            };
            let Some((prev_idx, next_idx)) = first_table_row_jump(&cells) else {
                continue;
            };
            let prev = &cells[prev_idx];
            let next = &cells[next_idx];
            let prev_text = compact_snippet(
                &start_of_text(model, prev.element, pages, 80),
                LABEL_SNIPPET_CHARS,
            );
            let next_text = compact_snippet(
                &start_of_text(model, next.element, pages, 80),
                LABEL_SNIPPET_CHARS,
            );
            let context = if !prev_text.is_empty() && !next_text.is_empty() {
                format!(
                    "{} is read after {}, which is to its right",
                    quoted(&next_text),
                    quoted(&prev_text)
                )
            } else {
                "A cell in this row is read after a cell to its right".to_string()
            };
            let place = Occurrence::at(Some(pages[page_idx].page_number), Some(next.place))
                .in_element(next.element);
            collector.add_issue(
                "reading-order/table-cells",
                "Cells in a table row are read out of left-to-right order; a person has to check the reading order",
                "warning",
                standards,
                place.about(context),
            );
        }
    }
}

/// Collects `TR` elements belonging directly to `table_idx` (including inside `THead`/`TBody`/
/// `TFoot`) without descending into nested `Table` elements.
fn collect_table_rows(
    model: &StructureModel,
    table_idx: usize,
    rows: &mut Vec<usize>,
    seen: &mut FastSet<usize>,
    stack: &mut Vec<usize>,
) {
    seen.clear();
    stack.clear();
    seen.insert(table_idx);
    for &kid in model.elements[table_idx].kids.iter().rev() {
        if let Kid::Element(child) = kid {
            stack.push(child);
        }
    }
    while let Some(idx) = stack.pop() {
        if !seen.insert(idx) {
            continue;
        }
        let el = &model.elements[idx];
        match el.mapped.as_str() {
            "TR" => rows.push(idx),
            "THead" | "TBody" | "TFoot" | "Div" | "NonStruct" | "Part" | "Sect" => {
                for &kid in el.kids.iter().rev() {
                    if let Kid::Element(child) = kid {
                        stack.push(child);
                    }
                }
            }
            _ => {}
        }
    }
}

/// Collects `TD`/`TH` cells belonging directly to `tr_idx` without descending into nested rows or
/// tables.
fn collect_row_cells(
    model: &StructureModel,
    tr_idx: usize,
    cells: &mut Vec<usize>,
    seen: &mut FastSet<usize>,
    stack: &mut Vec<usize>,
) {
    seen.clear();
    stack.clear();
    seen.insert(tr_idx);
    for &kid in model.elements[tr_idx].kids.iter().rev() {
        if let Kid::Element(child) = kid {
            stack.push(child);
        }
    }
    while let Some(idx) = stack.pop() {
        if !seen.insert(idx) {
            continue;
        }
        let el = &model.elements[idx];
        match el.mapped.as_str() {
            "TD" | "TH" => cells.push(idx),
            "Div" | "NonStruct" => {
                for &kid in el.kids.iter().rev() {
                    if let Kid::Element(child) = kid {
                        stack.push(child);
                    }
                }
            }
            _ => {}
        }
    }
}

/// Computes the union of visible non-whitespace glyph rectangles for string `i` of a text leaf.
fn visible_string_bounds(leaf: &crate::content_model::Leaf, i: usize) -> Option<Bounds> {
    if let (Some(cells), Some(glyphs)) = (leaf.glyph_rects.get(i), leaf.strings.get(i)) {
        let mut area: Option<Bounds> = None;
        for (glyph, cell) in glyphs.iter().zip(cells.iter()) {
            let first = glyph.text.as_deref().and_then(|t| t.bytes().next());
            let visible = first.is_some_and(|byte| byte.is_ascii_graphic() || !glyph.is_blank());
            if visible && cell.is_finite() {
                area = union(area, cell.in_order());
            }
        }
        return area.filter(|b| b.width() > 0.0 && b.height() > 0.0);
    }
    let has_ink = text(leaf, i).any(|s| s.chars().any(|c| !c.is_whitespace()));
    if !has_ink {
        return None;
    }
    leaf.bounds(i)
        .map(Bounds::in_order)
        .filter(|b| b.is_finite() && b.width() > 0.0 && b.height() > 0.0)
}

/// Extracts visible text bounds and reading coordinates for a single `TD`/`TH` cell without
/// descending into nested tables, figures, notes, or artifacts.
fn extract_table_cell(
    model: &StructureModel,
    pages: &[PageContent],
    numbers: &FastMap<u32, usize>,
    cell_idx: usize,
    seen_nodes: &mut FastSet<usize>,
    seen_sequences: &mut FastSet<*const usize>,
    stack: &mut Vec<usize>,
) -> CellExtract {
    seen_nodes.clear();
    seen_sequences.clear();
    stack.clear();
    stack.push(cell_idx);

    let mut page_slot: Option<usize> = None;
    let mut place: Option<Bounds> = None;
    let mut bounds: Option<Bounds> = None;

    while let Some(idx) = stack.pop() {
        if !seen_nodes.insert(idx) {
            continue;
        }
        let element = &model.elements[idx];
        for &kid in element.kids.iter().rev() {
            match kid {
                Kid::Element(child_idx) => {
                    let child = &model.elements[child_idx];
                    if child.mapped != "Table" && !skipped_for_forms(child) {
                        stack.push(child_idx);
                    }
                }
                Kid::Content(ci) => {
                    let ContentRef::Mcid {
                        page: Some(page_num),
                        stream,
                        mcid,
                        ..
                    } = &element.content[ci]
                    else {
                        continue;
                    };
                    let Some(&page_idx) = numbers.get(page_num) else {
                        continue;
                    };
                    let page = &pages[page_idx];
                    let Some(leaves) = page
                        .sequence_leaves(*stream, *mcid)
                        .filter(|leaves| seen_sequences.insert(leaves.as_ptr()))
                    else {
                        continue;
                    };
                    for &leaf_idx in leaves {
                        let leaf = &page.leaves[leaf_idx];
                        if leaf.kind != LeafKind::Text || leaf.artifact {
                            continue;
                        }
                        for i in 0..leaf.string_count() {
                            if text(leaf, i).any(is_from_right) {
                                return CellExtract::Rtl;
                            }
                            let Some(rect) = visible_string_bounds(leaf, i) else {
                                continue;
                            };
                            if page_slot.is_some_and(|p| p != page_idx) {
                                return CellExtract::MultiPage;
                            }
                            page_slot = Some(page_idx);
                            place = union(place, rect);
                            bounds = union(bounds, turned(&rect, page.rotation));
                        }
                    }
                }
            }
        }
    }

    match (page_slot, bounds, place) {
        (Some(page_idx), Some(bounds), Some(place)) => CellExtract::Cell(
            page_idx,
            TableCell {
                element: cell_idx,
                bounds,
                place,
            },
        ),
        _ => CellExtract::Empty,
    }
}

/// Returns `(prev_idx, next_idx)` for the first strict leftward jump between vertically overlapping
/// consecutive cells in a row, provided at least one same-line step moves rightward.
fn first_table_row_jump(cells: &[TableCell]) -> Option<(usize, usize)> {
    const MIN_VERTICAL_OVERLAP: f64 = 0.25;
    let mut rightward = 0usize;
    let mut first_leftward: Option<(usize, usize)> = None;
    for i in 1..cells.len() {
        let prev = &cells[i - 1].bounds;
        let next = &cells[i].bounds;
        let min_h = prev.height().min(next.height());
        let v_overlap = prev.top.min(next.top) - prev.bottom.max(next.bottom);
        if min_h <= 0.0 || v_overlap < MIN_VERTICAL_OVERLAP * min_h {
            continue;
        }
        if next.right <= prev.left {
            if first_leftward.is_none() {
                first_leftward = Some((i - 1, i));
            }
        } else if next.left >= prev.right - 2.0 && next.right > prev.right {
            rightward += 1;
        }
    }
    first_leftward.filter(|_| rightward >= 1)
}

/// Visual bounds extracted for a single `LI` element across its first and last text-bearing pages.
struct ListItemInfo {
    element: usize,
    first_page: usize,
    first_line: Bounds,
    first_page_bounds: Bounds,
    first_page_place: Bounds,
    last_page: usize,
    last_line: Bounds,
    last_page_bounds: Bounds,
    last_page_lines: Vec<Bounds>,
}

/// Checks each `L` list for direct `LI` siblings tagged out of top-to-bottom visual reading order
/// within the same horizontal column (ISO 14289-1, 7.2; WCAG 2.2, 1.3.2).
///
/// Requires at least three non-empty `LI` items and at least one normal downward step on the same
/// page so pure bottom-to-top lists (already handled by `reading-order/upwards`), two-column
/// lists, and horizontal inline lists are never flagged.
#[inline(never)]
fn check_list_reading_order(
    model: &StructureModel,
    pages: &[PageContent],
    standards: &[&str],
    collector: &mut IssueCollector,
) {
    if !model.elements.iter().any(|e| e.mapped == "L") {
        return;
    }
    let numbers: FastMap<u32, usize> = pages.iter().map(|page| page.page_number).zip(0..).collect();
    let mut item_elems: Vec<usize> = Vec::new();
    let mut items: Vec<ListItemInfo> = Vec::new();
    let mut seen_nodes: FastSet<usize> = Default::default();
    let mut seen_sequences: FastSet<*const usize> = Default::default();
    let mut elem_stack: Vec<usize> = Vec::new();
    let mut walk_stack: Vec<(usize, usize)> = Vec::new();

    for (list_idx, element) in model.elements.iter().enumerate() {
        if element.mapped != "L" {
            continue;
        }
        item_elems.clear();
        collect_list_items(
            model,
            list_idx,
            &mut item_elems,
            &mut seen_nodes,
            &mut elem_stack,
        );
        if item_elems.len() < 3 {
            continue;
        }
        items.clear();
        for &li_idx in &item_elems {
            if let Some(info) = extract_list_item(
                model,
                pages,
                &numbers,
                li_idx,
                &mut seen_nodes,
                &mut seen_sequences,
                &mut walk_stack,
            ) {
                items.push(info);
            }
        }
        if items.len() < 3 {
            continue;
        }
        let Some((prev_idx, next_idx, extends_below)) = first_list_upward_jump(&items) else {
            continue;
        };
        let prev = &items[prev_idx];
        let next = &items[next_idx];
        let prev_text = list_item_snippet(model, prev.element, pages);
        let next_text = list_item_snippet(model, next.element, pages);
        let relation = if extends_below {
            "which extends below it"
        } else {
            "which is below it"
        };
        let context = if !prev_text.is_empty() && !next_text.is_empty() {
            format!(
                "{} is read after {}, {relation}",
                quoted(&next_text),
                quoted(&prev_text)
            )
        } else {
            "A list item is read after an item below it".to_string()
        };
        let place = Occurrence::at(
            Some(pages[next.first_page].page_number),
            Some(next.first_page_place),
        )
        .in_element(next.element);
        collector.add_issue(
            "reading-order/list-items",
            "List items in a column are read out of top-to-bottom order; a person has to check the reading order",
            "warning",
            standards,
            place.about(context),
        );
    }
}

/// Collects direct `LI` elements of `list_idx` (unwrapping `Div`/`NonStruct`), without descending
/// into nested `L` elements.
fn collect_list_items(
    model: &StructureModel,
    list_idx: usize,
    items: &mut Vec<usize>,
    seen: &mut FastSet<usize>,
    stack: &mut Vec<usize>,
) {
    seen.clear();
    stack.clear();
    seen.insert(list_idx);
    for &kid in model.elements[list_idx].kids.iter().rev() {
        if let Kid::Element(child) = kid {
            stack.push(child);
        }
    }
    while let Some(idx) = stack.pop() {
        if !seen.insert(idx) {
            continue;
        }
        let el = &model.elements[idx];
        match el.mapped.as_str() {
            "LI" => items.push(idx),
            "Div" | "NonStruct" => {
                for &kid in el.kids.iter().rev() {
                    if let Kid::Element(child) = kid {
                        stack.push(child);
                    }
                }
            }
            _ => {}
        }
    }
}

/// Human-readable snippet of a list item, joining `Lbl` and `LBody` with a space when separate.
fn list_item_snippet(model: &StructureModel, li_idx: usize, pages: &[PageContent]) -> String {
    let mut lbl = None;
    let mut body = None;
    for kid in model.kid_elements(li_idx) {
        match model.elements[kid].mapped.as_str() {
            "Lbl" if lbl.is_none() => {
                let s = start_of_text(model, kid, pages, 40);
                if !s.trim().is_empty() {
                    lbl = Some(s);
                }
            }
            "LBody" if body.is_none() => {
                let s = start_of_text(model, kid, pages, 80);
                if !s.trim().is_empty() {
                    body = Some(s);
                }
            }
            _ => {}
        }
    }
    let raw = match (lbl, body) {
        (Some(l), Some(b)) => format!("{} {}", l.trim(), b.trim()),
        _ => start_of_text(model, li_idx, pages, 80),
    };
    compact_snippet(&raw, LABEL_SNIPPET_CHARS)
}

/// Extracts visual reading-coordinate line bounds for a single `LI` in exact forward structure
/// order (including nested `L` sub-items, while skipping elements that `can_stand_anywhere`).
fn extract_list_item(
    model: &StructureModel,
    pages: &[PageContent],
    numbers: &FastMap<u32, usize>,
    li_idx: usize,
    seen_nodes: &mut FastSet<usize>,
    seen_sequences: &mut FastSet<*const usize>,
    stack: &mut Vec<(usize, usize)>,
) -> Option<ListItemInfo> {
    seen_nodes.clear();
    seen_sequences.clear();
    stack.clear();
    seen_nodes.insert(li_idx);
    stack.push((li_idx, 0));

    let mut first_page: Option<usize> = None;
    let mut first_line: Option<Bounds> = None;
    let mut first_line_done = false;
    let mut first_page_bounds: Option<Bounds> = None;
    let mut first_page_place: Option<Bounds> = None;

    let mut last_page: Option<usize> = None;
    let mut last_page_bounds: Option<Bounds> = None;
    let mut last_page_lines: Vec<Bounds> = Vec::new();

    while let Some((idx, next)) = stack.pop() {
        let element = &model.elements[idx];
        let Some(&kid) = element.kids.get(next) else {
            continue;
        };
        stack.push((idx, next + 1));
        match kid {
            Kid::Element(child_idx) => {
                if !can_stand_anywhere(&model.elements[child_idx]) && seen_nodes.insert(child_idx) {
                    stack.push((child_idx, 0));
                }
            }
            Kid::Content(ci) => {
                let ContentRef::Mcid {
                    page: Some(page_num),
                    stream,
                    mcid,
                    ..
                } = &element.content[ci]
                else {
                    continue;
                };
                let Some(&page_idx) = numbers.get(page_num) else {
                    continue;
                };
                let page = &pages[page_idx];
                let Some(leaves) = page
                    .sequence_leaves(*stream, *mcid)
                    .filter(|leaves| seen_sequences.insert(leaves.as_ptr()))
                else {
                    continue;
                };
                for &leaf_idx in leaves {
                    let leaf = &page.leaves[leaf_idx];
                    if leaf.kind != LeafKind::Text || leaf.artifact {
                        continue;
                    }
                    for i in 0..leaf.string_count() {
                        let non_ws = text(leaf, i)
                            .flat_map(str::chars)
                            .filter(|c| !c.is_whitespace())
                            .take(2)
                            .count();
                        if non_ws == 0 {
                            continue;
                        }
                        let Some(rect) = visible_string_bounds(leaf, i) else {
                            continue;
                        };
                        let line = turned(&rect, page.rotation);
                        if non_ws >= 2 && line.height() > 1.5 * line.width() {
                            continue;
                        }
                        let fp = *first_page.get_or_insert(page_idx);
                        if page_idx == fp {
                            first_page_bounds = union(first_page_bounds, line);
                            first_page_place = union(first_page_place, rect);
                            match &mut first_line {
                                None => first_line = Some(line),
                                Some(fl) if !first_line_done => {
                                    let min_h = fl.height().min(line.height());
                                    let v_ov = fl.top.min(line.top) - fl.bottom.max(line.bottom);
                                    if min_h > 0.0 && v_ov >= 0.4 * min_h {
                                        *fl = union(Some(*fl), line).unwrap_or(line);
                                    } else {
                                        first_line_done = true;
                                    }
                                }
                                _ => {}
                            }
                        }
                        if last_page != Some(page_idx) {
                            last_page = Some(page_idx);
                            last_page_bounds = None;
                            last_page_lines.clear();
                        }
                        last_page_bounds = union(last_page_bounds, line);
                        if let Some(prev_line) = last_page_lines.last_mut() {
                            let min_h = prev_line.height().min(line.height());
                            let v_ov =
                                prev_line.top.min(line.top) - prev_line.bottom.max(line.bottom);
                            if min_h > 0.0 && v_ov >= 0.4 * min_h {
                                *prev_line = union(Some(*prev_line), line).unwrap_or(line);
                                continue;
                            }
                        }
                        last_page_lines.push(line);
                    }
                }
            }
        }
    }

    Some(ListItemInfo {
        element: li_idx,
        first_page: first_page?,
        first_line: first_line?,
        first_page_bounds: first_page_bounds?,
        first_page_place: first_page_place?,
        last_page: last_page?,
        last_line: *last_page_lines.last()?,
        last_page_bounds: last_page_bounds?,
        last_page_lines,
    })
}

/// Finds the first strict upward jump between consecutive `LI` siblings on the same page in the
/// same horizontal column, provided the list also contains at least one normal downward step.
fn first_list_upward_jump(items: &[ListItemInfo]) -> Option<(usize, usize, bool)> {
    const MIN_X_OVERLAP: f64 = 0.5;
    let mut downward = 0usize;
    let mut first_upward: Option<(usize, usize, bool)> = None;
    for i in 1..items.len() {
        let prev = &items[i - 1];
        let next = &items[i];
        if prev.last_page != next.first_page {
            continue;
        }
        let p = &prev.last_line;
        let n = &next.first_line;
        let min_h = p.height().min(n.height());
        if min_h <= 0.0 {
            continue;
        }
        let shared_all = prev
            .last_page_bounds
            .right
            .min(next.first_page_bounds.right)
            - prev.last_page_bounds.left.max(next.first_page_bounds.left);
        let min_w_all = prev
            .last_page_bounds
            .width()
            .min(next.first_page_bounds.width());
        if min_w_all <= 0.0 || shared_all < MIN_X_OVERLAP * min_w_all {
            continue;
        }
        if n.top <= p.bottom + 0.25 * min_h {
            downward += 1;
        } else if n.bottom >= p.top + 0.5 * min_h && first_upward.is_none() {
            // Confirm `next` horizontally overlaps the lines of `prev` that sit visually below it,
            // so a full-width opener with left-column sub-items followed by a right-column sibling
            // is never mistaken for a same-column upward jump.
            let jumped_over = union_all(
                prev.last_page_lines
                    .iter()
                    .copied()
                    .filter(|b| b.top <= n.bottom + 0.25 * min_h),
            );
            let Some(jumped_over) = jumped_over else {
                continue;
            };
            let shared_jumped = jumped_over.right.min(next.first_page_bounds.right)
                - jumped_over.left.max(next.first_page_bounds.left);
            let min_w_jumped = jumped_over.width().min(next.first_page_bounds.width());
            if min_w_jumped > 0.0 && shared_jumped >= MIN_X_OVERLAP * min_w_jumped {
                let extends_below = prev.first_page == next.first_page
                    && prev.first_line.bottom >= n.top - 0.25 * min_h;
                first_upward = Some((i - 1, i, extends_below));
            }
        }
    }
    first_upward.filter(|_| downward >= 1)
}

/// A tagged text line on a page, in visual reading coordinates (`bounds`) and page space (`place`).
struct FormTextLine {
    order: usize,
    block: usize,
    table: Option<usize>,
    bounds: Bounds,
    place: Bounds,
    text: String,
    is_from_right: bool,
}

/// A visible tagged form widget on a page, in visual reading coordinates (`bounds`) and page space.
struct FormWidget {
    order: usize,
    element: usize,
    table: Option<usize>,
    bounds: Bounds,
    place: Bounds,
    is_push_button: bool,
    name: Option<String>,
}

enum FormItem {
    Text(FormTextLine),
    Widget(FormWidget),
}

/// Checks tagged form fields on each page for two unambiguous reading-order defects:
/// 1. `reading-order/fields-before-labels`: multiple input fields read before their visual labels
///    (left or directly above) with at least one other field intervening.
/// 2. `reading-order/fields-upwards`: three or more input fields in a single column read from the
///    bottom to the top without intervening text.
#[inline(never)]
fn check_form_reading_order(
    ctx: &ValidationContext,
    model: &StructureModel,
    pages: &[PageContent],
    standards: &[&str],
    collector: &mut IssueCollector,
) {
    if !model.elements.iter().any(|e| e.mapped == "Form") {
        return;
    }
    let page_items = collect_form_items(ctx, model, pages);
    for (page, items) in pages.iter().zip(page_items) {
        let mut texts: Vec<&FormTextLine> = Vec::new();
        let mut widgets: Vec<&FormWidget> = Vec::new();
        for item in &items {
            match item {
                FormItem::Text(line) if line.text.chars().any(char::is_alphanumeric) => {
                    texts.push(line);
                }
                FormItem::Text(_) => {}
                FormItem::Widget(widget) if !widget.is_push_button => widgets.push(widget),
                FormItem::Widget(_) => {}
            }
        }
        if widgets.len() < LEAST {
            continue;
        }
        check_fields_before_labels(page.page_number, &texts, &widgets, standards, collector);
        check_fields_upwards(page.page_number, &texts, &widgets, standards, collector);
    }
}

/// Whether an element is skipped when collecting text and widgets for form reading order.
/// Unlike [`can_stand_anywhere`], this descends into `Form` and `Table` while tracking the
/// enclosing table so labels and fields inside a table never pair with content outside it.
fn skipped_for_forms(element: &Element) -> bool {
    element.role == "Chart"
        || matches!(
            element.mapped.as_str(),
            "Figure" | "Formula" | "Caption" | "Note" | "FENote" | "Aside" | "Annot" | "Artifact"
        )
}

/// Collects tagged text lines and visible `Form` widgets per page in structure-tree tag order.
fn collect_form_items(
    ctx: &ValidationContext,
    model: &StructureModel,
    pages: &[PageContent],
) -> Vec<Vec<FormItem>> {
    let numbers: FastMap<u32, usize> = pages.iter().map(|page| page.page_number).zip(0..).collect();
    let mut per_page: Vec<Vec<FormItem>> = pages.iter().map(|_| Vec::new()).collect();
    let mut next_order: Vec<usize> = vec![0; pages.len()];
    let mut seen_sequences: FastSet<*const usize> = Default::default();
    let mut seen_widgets: FastSet<lopdf::ObjectId> = Default::default();

    struct WalkFrame {
        index: usize,
        next: usize,
        block: usize,
        table: Option<usize>,
        form: Option<usize>,
    }

    let mut open: Vec<WalkFrame> = Vec::new();
    for &root in &model.roots {
        let el = &model.elements[root];
        if skipped_for_forms(el) {
            continue;
        }
        let table = (el.mapped == "Table").then_some(root);
        let form = (el.mapped == "Form").then_some(root);
        open.push(WalkFrame {
            index: root,
            next: 0,
            block: root,
            table,
            form,
        });
        while let Some(WalkFrame {
            index,
            next,
            block,
            table,
            form,
        }) = open.pop()
        {
            let element = &model.elements[index];
            let Some(kid) = element.kids.get(next) else {
                continue;
            };
            open.push(WalkFrame {
                index,
                next: next + 1,
                block,
                table,
                form,
            });
            let content = match *kid {
                Kid::Element(kid) => {
                    let child = &model.elements[kid];
                    if !skipped_for_forms(child) {
                        let child_block = if is_in_a_line(&child.mapped) {
                            block
                        } else {
                            kid
                        };
                        let child_table = if child.mapped == "Table" {
                            Some(kid)
                        } else {
                            table
                        };
                        let child_form = if child.mapped == "Form" {
                            Some(kid)
                        } else {
                            form
                        };
                        open.push(WalkFrame {
                            index: kid,
                            next: 0,
                            block: child_block,
                            table: child_table,
                            form: child_form,
                        });
                    }
                    continue;
                }
                Kid::Content(ci) => &element.content[ci],
            };
            match content {
                ContentRef::Mcid {
                    page: Some(page_num),
                    stream,
                    mcid,
                    ..
                } => {
                    let Some(&page_idx) = numbers.get(page_num) else {
                        continue;
                    };
                    let page = &pages[page_idx];
                    let Some(leaves) = page
                        .sequence_leaves(*stream, *mcid)
                        .filter(|leaves| seen_sequences.insert(leaves.as_ptr()))
                    else {
                        continue;
                    };
                    add_form_lines(
                        page,
                        leaves,
                        block,
                        table,
                        &mut next_order[page_idx],
                        &mut per_page[page_idx],
                    );
                }
                ContentRef::Objr {
                    page: Some(page_num),
                    object,
                    ..
                } => {
                    let Some(form_elem) = form else {
                        continue;
                    };
                    if !seen_widgets.insert(*object) {
                        continue;
                    }
                    let Some(&page_idx) = numbers.get(page_num) else {
                        continue;
                    };
                    let Some(&page_id) = ctx.pages.get(page_num) else {
                        continue;
                    };
                    let Ok(annot) = ctx.doc.get_dictionary(*object) else {
                        continue;
                    };
                    if !is_type(ctx.doc, annot, b"Widget") || !shown_on_page(ctx, annot, page_id) {
                        continue;
                    }
                    let Some(rect) = get_dict_entry(ctx.doc, annot, b"Rect")
                        .and_then(|r| get_rect_resolved(ctx.doc, r))
                    else {
                        continue;
                    };
                    let place = Bounds::new(rect[0], rect[1], rect[2], rect[3]).in_order();
                    if place.width() <= 0.0 || place.height() <= 0.0 {
                        continue;
                    }
                    let bounds = turned(&place, pages[page_idx].rotation);
                    let is_push_button = inherited_field_entry(ctx.doc, annot, b"FT")
                        .and_then(|o| o.as_name().ok())
                        == Some(b"Btn")
                        && inherited_field_entry(ctx.doc, annot, b"Ff")
                            .and_then(|o| o.as_i64().ok())
                            .unwrap_or(0)
                            & PUSH_BUTTON
                            != 0;
                    let name = field_display_name(ctx, annot);
                    let order = next_order[page_idx];
                    next_order[page_idx] += 1;
                    per_page[page_idx].push(FormItem::Widget(FormWidget {
                        order,
                        element: form_elem,
                        table,
                        bounds,
                        place,
                        is_push_button,
                        name,
                    }));
                }
                _ => {}
            }
        }
    }
    per_page
}

/// Appends tagged text lines from a marked-content sequence, merging adjacent strings on the same
/// visual baseline inside the same block and table (e.g. `"*"` + `"First name:"`).
fn add_form_lines(
    page: &PageContent,
    leaves: &[usize],
    block: usize,
    table: Option<usize>,
    next_order: &mut usize,
    items: &mut Vec<FormItem>,
) {
    let leaves = leaves.iter().map(|&leaf| &page.leaves[leaf]);
    let texts = leaves.filter(|leaf| leaf.kind == LeafKind::Text && !leaf.artifact);
    for (leaf, i) in texts.flat_map(|leaf| (0..leaf.string_count()).map(move |i| (leaf, i))) {
        let raw: String = text(leaf, i).collect();
        let non_ws = raw.chars().filter(|c| !c.is_whitespace()).take(2).count();
        if non_ws == 0 {
            continue;
        }
        let Some(place) = leaf.bounds(i).map(Bounds::in_order) else {
            continue;
        };
        let line = turned(&place, page.rotation);
        // Skip rotated vertical margin text whose lines run up or down the page.
        if non_ws >= 2 && line.height() > 1.5 * line.width() {
            continue;
        }
        let rtl = is_from_right(&raw);
        let merged = if let Some(FormItem::Text(last)) = items.last_mut() {
            let min_h = last.bounds.height().min(line.height());
            let max_h = last.bounds.height().max(line.height());
            let v_overlap = last.bounds.top.min(line.top) - last.bounds.bottom.max(line.bottom);
            let dx = line.left - last.bounds.right;
            if last.block == block
                && last.table == table
                && min_h > 0.0
                && v_overlap >= 0.5 * min_h
                && dx >= -0.5 * max_h
                && dx <= 2.5 * max_h
            {
                if dx > 0.15 * max_h
                    && !last.text.ends_with(char::is_whitespace)
                    && !raw.starts_with(char::is_whitespace)
                {
                    last.text.push(' ');
                }
                last.text.push_str(&raw);
                last.bounds = union(Some(last.bounds), line).unwrap_or(line);
                last.place = union(Some(last.place), place).unwrap_or(place);
                last.is_from_right |= rtl;
                true
            } else {
                false
            }
        } else {
            false
        };
        if !merged {
            let order = *next_order;
            *next_order += 1;
            items.push(FormItem::Text(FormTextLine {
                order,
                block,
                table,
                bounds: line,
                place,
                text: raw,
                is_from_right: rtl,
            }));
        }
    }
}

/// Human-readable snippet of a field's `/TU` tooltip, falling back to its `/T` name.
fn field_display_name(ctx: &ValidationContext, annot: &lopdf::Dictionary) -> Option<String> {
    let raw = inherited_field_entry(ctx.doc, annot, b"TU")
        .and_then(get_str)
        .filter(|s| !s.trim().is_empty())
        .or_else(|| widget_name(ctx, annot))?;
    let clean = compact_snippet(&raw, LABEL_SNIPPET_CHARS);
    (!clean.is_empty()).then_some(clean)
}

/// Collapses runs of whitespace and truncates to at most `max_chars` characters.
fn compact_snippet(raw: &str, max_chars: usize) -> String {
    let mut out = String::new();
    let mut count = 0;
    for word in raw.split_whitespace() {
        if !out.is_empty() {
            if count >= max_chars {
                break;
            }
            out.push(' ');
            count += 1;
        }
        for ch in word.chars() {
            if count >= max_chars {
                return out;
            }
            out.push(ch);
            count += 1;
        }
    }
    out
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum LabelSide {
    Left,
    Above,
}

/// Returns the side and distance score if `text_line` sits visually to the left of (same row, LTR
/// only) or directly above (same column) `widget`, with no intervening widget or text line.
fn visual_label_match(
    text_line: &FormTextLine,
    widget: &FormWidget,
    all_widgets: &[&FormWidget],
    all_texts: &[&FormTextLine],
) -> Option<(LabelSide, f64)> {
    if text_line.table != widget.table {
        return None;
    }
    let tb = &text_line.bounds;
    let wb = &widget.bounds;
    let mut best: Option<(LabelSide, f64)> = None;

    // Left of the widget on the same horizontal row (skip RTL lines where labels sit on the right).
    if !text_line.is_from_right && tb.left < wb.left {
        let min_h = tb.height().min(wb.height());
        let v_overlap = tb.top.min(wb.top) - tb.bottom.max(wb.bottom);
        let dx = wb.left - tb.right;
        if min_h > 0.0 && v_overlap >= 0.4 * min_h && (-4.0..=120.0).contains(&dx) {
            let blocked_by_widget = all_widgets.iter().any(|other| {
                other.order != widget.order
                    && other.bounds.left >= tb.right - 2.0
                    && other.bounds.right <= wb.left + 2.0
                    && other.bounds.top.min(wb.top) - other.bounds.bottom.max(wb.bottom)
                        >= 0.3 * other.bounds.height().min(wb.height())
            });
            let blocked_by_text = !blocked_by_widget
                && all_texts.iter().any(|other| {
                    other.order != text_line.order
                        && other.bounds.left >= tb.right - 2.0
                        && other.bounds.right <= wb.left + 2.0
                        && other.bounds.top.min(wb.top) - other.bounds.bottom.max(wb.bottom)
                            >= 0.4 * other.bounds.height().min(wb.height())
                });
            if !blocked_by_widget && !blocked_by_text {
                best = Some((LabelSide::Left, dx.max(0.0)));
            }
        }
    }

    // Directly above the widget in the same horizontal column.
    let dy = tb.bottom - wb.top;
    let min_w = tb.width().min(wb.width());
    let shared_x = tb.right.min(wb.right) - tb.left.max(wb.left);
    if min_w > 0.0 && (-4.0..=28.0).contains(&dy) && shared_x >= 0.35 * min_w {
        let blocked_by_widget = all_widgets.iter().any(|other| {
            other.order != widget.order
                && other.bounds.bottom >= wb.top - 2.0
                && other.bounds.top <= tb.bottom + 2.0
                && other.bounds.right.min(wb.right) - other.bounds.left.max(wb.left)
                    >= 0.35 * other.bounds.width().min(wb.width())
        });
        let blocked_by_text = !blocked_by_widget
            && all_texts.iter().any(|other| {
                other.order != text_line.order
                    && other.bounds.bottom >= wb.top - 2.0
                    && other.bounds.top <= tb.bottom + 2.0
                    && other.bounds.right.min(wb.right) - other.bounds.left.max(wb.left)
                        >= 0.35 * other.bounds.width().min(wb.width())
            });
        if !blocked_by_widget && !blocked_by_text {
            let score = dy.max(0.0) + 1.0;
            if best.is_none_or(|(_, prev)| score < prev) {
                best = Some((LabelSide::Above, score));
            }
        }
    }

    best
}

fn check_fields_before_labels(
    page_number: u32,
    texts: &[&FormTextLine],
    widgets: &[&FormWidget],
    standards: &[&str],
    collector: &mut IssueCollector,
) {
    if texts.is_empty() {
        return;
    }
    let mut has_before_left = vec![false; widgets.len()];
    let mut has_before_above = vec![false; widgets.len()];
    let mut claimed: FastSet<usize> = Default::default();
    for (wi, widget) in widgets.iter().enumerate() {
        for (ti, text_line) in texts.iter().enumerate() {
            if text_line.order >= widget.order {
                break;
            }
            if let Some((side, _)) = visual_label_match(text_line, widget, widgets, texts) {
                match side {
                    LabelSide::Left => has_before_left[wi] = true,
                    LabelSide::Above => has_before_above[wi] = true,
                }
                claimed.insert(ti);
            }
        }
    }
    // A text line immediately to the right of a widget on the same row with no intervening widgets
    // (such as a checkbox or radio button paired with its right-hand label) belongs to that widget
    // and must not be claimed as a delayed left-hand label for a widget in the next column.
    for widget in widgets {
        for (ti, text_line) in texts.iter().enumerate() {
            if text_line.table != widget.table || text_line.is_from_right {
                continue;
            }
            let (tb, wb) = (&text_line.bounds, &widget.bounds);
            let min_h = tb.height().min(wb.height());
            let v_overlap = tb.top.min(wb.top) - tb.bottom.max(wb.bottom);
            let dx = tb.left - wb.right;
            if min_h > 0.0 && v_overlap >= 0.4 * min_h && (-4.0..=24.0).contains(&dx) {
                let (lo, hi) = if widget.order < text_line.order {
                    (widget.order, text_line.order)
                } else {
                    (text_line.order, widget.order)
                };
                let intervening = widgets
                    .iter()
                    .any(|other| other.order > lo && other.order < hi);
                if !intervening {
                    claimed.insert(ti);
                }
            }
        }
    }

    // (widget_idx, text_idx, intervening_widget_count)
    let mut delayed: Vec<(usize, usize, usize)> = Vec::new();
    for (wi, widget) in widgets.iter().enumerate() {
        if has_before_left[wi] {
            continue;
        }
        let mut best: Option<(usize, f64)> = None;
        for (ti, text_line) in texts.iter().enumerate() {
            if text_line.order <= widget.order || claimed.contains(&ti) {
                continue;
            }
            if let Some((side, dist)) = visual_label_match(text_line, widget, widgets, texts) {
                // Text immediately above a field can be helper text or the previous row's prompt,
                // so it suppresses another Above label but not an unclaimed Left label on the same
                // row.
                if side == LabelSide::Above && has_before_above[wi] {
                    continue;
                }
                if best.is_none_or(|(_, prev)| dist < prev) {
                    best = Some((ti, dist));
                }
            }
        }
        if let Some((ti, _)) = best {
            let t_order = texts[ti].order;
            let intervening = widgets
                .iter()
                .filter(|other| other.order > widget.order && other.order < t_order)
                .count();
            delayed.push((wi, ti, intervening));
        }
    }

    let strict_label_orders: Vec<usize> = delayed
        .iter()
        .filter(|(_, _, intervening)| *intervening >= 1)
        .map(|&(_, ti, _)| texts[ti].order)
        .collect();
    if strict_label_orders.len() < LEAST {
        return;
    }

    // Include every field separated from its delayed label by another field or by another
    // separated field's delayed label (such as the last field in a fields-then-labels block).
    let affected: Vec<(usize, usize)> = delayed
        .into_iter()
        .filter(|&(wi, ti, intervening)| {
            if intervening >= 1 {
                return true;
            }
            let w_order = widgets[wi].order;
            let t_order = texts[ti].order;
            strict_label_orders
                .iter()
                .any(|&lo| lo > w_order && lo < t_order)
        })
        .map(|(wi, ti, _)| (wi, ti))
        .collect();

    let (first_wi, first_ti) = affected[0];
    let first_widget = widgets[first_wi];
    let first_label = compact_snippet(&texts[first_ti].text, LABEL_SNIPPET_CHARS);
    let area = union_all(
        affected
            .iter()
            .flat_map(|&(wi, ti)| [widgets[wi].place, texts[ti].place]),
    );
    let context = match first_widget.name.as_deref() {
        Some(field_name) => format!(
            "{} fields are read before their labels, starting with {} before {}",
            affected.len(),
            quoted(field_name),
            quoted(&first_label)
        ),
        None => format!(
            "{} fields are read before their labels, starting before {}",
            affected.len(),
            quoted(&first_label)
        ),
    };
    let place = Occurrence::at(Some(page_number), area).in_element(first_widget.element);
    collector.add_issue(
        "reading-order/fields-before-labels",
        "Form fields are read before their labels; a person has to check the reading order",
        "warning",
        standards,
        place.about(context),
    );
}

fn check_fields_upwards(
    page_number: u32,
    texts: &[&FormTextLine],
    widgets: &[&FormWidget],
    standards: &[&str],
    collector: &mut IssueCollector,
) {
    const OVERLAP: f64 = 0.25;
    let is_upward_step = |from: &FormWidget, to: &FormWidget| {
        if from.table != to.table {
            return false;
        }
        let has_text_between = texts
            .iter()
            .any(|t| t.order > from.order && t.order < to.order);
        if has_text_between {
            return false;
        }
        let (a, b) = (&from.bounds, &to.bounds);
        let shared_x = a.right.min(b.right) - a.left.max(b.left);
        let min_w = a.width().min(b.width());
        if min_w <= 0.0 || shared_x < 0.5 * min_w {
            return false;
        }
        let min_h = a.height().min(b.height());
        let overlap = OVERLAP * min_h;
        b.bottom >= a.top - overlap && b.top > a.top + overlap
    };

    let mut run_start = 0usize;
    let mut best_run: Option<(usize, usize)> = None;
    for i in 1..widgets.len() {
        if is_upward_step(widgets[i - 1], widgets[i]) {
            if i - run_start >= LEAST {
                best_run = Some((run_start, i));
            }
        } else {
            if best_run.is_some() {
                break;
            }
            run_start = i;
        }
    }
    let Some((start, end)) = best_run else {
        return;
    };
    let run = &widgets[start..=end];
    let area = union_all(run.iter().map(|w| w.place));
    let context = match (run[0].name.as_deref(), run[1].name.as_deref()) {
        (Some(from), Some(to)) => format!(
            "{} fields in a column are read from the bottom to the top, starting from {} to {}",
            run.len(),
            quoted(from),
            quoted(to)
        ),
        _ => format!(
            "{} fields in a column are read from the bottom to the top",
            run.len()
        ),
    };
    let place = Occurrence::at(Some(page_number), area).in_element(run[0].element);
    collector.add_issue(
        "reading-order/fields-upwards",
        "Form fields in a column are read from the bottom to the top; a person has to check the reading order",
        "warning",
        standards,
        place.about(context),
    );
}

/// A separate box lines up with a whole paragraph but interrupts the main column
/// further down. The box may come before or after its paragraph, or after the
/// whole section. Only flag a jump back up in the middle of continuous prose.
fn late_sidebar<'a>(model: &StructureModel, blocks: &'a [Block], at: usize) -> Option<&'a Block> {
    let side = &blocks[at];
    let after = blocks.get(at + 1)?;
    let item = &model.elements[side.element];
    let group = &model.elements[item.parent?];
    if item.mapped != "P" || group.mapped != "Div" || group.kids.len() != 1 {
        return None;
    }
    let margin = &side.bounds;
    let line = side.last_line.height();
    if line <= 0.0 || margin.height() < 2.0 * line {
        return None;
    }
    let in_column = |block: &Block| {
        let element = &model.elements[block.element];
        let b = &block.bounds;
        element.mapped == "P"
            && element.parent == group.parent
            && b.width() > 2.0 * margin.width()
            && (b.left - after.bounds.left).abs() <= line
            && (b.left - margin.right >= line || margin.left - b.right >= line)
    };
    if !in_column(after) {
        return None;
    }
    let mut below = after;
    for earlier in blocks[..at].iter().rev().take(BEFORE) {
        let b = &earlier.bounds;
        // A large break can mark the end of a section or contain an illustration
        // omitted from the sequence of text blocks.
        let gap = b.bottom - below.bounds.top;
        if !in_column(earlier) || !(0.0..=2.5 * earlier.last_line.height()).contains(&gap) {
            break;
        }
        if (b.top - margin.top).abs() <= line / 2.0
            && (b.bottom - margin.bottom).abs() <= line / 2.0
        {
            return (below.element != after.element).then_some(earlier);
        }
        below = earlier;
    }
    None
}

/// A floating side box (`Sect`/`Div`/`Aside` holding one multi-line `P`, optionally with a border
/// `Figure`) anchored mid-sequence between uniformly spaced single-line sibling paragraphs in a
/// horizontally disjoint column while extending vertically below the following line.
fn interrupting_side_box<'a>(
    model: &StructureModel,
    blocks: &'a [Block],
    at: usize,
) -> Option<(&'a Block, &'a Block)> {
    if at < 2 {
        return None;
    }
    let before_prev = &blocks[at - 2];
    let before = &blocks[at - 1];
    let side = &blocks[at];
    let after = blocks.get(at + 1)?;
    if side.is_rtl || before_prev.is_rtl || before.is_rtl || after.is_rtl {
        return None;
    }
    let item = &model.elements[side.element];
    let group_idx = item.parent?;
    let group = &model.elements[group_idx];
    if item.mapped != "P" || !matches!(group.mapped.as_str(), "Sect" | "Div" | "Aside") {
        return None;
    }
    let only_box_kids = group.kids.iter().all(|kid| match *kid {
        Kid::Element(c) => {
            c == side.element || matches!(model.elements[c].mapped.as_str(), "Figure" | "Span")
        }
        Kid::Content(_) => false,
    });
    if !only_box_kids {
        return None;
    }
    let line = side.last_line.height();
    if line <= 0.0 || side.bounds.height() < 2.5 * line {
        return None;
    }
    let parent = group.parent;
    let is_single_sibling = |b: &Block| {
        let el = &model.elements[b.element];
        let lh = b.last_line.height();
        el.mapped == "P" && el.parent == parent && lh > 0.0 && b.bounds.height() <= 1.6 * lh
    };
    if !is_single_sibling(before_prev) || !is_single_sibling(before) || !is_single_sibling(after) {
        return None;
    }
    let lh = before
        .last_line
        .height()
        .max(after.last_line.height())
        .max(before_prev.last_line.height());
    let min_lh = before
        .last_line
        .height()
        .min(after.last_line.height())
        .min(before_prev.last_line.height());
    if lh - min_lh > 0.35 * lh {
        return None;
    }
    if (before_prev.bounds.left - before.bounds.left).abs() > lh
        || (before.bounds.left - after.bounds.left).abs() > lh
    {
        return None;
    }
    let gap1 = before_prev.bounds.bottom - before.bounds.top;
    let gap2 = before.bounds.bottom - after.bounds.top;
    if gap1 < 0.0
        || gap2 < 0.0
        || gap1 > 2.5 * lh
        || gap2 > 2.5 * lh
        || (gap1 - gap2).abs() > 0.5 * lh
    {
        return None;
    }
    let gutter = 4.0 * line;
    let all_left = [before_prev, before, after]
        .iter()
        .all(|b| side.bounds.left - b.bounds.right >= gutter);
    let all_right = [before_prev, before, after]
        .iter()
        .all(|b| b.bounds.left - side.bounds.right >= gutter);
    if !all_left && !all_right {
        return None;
    }
    if side.bounds.top > before.bounds.bottom + 0.5 * line
        || side.bounds.bottom >= after.bounds.bottom - 1.5 * line
    {
        return None;
    }
    Some((before, after))
}

/// Each block with the last one before it that it is above or below.
fn steps(blocks: &[Block]) -> Vec<(usize, usize, Step)> {
    let step = |from: &Block, to: &Block| {
        let (from, to) = (&from.bounds, &to.bounds);
        /// How much of the lower one of two blocks may overlap.
        const OVERLAP: f64 = 0.25;
        let overlap = OVERLAP * from.height().min(to.height());
        if to.bottom >= from.top - overlap {
            Some(Step::Up)
        } else if to.top <= from.bottom + overlap {
            Some(Step::Down)
        } else {
            None
        }
    };
    let is_in_line = |a: &Block, b: &Block| {
        let (a, b) = (&a.bounds, &b.bounds);
        let shared = a.right.min(b.right) - a.left.max(b.left);
        a.width().min(b.width()) <= 2.0 * shared
    };
    let steps = blocks.iter().enumerate().filter_map(|(at, to)| {
        let first = at.saturating_sub(BEFORE);
        let mut before = (first..at).rev();
        let from = before
            .find(|&from| blocks[from].element != to.element && is_in_line(&blocks[from], to))?;
        Some((from, at, step(&blocks[from], to)?))
    });
    steps.collect()
}

/// The blocks of each page in the order of the tags. Without what can stand anywhere on a page.
fn blocks(model: &StructureModel, pages: &[PageContent]) -> Vec<Vec<Block>> {
    let mut blocks: Vec<Vec<Block>> = pages.iter().map(|_| Vec::new()).collect();
    each_sequence(model, pages, |number, leaves, block| {
        add_lines(&pages[number], leaves, block, &mut blocks[number]);
    });
    blocks
}

/// Goes through the marked-content sequences in the order of the tags. `see` gets the index of the
/// page, the leaves, and the paragraph, heading or the like that they are part of. Without what can
/// stand anywhere on a page.
pub(super) fn each_sequence(
    model: &StructureModel,
    pages: &[PageContent],
    mut see: impl FnMut(usize, &[usize], usize),
) {
    // Elements can share a sequence, which has its first place only.
    let mut seen: FastSet<*const usize> = Default::default();
    // An element, its next kid, and the block that it is part of.
    let mut open: Vec<(usize, usize, usize)> = Vec::new();
    for &root in &model.roots {
        if can_stand_anywhere(&model.elements[root]) {
            continue;
        }
        open.push((root, 0, root));
        while let Some(top) = open.last_mut() {
            let (index, next, block) = *top;
            let element = &model.elements[index];
            let Some(&kid) = element.kids.get(next) else {
                open.pop();
                continue;
            };
            top.1 = next + 1;
            let content = match kid {
                Kid::Element(kid) => {
                    let element = &model.elements[kid];
                    if !can_stand_anywhere(element) {
                        let block = if is_in_a_line(&element.mapped) {
                            block
                        } else {
                            kid
                        };
                        open.push((kid, 0, block));
                    }
                    continue;
                }
                Kid::Content(content) => &element.content[content],
            };
            let ContentRef::Mcid {
                page: Some(page),
                stream,
                mcid,
                ..
            } = content
            else {
                continue;
            };
            let Some(number) = crate::rules::text::page_index_by_number(pages, *page) else {
                continue;
            };
            let page = &pages[number];
            let sequence = page.sequence_leaves(*stream, *mcid);
            if let Some(leaves) = sequence.filter(|leaves| seen.insert(leaves.as_ptr())) {
                see(number, leaves, block);
            }
        }
    }
}

/// Adds the texts of a marked-content sequence to the blocks of its page.
fn add_lines(page: &PageContent, leaves: &[usize], element: usize, blocks: &mut Vec<Block>) {
    let leaves = leaves.iter().map(|&leaf| &page.leaves[leaf]);
    let texts = leaves.filter(|leaf| leaf.kind == LeafKind::Text && !leaf.artifact);
    for (leaf, i) in texts.flat_map(|leaf| (0..leaf.string_count()).map(move |i| (leaf, i))) {
        let characters = text(leaf, i).flat_map(str::chars);
        let characters = characters.filter(|c| !c.is_whitespace()).take(2).count();
        let Some(place) = leaf.bounds(i).map(Bounds::in_order) else {
            continue;
        };
        let line = turned(&place, page.rotation);
        // For lines that run up or down the page, above and below mean something else.
        let is_upright = characters >= 2 && line.height() > 1.5 * line.width();
        if characters == 0 || is_upright {
            continue;
        }
        let rtl = text(leaf, i).any(is_from_right);
        // A paragraph can go on in the next column.
        let goes_on = |last: &&mut Block| {
            last.element == element && line.bottom < last.last_line.top + line.height()
        };
        if let Some(last) = blocks.last_mut().filter(goes_on) {
            last.bounds = union(Some(last.bounds), line).unwrap_or(line);
            last.place = union(Some(last.place), place).unwrap_or(place);
            last.last_line = line;
            last.is_rtl |= rtl;
        } else {
            blocks.push(Block {
                element,
                bounds: line,
                last_line: line,
                place,
                is_rtl: rtl,
            });
        }
    }
}

/// A box of a page as a reader sees it, who has the page turned clockwise. Only its place among
/// others is right.
pub(super) fn turned(b: &Bounds, rotation: i64) -> Bounds {
    match rotation {
        90 => Bounds::new(b.bottom, -b.right, b.top, -b.left),
        180 => Bounds::new(-b.right, -b.top, -b.left, -b.bottom),
        270 => Bounds::new(-b.top, b.left, -b.bottom, b.right),
        _ => *b,
    }
}

/// Whether an element of this type is within the text of its parent.
pub(super) fn is_in_a_line(role: &str) -> bool {
    matches!(
        role,
        "Span"
            | "Quote"
            | "Reference"
            | "BibEntry"
            | "Code"
            | "Link"
            | "Ruby"
            | "RB"
            | "RT"
            | "RP"
            | "Warichu"
            | "WT"
            | "WP"
            | "Em"
            | "Strong"
            | "Sub"
    )
}

/// Whether the place of such an element says nothing about its order: cells are read by row or by
/// column, and the others may be far from the text that they belong to. Microsoft Office tags the
/// texts of a chart one by one in a `Chart`, which it maps to `Sect`.
pub(super) fn can_stand_anywhere(element: &Element) -> bool {
    element.role == "Chart"
        || matches!(
            element.mapped.as_str(),
            "Table"
                | "Figure"
                | "Formula"
                | "Caption"
                | "Note"
                | "FENote"
                | "Aside"
                | "Form"
                | "Annot"
                | "Artifact"
        )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_turned_page_keeps_its_first_line_on_top() {
        // Lines of a page that is 200 wide and 100 high for the reader
        let lines = |rotation| match rotation {
            0 => [[10.0, 80.0, 90.0, 90.0], [10.0, 60.0, 90.0, 70.0]],
            90 => [[10.0, 10.0, 20.0, 90.0], [30.0, 10.0, 40.0, 90.0]],
            180 => [[110.0, 10.0, 190.0, 20.0], [110.0, 30.0, 190.0, 40.0]],
            _ => [[80.0, 110.0, 90.0, 190.0], [60.0, 110.0, 70.0, 190.0]],
        };
        for rotation in [0, 90, 180, 270] {
            let lines = lines(rotation).map(|[l, b, r, t]| Bounds::new(l, b, r, t));
            let [first, second] = lines.map(|line| turned(&line, rotation));
            assert!(second.top < first.bottom, "{rotation}");
            assert_eq!(first.left, second.left, "{rotation}");
            assert_eq!([first.width(), first.height()], [80.0, 10.0], "{rotation}");
        }
    }

    #[test]
    fn form_label_matching_respects_rtl_tables_and_blocking() {
        let make_text = |order, table, bounds, text: &str| FormTextLine {
            order,
            block: order,
            table,
            bounds,
            place: bounds,
            text: text.to_string(),
            is_from_right: is_from_right(text),
        };
        let make_widget = |order, table, bounds| FormWidget {
            order,
            element: order,
            table,
            bounds,
            place: bounds,
            is_push_button: false,
            name: None,
        };

        let field = make_widget(1, None, Bounds::new(200.0, 600.0, 340.0, 618.0));
        let ltr_left = make_text(2, None, Bounds::new(80.0, 602.0, 180.0, 616.0), "Name:");
        let rtl_left = make_text(
            3,
            None,
            Bounds::new(80.0, 602.0, 180.0, 616.0),
            "\u{05E9}\u{05DD}:",
        );
        let table_left = make_text(4, Some(99), Bounds::new(80.0, 602.0, 180.0, 616.0), "Name:");
        let below = make_text(
            5,
            None,
            Bounds::new(200.0, 580.0, 300.0, 594.0),
            "Helper note",
        );
        let blocker = make_widget(6, None, Bounds::new(182.0, 600.0, 196.0, 618.0));

        assert_eq!(
            visual_label_match(&ltr_left, &field, &[&field], &[&ltr_left]).map(|(s, _)| s),
            Some(LabelSide::Left)
        );
        assert!(visual_label_match(&rtl_left, &field, &[&field], &[&rtl_left]).is_none());
        assert!(visual_label_match(&table_left, &field, &[&field], &[&table_left]).is_none());
        assert!(visual_label_match(&below, &field, &[&field], &[&below]).is_none());
        assert!(visual_label_match(&ltr_left, &field, &[&field, &blocker], &[&ltr_left]).is_none());

        assert_eq!(compact_snippet("  First \n\t  name:  ", 40), "First name:");
        assert_eq!(compact_snippet("abcdefghij", 5), "abcde");
    }

    #[test]
    fn adjacent_right_checkbox_label_is_not_claimed_by_next_column() {
        let widgets = [
            FormWidget {
                order: 0,
                element: 1,
                table: None,
                bounds: Bounds::new(335.0, 500.0, 343.0, 508.0),
                place: Bounds::new(335.0, 500.0, 343.0, 508.0),
                is_push_button: false,
                name: Some("Col2 A".into()),
            },
            FormWidget {
                order: 2,
                element: 2,
                table: None,
                bounds: Bounds::new(335.0, 480.0, 343.0, 488.0),
                place: Bounds::new(335.0, 480.0, 343.0, 488.0),
                is_push_button: false,
                name: Some("Col2 B".into()),
            },
            FormWidget {
                order: 4,
                element: 3,
                table: None,
                bounds: Bounds::new(18.0, 500.0, 26.0, 508.0),
                place: Bounds::new(18.0, 500.0, 26.0, 508.0),
                is_push_button: false,
                name: Some("Col1 A".into()),
            },
            FormWidget {
                order: 6,
                element: 4,
                table: None,
                bounds: Bounds::new(18.0, 480.0, 26.0, 488.0),
                place: Bounds::new(18.0, 480.0, 26.0, 488.0),
                is_push_button: false,
                name: Some("Col1 B".into()),
            },
        ];
        let texts = [
            FormTextLine {
                order: 1,
                block: 1,
                table: None,
                bounds: Bounds::new(349.0, 499.0, 500.0, 510.0),
                place: Bounds::new(349.0, 499.0, 500.0, 510.0),
                text: "Right option A".into(),
                is_from_right: false,
            },
            FormTextLine {
                order: 3,
                block: 2,
                table: None,
                bounds: Bounds::new(349.0, 479.0, 500.0, 490.0),
                place: Bounds::new(349.0, 479.0, 500.0, 490.0),
                text: "Right option B".into(),
                is_from_right: false,
            },
            FormTextLine {
                order: 5,
                block: 3,
                table: None,
                bounds: Bounds::new(32.0, 499.0, 275.0, 510.0),
                place: Bounds::new(32.0, 499.0, 275.0, 510.0),
                text: "Left option A".into(),
                is_from_right: false,
            },
            FormTextLine {
                order: 7,
                block: 4,
                table: None,
                bounds: Bounds::new(32.0, 479.0, 275.0, 490.0),
                place: Bounds::new(32.0, 479.0, 275.0, 490.0),
                text: "Left option B".into(),
                is_from_right: false,
            },
        ];
        let w_refs: Vec<_> = widgets.iter().collect();
        let t_refs: Vec<_> = texts.iter().collect();
        let mut collector = IssueCollector::with_locations(true);
        check_fields_before_labels(1, &t_refs, &w_refs, &["pdfua", "wcag"], &mut collector);
        let (report, _) = collector.into_report_with_ext(
            crate::models::DocumentInfo {
                path: None,
                file_name: "test.pdf".into(),
                pages: 1,
                size_bytes: None,
            },
            0.0,
        );
        assert!(report.issues.is_empty(), "{:?}", report.issues);
    }

    #[test]
    fn table_row_jump_distinguishes_swapped_rows_from_ltr_rtl_and_wrapped() {
        let cell = |element, l, b, r, t| TableCell {
            element,
            bounds: Bounds::new(l, b, r, t),
            place: Bounds::new(l, b, r, t),
        };
        let ltr = [
            cell(1, 50.0, 600.0, 120.0, 612.0),
            cell(2, 150.0, 600.0, 220.0, 612.0),
            cell(3, 250.0, 600.0, 320.0, 612.0),
        ];
        assert_eq!(first_table_row_jump(&ltr), None);

        let pure_rtl = [
            cell(1, 250.0, 600.0, 320.0, 612.0),
            cell(2, 150.0, 600.0, 220.0, 612.0),
            cell(3, 50.0, 600.0, 120.0, 612.0),
        ];
        assert_eq!(first_table_row_jump(&pure_rtl), None);

        let wrapped = [
            cell(1, 50.0, 620.0, 120.0, 632.0),
            cell(2, 200.0, 620.0, 270.0, 632.0),
            cell(3, 50.0, 600.0, 120.0, 612.0),
            cell(4, 200.0, 600.0, 270.0, 612.0),
        ];
        assert_eq!(first_table_row_jump(&wrapped), None);

        let last_after_first = [
            cell(1, 50.0, 600.0, 120.0, 612.0),
            cell(2, 350.0, 600.0, 420.0, 612.0),
            cell(3, 150.0, 600.0, 220.0, 612.0),
            cell(4, 250.0, 600.0, 320.0, 612.0),
        ];
        assert_eq!(first_table_row_jump(&last_after_first), Some((1, 2)));

        let last_first = [
            cell(1, 350.0, 600.0, 420.0, 612.0),
            cell(2, 50.0, 600.0, 120.0, 612.0),
            cell(3, 150.0, 600.0, 220.0, 612.0),
            cell(4, 250.0, 600.0, 320.0, 612.0),
        ];
        assert_eq!(first_table_row_jump(&last_first), Some((0, 1)));
    }
}
