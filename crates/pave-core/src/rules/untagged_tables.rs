// Copyright 2026 Matias Miranda Noriega (NullPtrError)
// SPDX-License-Identifier: MPL-2.0

//! `table-tagging` (Quality): numbers that are below and beside each other are a table. Without its
//! tags, a screen reader reads one number after the other, and nobody knows what they belong to.

use std::collections::BTreeMap;

use crate::collector::IssueCollector;
use crate::content_model::union;
use crate::models::{quoted, Bounds, Occurrence};
use crate::rules::lists::trimmed;
use crate::rules::texts::{Block, Line, Texts, PLAIN};
use crate::structure_model::StructureModel;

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
    cells.sort_by(|a, b| middle(b).total_cmp(&middle(a)));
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
        row.cells.sort_by(|a, b| left(a).total_cmp(&left(b)));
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
pub(super) fn tables(model: &StructureModel, lines: &[Line]) -> Vec<Table> {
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
    for cells in pages.into_values() {
        // Most pages have only a few numbers.
        if cells.iter().filter(|cell| is_number(cell)).count() < NUMBERS * ROWS {
            continue;
        }
        let (brackets, cells): (Vec<_>, Vec<_>) = cells.into_iter().partition(is_bracket);
        // A matrix is a formula.
        let is_matrix = |table: &Table| {
            let is_in_front = |bracket: &&Block| {
                let gap = table.bounds.left - bracket.bounds.right;
                (-1.0..bracket.bounds.height()).contains(&gap)
                    && (table.bounds.bottom..table.bounds.top).contains(&middle(bracket))
            };
            brackets.iter().any(is_in_front)
        };
        let cells = cells
            .into_iter()
            .filter(has_text)
            .filter(is_plain)
            .collect();
        let tables = tables_of(cells).into_iter();
        found.extend(tables.filter(|table| !is_matrix(table)));
    }
    found
}

pub(crate) fn check_table_tagging(texts: &Texts, collector: &mut IssueCollector) {
    for table in &texts.tables {
        let place = Occurrence::at(Some(table.page), Some(table.bounds)).in_element(table.element);
        let context = format!(
            "{} rows have {} columns of numbers, the first row is {}",
            table.rows,
            table.numbers,
            quoted(&table.first_row)
        );
        collector.add_issue(
            "table-tagging/paragraphs",
            "Table is not tagged as one",
            "warning",
            &["quality"],
            place.about(context),
        );
    }
}
