// Copyright 2026 Matias Miranda Noriega (NullPtrError)
// SPDX-License-Identifier: MPL-2.0

//! Structure-element checks: tag use, Figures (`/BBox` and `/Alt`), `TOCI` links,
//! tables (regularity, header associations, completeness), and structural ParentTree
//! consistency (`ISO 32000-1`, 14.7.4.4).

use crate::collector::IssueCollector;
use crate::content_model::{union, LeafKind, PageContent};
use crate::fasthash::{FastMap, FastSet};
use crate::models::{quoted, Bounds, Occurrence};
use crate::pdf_utils::{
    get_array, get_dict_entry, get_name_string, get_rect, get_str, string_key, StringKey,
};
use crate::rules::annotations::is_type;
use crate::rules::artifacted::text as leaf_text;
use crate::rules::contrast::{effective_font_size_pt, is_bold_font, is_drawn_bold};
use crate::rules::placeholder::is_no_description;
use crate::rules::readable::Readable;
use crate::rules::tag_use::kids_of;
use crate::rules::text::page_by_number;
use crate::structure_model::{kids, ContentRef, Kid, StructureModel};
use lopdf::Object;
use std::collections::BTreeMap;
use std::ops::Range;

const UA_WCAG: &[&str] = &["pdfua", "wcag"];
const UA: &[&str] = &["pdfua"];
const WCAG: &[&str] = &["wcag"];
/// How much of a wrong identifier to quote.
const LONGEST_ID: usize = 40;

pub fn check_tags(
    model: &StructureModel,
    pages: &[PageContent],
    readable: &Readable,
    part: u32,
    collector: &mut IssueCollector,
) {
    let mut tag_use = crate::rules::tag_use::TagUse::default();
    for index in 0..model.elements.len() {
        let element = &model.elements[index];
        crate::rules::tag_use::check_tag_use(model, index, collector, &mut tag_use);
        match element.mapped.as_str() {
            "Figure" => check_figure(model, index, collector),
            "TOCI" => check_toci_links(model, index, collector),
            "Table" => check_table(model, pages, readable, index, part, collector),
            "Form" => check_form(model, index, part, collector),
            _ => {}
        }
        if element.mapped != "Figure" {
            if let Some(alt) = model
                .text_entry(index, b"Alt")
                .filter(|a| !a.trim().is_empty())
            {
                if looks_like_alt_file(alt.trim()) {
                    collector.add_element_issue_with(
                        model,
                        index,
                        "alt-quality/looks-generated",
                        "Alternative text looks like a file name or path",
                        "warning",
                        &["quality"],
                        format!("The text is {}", quoted(&alt)),
                    );
                } else {
                    collector.record_pass(&["quality"]);
                }
            }
        }
    }
}

fn check_figure(model: &StructureModel, index: usize, collector: &mut IssueCollector) {
    let bbox = model.attribute(index, b"BBox").and_then(get_rect);
    let actual_text = model.has_visible_text(index, b"ActualText");
    if !actual_text {
        if bbox.is_none() && model.single_page(index) {
            collector.add_element_issue(
                model,
                index,
                "figure-bbox/missing",
                "Figure on a single page has no bounding box (/BBox)",
                "failed",
                &["pdfua"],
            );
        } else {
            collector.record_pass(&["pdfua"]);
        }
    }
    let alt = model.text_entry(index, b"Alt");
    match alt.as_deref().map(str::trim) {
        Some(text) if !text.is_empty() => {
            collector.record_pass_of("figure-alt", UA_WCAG);
            let found = if looks_like_alt_file(text) {
                Some((
                    "alt-quality/looks-generated",
                    "Alternative text looks like a file name or path",
                ))
            } else if is_no_description(text) {
                Some((
                    "alt-quality/placeholder",
                    "Alternative text looks like a placeholder and does not describe the figure",
                ))
            } else {
                None
            };
            if let Some((id, caption)) = found {
                collector.add_element_issue_with(
                    model,
                    index,
                    id,
                    caption,
                    "warning",
                    &["quality"],
                    format!("The text is {}", quoted(text)),
                );
            } else {
                collector.record_pass(&["quality"]);
            }
        }
        _ if actual_text => collector.record_pass_of("figure-alt", UA_WCAG),
        _ if model.has_text_entry(index, b"ActualText") => {
            collector.record_pass(UA);
            collector.add_element_issue(
                model,
                index,
                "figure-alt/blank-replacement",
                "Replacement text (/ActualText) of figure is blank",
                "failed",
                WCAG,
            );
        }
        _ => collector.add_element_issue(
            model,
            index,
            "figure-alt/missing",
            "Figure has no alternative text",
            "failed",
            UA_WCAG,
        ),
    }
}

/// Checks `form-element`: a `Form` element has one form field (ISO 14289-2, 8.10.1). Before PDF 2.0
/// it has nothing else, unless a `Role` attribute says what kind of field its content shows
/// (ISO 32000-1, Table 340).
fn check_form(model: &StructureModel, index: usize, part: u32, collector: &mut IssueCollector) {
    let annotations = model.annotations(index);
    let fields = annotations
        .filter(|a| is_type(model.doc, a, b"Widget"))
        .count();
    let parts = model.elements[index].kids.len();
    let has_role = || {
        let role = model.owned_attribute(index, "PrintField", b"Role");
        role.is_some()
    };
    let is_right = match part {
        2 => fields <= 1,
        _ => (fields, parts) == (1, 1) || has_role(),
    };
    if is_right {
        return collector.record_pass(UA);
    }
    // A child that cannot be read is a finding of its own.
    if parts == 0 && !kids(model.doc, model.node_of(index).dict).is_empty() {
        return;
    }
    let (id, message, context) = match (fields, parts) {
        (2.., _) => (
            "form-element/several-widgets",
            "Form element holds more than one form field",
            format!("The element has {fields} fields"),
        ),
        (1, _) => (
            "form-element/other-content",
            "Form element holds more than its form field",
            format!("The element has {parts} parts"),
        ),
        (_, 0) => (
            "form-element/no-field",
            "Form element has no form field",
            "The element is empty".to_string(),
        ),
        _ => (
            "form-element/no-field",
            "Form element has no form field",
            "No attribute says what kind of field it shows (/Role)".to_string(),
        ),
    };
    collector.add_element_issue_with(model, index, id, message, "failed", UA, context);
}

/// Checks `toc-link`: every `TOCI` should contain exactly one `Link` descendant
/// (outside nested `TOC` subtrees).
fn check_toci_links(model: &StructureModel, index: usize, collector: &mut IssueCollector) {
    fn count(model: &StructureModel, index: usize) -> usize {
        let mut links = 0;
        for &child in &model.elements[index].children {
            let role = model.elements[child].mapped.as_str();
            if !crate::role_map::is_standard(role) || role == "TOC" {
                continue;
            }
            // PDF/UA-2 lets a `Reference` hold the link annotation itself.
            let is_link = role == "Link"
                || role == "Reference" && {
                    let mut annotations = model.annotations(child);
                    annotations.any(|a| is_type(model.doc, a, b"Link"))
                };
            links += usize::from(is_link) + count(model, child);
        }
        links
    }
    match count(model, index) {
        0 => collector.add_element_issue(
            model,
            index,
            "toc-link/missing",
            "Table of contents entry has no link",
            "warning",
            &["quality"],
        ),
        1 => collector.record_pass(&["quality"]),
        links => collector.add_element_issue_with(
            model,
            index,
            "toc-link/multiple",
            "Table of contents entry has more than one link",
            "warning",
            &["quality"],
            format!("The entry has {links} links"),
        ),
    }
}

/// The columns that each row of a table covers, with cells that span down from earlier rows.
/// Spans are numbers from the file, so this stores where each span starts and ends and never
/// walks the rows between.
#[derive(Default)]
struct TableShape {
    /// Change in covering cells and covered columns, by row.
    edges: BTreeMap<i64, (i64, i128)>,
}

impl TableShape {
    fn add_cell(&mut self, row: usize, rows: i64, columns: i64) {
        if rows <= 0 {
            return;
        }
        let first = row as i64;
        for (at, sign) in [(first, 1), (first.saturating_add(rows), -1)] {
            let edge = self.edges.entry(at).or_default();
            edge.0 += sign;
            edge.1 += i128::from(sign) * i128::from(columns);
        }
    }

    /// The width of each of the table's `rows`, the width that most of them have, and whether
    /// every row that spans reach below the last one has it too.
    fn widths(self, rows: usize) -> (Vec<i128>, i128, bool) {
        let mut edges = self.edges.into_iter().peekable();
        let (mut cells, mut columns) = (0, 0);
        let mut advance = |row: i64| {
            while let Some((_, change)) = edges.next_if(|&(at, _)| at <= row) {
                cells += change.0;
                columns += change.1;
            }
            (cells, columns, edges.peek().map(|&(at, _)| at))
        };
        let widths: Vec<i128> = (0..rows as i64).map(|row| advance(row).1).collect();
        let usual = most_common(&widths);
        let (mut even, mut next) = (true, Some(rows as i64));
        while let Some(row) = next {
            let (cells, columns, following) = advance(row);
            even &= cells == 0 || columns == usual;
            next = following;
        }
        (widths, usual, even)
    }
}

/// The width that most rows with cells have. Of several, it is the one that comes first.
fn most_common(widths: &[i128]) -> i128 {
    let mut counts: FastMap<i128, usize> = FastMap::default();
    for &width in widths {
        *counts.entry(width).or_default() += 1;
    }
    counts.remove(&0);
    let most = counts.values().max().copied();
    let mut usual = widths.iter().filter(|w| counts.get(w).copied() == most);
    usual.next().copied().unwrap_or(0)
}

/// Columns of a table in which headers are looked for by their place. Spans are numbers from the
/// file. HTML has the same limit.
const MOST_COLUMNS: usize = 1000;

/// What the places of the header cells of a table say about them.
#[derive(Default)]
struct HeaderPlaces {
    /// Those whose place shows what they apply to: they start a row, or have no data cell in their
    /// rows or in their columns. An empty cell holds no data, such as the one in the corner of a
    /// table.
    clear: FastSet<usize>,
    /// Those with data in their columns and not even an empty data cell in their rows.
    only_columns: FastSet<usize>,
    /// Those with data in their rows and not even an empty data cell in their columns.
    only_rows: FastSet<usize>,
}

#[inline]
fn table_span(model: &StructureModel, cell: usize, key: &'static [u8]) -> i64 {
    model
        .owned_attribute(cell, "Table", key)
        .and_then(|v| v.as_i64().ok())
        .unwrap_or(1)
}

/// Looks at the places of the header cells of a table. Nothing if the table has more than
/// [`MOST_COLUMNS`].
fn header_places(
    model: &StructureModel,
    readable: &Readable,
    rows: &[usize],
) -> Option<HeaderPlaces> {
    let mut headers: Vec<(usize, Range<usize>, Range<usize>)> = Vec::new();
    // For each column, the first row that no earlier cell reaches.
    let mut free_from = [0; MOST_COLUMNS];
    let mut data_columns = [false; MOST_COLUMNS];
    let mut data_rows = Vec::with_capacity(rows.len());
    let mut data_until = 0;
    // The same for all data cells, with the empty ones.
    let mut cell_columns = [false; MOST_COLUMNS];
    let mut cell_rows = Vec::with_capacity(rows.len());
    let mut cells_until = 0;
    let mut max_col = 0usize;
    for (row, &element) in rows.iter().enumerate() {
        let mut column = 0;
        for cell in kids_of(model, element) {
            let is_header = match model.elements[cell].mapped.as_str() {
                "TH" => true,
                "TD" => false,
                _ => continue,
            };
            let most = MOST_COLUMNS as i64;
            let width = i64::from(model.elements[cell].listings);
            let width = width
                .saturating_mul(table_span(model, cell, b"ColSpan"))
                .clamp(1, most);
            let height = table_span(model, cell, b"RowSpan").clamp(1, (rows.len() - row) as i64);
            while free_from.get(column).is_some_and(|&from| from > row) {
                column += 1;
            }
            let columns = column..column + width as usize;
            let covered = row..row + height as usize;
            free_from.get_mut(columns.clone())?.fill(covered.end);
            column = columns.end;
            max_col = max_col.max(column);
            if is_header {
                headers.push((cell, covered, columns));
                continue;
            }
            cell_columns[columns.clone()].fill(true);
            cells_until = cells_until.max(covered.end);
            if !readable.is_empty(cell) {
                data_columns[columns].fill(true);
                data_until = data_until.max(covered.end);
            }
        }
        data_rows.push(row < data_until);
        cell_rows.push(row < cells_until);
    }
    // How many of the first rows or columns hold data cells
    let count = |data: &[bool]| {
        let mut counts = Vec::with_capacity(data.len() + 1);
        counts.push(0);
        counts.extend(data.iter().scan(0, |n, &is_data| {
            *n += usize::from(is_data);
            Some(*n)
        }));
        counts
    };
    let (data_rows, data_columns) = (count(&data_rows), count(&data_columns[..max_col]));
    let (cell_rows, cell_columns) = (count(&cell_rows), count(&cell_columns[..max_col]));
    let has = |counts: &[usize], range: &Range<usize>| counts[range.start] < counts[range.end];
    let mut places = HeaderPlaces::default();
    // The cell in the corner can name the first column, also if another one in its row is tagged as
    // data by mistake.
    let is_header_row = headers
        .iter()
        .filter(|(_, rows, _)| rows.start == 0)
        .count()
        > 1;
    for (cell, rows, columns) in headers {
        let (in_rows, in_columns) = (has(&data_rows, &rows), has(&data_columns, &columns));
        if columns.start == 0 || !in_rows || !in_columns {
            places.clear.insert(cell);
        }
        if in_columns && !has(&cell_rows, &rows) {
            places.only_columns.insert(cell);
        }
        let is_corner = is_header_row && rows.start == 0 && columns.start == 0;
        if in_rows && !has(&cell_columns, &columns) && !is_corner {
            places.only_rows.insert(cell);
        }
    }
    Some(places)
}

/// Detects regular table cells that visually span one or more following rows above empty
/// placeholder cells without declaring `/RowSpan` (a common export bug from word processors).
#[inline(never)]
fn check_missing_row_span(
    model: &StructureModel,
    readable: &Readable,
    rows: &[usize],
    collector: &mut IssueCollector,
) {
    if rows.len() < 2 || rows.len() > 500 {
        return;
    }
    struct CellSlot {
        cell: usize,
        col_start: usize,
        col_span: usize,
        row_span: usize,
    }
    let mut free_from = [0usize; MOST_COLUMNS];
    let mut grid: Vec<Vec<CellSlot>> = Vec::with_capacity(rows.len());
    for (row, &tr) in rows.iter().enumerate() {
        let mut column = 0usize;
        let mut row_cells = Vec::new();
        for cell in kids_of(model, tr) {
            if !matches!(model.elements[cell].mapped.as_str(), "TD" | "TH") {
                continue;
            }
            let most = MOST_COLUMNS as i64;
            let width = i64::from(model.elements[cell].listings)
                .saturating_mul(table_span(model, cell, b"ColSpan"))
                .clamp(1, most) as usize;
            let height =
                table_span(model, cell, b"RowSpan").clamp(1, (rows.len() - row) as i64) as usize;
            while free_from.get(column).is_some_and(|&from| from > row) {
                column += 1;
            }
            let end = column + width;
            if end > MOST_COLUMNS {
                return;
            }
            free_from[column..end].fill(row + height);
            row_cells.push(CellSlot {
                cell,
                col_start: column,
                col_span: width,
                row_span: height,
            });
            column = end;
        }
        grid.push(row_cells);
    }

    let row_sibling_band = |row_idx: usize, skip_col: usize, page: u32| -> Option<(f64, f64)> {
        let mut min_b = f64::INFINITY;
        let mut max_t = f64::NEG_INFINITY;
        let mut count = 0usize;
        for slot in &grid[row_idx] {
            if slot.col_start == skip_col || slot.row_span > 1 || readable.is_empty(slot.cell) {
                continue;
            }
            let Some(b) = model.pages(slot.cell).bounds_on(page) else {
                continue;
            };
            let b = b.in_order();
            min_b = min_b.min(b.bottom);
            max_t = max_t.max(b.top);
            count += 1;
        }
        (count > 0 && max_t - min_b >= 4.0).then_some((min_b, max_t))
    };

    for r in 0..rows.len() - 1 {
        for slot in &grid[r] {
            if slot.row_span != 1 || slot.col_span != 1 || readable.is_empty(slot.cell) {
                continue;
            }
            let Some(page) = model.first_page(slot.cell) else {
                continue;
            };
            if !model.single_page(slot.cell) {
                continue;
            }
            let Some(cell_box) = model.pages(slot.cell).bounds_on(page) else {
                continue;
            };
            let cell_box = cell_box.in_order();
            let Some((r_bottom, _r_top)) = row_sibling_band(r, slot.col_start, page) else {
                continue;
            };
            if cell_box.top < r_bottom {
                continue;
            }

            let mut covered_rows = 1usize;
            let mut prev_bottom = r_bottom;
            for next_r in (r + 1)..rows.len() {
                let Some(below) = grid[next_r]
                    .iter()
                    .find(|s| s.col_start == slot.col_start && s.col_span == 1 && s.row_span == 1)
                else {
                    break;
                };
                if !readable.is_empty(below.cell)
                    || model.pages(below.cell).bounds_on(page).is_some()
                {
                    break;
                }
                let Some((next_b, next_t)) = row_sibling_band(next_r, slot.col_start, page) else {
                    break;
                };
                if next_t > prev_bottom + 2.0 {
                    break;
                }
                // Cell box must stay horizontally disjoint from sibling cells in both rows.
                let overlaps_sibling = grid[r]
                    .iter()
                    .chain(&grid[next_r])
                    .filter(|s| s.col_start != slot.col_start && !readable.is_empty(s.cell))
                    .filter_map(|s| model.pages(s.cell).bounds_on(page))
                    .any(|sib| {
                        let sib = sib.in_order();
                        cell_box.right > sib.left + 2.0 && sib.right > cell_box.left + 2.0
                    });
                if overlaps_sibling {
                    break;
                }
                if cell_box.bottom <= next_b + 0.25 * (next_t - next_b) {
                    covered_rows += 1;
                    prev_bottom = next_b;
                } else {
                    break;
                }
            }
            if covered_rows >= 2 {
                collector.add_element_issue_with(
                    model,
                    slot.cell,
                    "table-shape/missing-row-span",
                    "Table cell visually spans multiple rows but does not declare /RowSpan",
                    "warning",
                    &["quality"],
                    format!(
                        "Cell visually covers {covered_rows} rows above empty placeholder cell(s) without /RowSpan"
                    ),
                );
            }
        }
    }
}

/// Checks whether visual wrapped lines of multi-line cells are tagged as separate `TR` rows,
/// leaving primary columns empty while continuing mid-sentence prose at tight single-line leading
/// in the same column (ISO 14289-1, 7.5; WCAG 2.2, 1.3.1).
#[inline(never)]
fn check_split_line_rows(
    model: &StructureModel,
    pages: &[PageContent],
    readable: &Readable,
    table: usize,
    rows: &[usize],
    collector: &mut IssueCollector,
) {
    if rows.len() < 4 {
        return;
    }
    let role = |i: usize| model.elements[i].mapped.as_str();
    let rotated: FastMap<u32, bool> = pages
        .iter()
        .map(|p| (p.page_number, p.rotation != 0))
        .collect();

    // Fast pre-check: `table-shape/split-rows` requires at least 2 continuation rows whose
    // column-0 cell is empty/unpopulated while the preceding row has no `/RowSpan > 1`.
    // Checking column 0 alone avoids extracting full cell text across every column of normal
    // multi-column tables.
    let mut candidate_continuations = 0usize;
    let mut prev_has_rowspan = false;
    for (r_idx, &r) in rows.iter().enumerate() {
        let mut has_rowspan = false;
        let mut col0_populated = false;
        let mut non_col0_nonblank = 0usize;
        let mut col: i64 = 0;
        for c in kids_of(model, r)
            .into_iter()
            .filter(|&c| matches!(role(c), "TD" | "TH"))
        {
            let col_span = table_span(model, c, b"ColSpan").max(1);
            let this_col = col;
            col = col.saturating_add(col_span);
            if table_span(model, c, b"RowSpan") > 1 {
                has_rowspan = true;
            }
            if readable.is_blank(c) {
                continue;
            }
            let loc = model.location(c);
            let (Some(page), Some(_)) = (loc.page_number, loc.bounds) else {
                continue;
            };
            if rotated.get(&page).copied().unwrap_or(true) {
                continue;
            }
            if this_col == 0 {
                if !crate::rules::text::element_text(model, c, pages)
                    .trim()
                    .is_empty()
                {
                    col0_populated = true;
                }
            } else {
                non_col0_nonblank += 1;
            }
        }
        if r_idx >= 1 && !prev_has_rowspan && !col0_populated && non_col0_nonblank > 0 {
            candidate_continuations += 1;
            if candidate_continuations >= 2 {
                break;
            }
        }
        prev_has_rowspan = has_rowspan;
    }
    if candidate_continuations < 2 {
        return;
    }

    struct PopCell {
        col: i64,
        page: u32,
        bounds: crate::models::Bounds,
        text: String,
    }
    struct RowInfo {
        has_rowspan: bool,
        col0_populated: bool,
        has_numeric_cell: bool,
        cells: Vec<PopCell>,
    }
    let is_numeric_value = |s: &str| {
        let mut digits = 0usize;
        let mut letters = 0usize;
        for ch in s.chars() {
            if ch.is_ascii_digit() {
                digits += 1;
            } else if ch.is_alphabetic() {
                letters += 1;
            }
        }
        digits > 0 && letters == 0
    };
    let mut row_infos: Vec<RowInfo> = Vec::with_capacity(rows.len());
    let mut max_pop = 0usize;
    let mut page_bounds: FastMap<u32, crate::models::Bounds> = FastMap::default();

    for &r in rows {
        let mut has_rowspan = false;
        let mut col0_populated = false;
        let mut has_numeric_cell = false;
        let mut cells = Vec::new();
        let mut col: i64 = 0;
        for c in kids_of(model, r)
            .into_iter()
            .filter(|&c| matches!(role(c), "TD" | "TH"))
        {
            let col_span = table_span(model, c, b"ColSpan").max(1);
            let this_col = col;
            col = col.saturating_add(col_span);
            if table_span(model, c, b"RowSpan") > 1 {
                has_rowspan = true;
            }
            if readable.is_blank(c) {
                continue;
            }
            let loc = model.location(c);
            let (Some(page), Some(bounds)) = (loc.page_number, loc.bounds) else {
                continue;
            };
            if rotated.get(&page).copied().unwrap_or(true) {
                continue;
            }
            let bounds = bounds.in_order();
            let raw = crate::rules::text::element_text(model, c, pages);
            let trimmed = raw.trim();
            if trimmed.is_empty() {
                continue;
            }
            if this_col == 0 {
                col0_populated = true;
            }
            if is_numeric_value(trimmed) {
                has_numeric_cell = true;
            }
            page_bounds
                .entry(page)
                .and_modify(|b| {
                    if let Some(u) = crate::content_model::union(Some(*b), bounds) {
                        *b = u;
                    }
                })
                .or_insert(bounds);
            cells.push(PopCell {
                col: this_col,
                page,
                bounds,
                text: trimmed.to_string(),
            });
        }
        max_pop = max_pop.max(cells.len());
        row_infos.push(RowInfo {
            has_rowspan,
            col0_populated,
            has_numeric_cell,
            cells,
        });
    }
    if max_pop < 3 {
        return;
    }

    let mut split_counts: BTreeMap<u32, usize> = BTreeMap::new();
    for pair in row_infos.windows(2) {
        let (prev, next) = (&pair[0], &pair[1]);
        if prev.has_rowspan
            || next.col0_populated
            || next.has_numeric_cell
            || prev.cells.is_empty()
            || next.cells.is_empty()
            || next.cells.len() * 2 > max_pop
        {
            continue;
        }
        let pg = next.cells[0].page;
        if !next.cells.iter().all(|c| c.page == pg) {
            continue;
        }
        let is_continuation = next.cells.iter().any(|nc| {
            if nc.col == 0 || !nc.text.chars().next().is_some_and(char::is_lowercase) {
                return false;
            }
            prev.cells.iter().any(|pc| {
                if pc.page != pg || pc.col != nc.col {
                    return false;
                }
                let line_h = pc.bounds.height().max(nc.bounds.height());
                if line_h <= 0.0 || pc.bounds.height() > 1.7 * nc.bounds.height() {
                    return false;
                }
                let gap = pc.bounds.bottom - nc.bounds.top;
                if (pc.bounds.left - nc.bounds.left).abs() > 8.0 || gap < -4.0 || gap > 0.9 * line_h
                {
                    return false;
                }
                if pc.text.chars().count() < 18 || pc.text.split_whitespace().count() < 3 {
                    return false;
                }
                let last_ch = pc.text.chars().last();
                !matches!(last_ch, Some('.' | '!' | '?' | ':' | ';'))
            })
        });
        if is_continuation {
            *split_counts.entry(pg).or_insert(0) += 1;
        }
    }

    for (pg, count) in split_counts {
        if count < 2 {
            continue;
        }
        let place = Occurrence::at(Some(pg), page_bounds.get(&pg).copied())
            .in_element(table)
            .about(format!(
                "{count} rows continue mid-sentence text from the row above as separate table rows"
            ));
        collector.add_issue(
            "table-shape/split-rows",
            "Wrapped lines of table cells appear to be tagged as separate table rows",
            "warning",
            &["quality"],
            model.named(table, place),
        );
    }
}

/// Checks whether a table's column header row leaves multiple `TH` cells blank above populated
/// columns while side-by-side non-table paragraphs immediately above the table supply those
/// column headers (ISO 14289-1, 7.5; WCAG 2.2, 1.3.1).
#[inline(never)]
fn check_headers_outside_table(
    model: &StructureModel,
    pages: &[PageContent],
    readable: &Readable,
    table: usize,
    rows: &[usize],
    collector: &mut IssueCollector,
) {
    if rows.len() < 2 {
        return;
    }
    let role = |i: usize| model.elements[i].mapped.as_str();
    let mut row0_cells: Vec<(usize, i64, i64, bool)> = Vec::new();
    let mut col = 0i64;
    let mut th_count = 0usize;
    let mut blank_th_cols: Vec<i64> = Vec::new();
    let mut row0_page: Option<u32> = None;
    let mut row0_bounds: Option<crate::models::Bounds> = None;

    for cell in kids_of(model, rows[0])
        .into_iter()
        .filter(|&c| matches!(role(c), "TD" | "TH"))
    {
        let width = i64::from(model.elements[cell].listings)
            .saturating_mul(table_span(model, cell, b"ColSpan"))
            .max(1);
        let is_th = role(cell) == "TH";
        let is_blank = readable.is_blank(cell);
        if is_th {
            th_count += 1;
            if is_blank && width == 1 {
                blank_th_cols.push(col);
            }
        }
        let loc = model.location(cell);
        if let (Some(pg), Some(b)) = (loc.page_number, loc.bounds) {
            if let Some(prev_pg) = row0_page {
                if prev_pg != pg {
                    return;
                }
            } else {
                row0_page = Some(pg);
            }
            row0_bounds = crate::content_model::union(row0_bounds, b.in_order());
        }
        row0_cells.push((cell, col, col + width, is_blank));
        col += width;
    }
    if th_count < 2 || blank_th_cols.len() < 2 || col < 3 {
        return;
    }
    let (Some(pg), Some(row0_box)) = (row0_page, row0_bounds) else {
        return;
    };
    let rotated = pages
        .iter()
        .find(|p| p.page_number == pg)
        .is_none_or(|p| p.rotation != 0);
    if rotated {
        return;
    }

    // Measure column horizontal spans from row 0 and populated data rows on the same page.
    let mut col_x: FastMap<i64, (f64, f64)> = FastMap::default();
    let mut col_has_data: FastSet<i64> = FastSet::default();
    for (r_idx, &r) in rows.iter().enumerate() {
        let mut c_col = 0i64;
        for cell in kids_of(model, r)
            .into_iter()
            .filter(|&c| matches!(role(c), "TD" | "TH"))
        {
            let width = i64::from(model.elements[cell].listings)
                .saturating_mul(table_span(model, cell, b"ColSpan"))
                .max(1);
            if width == 1 && !readable.is_blank(cell) {
                if let Some(b) = model.pages(cell).bounds_on(pg) {
                    let b = b.in_order();
                    col_x
                        .entry(c_col)
                        .and_modify(|(l, r)| {
                            *l = l.min(b.left);
                            *r = r.max(b.right);
                        })
                        .or_insert((b.left, b.right));
                }
                if r_idx >= 1 {
                    col_has_data.insert(c_col);
                }
            }
            c_col += width;
        }
    }
    blank_th_cols.retain(|c| col_has_data.contains(c) && col_x.contains_key(c));
    if blank_th_cols.len() < 2 {
        return;
    }
    let table_left = col_x
        .values()
        .map(|&(l, _)| l)
        .fold(row0_box.left, f64::min);
    let table_right = col_x
        .values()
        .map(|&(_, r)| r)
        .fold(row0_box.right, f64::max);
    let row0_h = row0_box.height().clamp(6.0, 30.0);

    // Collect candidate non-table paragraphs sitting immediately above row 0 on the same page.
    let mut cands: Vec<(usize, crate::models::Bounds)> = Vec::new();
    let is_excluded_ancestor = |idx: usize| {
        model.ancestors(idx).any(|a| {
            matches!(
                role(a),
                "Table"
                    | "H"
                    | "H1"
                    | "H2"
                    | "H3"
                    | "H4"
                    | "H5"
                    | "H6"
                    | "Caption"
                    | "TOC"
                    | "TOCI"
                    | "Artifact"
            )
        })
    };
    for idx in 0..table {
        if role(idx) != "P" || readable.is_blank(idx) || !model.single_page(idx) {
            continue;
        }
        let Some(b) = model.pages(idx).bounds_on(pg) else {
            continue;
        };
        let b = b.in_order();
        let h = b.height();
        let gap = b.bottom - row0_box.top;
        if h < 4.0
            || h > 2.4 * row0_h
            || gap < -2.0
            || gap > 2.2 * row0_h
            || b.left < table_left - 12.0
            || b.right > table_right + 12.0
            || is_excluded_ancestor(idx)
        {
            continue;
        }
        cands.push((idx, b));
    }
    if cands.len() < 2 {
        return;
    }

    // Group candidates into same-horizontal-row bands and find one whose elements align over
    // at least 2 distinct blank TH columns (and span no wider than their columns).
    for i in 0..cands.len() {
        let anchor = cands[i].1;
        let mut band: Vec<(usize, crate::models::Bounds)> = cands
            .iter()
            .copied()
            .filter(|&(_, b)| {
                let min_h = anchor.height().min(b.height());
                min_h > 0.0 && anchor.top.min(b.top) - anchor.bottom.max(b.bottom) > 0.5 * min_h
            })
            .collect();
        if band.len() < 2 {
            continue;
        }
        crate::fasthash::shell_sort_by(&mut band, |a, b| {
            a.1.left.total_cmp(&b.1.left).then_with(|| a.0.cmp(&b.0))
        });
        if band.windows(2).any(|w| w[0].1.right > w[1].1.left + 2.0) {
            continue;
        }
        let mut covered_blank_cols: FastSet<i64> = FastSet::default();
        let mut matched_boxes: Vec<crate::models::Bounds> = Vec::new();
        for &(_, b) in &band {
            let mut single_match: Option<i64> = None;
            let mut overlaps = 0usize;
            for (&c_idx, &(cl, cr)) in &col_x {
                let shared = b.right.min(cr) - b.left.max(cl);
                if shared > 0.0 {
                    overlaps += 1;
                    if b.left >= cl - 10.0 && b.right <= cr + 10.0 {
                        single_match = Some(c_idx);
                    }
                }
            }
            if let Some(c_idx) = single_match {
                if overlaps == 1 && blank_th_cols.contains(&c_idx) {
                    covered_blank_cols.insert(c_idx);
                    matched_boxes.push(b);
                } else if overlaps >= 1 {
                    matched_boxes.push(b);
                }
            } else if overlaps >= 2 {
                // Multi-column spanner label sitting on the same header band (e.g. "(4) ...").
                matched_boxes.push(b);
            }
        }
        if covered_blank_cols.len() >= 2 {
            let union_box = matched_boxes
                .into_iter()
                .reduce(|a, b| crate::content_model::union(Some(a), b).unwrap_or(a));
            let count = band.len();
            let place = Occurrence::at(Some(pg), union_box)
                .in_element(table)
                .about(format!(
                    "{count} paragraphs directly above the table align over blank TH cells as column headers"
                ));
            collector.add_issue(
                "header-cells/outside-table",
                "Column headers appear to be tagged outside the table above blank TH cells",
                "warning",
                &["quality"],
                model.named(table, place),
            );
            return;
        }
    }
}

/// Collects visible text, whether every non-blank text leaf is bold, and the maximum font size
/// inside a single table cell (stopping at any nested `Table`).
fn cell_text_style(
    model: &StructureModel,
    pages: &[PageContent],
    cell: usize,
) -> Option<(String, bool, f64)> {
    let mut text = String::new();
    let mut all_bold = true;
    let mut max_pt = 0.0_f64;
    enum Step {
        Element(usize),
        Content(usize, usize),
    }
    let mut has_text = false;
    let mut stack = vec![Step::Element(cell)];
    while let Some(step) = stack.pop() {
        match step {
            Step::Element(idx) => {
                if idx != cell && model.elements[idx].mapped == "Table" {
                    continue;
                }
                for kid in model.elements[idx].kids.iter().rev() {
                    match *kid {
                        Kid::Element(c) => stack.push(Step::Element(c)),
                        Kid::Content(ci) => stack.push(Step::Content(idx, ci)),
                    }
                }
            }
            Step::Content(idx, ci) => {
                let Some(ContentRef::Mcid {
                    page: Some(pg),
                    stream,
                    mcid,
                    ..
                }) = model.elements[idx].content.get(ci)
                else {
                    continue;
                };
                let Some(page) = page_by_number(pages, *pg) else {
                    continue;
                };
                let Some(leaves) = page.sequence_leaves(*stream, *mcid) else {
                    continue;
                };
                for &leaf_idx in leaves {
                    let leaf = &page.leaves[leaf_idx];
                    if leaf.kind != LeafKind::Text || leaf.artifact {
                        continue;
                    }
                    let mut leaf_has_nonblank = false;
                    for s in 0..leaf.string_count() {
                        let piece: String = leaf_text(leaf, s).collect();
                        let trimmed = piece.trim();
                        if trimmed.is_empty() {
                            continue;
                        }
                        leaf_has_nonblank = true;
                        if text.len() < 120 {
                            if !text.is_empty() && !text.ends_with(char::is_whitespace) {
                                text.push(' ');
                            }
                            text.push_str(trimmed);
                        }
                    }
                    if leaf_has_nonblank {
                        has_text = true;
                        let pt = effective_font_size_pt(leaf);
                        max_pt = max_pt.max(pt);
                        let bold = is_bold_font(model.doc, leaf) || is_drawn_bold(leaf, pt);
                        all_bold &= bold;
                    }
                }
            }
        }
    }
    has_text.then_some((text, all_bold, max_pt))
}

/// Checks whether a regular multi-column table with header cells uses two or more full-width bold
/// spanning `TD` rows to label groups of regular-weight data rows instead of tagging them as `TH`
/// (ISO 14289-1, 7.5; WCAG 2.2, 1.3.1).
#[inline(never)]
fn check_group_row_headers(
    model: &StructureModel,
    pages: &[PageContent],
    readable: &Readable,
    rows: &[usize],
    usual: i128,
    collector: &mut IssueCollector,
) {
    if usual < 3 || rows.len() < 4 {
        return;
    }
    let role = |i: usize| model.elements[i].mapped.as_str();
    let has_th = rows
        .iter()
        .any(|&r| kids_of(model, r).into_iter().any(|c| role(c) == "TH"));
    if !has_th {
        return;
    }

    let mut candidates: Vec<(usize, String)> = Vec::new();
    for i in 1..rows.len() - 1 {
        let cells: Vec<usize> = kids_of(model, rows[i])
            .into_iter()
            .filter(|&c| matches!(role(c), "TD" | "TH"))
            .collect();
        if cells.len() != 1 || role(cells[0]) != "TD" {
            continue;
        }
        let td = cells[0];
        let col_span = i128::from(model.elements[td].listings)
            .saturating_mul(i128::from(table_span(model, td, b"ColSpan")));
        if col_span != usual || table_span(model, td, b"RowSpan") != 1 || readable.is_blank(td) {
            continue;
        }
        if !model.single_page(td) {
            continue;
        }
        let Some((raw_text, all_bold, max_pt)) = cell_text_style(model, pages, td) else {
            continue;
        };
        if !all_bold || max_pt <= 0.0 {
            continue;
        }
        let loc = model.location(td);
        let Some(pg) = loc.page_number else {
            continue;
        };
        if loc
            .bounds
            .is_none_or(|b| b.in_order().height() > 2.2 * max_pt)
        {
            continue;
        }
        let t = raw_text.trim();
        let lower = t.to_ascii_lowercase();
        let is_excluded_label = lower.starts_with("note")
            || lower.starts_with("source")
            || lower.starts_with("total")
            || lower.starts_with("subtotal")
            || lower.starts_with("sub-total")
            || lower.starts_with("grand total")
            || lower.starts_with("summary")
            || lower.starts_with("continued");
        if t.is_empty()
            || t.chars().count() > 60
            || t.split_whitespace().count() > 8
            || t.chars().filter(|c| c.is_alphabetic()).count() < 3
            || t.ends_with(['.', '?', '!', ':', ';'])
            || t.starts_with(['*', '\u{2020}', '\u{2021}', '(', '['])
            || t.contains(['%', '$', '\u{20ac}', '\u{a3}'])
            || is_excluded_label
        {
            continue;
        }
        let next_tds: Vec<usize> = kids_of(model, rows[i + 1])
            .into_iter()
            .filter(|&c| role(c) == "TD")
            .collect();
        if next_tds.len() < 3 {
            continue;
        }
        let first_data = next_tds.into_iter().find(|&c| !readable.is_blank(c));
        let Some(first_td) = first_data else {
            continue;
        };
        if model.first_page(first_td) != Some(pg) {
            continue;
        }
        let Some((_, data_all_bold, _)) = cell_text_style(model, pages, first_td) else {
            continue;
        };
        if data_all_bold {
            continue;
        }
        candidates.push((td, t.to_string()));
    }

    if candidates.len() < 2 {
        return;
    }
    for (td, text) in candidates {
        collector.add_element_issue_with(
            model,
            td,
            "header-cells/group-row",
            "Spanning group header row is tagged as TD instead of TH",
            "warning",
            &["quality"],
            format!(
                "Bold cell {} spans all {usual} columns above regular data rows",
                quoted(&text)
            ),
        );
    }
}

/// Checks whether a headerless 2-column key-value table tags a full column of bold,
/// colon-terminated row labels as `TD` instead of `TH` beside regular-weight data values
/// (ISO 14289-1, 7.5; WCAG 2.2, 1.3.1).
#[inline(never)]
fn check_row_header_column(
    model: &StructureModel,
    pages: &[PageContent],
    readable: &Readable,
    rows: &[usize],
    usual: i128,
    collector: &mut IssueCollector,
) {
    if usual != 2 || rows.len() < 3 {
        return;
    }
    let role = |i: usize| model.elements[i].mapped.as_str();
    let has_th = rows
        .iter()
        .any(|&r| kids_of(model, r).into_iter().any(|c| role(c) == "TH"));
    if has_th {
        return;
    }

    let mut label_tds: Vec<(usize, u32, Bounds)> = Vec::with_capacity(rows.len());
    let mut first_label: Option<String> = None;
    let mut regular_values = 0usize;
    let mut side_by_side_rows = 0usize;

    for &r in rows {
        let cells: Vec<usize> = kids_of(model, r)
            .into_iter()
            .filter(|&c| matches!(role(c), "TD" | "TH"))
            .collect();
        if cells.len() != 2 || role(cells[0]) != "TD" || role(cells[1]) != "TD" {
            return;
        }
        let (left_td, right_td) = (cells[0], cells[1]);
        if model.elements[left_td].listings != 1
            || model.elements[right_td].listings != 1
            || table_span(model, left_td, b"ColSpan") != 1
            || table_span(model, left_td, b"RowSpan") != 1
            || table_span(model, right_td, b"ColSpan") != 1
            || table_span(model, right_td, b"RowSpan") != 1
        {
            return;
        }
        if readable.is_blank(left_td) || !model.single_page(left_td) {
            return;
        }
        let Some((_, left_bold, left_pt)) = cell_text_style(model, pages, left_td) else {
            return;
        };
        if !left_bold || left_pt <= 0.0 {
            return;
        }
        let raw_left = crate::rules::text::element_text(model, left_td, pages);
        let t = raw_left.trim();
        if t.is_empty()
            || !t.ends_with(':')
            || t.chars().count() > 60
            || t.split_whitespace().count() > 8
            || t.chars().filter(|c| c.is_alphabetic()).count() < 3
            || t.contains(". ")
        {
            return;
        }
        let left_loc = model.location(left_td);
        let (Some(pg), Some(left_b)) = (left_loc.page_number, left_loc.bounds) else {
            return;
        };
        let left_b = left_b.in_order();
        if left_b.height() > 3.5 * left_pt {
            return;
        }
        if let Some((_, right_bold, _)) = cell_text_style(model, pages, right_td) {
            if right_bold {
                return;
            }
            regular_values += 1;
            let right_loc = model.location(right_td);
            if right_loc.page_number == Some(pg) {
                if let Some(right_b) = right_loc.bounds.map(Bounds::in_order) {
                    if left_b.right > right_b.left + 4.0 {
                        return;
                    }
                    side_by_side_rows += 1;
                }
            }
        }
        if first_label.is_none() {
            first_label = Some(t.to_string());
        }
        label_tds.push((left_td, pg, left_b));
    }

    if label_tds.len() < 3 || regular_values < 2 || side_by_side_rows < 2 {
        return;
    }
    let Some(first_label) = first_label else {
        return;
    };
    let (first_td, first_pg, first_b) = label_tds[0];
    let mut column_bounds = first_b;
    for &(_, pg, b) in &label_tds[1..] {
        if pg == first_pg {
            column_bounds = union(Some(column_bounds), b).unwrap_or(column_bounds);
        }
    }
    let place = Occurrence::at(Some(first_pg), Some(column_bounds)).about(format!(
        "{} bold label cells in column 1 (starting with {}) are tagged as TD instead of TH",
        label_tds.len(),
        quoted(&first_label)
    ));
    collector.add_issue(
        "header-cells/row-column",
        "Row header column is tagged as TD instead of TH",
        "warning",
        &["quality"],
        model.named(first_td, place),
    );
}

/// Table checks: `table-shape`, `header-cells`, and `table-cells`.
fn check_table(
    model: &StructureModel,
    pages: &[PageContent],
    readable: &Readable,
    table: usize,
    part: u32,
    collector: &mut IssueCollector,
) {
    let role = |i: usize| model.elements[i].mapped.as_str();
    let mut rows = Vec::new();
    for child in kids_of(model, table) {
        match role(child) {
            "TR" => rows.push(child),
            "THead" | "TBody" | "TFoot" => {
                let kids = kids_of(model, child).into_iter();
                rows.extend(kids.filter(|&r| role(r) == "TR"));
            }
            _ => {}
        }
    }

    let mut shape = TableShape::default();
    for (i, &r) in rows.iter().enumerate() {
        for c in kids_of(model, r)
            .into_iter()
            .filter(|&c| matches!(role(c), "TD" | "TH"))
        {
            // Some producers list a merged cell once for each column it covers.
            let columns = i64::from(model.elements[c].listings);
            let columns = columns.saturating_mul(table_span(model, c, b"ColSpan"));
            shape.add_cell(i, table_span(model, c, b"RowSpan"), columns);
        }
    }
    let (widths, usual, even_below) = shape.widths(rows.len());
    let mut irregular = false;
    // PDF/UA-2 asks for rows of the same width (8.2.5.26).
    let (status, standards) = match part {
        2 => ("failed", &["pdfua"] as &[&str]),
        _ => ("warning", UA_WCAG),
    };
    for (i, &row) in rows.iter().enumerate() {
        let width = widths[i];
        if width == usual {
            continue;
        }
        irregular = true;
        let plural = if width == 1 { "" } else { "s" };
        let context = format!("Spans {width} column{plural} instead of {usual}");
        collector.add_element_issue_with(
            model,
            row,
            "table-shape/irregular-row",
            "Table row spans a different number of columns than the rest of the table",
            status,
            standards,
            context,
        );
    }
    if !rows.is_empty() && !irregular {
        if even_below {
            collector.record_pass_of("table-shape", UA_WCAG);
            check_missing_row_span(model, readable, &rows, collector);
            check_split_line_rows(model, pages, readable, table, &rows, collector);
            check_headers_outside_table(model, pages, readable, table, &rows, collector);
            check_group_row_headers(model, pages, readable, &rows, usual, collector);
            check_row_header_column(model, pages, readable, &rows, usual, collector);
        } else {
            collector.add_element_issue(
                model,
                table,
                "table-shape/irregular-row",
                "Table row spans a different number of columns than the rest of the table",
                status,
                standards,
            );
        }
    }

    let mut cells_in_rows: Vec<usize> = Vec::new();
    let mut stack: Vec<usize> = model.elements[table]
        .kids
        .iter()
        .rev()
        .filter_map(|k| match *k {
            Kid::Element(c) => Some(c),
            Kid::Content(_) => None,
        })
        .collect();
    while let Some(e) = stack.pop() {
        if role(e) == "Table" {
            continue;
        }
        if matches!(role(e), "TD" | "TH") {
            cells_in_rows.push(e);
        }
        for k in model.elements[e].kids.iter().rev() {
            if let Kid::Element(c) = *k {
                stack.push(c);
            }
        }
    }
    let id_of = |cell: usize| {
        model
            .dict(cell)
            .and_then(|d| get_dict_entry(model.doc, d, b"ID"))
            .and_then(string_key)
    };
    let header_ids: FastSet<StringKey> = cells_in_rows
        .iter()
        .filter(|&&c| role(c) == "TH")
        .filter_map(|&c| id_of(c))
        .collect();
    // Cells can share one `/Headers` array, so each array is read once, for all of its cells.
    let mut lists: Vec<(&Vec<Object>, Vec<usize>)> = Vec::new();
    let mut list_of: FastMap<*const Object, usize> = FastMap::default();
    // Whether `/Headers` and `/ID` alone give every data cell its headers. Then no header cell
    // needs a `/Scope` (ISO 14289-1, 7.5).
    let mut headers_by_id = cells_in_rows.iter().any(|&c| role(c) == "TD");
    for &c in &cells_in_rows {
        let headers = model.owned_attribute(c, "Table", b"Headers");
        match headers.and_then(|h| get_array(model.doc, h)) {
            Some(ids) => {
                let list = *list_of.entry(ids.as_ptr()).or_insert(lists.len());
                if list == lists.len() {
                    lists.push((ids, Vec::new()));
                }
                lists[list].1.push(c);
            }
            None => headers_by_id &= role(c) != "TD",
        }
    }
    // The first two cells that name each header.
    let mut referenced: FastMap<StringKey, [Option<usize>; 2]> = FastMap::default();
    // Data cells that name a header cell that is not there. A header cell can do that too, but
    // then the data cells still have their headers.
    let mut unknown: Vec<(usize, &Object)> = Vec::new();
    for (ids, cells) in &lists {
        let is_unknown = |id: &&Object| string_key(id).is_some_and(|id| !header_ids.contains(&id));
        if let Some(id) = ids.iter().find(is_unknown) {
            let data_cells = cells.iter().filter(|&&cell| role(cell) == "TD");
            unknown.extend(data_cells.map(|&cell| (cell, id)));
        }
        let mut ids = ids.iter().filter_map(string_key).peekable();
        let mut all_found = ids.peek().is_some();
        for id in ids {
            all_found &= header_ids.contains(&id);
            let by = referenced.entry(id).or_default();
            for &cell in cells.iter().take(2) {
                if by[0].is_none() {
                    by[0] = Some(cell);
                } else if by[1].is_none() && by[0] != Some(cell) {
                    by[1] = Some(cell);
                }
            }
        }
        headers_by_id &= all_found || cells.iter().all(|&c| role(c) != "TD");
    }
    unknown.sort_unstable_by_key(|&(cell, _)| cell);
    for (cell, id) in unknown {
        let id = get_str(id).unwrap_or_default();
        let id: String = id.chars().take(LONGEST_ID).collect();
        let place = Occurrence {
            context: Some(format!("/Headers names \"{id}\"")),
            ..model.location(cell)
        };
        collector.add_issue(
            "header-cells/unknown",
            "Data cell names a header cell that its table does not have (/Headers)",
            "failed",
            UA_WCAG,
            model.named(cell, place),
        );
    }
    let mut by_place: Option<Option<HeaderPlaces>> = None;
    let look = || header_places(model, readable, &rows);
    const NO_SCOPE: (&str, &str) = (
        "header-cells/no-scope",
        "Header cell does not say which cells it applies to (/Scope)",
    );
    let mut is_too_wide = false;
    for &cell in cells_in_rows.iter().filter(|&&c| role(c) == "TH") {
        let named = headers_by_id
            || id_of(cell).is_some_and(|id| {
                referenced
                    .get(&id)
                    .is_some_and(|by| by.iter().flatten().any(|&c| c != cell))
            });
        let scope = model
            .owned_attribute(cell, "Table", b"Scope")
            .map(get_name_string);
        let scoped = match &scope {
            _ if named => true,
            None => false,
            Some(Some(name)) if matches!(name.as_str(), "Row" | "Column" | "Both") => true,
            Some(_) => false,
        };
        if scoped {
            let places = if named {
                None
            } else {
                by_place.get_or_insert_with(look).as_ref()
            };
            let context = places.and_then(|places| match scope.as_ref()?.as_deref()? {
                "Row" if places.only_columns.contains(&cell) => {
                    Some("/Scope is Row, but the data cells are in its column")
                }
                "Column" if places.only_rows.contains(&cell) => {
                    Some("/Scope is Column, but the data cells are in its row")
                }
                _ => None,
            });
            // In a table with uneven rows, it is not sure which cells are in a column.
            let context = context.filter(|_| !irregular && even_below);
            let Some(context) = context else {
                collector.record_pass_of("header-cells", UA_WCAG);
                continue;
            };
            collector.add_element_issue_with(
                model,
                cell,
                "header-cells/contradictory-scope",
                "Header cell says that it applies to a row or column without data cells (/Scope)",
                "warning",
                UA_WCAG,
                context.to_string(),
            );
            continue;
        }
        // Only PDF/UA-1 asks for a `/Scope` where the place of the cell is clear. PDF 2.0 says which
        // one such a cell has then (ISO 32000-2, 14.8.4.8.3).
        let Some(places) = by_place.get_or_insert_with(look) else {
            is_too_wide = true;
            if part == 1 {
                let (id, caption) = NO_SCOPE;
                collector.add_element_issue(model, cell, id, caption, "failed", UA);
            }
            continue;
        };
        let is_clear = places.clear.contains(&cell);
        if is_clear && scope.is_none() && part == 2 {
            collector.record_pass_of("header-cells", UA_WCAG);
            continue;
        }
        let (id, caption, standards) = if is_clear {
            collector.record_pass_of("header-cells", &["wcag"]);
            (NO_SCOPE.0, NO_SCOPE.1, UA)
        } else {
            (
                "header-cells/unassociated",
                "Header cell does not apply to any data cell",
                UA_WCAG,
            )
        };
        collector.add_element_issue(model, cell, id, caption, "failed", standards);
    }
    if is_too_wide {
        collector.add_unchecked(
            "header-cells/not-checked",
            "Table has too many columns to check which cells its header cells apply to",
            if part == 1 { WCAG } else { UA_WCAG },
            model.named(table, model.location(table)),
        );
    }

    let (mut has_th, mut has_td) = (false, false);
    stack.clear();
    stack.extend_from_slice(&model.elements[table].children);
    while let Some(e) = stack.pop() {
        let r = role(e);
        if r == "Table" || !crate::role_map::is_standard(r) {
            continue;
        }
        if r == "TH" {
            has_th = true;
        } else if r == "TD" {
            has_td = true;
        }
        if has_th && has_td {
            break;
        }
        stack.extend_from_slice(&model.elements[e].children);
    }
    let in_row = |&row: &usize| {
        let kids = kids_of(model, row).into_iter();
        kids.filter(|&c| matches!(role(c), "TD" | "TH")).count()
    };
    let widest = rows.iter().map(in_row).max().unwrap_or(0);
    if has_th && has_td {
        collector.record_pass(&["quality"]);
    } else if !has_th && widest > 0 && (rows.len() == 1 || widest == 1) {
        // A box around a text, or things that stand beside or below each other.
        let context = match (rows.len(), widest) {
            (1, 1) => "One cell".to_string(),
            (1, cells) => format!("One row with {cells} cells"),
            (rows, _) => format!("One column with {rows} cells"),
        };
        collector.add_element_issue_with(
            model,
            table,
            "table-cells/one-line",
            "Table has only one row or column and no header cells; a person has to check that it is a table",
            "warning",
            &["quality"],
            context,
        );
    } else {
        collector.add_element_issue(
            model,
            table,
            "table-cells/missing",
            "Table has no header cells or no data cells",
            "warning",
            &["quality"],
        );
    }
}

/// Detects auto-generated titles or alternative text that look like a local file path,
/// `file:` URI, UNC path, or bare file name with a 3-to-4-character alphanumeric extension.
pub fn looks_generated(text: &str) -> bool {
    let text = text.trim();
    let bytes = text.as_bytes();
    let drive =
        bytes.len() >= 3 && bytes[0].is_ascii_alphabetic() && bytes[1] == b':' && bytes[2] == b'\\';
    let file_protocol = text
        .strip_prefix("file:")
        .is_some_and(|rest| rest.starts_with('/'));
    let computer = {
        let name_char = |c: char| c.is_ascii_alphanumeric() || matches!(c, '-' | '–' | '—' | '_');
        let edge = |c: char| matches!(c, '-' | '–' | '—' | '_');
        let chars: Vec<(usize, char)> = text
            .char_indices()
            .take_while(|&(_, c)| name_char(c))
            .take(15)
            .collect();
        chars.first().is_some_and(|&(_, c)| !edge(c))
            && (1..=chars.len()).any(|n| {
                !edge(chars[n - 1].1)
                    && text[chars[n - 1].0 + chars[n - 1].1.len_utf8()..].starts_with("\\\\")
            })
    };
    let file_name = !text.contains(char::is_whitespace)
        && text.rfind('.').is_some_and(|dot| {
            let ext = &text[dot + 1..];
            (3..=4).contains(&ext.len()) && ext.bytes().all(|b| b.is_ascii_alphanumeric())
        });
    drive || file_protocol || computer || file_name
}

/// Image file extensions commonly inserted as raw file names by authoring tools when exporting
/// figures without real alternative text.
const IMAGE_EXTENSIONS: &[&str] = &[
    "png", "jpg", "jpeg", "gif", "bmp", "tif", "tiff", "webp", "svg", "eps", "wmf", "emf", "heic",
    "avif", "ico", "psd",
];

/// Whether an element's `/Alt` text looks like an auto-generated file path or image file name,
/// including image file names that contain spaces (such as `"Screenshot 2026-01-01.png"`).
fn looks_like_alt_file(text: &str) -> bool {
    let text = text.trim_matches(|c: char| c.is_whitespace() || c == '\0');
    if looks_generated(text) {
        return true;
    }
    if text.len() > 120 || text.contains(['\n', '\r', '\t']) {
        return false;
    }
    let Some((stem, ext)) = text.rsplit_once('.') else {
        return false;
    };
    if !IMAGE_EXTENSIONS
        .iter()
        .any(|known| ext.eq_ignore_ascii_case(known))
    {
        return false;
    }
    if stem.is_empty()
        || stem.ends_with(char::is_whitespace)
        || stem.ends_with('.')
        || stem.contains([':', ';', '?', '!', ',', '"'])
    {
        return false;
    }
    // Keep genuine multi-sentence or prose descriptions that happen to end with a file name quiet.
    stem.split_whitespace().count() <= 8
}

/// Validates structural ParentTree entries for every structure element's MCID and OBJR kids.
pub fn check_parent_tree(
    ctx: &crate::context::ValidationContext,
    model: &StructureModel,
    _pages: &[PageContent],
    collector: &mut IssueCollector,
) {
    const CHECK: &str = "parent-tree";
    const UA: &[&str] = &["pdfua"];
    let doc = model.doc;
    let has_tree = ctx
        .struct_tree_root
        .and_then(|r| get_dict_entry(doc, r, b"ParentTree"))
        .is_some_and(|v| !matches!(v, Object::Null));
    let mut reported_no_tree = false;
    let mut pages_without: FastSet<(Option<u32>, Option<lopdf::ObjectId>)> = FastSet::default();
    let mut keys_without = FastSet::default();
    if let Some(defect) = &ctx.parent_tree_defect {
        collector.add_issue(
            &format!("{CHECK}/malformed"),
            &format!(
                "The structural parent tree is no valid number tree: {defect} (ISO 32000-1, 7.9.7)"
            ),
            "failed",
            UA,
            crate::models::Occurrence::document(),
        );
    }
    let report = |collector: &mut IssueCollector, index: usize, id: &str, caption: &str| {
        collector.add_element_issue(
            model,
            index,
            &format!("{CHECK}/{id}"),
            caption,
            "failed",
            UA,
        )
    };
    enum Item {
        This,
        Other,
        Null,
        Invalid,
    }
    let item = |object: Option<&Object>, element: Option<lopdf::ObjectId>| -> Item {
        match object {
            None | Some(Object::Null) => Item::Null,
            Some(Object::Reference(id)) => match doc.get_object(*id) {
                Ok(Object::Dictionary(_)) => {
                    if Some(*id) == element {
                        Item::This
                    } else {
                        Item::Other
                    }
                }
                Ok(Object::Null) | Err(_) => Item::Null,
                Ok(_) => Item::Invalid,
            },
            Some(Object::Dictionary(_)) => Item::Other,
            Some(_) => Item::Invalid,
        }
    };
    type HolderKey = (
        Option<u32>,
        Option<lopdf::ObjectId>,
        Option<lopdf::ObjectId>,
    );
    enum HolderState<'a> {
        Skip,
        NoKey,
        HasKey(i64, Option<&'a Object>),
    }
    let mut last_holder: Option<(HolderKey, HolderState<'_>)> = None;
    for (index, element) in model.elements.iter().enumerate() {
        for kid in &element.kids {
            let Kid::Content(k) = *kid else { continue };
            let Some(content) = element.content.get(k) else {
                continue;
            };
            match *content {
                ContentRef::Mcid {
                    page,
                    page_obj,
                    stream,
                    mcid,
                } if page.is_some() || page_obj.is_some() => {
                    let cache_key = (page, page_obj, stream);
                    let state = match &last_holder {
                        Some((k, state)) if *k == cache_key => state,
                        _ => {
                            let holder = match stream {
                                Some(id) => doc
                                    .get_object(id)
                                    .ok()
                                    .and_then(|o| o.as_stream().ok())
                                    .map(|s| &s.dict),
                                None => page_obj
                                    .and_then(|id| doc.get_dictionary(id).ok())
                                    .or_else(|| {
                                        page.and_then(|p| {
                                            ctx.pages
                                                .get(&p)
                                                .and_then(|&id| doc.get_dictionary(id).ok())
                                        })
                                    }),
                            };
                            // When `/Pg` is not listed in `/Pages /Kids`, only validate if `/Pg`
                            // resolves to a page dictionary linked to a `/Pages` node (`/Parent /Kids`),
                            // matching `StructureModel::page_ref_state` (ISO 32000-1, 14.7.4.4).
                            let computed = if page.is_none()
                                && stream.is_none()
                                && !holder.is_some_and(|d| {
                                    get_dict_entry(doc, d, b"Parent")
                                        .and_then(|p| crate::pdf_utils::get_dict(doc, p))
                                        .is_some_and(|parent| parent.has(b"Kids"))
                                }) {
                                HolderState::Skip
                            } else if let Some(key) = holder
                                .and_then(|d| d.get_opt(b"StructParents"))
                                .and_then(|v| v.as_i64().ok())
                            {
                                let entry = if has_tree {
                                    match ctx.parent_tree_get(key) {
                                        Some(Object::Reference(id)) => doc.get_object(*id).ok(),
                                        other => other,
                                    }
                                } else {
                                    None
                                };
                                HolderState::HasKey(key, entry)
                            } else {
                                HolderState::NoKey
                            };
                            last_holder = Some((cache_key, computed));
                            &last_holder.as_ref().unwrap().1
                        }
                    };
                    if matches!(state, HolderState::Skip) {
                        continue;
                    }
                    // ISO 32000-1, Table 322: /ParentTree is required when any structure element
                    // contains content items.
                    if !has_tree && !reported_no_tree {
                        reported_no_tree = true;
                        collector.add_issue(
                            &format!("{CHECK}/absent"),
                            "Structure tree has tagged content but no parent tree (/ParentTree)",
                            "failed",
                            UA,
                            crate::models::Occurrence::document(),
                        );
                    }
                    let (key, entry) = match *state {
                        HolderState::HasKey(key, entry) => (key, entry),
                        HolderState::NoKey => {
                            let page_key = if page.is_some() {
                                (page, None)
                            } else {
                                (None, page_obj)
                            };
                            if pages_without.insert(page_key) {
                                report(
                                    collector,
                                    index,
                                    "page-key-missing",
                                    "Page with tagged content has no /StructParents key",
                                );
                            }
                            continue;
                        }
                        HolderState::Skip => continue,
                    };
                    if !has_tree {
                        continue;
                    }
                    match entry {
                        None | Some(Object::Null) => {
                            if keys_without.insert(key) {
                                report(
                                    collector,
                                    index,
                                    "entry-missing",
                                    "Parent tree has no entry for this /StructParents key",
                                );
                            }
                        }
                        Some(Object::Array(items)) => {
                            match usize::try_from(mcid).ok().filter(|&m| m < items.len()) {
                                None => report(
                                    collector,
                                    index,
                                    "mcid-missing",
                                    "Parent tree has no entry for this marked-content identifier",
                                ),
                                Some(m) => match item(items.get(m), element.id) {
                                    Item::This => collector.record_pass(UA),
                                    Item::Other => report(
                                        collector,
                                        index,
                                        "entry-mismatch",
                                        "Parent tree points to a different structure element than the one that owns this content",
                                    ),
                                    Item::Null => {}
                                    Item::Invalid => report(
                                        collector,
                                        index,
                                        "entry-invalid",
                                        "Parent tree entry is not a structure element",
                                    ),
                                },
                            }
                        }
                        Some(_) => report(
                            collector,
                            index,
                            "entry-invalid",
                            "Parent tree entry is not a structure element",
                        ),
                    }
                }
                ContentRef::Objr { object, .. } => {
                    let Ok(annotation) = doc.get_dictionary(object) else {
                        continue;
                    };
                    let is_annotation = annotation.get_opt(b"Type").and_then(|t| t.as_name().ok())
                        == Some(b"Annot")
                        || (annotation.has(b"Subtype") && annotation.has(b"Rect"));
                    if !is_annotation || !model.is_page_annotation(object) {
                        continue;
                    }
                    if !has_tree && !reported_no_tree {
                        reported_no_tree = true;
                        collector.add_issue(
                            &format!("{CHECK}/absent"),
                            "Structure tree has tagged content but no parent tree (/ParentTree)",
                            "failed",
                            UA,
                            crate::models::Occurrence::document(),
                        );
                    }
                    let Some(key) = annotation
                        .get_opt(b"StructParent")
                        .and_then(|v| v.as_i64().ok())
                    else {
                        report(
                            collector,
                            index,
                            "annotation-key-missing",
                            "Tagged annotation has no /StructParent key",
                        );
                        continue;
                    };
                    if !has_tree {
                        continue;
                    }
                    let entry = ctx.parent_tree_get(key);
                    match item(entry, element.id) {
                        Item::This => collector.record_pass(UA),
                        Item::Other => report(
                            collector,
                            index,
                            "entry-mismatch",
                            "Parent tree points to a different structure element than the one that owns this content",
                        ),
                        Item::Null => report(
                            collector,
                            index,
                            "entry-missing",
                            "Parent tree has no entry for this /StructParents key",
                        ),
                        Item::Invalid => report(
                            collector,
                            index,
                            "entry-invalid",
                            "Parent tree entry is not a structure element",
                        ),
                    }
                }
                _ => {}
            }
        }
    }
}
