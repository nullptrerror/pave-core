// Copyright 2026 Matias Miranda Noriega (NullPtrError)
// SPDX-License-Identifier: MPL-2.0

//! Note checks: `note-id` (PDF/UA), `note-label`, `note-reference`, `note-tagging`, and
//! `note-text` (Quality).

use crate::collector::IssueCollector;
use crate::content_model::{union, LeafKind, PageContent};
use crate::context::ValidationContext;
use crate::fasthash::{FastMap, FastSet};
use crate::models::{quoted, Bounds, Occurrence};
use crate::pdf_utils::{get_array, get_dict, get_dict_entry, string_key, StringKey};
use crate::rules::artifacted::text as leaf_text;
use crate::rules::contrast::effective_font_size_pt;
use crate::rules::destinations::{Destinations, Target};
use crate::rules::lists::trimmed;
use crate::rules::readable::Readable;
use crate::rules::reading_order::turned;
use crate::rules::text::page_by_number;
use crate::structure_model::{ContentRef, Kid, StructureModel};
use std::collections::BTreeMap;

pub fn check_notes(
    ctx: &ValidationContext,
    model: &StructureModel,
    readable: &Readable,
    collector: &mut IssueCollector,
) {
    if !model
        .elements
        .iter()
        .any(|element| element.mapped == "Note")
    {
        return;
    }
    let doc = model.doc;
    let destinations = Destinations::new(doc, ctx.catalog);
    let mut targets: BTreeMap<u32, Vec<Target>> = BTreeMap::new();
    let pages = ctx.pages.values();
    for page in pages.filter_map(|&page| get_dict(doc, doc.get_object(page).ok()?)) {
        for annotation in ctx.page_annotations(page) {
            let link = get_dict(doc, annotation).and_then(|a| destinations.of_link(model, a));
            if let Some(target) = link.flatten() {
                targets.entry(target.page).or_default().push(target);
            }
        }
    }
    let mut notes: BTreeMap<u32, Vec<(Bounds, usize)>> = BTreeMap::new();
    let mut seen_note_ids: FastSet<StringKey> = FastSet::default();
    for index in 0..model.elements.len() {
        if model.elements[index].mapped != "Note" {
            continue;
        }
        // PDF 2.0 has an own type for notes. `/Ref` connects them, so they need no `/ID`.
        let is_new = model.elements[index].pdf2_type().is_some();
        let id = model
            .dict(index)
            .and_then(|d| get_dict_entry(doc, d, b"ID"))
            .and_then(string_key)
            .filter(|&(length, _)| length > 0);
        if let Some(id) = id {
            collector.record_pass(&["pdfua"]);
            if !seen_note_ids.insert(id) {
                let id = model.text_entry(index, b"ID").unwrap_or_default();
                collector.add_element_issue_with(
                    model,
                    index,
                    "note-id-unique/duplicate",
                    "Two or more notes share the same /ID",
                    "failed",
                    &["pdfua"],
                    format!("The /ID is {}", quoted(&id)),
                );
            }
        } else if !is_new {
            collector.add_element_issue(
                model,
                index,
                "note-id/missing",
                "Note has no /ID",
                "failed",
                &["pdfua"],
            );
        }
        // There is no note if it only has a blank.
        if readable.is_blank(index) {
            continue;
        }
        if has_lbl(model, index) {
            collector.record_pass(&["quality"]);
        } else {
            collector.add_element_issue(
                model,
                index,
                "note-label/missing",
                "Note has no label (Lbl)",
                "warning",
                &["quality"],
            );
        }
        let refers = |note: &lopdf::Dictionary| {
            get_dict_entry(doc, note, b"Ref")
                .and_then(|to| get_array(doc, to))
                .is_some_and(|to| !to.is_empty())
        };
        if is_new && model.dict(index).is_some_and(refers) {
            collector.record_pass(&["quality"]);
            continue;
        }
        let Some(page) = model.first_page(index) else {
            continue;
        };
        let Some(bounds) = model.pages(index).bounds_on(page) else {
            continue;
        };
        notes.entry(page).or_default().push((bounds, index));
    }
    for (page, page_notes) in &notes {
        let page_targets = targets.get(page).map(Vec::as_slice).unwrap_or(&[]);
        for &(bounds, index) in page_notes {
            if page_targets.iter().any(|target| target.is_at(bounds)) {
                collector.record_pass(&["quality"]);
            } else {
                collector.add_element_issue(
                    model,
                    index,
                    "note-reference/none",
                    "No link leads to this note",
                    "warning",
                    &["quality"],
                );
            }
        }
    }
}

fn has_lbl(model: &StructureModel, index: usize) -> bool {
    model.elements[index].children.iter().any(|&child| {
        let role = model.elements[child].mapped.as_str();
        crate::rules::document::STANDARD_TYPES.contains(&role)
            && (role == "Lbl" || has_lbl(model, child))
    })
}

/// How the leading note number of a paragraph inside a `Note` is formatted.
#[derive(Clone, Copy, PartialEq, Eq)]
enum MarkerStyle {
    /// Smaller font size or raised baseline relative to the note body (superscript).
    Super,
    /// Same-size number with explicit opening/closing delimiter (`1.`, `1)`, `[1]`, `(1)`).
    Punct(Option<u8>, u8),
}

#[derive(Clone, Copy)]
struct NoteMarker {
    num: u32,
    style: MarkerStyle,
    left: f64,
}

struct TextPiece {
    page: u32,
    bounds: Bounds,
    fs: f64,
    text: String,
}

/// Warns when a single `Note` (or `FENote`) element holds multiple consecutive numbered note
/// paragraphs (ISO 32000-1, Table 338; ISO 32000-2, 14.8.4.7.2). Reports one occurrence per page
/// spanned by the grouped notes so multi-page endnote containers are located on every page.
pub(crate) fn check_combined_notes(
    model: &StructureModel,
    pages: &[PageContent],
    collector: &mut IssueCollector,
) {
    if !model.elements.iter().any(|e| e.mapped == "Note") {
        return;
    }
    for note_idx in 0..model.elements.len() {
        if model.elements[note_idx].mapped != "Note" {
            continue;
        }
        if has_descendant_note(model, note_idx) {
            continue;
        }
        let (lbl_count, p_kids) = direct_note_parts(model, note_idx);
        // A Note with a single explicit Lbl already labels one note; numbered paragraphs inside it
        // are sub-items of that single note.
        if lbl_count == 1 || p_kids.len() < 2 {
            continue;
        }
        check_note_paragraphs(model, pages, note_idx, &p_kids, collector);
    }
}

fn has_descendant_note(model: &StructureModel, index: usize) -> bool {
    let mut stack: Vec<usize> = model.elements[index].children.clone();
    let mut seen = 0usize;
    while let Some(el) = stack.pop() {
        seen += 1;
        if seen > 500 {
            return false;
        }
        if model.elements[el].mapped == "Note" {
            return true;
        }
        stack.extend(model.elements[el].children.iter().copied());
    }
    false
}

/// Collects direct `P` kids and counts direct `Lbl` kids of `note_idx`, unwrapping `Div` and
/// `NonStruct` wrappers up to 4 levels deep in forward structure order.
fn direct_note_parts(model: &StructureModel, note_idx: usize) -> (usize, Vec<usize>) {
    let mut lbl_count = 0usize;
    let mut p_kids = Vec::new();
    let mut stack: Vec<(usize, usize, u8)> = vec![(note_idx, 0, 0)];
    let mut visited = 0usize;
    while let Some((el, next, depth)) = stack.pop() {
        let Some(&kid) = model.elements[el].kids.get(next) else {
            continue;
        };
        stack.push((el, next + 1, depth));
        let Kid::Element(child) = kid else {
            continue;
        };
        visited += 1;
        if visited > 2_000 {
            break;
        }
        match model.elements[child].mapped.as_str() {
            "P" => p_kids.push(child),
            "Lbl" => lbl_count += 1,
            "Div" | "NonStruct" if depth < 4 => stack.push((child, 0, depth + 1)),
            _ => {}
        }
    }
    (lbl_count, p_kids)
}

/// Extracts leading visible text pieces from paragraph `p_idx` in forward structure order,
/// descending through inline wrappers while skipping nested lists, tables, figures, and notes.
fn leading_pieces(model: &StructureModel, p_idx: usize, pages: &[PageContent]) -> Vec<TextPiece> {
    const MAX_ELEMENTS: usize = 200;
    const MAX_PIECES: usize = 48;
    let mut out = Vec::new();
    let mut stack: Vec<(usize, usize)> = vec![(p_idx, 0)];
    let mut visited = 0usize;
    let mut alpha_seen = 0usize;

    while let Some((el, next)) = stack.pop() {
        let element = &model.elements[el];
        let Some(&kid) = element.kids.get(next) else {
            continue;
        };
        stack.push((el, next + 1));
        match kid {
            Kid::Element(child) => {
                visited += 1;
                if visited > MAX_ELEMENTS {
                    break;
                }
                let role = model.elements[child].mapped.as_str();
                if matches!(
                    role,
                    "Span" | "Link" | "Reference" | "Quote" | "Code" | "NonStruct" | "Div"
                ) {
                    stack.push((child, 0));
                }
            }
            Kid::Content(ci) => {
                let Some(ContentRef::Mcid {
                    page: Some(page_num),
                    stream,
                    mcid,
                    ..
                }) = element.content.get(ci)
                else {
                    continue;
                };
                let Some(page) = page_by_number(pages, *page_num) else {
                    continue;
                };
                let Some(leaf_ids) = page.sequence_leaves(*stream, *mcid) else {
                    continue;
                };
                for &leaf_id in leaf_ids {
                    let leaf = &page.leaves[leaf_id];
                    if leaf.kind != LeafKind::Text || leaf.artifact {
                        continue;
                    }
                    let fs = effective_font_size_pt(leaf);
                    for i in 0..leaf.string_count() {
                        let Some(raw_rect) = leaf.bounds(i).map(Bounds::in_order) else {
                            continue;
                        };
                        let text: String = leaf_text(leaf, i).collect();
                        if trimmed(&text).is_empty() {
                            continue;
                        }
                        alpha_seen += text.chars().filter(|c| c.is_alphabetic()).count();
                        out.push(TextPiece {
                            page: *page_num,
                            bounds: turned(&raw_rect, page.rotation),
                            fs,
                            text,
                        });
                        if out.len() >= MAX_PIECES || (out.len() >= 4 && alpha_seen >= 24) {
                            return out;
                        }
                    }
                }
            }
        }
    }
    out
}

/// Parses a positive note integer (`1..=999`, no leading zero).
fn parse_note_number(digits: &str) -> Option<u32> {
    if digits.is_empty()
        || digits.len() > 3
        || digits.starts_with('0')
        || !digits.bytes().all(|b| b.is_ascii_digit())
    {
        return None;
    }
    digits
        .parse::<u32>()
        .ok()
        .filter(|&n| (1..=999).contains(&n))
}

/// Attempts to parse a leading note number from a non-blank paragraph's leading text pieces.
fn parse_note_marker(pieces: &[TextPiece]) -> Option<NoteMarker> {
    let first = pieces.first()?;
    let first_trim = trimmed(&first.text);
    if first_trim.is_empty() {
        return None;
    }

    // Case 1: Leading superscript or smaller-font note number in its own piece (e.g. Word
    // `Superscript (= Span) "10"` or `6.48 pt` raised above `10 pt` body text).
    let stripped = first_trim
        .trim_start_matches(['(', '['])
        .trim_end_matches(['.', ')', ']']);
    if let Some(num) = parse_note_number(stripped) {
        if let Some(body_idx) =
            pieces.iter().enumerate().skip(1).find_map(|(i, p)| {
                (p.page == first.page && !trimmed(&p.text).is_empty()).then_some(i)
            })
        {
            let body = &pieces[body_idx];
            let body_trim = trimmed(&body.text);
            let same_line = body.bounds.left >= first.bounds.left - 2.0
                && body.bounds.bottom <= first.bounds.top + 0.5 * body.bounds.height()
                && body.bounds.top >= first.bounds.bottom - 0.5 * body.bounds.height();
            let smaller = first.fs > 0.0 && body.fs > 0.0 && first.fs < 0.9 * body.fs;
            let raised = first.bounds.bottom > body.bounds.bottom + 0.15 * body.bounds.height();
            let body_starts_text = !body_trim.starts_with(|c: char| {
                c.is_ascii_digit() || matches!(c, '.' | ',' | '%' | '/' | '-')
            });
            let has_letters = pieces[body_idx..]
                .iter()
                .flat_map(|p| p.text.chars())
                .filter(|c| c.is_alphabetic())
                .nth(1)
                .is_some();
            if same_line && (smaller || raised) && body_starts_text && has_letters {
                return Some(NoteMarker {
                    num,
                    style: MarkerStyle::Super,
                    left: first.bounds.left,
                });
            }
        }
    }

    // Case 2: Same-size explicitly punctuated note number (`1. Text`, `1) Text`, `[1] Text`,
    // `(1) Text`) followed by whitespace or a gap and prose text.
    let mut line = String::new();
    let mut prev_right = first.bounds.right;
    let first_h = first.bounds.height().max(1.0);
    for (idx, p) in pieces.iter().enumerate() {
        if p.page != first.page {
            break;
        }
        if idx > 0 {
            let line_h = first_h.max(p.bounds.height());
            let vertical_dist = (p.bounds.bottom - first.bounds.bottom).abs();
            if vertical_dist > 0.7 * line_h {
                break;
            }
            if p.bounds.left - prev_right > 0.15 * line_h
                && !line.ends_with(char::is_whitespace)
                && !p.text.starts_with(char::is_whitespace)
            {
                line.push(' ');
            }
            prev_right = prev_right.max(p.bounds.right);
        }
        line.push_str(&p.text);
        if line.len() >= 80 {
            break;
        }
    }
    let s = trimmed(&line);
    let (open, rest) = match s.as_bytes().first() {
        Some(&b'(') => (Some(b'('), &s[1..]),
        Some(&b'[') => (Some(b'['), &s[1..]),
        _ => (None, s),
    };
    let digit_len = rest.bytes().take_while(u8::is_ascii_digit).count();
    let num = parse_note_number(&rest[..digit_len])?;
    let after_digits = &rest[digit_len..];
    let close = *after_digits.as_bytes().first()?;
    let valid_delim = matches!(
        (open, close),
        (None, b'.' | b')') | (Some(b'('), b')') | (Some(b'['), b']')
    );
    if !valid_delim {
        return None;
    }
    let after_delim = &after_digits[1..];
    // Require whitespace after delimiter (rejects decimals like `1.2` or `3.5`).
    if !after_delim.starts_with(char::is_whitespace) {
        return None;
    }
    let rest_body = trimmed(after_delim);
    if rest_body.is_empty()
        || rest_body
            .chars()
            .filter(|c| c.is_alphabetic())
            .nth(1)
            .is_none()
    {
        // Check if body letters continue in subsequent pieces of the same paragraph.
        let total_letters = pieces
            .iter()
            .flat_map(|p| p.text.chars())
            .filter(|c| c.is_alphabetic())
            .nth(1)
            .is_some();
        if !total_letters {
            return None;
        }
    }
    Some(NoteMarker {
        num,
        style: MarkerStyle::Punct(open, close),
        left: first.bounds.left,
    })
}

fn check_note_paragraphs(
    model: &StructureModel,
    pages: &[PageContent],
    note_idx: usize,
    p_kids: &[usize],
    collector: &mut IssueCollector,
) {
    struct GroupedNote {
        num: u32,
        start_page: u32,
        bounds: Option<Bounds>,
    }

    let mut non_blank = Vec::new();
    for &p_idx in p_kids {
        let pieces = leading_pieces(model, p_idx, pages);
        if pieces.is_empty() {
            continue;
        }
        let start_page = pieces[0].page;
        let marker = parse_note_marker(&pieces);
        non_blank.push((p_idx, start_page, marker));
    }
    if non_blank.len() < 2 {
        return;
    }

    let Some(first_marker) = non_blank[0].2 else {
        return;
    };
    let mut expected = first_marker.num + 1;
    let expected_style = first_marker.style;
    let ref_left = first_marker.left;

    let mut grouped = vec![GroupedNote {
        num: first_marker.num,
        start_page: non_blank[0].1,
        bounds: model.pages(non_blank[0].0).bounds_on(non_blank[0].1),
    }];

    for &(p_idx, start_page, marker) in &non_blank[1..] {
        match marker {
            Some(m)
                if m.num == expected
                    && m.style == expected_style
                    && (m.left - ref_left).abs() <= 24.0 =>
            {
                grouped.push(GroupedNote {
                    num: m.num,
                    start_page,
                    bounds: model.pages(p_idx).bounds_on(start_page),
                });
                expected += 1;
            }
            Some(m) if m.num < expected => {
                // Numbering restarted (for example a 1., 2. sub-list inside one note).
                return;
            }
            _ => {
                // Continuation paragraph belonging to the current note.
                if let Some(last) = grouped.last_mut() {
                    if let Some(b) = model.pages(p_idx).bounds_on(last.start_page) {
                        last.bounds = union(last.bounds, b);
                    }
                }
            }
        }
    }

    if grouped.len() < 2 {
        return;
    }

    // Group reported notes by the page each note starts on so multi-page containers locate each
    // page's notes with accurate bounding boxes.
    let mut by_page: BTreeMap<u32, (usize, u32, u32, Option<Bounds>)> = BTreeMap::new();
    for note in &grouped {
        let entry = by_page
            .entry(note.start_page)
            .or_insert((0, note.num, note.num, None));
        entry.0 += 1;
        entry.1 = entry.1.min(note.num);
        entry.2 = entry.2.max(note.num);
        if let Some(b) = note.bounds {
            entry.3 = union(entry.3, b);
        }
    }

    let total_notes = grouped.len();
    let total_pages = by_page.len();
    for (page, (count, first, last, bounds)) in by_page {
        let context = if total_pages == 1 {
            format!("Holds {total_notes} notes ({first} to {last})")
        } else if count >= 2 {
            format!(
                "Holds {count} notes on this page ({first} to {last}), {total_notes} in the Note"
            )
        } else {
            format!("Holds note {first} on this page, {total_notes} in the Note")
        };
        let place = Occurrence::at(Some(page), bounds)
            .in_element(note_idx)
            .about(context);
        collector.add_issue(
            "note-text/several",
            "One Note element holds more than one note",
            "warning",
            &["quality"],
            model.named(note_idx, place),
        );
    }
}

/// Whether `index` or any ancestor has a role in `roles`.
fn has_ancestor_role(model: &StructureModel, index: usize, roles: &[&str]) -> bool {
    std::iter::once(index)
        .chain(model.ancestors(index))
        .any(|idx| roles.contains(&model.elements[idx].mapped.as_str()))
}

/// Parses a superscript footnote reference marker (`1`, `1)`, `(1)`, `[1]`) into `(num, delimited)`.
fn parse_sup_ref(text: &str) -> Option<(u32, bool)> {
    let s = trimmed(text);
    if s.is_empty() || s.len() > 5 {
        return None;
    }
    if let Some(inner) = s.strip_prefix('(').and_then(|t| t.strip_suffix(')')) {
        return parse_note_number(inner)
            .filter(|&n| n <= 99)
            .map(|n| (n, true));
    }
    if let Some(inner) = s.strip_prefix('[').and_then(|t| t.strip_suffix(']')) {
        return parse_note_number(inner)
            .filter(|&n| n <= 99)
            .map(|n| (n, true));
    }
    if let Some(inner) = s.strip_suffix(')') {
        return parse_note_number(inner)
            .filter(|&n| n <= 99)
            .map(|n| (n, true));
    }
    parse_note_number(s)
        .filter(|&n| n <= 99)
        .map(|n| (n, false))
}

/// Whether `host` text immediately before a superscript can legitimately carry a footnote callout.
fn is_valid_ref_host(host: &str, delimited: bool) -> bool {
    const UNITS: &[&str] = &[
        "m", "cm", "mm", "km", "ft", "in", "mi", "yd", "kg", "g", "mg", "ml", "l", "s", "hz", "pa",
        "co", "no", "so", "po", "nh", "h", "o", "n", "c", "fe", "ca", "na", "mg", "al", "si", "k",
        "cl", "br", "oh", "x", "y", "z", "r", "e", "pi",
    ];
    let s = host.trim_end();
    let Some(last) = s.chars().last() else {
        return false;
    };
    if delimited {
        return last.is_alphanumeric()
            || matches!(
                last,
                ')' | ']' | '.' | ',' | '%' | '"' | '\'' | '\u{201D}' | '\u{2019}' | '\u{00BB}'
            );
    }
    if last.is_ascii_digit() {
        return false;
    }
    if matches!(
        last,
        ')' | ']' | '.' | ',' | '%' | '"' | '\'' | '\u{201D}' | '\u{2019}' | '\u{00BB}'
    ) {
        return s.chars().any(char::is_alphabetic);
    }
    if !last.is_alphabetic() {
        return false;
    }
    let word_start = s
        .rfind(|c: char| !c.is_alphabetic())
        .map_or(0, |i| i + s[i..].chars().next().map_or(1, char::len_utf8));
    let word = &s[word_start..];
    word.chars().count() >= 2 && !UNITS.contains(&word.to_ascii_lowercase().as_str())
}

struct SupRefInfo {
    /// Highest (largest y in turned upright coordinates) reference bottom on the page.
    top_y: f64,
    host_fs: f64,
}

struct PageNoteContext {
    usual_fs: f64,
    refs: FastMap<u32, SupRefInfo>,
}

/// Scans a page's non-artifact text runs to compute its modal body font size and locate genuine
/// raised smaller-font superscript footnote callouts (excluding notes, formulas, and unit powers).
fn page_note_context(model: &StructureModel, page: &PageContent) -> PageNoteContext {
    struct Run {
        bounds: Bounds,
        fs: f64,
        text: String,
        excluded: bool,
    }

    let mut runs: Vec<Run> = Vec::new();
    let mut fs_counts: Vec<(i64, usize)> = Vec::new();
    let mut owner_excluded: FastMap<usize, bool> = FastMap::default();

    for leaf in &page.leaves {
        if leaf.kind != LeafKind::Text || leaf.artifact {
            continue;
        }
        let fs = effective_font_size_pt(leaf);
        if fs <= 0.0 {
            continue;
        }
        let excluded = leaf
            .mcid_mark()
            .and_then(|m| m.owner.as_deref())
            .and_then(|o| model.index_of(o))
            .is_some_and(|idx| {
                *owner_excluded.entry(idx).or_insert_with(|| {
                    has_ancestor_role(model, idx, &["Note", "FENote", "Formula", "Artifact"])
                })
            });
        let tenths = (10.0 * fs).round() as i64;
        for i in 0..leaf.string_count() {
            let Some(raw) = leaf.bounds(i).map(Bounds::in_order) else {
                continue;
            };
            let text: String = leaf_text(leaf, i).collect();
            let non_ws = text.chars().filter(|c| !c.is_whitespace()).count();
            if non_ws == 0 {
                continue;
            }
            if let Some((_, c)) = fs_counts.iter_mut().find(|(t, _)| *t == tenths) {
                *c += non_ws;
            } else {
                fs_counts.push((tenths, non_ws));
            }
            let bounds = turned(&raw, page.rotation);
            // Merge immediately adjacent pieces of the same size on the same baseline (e.g. "2" + ")").
            if let Some(prev) = runs.last_mut() {
                let same_line = (prev.bounds.bottom - bounds.bottom).abs() <= 0.25 * fs
                    && (prev.fs - fs).abs() <= 0.5
                    && prev.excluded == excluded
                    && bounds.left >= prev.bounds.right - 0.25 * fs
                    && bounds.left - prev.bounds.right <= 0.25 * fs;
                if same_line && prev.text.len() + text.len() <= 64 {
                    prev.bounds = union(Some(prev.bounds), bounds).unwrap_or(bounds);
                    prev.text.push_str(&text);
                    continue;
                }
            }
            runs.push(Run {
                bounds,
                fs,
                text,
                excluded,
            });
        }
    }

    let usual_fs = fs_counts
        .into_iter()
        .max_by_key(|&(t, count)| (count, t))
        .map_or(0.0, |(t, _)| t as f64 / 10.0);

    let mut refs: FastMap<u32, SupRefInfo> = FastMap::default();
    if runs.len() < 2 {
        return PageNoteContext { usual_fs, refs };
    }

    for (idx, sup) in runs.iter().enumerate() {
        if sup.excluded {
            continue;
        }
        let Some((num, delimited)) = parse_sup_ref(&sup.text) else {
            continue;
        };
        // Find the closest preceding/same-line host text run immediately to the left of `sup`.
        let mut best_host: Option<(f64, &Run)> = None;
        for (j, host) in runs.iter().enumerate() {
            if j == idx || host.excluded || host.fs <= 0.0 || sup.fs > 0.78 * host.fs {
                continue;
            }
            let h_h = host.bounds.height().max(host.fs);
            let raised = sup.bounds.bottom >= host.bounds.bottom + 0.22 * h_h
                && sup.bounds.top <= host.bounds.top + 0.55 * h_h;
            if !raised {
                continue;
            }
            let dx = sup.bounds.left - host.bounds.right;
            let max_dx = if delimited {
                3.0 * host.fs
            } else {
                1.3 * host.fs
            };
            if dx < -0.5 * host.fs || dx > max_dx {
                continue;
            }
            if !is_valid_ref_host(&host.text, delimited) {
                continue;
            }
            if best_host.is_none_or(|(best_dx, _)| dx.abs() < best_dx) {
                best_host = Some((dx.abs(), host));
            }
        }
        if let Some((_, host)) = best_host {
            refs.entry(num)
                .and_modify(|info| {
                    info.top_y = info.top_y.max(sup.bounds.bottom);
                    info.host_fs = info.host_fs.max(host.fs);
                })
                .or_insert(SupRefInfo {
                    top_y: sup.bounds.bottom,
                    host_fs: host.fs,
                });
        }
    }

    PageNoteContext { usual_fs, refs }
}

/// Marker plus prose summary extracted from a candidate untagged footnote paragraph or table row.
struct UntaggedNoteCandidate {
    num: u32,
    style: MarkerStyle,
    left: f64,
    body_left: f64,
    body_fs: f64,
    preview: String,
}

/// Parses an untagged footnote marker (`1 : ...`, `1: ...`, `1) ...`, `1. ...`, `(1) ...`,
/// `[1] ...`, or leading superscript `1 ...`) from `pieces`, requiring real prose (`>= 12`
/// letters and `>= 2` words).
fn parse_untagged_note(pieces: &[TextPiece]) -> Option<UntaggedNoteCandidate> {
    let first = pieces.first()?;
    let first_trim = trimmed(&first.text);
    if first_trim.is_empty() {
        return None;
    }

    // Assemble the first line across pieces (preserving spaces at gaps).
    let mut line = String::new();
    let mut prev_right = first.bounds.right;
    let first_h = first.bounds.height().max(1.0);
    for (idx, p) in pieces.iter().enumerate() {
        if p.page != first.page {
            break;
        }
        if idx > 0 {
            let line_h = first_h.max(p.bounds.height());
            let vertical_dist = (p.bounds.bottom - first.bounds.bottom).abs();
            if vertical_dist > 0.7 * line_h {
                break;
            }
            if p.bounds.left - prev_right > 0.15 * line_h
                && !line.ends_with(char::is_whitespace)
                && !p.text.starts_with(char::is_whitespace)
            {
                line.push(' ');
            }
            prev_right = prev_right.max(p.bounds.right);
        }
        line.push_str(&p.text);
        if line.len() >= 100 {
            break;
        }
    }
    let all_letters = pieces
        .iter()
        .flat_map(|p| p.text.chars())
        .filter(|c| c.is_alphabetic())
        .count();
    let all_words = line
        .split_whitespace()
        .filter(|w| w.chars().any(char::is_alphabetic))
        .count();
    if all_letters < 12 || all_words < 2 {
        return None;
    }
    let preview: String = trimmed(&line).chars().take(60).collect();

    // Try standard marker first (superscript or `1.`, `1)`, `[1]`, `(1)`).
    if let Some(m) = parse_note_marker(pieces) {
        if m.num <= 99 {
            let body_piece = if m.style == MarkerStyle::Super {
                pieces.get(1).unwrap_or(first)
            } else {
                first
            };
            return Some(UntaggedNoteCandidate {
                num: m.num,
                style: m.style,
                left: m.left,
                body_left: body_piece.bounds.left,
                body_fs: body_piece.fs,
                preview,
            });
        }
    }

    // Also accept colon-separated footnote labels such as `"1 : Economie Sociale et Solidaire"` or
    // `"1: Economie..."`.
    let s = trimmed(&line);
    let digit_len = s.bytes().take_while(u8::is_ascii_digit).count();
    let num = parse_note_number(&s[..digit_len]).filter(|&n| n <= 99)?;
    let after_digits = s[digit_len..].trim_start();
    let after_colon = after_digits.strip_prefix(':')?;
    if !after_colon.starts_with(char::is_whitespace) {
        return None;
    }
    let body = trimmed(after_colon);
    let body_letters = body.chars().filter(|c| c.is_alphabetic()).count();
    if body_letters < 10 {
        return None;
    }
    Some(UntaggedNoteCandidate {
        num,
        style: MarkerStyle::Punct(None, b':'),
        left: first.bounds.left,
        body_left: first.bounds.left,
        body_fs: first.fs,
        preview,
    })
}

/// Parses a two-cell footnote table row (`TD[0] = "1)"`, `TD[1] = "le certificat..."`).
fn parse_two_cell_note_row(c0: &[TextPiece], c1: &[TextPiece]) -> Option<UntaggedNoteCandidate> {
    let p0 = c0.first()?;
    let p1 = c1.first()?;
    if p0.page != p1.page {
        return None;
    }
    let label_text: String = c0.iter().map(|p| p.text.as_str()).collect();
    let label = trimmed(&label_text);
    let (num, style) =
        if let Some(inner) = label.strip_prefix('(').and_then(|t| t.strip_suffix(')')) {
            (
                parse_note_number(inner)?,
                MarkerStyle::Punct(Some(b'('), b')'),
            )
        } else if let Some(inner) = label.strip_prefix('[').and_then(|t| t.strip_suffix(']')) {
            (
                parse_note_number(inner)?,
                MarkerStyle::Punct(Some(b'['), b']'),
            )
        } else if let Some(inner) = label.strip_suffix(')') {
            (parse_note_number(inner)?, MarkerStyle::Punct(None, b')'))
        } else if let Some(inner) = label.strip_suffix('.') {
            (parse_note_number(inner)?, MarkerStyle::Punct(None, b'.'))
        } else {
            let inner = label.strip_suffix(':')?;
            (
                parse_note_number(inner.trim_end())?,
                MarkerStyle::Punct(None, b':'),
            )
        };
    if num > 99 {
        return None;
    }
    let body_text: String = c1.iter().map(|p| p.text.as_str()).collect();
    let body = trimmed(&body_text);
    let letters = body.chars().filter(|c| c.is_alphabetic()).count();
    let words = body
        .split_whitespace()
        .filter(|w| w.chars().any(char::is_alphabetic))
        .count();
    if letters < 12 || words < 2 {
        return None;
    }
    let preview: String = format!("{label} {body}").chars().take(60).collect();
    Some(UntaggedNoteCandidate {
        num,
        style,
        left: p0.bounds.left,
        body_left: p1.bounds.left,
        body_fs: p1.fs,
        preview,
    })
}

/// Warns when footnotes paired with raised superscript references on the same page are tagged as
/// plain paragraphs (`P`) or consecutive table rows (`TR`/`TD`) instead of `Note` / `FENote`
/// (ISO 32000-1, Table 338; ISO 32000-2, 14.8.4.7.2; WCAG 2.2, 1.3.1).
pub(crate) fn check_untagged_notes(
    model: &StructureModel,
    pages: &[PageContent],
    collector: &mut IssueCollector,
) {
    let mut page_ctx: FastMap<u32, PageNoteContext> = FastMap::default();
    for page in pages {
        let ctx = page_note_context(model, page);
        if !ctx.refs.is_empty() {
            page_ctx.insert(page.page_number, ctx);
        }
    }
    if page_ctx.is_empty() {
        return;
    }

    // Track A: standalone smaller-font `P` footnotes strictly below their matching superscript callout.
    const EXCLUDED_P_ANCESTORS: &[&str] = &[
        "Note", "FENote", "L", "LI", "Table", "TOC", "TOCI", "H", "H1", "H2", "H3", "H4", "H5",
        "H6", "Caption", "Formula",
    ];
    struct PCandidate {
        elem: usize,
        bounds: Bounds,
        note: UntaggedNoteCandidate,
        matched: bool,
        smaller: bool,
    }
    let mut p_by_page: BTreeMap<u32, Vec<PCandidate>> = BTreeMap::new();
    for idx in 0..model.elements.len() {
        if model.elements[idx].mapped != "P" {
            continue;
        }
        let Some(pg) = model.first_page(idx) else {
            continue;
        };
        let Some(pctx) = page_ctx.get(&pg) else {
            continue;
        };
        if has_ancestor_role(model, idx, EXCLUDED_P_ANCESTORS) {
            continue;
        }
        let pieces = leading_pieces(model, idx, pages);
        let Some(note) = parse_untagged_note(&pieces) else {
            continue;
        };
        let Some(raw_bounds) = model.pages(idx).bounds_on(pg) else {
            continue;
        };
        let Some(page) = page_by_number(pages, pg) else {
            continue;
        };
        let t_bounds = turned(&raw_bounds, page.rotation);
        let page_area = page
            .crop_box
            .or(page.media_box)
            .map(|b| turned(&b.in_order(), page.rotation));
        let in_lower_half = page_area.is_some_and(|a| t_bounds.top <= a.bottom + 0.52 * a.height());
        let matched = pctx.refs.get(&note.num).is_some_and(|r| {
            t_bounds.top < r.top_y - 2.0
                && (note.body_fs <= 0.85 * r.host_fs
                    || (note.style == MarkerStyle::Super && in_lower_half))
        });
        let smaller = pctx.usual_fs > 0.0
            && (note.body_fs <= 0.85 * pctx.usual_fs
                || (note.style == MarkerStyle::Super && in_lower_half));
        p_by_page.entry(pg).or_default().push(PCandidate {
            elem: idx,
            bounds: raw_bounds,
            note,
            matched,
            smaller,
        });
    }

    for (pg, cands) in p_by_page {
        for (i, c) in cands.iter().enumerate() {
            if !c.matched || !c.smaller {
                continue;
            }
            // Reject numbered lists where a neighbouring aligned paragraph carries an unmatched
            // sequential number (`N+1` or `N-1`) with the same marker style.
            let has_unmatched_neighbor = cands.iter().enumerate().any(|(j, other)| {
                j != i
                    && !other.matched
                    && other.note.style == c.note.style
                    && (other.note.left - c.note.left).abs() <= 24.0
                    && (other.note.num == c.note.num + 1
                        || c.note.num > 1 && other.note.num + 1 == c.note.num)
            });
            if has_unmatched_neighbor {
                continue;
            }
            let context = format!(
                "Note {} ({}) is tagged as P",
                c.note.num,
                quoted(&c.note.preview)
            );
            let place = Occurrence::at(Some(pg), Some(c.bounds))
                .in_element(c.elem)
                .about(context);
            collector.add_issue(
                "note-tagging/untagged",
                "Footnote is not tagged as a Note",
                "warning",
                &["quality"],
                model.named(c.elem, place),
            );
        }
    }

    // Track B: consecutive footnote rows (`>= 2` sequential notes) tagged as `TR`/`TD` rows in a
    // `Table` strictly below matching superscript callouts on the same page.
    for table_idx in 0..model.elements.len() {
        if model.elements[table_idx].mapped != "Table"
            || has_ancestor_role(model, table_idx, &["Note", "FENote"])
        {
            continue;
        }
        let mut rows: Vec<usize> = Vec::new();
        for kid in model.kid_elements(table_idx) {
            match model.elements[kid].mapped.as_str() {
                "TR" => rows.push(kid),
                "THead" | "TBody" | "TFoot" => {
                    rows.extend(
                        model
                            .kid_elements(kid)
                            .filter(|&r| model.elements[r].mapped == "TR"),
                    );
                }
                _ => {}
            }
        }
        if rows.len() < 2 {
            continue;
        }
        struct TableRun {
            page: u32,
            first_num: u32,
            last_num: u32,
            count: usize,
            matched_count: usize,
            first_matched: bool,
            last_matched: bool,
            style: MarkerStyle,
            label_left: f64,
            body_left: f64,
            body_fs: f64,
            last_bottom: f64,
            bounds: Option<Bounds>,
        }
        let mut active: Option<TableRun> = None;
        let flush = |run: Option<TableRun>, collector: &mut IssueCollector| {
            let Some(run) = run else { return };
            if run.count < 2
                || run.matched_count < 2
                || !run.first_matched
                || !run.last_matched
                || run.matched_count * 5 < run.count * 3
            {
                return;
            }
            let context = format!(
                "{} footnotes ({} to {}) are tagged as table rows",
                run.count, run.first_num, run.last_num
            );
            let place = Occurrence::at(Some(run.page), run.bounds)
                .in_element(table_idx)
                .about(context);
            collector.add_issue(
                "note-tagging/untagged",
                "Footnote is not tagged as a Note",
                "warning",
                &["quality"],
                model.named(table_idx, place),
            );
        };

        for row_idx in rows {
            let mut non_empty_cells: Vec<(usize, Vec<TextPiece>)> = Vec::new();
            for cell in model.kid_elements(row_idx) {
                if !matches!(model.elements[cell].mapped.as_str(), "TD" | "TH") {
                    continue;
                }
                let pieces = leading_pieces(model, cell, pages);
                if !pieces.is_empty() {
                    non_empty_cells.push((cell, pieces));
                }
            }
            if non_empty_cells.is_empty() {
                continue;
            }
            let pg = non_empty_cells[0].1[0].page;
            let Some(pctx) = page_ctx.get(&pg) else {
                flush(active.take(), collector);
                continue;
            };
            let Some(raw_row_bounds) = model.pages(row_idx).bounds_on(pg) else {
                continue;
            };
            let Some(page) = page_by_number(pages, pg) else {
                continue;
            };
            let t_row = turned(&raw_row_bounds, page.rotation);

            let parsed = match non_empty_cells.len() {
                1 => parse_untagged_note(&non_empty_cells[0].1),
                2 => parse_two_cell_note_row(&non_empty_cells[0].1, &non_empty_cells[1].1),
                _ => None,
            };

            if let Some(note) = parsed {
                let matched = pctx.refs.get(&note.num).is_some_and(|r| {
                    t_row.top < r.top_y - 2.0
                        && (note.body_fs <= 0.92 * r.host_fs
                            || pctx.usual_fs > 0.0 && note.body_fs <= 0.92 * pctx.usual_fs)
                });
                let extends = active.as_ref().is_some_and(|run| {
                    run.page == pg
                        && note.num == run.last_num + 1
                        && note.style == run.style
                        && (note.left - run.label_left).abs() <= 16.0
                        && (note.body_fs - run.body_fs).abs() <= 1.2
                        && t_row.top <= run.last_bottom + 3.0 * note.body_fs.max(8.0)
                });
                if extends {
                    if let Some(run) = active.as_mut() {
                        run.last_num = note.num;
                        run.count += 1;
                        if matched {
                            run.matched_count += 1;
                        }
                        run.last_matched = matched;
                        run.last_bottom = t_row.bottom;
                        run.bounds = union(run.bounds, raw_row_bounds);
                    }
                } else {
                    flush(active.take(), collector);
                    if matched {
                        active = Some(TableRun {
                            page: pg,
                            first_num: note.num,
                            last_num: note.num,
                            count: 1,
                            matched_count: 1,
                            first_matched: true,
                            last_matched: true,
                            style: note.style,
                            label_left: note.left,
                            body_left: note.body_left,
                            body_fs: note.body_fs,
                            last_bottom: t_row.bottom,
                            bounds: Some(raw_row_bounds),
                        });
                    }
                }
            } else if non_empty_cells.len() == 1 {
                // Allow a wrapped continuation row aligned with the footnote body column.
                let first_p = &non_empty_cells[0].1[0];
                let is_cont = active.as_ref().is_some_and(|run| {
                    run.page == pg
                        && (first_p.bounds.left - run.body_left).abs() <= 12.0
                        && (first_p.fs - run.body_fs).abs() <= 1.2
                        && t_row.top <= run.last_bottom + 3.0 * run.body_fs.max(8.0)
                });
                if is_cont {
                    if let Some(run) = active.as_mut() {
                        run.last_bottom = t_row.bottom;
                        run.bounds = union(run.bounds, raw_row_bounds);
                    }
                } else {
                    flush(active.take(), collector);
                }
            } else {
                flush(active.take(), collector);
            }
        }
        flush(active.take(), collector);
    }
}
