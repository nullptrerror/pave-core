// Copyright 2026 Matias Miranda Noriega (NullPtrError)
// SPDX-License-Identifier: MPL-2.0

//! The text of a document in the order of its tags, cut where another paragraph starts or where the
//! letters say that something else does. For the rules about text that is tagged as something else.

use crate::content_model::{union, LeafKind, PageContent};
use crate::context::ValidationContext;
use crate::fasthash::{FastMap, FastSet};
use crate::models::Bounds;
use crate::rules::artifacted::text;
use crate::rules::contents::{contents, Contents};
use crate::rules::contrast::{effective_font_size_pt, is_bold_font, is_drawn_bold};
use crate::rules::paragraphs::is_from_right;
use crate::rules::reading_order::{each_sequence, is_in_a_line};
use crate::rules::text::page_by_number;
use crate::rules::text_runs::neighbours;
use crate::rules::untagged_tables::{tables, Table};
use crate::structure_model::{ContentRef, Kid, StructureModel};

/// How much larger than most of the text a heading is at least if it is not bold.
pub(super) const LARGER: f64 = 1.15;
/// How much smaller a bold one can be: letters of the same size look larger in some fonts.
pub(super) const SMALLER: f64 = 0.85;
/// The same for one in capital letters, which are as tall as the others of a larger text.
const SMALLER_CAPITALS: f64 = 0.7;
/// A heading has at most as many characters and lines.
pub(super) const LONGEST: usize = 120;

/// How many of its last characters a text keeps, without spaces.
const ENDING: usize = 12;

/// What can hold the text of a page.
pub(super) const PLAIN: &[&str] = &["P", "Document", "Part", "Art", "Sect", "Div", "NonStruct"];

/// The text that a paragraph or an item of a list has in one place of a page. If a heading and
/// other text are in one element, each has a block of its own.
pub(super) struct Block {
    pub(super) element: usize,
    pub(super) page: u32,
    pub(super) bounds: Bounds,
    pub(super) last: Bounds,
    pub(super) lines: usize,
    /// Its first characters, how many there are, and the last ones.
    pub(super) text: String,
    pub(super) characters: usize,
    end: [char; ENDING],
    /// The least size of its letters.
    pub(super) size: f64,
    pub(super) is_bold: bool,
    /// Minimum numeric font weight (`100..=900`) across all runs in the block.
    pub(super) weight: u16,
    /// Whether all text after a leading numeric prefix (such as regular-weight `"8.5"` before
    /// bold `"Running the DNA Size Marker"`) is bold.
    pub(super) bold_after_prefix: bool,
    /// Whether another block has the rest of the element.
    pub(super) is_part: bool,
    /// Whether some of its text is beside other text, as in a table.
    pub(super) has_gap: bool,
    /// Quantized uniform fill RGB colour (`0..=255`) across all visible runs in the block, or
    /// `None` if missing or mixed.
    pub(super) color: Option<[u8; 3]>,
    color_mixed: bool,
}

fn quantize_rgb(rgb: [f64; 3]) -> [u8; 3] {
    rgb.map(|c| (c.clamp(0.0, 1.0) * 255.0).round() as u8)
}

pub(super) fn same_rgb(a: [u8; 3], b: [u8; 3], tol: u8) -> bool {
    a[0].abs_diff(b[0]) <= tol && a[1].abs_diff(b[1]) <= tol && a[2].abs_diff(b[2]) <= tol
}

fn merge_color(
    slot: &mut Option<[u8; 3]>,
    mixed: &mut bool,
    incoming: Option<[u8; 3]>,
    incoming_mixed: bool,
) {
    if *mixed || incoming_mixed {
        *slot = None;
        *mixed = true;
        return;
    }
    match (*slot, incoming) {
        (Some(a), Some(b)) if same_rgb(a, b, 2) => {}
        (None, Some(b)) => *slot = Some(b),
        _ => {
            *slot = None;
            *mixed = true;
        }
    }
}

/// Strings of one element that are next to each other.
pub(super) struct Line {
    pub(super) block: Block,
    /// Whether it follows the line before it in the same element.
    goes_on: bool,
    /// The size of its first string, whether it is bold, and its numeric weight.
    start: (f64, bool, u16),
}

/// Estimates a CSS-style numeric font weight (`100..=900`) from the font name when `/FontWeight`
/// is absent or defaulted to `400`.
fn font_name_weight(name: &str) -> Option<u16> {
    let name = match name.split_once('+') {
        Some((tag, rest)) if tag.len() == 6 && tag.bytes().all(|b| b.is_ascii_uppercase()) => rest,
        _ => name,
    };
    let mut parts = name
        .split(|c: char| !c.is_alphanumeric())
        .filter(|p| !p.is_empty());
    let _family = parts.next()?;
    for part in parts {
        let lower = part.to_ascii_lowercase();
        let trimmed = lower.trim_end_matches(|c: char| c.is_ascii_digit());
        if matches!(trimmed, "semibold" | "demibold" | "demi" | "sb") {
            return Some(600);
        }
        if matches!(trimmed, "medium" | "med" | "md") {
            return Some(500);
        }
        if matches!(
            trimmed,
            "light"
                | "lt"
                | "lightitalic"
                | "lightoblique"
                | "extralight"
                | "ultralight"
                | "thin"
                | "hairline"
        ) {
            return Some(300);
        }
    }
    None
}

/// Whether the font is styled italic or oblique (via `/FontDescriptor /Flags` bit 7 or font name).
fn is_italic_font(doc: &lopdf::Document, leaf: &crate::content_model::Leaf) -> bool {
    /// Bit 7 of `/Flags` (ISO 32000-1, Table 123: Italic).
    const ITALIC: i64 = 1 << 6;
    if let Some(id) = leaf.font["fontDescriptorObjectId"].as_str() {
        if let Some(obj_id) = crate::render::parse_object_id(id) {
            if let Some(desc) = doc
                .get_object(obj_id)
                .ok()
                .and_then(|o| crate::pdf_utils::get_dict(doc, o))
            {
                let flags = crate::pdf_utils::get_dict_entry(doc, desc, b"Flags")
                    .and_then(|f| f.as_i64().ok());
                if flags.is_some_and(|f| f & ITALIC != 0) {
                    return true;
                }
            }
        }
    }
    ["baseFontName", "descendantBaseFontName", "fontName"]
        .iter()
        .filter_map(|k| leaf.font[*k].as_str())
        .any(|name| {
            let lower = name.to_ascii_lowercase();
            lower.contains("italic") || lower.contains("oblique")
        })
}

/// Computes `(is_bold, weight)` for a text leaf's font, preserving strict WCAG bold semantics in
/// `is_bold` while exposing upright finer weight steps (e.g. Light 300 vs Medium 500, Regular 400
/// vs SemiBold 600) for heading emphasis.
fn font_bold_and_weight(doc: &lopdf::Document, leaf: &crate::content_model::Leaf) -> (bool, u16) {
    let bold = is_bold_font(doc, leaf);
    let raw_w = leaf.font["fontWeight"]
        .as_f64()
        .filter(|w| (100.0..=900.0).contains(w))
        .map(|w| ((w / 100.0).round() as u16).clamp(1, 9) * 100);
    if bold {
        return (true, raw_w.unwrap_or(700).max(700));
    }
    let italic = is_italic_font(doc, leaf);
    if let Some(w) = raw_w.filter(|&w| w != 400) {
        // Do not promote italic/oblique medium or semibold fonts (common for callout quotes and
        // worksheet prompts) as heading weight steps.
        return (false, if italic && w >= 500 { 400 } else { w });
    }
    let names = ["baseFontName", "descendantBaseFontName", "fontName"];
    let inferred = names
        .iter()
        .filter_map(|k| leaf.font[*k].as_str())
        .find_map(font_name_weight);
    let weight = inferred.or(raw_w).unwrap_or(400);
    (false, if italic && weight >= 500 { 400 } else { weight })
}

/// Whether `text` is only a numeric section prefix (such as `"8.5"` or `"6.1."`) with no letters.
fn is_numeric_prefix(text: &str) -> bool {
    let s = text.trim();
    !s.is_empty()
        && s.len() <= 12
        && s.bytes().any(|b| b.is_ascii_digit())
        && s.bytes().all(|b| b.is_ascii_digit() || b == b'.')
}

/// The paragraph, or the item of a list, that a text belongs to.
fn unit(model: &StructureModel, element: usize) -> usize {
    let role = |index: usize| model.elements[index].mapped.as_str();
    let parent = |index: usize| model.elements[index].parent;
    let part = match role(element) {
        "P" => parent(element).filter(|&p| role(p) == "LBody"),
        _ => Some(element),
    };
    let item = part
        .filter(|&part| matches!(role(part), "Lbl" | "LBody"))
        .and_then(parent);
    item.filter(|&item| role(item) == "LI").unwrap_or(element)
}

/// Count nonblank characters and keep their ending while copying a string.
/// Defer writing leading whitespace until we know the string is not all blank.
fn read_string<'a>(
    parts: impl Iterator<Item = &'a str> + Clone,
    mut output: Option<(&mut String, bool)>,
) -> Option<(usize, [char; ENDING])> {
    let mut characters = 0;
    let mut end = ['\0'; ENDING];
    for (index, part) in parts.clone().enumerate() {
        let before = characters;
        for c in part.chars().filter(|c| !c.is_whitespace()) {
            end[characters % ENDING] = c;
            characters += 1;
        }
        if characters == 0 {
            continue;
        }
        if let Some((text, space)) = output.as_mut() {
            if before == 0 {
                if *space {
                    text.push(' ');
                }
                if index > 0 {
                    text.extend(parts.clone().take(index));
                }
            }
            text.push_str(part);
        }
    }
    if characters == 0 {
        return None;
    }
    // Unwritten slots pad a short string on the left, as in Block::end.
    end.rotate_left(characters % ENDING);
    Some((characters, end))
}

fn add_count<K: PartialEq>(counts: &mut Vec<(K, usize)>, key: K, delta: usize) {
    if let Some((_, count)) = counts.iter_mut().find(|(k, _)| *k == key) {
        *count += delta;
    } else {
        counts.push((key, delta));
    }
}

fn lines(model: &StructureModel, pages: &[PageContent]) -> (Vec<Line>, Usual) {
    let mut lines: Vec<Line> = Vec::new();
    // How many characters have a size, in tenths, and are bold or not.
    let mut styles: Vec<((i64, bool), usize)> = Vec::new();
    let mut style_weights: Vec<((i64, bool, u16), usize)> = Vec::new();
    let mut colors: Vec<([u8; 3], usize)> = Vec::new();
    let mut bold: FastMap<usize, (bool, u16)> = FastMap::default();
    let mut last_link_marks: Option<(*const std::sync::Arc<crate::content_model::Mark>, bool)> =
        None;
    each_sequence(model, pages, |number, leaves, element| {
        let page = &pages[number];
        let element = unit(model, element);
        let leaves = leaves.iter().map(|&leaf| &page.leaves[leaf]);
        for leaf in leaves.filter(|leaf| leaf.kind == LeafKind::Text && !leaf.artifact) {
            let mut style = None;
            let mut leaf_color: Option<Option<[u8; 3]>> = None;
            let marks_ptr = leaf.marks.as_ptr();
            let in_link = match last_link_marks {
                Some((ptr, val)) if ptr == marks_ptr => val,
                _ => {
                    let val = leaf
                        .mcid_mark()
                        .and_then(|m| m.owner.as_deref())
                        .and_then(|o| model.index_of(o))
                        .is_some_and(|idx| {
                            std::iter::once(idx).chain(model.ancestors(idx)).any(|a| {
                                matches!(model.elements[a].mapped.as_str(), "Link" | "Reference")
                            })
                        });
                    last_link_marks = Some((marks_ptr, val));
                    val
                }
            };
            for string in 0..leaf.string_count() {
                let Some(bounds) = leaf.bounds(string).map(Bounds::in_order) else {
                    continue;
                };
                let last = lines.last_mut().map(|line| &mut line.block);
                let last = last.filter(|last| {
                    let goes_on = bounds.bottom < last.last.top + bounds.height();
                    last.element == element && last.page == page.page_number && goes_on
                });
                let goes_on = last.is_some();
                let mut beside =
                    last.and_then(|last| Some((neighbours(&last.last, &bounds)?, last)));
                let prefix_only = beside
                    .as_ref()
                    .is_some_and(|(_, last)| !last.is_bold && is_numeric_prefix(&last.text));
                let mut own = String::new();
                let output = match &mut beside {
                    Some((space, last)) if last.characters <= LONGEST => {
                        Some((&mut last.text, *space))
                    }
                    Some(_) => None,
                    None => Some((&mut own, false)),
                };
                let Some((characters, end)) = read_string(text(leaf, string), output) else {
                    continue;
                };
                // A blank or unplaced leaf has no weight in the usual style.
                let (size, is_bold, weight) = *style.get_or_insert_with(|| {
                    let size = effective_font_size_pt(leaf);
                    let font = std::sync::Arc::as_ptr(&leaf.font) as usize;
                    let (is_bold, weight) = *bold
                        .entry(font)
                        .or_insert_with(|| font_bold_and_weight(model.doc, leaf));
                    if is_drawn_bold(leaf, size) {
                        (size, true, weight.max(700))
                    } else {
                        (size, is_bold, weight)
                    }
                });
                let color = *leaf_color.get_or_insert_with(|| {
                    if in_link {
                        None
                    } else {
                        leaf.raw.get_rgb("fillColor").map(quantize_rgb)
                    }
                });
                let tenths = (10.0 * size).round() as i64;
                add_count(&mut styles, (tenths, is_bold), characters);
                add_count(&mut style_weights, (tenths, is_bold, weight), characters);
                if let Some(rgb) = color {
                    add_count(&mut colors, rgb, characters);
                }
                if let Some((_, last)) = beside {
                    last.bounds = union(Some(last.bounds), bounds).unwrap_or(bounds);
                    last.last = bounds;
                    last.characters += characters;
                    last.ends_with(&end, characters);
                    last.size = last.size.min(size);
                    last.bold_after_prefix = if prefix_only {
                        is_bold
                    } else {
                        last.bold_after_prefix && is_bold
                    };
                    last.is_bold &= is_bold;
                    last.weight = last.weight.min(weight);
                    merge_color(
                        &mut last.color,
                        &mut last.color_mixed,
                        color,
                        color.is_none(),
                    );
                    continue;
                }
                let block = Block {
                    element,
                    page: page.page_number,
                    bounds,
                    last: bounds,
                    lines: 1,
                    text: own,
                    characters,
                    end,
                    size,
                    is_bold,
                    weight,
                    bold_after_prefix: is_bold,
                    is_part: false,
                    has_gap: false,
                    color,
                    color_mixed: color.is_none(),
                };
                lines.push(Line {
                    block,
                    goes_on,
                    start: (size, is_bold, weight),
                });
            }
        }
    });
    coalesce_reordered_single_row(model, pages, &mut lines);
    let total_chars: usize = styles.iter().map(|(_, count)| *count).sum();
    if total_chars < 200 {
        // When almost all body text sits inside layout tables (skipped by `each_sequence`),
        // infer the document's usual text style from all non-artifact text leaves.
        let mut page_styles: Vec<((i64, bool), usize)> = Vec::new();
        let mut page_style_weights: Vec<((i64, bool, u16), usize)> = Vec::new();
        let mut page_colors: Vec<([u8; 3], usize)> = Vec::new();
        for page in pages {
            for leaf in page
                .leaves
                .iter()
                .filter(|leaf| leaf.kind == LeafKind::Text && !leaf.artifact)
            {
                let chars: usize = (0..leaf.string_count())
                    .filter_map(|s| read_string(text(leaf, s), None))
                    .map(|(n, _)| n)
                    .sum();
                if chars == 0 {
                    continue;
                }
                let size = effective_font_size_pt(leaf);
                let font = std::sync::Arc::as_ptr(&leaf.font) as usize;
                let (is_bold, weight) = *bold
                    .entry(font)
                    .or_insert_with(|| font_bold_and_weight(model.doc, leaf));
                let (is_bold, weight) = if is_drawn_bold(leaf, size) {
                    (true, weight.max(700))
                } else {
                    (is_bold, weight)
                };
                let tenths = (10.0 * size).round() as i64;
                add_count(&mut page_styles, (tenths, is_bold), chars);
                add_count(&mut page_style_weights, (tenths, is_bold, weight), chars);
                if let Some(rgb) = leaf.raw.get_rgb("fillColor").map(quantize_rgb) {
                    add_count(&mut page_colors, rgb, chars);
                }
            }
        }
        if page_styles.iter().map(|(_, count)| *count).sum::<usize>() > total_chars {
            styles = page_styles;
            style_weights = page_style_weights;
            colors = page_colors;
        }
    }
    // Tie-break on `(count, (tenths, is_bold))` to match BTreeMap::iter().max_by_key order.
    let most = styles.iter().max_by_key(|&(k, count)| (*count, *k));
    let (size, is_bold, weight) = most.map_or((f64::MAX, true, 700), |&((tenths, is_bold), _)| {
        let weight = style_weights
            .iter()
            .filter(|&&((t, b, _), _)| t == tenths && b == is_bold)
            .max_by_key(|&&((_, _, w), count)| (count, w))
            .map_or(if is_bold { 700 } else { 400 }, |&((_, _, w), _)| w);
        (tenths as f64 / 10.0, is_bold, weight)
    });
    let color = colors
        .into_iter()
        .max_by_key(|&(rgb, count)| (count, rgb))
        .map(|(rgb, _)| rgb);
    (
        lines,
        Usual {
            size,
            is_bold,
            weight,
            color,
        },
    )
}

/// Reconstructs visual left-to-right text and ending characters for a single-row LTR element
/// whose marked-content sequences were tagged out of horizontal order (for example small-caps
/// capitals emitted before the surrounding letters of the same words).
fn collect_visual_row_text(
    model: &StructureModel,
    pages: &[PageContent],
    element: usize,
    page_num: u32,
) -> Option<(String, usize, [char; ENDING])> {
    let page = page_by_number(pages, page_num)?;
    let mut pieces: Vec<(Bounds, String)> = Vec::new();
    let mut seen: FastSet<*const usize> = FastSet::default();
    let mut stack = vec![element];
    while let Some(idx) = stack.pop() {
        let el = &model.elements[idx];
        for kid in el.kids.iter().rev() {
            match *kid {
                Kid::Element(child) => {
                    let role = model.elements[child].mapped.as_str();
                    if is_in_a_line(role) || matches!(role, "P" | "Lbl" | "LBody") {
                        stack.push(child);
                    }
                }
                Kid::Content(at) => {
                    let Some(ContentRef::Mcid {
                        page: Some(pg),
                        stream,
                        mcid,
                        ..
                    }) = el.content.get(at)
                    else {
                        continue;
                    };
                    if *pg != page_num {
                        continue;
                    }
                    let Some(leaves) = page.sequence_leaves(*stream, *mcid) else {
                        continue;
                    };
                    if leaves.is_empty() || !seen.insert(leaves.as_ptr()) {
                        continue;
                    }
                    for &leaf_idx in leaves {
                        let leaf = &page.leaves[leaf_idx];
                        if leaf.kind != LeafKind::Text || leaf.artifact {
                            continue;
                        }
                        for s in 0..leaf.string_count() {
                            let Some(bounds) = leaf.bounds(s).map(Bounds::in_order) else {
                                continue;
                            };
                            let mut chunk = String::new();
                            if read_string(text(leaf, s), Some((&mut chunk, false))).is_some() {
                                pieces.push((bounds, chunk));
                            }
                        }
                    }
                }
            }
        }
    }
    if pieces.len() < 2 {
        return None;
    }
    pieces.sort_by(|a, b| a.0.left.total_cmp(&b.0.left));
    let mut out = String::new();
    let mut total = 0usize;
    let mut end = ['\0'; ENDING];
    let mut prev: Option<Bounds> = None;
    for (bounds, chunk) in pieces {
        let space = match prev {
            Some(p) => {
                let n = neighbours(&p, &bounds)?;
                n && !out.ends_with(char::is_whitespace) && !chunk.starts_with(char::is_whitespace)
            }
            None => false,
        };
        if space {
            out.push(' ');
        }
        out.push_str(&chunk);
        for c in chunk.chars().filter(|c| !c.is_whitespace()) {
            end[total % ENDING] = c;
            total += 1;
        }
        prev = Some(match prev {
            Some(p) if p.right > bounds.right => Bounds::new(
                bounds.left,
                bounds.bottom.min(p.bottom),
                p.right,
                bounds.top.max(p.top),
            ),
            _ => bounds,
        });
    }
    if total == 0 {
        return None;
    }
    end.rotate_left(total % ENDING);
    Some((out, total, end))
}

/// Coalesces contiguous `Line` runs of the same element on the same horizontal row when their
/// marked-content sequences jump backwards and interlock inside words with no horizontal column
/// gap, so a single visual heading line is not misclassified as multi-line or tabular (`has_gap`).
fn coalesce_reordered_single_row(
    model: &StructureModel,
    pages: &[PageContent],
    lines: &mut Vec<Line>,
) {
    let mut any = false;
    let mut scan = 0usize;
    while scan < lines.len() {
        let mut next = scan + 1;
        while next < lines.len() && lines[next].goes_on {
            next += 1;
        }
        if next - scan >= 2 && can_coalesce_row(&lines[scan..next]) {
            any = true;
            break;
        }
        scan = next;
    }
    if !any {
        return;
    }
    let old = std::mem::take(lines);
    let mut rebuilt = Vec::with_capacity(old.len());
    let mut iter = old.into_iter().peekable();
    let mut group: Vec<Line> = Vec::new();
    while let Some(first) = iter.next() {
        group.clear();
        group.push(first);
        while iter.peek().is_some_and(|l| l.goes_on) {
            group.push(iter.next().unwrap());
        }
        if group.len() >= 2 {
            if let Some(coalesced) = try_coalesce_row(model, pages, &group) {
                rebuilt.push(coalesced);
                continue;
            }
        }
        rebuilt.append(&mut group);
    }
    *lines = rebuilt;
}

fn can_coalesce_row(run: &[Line]) -> bool {
    if run.len() < 2 {
        return false;
    }
    let total_chars: usize = run.iter().map(|l| l.block.characters).sum();
    if total_chars > LONGEST {
        return false;
    }
    let first_b = run[0].block.bounds;
    let mut band = first_b;
    let mut min_h = first_b.height();
    let mut has_backward = false;
    for (idx, l) in run.iter().enumerate() {
        let b = l.block.bounds;
        let h = b.height();
        if h <= 0.0 {
            return false;
        }
        min_h = min_h.min(h);
        let shared = b.top.min(first_b.top) - b.bottom.max(first_b.bottom);
        if shared < 0.5 * h.min(first_b.height()) {
            return false;
        }
        if is_from_right(&l.block.text) {
            return false;
        }
        if idx > 0 && b.left + 0.5 < run[idx - 1].block.bounds.left {
            has_backward = true;
        }
        band = union(Some(band), b).unwrap_or(band);
    }
    if !has_backward || band.height() > 1.8 * min_h {
        return false;
    }
    let mut sorted: Vec<(Bounds, usize)> = run
        .iter()
        .enumerate()
        .map(|(idx, l)| (l.block.bounds, idx))
        .collect();
    sorted.sort_by(|a, b| a.0.left.total_cmp(&b.0.left));
    let mut max_right = sorted[0].0.right;
    let mut max_h = sorted[0].0.height();
    let mut interlocking = false;
    for &(b, _) in &sorted[1..] {
        let gap = b.left - max_right;
        let high = max_h.max(b.height());
        if gap > high {
            return false;
        }
        if gap <= 0.15 * high {
            interlocking = true;
        }
        max_right = max_right.max(b.right);
        max_h = max_h.max(b.height());
    }
    interlocking
}

fn try_coalesce_row(model: &StructureModel, pages: &[PageContent], run: &[Line]) -> Option<Line> {
    if !can_coalesce_row(run) {
        return None;
    }
    let element = run[0].block.element;
    let page = run[0].block.page;
    let (text, characters, end) = collect_visual_row_text(model, pages, element, page)?;
    let mut bounds = run[0].block.bounds;
    let mut size = run[0].block.size;
    let mut is_bold = run[0].block.is_bold;
    let mut weight = run[0].block.weight;
    let mut color = run[0].block.color;
    let mut color_mixed = run[0].block.color_mixed;
    for l in &run[1..] {
        bounds = union(Some(bounds), l.block.bounds).unwrap_or(bounds);
        size = size.min(l.block.size);
        is_bold &= l.block.is_bold;
        weight = weight.min(l.block.weight);
        merge_color(
            &mut color,
            &mut color_mixed,
            l.block.color,
            l.block.color_mixed,
        );
    }
    Some(Line {
        block: Block {
            element,
            page,
            bounds,
            last: bounds,
            lines: 1,
            text,
            characters,
            end,
            size,
            is_bold,
            weight,
            bold_after_prefix: is_bold,
            is_part: false,
            has_gap: false,
            color,
            color_mixed,
        },
        goes_on: false,
        start: (size, is_bold, weight),
    })
}

/// One single-row horizontal segment of a `P` element on a page where multiple `P` elements
/// combine horizontally disjoint text columns on the same visual row.
pub(super) struct RowColumnSegment {
    pub(super) element: usize,
    pub(super) page: u32,
    pub(super) bounds: Bounds,
    pub(super) text: String,
    pub(super) characters: usize,
    pub(super) size: f64,
    pub(super) is_bold: bool,
    pub(super) weight: u16,
    pub(super) from_split_row: bool,
    pub(super) has_regular_peer: bool,
}

/// The text of a document, in the order of its tags.
pub(crate) struct Texts {
    pub(super) blocks: Vec<Block>,
    pub(super) usual: Usual,
    /// The tables of contents that are tagged as such a text, and the elements that are in one.
    pub(super) contents: Vec<Contents>,
    pub(super) entries: FastSet<usize>,
    pub(super) tables: Vec<Table>,
    /// Unmerged column segments on pages with repeated row-merged multi-column `P` elements.
    pub(super) row_columns: Vec<RowColumnSegment>,
}

/// Collects unmerged single-row `P` segments on pages that contain at least four `P` elements
/// merging horizontally disjoint text columns across wide gaps (`>= 2.5x` line height) on the
/// same visual row. Returns empty with zero extra work on normal pages.
fn collect_row_column_segments(
    model: &StructureModel,
    lines: &[Line],
    usual: &Usual,
    entries: &FastSet<usize>,
) -> Vec<RowColumnSegment> {
    const MIN_SPLIT_ROWS_PER_PAGE: usize = 4;
    let is_split_row = |run: &[Line]| -> bool {
        if !(2..=4).contains(&run.len()) {
            return false;
        }
        let first_b = run[0].block.bounds;
        let mut sorted: [Bounds; 4] = [first_b; 4];
        for (slot, l) in sorted.iter_mut().zip(run.iter()) {
            let b = l.block.bounds;
            let min_h = b.height().min(first_b.height());
            let overlap = b.top.min(first_b.top) - b.bottom.max(first_b.bottom);
            if min_h <= 0.0 || overlap < 0.5 * min_h {
                return false;
            }
            *slot = b;
        }
        let slice = &mut sorted[..run.len()];
        slice.sort_by(|a, b| a.left.total_cmp(&b.left));
        slice.windows(2).all(|w| {
            let h = w[0].height().min(w[1].height()).max(1.0);
            w[1].left - w[0].right >= 2.5 * h
        })
    };

    let mut page_split_counts: FastMap<u32, usize> = FastMap::default();
    let mut i = 0;
    while i < lines.len() {
        let mut end = i + 1;
        while end < lines.len() && lines[end].goes_on {
            end += 1;
        }
        let elem = lines[i].block.element;
        if model.elements[elem].mapped == "P"
            && !entries.contains(&elem)
            && is_split_row(&lines[i..end])
        {
            *page_split_counts.entry(lines[i].block.page).or_default() += 1;
        }
        i = end;
    }
    if !page_split_counts
        .values()
        .any(|&c| c >= MIN_SPLIT_ROWS_PER_PAGE)
    {
        return Vec::new();
    }

    let mut out = Vec::new();
    let mut i = 0;
    while i < lines.len() {
        let mut end = i + 1;
        while end < lines.len() && lines[end].goes_on {
            end += 1;
        }
        let run = &lines[i..end];
        let elem = run[0].block.element;
        let page = run[0].block.page;
        if model.elements[elem].mapped == "P"
            && !entries.contains(&elem)
            && page_split_counts
                .get(&page)
                .is_some_and(|&c| c >= MIN_SPLIT_ROWS_PER_PAGE)
        {
            let split = is_split_row(run);
            if split || run.len() == 1 {
                for (idx, l) in run.iter().enumerate() {
                    let has_regular_peer = split
                        && run
                            .iter()
                            .enumerate()
                            .any(|(j, other)| j != idx && !usual.is_unlike(&other.block));
                    out.push(RowColumnSegment {
                        element: l.block.element,
                        page: l.block.page,
                        bounds: l.block.bounds,
                        text: l.block.text.clone(),
                        characters: l.block.characters,
                        size: l.block.size,
                        is_bold: l.block.is_bold,
                        weight: l.block.weight,
                        from_split_row: split,
                        has_regular_peer,
                    });
                }
            }
        }
        i = end;
    }
    out
}

pub(crate) fn texts(
    ctx: &ValidationContext,
    model: &StructureModel,
    pages: &[PageContent],
) -> Texts {
    let (lines, usual) = lines(model, pages);
    let contents = contents(model, &lines);
    let entries = contents.iter().flat_map(|c| &c.elements);
    let entries = entries.copied().collect();
    let tables = tables(ctx, model, pages, &lines);
    let row_columns = collect_row_column_segments(model, &lines, &usual, &entries);
    let mut blocks: Vec<Block> = Vec::new();
    for line in lines {
        let last = blocks.last_mut().filter(|_| line.goes_on);
        let is_part = last
            .as_ref()
            .is_some_and(|last| last.ends_before(&line, &usual));
        let Line { mut block, .. } = line;
        match last {
            Some(last) if !is_part => last.add(block),
            last => {
                if let Some(last) = last {
                    last.is_part = true;
                    block.is_part = true;
                }
                blocks.push(block);
            }
        }
    }
    Texts {
        blocks,
        usual,
        contents,
        entries,
        tables,
        row_columns,
    }
}

/// The size of most of the text, and whether it is bold.
pub(super) struct Usual {
    pub(super) size: f64,
    is_bold: bool,
    pub(super) weight: u16,
    pub(super) color: Option<[u8; 3]>,
}

impl Usual {
    pub(super) fn is_distinct_color(&self, block: &Block) -> bool {
        let (Some(u), Some(b)) = (self.color, block.color) else {
            return false;
        };
        let chroma = b.into_iter().max().unwrap() - b.into_iter().min().unwrap();
        let diff = u
            .into_iter()
            .zip(b)
            .map(|(a, c)| a.abs_diff(c))
            .max()
            .unwrap();
        chroma >= 40 && diff >= 64 && block.size >= 0.98 * self.size
    }

    pub(super) fn is_smaller_than(&self, block: &Block) -> bool {
        block.size >= LARGER * self.size
    }

    pub(super) fn is_less_bold_than(&self, block: &Block) -> bool {
        let smaller = match block.text.contains(char::is_lowercase) {
            true => SMALLER,
            false => SMALLER_CAPITALS,
        };
        let weight_step =
            !self.is_bold && block.weight >= self.weight.saturating_add(200) && block.weight >= 500;
        (block.is_bold && !self.is_bold || weight_step) && block.size >= smaller * self.size
    }

    pub(super) fn is_less_bold_after_prefix(&self, block: &Block) -> bool {
        let smaller = match block.text.contains(char::is_lowercase) {
            true => SMALLER,
            false => SMALLER_CAPITALS,
        };
        block.bold_after_prefix && !self.is_bold && block.size >= smaller * self.size
    }

    /// Whether a text has larger or bold letters.
    pub(super) fn is_unlike(&self, block: &Block) -> bool {
        self.is_smaller_than(block) || self.is_less_bold_than(block)
    }

    pub(super) fn is_bold_style(&self) -> bool {
        self.is_bold
    }

    pub(super) fn is_unlike_segment(&self, seg: &RowColumnSegment) -> bool {
        if seg.size >= LARGER * self.size {
            return true;
        }
        let smaller = match seg.text.contains(char::is_lowercase) {
            true => SMALLER,
            false => SMALLER_CAPITALS,
        };
        let weight_step =
            !self.is_bold && seg.weight >= self.weight.saturating_add(200) && seg.weight >= 500;
        (seg.is_bold && !self.is_bold || weight_step) && seg.size >= smaller * self.size
    }
}

impl Block {
    /// Constructs a minimal text cell block for table detection outside normal paragraph sequences.
    pub(super) fn cell(
        element: usize,
        page: u32,
        bounds: Bounds,
        text: String,
        characters: usize,
    ) -> Self {
        Self {
            element,
            page,
            bounds,
            last: bounds,
            lines: 1,
            text,
            characters,
            end: ['\0'; ENDING],
            size: bounds.height(),
            is_bold: false,
            weight: 400,
            bold_after_prefix: false,
            color: None,
            color_mixed: false,
            is_part: false,
            has_gap: false,
        }
    }

    /// The last characters without spaces, after a few of `\0` if there are not enough.
    pub(super) fn end(&self) -> &[char] {
        &self.end
    }

    /// Adds the last ones of so many characters.
    fn ends_with(&mut self, end: &[char; ENDING], characters: usize) {
        let new = characters.min(ENDING);
        self.end.copy_within(new.., 0);
        self.end[ENDING - new..].copy_from_slice(&end[ENDING - new..]);
    }

    /// Adds the next line.
    fn add(&mut self, line: Block) {
        let same_row = line.bounds.top > self.last.bottom + 0.5 * self.last.height();
        let prefix_only = same_row && !self.is_bold && is_numeric_prefix(&self.text);
        self.has_gap |= same_row;
        if self.characters <= LONGEST {
            self.text.push(' ');
            self.text.push_str(&line.text);
        }
        self.bounds = union(Some(self.bounds), line.bounds).unwrap_or(line.bounds);
        self.last = line.last;
        self.lines += 1;
        self.characters += line.characters;
        self.ends_with(&line.end, line.characters);
        self.size = self.size.min(line.size);
        self.is_bold &= line.is_bold;
        self.weight = self.weight.min(line.weight);
        merge_color(
            &mut self.color,
            &mut self.color_mixed,
            line.color,
            line.color_mixed,
        );
        self.bold_after_prefix = if prefix_only {
            line.is_bold
        } else {
            self.bold_after_prefix && line.is_bold
        };
    }

    /// Whether the next line of the same element starts something else: this is a heading and the
    /// line is text, or the other way round. A few bold words can also fill a line of a paragraph,
    /// but then there is no place for the next word.
    fn ends_before(&self, line: &Line, usual: &Usual) -> bool {
        let next = &line.block;
        let starts_unlike = |(size, is_bold, weight): (f64, bool, u16)| {
            let weight_step = !usual.is_bold
                && (is_bold || weight >= usual.weight.saturating_add(200) && weight >= 500);
            size >= LARGER * usual.size || weight_step && size >= SMALLER * usual.size
        };
        let is_heading = usual.is_unlike(self);
        // The heading of a part can follow that of the whole.
        let is_smaller = is_heading && self.size >= LARGER * line.start.0;
        // A bold heading line followed by regular-weight body text in the same element even when
        // small form labels lowered the document's usual font size.
        let drops_bold = is_heading
            && (self.is_bold && !line.start.1
                || self.weight >= line.start.2.saturating_add(200) && self.weight >= 500)
            && self.size >= 0.95 * line.start.0;
        let gap = self.last.bottom - next.bounds.top;
        let clear_gap = gap > 0.8 * next.bounds.height();
        let is_usual_color = |b: &Block| {
            !usual.is_unlike(b)
                && usual
                    .color
                    .is_some_and(|u| b.color.is_some_and(|c| same_rgb(c, u, 15)))
        };
        let looks_colored_heading_line = |b: &Block| {
            let t = b.text.trim();
            !usual.is_unlike(b)
                && b.lines <= 2
                && b.characters <= LONGEST
                && usual.is_distinct_color(b)
                && !t.ends_with(['.', ',', ';', ':', '?', '!'])
                && !t.contains("://")
                && !t.contains('@')
                && !t.to_ascii_lowercase().contains("www.")
        };
        let is_colored_heading = !is_heading && looks_colored_heading_line(self);
        let color_change = if is_colored_heading {
            clear_gap && is_usual_color(next)
        } else {
            !is_heading
                && clear_gap
                && looks_colored_heading_line(next)
                && !self
                    .color
                    .zip(next.color)
                    .is_some_and(|(a, b)| same_rgb(a, b, 15))
        };
        let changes = match is_heading {
            true => !starts_unlike(line.start) || drops_bold,
            // Or the last words of a sentence are bold.
            false => {
                let is_end = matches!(self.end[ENDING - 1], '.' | ':' | '?' | '!' | ';' | ')');
                usual.is_unlike(next) && (is_end || clear_gap) || color_change
            }
        };
        let letters = next.text.chars().count().max(1) as f64;
        let word = next.text.split_whitespace().next();
        let word = word.map_or(0.0, |word| word.chars().count() as f64);
        let width = next.bounds.width() * (word + 1.0) / letters;
        let right = self.bounds.right.max(next.bounds.right);
        let disjoint_x = self.last.right <= next.bounds.left || next.bounds.right <= self.last.left;
        let separate_banner = is_heading && clear_gap && disjoint_x;
        // A large display title beside smaller horizontally disjoint masthead metadata (such as an
        // agency name or form code across a logo gap on the same row) inside one container element.
        let side_masthead = is_heading
            && self.lines <= 2
            && self.characters >= 3
            && self.size >= 1.5 * usual.size
            && self.size >= 1.5 * line.start.0
            && next.bounds.left > self.last.right + self.last.height()
            && next.bounds.bottom <= self.last.top
            && next.bounds.top >= self.last.bottom;
        let centered_above = drops_bold && self.bounds.left > next.bounds.left + 2.0 * self.size;
        let separated = clear_gap || self.last.right + width < right || centered_above;
        side_masthead
            || next.bounds.top < self.last.bottom + 0.5 * self.last.height()
                && (is_smaller || separate_banner || changes && separated)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_line_keeps_the_last_nonblank_characters_and_the_original_text() {
        for n in [0, 1, 11, 12, 13, 24, 25, 1000] {
            let parts: Vec<_> = ["a", "é", "漢", "א", ".", "ß", "7"]
                .into_iter()
                .cycle()
                .take(n)
                .collect();
            let mut line = "before".to_owned();
            let visits = std::cell::Cell::new(0);
            let pieces = parts
                .iter()
                .copied()
                .inspect(|_| visits.set(visits.get() + 1));
            let result = read_string(pieces, Some((&mut line, true)));
            assert_eq!(visits.get(), n);
            if n == 0 {
                assert!(result.is_none());
                assert_eq!(line, "before");
                continue;
            }
            let (count, end) = result.unwrap();
            assert_eq!(count, n);
            assert_eq!(line, format!("before {}", parts.concat()));
            let mut expected = ['\0'; ENDING];
            for (slot, c) in expected.iter_mut().rev().zip(parts.concat().chars().rev()) {
                *slot = c;
            }
            assert_eq!(end, expected);
            assert_eq!(read_string(parts.iter().copied(), None), result);
        }
    }

    #[test]
    fn blank_strings_do_not_add_spaces_and_one_glyph_can_have_several_letters() {
        let mut line = "abc".to_owned();
        let initial = line.capacity();
        let only_spaces = " ".repeat(4096);
        assert!(read_string([only_spaces.as_str()].into_iter(), Some((&mut line, true))).is_none());
        assert_eq!(line.capacity(), initial);
        let blank = [" ", "\t", "\u{a0}", "\u{2003}"];
        assert_eq!(
            read_string(blank.into_iter(), Some((&mut line, true))),
            None
        );
        assert_eq!(line, "abc");
        let pieces = ["\u{a0}", "fi", " ", "é", "e\u{301}", "\n"];
        let (count, end) = read_string(pieces.into_iter(), Some((&mut line, false))).unwrap();
        assert_eq!(count, 5);
        assert_eq!(line, "abc\u{a0}fi ée\u{301}\n");
        assert_eq!(&end[ENDING - 5..], &['f', 'i', 'é', 'e', '\u{301}']);
    }

    #[test]
    fn infers_weight_from_font_name_suffixes() {
        assert_eq!(font_name_weight("NXJHNB+HelveticaNeueLTPro-Lt"), Some(300));
        assert_eq!(font_name_weight("NXJHNB+HelveticaNeueLTPro-Md"), Some(500));
        assert_eq!(font_name_weight("FCECKI+MyriadSet-Semibold"), Some(600));
        assert_eq!(font_name_weight("LVJYKJ+SourceSansPro-Light"), Some(300));
        assert_eq!(font_name_weight("XGCFNC+CMGSans-MediumItalic"), None);
        assert_eq!(font_name_weight("FCEEBL+MyriadSet-SemiboldItalic"), None);
        assert_eq!(font_name_weight("Helvetica"), None);
    }
}
