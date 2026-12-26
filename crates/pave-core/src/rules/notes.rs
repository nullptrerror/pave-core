// Copyright 2026 Matias Miranda Noriega (NullPtrError)
// SPDX-License-Identifier: MPL-2.0

//! Note checks: `note-id` (PDF/UA), `note-label`, and `note-reference` (Quality).

use crate::collector::IssueCollector;
use crate::context::ValidationContext;
use crate::models::{quoted, Bounds};
use crate::pdf_utils::{get_array, get_dict, get_dict_entry, string_key, StringKey};
use crate::rules::destinations::{Destinations, Target};
use crate::rules::readable::Readable;
use crate::structure_model::StructureModel;
use std::collections::{BTreeMap, HashSet};

pub fn check_notes(
    ctx: &ValidationContext,
    model: &StructureModel,
    readable: &Readable,
    collector: &mut IssueCollector,
) {
    if !model
        .elements
        .iter()
        .any(|element| element.mapped == "Note")
    {
        return;
    }
    let doc = model.doc;
    let destinations = Destinations::new(doc, ctx.catalog);
    let mut targets: BTreeMap<u32, Vec<Target>> = BTreeMap::new();
    let pages = ctx.pages.values();
    for page in pages.filter_map(|&page| get_dict(doc, doc.get_object(page).ok()?)) {
        for annotation in ctx.page_annotations(page) {
            let link = get_dict(doc, annotation).and_then(|a| destinations.of_link(model, a));
            if let Some(target) = link.flatten() {
                targets.entry(target.page).or_default().push(target);
            }
        }
    }
    let mut notes: BTreeMap<u32, Vec<(Bounds, usize)>> = BTreeMap::new();
    let mut seen_note_ids: HashSet<StringKey> = HashSet::new();
    for index in 0..model.elements.len() {
        if model.elements[index].mapped != "Note" {
            continue;
        }
        // PDF 2.0 has an own type for notes. `/Ref` connects them, so they need no `/ID`.
        let is_new = model.elements[index].pdf2_type().is_some();
        let id = model
            .dict(index)
            .and_then(|d| get_dict_entry(doc, d, b"ID"))
            .and_then(string_key)
            .filter(|&(length, _)| length > 0);
        if let Some(id) = id {
            collector.record_pass(&["pdfua"]);
            if !seen_note_ids.insert(id) {
                let id = model.text_entry(index, b"ID").unwrap_or_default();
                collector.add_element_issue_with(
                    model,
                    index,
                    "note-id-unique/duplicate",
                    "Two or more notes share the same /ID",
                    "failed",
                    &["pdfua"],
                    format!("The /ID is {}", quoted(&id)),
                );
            }
        } else if !is_new {
            collector.add_element_issue(
                model,
                index,
                "note-id/missing",
                "Note has no /ID",
                "failed",
                &["pdfua"],
            );
        }
        // There is no note if it only has a blank.
        if readable.is_blank(index) {
            continue;
        }
        if has_lbl(model, index) {
            collector.record_pass(&["quality"]);
        } else {
            collector.add_element_issue(
                model,
                index,
                "note-label/missing",
                "Note has no label (Lbl)",
                "warning",
                &["quality"],
            );
        }
        let refers = |note: &lopdf::Dictionary| {
            get_dict_entry(doc, note, b"Ref")
                .and_then(|to| get_array(doc, to))
                .is_some_and(|to| !to.is_empty())
        };
        if is_new && model.dict(index).is_some_and(refers) {
            collector.record_pass(&["quality"]);
            continue;
        }
        let Some(page) = model.first_page(index) else {
            continue;
        };
        let Some(bounds) = model.pages(index).bounds_on(page) else {
            continue;
        };
        notes.entry(page).or_default().push((bounds, index));
    }
    for (page, page_notes) in &notes {
        let page_targets = targets.get(page).map(Vec::as_slice).unwrap_or(&[]);
        for &(bounds, index) in page_notes {
            if page_targets.iter().any(|target| target.is_at(bounds)) {
                collector.record_pass(&["quality"]);
            } else {
                collector.add_element_issue(
                    model,
                    index,
                    "note-reference/none",
                    "No link leads to this note",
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
