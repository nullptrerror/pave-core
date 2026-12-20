// Copyright 2026 Matias Miranda Noriega (NullPtrError)
// SPDX-License-Identifier: MPL-2.0

//! Note checks: `NoteTagHasID` (PDF/UA), `NoteContainsLink`, and `NoteHasReferringLinkOnPage` (Quality).

use crate::collector::IssueCollector;
use crate::pdf_utils::{get_dict, get_dict_entry, get_name_string};
use crate::rules::toci::{
    destination_point, link_destination_object, resolve_destination, Destination,
};
use crate::structure_model::{ContentRef, StructureModel};
use std::collections::{BTreeMap, HashSet};

/// Strict positive-area rectangle overlap test.
fn overlaps(a: (f64, f64, f64, f64), b: (f64, f64, f64, f64)) -> bool {
    a.2 > b.0 && a.0 < b.2 && a.3 > b.1 && a.1 < b.3
}

pub fn check_notes(
    model: &StructureModel,
    catalog: &lopdf::Dictionary,
    collector: &mut IssueCollector,
) {
    const REFERRED: &str = "NoteHasReferringLinkOnPage";
    let doc = model.doc;
    type Rect = (f64, f64, f64, f64);
    let mut targets: BTreeMap<u32, Vec<Rect>> = BTreeMap::new();
    let mut notes: BTreeMap<u32, Vec<(Rect, usize)>> = BTreeMap::new();
    let mut seen_note_ids: HashSet<Vec<u8>> = HashSet::new();
    for index in 0..model.elements.len() {
        if model.visits(index) == 0 {
            continue;
        }
        match model.elements[index].mapped.as_str() {
            "Link" => {
                if collector.reaches(REFERRED, index) && !collector.is_terminated(REFERRED) {
                    model.at(index, REFERRED);
                    if let Err(message) = model.materialize(index) {
                        collector.terminate_at_element(
                            model,
                            REFERRED,
                            message,
                            &["quality"],
                            index,
                        );
                    }
                }
                let Some(annot) = model.elements[index]
                    .content
                    .iter()
                    .find_map(|c| match c {
                        ContentRef::Objr { object, .. } => Some(*object),
                        _ => None,
                    })
                    .and_then(|id| doc.get_object(id).ok())
                    .and_then(|o| get_dict(doc, o))
                else {
                    continue;
                };
                if get_dict_entry(doc, annot, b"Subtype")
                    .and_then(get_name_string)
                    .as_deref()
                    != Some("Link")
                {
                    continue;
                }
                let Some(destination) = link_destination_object(doc, annot) else {
                    continue;
                };
                let Destination::Explicit(explicit) =
                    resolve_destination(doc, catalog, destination)
                else {
                    continue;
                };
                if let Ok(Some((page, top, left))) = destination_point(model, explicit) {
                    targets.entry(page).or_default().push((
                        left - 4.0,
                        top - 4.0,
                        left + 4.0,
                        top + 4.0,
                    ));
                }
            }
            "Note" => {
                let id_bytes = model
                    .dict(index)
                    .and_then(|d| get_dict_entry(doc, d, b"ID"))
                    .and_then(|i| i.as_str().ok())
                    .filter(|s| !s.is_empty());
                if let Some(bytes) = id_bytes {
                    collector.record_pass(&["pdfua"]);
                    if !seen_note_ids.insert(bytes.to_vec()) {
                        collector.add_element_issue(
                            model,
                            index,
                            "NoteTagHasUniqueID-IdNotUnique",
                            "ID entry in \"Note\" structure element is not unique",
                            "failed",
                            &["pdfua", "wcag"],
                        );
                    }
                } else {
                    collector.add_element_issue(
                        model,
                        index,
                        "NoteTagHasID-NoID",
                        "ID missing in \"Note\" structure element",
                        "failed",
                        &["pdfua"],
                    );
                }
                if has_lbl(model, index) {
                    collector.record_pass(&["quality"]);
                } else {
                    collector.add_element_issue(
                        model,
                        index,
                        "NoteContainsLink-NoteMissingLbl",
                        "\"Note\" element does not contain a \"Lbl\" element",
                        "warning",
                        &["quality"],
                    );
                }
                if !collector.visit_subtree(model, index, REFERRED, &["quality"]) {
                    continue;
                }
                let Some(page) = crate::rules::text::first_page(model, index, false)
                    .ok()
                    .flatten()
                else {
                    continue;
                };
                let Some(bounds) = model.pages(index).get(&page).copied().flatten() else {
                    continue;
                };
                let rect = (
                    bounds.left.min(bounds.right),
                    bounds.bottom.min(bounds.top),
                    bounds.left.max(bounds.right),
                    bounds.bottom.max(bounds.top),
                );
                notes.entry(page).or_default().push((rect, index));
            }
            _ => {}
        }
    }
    if collector.is_terminated(REFERRED) {
        return;
    }
    for (page, page_notes) in &notes {
        let page_targets = targets.get(page).map(Vec::as_slice).unwrap_or(&[]);
        for &(rect, index) in page_notes {
            if page_targets.iter().any(|&t| overlaps(rect, t)) {
                collector.record_pass(&["quality"]);
            } else {
                collector.add_element_issue(
                    model,
                    index,
                    "NoteHasReferringLinkOnPage-NotReferenced",
                    "\"Note\" element is not referenced by a \"Link\" element",
                    "warning",
                    &["quality"],
                );
            }
        }
    }
}

fn has_lbl(model: &StructureModel, index: usize) -> bool {
    model.elements[index].children.iter().any(|&child| {
        let role = model.elements[child].mapped.as_str();
        crate::rules::document::STANDARD_TYPES.contains(&role)
            && (role == "Lbl" || has_lbl(model, child))
    })
}
