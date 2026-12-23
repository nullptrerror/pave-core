// Copyright 2026 Matias Miranda Noriega (NullPtrError)
// SPDX-License-Identifier: MPL-2.0

//! Structure-element checks: tag use, Figures (`/BBox` and `/Alt`), `TOCI` links,
//! tables (regularity, header associations, completeness), and structural ParentTree
//! consistency (`ISO 32000-1`, 14.7.4.4).

use crate::collector::IssueCollector;
use crate::content_model::PageContent;
use crate::models::Occurrence;
use crate::pdf_utils::{
    get_array, get_dict_entry, get_name_string, get_rect, get_str, string_key, StringKey,
};
use crate::structure_model::{ContentRef, Kid, StructureModel};
use lopdf::Object;
use std::collections::{BTreeMap, HashMap, HashSet};
use std::ops::Range;

const UA_WCAG: &[&str] = &["pdfua", "wcag"];
/// How much of a wrong identifier to quote.
const LONGEST_ID: usize = 40;

pub fn check_tags(model: &StructureModel, collector: &mut IssueCollector) {
    let mut tag_use = crate::rules::tag_use::TagUse::default();
    for index in 0..model.elements.len() {
        if !model.is_reached(index) {
            continue;
        }
        let element = &model.elements[index];
        crate::rules::tag_use::check_tag_use(model, index, collector, &mut tag_use);
        match element.mapped.as_str() {
            "Figure" => check_figure(model, index, collector),
            "TOCI" => check_toci_links(model, index, collector),
            "Table" => check_table(model, index, collector),
            _ => {}
        }
        if element.mapped != "Figure" {
            if let Some(alt) = model
                .text_entry(index, b"Alt")
                .filter(|a| !a.trim().is_empty())
            {
                if looks_generated(alt.trim()) {
                    collector.add_element_issue(
                        model,
                        index,
                        "alt-quality/looks-generated",
                        "Alternative text looks like a file name or path",
                        "warning",
                        &["quality"],
                    );
                } else {
                    collector.record_pass(&["quality"]);
                }
            }
        }
    }
}

fn check_figure(model: &StructureModel, index: usize, collector: &mut IssueCollector) {
    let bbox = model.attribute(index, b"BBox");
    let has_bbox = if model.hooks.rule_policy().require_four_number_bbox {
        bbox.and_then(get_rect).is_some()
    } else {
        bbox.is_some_and(|b| matches!(b, lopdf::Object::Array(_)))
    };
    let actual_text = model
        .dict(index)
        .and_then(|d| get_dict_entry(model.doc, d, b"ActualText"))
        .is_some_and(|o| matches!(o, lopdf::Object::String(..)));
    const BBOX: &str = "figure-bbox";
    if actual_text || collector.is_terminated(BBOX) || !collector.reaches(BBOX, index) {
    } else {
        model.at(index, BBOX);
        match model.single_page(index) {
            Err(message) => collector.terminate_at_element(model, BBOX, message, UA_WCAG, index),
            Ok(true) if !has_bbox => collector.add_element_issue(
                model,
                index,
                "figure-bbox/missing",
                "Figure on a single page has no bounding box (/BBox)",
                "failed",
                UA_WCAG,
            ),
            Ok(_) => collector.record_pass(UA_WCAG),
        }
    }
    let alt = model.text_entry(index, b"Alt");
    match alt.as_deref().map(str::trim) {
        Some(text) if !text.is_empty() => {
            collector.record_pass(UA_WCAG);
            if looks_generated(text) {
                collector.add_element_issue(
                    model,
                    index,
                    "alt-quality/looks-generated",
                    "Alternative text looks like a file name or path",
                    "warning",
                    &["quality"],
                );
            } else {
                collector.record_pass(&["quality"]);
            }
        }
        _ if actual_text => collector.record_pass(UA_WCAG),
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

/// Checks `toc-link`: every `TOCI` should contain exactly one `Link` descendant
/// (outside nested `TOC` subtrees).
fn check_toci_links(model: &StructureModel, index: usize, collector: &mut IssueCollector) {
    const CHECK: &str = "toc-link";
    if !collector.reaches(CHECK, index) {
        return;
    }
    fn count(model: &StructureModel, index: usize, build: bool) -> Result<usize, &'static str> {
        if build {
            model.materialize(index)?;
        }
        let mut links = 0;
        for &child in &model.elements[index].children {
            let role = model.elements[child].mapped.as_str();
            if !crate::rules::document::STANDARD_TYPES.contains(&role) || role == "TOC" {
                continue;
            }
            links += usize::from(role == "Link") + count(model, child, build)?;
        }
        Ok(links)
    }
    let build = !collector.is_terminated(CHECK);
    if build {
        model.at(index, CHECK);
    }
    let links = match count(model, index, build) {
        Ok(links) => links,
        Err(message) => {
            return collector.terminate_at_element(model, CHECK, message, &["quality"], index)
        }
    };
    match links {
        0 => collector.add_element_issue(
            model,
            index,
            "toc-link/missing",
            "Table of contents entry has no link",
            "warning",
            &["quality"],
        ),
        1 => collector.record_pass(&["quality"]),
        _ => collector.add_element_issue(
            model,
            index,
            "toc-link/multiple",
            "Table of contents entry has more than one link",
            "warning",
            &["quality"],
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
    let mut counts: HashMap<i128, usize> = HashMap::new();
    for &width in widths {
        *counts.entry(width).or_default() += 1;
    }
    counts.remove(&0);
    let most = counts.values().max().copied();
    let mut usual = widths.iter().filter(|w| counts.get(w).copied() == most);
    usual.next().copied().unwrap_or(0)
}

/// The header cells whose place shows what they apply to: those that start a row, and those with
/// no data cell in their rows or in their columns. `span` reads a `RowSpan` or `ColSpan`.
fn headers_by_place(
    model: &StructureModel,
    rows: &[usize],
    span: impl Fn(usize, &[u8]) -> i64,
) -> HashSet<usize> {
    /// Spans are numbers from the file. HTML has the same limit.
    const MOST_COLUMNS: usize = 1000;
    let mut headers: Vec<(usize, Range<usize>, Range<usize>)> = Vec::new();
    // For each column, the first row that no earlier cell reaches.
    let mut free_from = [0; MOST_COLUMNS];
    let mut data_columns = [false; MOST_COLUMNS];
    let mut data_rows = Vec::with_capacity(rows.len());
    let mut data_until = 0;
    for (row, &element) in rows.iter().enumerate() {
        let mut column = 0;
        for cell in model.kid_elements(element) {
            let is_data = match model.elements[cell].mapped.as_str() {
                "TH" => false,
                "TD" => true,
                _ => continue,
            };
            let most = MOST_COLUMNS as i64;
            let width = i64::from(model.elements[cell].listings);
            let width = width.saturating_mul(span(cell, b"ColSpan")).clamp(1, most);
            let height = span(cell, b"RowSpan").clamp(1, (rows.len() - row) as i64);
            while free_from.get(column).is_some_and(|&from| from > row) {
                column += 1;
            }
            let columns = column..column + width as usize;
            let covered = row..row + height as usize;
            let Some(free_from) = free_from.get_mut(columns.clone()) else {
                return HashSet::new();
            };
            free_from.fill(covered.end);
            column = columns.end;
            if is_data {
                data_columns[columns].fill(true);
                data_until = data_until.max(covered.end);
            } else {
                headers.push((cell, covered, columns));
            }
        }
        data_rows.push(row < data_until);
    }
    // How many of the first rows or columns hold data cells
    let count = |data: &[bool]| {
        let mut counts = vec![0];
        counts.extend(data.iter().scan(0, |n, &is_data| {
            *n += usize::from(is_data);
            Some(*n)
        }));
        counts
    };
    let (data_rows, data_columns) = (count(&data_rows), count(&data_columns));
    let is_clear = |(_, rows, columns): &(usize, Range<usize>, Range<usize>)| {
        columns.start == 0
            || data_rows[rows.start] == data_rows[rows.end]
            || data_columns[columns.start] == data_columns[columns.end]
    };
    let clear = headers.into_iter().filter(is_clear);
    clear.map(|(cell, ..)| cell).collect()
}

/// Table checks: `table-shape`, `header-cells`, and `table-cells`.
fn check_table(model: &StructureModel, table: usize, collector: &mut IssueCollector) {
    let role = |i: usize| model.elements[i].mapped.as_str();
    let mut rows = Vec::new();
    for child in model.kid_elements(table) {
        match role(child) {
            "TR" => rows.push(child),
            "THead" | "TBody" | "TFoot" => {
                let group_rows: Vec<usize> = model
                    .kid_elements(child)
                    .filter(|&r| role(r) == "TR")
                    .collect();
                rows.extend(group_rows);
            }
            _ => {}
        }
    }

    const REGULAR: &str = "table-shape";
    let mut live = !collector.is_terminated(REGULAR) && collector.reaches(REGULAR, table);
    if live {
        model.at(table, REGULAR);
        let groups = std::iter::once(table).chain(
            model
                .kid_elements(table)
                .filter(|&c| matches!(role(c), "THead" | "TBody" | "TFoot")),
        );
        if let Some(message) = groups
            .collect::<Vec<_>>()
            .into_iter()
            .find_map(|i| model.materialize(i).err())
        {
            collector.terminate_at_element(model, REGULAR, message, UA_WCAG, table);
            live = false;
        }
    }
    let span = |cell: usize, key: &[u8]| {
        model
            .owned_attribute(cell, "Table", key)
            .and_then(|v| v.as_i64().ok())
            .unwrap_or(1)
    };
    let mut shape = TableShape::default();
    for (i, &r) in rows.iter().enumerate() {
        for c in model
            .kid_elements(r)
            .filter(|&c| matches!(role(c), "TD" | "TH"))
        {
            // Some producers list a merged cell once for each column it covers.
            let columns = i64::from(model.elements[c].listings);
            let columns = columns.saturating_mul(span(c, b"ColSpan"));
            shape.add_cell(i, span(c, b"RowSpan"), columns);
        }
    }
    let (widths, usual, even_below) = shape.widths(rows.len());
    let mut irregular = false;
    for (i, &row) in rows.iter().enumerate() {
        if live {
            model.at(table, REGULAR);
            if let Err(message) = model.materialize(row) {
                collector.terminate_at_element(model, REGULAR, message, UA_WCAG, table);
                live = false;
            }
        }
        let width = widths[i];
        if width == usual {
            continue;
        }
        irregular = true;
        let plural = if width == 1 { "" } else { "s" };
        let context = format!("Spans {width} column{plural} instead of {usual}");
        if !collector.try_issue_visiting(
            model,
            table,
            row,
            "table-shape/irregular-row",
            "Table row spans a different number of columns than the rest of the table",
            "warning",
            UA_WCAG,
            Some(context),
        ) {
            break;
        }
    }
    if !rows.is_empty() && !irregular {
        if even_below {
            collector.record_pass(UA_WCAG);
        } else {
            collector.add_element_issue(
                model,
                table,
                "table-shape/irregular-row",
                "Table row spans a different number of columns than the rest of the table",
                "warning",
                UA_WCAG,
            );
        }
    }

    const ASSOCIATED: &str = "header-cells";
    let mut cells_in_rows: Vec<usize> = Vec::new();
    let mut stack: Vec<usize> = model
        .kid_elements(table)
        .collect::<Vec<_>>()
        .into_iter()
        .rev()
        .collect();
    while let Some(e) = stack.pop() {
        if role(e) == "Table" {
            continue;
        }
        if matches!(role(e), "TD" | "TH") {
            cells_in_rows.push(e);
        }
        stack.extend(model.kid_elements(e).collect::<Vec<_>>().into_iter().rev());
    }
    let id_of = |cell: usize| {
        model
            .dict(cell)
            .and_then(|d| get_dict_entry(model.doc, d, b"ID"))
            .and_then(string_key)
    };
    let header_ids: HashSet<StringKey> = cells_in_rows
        .iter()
        .filter(|&&c| role(c) == "TH")
        .filter_map(|&c| id_of(c))
        .collect();
    // Cells can share one `/Headers` array, so each array is read once, for all of its cells.
    let mut lists: Vec<(&Vec<Object>, Vec<usize>)> = Vec::new();
    let mut list_of: HashMap<*const Object, usize> = HashMap::new();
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
    let mut referenced: HashMap<StringKey, [Option<usize>; 2]> = HashMap::new();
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
    if model.hooks.rule_policy().report_extra_defects {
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
    }
    let strict_scope = model.hooks.rule_policy().strict_th_scope_abort;
    let mut by_place: Option<HashSet<usize>> = None;
    for &cell in cells_in_rows.iter().filter(|&&c| role(c) == "TH") {
        if collector.is_terminated(ASSOCIATED) {
            break;
        }
        let named = headers_by_id
            || id_of(cell).is_some_and(|id| {
                referenced
                    .get(&id)
                    .is_some_and(|by| by.iter().flatten().any(|&c| c != cell))
            });
        let scope = model
            .owned_attribute(cell, "Table", b"Scope")
            .map(get_name_string);
        let scoped = match scope {
            _ if named => true,
            None => false,
            Some(Some(name)) if matches!(name.as_str(), "Row" | "Column" | "Both") => true,
            Some(_) if strict_scope => {
                collector.terminate_uncaught(
                    model,
                    ASSOCIATED,
                    "Unrecognised /Scope value",
                    UA_WCAG,
                    cell,
                );
                break;
            }
            Some(_) => false,
        };
        if scoped {
            collector.record_pass(UA_WCAG);
            continue;
        }
        // Only PDF/UA asks for a `/Scope` where the place of the cell is clear.
        let is_clear = !strict_scope && {
            let by_place = by_place.get_or_insert_with(|| headers_by_place(model, &rows, span));
            by_place.contains(&cell)
        };
        let (id, caption, standards) = if is_clear {
            collector.record_pass(&["wcag"]);
            (
                "header-cells/no-scope",
                "Header cell does not say which cells it applies to (/Scope)",
                &["pdfua"] as &[&str],
            )
        } else {
            (
                "header-cells/unassociated",
                "Header cell does not apply to any data cell",
                UA_WCAG,
            )
        };
        let place = model.location(cell);
        if !collector.add_located(model, cell, id, caption, "failed", standards, place) {
            break;
        }
    }

    if !collector.visit_subtree(model, table, "table-cells", &["quality"]) {
        return;
    }
    let mut cells: Vec<&str> = Vec::new();
    let mut stack: Vec<usize> = model.elements[table].children.clone();
    while let Some(e) = stack.pop() {
        let r = role(e);
        if r == "Table" || !crate::rules::document::STANDARD_TYPES.contains(&r) {
            continue;
        }
        if matches!(r, "TH" | "TD") {
            cells.push(r);
        }
        stack.extend(model.elements[e].children.iter().copied());
    }
    if cells.contains(&"TH") && cells.contains(&"TD") {
        collector.record_pass(&["quality"]);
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

/// Validates structural ParentTree entries for every structure element's MCID and OBJR kids.
pub fn check_parent_tree(
    ctx: &crate::context::ValidationContext,
    model: &StructureModel,
    _pages: &[PageContent],
    collector: &mut IssueCollector,
) {
    const CHECK: &str = "parent-tree";
    let doc = model.doc;
    let has_tree = ctx
        .struct_tree_root
        .and_then(|r| get_dict_entry(doc, r, b"ParentTree"))
        .is_some_and(|v| !matches!(v, Object::Null));
    let mut reported_no_tree = false;
    let mut pages_without: HashSet<(Option<u32>, Option<lopdf::ObjectId>)> = HashSet::new();
    let mut keys_without = HashSet::new();
    if let Some(defect) = &ctx.parent_tree_defect {
        collector.add_issue(
            &format!("{CHECK}/malformed"),
            &format!(
                "The structural parent tree is no valid number tree: {defect} (ISO 32000-1, 7.9.7)"
            ),
            "failed",
            UA_WCAG,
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
            UA_WCAG,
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
    for (index, element) in model.elements.iter().enumerate() {
        if !model.is_reached(index) {
            continue;
        }
        if !collector.reaches(CHECK, index) {
            break;
        }
        model.at(index, CHECK);
        if let Err(message) = model.materialize(index) {
            return collector.terminate_at_element(model, CHECK, message, UA_WCAG, index);
        }
        for kid in model.built_kids(index) {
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
                    if page.is_none()
                        && stream.is_none()
                        && !holder.is_some_and(|d| {
                            get_dict_entry(doc, d, b"Parent")
                                .and_then(|p| crate::pdf_utils::get_dict(doc, p))
                                .is_some_and(|parent| parent.has(b"Kids"))
                        })
                    {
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
                            UA_WCAG,
                            crate::models::Occurrence::document(),
                        );
                    }
                    let Some(key) = holder
                        .and_then(|d| d.get_opt(b"StructParents"))
                        .and_then(|v| v.as_i64().ok())
                    else {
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
                    };
                    if !has_tree {
                        continue;
                    }
                    let entry = match ctx.parent_tree_get(key) {
                        Ok(entry) => entry,
                        Err(message) => {
                            collector.terminate(
                                CHECK,
                                &message,
                                UA_WCAG,
                                model.location(index),
                                index,
                            );
                            return;
                        }
                    };
                    let entry = match entry {
                        Some(Object::Reference(id)) => doc.get_object(*id).ok(),
                        other => other,
                    };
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
                                    Item::This => collector.record_pass(UA_WCAG),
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
                            UA_WCAG,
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
                    let entry = match ctx.parent_tree_get(key) {
                        Ok(entry) => entry,
                        Err(message) => {
                            collector.terminate(
                                CHECK,
                                &message,
                                UA_WCAG,
                                model.location(index),
                                index,
                            );
                            return;
                        }
                    };
                    match item(entry, element.id) {
                        Item::This => collector.record_pass(UA_WCAG),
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
