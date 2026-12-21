// Copyright 2026 Matias Miranda Noriega (NullPtrError)
// SPDX-License-Identifier: MPL-2.0

//! Annotation checks (Matterhorn 28): the structure element an annotation is nested in
//! (resolved via `/StructParent` in the ParentTree) and its alternative description.
//! Findings are located at the annotation's `/Rect` as written.

use crate::collector::IssueCollector;
use crate::context::ValidationContext;
use crate::models::{Bounds, Occurrence};
use crate::pdf_utils::*;
use crate::structure_model::mapped_role;
use lopdf::{Dictionary, Object};

const UA_WCAG: &[&str] = &["pdfua", "wcag"];

pub fn check_annotations(ctx: &ValidationContext, collector: &mut IssueCollector) {
    let blank = |text: Option<String>| text.is_none_or(|t| t.chars().all(char::is_whitespace));
    for (&page_number, &page_id) in &ctx.pages {
        let Some(page) = ctx
            .doc
            .get_object(page_id)
            .ok()
            .and_then(|o| get_dict(ctx.doc, o))
        else {
            continue;
        };
        for item in ctx.page_annotations(page).0 {
            let Some(annot) = get_dict(ctx.doc, item) else {
                continue;
            };
            let subtype = get_dict_entry(ctx.doc, annot, b"Subtype")
                .and_then(get_name_string)
                .unwrap_or_default();
            // Popups are part of their parent annotation's appearance.
            if subtype == "Popup" {
                continue;
            }
            let owner = annot
                .get_opt(b"StructParent")
                .and_then(|o| o.as_i64().ok())
                .and_then(|key| ctx.parent_tree_get(key).ok().flatten())
                .filter(|entry| matches!(entry, Object::Reference(_)))
                .and_then(|entry| get_dict(ctx.doc, entry));
            let role = owner
                .and_then(|e| get_dict_entry(ctx.doc, e, b"S"))
                .and_then(get_name_string)
                .map(|s| mapped_role(&ctx.role_map, &s));
            let rect =
                get_dict_entry(ctx.doc, annot, b"Rect").and_then(|r| get_rect_resolved(ctx.doc, r));
            let occurrence = || {
                Occurrence::at(
                    Some(page_number),
                    rect.map(|r| Bounds::new(r[0], r[1], r[2], r[3])),
                )
            };

            // DocumentHasNoTrapNetAnnots and PrinterMarkAnnotationsNotTagged judge every annotation.
            if subtype == "TrapNet" {
                collector.add_issue(
                    "DocumentHasNoTrapNetAnnots-TrapnetPresent",
                    "\"TrapNet\" annotation present",
                    "failed",
                    &["pdfua"],
                    occurrence(),
                );
            } else {
                collector.record_pass(&["pdfua"]);
            }
            if subtype == "PrinterMark" {
                if owner.is_some_and(|o| owner_attached(ctx, o)) {
                    collector.add_issue(
                        "PrinterMarkAnnotationsNotTagged-ReferencedByLogicalStructure",
                        "\"PrinterMark\" annotation referenced by the logical structure",
                        "failed",
                        UA_WCAG,
                        occurrence(),
                    );
                } else {
                    collector.record_pass(UA_WCAG);
                }
            }

            // Nesting checks: LinkAnnotationsInLinkTag, WidgetAnnotationsInFormTag, and AnnotationsInAnnotTag.
            let (check, tag, message) = match subtype.as_str() {
                "Link" => (
                    "LinkAnnotationsInLinkTag",
                    "Link",
                    "\"Link\" annotation is not nested inside a \"Link\" structure element",
                ),
                "Widget" => (
                    "WidgetAnnotationsInFormTag",
                    "Form",
                    "\"Widget\" annotation not nested inside a \"Form\" structure element",
                ),
                "PrinterMark" | "TrapNet" => ("", "", ""),
                _ => (
                    "AnnotationsInAnnotTag",
                    "Annot",
                    "Annotation is not nested inside an \"Annot\" structure element",
                ),
            };
            let hidden = get_dict_entry(ctx.doc, annot, b"F")
                .and_then(|f| f.as_i64().ok())
                .is_some_and(|f| f & 2 != 0);
            let crop = page_crop_box(ctx, page_id);
            // ISO 32000-1 7.9.5: rectangles may specify any two diagonally opposite corners;
            // normalize both annotation /Rect and page /CropBox before intersection testing.
            let norm = |b: [f64; 4]| {
                [
                    b[0].min(b[2]),
                    b[1].min(b[3]),
                    b[0].max(b[2]),
                    b[1].max(b[3]),
                ]
            };
            let on_page = rect.zip(crop).is_some_and(|(r, c)| {
                let (r, c) = (norm(r), norm(c));
                c[2] > r[0] && c[0] < r[2] && c[3] > r[1] && c[1] < r[3]
            });
            if !check.is_empty() && !hidden && on_page {
                let attached = owner.is_some_and(|o| owner_attached(ctx, o));
                if !attached {
                    collector.add_issue(
                        &format!("{check}-NotUsed"),
                        message,
                        "failed",
                        UA_WCAG,
                        occurrence(),
                    );
                } else if role.as_deref() == Some(tag) {
                    collector.record_pass(UA_WCAG);
                } else {
                    collector.add_issue(
                        &format!("{check}-NotInCorrectTag"),
                        message,
                        "failed",
                        UA_WCAG,
                        occurrence(),
                    );
                }
            }

            // AnnotationHasAltText: visible annotations on the page except Popup, Widget, PrinterMark, TrapNet.
            if hidden
                || !on_page
                || matches!(subtype.as_str(), "Widget" | "PrinterMark" | "TrapNet")
            {
                continue;
            }
            if owner.is_some_and(|o| actual_text_up(ctx, o)) {
                collector.record_pass(UA_WCAG);
                continue;
            }
            let contents = get_dict_entry(ctx.doc, annot, b"Contents").and_then(get_str);
            let alt = owner.and_then(|e| text_entry(ctx, e, b"Alt"));
            if matches!(
                subtype.as_str(),
                "Link" | "Movie" | "Screen" | "Watermark" | "3D"
            ) && blank(contents.clone())
                && blank(alt.clone())
            {
                collector.add_issue(
                    "AnnotationHasAltText-ContentsIsWhiteSpace",
                    "\"Contents\" entry on an annotation exists, but is only comprised of whitespace.",
                    "warning",
                    UA_WCAG,
                    occurrence(),
                );
            } else if contents.is_none() && alt.is_none() {
                collector.add_issue(
                    "AnnotationHasAltText-AltDescriptionMissing",
                    "Alternative description missing for an annotation",
                    "failed",
                    UA_WCAG,
                    occurrence(),
                );
            } else {
                collector.record_pass(UA_WCAG);
            }
        }
    }
}

/// Returns whether `element` or one of its `/P` ancestors has `/ActualText`.
fn actual_text_up(ctx: &ValidationContext, element: &Dictionary) -> bool {
    let mut current = Some(element);
    let mut seen = 0;
    while let Some(e) = current {
        if e.has(b"ActualText") {
            return true;
        }
        seen += 1;
        if seen > 10_000 {
            return false;
        }
        current = get_dict_entry(ctx.doc, e, b"P")
            .and_then(|p| get_dict(ctx.doc, p))
            .filter(|p| {
                get_dict_entry(ctx.doc, p, b"Type")
                    .and_then(get_name_string)
                    .as_deref()
                    != Some("StructTreeRoot")
            });
    }
    false
}

#[derive(Clone, Copy, PartialEq)]
enum FieldKind {
    Field,
    MergedWidget,
    Widget,
    Invalid,
}

/// Classifies an AcroForm field-tree dictionary entry.
fn field_kind(ctx: &ValidationContext, dict: &Dictionary) -> FieldKind {
    match get_dict_entry(ctx.doc, dict, b"Subtype").map(|s| s.as_name().ok()) {
        None => FieldKind::Field,
        Some(Some(b"Widget")) if dict.has(b"FT") => FieldKind::MergedWidget,
        Some(Some(b"Widget")) => FieldKind::Widget,
        _ => FieldKind::Invalid,
    }
}

fn field_kids<'a>(ctx: &ValidationContext<'a>, dict: &'a Dictionary) -> Vec<&'a Dictionary> {
    get_dict_entry(ctx.doc, dict, b"Kids")
        .and_then(|k| get_array(ctx.doc, k))
        .into_iter()
        .flatten()
        .filter_map(|k| get_dict(ctx.doc, k))
        .collect()
}

/// FormFieldHasTUKey: each terminal form field with widget kids needs an alternate name (`/TU`).
pub fn check_form_fields(
    ctx: &ValidationContext,
    model: &crate::structure_model::StructureModel,
    collector: &mut IssueCollector,
) {
    let Some(form) =
        get_dict_entry(ctx.doc, ctx.catalog, b"AcroForm").and_then(|f| get_dict(ctx.doc, f))
    else {
        return;
    };
    let mut queue: Vec<&Dictionary> = get_dict_entry(ctx.doc, form, b"Fields")
        .and_then(|f| get_array(ctx.doc, f))
        .into_iter()
        .flatten()
        .filter_map(|f| get_dict(ctx.doc, f))
        .collect();
    queue.reverse();
    let mut seen = std::collections::HashSet::new();
    while let Some(field) = queue.pop() {
        if !seen.insert(field as *const Dictionary) {
            continue;
        }
        let kind = field_kind(ctx, field);
        if !matches!(kind, FieldKind::Field | FieldKind::MergedWidget) {
            continue;
        }
        let kids = if kind == FieldKind::Field {
            field_kids(ctx, field)
        } else {
            Vec::new()
        };
        let terminal = kind == FieldKind::MergedWidget
            || kids.iter().all(|k| {
                !matches!(
                    field_kind(ctx, k),
                    FieldKind::Field | FieldKind::MergedWidget
                )
            });
        if !terminal {
            queue.extend(kids.into_iter().rev());
            continue;
        }
        let widgets: Vec<&Dictionary> = if kind == FieldKind::MergedWidget {
            vec![field]
        } else {
            kids.into_iter()
                .filter(|k| field_kind(ctx, k) == FieldKind::Widget)
                .collect()
        };
        if kind == FieldKind::Field && widgets.is_empty() {
            collector.record_pass(UA_WCAG);
            continue;
        }
        let owner_entry = widgets.iter().find_map(|w| {
            let key = w.get_opt(b"StructParent")?.as_i64().ok()?;
            match ctx.parent_tree_get(key).ok().flatten()? {
                Object::Reference(id) => Some(*id),
                _ => None,
            }
        });
        let owner = owner_entry.and_then(|id| model.index_of(&format!("{}:{}", id.0, id.1)));
        let owner_dict = owner_entry
            .and_then(|id| ctx.doc.get_object(id).ok())
            .and_then(|o| get_dict(ctx.doc, o));
        crate::rules::extra::tu_language(ctx, model, owner.zip(owner_dict), collector);
        if get_dict_entry(ctx.doc, field, b"TU")
            .and_then(get_str)
            .is_some()
        {
            collector.record_pass(UA_WCAG);
            continue;
        }
        let name = get_dict_entry(ctx.doc, field, b"T")
            .and_then(get_str)
            .unwrap_or_default();
        let message = format!("Alternate field name entry missing in form field \"{name}\"");
        if collector.is_terminated("FormFieldHasTUKey") {
            continue;
        }
        match owner {
            Some(index) if model.page_walk_throws(index) || model.bounds_walk_throws(index) => {
                collector.count_lost("failed", UA_WCAG);
                collector.terminate_generic(
                    "FormFieldHasTUKey",
                    crate::structure_model::NULL_REFERENCE,
                    UA_WCAG,
                );
            }
            Some(index) => {
                if collector.reaches("FormFieldHasTUKey", index) {
                    collector.add_issue(
                        "FormFieldHasTUKey-AlternateFieldNameMissing",
                        &message,
                        "failed",
                        UA_WCAG,
                        model.field_location(index),
                    );
                }
            }
            None => {
                let at = owner_dict
                    .and_then(|d| detached_owner_location(ctx, d))
                    .unwrap_or_else(Occurrence::document);
                collector.add_issue(
                    "FormFieldHasTUKey-AlternateFieldNameMissing",
                    &message,
                    "failed",
                    UA_WCAG,
                    at,
                );
            }
        }
    }
}

/// Locates a form-field finding whose structure owner is detached from the tree, when all
/// of its kids are object references (`OBJR`).
fn detached_owner_location(ctx: &ValidationContext, owner: &Dictionary) -> Option<Occurrence> {
    let kids: Vec<&Dictionary> = match get_dict_entry(ctx.doc, owner, b"K")? {
        k if get_dict(ctx.doc, k).is_some() => vec![get_dict(ctx.doc, k)?],
        k => get_array(ctx.doc, k)?
            .iter()
            .map(|k| get_dict(ctx.doc, k))
            .collect::<Option<Vec<_>>>()?,
    };
    if kids.is_empty()
        || !kids.iter().all(|k| {
            get_dict_entry(ctx.doc, k, b"Type")
                .and_then(get_name_string)
                .as_deref()
                == Some("OBJR")
        })
    {
        return None;
    }
    let page_of = |kid: &Dictionary| -> Option<lopdf::ObjectId> {
        let annot = kid.get_opt(b"Obj").and_then(|o| o.as_reference().ok());
        kid.get_opt(b"Pg")
            .or_else(|| owner.get_opt(b"Pg"))
            .and_then(|p| p.as_reference().ok())
            .or_else(|| {
                annot
                    .and_then(|a| ctx.doc.get_dictionary(a).ok())
                    .and_then(|d| d.get_opt(b"P"))
                    .and_then(|p| p.as_reference().ok())
            })
    };
    let page = page_of(kids[0])?;
    let number = ctx
        .pages
        .iter()
        .find(|(_, id)| **id == page)
        .map(|(n, _)| *n)?;
    let mut bounds: Option<crate::models::Bounds> = None;
    for kid in kids.iter().filter(|k| page_of(k) == Some(page)) {
        let Some(r) = kid
            .get_opt(b"Obj")
            .and_then(|o| get_dict(ctx.doc, o))
            .and_then(|d| get_dict_entry(ctx.doc, d, b"Rect"))
            .and_then(|r| get_rect_resolved(ctx.doc, r))
        else {
            continue;
        };
        let b = crate::models::Bounds::new(r[0], r[1], r[2], r[3]);
        bounds = Some(match bounds {
            None => b,
            Some(a) => crate::models::Bounds::new(
                a.left.min(b.left),
                a.bottom.min(b.bottom),
                a.right.max(b.right),
                a.top.max(b.top),
            ),
        });
    }
    Some(Occurrence::at(Some(number), bounds))
}

/// Returns whether a structure element's `/P` chain reaches `/Type /StructTreeRoot`.
fn owner_attached(ctx: &ValidationContext, element: &Dictionary) -> bool {
    let mut current = Some(element);
    let mut seen = std::collections::HashSet::new();
    while let Some(dict) = current {
        if !seen.insert(dict as *const Dictionary) {
            return false;
        }
        let parent = dict.get_opt(b"P").and_then(|p| get_dict(ctx.doc, p));
        match parent {
            Some(p)
                if p.get_opt(b"Type").and_then(|t| t.as_name().ok()) == Some(b"StructTreeRoot") =>
            {
                return true;
            }
            Some(p)
                if matches!(
                    p.get_opt(b"Type").and_then(|t| t.as_name().ok()),
                    None | Some(b"StructElem")
                ) =>
            {
                current = Some(p);
            }
            _ => return false,
        }
    }
    false
}

/// Returns a page's inherited `/CropBox`, falling back to `/MediaBox`.
pub(crate) fn page_crop_box(ctx: &ValidationContext, page_id: lopdf::ObjectId) -> Option<[f64; 4]> {
    let mut current = ctx
        .doc
        .get_object(page_id)
        .ok()
        .and_then(|o| get_dict(ctx.doc, o));
    let mut media = None;
    for _ in 0..64 {
        let Some(dict) = current else { break };
        if let Some(crop) = get_dict_entry(ctx.doc, dict, b"CropBox").and_then(get_rect) {
            return Some(crop);
        }
        if media.is_none() {
            media = get_dict_entry(ctx.doc, dict, b"MediaBox").and_then(get_rect);
        }
        current = dict.get_opt(b"Parent").and_then(|p| get_dict(ctx.doc, p));
    }
    media
}

fn text_entry(ctx: &ValidationContext, dict: &Dictionary, key: &[u8]) -> Option<String> {
    match dict.get(key).ok()? {
        Object::Reference(id) => ctx.doc.get_object(*id).ok().and_then(get_str),
        other => get_str(other),
    }
}
