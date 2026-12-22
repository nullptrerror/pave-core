// Copyright 2026 Matias Miranda Noriega (NullPtrError)
// SPDX-License-Identifier: MPL-2.0

//! Standard PDF 1.7 structure-type containment rules (`nesting-<type>` rules, ISO 32000-1, 14.8.4),
//! judged by each element's logical parent (`/P`, looking through `NonStruct`), sibling kids,
//! and `/Placement` attribute.

use crate::collector::IssueCollector;
use crate::rules::document::STANDARD_TYPES;
use crate::structure_model::{Above, Kid, LogicalParent, Placement, StructureModel};
use std::collections::{HashMap, HashSet};

const UA_WCAG: &[&str] = &["pdfua", "wcag"];

const GROUPING: &[&str] = &[
    "Document",
    "Part",
    "Art",
    "Sect",
    "Div",
    "BlockQuote",
    "Caption",
    "Index",
    "NonStruct",
    "Private",
];
/// Types that hold only their own parts (ISO 32000-1, Tables 333 and 336 to 338).
const PARTS_ONLY: &[&str] = &[
    "TOC", "Table", "TR", "THead", "TBody", "TFoot", "L", "LI", "Ruby", "Warichu",
];
const PARAGRAPH: &[&str] = &["H", "H1", "H2", "H3", "H4", "H5", "H6", "P"];
const INLINE: &[&str] = &[
    "Span",
    "Quote",
    "Note",
    "Reference",
    "BibEntry",
    "Code",
    "Link",
    "Annot",
    "Ruby",
    "Warichu",
    "RB",
    "RT",
    "RP",
    "WT",
    "WP",
];
const INLINE_LEVEL: &[&str] = &[
    "Reference",
    "Link",
    "Note",
    "Warichu",
    "BibEntry",
    "Form",
    "Ruby",
    "Formula",
    "Figure",
    "Span",
    "Code",
    "Annot",
    "Quote",
];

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
    misplaced: HashMap<usize, HashSet<usize>>,
}

impl TagUse {
    /// Whether an element cannot stand where it does among the other parts of its parent.
    fn is_misplaced(&mut self, model: &StructureModel, parent: usize, index: usize) -> bool {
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
    let role = model.elements[index].mapped.clone();
    let role = role.as_str();
    let check = format!("nesting-{role}");
    if !STANDARD_TYPES.contains(&role) || !collector.reaches(&check, index) {
        return;
    }
    let parent = model.logical_parent(index);
    if let LogicalParent::Error(message) = parent {
        return collector.terminate(&check, message, UA_WCAG, model.location(index), usize::MAX);
    }
    let parent_role = match &parent {
        LogicalParent::Element(role, _) => role.as_deref().filter(|r| STANDARD_TYPES.contains(r)),
        _ => None,
    };
    let parent_index = match &parent {
        LogicalParent::Element(_, index) => *index,
        _ => None,
    };
    let root = matches!(parent, LogicalParent::Root);
    let orphan = matches!(parent, LogicalParent::Missing | LogicalParent::Root);
    let warn = |collector: &mut IssueCollector, id: &str, message: &str| {
        collector.add_element_issue(
            model,
            index,
            &format!("{check}/{id}"),
            message,
            "warning",
            UA_WCAG,
        )
    };
    let fail = |collector: &mut IssueCollector, id: &str, message: &str| {
        collector.add_element_issue(
            model,
            index,
            &format!("{check}/{id}"),
            message,
            "failed",
            UA_WCAG,
        )
    };
    let parent_block = |collector: &mut IssueCollector| -> Option<bool> {
        match parent_index.map(|p| model.placement(p)) {
            Some(Err(message)) => {
                collector.terminate(&check, &message, UA_WCAG, model.location(index), usize::MAX);
                None
            }
            Some(Ok(placement)) => Some(placement == Some(Placement::Block)),
            None => Some(false),
        }
    };

    if INLINE_LEVEL.contains(&role) {
        if orphan {
            return warn(collector, "at-root", &as_root(role));
        }
        let block = match parent_role {
            Some(p) if PARTS_ONLY.contains(&p) => {
                return fail(collector, "not-allowed", &not_allowed(role));
            }
            Some(p) if GROUPING.contains(&p) || PARAGRAPH.contains(&p) || INLINE.contains(&p) => {
                match model.placement(index) {
                    Err(message) => {
                        return collector.terminate(
                            &check,
                            &message,
                            UA_WCAG,
                            model.location(index),
                            usize::MAX,
                        );
                    }
                    Ok(placement) => placement == Some(Placement::Block),
                }
            }
            _ => return collector.record_pass(UA_WCAG),
        };
        let grouping = parent_role.is_some_and(|p| GROUPING.contains(&p));
        if grouping && !block {
            warn(collector, "block-context", &unusual(role))
        } else if !grouping && block {
            warn(collector, "inline-context", &unusual(role))
        } else {
            collector.record_pass(UA_WCAG)
        }
        return;
    }

    match role {
        "Art" | "BlockQuote" | "Div" | "Sect" => {
            if root {
                return warn(collector, "at-root", &as_root(role));
            }
            let Some(p) = parent_role else { return };
            if PARTS_ONLY.contains(&p) {
                fail(collector, "not-allowed", &not_allowed(role))
            } else if PARAGRAPH.contains(&p) {
                warn(collector, "block-context", &unusual(role))
            } else if INLINE.contains(&p) {
                if parent_block(collector) == Some(false) {
                    warn(collector, "inline-context", &unusual(role))
                }
            } else {
                collector.record_pass(UA_WCAG)
            }
        }
        "H" | "H1" | "H2" | "H3" | "H4" | "H5" | "H6" | "Index" | "L" | "Table" => {
            if orphan {
                return warn(collector, "at-root", &as_root(role));
            }
            let p = parent_role;
            if p.is_some_and(|p| PARTS_ONLY.contains(&p)) {
                if role == "L" && p == Some("L") {
                    collector.record_pass(UA_WCAG)
                } else {
                    fail(collector, "not-allowed", &not_allowed(role))
                }
            } else if p.is_some_and(|p| PARAGRAPH.contains(&p)) {
                warn(collector, "block-context", &unusual(role))
            } else if p.is_some_and(|p| INLINE.contains(&p)) {
                if parent_block(collector) == Some(false) {
                    warn(collector, "inline-context", &unusual(role))
                }
            } else {
                collector.record_pass(UA_WCAG)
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
            if belongs && !parent_index.is_some_and(|p| tag_use.is_misplaced(model, p, index)) {
                collector.record_pass(UA_WCAG)
            } else {
                fail(collector, "not-allowed", &not_allowed(role))
            }
        }
        "Caption" => {
            if orphan {
                return warn(collector, "at-root", &as_root(role));
            }
            let Some(p) = parent_role else { return };
            if PARTS_ONLY.contains(&p) {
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
                    collector.record_pass(UA_WCAG)
                } else {
                    fail(collector, "not-allowed", &not_allowed(role))
                }
            } else if PARAGRAPH.contains(&p) {
                warn(collector, "unusual", &unusual(role))
            } else if INLINE.contains(&p) {
                if parent_block(collector) == Some(false) {
                    warn(collector, "unusual", &unusual(role))
                }
            } else {
                collector.record_pass(UA_WCAG)
            }
        }
        "Document" => {
            if matches!(model.above(model.node_of(index)), Above::Root) {
                collector.record_pass(UA_WCAG)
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
            if parent_role.is_some_and(|p| p != "LI" && PARTS_ONLY.contains(&p)) {
                fail(collector, "not-allowed", &not_allowed(role))
            } else {
                collector.record_pass(UA_WCAG)
            }
        }
        "P" => {
            if orphan {
                return warn(collector, "at-root", &as_root(role));
            }
            let p = parent_role;
            if p.is_some_and(|p| PARTS_ONLY.contains(&p)) {
                fail(collector, "not-allowed", &not_allowed(role))
            } else if p.is_some_and(|p| PARAGRAPH.contains(&p)) {
                warn(collector, "unusual", &unusual(role))
            } else if p.is_some_and(|p| INLINE.contains(&p) && p != "Note") {
                if parent_block(collector) == Some(false) {
                    warn(collector, "unusual", &unusual(role))
                }
            } else {
                collector.record_pass(UA_WCAG)
            }
        }
        "Part" => {
            if orphan {
                return warn(collector, "at-root", &as_root(role));
            }
            match parent_role {
                Some("Document") => collector.record_pass(UA_WCAG),
                Some(p) if PARTS_ONLY.contains(&p) => {
                    fail(collector, "not-allowed", &not_allowed(role))
                }
                Some(_) => warn(collector, "unusual", &unusual(role)),
                None => {}
            }
        }
        "Private" => {
            if orphan {
                return collector.record_pass(UA_WCAG);
            }
            match parent_role {
                Some(p) if PARTS_ONLY.contains(&p) => {
                    fail(collector, "not-allowed", &not_allowed(role))
                }
                Some(_) => collector.record_pass(UA_WCAG),
                None => {}
            }
        }
        "TOC" => {
            if orphan {
                return warn(collector, "at-root", &as_root(role));
            }
            let Some(p) = parent_role else { return };
            if PARTS_ONLY.contains(&p) {
                if p == "TOC" {
                    collector.record_pass(UA_WCAG)
                } else {
                    fail(collector, "not-allowed", &not_allowed(role))
                }
            } else if PARAGRAPH.contains(&p) {
                warn(collector, "unusual", &unusual(role))
            } else if INLINE.contains(&p) {
                if parent_block(collector) == Some(false) {
                    warn(collector, "unusual", &unusual(role))
                }
            } else {
                collector.record_pass(UA_WCAG)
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

/// The parts of a table, a ruby or a warichu that cannot stand where they do among the others
/// (ISO 32000-1, Tables 337 and 338). What does not belong there at all is reported by itself.
fn misplaced_parts(model: &StructureModel, parent: usize) -> HashSet<usize> {
    let mut parts = match model.elements[parent].mapped.as_str() {
        "Table" | "Ruby" | "Warichu" => parts(model, parent),
        _ => return HashSet::new(),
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
