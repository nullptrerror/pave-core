// Copyright 2026 Matias Miranda Noriega (NullPtrError)
// SPDX-License-Identifier: MPL-2.0

//! `table-tagging` (Quality): numbers that are below and beside each other are a table. Without its
//! tags, a screen reader reads one number after the other, and nobody knows what they belong to.

use std::collections::BTreeMap;

use crate::collector::IssueCollector;
use crate::content_model::{union, union_all, LeafKind, PageContent};
use crate::context::ValidationContext;
use crate::fasthash::{shell_sort_by, FastMap, FastSet};
use crate::models::{quoted, Bounds, Occurrence};
use crate::pdf_utils::{get_dict, get_dict_entry, get_rect_resolved, inherited_field_entry};
use crate::rules::annotations::{is_type, shown_on_page};
use crate::rules::artifacted::{intersects, text};
use crate::rules::lists::trimmed;
use crate::rules::readable::is_shown;
use crate::rules::text::page_by_number;
use crate::rules::text_runs::neighbours;
use crate::rules::texts::{Block, Line, Texts, PLAIN};
use crate::structure_model::{ContentRef, StructureModel};

/// A table has at least so many rows with so many cells, and so many columns of numbers.
const ROWS: usize = 3;
const CELLS: usize = 3;
const NUMBERS: usize = 2;
/// So many texts beside each other are no table.
const MOST_CELLS: usize = 100;
/// How many characters the names of the rows have on average, at most.
const LONGEST_LABEL: usize = 40;
/// Lines with so many characters on average that all have the same width are running text.
const SHORTEST_LINE: usize = 25;
/// How far apart two rows can be, in heights of a line.
const FURTHEST: f64 = 4.5;

/// A table that has no tags of its own.
pub(crate) struct Table {
    page: u32,
    element: usize,
    bounds: Bounds,
    rows: usize,
    /// How many of its columns have numbers.
    numbers: usize,
    first_row: String,
    /// Optional custom description (used for non-numeric form-grid tables).
    context: Option<String>,
}

impl Table {
    pub(super) fn overlaps(&self, page: u32, bounds: &Bounds) -> bool {
        self.page == page && intersects(&self.bounds, bounds)
    }
}

/// The texts at one height of a page, from the left to the right.
struct Row<'a> {
    middle: f64,
    height: f64,
    cells: Vec<&'a Block>,
}

fn middle(cell: &Block) -> f64 {
    0.5 * (cell.bounds.bottom + cell.bounds.top)
}

/// Whether two cells can be in the same column: they start, end, or have their middle at the same
/// place.
fn is_aligned(a: &Block, b: &Block) -> bool {
    let (a, b) = (&a.bounds, &b.bounds);
    let (left, right) = (a.left - b.left, a.right - b.right);
    left.abs() < 3.0 || right.abs() < 3.0 || (left + right).abs() < 5.0
}

/// Whether a text is only the bracket in front of a matrix, or a part of one.
fn is_bracket(cell: &&Block) -> bool {
    let mut characters = trimmed(&cell.text).chars();
    let first = characters.next();
    let is_left = |c| matches!(c, '[' | '(' | '\u{239B}'..='\u{239D}' | '\u{23A1}'..='\u{23A3}');
    first.is_some_and(is_left) && characters.next().is_none()
}

fn is_number(cell: &Block) -> bool {
    let is_sign = |c: char| {
        c.is_whitespace()
            || matches!(
                c,
                '.' | ',' | '\'' | '\u{2019}' | '%' | '+' | '-' | '\u{2212}' | '\u{2013}'
            )
            || matches!(
                c,
                '(' | ')' | '<' | '>' | '~' | '\u{B1}' | '*' | '$' | '\u{20AC}' | '\u{A3}'
            )
    };
    let mut others = cell.text.chars().filter(|&c| !is_sign(c)).peekable();
    // Numbers with a comma after them are a list.
    others.peek().is_some()
        && others.all(|c| c.is_ascii_digit())
        && !trimmed(&cell.text).ends_with(',')
}

/// Whether the numbers of a column only count, as those of the lines of a form do. A few of these
/// can be missing.
fn only_counts(column: &[&Block]) -> bool {
    let values = column.iter().map(|cell| trimmed(&cell.text).parse::<u32>());
    let Ok(values) = values.collect::<Result<Vec<u32>, _>>() else {
        return false;
    };
    let steps = || values.windows(2).map(|pair| (pair[0], pair[1]));
    let next = steps().filter(|&(a, b)| b == a || b == a + 1).count();
    steps().all(|(a, b)| a <= b) && 3 * (values.len() - 1) <= 4 * next
}

/// The rows of a page, from the top to the bottom.
fn rows<'a>(mut cells: Vec<&'a Block>) -> Vec<Row<'a>> {
    shell_sort_by(&mut cells, |a, b| {
        middle(b)
            .total_cmp(&middle(a))
            .then_with(|| a.element.cmp(&b.element))
            .then_with(|| a.bounds.left.total_cmp(&b.bounds.left))
    });
    let mut rows: Vec<Row> = Vec::new();
    for cell in cells {
        let (at, height) = (middle(cell), cell.bounds.height());
        match rows.last_mut() {
            Some(row) if row.middle - at < 0.45 * row.height.min(height) => row.cells.push(cell),
            _ => rows.push(Row {
                middle: at,
                height,
                cells: vec![cell],
            }),
        }
    }
    for row in &mut rows {
        let left = |cell: &Block| cell.bounds.left;
        shell_sort_by(&mut row.cells, |a, b| {
            left(a)
                .total_cmp(&left(b))
                .then_with(|| a.element.cmp(&b.element))
        });
    }
    rows
}

/// Whether most of the texts of a column are numbers, and these do more than count.
fn has_numbers(column: &[&Block]) -> bool {
    let numbers: Vec<&Block> = column.iter().copied().filter(|c| is_number(c)).collect();
    numbers.len() >= ROWS && 10 * numbers.len() >= 7 * column.len() && !only_counts(&numbers)
}

/// Whether a column has the names of the rows. It has no long lines, and most of these do not start
/// and end at the same places, as those of a paragraph do.
fn is_label(column: &[&Block]) -> bool {
    let characters: usize = column.iter().map(|cell| cell.characters).sum();
    let ends = |cell: &Block| (cell.bounds.left.round(), cell.bounds.right.round());
    let same = |pair: &&[&Block]| ends(pair[0]) == ends(pair[1]);
    let is_text = characters >= SHORTEST_LINE * column.len()
        && 2 * column.windows(2).filter(same).count() >= column.len() - 1;
    column.len() >= ROWS && characters <= LONGEST_LABEL * column.len() && !is_text
}

/// The table that some rows are, if they have enough numbers.
fn table(rows: &[&Row]) -> Option<Table> {
    if rows.len() < ROWS {
        return None;
    }
    let mut columns: Vec<Vec<&Block>> = Vec::new();
    for cell in rows.iter().flat_map(|row| &row.cells) {
        let is_in = |column: &Vec<&Block>| column.last().is_some_and(|c| is_aligned(c, cell));
        match columns.iter().position(is_in) {
            Some(column) => columns[column].push(cell),
            None if columns.len() == 2 * MOST_CELLS => return None,
            None => columns.push(vec![cell]),
        }
    }
    // Numbers in front of the names of most rows that are only beside a few of them belong to
    // something else, such as a chart. The lines of a form have their number on both sides.
    let is_in_most = |column: &&Vec<&Block>| 2 * column.len() >= rows.len();
    let names = columns
        .iter()
        .filter(is_in_most)
        .filter(|column| is_label(column) && !has_numbers(column));
    let names = names
        .map(|column| column[0].bounds.left)
        .reduce(f64::max)
        .unwrap_or(f64::NEG_INFINITY);
    let mut numbers: Vec<&Vec<&Block>> = Vec::new();
    for column in columns.iter().filter(|column| has_numbers(column)) {
        if !is_in_most(&column) && column[0].bounds.left < names {
            continue;
        }
        let texts = |column: &[&'_ Block]| -> Vec<String> {
            let texts = column.iter().map(|cell| trimmed(&cell.text).to_string());
            texts.collect()
        };
        if !numbers.iter().any(|other| texts(other) == texts(column)) {
            numbers.push(column);
        }
    }
    if numbers.len() < NUMBERS {
        return None;
    }
    // The text in front of the first column of numbers says what a row is about. Long lines there,
    // and all that is behind the last one, can be another column of the page.
    let place = |column: &[&Block]| {
        column
            .iter()
            .fold(None, |all, cell| union(all, cell.bounds))
    };
    let all = numbers
        .iter()
        .fold(None, |all, column| match place(column) {
            Some(bounds) => union(all, bounds),
            None => all,
        })?;
    let labels = columns
        .iter()
        .filter(|column| is_label(column))
        .filter_map(|label| place(label));
    let labels = labels
        .map(|label| label.left)
        .filter(|&left| left < all.left);
    let start = labels.reduce(f64::max).unwrap_or(all.left);
    let is_inside = |cell: &&&Block| (start..all.right).contains(&cell.bounds.left);
    let cells = rows
        .iter()
        .flat_map(|row| row.cells.iter().filter(is_inside));
    let bounds = cells.fold(None, |all, cell| union(all, cell.bounds))?;
    let top = rows.iter().find_map(|row| {
        let cells: Vec<&Block> = row.cells.iter().filter(is_inside).copied().collect();
        (!cells.is_empty()).then_some(cells)
    })?;
    let texts: Vec<&str> = top.iter().map(|cell| trimmed(&cell.text)).collect();
    Some(Table {
        page: top[0].page,
        element: top[0].element,
        bounds,
        rows: rows.len(),
        numbers: numbers.len(),
        first_row: texts.join(" "),
        context: None,
    })
}

/// The tables of a page.
fn tables_of(cells: Vec<&Block>) -> Vec<Table> {
    let all = rows(cells);
    let mut tables = Vec::new();
    let mut open: Vec<&Row> = Vec::new();
    // The last line, which can be the second one of a cell.
    let mut last: Option<&Row> = None;
    for row in &all {
        let is_near = last
            .is_some_and(|last| last.middle - row.middle <= FURTHEST * last.height.max(row.height));
        let above = open.last().filter(|_| is_near);
        let goes_on = above.is_some_and(|above| {
            if row.cells.len() > MOST_CELLS {
                return false;
            }
            let is_below = |cell: &&&Block| above.cells.iter().any(|c| is_aligned(c, cell));
            let shared = row.cells.iter().filter(is_below).count();
            let fewest = row.cells.len().min(above.cells.len());
            // The second line of a cell or the name of some rows. A text that is below several
            // cells is something else.
            if row.cells.len() < CELLS {
                let is_across = |cell: &&Block| {
                    let (left, right) = (cell.bounds.left, cell.bounds.right);
                    let is_above = |c: &&&Block| c.bounds.left < right && left < c.bounds.right;
                    above.cells.iter().filter(is_above).nth(1).is_some()
                };
                return !row.cells.iter().any(is_across);
            }
            shared >= CELLS && 5 * shared >= 3 * fewest
        });
        if !goes_on {
            tables.extend(table(&open));
            open.clear();
        }
        if (CELLS..=MOST_CELLS).contains(&row.cells.len()) {
            open.push(row);
        }
        last = Some(row);
    }
    tables.extend(table(&open));
    tables
}

/// The tables of a document that are tagged as paragraphs.
pub(super) fn tables(
    ctx: &ValidationContext,
    model: &StructureModel,
    page_list: &[PageContent],
    lines: &[Line],
) -> Vec<Table> {
    let mut pages: BTreeMap<u32, Vec<&Block>> = BTreeMap::new();
    for line in lines {
        pages.entry(line.block.page).or_default().push(&line.block);
    }
    let is_plain = |cell: &&Block| {
        let mut around = std::iter::successors(Some(cell.element), |&at| model.elements[at].parent);
        around.all(|at| PLAIN.contains(&model.elements[at].mapped.as_str()))
    };
    let has_text = |cell: &&Block| cell.text.contains(char::is_alphanumeric);
    let mut found = Vec::new();
    for (page_num, cells) in &pages {
        let mut page_tables = Vec::new();
        // Most pages have only a few numbers.
        if cells.iter().filter(|cell| is_number(cell)).count() >= NUMBERS * ROWS {
            let (brackets, rest): (Vec<_>, Vec<_>) = cells.iter().copied().partition(is_bracket);
            // A matrix is a formula.
            let is_matrix = |table: &Table| {
                let is_in_front = |bracket: &&Block| {
                    let gap = table.bounds.left - bracket.bounds.right;
                    (-1.0..bracket.bounds.height()).contains(&gap)
                        && (table.bounds.bottom..table.bounds.top).contains(&middle(bracket))
                };
                brackets.iter().any(is_in_front)
            };
            let plain_cells = rest.into_iter().filter(has_text).filter(is_plain).collect();
            let tables = tables_of(plain_cells).into_iter();
            page_tables.extend(tables.filter(|table| !is_matrix(table)));
        }
        if let Some(page) = page_by_number(page_list, *page_num) {
            if page.rotation % 360 == 0 {
                let fields = visible_input_widgets(ctx, *page_num);
                if fields.len() >= 6 {
                    let plain: Vec<&Block> = cells
                        .iter()
                        .copied()
                        .filter(has_text)
                        .filter(is_plain)
                        .collect();
                    form_grid_tables(model, page, fields, &plain, &mut page_tables);
                }
            }
        }
        found.extend(page_tables);
    }
    found
}

/// Collects visible wide single-line text/choice `/Widget` annotation rectangles on `page_number`
/// (excluding buttons, checkboxes, radio buttons, and signature fields).
fn visible_input_widgets(ctx: &ValidationContext, page_number: u32) -> Vec<Bounds> {
    let doc = ctx.doc;
    let Some(&page_id) = ctx.pages.get(&page_number) else {
        return Vec::new();
    };
    let Some(page_dict) = doc.get_object(page_id).ok().and_then(|o| get_dict(doc, o)) else {
        return Vec::new();
    };
    let annots = ctx.page_annotations(page_dict);
    if annots.len() < 6 {
        return Vec::new();
    }
    let mut out = Vec::new();
    for item in annots {
        let Some(annot) = get_dict(doc, item) else {
            continue;
        };
        if !is_type(doc, annot, b"Widget") || !shown_on_page(ctx, annot, page_id) {
            continue;
        }
        let ft = inherited_field_entry(doc, annot, b"FT").and_then(|o| o.as_name().ok());
        if matches!(ft, Some(b"Btn" | b"Sig")) {
            continue;
        }
        let Some(r) = get_dict_entry(doc, annot, b"Rect").and_then(|o| get_rect_resolved(doc, o))
        else {
            continue;
        };
        let b = Bounds::new(r[0], r[1], r[2], r[3]).in_order();
        if b.width() >= 40.0 && (6.0..=40.0).contains(&b.height()) {
            out.push(b);
        }
    }
    out
}

/// Returns bounding boxes of existing tagged `Table` elements on `page` so form-grid detection
/// skips fields already structured inside a table.
fn tagged_table_bounds(model: &StructureModel, page: &PageContent) -> Vec<Bounds> {
    if !model.elements.iter().any(|e| e.mapped == "Table") {
        return Vec::new();
    }
    let mut out = Vec::new();
    let mut stack = Vec::new();
    for (idx, elem) in model.elements.iter().enumerate() {
        if elem.mapped != "Table" {
            continue;
        }
        stack.clear();
        stack.push(idx);
        let mut bounds: Option<Bounds> = None;
        while let Some(cur) = stack.pop() {
            let el = &model.elements[cur];
            for content in &el.content {
                if let ContentRef::Mcid {
                    page: Some(pg),
                    stream,
                    mcid,
                    ..
                } = *content
                {
                    if pg == page.page_number {
                        if let Some(seq) = page.sequence_leaves(stream, mcid) {
                            for &li in seq {
                                if let Some(b) = page.leaves.get(li).and_then(|l| l.union()) {
                                    bounds = union(bounds, b.in_order());
                                }
                            }
                        }
                    }
                }
            }
            for &child in &el.children {
                stack.push(child);
            }
        }
        if let Some(b) = bounds {
            out.push(b);
        }
    }
    out
}

/// Detects rectangular multi-column grids of fillable form fields under a shared plain-text
/// column-header row (either 2+ field columns paired with an aligned left column of 3+ row labels,
/// or 3+ field columns each headed by an aligned column header) when the interior of the field
/// columns contains only empty blanks or repeated identical sub-labels (not distinct per-row
/// key-value field labels).
fn form_grid_tables(
    model: &StructureModel,
    page: &PageContent,
    mut fields: Vec<Bounds>,
    plain: &[&Block],
    out: &mut Vec<Table>,
) {
    // 1. Sort and deduplicate nearly identical overlapping widgets.
    if fields.len() < 6 {
        return;
    }
    shell_sort_by(&mut fields, |a, b| {
        a.left
            .total_cmp(&b.left)
            .then_with(|| b.top.total_cmp(&a.top))
    });
    // Deduplicate nearly identical overlapping widgets.
    let mut unique: Vec<Bounds> = Vec::with_capacity(fields.len());
    for f in fields {
        let dup = unique.iter().any(|u| {
            (u.left - f.left).abs() <= 2.0
                && (u.right - f.right).abs() <= 2.0
                && (u.bottom - f.bottom).abs() <= 2.0
                && (u.top - f.top).abs() <= 2.0
        });
        if !dup {
            unique.push(f);
        }
    }
    if unique.len() < 6 {
        return;
    }

    // 2. Group fields into vertical columns matching (left, right) within 6 pt.
    struct FieldCol {
        left: f64,
        right: f64,
        cells: Vec<Bounds>,
    }
    let mut cols: Vec<FieldCol> = Vec::new();
    for f in unique {
        if let Some(col) = cols
            .iter_mut()
            .find(|c| (c.left - f.left).abs() <= 6.0 && (c.right - f.right).abs() <= 6.0)
        {
            col.left = col.left.min(f.left);
            col.right = col.right.max(f.right);
            col.cells.push(f);
        } else {
            cols.push(FieldCol {
                left: f.left,
                right: f.right,
                cells: vec![f],
            });
        }
    }
    for col in &mut cols {
        shell_sort_by(&mut col.cells, |a, b| b.top.total_cmp(&a.top));
        // Keep vertically disjoint top-to-bottom cells.
        let mut clean: Vec<Bounds> = Vec::with_capacity(col.cells.len());
        for c in col.cells.drain(..) {
            if clean.last().is_none_or(|prev| prev.bottom >= c.top - 2.0) {
                clean.push(c);
            }
        }
        col.cells = clean;
    }
    cols.retain(|c| c.cells.len() >= ROWS);
    if cols.len() < 2 {
        return;
    }
    shell_sort_by(&mut cols, |a, b| a.left.total_cmp(&b.left));

    let existing_tables = tagged_table_bounds(model, page);

    // 3. Scan maximal horizontally disjoint adjacent column groups that share >= 3 aligned row bands.
    let mut c0 = 0usize;
    while c0 + 1 < cols.len() {
        let mut c1 = c0 + 1;
        while c1 < cols.len() && cols[c1 - 1].right <= cols[c1].left + 2.0 {
            c1 += 1;
        }
        let group = &cols[c0..c1];
        if group.len() < 2 {
            c0 = c1;
            continue;
        }

        // Find shared y-bands present across every column in `group`.
        let mut shared_rows: Vec<(f64, f64)> = Vec::new();
        for f0 in &group[0].cells {
            let mut row_bottom = f0.bottom;
            let mut row_top = f0.top;
            let all_match = group[1..].iter().all(|col| {
                col.cells.iter().any(|f| {
                    if (f.bottom - f0.bottom).abs() <= 4.0 && (f.top - f0.top).abs() <= 4.0 {
                        row_bottom = row_bottom.min(f.bottom);
                        row_top = row_top.max(f.top);
                        true
                    } else {
                        false
                    }
                })
            });
            if all_match {
                shared_rows.push((row_bottom, row_top));
            }
        }
        // Split into contiguous vertical runs (adjacent rows <= 75 pt apart).
        let mut r_start = 0usize;
        while r_start < shared_rows.len() {
            let mut r_end = r_start + 1;
            while r_end < shared_rows.len()
                && shared_rows[r_end - 1].0 - shared_rows[r_end].1 <= 75.0
            {
                r_end += 1;
            }
            let run = &shared_rows[r_start..r_end];
            r_start = r_end;
            if run.len() < ROWS {
                continue;
            }
            let grid_bounds = Bounds::new(
                group[0].left,
                run.last().unwrap().0,
                group.last().unwrap().right,
                run.first().unwrap().1,
            );
            if existing_tables.iter().any(|t| intersects(t, &grid_bounds))
                || out.iter().any(|t| intersects(&t.bounds, &grid_bounds))
            {
                continue;
            }

            // 4. Find a shared column-header row directly above the top of the field grid.
            let above_cells: Vec<&Block> = plain
                .iter()
                .copied()
                .filter(|b| {
                    b.bounds.bottom >= grid_bounds.top - 4.0
                        && b.bounds.bottom <= grid_bounds.top + 48.0
                        && b.characters <= 45
                        && b.text.chars().any(char::is_alphabetic)
                        && !trimmed(&b.text).ends_with(['.', '?', '!'])
                })
                .collect();
            let header_rows = rows(above_cells);
            let mut matched_hdr: Option<(Vec<&Block>, Option<&Block>)> = None;
            // Search from lowest (closest to grid) upwards.
            for hrow in header_rows.iter().rev() {
                if hrow.cells.len() < group.len() {
                    continue;
                }
                let mut col_hdrs: Vec<&Block> = Vec::with_capacity(group.len());
                let mut ok = true;
                for (ci, col) in group.iter().enumerate() {
                    let prev_right = if ci > 0 {
                        group[ci - 1].right
                    } else {
                        f64::NEG_INFINITY
                    };
                    let next_left = if ci + 1 < group.len() {
                        group[ci + 1].left
                    } else {
                        f64::INFINITY
                    };
                    let hit = hrow.cells.iter().copied().find(|h| {
                        h.bounds.left < col.right
                            && col.left < h.bounds.right
                            && h.bounds.left >= prev_right - 4.0
                            && h.bounds.right <= next_left + 4.0
                    });
                    if let Some(h) = hit {
                        col_hdrs.push(h);
                    } else {
                        ok = false;
                        break;
                    }
                }
                if !ok {
                    continue;
                }
                // Optional left-hand row-label column header to the left of the first field column.
                let left_hdr = hrow
                    .cells
                    .iter()
                    .copied()
                    .filter(|h| {
                        h.bounds.right <= group[0].left + 4.0
                            && group[0].left - h.bounds.right <= 90.0
                    })
                    .max_by(|a, b| a.bounds.right.total_cmp(&b.bounds.right));
                matched_hdr = Some((col_hdrs, left_hdr));
                break;
            }
            let Some((col_hdrs, left_hdr)) = matched_hdr else {
                continue;
            };

            // 5. Check left-hand row labels if present, and enforce 3+ total columns.
            let mut row_labels: Vec<&Block> = Vec::new();
            if let Some(lh) = left_hdr {
                row_labels = plain
                    .iter()
                    .copied()
                    .filter(|b| {
                        b.bounds.bottom >= grid_bounds.bottom - 12.0
                            && b.bounds.top <= grid_bounds.top + 10.0
                            && b.bounds.right <= group[0].left + 4.0
                            && (b.bounds.left - lh.bounds.left).abs() <= 12.0
                            && b.characters <= 35
                            && b.text.chars().any(char::is_alphabetic)
                    })
                    .collect();
            }
            let has_left_col = left_hdr.is_some() && row_labels.len() >= ROWS;
            let total_cols = group.len() + usize::from(has_left_col);
            if total_cols < CELLS {
                continue;
            }
            // If there is no left row-label column (3+ field columns directly), require bold
            // header styling across the matched column headers to avoid mistaking plain prose lines.
            if !has_left_col && !col_hdrs.iter().all(|h| h.is_bold) {
                continue;
            }

            // 6. Guard against multi-column key-value forms: interior text inside each field column
            // must be absent or repeated template sub-labels (at most 1 unique-once text per column).
            let mut interior_bounds: Option<Bounds> = None;
            let mut looks_key_value = false;
            for col in group {
                let mut counts: FastMap<String, usize> = FastMap::default();
                for b in plain {
                    if b.bounds.left >= col.left - 4.0
                        && b.bounds.right <= col.right + 4.0
                        && b.bounds.bottom >= grid_bounds.bottom - 16.0
                        && b.bounds.top <= grid_bounds.top + 4.0
                    {
                        let key = trimmed(&b.text).to_lowercase();
                        *counts.entry(key).or_insert(0) += 1;
                        interior_bounds = union(interior_bounds, b.bounds);
                    }
                }
                let unique_once = counts.values().filter(|&&c| c == 1).count();
                if unique_once >= 2 {
                    looks_key_value = true;
                    break;
                }
            }
            if looks_key_value {
                continue;
            }

            // 7. Compute tight union bounds and honest summary context.
            let mut bounds = grid_bounds;
            if let Some(ib) = interior_bounds {
                bounds = union(Some(bounds), ib).unwrap_or(bounds);
            }
            let mut hdr_texts: Vec<&str> = Vec::with_capacity(total_cols);
            let mut first_elem = col_hdrs[0].element;
            if has_left_col {
                if let Some(lh) = left_hdr {
                    first_elem = lh.element;
                    bounds = union(Some(bounds), lh.bounds).unwrap_or(bounds);
                    hdr_texts.push(trimmed(&lh.text));
                }
                for rl in &row_labels {
                    bounds = union(Some(bounds), rl.bounds).unwrap_or(bounds);
                }
            }
            for h in &col_hdrs {
                bounds = union(Some(bounds), h.bounds).unwrap_or(bounds);
                hdr_texts.push(trimmed(&h.text));
            }
            let logical_rows = if has_left_col {
                row_labels.len()
            } else {
                run.len()
            };
            let first_row = hdr_texts.join(" ");
            let context = format!(
                "{logical_rows} rows and {total_cols} columns of form fields, the first row is {}",
                quoted(&first_row)
            );
            out.push(Table {
                page: page.page_number,
                element: first_elem,
                bounds,
                rows: logical_rows,
                numbers: 0,
                first_row,
                context: Some(context),
            });
        }
        c0 = c1;
    }
}

/// A table that is wrapped inside a `Figure` element rather than tagged as `Table`.
struct FigureTable {
    page: u32,
    element: usize,
    bounds: Bounds,
    context: String,
}

/// A merged collinear horizontal or vertical rule segment.
#[derive(Clone, Copy)]
struct RuleLine {
    coord: f64,
    start: f64,
    end: f64,
}

impl RuleLine {
    fn span(self) -> f64 {
        self.end - self.start
    }
}

type Segment = (f64, f64, f64);

/// Merges collinear segments whose coordinates lie within `coord_tol` and whose spans touch or
/// overlap within `gap_tol`.
fn merge_rules(mut segs: Vec<Segment>, coord_tol: f64, gap_tol: f64) -> Vec<RuleLine> {
    if segs.is_empty() {
        return Vec::new();
    }
    shell_sort_by(&mut segs, |a, b| {
        a.0.total_cmp(&b.0).then_with(|| a.1.total_cmp(&b.1))
    });
    let mut out = Vec::new();
    let mut i = 0;
    while i < segs.len() {
        let base = segs[i].0;
        let mut j = i + 1;
        while j < segs.len() && segs[j].0 - base <= coord_tol {
            j += 1;
        }
        let intervals = &mut segs[i..j];
        shell_sort_by(intervals, |a, b| a.1.total_cmp(&b.1));
        let mut cur_s = intervals[0].1;
        let mut cur_e = intervals[0].2;
        let mut coord_sum = intervals[0].0;
        let mut count = 1.0;
        for &(c, s, e) in &intervals[1..] {
            if s <= cur_e + gap_tol {
                cur_e = cur_e.max(e);
                coord_sum += c;
                count += 1.0;
            } else {
                out.push(RuleLine {
                    coord: coord_sum / count,
                    start: cur_s,
                    end: cur_e,
                });
                cur_s = s;
                cur_e = e;
                coord_sum = c;
                count = 1.0;
            }
        }
        out.push(RuleLine {
            coord: coord_sum / count,
            start: cur_s,
            end: cur_e,
        });
        i = j;
    }
    out
}

/// Extracts horizontal and vertical vector rules from `leaf` and counts curves or diagonal edges.
fn extract_figure_rules(
    leaf: &crate::content_model::Leaf,
    h_segs: &mut Vec<(f64, f64, f64)>,
    v_segs: &mut Vec<(f64, f64, f64)>,
    non_ortho: &mut usize,
) {
    let before = h_segs.len() + v_segs.len();
    let mut had_subpaths = false;
    for key in ["subpaths", "strokeSubpaths"] {
        let Some(paths) = leaf.raw.view(key).and_then(|v| v.packed_subpaths()) else {
            continue;
        };
        had_subpaths = true;
        for subpath in paths {
            let h_start = h_segs.len();
            let v_start = v_segs.len();
            let mut first: Option<[f64; 2]> = None;
            let mut prev: Option<[f64; 2]> = None;
            let mut count = 0usize;
            let mut small_diag = 0usize;
            let mut big_diag = 0usize;
            let mut min_x = f64::INFINITY;
            let mut min_y = f64::INFINITY;
            let mut max_x = f64::NEG_INFINITY;
            let mut max_y = f64::NEG_INFINITY;
            let mut invalid = false;

            let mut record_seg = |a: [f64; 2], c: [f64; 2]| {
                let dx = (c[0] - a[0]).abs();
                let dy = (c[1] - a[1]).abs();
                if dx <= 0.5 && dy <= 0.5 {
                    return;
                }
                if dy <= 0.5 && dx >= 12.0 {
                    h_segs.push((0.5 * (a[1] + c[1]), a[0].min(c[0]), a[0].max(c[0])));
                } else if dx <= 0.5 && dy >= 10.0 {
                    v_segs.push((0.5 * (a[0] + c[0]), a[1].min(c[1]), a[1].max(c[1])));
                } else if dx > 2.0 && dy > 2.0 {
                    big_diag += 1;
                } else if dx > 0.15 && dy > 0.15 {
                    small_diag += 1;
                }
            };

            for p in subpath {
                if !p[0].is_finite() || !p[1].is_finite() || count >= 2048 {
                    invalid = true;
                    break;
                }
                min_x = min_x.min(p[0]);
                min_y = min_y.min(p[1]);
                max_x = max_x.max(p[0]);
                max_y = max_y.max(p[1]);
                if let Some(a) = prev {
                    record_seg(a, p);
                } else {
                    first = Some(p);
                }
                prev = Some(p);
                count += 1;
            }
            if invalid {
                h_segs.truncate(h_start);
                v_segs.truncate(v_start);
                *non_ortho += 1;
                continue;
            }
            if count < 2 {
                continue;
            }
            if count == 4 {
                if let (Some(last), Some(start)) = (prev, first) {
                    record_seg(last, start);
                }
            }
            let w = max_x - min_x;
            let h = max_y - min_y;
            if h <= 3.5 && w >= 12.0 {
                h_segs.truncate(h_start);
                v_segs.truncate(v_start);
                h_segs.push((0.5 * (min_y + max_y), min_x, max_x));
            } else if w <= 3.5 && h >= 10.0 {
                h_segs.truncate(h_start);
                v_segs.truncate(v_start);
                v_segs.push((0.5 * (min_x + max_x), min_y, max_y));
            } else if big_diag > 0 || small_diag >= 8 {
                *non_ortho += big_diag.max(1);
            }
        }
    }
    if !had_subpaths {
        if leaf.points > 0 {
            *non_ortho += 1;
        }
        if h_segs.len() + v_segs.len() == before {
            if let Some(b) = leaf.union().map(Bounds::in_order) {
                if b.height() <= 3.5 && b.width() >= 12.0 {
                    h_segs.push((0.5 * (b.bottom + b.top), b.left, b.right));
                } else if b.width() <= 3.5 && b.height() >= 10.0 {
                    v_segs.push((0.5 * (b.left + b.right), b.bottom, b.top));
                } else if leaf.points == 0 && b.width() >= 15.0 && b.height() >= 10.0 {
                    h_segs.push((b.bottom, b.left, b.right));
                    h_segs.push((b.top, b.left, b.right));
                    v_segs.push((b.left, b.bottom, b.top));
                    v_segs.push((b.right, b.bottom, b.top));
                }
            }
        }
    }
}

fn has_alpha_word(s: &str) -> bool {
    s.split(|c: char| !c.is_alphabetic())
        .any(|w| w.chars().count() >= 3)
}

/// Deduplicates sorted coordinates that are within `min_step` of the previous kept coordinate.
fn dedup_coords(sorted: Vec<f64>, min_step: f64) -> Vec<f64> {
    let mut out: Vec<f64> = Vec::new();
    for v in sorted {
        if out.last().is_none_or(|&prev| (v - prev).abs() >= min_step) {
            out.push(v);
        }
    }
    out
}

/// Merged orthogonal rules extracted from a `Figure`.
struct FigureRules<'a> {
    h_lines: &'a [RuleLine],
    v_lines: &'a [RuleLine],
    non_ortho: usize,
}

/// Detects an axis-aligned ruled Cartesian grid table (at least 3 populated rows x 3 populated
/// columns) drawn as pure orthogonal lines/rectangles inside a `Figure`.
fn detect_ruled_grid(
    fig_idx: usize,
    page_num: u32,
    fig_bounds: Bounds,
    cells: &[Block],
    total_chars: usize,
    rules: FigureRules<'_>,
) -> Option<FigureTable> {
    let FigureRules {
        h_lines,
        v_lines,
        non_ortho,
    } = rules;
    if non_ortho > 0 || h_lines.len() < 4 || v_lines.len() < 4 {
        return None;
    }
    let max_w = h_lines.iter().map(|l| l.span()).fold(0.0_f64, f64::max);
    let max_h = v_lines.iter().map(|l| l.span()).fold(0.0_f64, f64::max);
    if max_w < 120.0 || max_h < 40.0 {
        return None;
    }
    let wide_h: Vec<RuleLine> = h_lines
        .iter()
        .copied()
        .filter(|l| l.span() >= 0.65 * max_w)
        .collect();
    let tall_v: Vec<RuleLine> = v_lines
        .iter()
        .copied()
        .filter(|l| l.span() >= 0.65 * max_h)
        .collect();
    let mut ys: Vec<f64> = wide_h.iter().map(|l| l.coord).collect();
    ys.sort_by(f64::total_cmp);
    ys.reverse();
    let ys = dedup_coords(ys, 8.0);
    let mut xs: Vec<f64> = tall_v.iter().map(|l| l.coord).collect();
    xs.sort_by(f64::total_cmp);
    let xs = dedup_coords(xs, 16.0);
    if ys.len() < ROWS + 1 || xs.len() < CELLS + 1 {
        return None;
    }
    let n_rows = ys.len() - 1;
    let n_cols = xs.len() - 1;
    if n_rows > 200 || n_cols > 50 {
        return None;
    }
    let mut populated = vec![false; n_rows * n_cols];
    let mut alpha_cell = vec![false; n_rows * n_cols];
    let mut numeric_cell = vec![false; n_rows * n_cols];
    let mut chars_in_grid = 0usize;
    let mut first_row_texts: Vec<Vec<&str>> = vec![Vec::new(); n_cols];
    let mut first_pop_row: Option<usize> = None;

    for cell in cells {
        let cx = 0.5 * (cell.bounds.left + cell.bounds.right);
        let cy = 0.5 * (cell.bounds.bottom + cell.bounds.top);
        let Some(c) = (0..n_cols).find(|&c| cx >= xs[c] - 1.5 && cx <= xs[c + 1] + 1.5) else {
            continue;
        };
        let Some(r) = (0..n_rows).find(|&r| cy <= ys[r] + 1.5 && cy >= ys[r + 1] - 1.5) else {
            continue;
        };
        chars_in_grid += cell.characters;
        let idx = r * n_cols + c;
        populated[idx] = true;
        if has_alpha_word(&cell.text) {
            alpha_cell[idx] = true;
        }
        if is_number(cell) && trimmed(&cell.text).len() >= 3 {
            numeric_cell[idx] = true;
        }
        if first_pop_row.is_none_or(|fr| r <= fr) {
            if first_pop_row.is_some_and(|fr| r < fr) {
                for v in &mut first_row_texts {
                    v.clear();
                }
            }
            first_pop_row = Some(r);
            first_row_texts[c].push(trimmed(&cell.text));
        }
    }
    if chars_in_grid * 4 < total_chars * 3 {
        return None;
    }
    let pop_rows: Vec<usize> = (0..n_rows)
        .filter(|&r| (0..n_cols).filter(|&c| populated[r * n_cols + c]).count() >= CELLS)
        .collect();
    let pop_cols: Vec<usize> = (0..n_cols)
        .filter(|&c| (0..n_rows).filter(|&r| populated[r * n_cols + c]).count() >= ROWS)
        .collect();
    if pop_rows.len() < ROWS || pop_cols.len() < CELLS {
        return None;
    }
    // Disconnected multi-panel diagrams leave empty whitespace strips between panels; a real ruled
    // table has at least 3 contiguous populated columns and 3 contiguous populated rows sharing
    // borders directly.
    let longest_run = |indices: &[usize]| -> usize {
        let (mut best, mut cur) = (0usize, 0usize);
        for (i, &v) in indices.iter().enumerate() {
            if i == 0 || v == indices[i - 1] + 1 {
                cur += 1;
            } else {
                cur = 1;
            }
            best = best.max(cur);
        }
        best
    };
    if longest_run(&pop_cols) < CELLS || longest_run(&pop_rows) < ROWS {
        return None;
    }
    let pop_ref = &populated;
    let filled_in_subgrid = pop_rows
        .iter()
        .flat_map(|&r| pop_cols.iter().map(move |&c| pop_ref[r * n_cols + c]))
        .filter(|&p| p)
        .count();
    if filled_in_subgrid * 5 < pop_rows.len() * pop_cols.len() * 3 {
        return None;
    }
    // Require multi-row alphabetic text in at least two columns, or a label column alongside at
    // least two multi-digit numeric columns, so calendar grids (1..31 under day headers) stay quiet.
    let alpha_cols = pop_cols
        .iter()
        .filter(|&&c| {
            pop_rows
                .iter()
                .filter(|&&r| alpha_cell[r * n_cols + c])
                .count()
                >= 2
        })
        .count();
    let numeric_cols = pop_cols
        .iter()
        .filter(|&&c| {
            pop_rows
                .iter()
                .filter(|&&r| numeric_cell[r * n_cols + c])
                .count()
                >= 2
        })
        .count();
    if alpha_cols < 2 && !(alpha_cols >= 1 && numeric_cols >= 2) {
        return None;
    }
    let bounds = Bounds::new(*xs.first()?, *ys.last()?, *xs.last()?, *ys.first()?);
    // Reject charts/diagrams where a small legend or data table occupies only part of the Figure.
    if bounds.height() < 0.55 * fig_bounds.height() || bounds.width() < 0.55 * fig_bounds.width() {
        return None;
    }
    let first_row: Vec<String> = first_row_texts
        .into_iter()
        .filter(|v| !v.is_empty())
        .map(|v| v.join(" "))
        .collect();
    let preview = first_row.join(" ");
    let context = format!(
        "{} rows and {} columns inside a Figure, the first row is {}",
        pop_rows.len(),
        pop_cols.len(),
        quoted(&preview)
    );
    Some(FigureTable {
        page: page_num,
        element: fig_idx,
        bounds,
        context,
    })
}

/// Detects a numeric data table (reusing `tables_of`) accompanied by horizontal rules inside a
/// pure-vector `Figure`.
fn detect_numeric_figure_table(
    fig_idx: usize,
    page_num: u32,
    fig_bounds: Bounds,
    cells: &[Block],
    total_chars: usize,
    h_lines: &[RuleLine],
    non_ortho: usize,
) -> Option<FigureTable> {
    if non_ortho > 0 || h_lines.len() < 2 {
        return None;
    }
    if cells.iter().filter(|cell| is_number(cell)).count() < NUMBERS * ROWS {
        return None;
    }
    let cell_refs: Vec<&Block> = cells
        .iter()
        .filter(|cell| cell.text.contains(char::is_alphanumeric))
        .collect();
    let found = tables_of(cell_refs);
    if found.is_empty() {
        return None;
    }
    let combined_bounds = union_all(found.iter().map(|t| t.bounds))?;
    // Reject charts whose embedded bottom data table occupies only a small fraction of the Figure.
    if combined_bounds.height() < 0.55 * fig_bounds.height()
        || combined_bounds.width() < 0.55 * fig_bounds.width()
    {
        return None;
    }
    let total_rows: usize = found.iter().map(|t| t.rows).sum();
    let max_numbers: usize = found.iter().map(|t| t.numbers).max().unwrap_or(0);
    let top_row = &found
        .iter()
        .max_by(|a, b| a.bounds.top.total_cmp(&b.bounds.top))?
        .first_row;
    let wide_rules = h_lines
        .iter()
        .filter(|l| {
            l.span() >= 0.5 * combined_bounds.width()
                && l.coord >= combined_bounds.bottom - 12.0
                && l.coord <= combined_bounds.top + 36.0
        })
        .count();
    if wide_rules < 2 {
        return None;
    }
    let in_table_chars: usize = cells
        .iter()
        .filter(|c| intersects(&combined_bounds, &c.bounds))
        .map(|c| c.characters)
        .sum();
    if in_table_chars * 4 < total_chars * 3 {
        return None;
    }
    // Reject calendar grids whose numeric entries are only plain day numbers (1..=31) without
    // multi-row alphabetic row labels.
    let top_y = cells
        .iter()
        .filter(|c| intersects(&combined_bounds, &c.bounds))
        .map(|c| c.bounds.top)
        .fold(f64::NEG_INFINITY, f64::max);
    let body_cells: Vec<&Block> = cells
        .iter()
        .filter(|c| intersects(&combined_bounds, &c.bounds) && c.bounds.top < top_y - 6.0)
        .collect();
    let has_non_day_number = body_cells.iter().any(|c| {
        if !is_number(c) {
            return false;
        }
        trimmed(&c.text)
            .parse::<u32>()
            .ok()
            .is_none_or(|v| !(1..=31).contains(&v))
    });
    let has_body_alpha = body_cells
        .iter()
        .filter(|c| has_alpha_word(&c.text))
        .count()
        >= 2;
    if !has_non_day_number && !has_body_alpha {
        return None;
    }
    let context = format!(
        "{total_rows} rows have {max_numbers} columns of numbers inside a Figure, the first row is {}",
        quoted(top_row)
    );
    Some(FigureTable {
        page: page_num,
        element: fig_idx,
        bounds: combined_bounds,
        context,
    })
}

/// Finds data tables wrapped inside `Figure` elements (zero raster images/shadings, pure
/// orthogonal grid/rules, upright single page, no overlapping form fields).
fn figure_tables(model: &StructureModel, pages: &[PageContent]) -> Vec<FigureTable> {
    if !model.elements.iter().any(|e| e.mapped == "Figure") {
        return Vec::new();
    }
    let mut found = Vec::new();
    let mut stack: Vec<usize> = Vec::new();
    let mut leaf_indices: Vec<usize> = Vec::new();
    let mut seen_leaves: FastSet<usize> = FastSet::default();

    for (fig_idx, elem) in model.elements.iter().enumerate() {
        if elem.mapped != "Figure" {
            continue;
        }
        // Skip Figures already inside a Table or nested inside another Figure.
        let nested = std::iter::successors(elem.parent, |&p| model.elements[p].parent)
            .any(|p| matches!(model.elements[p].mapped.as_str(), "Table" | "Figure"));
        if nested {
            continue;
        }
        stack.clear();
        stack.push(fig_idx);
        leaf_indices.clear();
        seen_leaves.clear();
        let mut fig_page: Option<u32> = None;
        let mut multi_page = false;
        while let Some(idx) = stack.pop() {
            let cur = &model.elements[idx];
            for content in &cur.content {
                let ContentRef::Mcid {
                    page: Some(pg),
                    stream,
                    mcid,
                    ..
                } = content
                else {
                    continue;
                };
                match fig_page {
                    None => fig_page = Some(*pg),
                    Some(first) if first != *pg => {
                        multi_page = true;
                        break;
                    }
                    _ => {}
                }
                if let Some(page) = page_by_number(pages, *pg) {
                    if let Some(seq) = page.sequence_leaves(*stream, *mcid) {
                        for &leaf_i in seq {
                            if seen_leaves.insert(leaf_i) {
                                leaf_indices.push(leaf_i);
                            }
                        }
                    }
                }
            }
            if multi_page {
                break;
            }
            for &child in cur.children.iter().rev() {
                stack.push(child);
            }
        }
        if multi_page || leaf_indices.is_empty() {
            continue;
        }
        let Some(page_num) = fig_page else {
            continue;
        };
        let Some(page) = page_by_number(pages, page_num) else {
            continue;
        };
        if page.rotation % 360 != 0 {
            continue;
        }
        let mut has_raster = false;
        let mut cells: Vec<Block> = Vec::new();
        let mut total_chars = 0usize;
        let mut h_segs: Vec<(f64, f64, f64)> = Vec::new();
        let mut v_segs: Vec<(f64, f64, f64)> = Vec::new();
        let mut non_ortho = 0usize;
        let mut fig_bounds: Option<Bounds> = None;

        for &leaf_i in &leaf_indices {
            let Some(leaf) = page.leaves.get(leaf_i) else {
                continue;
            };
            if !is_shown(leaf) {
                continue;
            }
            match leaf.kind {
                LeafKind::Image | LeafKind::Shading => {
                    if !leaf.artifact {
                        has_raster = true;
                        break;
                    }
                }
                LeafKind::Text => {
                    if leaf.artifact || leaf.invisible {
                        continue;
                    }
                    for s in 0..leaf.string_count() {
                        let Some(bounds) = leaf.bounds(s).map(Bounds::in_order) else {
                            continue;
                        };
                        let mut piece = String::new();
                        let mut chars = 0usize;
                        for part in text(leaf, s) {
                            let non_ws = part.chars().filter(|c| !c.is_whitespace()).count();
                            if non_ws > 0 || !piece.is_empty() {
                                piece.push_str(part);
                            }
                            chars += non_ws;
                        }
                        if chars == 0 {
                            continue;
                        }
                        fig_bounds = union(fig_bounds, bounds);
                        total_chars += chars;
                        let merged = cells.last_mut().and_then(|last| {
                            let same_line = bounds.bottom < last.last.top + bounds.height();
                            same_line
                                .then(|| neighbours(&last.last, &bounds))
                                .flatten()
                                .map(|space| (space, last))
                        });
                        if let Some((space, last)) = merged {
                            if space {
                                last.text.push(' ');
                            }
                            last.text.push_str(&piece);
                            last.bounds = union(Some(last.bounds), bounds).unwrap_or(bounds);
                            last.last = bounds;
                            last.characters += chars;
                        } else {
                            cells.push(Block::cell(fig_idx, page_num, bounds, piece, chars));
                        }
                    }
                }
                LeafKind::Path => {
                    if let Some(b) = leaf.union().map(Bounds::in_order) {
                        fig_bounds = union(fig_bounds, b);
                    }
                    extract_figure_rules(leaf, &mut h_segs, &mut v_segs, &mut non_ortho);
                }
                LeafKind::Form => {}
            }
        }
        if has_raster || cells.len() < ROWS * CELLS {
            continue;
        }
        let Some(bounds) = fig_bounds else {
            continue;
        };
        if page
            .fields
            .iter()
            .any(|field| intersects(&bounds, &field.in_order()))
        {
            continue;
        }
        let h_lines = merge_rules(h_segs, 2.5, 3.5);
        let v_lines = merge_rules(v_segs, 2.5, 3.5);
        if let Some(hit) = detect_numeric_figure_table(
            fig_idx,
            page_num,
            bounds,
            &cells,
            total_chars,
            &h_lines,
            non_ortho,
        )
        .or_else(|| {
            detect_ruled_grid(
                fig_idx,
                page_num,
                bounds,
                &cells,
                total_chars,
                FigureRules {
                    h_lines: &h_lines,
                    v_lines: &v_lines,
                    non_ortho,
                },
            )
        }) {
            found.push(hit);
        }
    }
    found
}

pub(crate) fn check_table_tagging(
    model: &StructureModel,
    pages: &[PageContent],
    texts: &Texts,
    collector: &mut IssueCollector,
) {
    for table in &texts.tables {
        let place = Occurrence::at(Some(table.page), Some(table.bounds)).in_element(table.element);
        let context = table.context.clone().unwrap_or_else(|| {
            format!(
                "{} rows have {} columns of numbers, the first row is {}",
                table.rows,
                table.numbers,
                quoted(&table.first_row)
            )
        });
        collector.add_issue(
            "table-tagging/paragraphs",
            "Table is not tagged as one",
            "warning",
            &["quality"],
            place.about(context),
        );
    }
    for table in figure_tables(model, pages) {
        let place = Occurrence::at(Some(table.page), Some(table.bounds)).in_element(table.element);
        collector.add_issue(
            "table-tagging/in-figure",
            "Table is tagged as a Figure",
            "warning",
            &["quality"],
            place.about(table.context),
        );
    }
}
