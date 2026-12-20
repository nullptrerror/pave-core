// Copyright 2026 Matias Miranda Noriega (NullPtrError)
// SPDX-License-Identifier: MPL-2.0

//! Standard PDF 1.7 structure-type containment rules (`<Tag>Tag` checks, ISO 32000-1, 14.8.4),
//! judged by each element's logical parent (`/P`, looking through `NonStruct`), sibling kids,
//! and `/Placement` attribute.

use crate::collector::IssueCollector;
use crate::rules::document::STANDARD_TYPES;
use crate::structure_model::{Kid, LogicalParent, Placement, StructureModel};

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
const NO_INLINE_KIDS: &[&str] = &[
    "TOC", "Table", "TR", "THead", "TBody", "TFoot", "L", "Ruby", "Warichu",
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
    format!("\"{role}\" structure element used as root element")
}

fn invalid(role: &str) -> String {
    let article = match role {
        "Annot" | "H" | "H1" | "H2" | "H3" | "H4" | "H5" | "H6" | "Index" | "Lbl" | "LBody"
        | "LI" | "L" | "RB" | "RT" => "an",
        _ => "a",
    };
    format!("Invalid use of {article} \"{role}\" structure element")
}

fn inappropriate(role: &str) -> String {
    let article = match role {
        "Annot" | "Art" | "H" | "H1" | "H2" | "H3" | "H4" | "H5" | "H6" | "Index" => "an",
        _ => "a",
    };
    format!("Possibly inappropriate use of {article} \"{role}\" structure element")
}

/// Per-parent row count cache reused across sibling `TR` checks within one pass.
#[derive(Default)]
pub struct TagUse {
    rows: std::collections::HashMap<usize, usize>,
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
    let check = format!("{role}Tag");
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
            &format!("{check}-{id}"),
            message,
            "warning",
            UA_WCAG,
        )
    };
    let fail = |collector: &mut IssueCollector, id: &str, message: &str| {
        collector.add_element_issue(
            model,
            index,
            &format!("{check}-{id}"),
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
            return warn(collector, "UsedAsRoot", &as_root(role));
        }
        let block = match parent_role {
            Some(p) if NO_INLINE_KIDS.contains(&p) => {
                let message = if role == "Note" {
                    as_root(role)
                } else {
                    invalid(role)
                };
                return fail(collector, "InvalidUse", &message);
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
            warn(
                collector,
                "PossibleInappropriateUseParagraph",
                &inappropriate(role),
            )
        } else if !grouping && block {
            warn(
                collector,
                "PossibleInappropriateUseInline",
                &inappropriate(role),
            )
        } else {
            collector.record_pass(UA_WCAG)
        }
        return;
    }

    match role {
        "Art" | "BlockQuote" | "Div" | "Sect" => {
            if root {
                return warn(collector, "UsedAsRoot", &as_root(role));
            }
            let Some(p) = parent_role else { return };
            if NO_INLINE_KIDS.contains(&p) {
                fail(collector, "InvalidUse", &invalid(role))
            } else if PARAGRAPH.contains(&p) {
                warn(
                    collector,
                    "PossibleInappropriateUseParagraph",
                    &inappropriate(role),
                )
            } else if INLINE.contains(&p) {
                if parent_block(collector) == Some(false) {
                    warn(
                        collector,
                        "PossibleInappropriateUseInline",
                        &inappropriate(role),
                    )
                }
            } else {
                collector.record_pass(UA_WCAG)
            }
        }
        "H" | "H1" | "H2" | "H3" | "H4" | "H5" | "H6" | "Index" | "L" | "Table" => {
            if orphan {
                return warn(collector, "UsedAsRoot", &as_root(role));
            }
            let p = parent_role;
            if p.is_some_and(|p| NO_INLINE_KIDS.contains(&p)) {
                if role == "L" && p == Some("L") {
                    collector.record_pass(UA_WCAG)
                } else {
                    fail(collector, "InvalidUse", &invalid(role))
                }
            } else if p.is_some_and(|p| PARAGRAPH.contains(&p)) {
                warn(
                    collector,
                    "PossibleInappropriateUseParagraph",
                    &inappropriate(role),
                )
            } else if p.is_some_and(|p| INLINE.contains(&p)) {
                if parent_block(collector) == Some(false) {
                    warn(
                        collector,
                        "PossibleInappropriateUseInline",
                        &inappropriate(role),
                    )
                }
            } else {
                collector.record_pass(UA_WCAG)
            }
        }
        "LI" | "LBody" | "TR" | "TH" | "TD" | "THead" | "TFoot" | "RB" | "RT" | "RP" | "WT"
        | "WP" => match parts(model, role, parent_role, parent_index, tag_use) {
            Ok(true) => collector.record_pass(UA_WCAG),
            Ok(false) => fail(collector, "InvalidUse", &invalid(role)),
            Err(()) => collector.terminate(
                &check,
                "Structure element child index is out of range.",
                UA_WCAG,
                model.location(index),
                usize::MAX,
            ),
        },
        "Caption" => {
            if orphan {
                return warn(collector, "UsedAsRoot", &as_root(role));
            }
            let Some(p) = parent_role else { return };
            if NO_INLINE_KIDS.contains(&p) {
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
                    fail(collector, "InvalidUse", &invalid(role))
                }
            } else if PARAGRAPH.contains(&p) {
                warn(collector, "InappropriateUseOfCaption", &inappropriate(role))
            } else if INLINE.contains(&p) {
                if parent_block(collector) == Some(false) {
                    warn(collector, "InappropriateUseOfCaption", &inappropriate(role))
                }
            } else {
                collector.record_pass(UA_WCAG)
            }
        }
        "Document" => {
            let at_root = model
                .dict(index)
                .and_then(|d| d.get_opt(b"P"))
                .and_then(|p| crate::pdf_utils::get_dict(model.doc, p))
                .is_some_and(|p| {
                    p.get_opt(b"Type").and_then(|t| t.as_name().ok()) == Some(b"StructTreeRoot")
                });
            if at_root {
                collector.record_pass(UA_WCAG)
            } else {
                warn(
                    collector,
                    "DocumentNotRoot",
                    "\"Document\" structure element found which is not a root element",
                )
            }
        }
        "Lbl" => {
            if orphan {
                return warn(collector, "UsedAsRoot", &as_root(role));
            }
            if parent_role.is_some_and(|p| NO_INLINE_KIDS.contains(&p)) {
                fail(collector, "InvalidUseOfLbl", &invalid(role))
            } else {
                collector.record_pass(UA_WCAG)
            }
        }
        "P" => {
            if orphan {
                return warn(collector, "UsedAsRoot", &as_root(role));
            }
            let p = parent_role;
            if p.is_some_and(|p| NO_INLINE_KIDS.contains(&p)) {
                fail(collector, "InvalidUse", &invalid(role))
            } else if p.is_some_and(|p| PARAGRAPH.contains(&p)) {
                warn(collector, "PossibleInappropriateUse", &inappropriate(role))
            } else if p.is_some_and(|p| INLINE.contains(&p) && p != "Note") {
                if parent_block(collector) == Some(false) {
                    warn(collector, "PossibleInappropriateUse", &inappropriate(role))
                }
            } else {
                collector.record_pass(UA_WCAG)
            }
        }
        "Part" => {
            if orphan {
                return warn(collector, "PartAsRoot", &as_root(role));
            }
            match parent_role {
                Some("Document") => collector.record_pass(UA_WCAG),
                Some(p) if NO_INLINE_KIDS.contains(&p) => {
                    fail(collector, "InvalidUse", &invalid(role))
                }
                Some(_) => warn(collector, "PossibleInappropriateUse", &inappropriate(role)),
                None => {}
            }
        }
        "Private" => {
            if orphan {
                return collector.record_pass(UA_WCAG);
            }
            match parent_role {
                Some(p) if NO_INLINE_KIDS.contains(&p) => {
                    fail(collector, "InvalidUse", &invalid(role))
                }
                Some(_) => collector.record_pass(UA_WCAG),
                None => {}
            }
        }
        "TBody" => {
            if parent_role != Some("Table") {
                return fail(collector, "InvalidUseTBody", &invalid(role));
            }
            match previous_element(model, index).map(|e| model.elements[e].mapped.as_str()) {
                None | Some("Caption") => warn(collector, "InvalidUseTBody", &invalid(role)),
                Some("THead" | "TBody") => collector.record_pass(UA_WCAG),
                Some(_) => fail(collector, "InvalidUseTBody", &invalid(role)),
            }
        }
        "TOCI" => {
            if parent_role == Some("TOC") {
                collector.record_pass(UA_WCAG)
            } else {
                fail(collector, "InvalidUse", &invalid(role))
            }
        }
        "TOC" => {
            if orphan {
                return warn(collector, "UsedAsRoot", &as_root(role));
            }
            let Some(p) = parent_role else { return };
            if NO_INLINE_KIDS.contains(&p) {
                if p == "TOC" {
                    collector.record_pass(UA_WCAG)
                } else {
                    fail(collector, "InvalidUse", &invalid(role))
                }
            } else if PARAGRAPH.contains(&p) {
                warn(collector, "PossibleInappropriateUse", &inappropriate(role))
            } else if INLINE.contains(&p) {
                if parent_block(collector) == Some(false) {
                    warn(collector, "PossibleInappropriateUse", &inappropriate(role))
                }
            } else {
                collector.record_pass(UA_WCAG)
            }
        }
        _ => {}
    }
}

fn kid_role<'m>(model: &'m StructureModel, kid: &Kid) -> Option<&'m str> {
    match kid {
        Kid::Element(e) => {
            Some(model.elements[*e].mapped.as_str()).filter(|r| STANDARD_TYPES.contains(r))
        }
        Kid::Content(_) => None,
    }
}

/// Validates parent/kid constraints for list, table, ruby, and warichu child parts.
fn parts(
    model: &StructureModel,
    role: &str,
    parent_role: Option<&str>,
    parent: Option<usize>,
    tag_use: &mut TagUse,
) -> Result<bool, ()> {
    let kids: &[Kid] = parent.map_or(&[], |p| &model.elements[p].kids);
    let is = |kid: Option<&Kid>, tag: &str| kid.is_some_and(|k| kid_role(model, k) == Some(tag));
    let count = |tag: &str| {
        kids.iter()
            .filter(|k| kid_role(model, k) == Some(tag))
            .count()
    };
    let strict_bounds = model.hooks.rule_policy().strict_tag_use_index_bounds;
    let at = |n: usize| -> Result<Option<&Kid>, ()> {
        if kids.len() < n {
            Ok(None)
        } else if kids.len() == n && strict_bounds {
            Err(())
        } else {
            Ok(kids.get(n))
        }
    };
    let from_end = |n: usize| -> Result<Option<&Kid>, ()> {
        if kids.len() < n {
            Ok(None)
        } else if kids.len() == n {
            if strict_bounds {
                Err(())
            } else {
                Ok(None)
            }
        } else {
            Ok(kids.get(kids.len() - n - 1))
        }
    };
    let has_parent = parent_role.is_some() && parent.is_some();
    Ok(match role {
        "LI" => parent_role == Some("L"),
        "LBody" => parent_role == Some("LI"),
        "TH" | "TD" => parent_role == Some("TR"),
        "TR" => {
            has_parent && matches!(parent_role, Some("Table" | "THead" | "TBody" | "TFoot")) && {
                let rows = match parent {
                    Some(p) => *tag_use.rows.entry(p).or_insert_with(|| count("TR")),
                    None => count("TR"),
                };
                rows == kids.len()
                    || (is(at(0)?, "Caption") && rows + 1 == kids.len())
                    || (is(kids.last(), "Caption") && rows + 1 == kids.len())
            }
        }
        "THead" => {
            has_parent
                && parent_role == Some("Table")
                && count("THead") == 1
                && (is(at(0)?, "THead") || (is(at(0)?, "Caption") && is(at(1)?, "THead")))
        }
        "TFoot" => {
            has_parent
                && parent_role == Some("Table")
                && count("TFoot") == 1
                && (is(kids.last(), "TFoot")
                    || (is(kids.last(), "Caption") && is(from_end(1)?, "TFoot")))
        }
        "RB" => {
            has_parent
                && parent_role == Some("Ruby")
                && ((kids.len() == 2 && is(at(0)?, "RB") && is(at(1)?, "RT"))
                    || (kids.len() == 4
                        && is(at(0)?, "RB")
                        && is(at(1)?, "RP")
                        && is(at(2)?, "RT")
                        && is(at(3)?, "RP")))
        }
        "RT" | "RP" => {
            has_parent
                && parent_role == Some("Ruby")
                && kids.len() == 4
                && is(at(0)?, "RB")
                && is(at(1)?, "RP")
                && is(at(2)?, "RT")
                && is(at(3)?, "RP")
        }
        "WT" | "WP" => {
            has_parent
                && parent_role == Some("Warichu")
                && kids.len() == 3
                && is(at(0)?, "WP")
                && is(at(1)?, "WT")
                && is(kids.last(), "WP")
        }
        _ => true,
    })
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

/// Previous structure element sibling (looking through `NonStruct` siblings and parents).
fn previous_element(model: &StructureModel, index: usize) -> Option<usize> {
    let parent = model.elements[index].parent?;
    let kids = &model.elements[parent].kids;
    let at = kids
        .iter()
        .position(|k| matches!(k, Kid::Element(e) if *e == index))?;
    for kid in kids[..at].iter().rev() {
        let Kid::Element(e) = *kid else { continue };
        let found = if model.elements[e].mapped == "NonStruct" {
            edge_element(model, e, false)
        } else {
            Some(e)
        };
        if found.is_some() {
            return found;
        }
    }
    if model.elements[parent].mapped == "NonStruct" {
        previous_element(model, parent)
    } else {
        None
    }
}
