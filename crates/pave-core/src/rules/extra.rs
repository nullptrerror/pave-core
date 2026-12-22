// Copyright 2026 Matias Miranda Noriega (NullPtrError)
// SPDX-License-Identifier: MPL-2.0

//! Additional PDF/UA and quality checks: encryption permissions, embedded file
//! specifications, Formula alt text, Note placement, and annotation/field language.

use crate::collector::IssueCollector;
use crate::context::ValidationContext;
use crate::hooks::RulePolicy;
use crate::models::{Bounds, Occurrence};
use crate::pdf_utils::*;
use crate::structure_model::{LogicalParent, StructureModel};
use lopdf::{Dictionary, Object};
use std::collections::HashSet;

const UA_WCAG: &[&str] = &["pdfua", "wcag"];

/// encryption-access (ISO 14289-1, 7.16): revision 2 requires copy permission
/// (bit 5); revision 3+ requires accessibility extraction permission (bit 10).
pub fn check_encryption(doc: &lopdf::Document, collector: &mut IssueCollector) {
    let Some(state) = doc.encryption_state.as_ref() else {
        return;
    };
    let bits = state.permission_bits();
    let allowed = match state.revision() {
        2 => bits & 16 != 0,
        r if r >= 3 => bits & 512 != 0,
        _ => return,
    };
    if allowed {
        collector.record_pass(UA_WCAG);
    } else {
        collector.add_issue(
            "encryption-access/blocked",
            "Security settings keep assistive technology from reading the text",
            "failed",
            UA_WCAG,
            Occurrence::document(),
        );
    }
}

/// embedded-file-name (ISO 14289-1, 7.11): every reachable file specification dictionary
/// containing `/EF` must have a name in both `/F` and `/UF`.
pub fn check_file_specifications(
    doc: &lopdf::Document,
    catalog: &Dictionary,
    unparsable: &std::collections::HashMap<lopdf::ObjectId, String>,
    policy: RulePolicy,
    collector: &mut IssueCollector,
) {
    const CHECK: &str = "embedded-file-name";
    let skip_streams = !policy.walk_stream_dicts_for_fs;
    let strict_abort = !policy.report_extra_defects;
    let mut invalid_types: HashSet<Option<lopdf::ObjectId>> = HashSet::new();
    let mut level: Vec<(Option<lopdf::ObjectId>, &Object)> = Vec::new();
    let mut next: Vec<(Option<lopdf::ObjectId>, &Object)> = Vec::new();
    let dense_limit = (doc.max_id as usize).min(1 << 22);
    let mut seen_gen0: Vec<u64> = vec![0u64; (dense_limit + 64) >> 6];
    let mut seen_other: crate::fasthash::FastSet<lopdf::ObjectId> = Default::default();
    let root_owned = doc
        .trailer
        .get_opt(b"Root")
        .is_none()
        .then(|| Object::Dictionary(catalog.clone()));
    if let Some(r) = doc.trailer.get_opt(b"Root") {
        level.push((None, r));
    } else {
        level.push((None, root_owned.as_ref().unwrap()));
    }
    #[inline]
    fn mark_seen(
        id: lopdf::ObjectId,
        seen_gen0: &mut [u64],
        seen_other: &mut crate::fasthash::FastSet<lopdf::ObjectId>,
    ) -> bool {
        if id.1 == 0 {
            let word = (id.0 as usize) >> 6;
            if word < seen_gen0.len() {
                let bit = 1u64 << (id.0 & 63);
                let slot = &mut seen_gen0[word];
                if *slot & bit != 0 {
                    return false;
                }
                *slot |= bit;
                return true;
            }
        }
        seen_other.insert(id)
    }
    enum Pending<'a> {
        Direct(Option<lopdf::ObjectId>, &'a Object),
        Ref(lopdf::ObjectId),
    }
    let mut pending: Vec<Pending<'_>> = Vec::new();
    #[inline]
    #[allow(clippy::too_many_arguments)]
    fn push_child<'a>(
        doc: &'a lopdf::Document,
        next: &mut Vec<(Option<lopdf::ObjectId>, &'a Object)>,
        pending: &mut Vec<Pending<'a>>,
        pending_refs: &mut usize,
        defer_refs: bool,
        owner: Option<lopdf::ObjectId>,
        obj: &'a Object,
        skip_streams: bool,
        strict_abort: bool,
        seen_gen0: &mut [u64],
        seen_other: &mut crate::fasthash::FastSet<lopdf::ObjectId>,
    ) {
        match obj {
            Object::Reference(id) => {
                if !mark_seen(*id, seen_gen0, seen_other) {
                    return;
                }
                if strict_abort {
                    next.push((owner, obj));
                } else if defer_refs {
                    pending.push(Pending::Ref(*id));
                    *pending_refs += 1;
                } else if let Ok(target) = doc.get_object(*id) {
                    match target {
                        Object::Dictionary(_) | Object::Array(_) => {
                            next.push((Some(*id), target));
                        }
                        Object::Stream(_) if !skip_streams => {
                            next.push((Some(*id), target));
                        }
                        Object::Reference(inner) if mark_seen(*inner, seen_gen0, seen_other) => {
                            next.push((Some(*id), target));
                        }
                        _ => {}
                    }
                }
            }
            Object::Dictionary(_) | Object::Array(_) => {
                if defer_refs {
                    pending.push(Pending::Direct(owner, obj));
                } else {
                    next.push((owner, obj));
                }
            }
            Object::Stream(_) if !skip_streams => {
                if defer_refs {
                    pending.push(Pending::Direct(owner, obj));
                } else {
                    next.push((owner, obj));
                }
            }
            _ => {}
        }
    }
    if let Some(Object::Reference(id)) = level.first().map(|(_, o)| *o) {
        mark_seen(*id, &mut seen_gen0, &mut seen_other);
    }
    while !level.is_empty() {
        next.clear();
        pending.clear();
        let mut pending_refs: usize = 0;
        #[cfg(not(target_arch = "wasm32"))]
        let defer_refs = !strict_abort
            && level
                .iter()
                .map(|(_, item)| match item {
                    Object::Array(a) => a.len(),
                    Object::Dictionary(d) => d.len(),
                    Object::Stream(s) if !skip_streams => s.dict.len(),
                    _ => 0,
                })
                .sum::<usize>()
                >= 2_048;
        #[cfg(target_arch = "wasm32")]
        let defer_refs = false;
        for &(owner, item) in &level {
            match item {
                Object::Array(items) => {
                    for o in items {
                        push_child(
                            doc,
                            &mut next,
                            &mut pending,
                            &mut pending_refs,
                            defer_refs,
                            owner,
                            o,
                            skip_streams,
                            strict_abort,
                            &mut seen_gen0,
                            &mut seen_other,
                        );
                    }
                }
                Object::Stream(_) if skip_streams => {}
                Object::Dictionary(_) | Object::Stream(_) => {
                    let dict = match item {
                        Object::Stream(stream) => &stream.dict,
                        Object::Dictionary(dict) => dict,
                        _ => unreachable!("matched above"),
                    };
                    if let Some(kind) = dict.get_opt(b"Type") {
                        let resolved = match kind {
                            Object::Reference(_) => match doc.dereference(kind) {
                                Ok((_, k)) => k,
                                Err(_) => continue,
                            },
                            other => other,
                        };
                        let Ok(name) = resolved.as_name() else {
                            if strict_abort {
                                return collector.terminate(
                                    CHECK,
                                    "Dictionary /Type entry is not a PDF name.",
                                    &["pdfua"],
                                    Occurrence::document(),
                                    usize::MAX,
                                );
                            }
                            if invalid_types.insert(owner) {
                                let place = owner
                                    .map_or(String::new(), |(n, g)| format!(" of object {n} {g}"));
                                collector.add_issue(
                                    "file-syntax/type-entry",
                                    &format!(
                                        "Dictionary{place} whose /Type is no name (ISO 32000-1, 7.3.7)"
                                    ),
                                    "failed",
                                    UA_WCAG,
                                    Occurrence::document(),
                                );
                            }
                            for (_, v) in dict.iter() {
                                push_child(
                                    doc,
                                    &mut next,
                                    &mut pending,
                                    &mut pending_refs,
                                    defer_refs,
                                    owner,
                                    v,
                                    skip_streams,
                                    strict_abort,
                                    &mut seen_gen0,
                                    &mut seen_other,
                                );
                            }
                            continue;
                        };
                        if name == b"Filespec" && dict.has(b"EF") {
                            let blank = |key: &[u8]| {
                                get_dict_entry(doc, dict, key)
                                    .and_then(get_str)
                                    .is_none_or(|name| name.trim().is_empty())
                            };
                            let finding = if !dict.has(b"UF") || !dict.has(b"F") {
                                Some(("missing", "Embedded file lacks a file name in /F or /UF"))
                            } else if blank(b"UF") || blank(b"F") {
                                Some(("blank", "Embedded file name in /F or /UF is blank"))
                            } else {
                                None
                            };
                            if let Some((finding, caption)) = finding {
                                collector.add_issue(
                                    &format!("{CHECK}/{finding}"),
                                    caption,
                                    "failed",
                                    &["pdfua"],
                                    Occurrence::document(),
                                );
                            } else {
                                collector.record_pass(&["pdfua"]);
                            }
                        }
                    }
                    for (_, v) in dict.iter() {
                        push_child(
                            doc,
                            &mut next,
                            &mut pending,
                            &mut pending_refs,
                            defer_refs,
                            owner,
                            v,
                            skip_streams,
                            strict_abort,
                            &mut seen_gen0,
                            &mut seen_other,
                        );
                    }
                }
                Object::Reference(id) => {
                    if let Some(message) = unparsable.get(id).filter(|_| strict_abort) {
                        return collector.terminate(
                            CHECK,
                            message,
                            &["pdfua"],
                            Occurrence::document(),
                            usize::MAX,
                        );
                    }
                    if let Ok(target) = doc.get_object(*id) {
                        if strict_abort && matches!(target, Object::Stream(s) if s.lone_cr_eol) {
                            return collector.terminate(
                                CHECK,
                                "missing line feed after stream keyword",
                                &["pdfua"],
                                Occurrence::document(),
                                usize::MAX,
                            );
                        }
                        match target {
                            Object::Dictionary(_) | Object::Array(_) => {
                                next.push((Some(*id), target));
                            }
                            Object::Stream(_) if !skip_streams => {
                                next.push((Some(*id), target));
                            }
                            Object::Reference(inner)
                                if mark_seen(*inner, &mut seen_gen0, &mut seen_other) =>
                            {
                                next.push((Some(*id), target));
                            }
                            _ => {}
                        }
                    }
                }
                _ => {}
            }
        }
        if !pending.is_empty() {
            #[cfg(not(target_arch = "wasm32"))]
            let resolved_parallel = if pending_refs >= 16_384 {
                let workers = std::thread::available_parallelism()
                    .map_or(1, usize::from)
                    .min(12);
                if workers >= 2 {
                    enum Resolved<'a> {
                        Node(Option<lopdf::ObjectId>, &'a Object),
                        IndirectRef(lopdf::ObjectId, lopdf::ObjectId, &'a Object),
                    }
                    let chunk_len = pending.len().div_ceil(workers);
                    let chunks: Vec<Vec<Resolved<'_>>> = std::thread::scope(|scope| {
                        let handles: Vec<_> = pending
                            .chunks(chunk_len)
                            .map(|slice| {
                                scope.spawn(move || {
                                    let mut out = Vec::new();
                                    for item in slice {
                                        match *item {
                                            Pending::Direct(o, obj) => {
                                                out.push(Resolved::Node(o, obj));
                                            }
                                            Pending::Ref(id) => {
                                                if let Ok(target) = doc.get_object(id) {
                                                    match target {
                                                        Object::Dictionary(_)
                                                        | Object::Array(_) => {
                                                            out.push(Resolved::Node(
                                                                Some(id),
                                                                target,
                                                            ));
                                                        }
                                                        Object::Stream(_) if !skip_streams => {
                                                            out.push(Resolved::Node(
                                                                Some(id),
                                                                target,
                                                            ));
                                                        }
                                                        Object::Reference(inner) => {
                                                            out.push(Resolved::IndirectRef(
                                                                id, *inner, target,
                                                            ));
                                                        }
                                                        _ => {}
                                                    }
                                                }
                                            }
                                        }
                                    }
                                    out
                                })
                            })
                            .collect();
                        handles
                            .into_iter()
                            .map(|h| h.join().unwrap_or_else(|p| std::panic::resume_unwind(p)))
                            .collect()
                    });
                    for chunk in chunks {
                        for item in chunk {
                            match item {
                                Resolved::Node(o, obj) => next.push((o, obj)),
                                Resolved::IndirectRef(id, inner, target) => {
                                    if mark_seen(inner, &mut seen_gen0, &mut seen_other) {
                                        next.push((Some(id), target));
                                    }
                                }
                            }
                        }
                    }
                    true
                } else {
                    false
                }
            } else {
                false
            };
            #[cfg(target_arch = "wasm32")]
            let resolved_parallel = false;
            if !resolved_parallel {
                for item in &pending {
                    match *item {
                        Pending::Direct(o, obj) => next.push((o, obj)),
                        Pending::Ref(id) => {
                            if let Ok(target) = doc.get_object(id) {
                                match target {
                                    Object::Dictionary(_) | Object::Array(_) => {
                                        next.push((Some(id), target));
                                    }
                                    Object::Stream(_) if !skip_streams => {
                                        next.push((Some(id), target));
                                    }
                                    Object::Reference(inner)
                                        if mark_seen(*inner, &mut seen_gen0, &mut seen_other) =>
                                    {
                                        next.push((Some(id), target));
                                    }
                                    _ => {}
                                }
                            }
                        }
                    }
                }
            }
        }
        std::mem::swap(&mut level, &mut next);
    }
}

/// Returns whether `element` or one of its `/P` ancestors carries a text string `key`.
fn chain_has(doc: &lopdf::Document, element: &Dictionary, key: &[u8]) -> bool {
    let mut current = Some(element);
    for _ in 0..256 {
        let Some(dict) = current else { return false };
        if dict.get_opt(b"Type").and_then(|t| t.as_name().ok()) == Some(b"StructTreeRoot") {
            return false;
        }
        if get_dict_entry(doc, dict, key).and_then(get_str).is_some() {
            return true;
        }
        current = dict.get_opt(b"P").and_then(|p| get_dict(doc, p));
    }
    false
}

/// formula-alt and note-in-paragraph, per structure element.
pub fn check_element_extras(model: &StructureModel, collector: &mut IssueCollector) {
    for index in 0..model.elements.len() {
        if model.visits(index) == 0 {
            continue;
        }
        match model.elements[index].mapped.as_str() {
            "Formula" => {
                let alt = model
                    .text_entry(index, b"Alt")
                    .is_some_and(|a| !a.chars().all(char::is_whitespace));
                if model.text_entry(index, b"ActualText").is_some() || alt {
                    collector.record_pass(UA_WCAG);
                } else {
                    collector.add_element_issue(
                        model,
                        index,
                        "formula-alt/missing",
                        "Formula has no alternative text",
                        "failed",
                        UA_WCAG,
                    );
                }
            }
            "Note" => {
                if matches!(model.logical_parent(index), LogicalParent::Element(Some(ref role), _) if role == "P")
                {
                    collector.add_element_issue(
                        model,
                        index,
                        "note-in-paragraph/nested",
                        "Note is nested inside a paragraph",
                        "warning",
                        &["quality"],
                    );
                }
            }
            _ => {}
        }
    }
}

/// annotation-language: non-blank `/Contents` on visible on-page annotations need a
/// determinable language via catalog `/Lang` or the owning element's `/P` chain.
pub fn check_contents_language(ctx: &ValidationContext, collector: &mut IssueCollector) {
    let doc = ctx.doc;
    let document_lang = get_dict_entry(doc, ctx.catalog, b"Lang")
        .and_then(get_str)
        .is_some();
    for (&page_number, &page_id) in &ctx.pages {
        let Some(page) = doc.get_object(page_id).ok().and_then(|o| get_dict(doc, o)) else {
            continue;
        };
        for item in ctx.page_annotations(page).0 {
            let Some(annot) = get_dict(doc, item) else {
                continue;
            };
            let contents = get_dict_entry(doc, annot, b"Contents").and_then(get_str);
            let rect = get_dict_entry(doc, annot, b"Rect").and_then(|r| get_rect_resolved(doc, r));
            if contents.is_none_or(|c| c.chars().all(char::is_whitespace))
                || !crate::rules::annotations::shown_on_page(ctx, annot, page_id)
            {
                continue;
            }
            let Some(owner) = annot
                .get_opt(b"StructParent")
                .and_then(|o| o.as_i64().ok())
                .and_then(|key| ctx.parent_tree_get(key).ok().flatten())
                .and_then(|entry| get_dict(doc, entry))
            else {
                continue;
            };
            if chain_has(doc, owner, b"ActualText") {
                continue;
            }
            if document_lang || chain_has(doc, owner, b"Lang") {
                collector.record_pass(UA_WCAG);
            } else {
                collector.add_issue(
                    "annotation-language/undetermined",
                    "Language of the annotation description (/Contents) is not declared",
                    "failed",
                    UA_WCAG,
                    Occurrence::at(
                        Some(page_number),
                        rect.map(|r| Bounds::new(r[0], r[1], r[2], r[3])),
                    ),
                );
            }
        }
    }
}

/// field-name-language: terminal form fields whose widgets have a structure owner require
/// catalog `/Lang` or `/Lang` on the owner's `/P` chain.
pub fn tu_language(
    ctx: &ValidationContext,
    model: &StructureModel,
    owner: Option<(usize, &Dictionary)>,
    collector: &mut IssueCollector,
) {
    let Some((index, element)) = owner else {
        return;
    };
    let document_lang = get_dict_entry(ctx.doc, ctx.catalog, b"Lang")
        .and_then(get_str)
        .is_some();
    if document_lang || chain_has(ctx.doc, element, b"Lang") {
        collector.record_pass(UA_WCAG);
    } else if collector.reaches("field-name-language", index) {
        collector.add_issue(
            "field-name-language/undetermined",
            "Language of the form field description (/TU) is not declared",
            "failed",
            UA_WCAG,
            model.named(index, model.field_location(index)),
        );
    }
}
