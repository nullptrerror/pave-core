// Copyright 2026 Matias Miranda Noriega (NullPtrError)
// SPDX-License-Identifier: MPL-2.0

//! Structure-tree checks: parent links, heading hierarchy, mixed heading types,
//! bookmarks presence, and destination location checks.

use crate::collector::IssueCollector;
use crate::content_model::PageContent;
use crate::context::ValidationContext;
use crate::models::Occurrence;
use crate::pdf_utils::*;
use crate::structure_model::{ContentRef, DeclaredParent, Kid, LogicalParent, StructureModel};
use lopdf::ObjectId;
use std::collections::HashMap;

const UA_WCAG: &[&str] = &["pdfua", "wcag"];

/// Runs pre-order structure enumeration checks (`text-alt`,
/// `struct-parent`, `parent-tree`,
/// and destination location verification for headings/captions).
pub fn enumerate_structure(
    model: &StructureModel,
    root: Option<ObjectId>,
    pages: &[PageContent],
    collector: &mut IssueCollector,
) {
    model.before_traversal("text-alt");
    match text_tags_with_alt(model, &model.roots, pages, collector) {
        Err(message) => {
            collector.terminate("text-alt", message, &["quality"], Occurrence::document(), 0)
        }
        Ok(true) => {
            if let Some(Err(message)) = (0..model.elements.len())
                .map(|i| model.materialize(i))
                .find(Result::is_err)
            {
                collector.terminate("text-alt", message, &["quality"], Occurrence::document(), 0);
            }
        }
        Ok(false) => {}
    }
    const PARENT: &str = "struct-parent";
    if let Some(root) = root {
        model.before_traversal(PARENT);
        let roots = model.roots.iter().copied();
        wrong_parents(model, collector, PARENT, None, roots, Some(root));
    }
    for index in 0..model.elements.len() {
        if !model.is_reached(index) {
            continue;
        }
        let parented = !matches!(
            model.declared_parent(index),
            DeclaredParent::Missing | DeclaredParent::Unresolved
        );
        if !collector.is_terminated(PARENT) {
            model.at(index, PARENT);
            if !parented {
                collector.add_element_issue(
                    model,
                    index,
                    "struct-parent/missing",
                    "Structure element does not name its parent (/P)",
                    "failed",
                    UA_WCAG,
                );
            } else if let Err(message) = model.materialize(index) {
                let occurrence = model.failure_location(index);
                collector.terminate(PARENT, message, UA_WCAG, occurrence, index);
            } else {
                let kids = model.kid_elements(index);
                let expected = model.elements[index].id;
                wrong_parents(model, collector, PARENT, Some(index), kids, expected);
            }
        }
        if !collector.is_terminated("parent-tree") {
            model.at(index, "parent-tree");
            if let Err(message) = model.materialize(index) {
                let occurrence = model.failure_location(index);
                collector.terminate("parent-tree", message, UA_WCAG, occurrence, index);
            }
        }
    }
}

fn wrong_parents(
    model: &StructureModel,
    collector: &mut IssueCollector,
    check: &str,
    parent: Option<usize>,
    kids: impl IntoIterator<Item = usize>,
    expected: Option<ObjectId>,
) {
    for kid in kids {
        let DeclaredParent::Object(actual) = model.declared_parent(kid) else {
            continue;
        };
        if Some(actual) == expected {
            continue;
        }
        if let Some(message) = model.unparsable_content(kid) {
            collector.content_stream_invalid(check, message, UA_WCAG);
            return;
        }
        match model.checked_location(kid) {
            Ok(location) => {
                let lists = expected.map_or("an element without a number".to_string(), |(n, g)| {
                    format!("object {n} {g}")
                });
                let names = format!(
                    "/P names object {} {}, but {lists} lists the element",
                    actual.0, actual.1
                );
                let location = model.named(
                    kid,
                    Occurrence {
                        context: Some(names),
                        ..location
                    },
                );
                collector.add_issue(
                    "struct-parent/mismatch",
                    "Structure element names a parent (/P) that does not list it as a kid",
                    "failed",
                    UA_WCAG,
                    location,
                )
            }
            Err(message) => {
                match parent {
                    Some(parent) => {
                        collector.terminate_at_element(model, check, message, UA_WCAG, parent)
                    }
                    None => collector.terminate_generic(check, message, UA_WCAG),
                }
                return;
            }
        }
    }
}

/// text-alt (Quality): warns when a text-role element with non-blank content
/// carries an `/Alt` override.
fn text_tags_with_alt(
    model: &StructureModel,
    kids: &[usize],
    pages: &[PageContent],
    collector: &mut IssueCollector,
) -> Result<bool, &'static str> {
    const CHECK: &str = "text-alt";
    const ROLES: &[&str] = &[
        "H",
        "H1",
        "H2",
        "H3",
        "H4",
        "H5",
        "H6",
        "P",
        "Lbl",
        "Span",
        "Quote",
        "Note",
        "Reference",
        "BibEntry",
        "Code",
        "Annot",
    ];
    for &index in kids {
        if ROLES.contains(&model.elements[index].mapped.as_str())
            && model.text_entry(index, b"Alt").is_some()
        {
            let mut subtree = vec![index];
            let mut unparsable = None;
            while let Some(e) = subtree.pop() {
                model.materialize(e)?;
                let element = &model.elements[e];
                for kid in element.kids.iter().rev() {
                    match *kid {
                        Kid::Element(child) => subtree.push(child),
                        Kid::Content(k) => {
                            if let Some(ContentRef::Mcid {
                                page: Some(page), ..
                            }) = element.content.get(k)
                            {
                                unparsable = unparsable.or(model.unparsable_page(*page));
                            }
                        }
                    }
                }
            }
            if let Some(message) = unparsable.or_else(|| model.unparsable_content(index)) {
                collector.content_stream_invalid(CHECK, message, &["quality"]);
                return Ok(false);
            }
            if !crate::rules::text::element_text_checked(model, index, pages)?
                .chars()
                .all(char::is_whitespace)
            {
                collector.add_issue(
                    "text-alt/present",
                    "Text element has alternative text, which can hide the text itself from assistive technology",
                    "warning",
                    &["quality"],
                    model.place(index),
                );
            }
        }
        model.materialize(index)?;
        let children: Vec<usize> = model.elements[index]
            .kids
            .iter()
            .filter_map(|k| match *k {
                Kid::Element(c) => Some(c),
                Kid::Content(_) => None,
            })
            .collect();
        if !text_tags_with_alt(model, &children, pages, collector)? {
            return Ok(false);
        }
    }
    Ok(true)
}

/// Runs structure-tree heading and outline checks.
pub fn check_structure_tree(
    ctx: &ValidationContext,
    model: &StructureModel,
    collector: &mut IssueCollector,
) {
    if ctx.struct_tree_root.is_none() {
        collector.add_issue(
            "headings/none",
            "Document has no headings",
            "warning",
            &["quality"],
            Occurrence::document(),
        );
        return;
    }

    let mut previous_heading: Option<u32> = None;
    let (mut plain_heading, mut numbered_heading, mut mixed_at) = (false, false, None);
    let mut repeated_plain: HashMap<usize, bool> = HashMap::new();
    for index in 0..model.elements.len() {
        if !model.is_reached(index) {
            continue;
        }
        let element = &model.elements[index];
        let location = model.location(index);

        if !(plain_heading && numbered_heading) {
            if element.mapped == "H" {
                plain_heading = true;
                mixed_at = Some(index);
            }
            if model.role_map.heading_level(&element.role).is_some() {
                numbered_heading = true;
                mixed_at = Some(index);
            }
        }

        if element.mapped == "H" {
            if let LogicalParent::Element(_, Some(parent)) = model.logical_parent(index) {
                let repeated = *repeated_plain.entry(parent).or_insert_with(|| {
                    let mut headings = model
                        .kid_elements(parent)
                        .filter(|&k| model.elements[k].mapped == "H");
                    headings.nth(1).is_some()
                });
                if repeated {
                    collector.add_element_issue(
                        model,
                        index,
                        "heading-per-section/repeated",
                        "Section has more than one unnumbered heading (H)",
                        "failed",
                        UA_WCAG,
                    );
                } else {
                    collector.record_pass(UA_WCAG);
                }
            }
        }

        if let DeclaredParent::Object(_) = model.declared_parent(index) {
            collector.record_pass(UA_WCAG);
        }

        if let Some(level) = model.role_map.heading_level(&element.role) {
            let located = match previous_heading {
                None if level != 1 => {
                    if collector.visit_subtree(model, index, "heading-start", &["pdfua"]) {
                        collector.add_located(
                            model,
                            index,
                            "heading-start/not-h1",
                            "Document does not start with a level 1 heading",
                            "failed",
                            &["pdfua"],
                            Occurrence {
                                context: Some(format!("First heading found is H{}", level)),
                                ..location.clone()
                            },
                        );
                    }
                    true
                }
                Some(prev) if level - 1 > prev => {
                    collector.visit_subtree(model, index, "heading-levels", &["pdfua"])
                        && collector.add_located(
                            model,
                            index,
                            "heading-levels/skipped",
                            "Heading is more than one level below the heading before it",
                            "failed",
                            &["pdfua"],
                            Occurrence {
                                context: Some(format!(
                                    "Heading jumped from H{} to H{}",
                                    prev, level
                                )),
                                ..location.clone()
                            },
                        )
                }
                _ => {
                    collector.record_pass(&["pdfua"]);
                    true
                }
            };
            if located {
                previous_heading = Some(level);
            }
        }
    }

    match mixed_at.filter(|_| plain_heading && numbered_heading) {
        Some(index) => {
            collector.add_located(
                model,
                index,
                "heading-style/mixed",
                "Document mixes unnumbered (H) and numbered (H1, H2, ...) headings",
                "failed",
                UA_WCAG,
                model.location(index),
            );
        }
        None => collector.record_pass(UA_WCAG),
    }

    if !model.elements.iter().any(|e| {
        matches!(
            e.mapped.as_str(),
            "H" | "H1" | "H2" | "H3" | "H4" | "H5" | "H6"
        )
    }) {
        collector.add_issue(
            "headings/none",
            "Document has no headings",
            "warning",
            &["quality"],
            Occurrence::document(),
        );
    } else if get_dict_entry(ctx.doc, ctx.catalog, b"Outlines")
        .and_then(|o| get_dict(ctx.doc, o))
        .and_then(|o| get_dict_entry(ctx.doc, o, b"First"))
        .and_then(|f| get_dict(ctx.doc, f))
        .is_some()
    {
        collector.record_pass(&["quality"]);
    } else {
        collector.add_issue(
            "bookmarks/missing",
            "Document has headings but no bookmarks",
            "failed",
            &["quality"],
            Occurrence::document(),
        );
    }
}
