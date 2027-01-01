// Copyright 2026 Matias Miranda Noriega (NullPtrError)
// SPDX-License-Identifier: MPL-2.0

//! Standard PDF 1.7 structure-type containment rules (`nesting-<type>` rules, ISO 32000-1, 14.8.4),
//! judged by each element's logical parent (`/P`, looking through `NonStruct`), sibling kids,
//! and `/Placement` attribute.

use crate::collector::IssueCollector;
use crate::fasthash::{FastMap, FastSet};
use crate::structure_model::{Above, Kid, LogicalParentRef, Placement, StructureModel};

/// Maps each PDF 1.7 standard structure type to its `nesting-<type>` check identifier without
/// allocating. Returns `None` for non-standard types.
fn nesting_check(role: &str) -> Option<&'static str> {
    Some(match role {
        "Document" => "nesting-Document",
        "Part" => "nesting-Part",
        "Art" => "nesting-Art",
        "Sect" => "nesting-Sect",
        "Div" => "nesting-Div",
        "BlockQuote" => "nesting-BlockQuote",
        "Caption" => "nesting-Caption",
        "TOC" => "nesting-TOC",
        "TOCI" => "nesting-TOCI",
        "Index" => "nesting-Index",
        "NonStruct" => "nesting-NonStruct",
        "Private" => "nesting-Private",
        "P" => "nesting-P",
        "H" => "nesting-H",
        "H1" => "nesting-H1",
        "H2" => "nesting-H2",
        "H3" => "nesting-H3",
        "H4" => "nesting-H4",
        "H5" => "nesting-H5",
        "H6" => "nesting-H6",
        "L" => "nesting-L",
        "LI" => "nesting-LI",
        "Lbl" => "nesting-Lbl",
        "LBody" => "nesting-LBody",
        "Table" => "nesting-Table",
        "TR" => "nesting-TR",
        "TH" => "nesting-TH",
        "TD" => "nesting-TD",
        "THead" => "nesting-THead",
        "TBody" => "nesting-TBody",
        "TFoot" => "nesting-TFoot",
        "Span" => "nesting-Span",
        "Quote" => "nesting-Quote",
        "Note" => "nesting-Note",
        "Reference" => "nesting-Reference",
        "BibEntry" => "nesting-BibEntry",
        "Code" => "nesting-Code",
        "Link" => "nesting-Link",
        "Annot" => "nesting-Annot",
        "Ruby" => "nesting-Ruby",
        "RB" => "nesting-RB",
        "RT" => "nesting-RT",
        "RP" => "nesting-RP",
        "Warichu" => "nesting-Warichu",
        "WT" => "nesting-WT",
        "WP" => "nesting-WP",
        "Figure" => "nesting-Figure",
        "Formula" => "nesting-Formula",
        "Form" => "nesting-Form",
        _ => return None,
    })
}

const UA: &[&str] = &["pdfua"];
const UA_WCAG: &[&str] = &["pdfua", "wcag"];

/// Types that hold blocks, not text. A `Div` or a `Caption` may be a block of text itself.
#[inline]
fn is_grouping(role: &str) -> bool {
    matches!(
        role,
        "Document" | "Part" | "Art" | "Sect" | "BlockQuote" | "Index"
    )
}

/// Types that hold only their own parts (ISO 32000-1, Tables 333 and 336 to 338).
#[inline]
fn is_parts_only(role: &str) -> bool {
    matches!(
        role,
        "TOC" | "Table" | "TR" | "THead" | "TBody" | "TFoot" | "L" | "LI" | "Ruby" | "Warichu"
    )
}

#[inline]
fn is_paragraph(role: &str) -> bool {
    matches!(role, "H" | "H1" | "H2" | "H3" | "H4" | "H5" | "H6" | "P")
}

#[inline]
fn is_inline(role: &str) -> bool {
    matches!(
        role,
        "Span"
            | "Quote"
            | "Note"
            | "Reference"
            | "BibEntry"
            | "Code"
            | "Link"
            | "Annot"
            | "Ruby"
            | "Warichu"
            | "RB"
            | "RT"
            | "RP"
            | "WT"
            | "WP"
    )
}

/// Types for a piece of the text of a block.
#[inline]
fn is_text(role: &str) -> bool {
    matches!(
        role,
        "Span" | "Quote" | "Reference" | "BibEntry" | "Ruby" | "Warichu"
    )
}

/// Types that stand in a block or between blocks. An illustration, a form field or an annotation
/// may do either, a note may be in the text or among other notes, and links and code may be
/// blocks of their own (ISO 32000-1, 14.8.4.4 and 14.8.4.5; ISO/TS 32005, Table 5).
#[inline]
fn is_text_or_block(role: &str) -> bool {
    matches!(
        role,
        "Figure" | "Formula" | "Form" | "Annot" | "Note" | "Link" | "Code"
    )
}

fn as_root(role: &str) -> String {
    format!("{role} element is not inside any other structure element")
}

fn not_allowed(role: &str) -> String {
    format!("{role} element is not allowed inside its parent element")
}

fn unusual(role: &str) -> String {
    format!("{role} element is unusual inside its parent element")
}

/// What is known about the parents seen so far, so that each is looked at once.
#[derive(Default)]
pub struct TagUse {
    misplaced: FastMap<usize, FastSet<usize>>,
}

impl TagUse {
    /// Whether an element cannot stand where it does among the other parts of its parent.
    fn is_misplaced(&mut self, model: &StructureModel, parent: usize, index: usize) -> bool {
        if !matches!(
            model.elements[parent].mapped.as_str(),
            "Table" | "Ruby" | "Warichu"
        ) {
            return false;
        }
        let parts = self.misplaced.entry(parent);
        let parts = parts.or_insert_with(|| misplaced_parts(model, parent));
        parts.contains(&index)
    }
}

/// Runs the tag-use containment check for the structure element at `index`.
pub fn check_tag_use(
    model: &StructureModel,
    index: usize,
    collector: &mut IssueCollector,
    tag_use: &mut TagUse,
) {
    let role = model.elements[index].mapped.as_str();
    let Some(check) = nesting_check(role) else {
        return;
    };
    let parent = model.logical_parent_ref(index);
    let (parent_role, parent_index) = match parent {
        LogicalParentRef::Element(role, idx) => {
            (role.filter(|r| nesting_check(r).is_some()), Some(idx))
        }
        _ => (None, None),
    };
    // A title of PDF 2.0 stands for a paragraph, but can hold several (ISO/TS 32005, Table 5).
    let is_title = parent_index.is_some_and(|p| model.elements[p].pdf2_type() == Some("Title"));
    let parent_role = parent_role.map(|role| if is_title { "Div" } else { role });
    let root = matches!(parent, LogicalParentRef::Root);
    let orphan = matches!(parent, LogicalParentRef::Missing | LogicalParentRef::Root);
    let place = || parent_index.map(|p| model.in_element(p));
    let report = |collector: &mut IssueCollector, status, id: &str, message: &str, place| {
        let id = format!("{check}/{id}");
        // A list, a table, or a table of contents with wrong parts does not say how its content
        // belongs together. An unusual place alone breaks no criterion of WCAG.
        let standards = if status == "failed" { UA_WCAG } else { UA };
        match place {
            Some(place) => collector
                .add_element_issue_with(model, index, &id, message, status, standards, place),
            None => collector.add_element_issue(model, index, &id, message, status, standards),
        }
    };
    let warn = |collector: &mut IssueCollector, id: &str, message: &str| {
        report(collector, "warning", id, message, place())
    };
    let fail = |collector: &mut IssueCollector, id: &str, message: &str| {
        report(collector, "failed", id, message, place())
    };
    let is_block = |index: usize| model.placement(index) == Some(Placement::Block);
    let parent_block = || parent_index.is_some_and(is_block);

    let text_role = is_text(role);
    if text_role || is_text_or_block(role) {
        if orphan {
            return warn(collector, "at-root", &as_root(role));
        }
        if parent_role.is_some_and(is_parts_only) {
            fail(collector, "not-allowed", &not_allowed(role))
        } else if text_role && parent_role.is_some_and(is_grouping) && !is_block(index) {
            warn(collector, "block-context", &unusual(role))
        } else if text_role
            && parent_role.is_some_and(|p| is_paragraph(p) || is_inline(p))
            && is_block(index)
        {
            warn(collector, "inline-context", &unusual(role))
        } else {
            collector.record_pass_of(check, UA_WCAG)
        }
        return;
    }

    match role {
        "Art" | "BlockQuote" | "Div" | "Part" | "Sect" => {
            if root {
                // One of these may be the top of a fragment of a document (14.8.4.2).
                if role != "BlockQuote" && model.roots.len() == 1 {
                    return collector.record_pass_of(check, UA_WCAG);
                }
                return warn(collector, "at-root", &as_root(role));
            }
            let Some(p) = parent_role else { return };
            if is_parts_only(p) {
                fail(collector, "not-allowed", &not_allowed(role))
            } else if is_paragraph(p) {
                warn(collector, "block-context", &unusual(role))
            } else if p != "Note" && is_inline(p) {
                if !parent_block() {
                    warn(collector, "inline-context", &unusual(role))
                }
            } else {
                collector.record_pass_of(check, UA_WCAG)
            }
        }
        "H" | "H1" | "H2" | "H3" | "H4" | "H5" | "H6" | "Index" | "L" | "Table" => {
            if orphan {
                return warn(collector, "at-root", &as_root(role));
            }
            // A list or a table may be a part of a paragraph or a note.
            let p = parent_role;
            let fits = match role {
                "L" => matches!(p, Some("L" | "P" | "Note")),
                "Table" => matches!(p, Some("P" | "Note")),
                _ => false,
            };
            if fits {
                collector.record_pass_of(check, UA_WCAG)
            } else if p.is_some_and(is_parts_only) {
                fail(collector, "not-allowed", &not_allowed(role))
            } else if p.is_some_and(is_paragraph) {
                warn(collector, "block-context", &unusual(role))
            } else if p.is_some_and(is_inline) {
                if !parent_block() {
                    warn(collector, "inline-context", &unusual(role))
                }
            } else {
                collector.record_pass_of(check, UA_WCAG)
            }
        }
        "LI" | "LBody" | "TR" | "TH" | "TD" | "THead" | "TBody" | "TFoot" | "TOCI" | "RB"
        | "RT" | "RP" | "WT" | "WP" => {
            let belongs = parent_role.is_some_and(|p| match role {
                "LI" => p == "L",
                "LBody" => p == "LI",
                "TH" | "TD" => p == "TR",
                "TR" => matches!(p, "Table" | "THead" | "TBody" | "TFoot"),
                "THead" | "TBody" | "TFoot" => p == "Table",
                "TOCI" => p == "TOC",
                "RB" | "RT" | "RP" => p == "Ruby",
                _ => p == "Warichu",
            });
            let misplaced =
                belongs && parent_index.is_some_and(|p| tag_use.is_misplaced(model, p, index));
            if misplaced {
                let order = "but its parts cannot be in this order";
                let place = place().map(|place| format!("{place}, {order}"));
                report(
                    collector,
                    "failed",
                    "not-allowed",
                    &not_allowed(role),
                    place,
                )
            } else if belongs {
                collector.record_pass_of(check, UA_WCAG)
            } else {
                fail(collector, "not-allowed", &not_allowed(role))
            }
        }
        "Caption" => {
            if orphan {
                return warn(collector, "at-root", &as_root(role));
            }
            let Some(p) = parent_role else { return };
            if is_parts_only(p) {
                let first = parent_index.and_then(|q| edge_element(model, q, true));
                let last = parent_index.and_then(|q| edge_element(model, q, false));
                let caption =
                    |e: Option<usize>| e.is_some_and(|e| model.elements[e].mapped == "Caption");
                let allowed = match p {
                    "Table" => {
                        (caption(first) ^ caption(last))
                            && (first == Some(index) || last == Some(index))
                    }
                    "L" | "TOC" => first == Some(index),
                    _ => false,
                };
                if allowed {
                    collector.record_pass_of(check, UA_WCAG)
                } else {
                    fail(collector, "not-allowed", &not_allowed(role))
                }
            } else if is_paragraph(p) {
                warn(collector, "unusual", &unusual(role))
            } else if is_inline(p) {
                if !parent_block() {
                    warn(collector, "unusual", &unusual(role))
                }
            } else {
                collector.record_pass_of(check, UA_WCAG)
            }
        }
        "Document" => {
            if matches!(model.above(model.node_of(index)), Above::Root) {
                collector.record_pass_of(check, UA_WCAG)
            } else {
                warn(
                    collector,
                    "not-root",
                    "Document element is nested inside another structure element",
                )
            }
        }
        "Lbl" => {
            if orphan {
                return warn(collector, "at-root", &as_root(role));
            }
            if parent_role.is_some_and(|p| p != "LI" && is_parts_only(p)) {
                fail(collector, "not-allowed", &not_allowed(role))
            } else {
                collector.record_pass_of(check, UA_WCAG)
            }
        }
        "P" => {
            if orphan {
                return warn(collector, "at-root", &as_root(role));
            }
            let p = parent_role;
            if p.is_some_and(is_parts_only) {
                fail(collector, "not-allowed", &not_allowed(role))
            } else if p.is_some_and(is_paragraph) {
                warn(collector, "unusual", &unusual(role))
            } else if p.is_some_and(|p| is_inline(p) && p != "Note") {
                if !parent_block() {
                    warn(collector, "unusual", &unusual(role))
                }
            } else {
                collector.record_pass_of(check, UA_WCAG)
            }
        }
        "Private" => {
            if orphan {
                return collector.record_pass_of(check, UA_WCAG);
            }
            match parent_role {
                Some(p) if is_parts_only(p) => fail(collector, "not-allowed", &not_allowed(role)),
                Some(_) => collector.record_pass_of(check, UA_WCAG),
                None => {}
            }
        }
        "TOC" => {
            if orphan {
                return warn(collector, "at-root", &as_root(role));
            }
            let Some(p) = parent_role else { return };
            if is_parts_only(p) {
                if p == "TOC" {
                    collector.record_pass_of(check, UA_WCAG)
                } else {
                    fail(collector, "not-allowed", &not_allowed(role))
                }
            } else if is_paragraph(p) {
                warn(collector, "unusual", &unusual(role))
            } else if is_inline(p) {
                if !parent_block() {
                    warn(collector, "unusual", &unusual(role))
                }
            } else {
                collector.record_pass_of(check, UA_WCAG)
            }
        }
        _ => {}
    }
}

/// The kids of an element and their types, with those of a `NonStruct` element in its place.
/// Content has no type.
fn parts<'m>(model: &'m StructureModel, parent: usize) -> Vec<(Option<usize>, &'m str)> {
    let mut parts = Vec::new();
    let mut open = vec![model.elements[parent].kids.iter()];
    while let Some(kids) = open.last_mut() {
        match kids.next() {
            None => drop(open.pop()),
            Some(Kid::Content(_)) => parts.push((None, "")),
            Some(Kid::Element(e)) => match model.elements[*e].mapped.as_str() {
                "NonStruct" => open.push(model.elements[*e].kids.iter()),
                role => parts.push((Some(*e), role)),
            },
        }
    }
    parts
}

/// The elements in `parent`, with those in a `NonStruct` element in its place.
pub(crate) fn kids_of(model: &StructureModel, parent: usize) -> Vec<usize> {
    let direct = &model.elements[parent].kids;
    let has_nonstruct = direct
        .iter()
        .any(|k| matches!(*k, Kid::Element(e) if model.elements[e].mapped == "NonStruct"));
    if !has_nonstruct {
        return direct
            .iter()
            .filter_map(|k| match *k {
                Kid::Element(e) => Some(e),
                Kid::Content(_) => None,
            })
            .collect();
    }
    let mut out = Vec::with_capacity(direct.len());
    let mut open = vec![direct.iter()];
    while let Some(kids) = open.last_mut() {
        match kids.next() {
            None => drop(open.pop()),
            Some(Kid::Content(_)) => {}
            Some(Kid::Element(e)) => {
                if model.elements[*e].mapped == "NonStruct" {
                    open.push(model.elements[*e].kids.iter());
                } else {
                    out.push(*e);
                }
            }
        }
    }
    out
}

/// The parts of a table, a ruby or a warichu that cannot stand where they do among the others
/// (ISO 32000-1, Tables 337 and 338). What does not belong there at all is reported by itself.
fn misplaced_parts(model: &StructureModel, parent: usize) -> FastSet<usize> {
    let mut parts = match model.elements[parent].mapped.as_str() {
        "Table" | "Ruby" | "Warichu" => parts(model, parent),
        _ => return FastSet::default(),
    };
    let table = model.elements[parent].mapped == "Table";
    if table {
        parts.retain(|(_, role)| matches!(*role, "TR" | "THead" | "TBody" | "TFoot"));
    }
    let roles: Vec<&str> = parts.iter().map(|(_, role)| *role).collect();
    let count = |wanted: &str| roles.iter().filter(|role| **role == wanted).count();
    let (rows, heads, feet) = (count("TR"), count("THead"), count("TFoot"));
    let fits = |at: usize| match roles[at] {
        _ if !table => matches!(
            roles[..],
            ["RB", "RT"] | ["RB", "RP", "RT", "RP"] | ["WP", "WT", "WP"]
        ),
        "TR" => rows == roles.len(),
        "THead" => at == 0 && heads == 1,
        "TFoot" => at + 1 == roles.len() && feet == 1,
        _ => at == 0 || matches!(roles[at - 1], "THead" | "TBody"),
    };
    let misplaced = (0..parts.len()).filter(|&at| !fits(at));
    misplaced.filter_map(|at| parts[at].0).collect()
}

/// First (or last) structure element kid, descending through `NonStruct` wrappers.
fn edge_element(model: &StructureModel, index: usize, first: bool) -> Option<usize> {
    let kids = &model.elements[index].kids;
    let ordered: Box<dyn Iterator<Item = &Kid>> = if first {
        Box::new(kids.iter())
    } else {
        Box::new(kids.iter().rev())
    };
    for kid in ordered {
        let Kid::Element(e) = *kid else { return None };
        if model.elements[e].mapped == "NonStruct" {
            if let Some(found) = edge_element(model, e, first) {
                return Some(found);
            }
            continue;
        }
        return Some(e);
    }
    None
}
