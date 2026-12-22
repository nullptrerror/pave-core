// Copyright 2026 Matias Miranda Noriega (NullPtrError)
// SPDX-License-Identifier: MPL-2.0

//! Media clips (ISO 14289-1, 7.18.6.2): a media clip data dictionary needs a content type (`/CT`,
//! Matterhorn 28-014) and alternate text (`/Alt`, Matterhorn 28-015).

use crate::collector::IssueCollector;
use crate::context::ValidationContext;
use crate::models::{Bounds, Occurrence};
use crate::pdf_utils::*;
use lopdf::{Dictionary, Document, Object};
use std::collections::HashSet;

const UA: &[&str] = &["pdfua"];

/// The dictionaries between an annotation and the media it plays (ISO 32000-1, 12.6.4.13 and
/// 13.2).
#[derive(Clone, Copy)]
enum Node {
    Action,
    Rendition,
    Clip,
    /// A node of the name tree that lists the document's renditions.
    RenditionNames,
}

pub fn check_media_clips(ctx: &ValidationContext, collector: &mut IssueCollector) {
    let doc = ctx.doc;
    let mut seen = HashSet::new();
    for (&page_number, &page_id) in &ctx.pages {
        let Some(page) = doc.get_object(page_id).ok().and_then(|o| get_dict(doc, o)) else {
            continue;
        };
        for item in ctx.page_annotations(page).0 {
            let Some(annot) = get_dict(doc, item) else {
                continue;
            };
            let mut stack: Vec<(Node, &Object)> = annot
                .get_opt(b"A")
                .map(|action| (Node::Action, action))
                .into_iter()
                .collect();
            if let Some(events) = get_dict_entry(doc, annot, b"AA").and_then(|a| get_dict(doc, a)) {
                stack.extend(events.iter().map(|(_, action)| (Node::Action, action)));
            }
            let bounds = get_dict_entry(doc, annot, b"Rect")
                .and_then(|r| get_rect_resolved(doc, r))
                .map(|r| Bounds::new(r[0], r[1], r[2], r[3]));
            let at = || Occurrence::at(Some(page_number), bounds);
            judge_clips(doc, stack, &mut seen, &at, collector);
        }
    }
    let names = get_dict_entry(doc, ctx.catalog, b"Names")
        .and_then(|n| get_dict(doc, n))
        .and_then(|n| n.get_opt(b"Renditions"));
    if let Some(names) = names {
        let stack = vec![(Node::RenditionNames, names)];
        judge_clips(doc, stack, &mut seen, &Occurrence::document, collector);
    }
}

/// Judges each media clip data dictionary that `stack` leads to. `seen` holds the dictionaries
/// already visited, so shared clips are judged once and loops end.
fn judge_clips<'a>(
    doc: &'a Document,
    mut stack: Vec<(Node, &'a Object)>,
    seen: &mut HashSet<*const Dictionary>,
    at: &dyn Fn() -> Occurrence,
    collector: &mut IssueCollector,
) {
    while let Some((node, object)) = stack.pop() {
        let Some(dict) = get_dict(doc, object) else {
            // `/Next` holds one action or an array of them.
            if let (Node::Action, Some(actions)) = (node, get_array(doc, object)) {
                stack.extend(
                    actions
                        .iter()
                        .filter(|action| get_dict(doc, action).is_some())
                        .map(|action| (Node::Action, action)),
                );
            }
            continue;
        };
        if !seen.insert(dict) {
            continue;
        }
        let kind = get_dict_entry(doc, dict, b"S").and_then(|s| s.as_name().ok());
        let array = |key: &[u8]| {
            get_dict_entry(doc, dict, key)
                .and_then(|a| get_array(doc, a))
                .into_iter()
                .flatten()
        };
        match (node, kind) {
            (Node::Action, _) => {
                stack.extend(dict.get_opt(b"Next").map(|next| (Node::Action, next)));
                if kind == Some(b"Rendition") {
                    stack.extend(dict.get_opt(b"R").map(|r| (Node::Rendition, r)));
                }
            }
            (Node::Rendition, Some(b"SR")) => {
                stack.extend(array(b"R").map(|r| (Node::Rendition, r)));
            }
            (Node::Rendition, _) => stack.extend(dict.get_opt(b"C").map(|c| (Node::Clip, c))),
            // A media clip section plays part of another clip.
            (Node::Clip, Some(b"MCS")) => {
                stack.extend(dict.get_opt(b"D").map(|d| (Node::Clip, d)));
            }
            (Node::Clip, _) => judge_clip(doc, dict, at, collector),
            (Node::RenditionNames, _) => {
                stack.extend(array(b"Kids").map(|kid| (Node::RenditionNames, kid)));
                stack.extend(
                    array(b"Names")
                        .skip(1)
                        .step_by(2)
                        .map(|r| (Node::Rendition, r)),
                );
            }
        }
    }
}

fn judge_clip(
    doc: &Document,
    clip: &Dictionary,
    at: &dyn Fn() -> Occurrence,
    collector: &mut IssueCollector,
) {
    let has_text = |object: &Object| {
        resolve(doc, object)
            .and_then(get_str)
            .is_some_and(|text| !text.trim().is_empty())
    };
    // The standard asks for the entry, not for a particular value.
    if get_dict_entry(doc, clip, b"CT").is_some_and(|ct| !ct.is_null()) {
        collector.record_pass(UA);
    } else {
        collector.add_issue(
            "media-clip-type/missing",
            "Media clip has no content type (/CT)",
            "failed",
            UA,
            at(),
        );
    }
    // `/Alt` is a multi-language text array: pairs of a language and a text (ISO 32000-1,
    // 14.9.2.4 and Table 274).
    let alt = get_dict_entry(doc, clip, b"Alt").and_then(|a| get_array(doc, a));
    let (finding, caption) = match alt {
        None => ("missing", "Media clip has no alternate text (/Alt)"),
        Some(pairs) if pairs.iter().skip(1).step_by(2).any(has_text) => {
            return collector.record_pass(UA);
        }
        Some(_) => ("blank", "Media clip alternate text (/Alt) is blank"),
    };
    collector.add_issue(
        &format!("media-clip-alt/{finding}"),
        caption,
        "failed",
        UA,
        at(),
    );
}
