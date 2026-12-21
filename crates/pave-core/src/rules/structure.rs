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

const UA_WCAG: &[&str] = &["pdfua", "wcag"];

/// Resolves the numeric heading level of a structure element (`H1`–`H6` after role mapping,
/// or extended `H7`+ roles along a non-standard RoleMap chain).
fn heading_level(
    role_map: &std::collections::HashMap<String, String>,
    role: &str,
    mapped: &str,
) -> Option<u32> {
    let level = |tag: &str| tag.strip_prefix('H').and_then(|n| n.parse::<u32>().ok());
    if let Some(n) = level(mapped).filter(|n| (1..=6).contains(n) && mapped.len() == 2) {
        return Some(n);
    }
    if crate::rules::document::STANDARD_TYPES.contains(&role) {
        return None;
    }
    let numbered = |tag: &str| {
        tag.strip_prefix('H').is_some_and(|n| {
            matches!(n.as_bytes(), [b'7'..=b'9'])
                || (n.len() > 1 && n.as_bytes()[0] != b'0' && n.bytes().all(|b| b.is_ascii_digit()))
        })
    };
    if numbered(role) {
        return level(role);
    }
    let first = role_map.get(role)?;
    let mut found = numbered(first).then_some(first.as_str());
    let (mut text, mut seen) = (first.as_str(), std::collections::HashSet::new());
    while let Some(next) = role_map.get(text) {
        if next == first || !seen.insert(text) {
            return if next == first {
                None
            } else {
                found.and_then(level)
            };
        }
        text = next;
        if numbered(text) {
            found = Some(text);
        }
    }
    found.and_then(level)
}

/// Runs pre-order structure enumeration checks (`TextTagHasAltText`,
/// `StructureElementHasParentKey`, `StructureHasCorruptElements`, `StructuralParentTree`,
/// and destination location verification for headings/captions).
pub fn enumerate_structure(
    model: &StructureModel,
    root: Option<ObjectId>,
    pages: &[PageContent],
    collector: &mut IssueCollector,
) {
    model.before_traversal("TextTagHasAltText");
    match text_tags_with_alt(model, &model.roots, pages, collector) {
        Err(message) => collector.terminate(
            "TextTagHasAltText",
            message,
            &["quality"],
            Occurrence::document(),
            0,
        ),
        Ok(true) => {
            if let Some(Err(message)) = (0..model.elements.len())
                .map(|i| model.materialize(i))
                .find(Result::is_err)
            {
                collector.terminate(
                    "TextTagHasAltText",
                    message,
                    &["quality"],
                    Occurrence::document(),
                    0,
                );
            }
        }
        Ok(false) => {}
    }
    const PARENT_CHECKS: [(&str, &str, &str); 2] = [
        (
            "StructureElementHasParentKey",
            "StructureElementHasParentKey-NoParent",
            "StructureElementHasParentKey-WrongParent",
        ),
        (
            "StructureHasCorruptElements",
            "StructureHasCorruptElements-NoParent",
            "StructureHasCorruptElements-WrongParent",
        ),
    ];
    if let Some(root) = root {
        for &(check, _, wrong_id) in &PARENT_CHECKS {
            model.before_traversal(check);
            wrong_parents(
                model,
                collector,
                check,
                wrong_id,
                None,
                model.roots.iter().copied(),
                Some(root),
            );
        }
    }
    for index in 0..model.elements.len() {
        if model.visits(index) == 0 {
            continue;
        }
        let parented = !matches!(
            model.declared_parent(index),
            DeclaredParent::Missing | DeclaredParent::Unresolved
        );
        for &(check, no_parent_id, wrong_id) in &PARENT_CHECKS {
            if collector.is_terminated(check) {
                continue;
            }
            model.at(index, check);
            if !parented {
                collector.add_element_issue(
                    model,
                    index,
                    no_parent_id,
                    "Structure element has no parent",
                    "failed",
                    UA_WCAG,
                );
                if collector.is_terminated(check) || check == "StructureElementHasParentKey" {
                    continue;
                }
            }
            if let Err(message) = model.materialize(index) {
                let occurrence = model.failure_location(index);
                collector.terminate(check, message, UA_WCAG, occurrence, index);
                continue;
            }
            if parented {
                wrong_parents(
                    model,
                    collector,
                    check,
                    wrong_id,
                    Some(index),
                    model.kid_elements(index),
                    model.elements[index].id,
                );
            }
        }
        if !collector.is_terminated("StructuralParentTree") {
            model.at(index, "StructuralParentTree");
            if let Err(message) = model.materialize(index) {
                let occurrence = model.failure_location(index);
                collector.terminate("StructuralParentTree", message, UA_WCAG, occurrence, index);
            }
        }
        locate_destination(model, index, collector);
    }
}

fn wrong_parents(
    model: &StructureModel,
    collector: &mut IssueCollector,
    check: &str,
    id: &str,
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
            collector.content_stream_invalid(id, message, UA_WCAG);
            return;
        }
        match model.checked_location(kid) {
            Ok(location) => {
                for _ in 0..parent.map_or(1, |p| model.visits(p)) {
                    collector.add_issue(
                        id,
                        "Structure element refers to a different parent than the actual parent",
                        "failed",
                        UA_WCAG,
                        Occurrence {
                            context: Some(format!(
                                "Actual /P: {:?}, Expected: {:?}",
                                actual, expected
                            )),
                            ..location.clone()
                        },
                    )
                }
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

/// TextTagHasAltText (Quality): warns when a text-role element with non-blank content
/// carries an `/Alt` override.
fn text_tags_with_alt(
    model: &StructureModel,
    kids: &[usize],
    pages: &[PageContent],
    collector: &mut IssueCollector,
) -> Result<bool, &'static str> {
    const CHECK: &str = "TextTagHasAltText";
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
                    "TextTagHasAltText-AltTextFound",
                    "Text has alternative text set",
                    "warning",
                    &["quality"],
                    model.location(index),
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

/// Validates destination location walk for headings and captions (`TOCILinksPointToCorrectDestination`).
fn locate_destination(model: &StructureModel, index: usize, collector: &mut IssueCollector) {
    const CHECK: &str = "TOCILinksPointToCorrectDestination";
    if collector.is_terminated(CHECK)
        || !matches!(
            model.elements[index].mapped.as_str(),
            "H" | "H1" | "H2" | "H3" | "H4" | "H5" | "H6" | "Caption"
        )
    {
        return;
    }
    model.at(index, CHECK);
    match model.checked_location(index) {
        Err(message) => collector.terminate_at_element(model, CHECK, message, &["quality"], index),
        Ok(_) if model.bounds_walk_throws(index) => collector.terminate_at_element(
            model,
            CHECK,
            crate::structure_model::NULL_REFERENCE,
            &["quality"],
            index,
        ),
        Ok(location) => {
            if let Some(message) = location
                .page_number
                .and_then(|page| model.unparsable_page(page))
            {
                let message = message.to_string();
                collector.content_stream_invalid(CHECK, &message, &["quality"]);
            }
        }
    }
}

/// Runs structure-tree heading and outline checks.
pub fn check_structure_tree(
    ctx: &ValidationContext,
    model: &StructureModel,
    collector: &mut IssueCollector,
) {
    if ctx.struct_tree_root.is_none() {
        collector.add_issue(
            "DocumentHasHeadings-NoHeadings",
            "Document does not contain headings",
            "warning",
            &["quality"],
            Occurrence {
                context: Some("Document does not contain headings".to_string()),
                ..Occurrence::document()
            },
        );
        return;
    }

    let mut previous_heading: Option<u32> = None;
    let (mut plain_heading, mut numbered_heading, mut mixed_at) = (false, false, None);
    for index in 0..model.elements.len() {
        if model.visits(index) == 0 {
            continue;
        }
        let element = &model.elements[index];
        let location = model.location(index);

        if !(plain_heading && numbered_heading) {
            if element.mapped == "H" {
                plain_heading = true;
                mixed_at = Some(index);
            }
            if heading_level(&model.role_map, &element.role, &element.mapped).is_some() {
                numbered_heading = true;
                mixed_at = Some(index);
            }
        }

        if element.mapped == "H" {
            if let LogicalParent::Element(_, Some(parent)) = model.logical_parent(index) {
                if model
                    .kid_elements(parent)
                    .filter(|&k| model.elements[k].mapped == "H")
                    .count()
                    > 1
                {
                    collector.add_element_issue(
                        model,
                        index,
                        "OnlyOneHPerNode-OnlyOneHPerNode",
                        "More than one \"H\" structure element inside parent structure element",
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

        if let Some(level) = heading_level(&model.role_map, &element.role, &element.mapped) {
            let located = match previous_heading {
                None if level != 1 => {
                    if collector.visit_subtree(model, index, "FirstHeadingIsH1", &["pdfua"]) {
                        collector.add_located(
                            model,
                            index,
                            "FirstHeadingIsH1-H1NotFirstLevel",
                            "First heading is not on the first level",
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
                Some(prev) if level > prev + 1 => {
                    collector.visit_subtree(model, index, "NoHeadingsSkipped", &["pdfua"])
                        && collector.add_located(
                            model,
                            index,
                            "NoHeadingsSkipped-HeadingLevelSkipped",
                            "Numbered heading skips one or more heading levels",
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
                "HeadingStructureTypesNotMixed-MixedStructureElements",
                "\"H\" and \"Hn\" structure elements found",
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
            "DocumentHasHeadings-NoHeadings",
            "Document does not contain headings",
            "warning",
            &["quality"],
            Occurrence {
                context: Some("Document does not contain headings".to_string()),
                ..Occurrence::document()
            },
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
            "OutlineIsPresent-HeadingsMissingBookmarks",
            "Headings are present without bookmarks (document outline)",
            "failed",
            &["quality"],
            Occurrence::document(),
        );
    }
}
