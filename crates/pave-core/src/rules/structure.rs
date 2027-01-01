// Copyright 2026 Matias Miranda Noriega (NullPtrError)
// SPDX-License-Identifier: MPL-2.0

//! Structure-tree checks: parent links, heading hierarchy, mixed heading types,
//! bookmarks presence, and destination location checks.

use crate::collector::IssueCollector;
use crate::content_model::PageContent;
use crate::context::ValidationContext;
use crate::fasthash::FastMap;
use crate::models::{quoted, Occurrence};
use crate::pdf_utils::*;
use crate::structure_model::{ContentRef, DeclaredParent, LogicalParent, StructureModel};
use lopdf::ObjectId;

const UA: &[&str] = &["pdfua"];

/// Runs pre-order structure enumeration checks (`text-alt`,
/// `struct-parent`, `parent-tree`,
/// and destination location verification for headings/captions).
pub fn enumerate_structure(
    model: &StructureModel,
    root: Option<ObjectId>,
    pages: &[PageContent],
    collector: &mut IssueCollector,
) {
    let n = model.elements.len();
    for index in 0..n {
        check_text_with_alt(model, index, pages, collector);
    }
    let declared: Vec<DeclaredParent> = (0..n).map(|i| model.declared_parent(i)).collect();
    if let Some(root) = root {
        wrong_parents(
            model,
            collector,
            &declared,
            model.roots.iter().copied(),
            Some(root),
        );
    }
    for index in 0..n {
        if matches!(
            declared[index],
            DeclaredParent::Missing | DeclaredParent::Unresolved
        ) {
            collector.add_element_issue(
                model,
                index,
                "struct-parent/missing",
                "Structure element does not name its parent (/P)",
                "failed",
                UA,
            );
        } else {
            let kids = model.kid_elements(index);
            wrong_parents(model, collector, &declared, kids, model.elements[index].id);
        }
    }
}

fn wrong_parents(
    model: &StructureModel,
    collector: &mut IssueCollector,
    declared: &[DeclaredParent],
    kids: impl IntoIterator<Item = usize>,
    expected: Option<ObjectId>,
) {
    for kid in kids {
        let DeclaredParent::Object(actual) = declared[kid] else {
            continue;
        };
        if Some(actual) == expected {
            continue;
        }
        let lists = expected.map_or("an element without a number".to_string(), |(n, g)| {
            format!("object {n} {g}")
        });
        let names = format!(
            "/P names object {} {}, but {lists} lists the element",
            actual.0, actual.1
        );
        collector.add_element_issue_with(
            model,
            kid,
            "struct-parent/mismatch",
            "Structure element names a parent (/P) that does not list it as a kid",
            "failed",
            UA,
            names,
        );
    }
}

/// text-alt (Quality): warns when a text-role element with non-blank content
/// carries an `/Alt` override.
fn check_text_with_alt(
    model: &StructureModel,
    index: usize,
    pages: &[PageContent],
    collector: &mut IssueCollector,
) {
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
    let is_text = ROLES.contains(&model.elements[index].mapped.as_str());
    if !is_text {
        return;
    }
    let Some(alt) = model.text_entry(index, b"Alt") else {
        return;
    };
    let text = crate::rules::text::element_text(model, index, pages);
    if !text.chars().all(char::is_whitespace) {
        collector.add_element_issue_with(
            model,
            index,
            "text-alt/present",
            "Text element has alternative text, which can hide the text itself from assistive technology",
            "warning",
            &["quality"],
            format!("The alternative text is {}", quoted(&alt)),
        );
    }
}

/// Whether a heading element has no visible glyphs (including unmapped font glyphs), replacement
/// text, embedded figure/object, or unread page content.
fn is_blank_heading(model: &StructureModel, index: usize, pages: &[PageContent]) -> bool {
    if model.has_visible_text(index, b"Alt") || model.has_visible_text(index, b"ActualText") {
        return false;
    }
    let mut stack = vec![index];
    while let Some(elem) = stack.pop() {
        let el = &model.elements[elem];
        if matches!(el.mapped.as_str(), "Figure" | "Formula")
            || el
                .content
                .iter()
                .any(|c| matches!(c, ContentRef::Objr { .. }))
        {
            return false;
        }
        for content in &el.content {
            let ContentRef::Mcid {
                page: Some(pg),
                stream,
                mcid,
                ..
            } = *content
            else {
                continue;
            };
            let Some(page) = crate::rules::text::page_by_number(pages, pg) else {
                continue;
            };
            if !page.unread.is_empty() {
                return false;
            }
            let Some(leaves) = page.sequence_leaves(stream, mcid) else {
                continue;
            };
            for &li in leaves {
                let leaf = &page.leaves[li];
                match leaf.kind {
                    crate::content_model::LeafKind::Text => {
                        if !leaf.strings.items().all(crate::text::Glyph::is_blank) {
                            return false;
                        }
                    }
                    crate::content_model::LeafKind::Image
                    | crate::content_model::LeafKind::Path
                    | crate::content_model::LeafKind::Shading
                    | crate::content_model::LeafKind::Form => return false,
                }
            }
        }
        stack.extend(model.kid_elements(elem));
    }
    true
}

/// Runs structure-tree heading and outline checks.
pub fn check_structure_tree(
    ctx: &ValidationContext,
    model: &StructureModel,
    pages: &[PageContent],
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
    let mut first_heading_idx: Option<usize> = None;
    let mut any_visible_heading = false;
    let mut reported_not_h1 = false;
    let (mut plain_heading, mut numbered_heading, mut mixed_at) = (false, false, None);
    let mut repeated_plain: FastMap<usize, bool> = FastMap::default();
    for index in 0..model.elements.len() {
        let element = &model.elements[index];

        if element.mapped == "H" || element.heading_level.is_some() {
            if first_heading_idx.is_none() {
                first_heading_idx = Some(index);
            }
            if !any_visible_heading && !is_blank_heading(model, index, pages) {
                any_visible_heading = true;
            }
        }

        if !(plain_heading && numbered_heading) {
            if element.mapped == "H" {
                plain_heading = true;
                mixed_at = Some(index);
            }
            if element.heading_level.is_some() {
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
                        UA,
                    );
                } else {
                    collector.record_pass(UA);
                }
            }
        }

        if let DeclaredParent::Object(_) = model.declared_parent(index) {
            collector.record_pass(UA);
        }

        if let Some(level) = element.heading_level {
            match previous_heading {
                None if level != 1 => {
                    // When an empty whitespace heading precedes the real visible title at a
                    // non-H1 level, point the failure at the first visible heading instead of an
                    // invisible blank element.
                    let (target, target_level) = if is_blank_heading(model, index, pages) {
                        ((index + 1)..model.elements.len())
                            .find_map(|next| {
                                let next_level = model.elements[next].heading_level?;
                                (!is_blank_heading(model, next, pages))
                                    .then_some((next, next_level))
                            })
                            .filter(|&(_, next_level)| next_level != 1)
                            .unwrap_or((index, level))
                    } else {
                        (index, level)
                    };
                    collector.add_element_issue_with(
                        model,
                        target,
                        "heading-start/not-h1",
                        "Document does not start with a level 1 heading",
                        "failed",
                        &["pdfua"],
                        format!("First heading found is H{target_level}"),
                    );
                    reported_not_h1 = true;
                }
                Some(before) if level - 1 > before => collector.add_element_issue_with(
                    model,
                    index,
                    "heading-levels/skipped",
                    "Heading is more than one level below the heading before it",
                    "failed",
                    &["pdfua"],
                    format!("Heading jumped from H{before} to H{level}"),
                ),
                _ => collector.record_pass(&["pdfua"]),
            }
            previous_heading = Some(level);
        }
    }

    match mixed_at.filter(|_| plain_heading && numbered_heading) {
        Some(index) => collector.add_element_issue(
            model,
            index,
            "heading-style/mixed",
            "Document mixes unnumbered (H) and numbered (H1, H2, ...) headings",
            "failed",
            UA,
        ),
        None => collector.record_pass(UA),
    }

    if let Some(first_idx) = first_heading_idx.filter(|_| !any_visible_heading && !reported_not_h1)
    {
        collector.add_element_issue(
            model,
            first_idx,
            "heading-start/empty",
            "Document's only heading elements are empty",
            "warning",
            &["quality"],
        );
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
    } else if ctx.pages.len() < 2
        || get_dict_entry(ctx.doc, ctx.catalog, b"Outlines")
            .and_then(|o| get_dict(ctx.doc, o))
            .and_then(|o| get_dict_entry(ctx.doc, o, b"First"))
            .and_then(|f| get_dict(ctx.doc, f))
            .is_some()
    {
        // Bookmarks lead to other pages, so a document of one page needs none.
        collector.record_pass(&["quality"]);
    } else {
        collector.add_issue(
            "bookmarks/missing",
            "Document has headings and several pages, but no bookmarks",
            "failed",
            &["quality"],
            Occurrence::document(),
        );
    }
}
