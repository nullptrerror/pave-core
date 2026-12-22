// Copyright 2026 Matias Miranda Noriega (NullPtrError)
// SPDX-License-Identifier: MPL-2.0

//! Checks on painted text and marked-content geometry: Unicode mapping, natural language,
//! whitespace-only tags, untagged links, marked-content placement, and WCAG 2.x luminance math.

use crate::collector::IssueCollector;
use crate::content_model::{union, union_all, Leaf, LeafKind, PageContent};
use crate::fasthash::FastMap;
use crate::models::{Bounds, Occurrence};
use crate::structure_model::{ContentRef, Kid, StructureModel};
use crate::text::Glyph;
use std::collections::HashSet;

const UA_WCAG: &[&str] = &["pdfua", "wcag"];

/// Returns whether a `/Lang` value names a real language (treating empty and `"x-none"` as absent).
pub fn is_language(lang: &str) -> bool {
    let lang = lang.trim();
    !lang.is_empty() && !lang.eq_ignore_ascii_case("x-none")
}

#[derive(Clone, Copy)]
struct OwnerScope {
    attached: bool,
    actual_text: bool,
    lang: bool,
    element_actual_text: bool,
}

fn owner_scope(
    model: &StructureModel,
    owner: &str,
    need_lang: bool,
    actual_memo: &mut [Option<bool>],
) -> OwnerScope {
    let attached = model.owner_attached(owner);
    let element_actual_text = model.index_of(owner).is_some_and(|e| {
        fn has_actual(model: &StructureModel, i: usize, memo: &mut [Option<bool>]) -> bool {
            if let Some(v) = memo[i] {
                return v;
            }
            let v = model.has_text_entry(i, b"ActualText")
                || model.elements[i]
                    .parent
                    .is_some_and(|p| has_actual(model, p, memo));
            memo[i] = Some(v);
            v
        }
        has_actual(model, e, actual_memo)
    });
    OwnerScope {
        attached,
        actual_text: attached && model.owner_chain_has(owner, b"ActualText"),
        lang: need_lang && attached && model.owner_chain_has(owner, b"Lang"),
        element_actual_text,
    }
}

fn mark_scope_of<'p>(
    marks: &'p [crate::content_model::Mark],
    key: &[u8],
    scope: &mut impl FnMut(&'p str) -> OwnerScope,
) -> bool {
    marks.iter().any(|m| {
        let owned = m
            .owner
            .as_deref()
            .filter(|_| m.mcid.is_some())
            .map(&mut *scope)
            .filter(|o| o.attached);
        let own = if key == b"ActualText" {
            m.actual_text.is_some()
        } else {
            m.lang.is_some() && owned.is_none()
        };
        (own && m.tag == "Span")
            || owned.is_some_and(|o| {
                if key == b"ActualText" {
                    o.actual_text
                } else {
                    o.lang
                }
            })
    })
}

/// Whether `text` holds a value that stands for no character: U+0000, U+FEFF, or U+FFFE.
fn has_invalid_value(text: &str) -> bool {
    // The UTF-8 forms of U+FEFF and U+FFFE start with 0xEF, so most text needs no second look.
    text.bytes().any(|b| matches!(b, 0 | 0xEF)) && text.contains(['\0', '\u{FEFF}', '\u{FFFE}'])
}

/// unicode-mapping (ISO 14289-1, 7.21.7): judges one painted string. Returns whether it passes.
/// `/ActualText` gives readers other text, so it makes up for a missing value. An invalid value
/// still breaks PDF/UA-1, which has no such exception.
fn check_mapping(
    leaf: &Leaf,
    glyphs: &[Glyph],
    actual_text: bool,
    fail_empty_composite: bool,
    at: impl Fn() -> Occurrence,
    collector: &mut IssueCollector,
) -> bool {
    let unmapped = if !glyphs.is_empty() {
        !glyphs.iter().all(|g| g.text.is_some())
    } else if leaf.font["subtype"].as_str() == Some("Type0") {
        !leaf.to_unicode && fail_empty_composite
    } else {
        return false;
    };
    let (finding, caption, standards) = if unmapped && !actual_text {
        (
            "unmapped",
            "Text uses characters with no Unicode value, so it cannot be read aloud or searched",
            UA_WCAG,
        )
    } else if leaf.to_unicode
        && glyphs
            .iter()
            .filter_map(|g| g.text.as_deref())
            .any(has_invalid_value)
    {
        (
            "invalid",
            "Text maps to a Unicode value that stands for no character (U+0000, U+FEFF, or U+FFFE)",
            if actual_text { &["pdfua"] } else { UA_WCAG },
        )
    } else {
        return true;
    };
    collector.add_issue(
        &format!("unicode-mapping/{finding}"),
        caption,
        "failed",
        standards,
        at(),
    );
    false
}

#[cfg(not(target_arch = "wasm32"))]
fn check_text_leaf_slice(
    page_number: u32,
    leaves: &[Leaf],
    owners: &crate::fasthash::FastMap<&str, OwnerScope>,
    has_doc_lang: bool,
    fail_empty_composite: bool,
    collector: &mut IssueCollector,
) {
    let mut last_marks: Option<(usize, bool, bool, bool)> = None;
    let default_scope = OwnerScope {
        attached: false,
        actual_text: false,
        lang: false,
        element_actual_text: false,
    };
    let mut scope_lookup = |owner: &str| owners.get(owner).copied().unwrap_or(default_scope);
    let mut page_passes: usize = 0;
    for leaf in leaves.iter().filter(|l| l.kind == LeafKind::Text) {
        let ptr = std::sync::Arc::as_ptr(&leaf.marks) as *const () as usize;
        let (no_actual_scope, has_lang, actual_text) = match last_marks {
            Some((cached_ptr, a, b, c)) if cached_ptr == ptr => (a, b, c),
            _ => {
                let no_actual_scope = !mark_scope_of(&leaf.marks, b"ActualText", &mut scope_lookup);
                let has_lang =
                    has_doc_lang || mark_scope_of(&leaf.marks, b"Lang", &mut scope_lookup);
                let actual_text = leaf.marks.iter().any(|m| m.actual_text.is_some())
                    || leaf
                        .mcid_mark()
                        .and_then(|m| m.owner.as_deref())
                        .is_some_and(|owner| scope_lookup(owner).element_actual_text);
                last_marks = Some((ptr, no_actual_scope, has_lang, actual_text));
                (no_actual_scope, has_lang, actual_text)
            }
        };
        for i in 0..leaf.rects.len() {
            let glyphs = leaf.strings.get(i);
            if let Some(glyphs) = glyphs.as_ref() {
                let at = || Occurrence::at(Some(page_number), leaf.reported(i));
                page_passes += usize::from(check_mapping(
                    leaf,
                    glyphs,
                    actual_text,
                    fail_empty_composite,
                    at,
                    collector,
                ));
            }
            if !no_actual_scope || glyphs.is_none() {
                continue;
            }
            if has_lang {
                page_passes += 1;
            } else {
                collector.add_issue(
                    "text-language/undetermined",
                    "Language of this text is not declared",
                    "failed",
                    UA_WCAG,
                    Occurrence::at(Some(page_number), leaf.reported(i)),
                );
            }
        }
    }
    collector.record_passes(UA_WCAG, page_passes);
}

pub fn check_text(
    model: &StructureModel,
    pages: &[PageContent],
    document_lang: Option<&str>,
    collector: &mut IssueCollector,
) {
    let fail_empty_composite = model
        .hooks
        .rule_policy()
        .fail_empty_composite_without_tounicode;
    let need_lang = document_lang.is_none();
    let cut_mappable = collector.content_cutoff_for("unicode-mapping");
    let cut_lang = collector.content_cutoff_for("text-language");

    #[cfg(not(target_arch = "wasm32"))]
    if cut_mappable.is_none() && cut_lang.is_none() && pages.len() >= 2 {
        let workers = std::thread::available_parallelism()
            .map_or(1, usize::from)
            .saturating_sub(2)
            .clamp(1, 8);
        let text_counts: Vec<usize> = pages
            .iter()
            .map(|p| p.leaves.iter().filter(|l| l.kind == LeafKind::Text).count())
            .collect();
        let total_text: usize = text_counts.iter().sum();
        if workers >= 2 && total_text >= 24_576 {
            let mut actual_memo = vec![None; model.elements.len()];
            let mut owners: crate::fasthash::FastMap<&str, OwnerScope> = Default::default();
            let mut last_ptr: Option<usize> = None;
            for page in pages {
                for leaf in page.leaves.iter().filter(|l| l.kind == LeafKind::Text) {
                    if leaf.marks.is_empty() {
                        continue;
                    }
                    let ptr = std::sync::Arc::as_ptr(&leaf.marks) as *const () as usize;
                    if last_ptr == Some(ptr) {
                        continue;
                    }
                    last_ptr = Some(ptr);
                    for m in leaf.marks.iter() {
                        if m.mcid.is_some() {
                            if let Some(owner) = m.owner.as_deref() {
                                owners.entry(owner).or_insert_with(|| {
                                    owner_scope(model, owner, need_lang, &mut actual_memo)
                                });
                            }
                        }
                    }
                }
            }
            let total_weight: usize = text_counts.iter().map(|&c| c + 16).sum();
            let target = total_weight.div_ceil(workers);
            let mut slices: Vec<&[PageContent]> = Vec::with_capacity(workers);
            let mut run_start = 0usize;
            let mut acc = 0usize;
            for (i, &c) in text_counts.iter().enumerate() {
                acc += c + 16;
                if acc >= target && i + 1 < pages.len() {
                    slices.push(&pages[run_start..=i]);
                    run_start = i + 1;
                    acc = 0;
                }
            }
            if run_start < pages.len() {
                slices.push(&pages[run_start..]);
            }
            if slices.len() >= 2 {
                let owners_ref = &owners;
                let has_doc_lang = document_lang.is_some();
                let n_tasks = slices.len();
                let active_workers = workers.min(n_tasks);
                let next_task = std::sync::atomic::AtomicUsize::new(0);
                let slices_ref = &slices;
                let next_ref = &next_task;
                let mut results: Vec<Option<IssueCollector>> = (0..n_tasks).map(|_| None).collect();
                let partial_lists: Vec<Vec<(usize, IssueCollector)>> =
                    std::thread::scope(|scope| {
                        let handles: Vec<_> = (0..active_workers)
                            .map(|_| {
                                scope.spawn(move || {
                                    let mut mine = Vec::new();
                                    loop {
                                        let idx = next_ref
                                            .fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                                        if idx >= n_tasks {
                                            break;
                                        }
                                        let mut c = IssueCollector::new();
                                        for page in slices_ref[idx] {
                                            check_text_leaf_slice(
                                                page.page_number,
                                                &page.leaves,
                                                owners_ref,
                                                has_doc_lang,
                                                fail_empty_composite,
                                                &mut c,
                                            );
                                        }
                                        mine.push((idx, c));
                                    }
                                    mine
                                })
                            })
                            .collect();
                        handles
                            .into_iter()
                            .map(|h| h.join().unwrap_or_else(|p| std::panic::resume_unwind(p)))
                            .collect()
                    });
                for list in partial_lists {
                    for (idx, c) in list {
                        results[idx] = Some(c);
                    }
                }
                for partial in results.into_iter().flatten() {
                    collector.merge_from(partial);
                }
                return;
            }
        }
    }

    let mut actual_memo = vec![None; model.elements.len()];
    let mut owners: crate::fasthash::FastMap<&str, OwnerScope> = Default::default();
    let mut scope = |owner| {
        *owners
            .entry(owner)
            .or_insert_with(|| owner_scope(model, owner, need_lang, &mut actual_memo))
    };
    let mut last_marks: Option<(usize, bool, bool, bool)> = None;
    for page in pages {
        let mut page_passes: usize = 0;
        for (index, leaf) in page
            .leaves
            .iter()
            .enumerate()
            .filter(|(_, l)| l.kind == LeafKind::Text)
        {
            let mappable = cut_mappable.is_none_or(|cut| (page.page_number, index) < cut);
            let language = cut_lang.is_none_or(|cut| (page.page_number, index) < cut);
            if !mappable && !language {
                collector.record_passes(UA_WCAG, page_passes);
                return;
            }
            let ptr = std::sync::Arc::as_ptr(&leaf.marks) as *const () as usize;
            let (no_actual_scope, has_lang, actual_text) = match last_marks {
                Some((cached_ptr, a, b, c)) if cached_ptr == ptr => (a, b, c),
                _ => {
                    let no_actual_scope = !mark_scope_of(&leaf.marks, b"ActualText", &mut scope);
                    let has_lang =
                        document_lang.is_some() || mark_scope_of(&leaf.marks, b"Lang", &mut scope);
                    let actual_text = leaf.marks.iter().any(|m| m.actual_text.is_some())
                        || leaf
                            .mcid_mark()
                            .and_then(|m| m.owner.as_deref())
                            .is_some_and(|owner| scope(owner).element_actual_text);
                    last_marks = Some((ptr, no_actual_scope, has_lang, actual_text));
                    (no_actual_scope, has_lang, actual_text)
                }
            };
            let language = language && no_actual_scope;
            for i in 0..leaf.rects.len() {
                let glyphs = leaf.strings.get(i);
                if let Some(glyphs) = glyphs.as_ref().filter(|_| mappable) {
                    let at = || Occurrence::at(Some(page.page_number), leaf.reported(i));
                    page_passes += usize::from(check_mapping(
                        leaf,
                        glyphs,
                        actual_text,
                        fail_empty_composite,
                        at,
                        collector,
                    ));
                }
                if !language || glyphs.is_none() {
                    continue;
                }
                if has_lang {
                    page_passes += 1;
                } else {
                    collector.add_issue(
                        "text-language/undetermined",
                        "Language of this text is not declared",
                        "failed",
                        UA_WCAG,
                        Occurrence::at(Some(page.page_number), leaf.reported(i)),
                    );
                }
            }
        }
        collector.record_passes(UA_WCAG, page_passes);
    }
}

/// Concatenated text of an element's own marked-content sequences, whether non-text leaves
/// appear, and total glyph count.
pub fn own_text(
    model: &StructureModel,
    index: usize,
    pages: &[PageContent],
) -> (String, bool, usize) {
    let mut text = String::new();
    let mut other = false;
    let mut glyphs = 0;
    for content in &model.elements[index].content {
        let ContentRef::Mcid {
            page: Some(page),
            stream,
            mcid,
            ..
        } = content
        else {
            continue;
        };
        let Some(pc) = (*page as usize)
            .checked_sub(1)
            .and_then(|i| pages.get(i))
            .filter(|p| p.page_number == *page)
            .or_else(|| pages.iter().find(|p| p.page_number == *page))
        else {
            continue;
        };
        let key = (stream.map(|(n, g)| format!("{n}:{g}")), *mcid);
        for &i in pc.sequences.get(&key).into_iter().flatten() {
            let leaf = &pc.leaves[i];
            match leaf.kind {
                LeafKind::Text => {
                    for g in leaf.strings.items() {
                        glyphs += 1;
                        text.push_str(g.text.as_deref().unwrap_or("\u{FFFD}"));
                    }
                }
                LeafKind::Form => {}
                _ => other = true,
            }
        }
    }
    (text, other, glyphs)
}

const WHITESPACE_ROLES: &[&str] = &[
    "H",
    "H1",
    "H2",
    "H3",
    "H4",
    "H5",
    "H6",
    "P",
    "Lbl",
    "Quote",
    "Note",
    "Reference",
    "BibEntry",
    "Code",
    "Annot",
    "L",
    "Table",
    "Caption",
    "BlockQuote",
];

/// The closest element around each element that `blank-element` checks, or the table cell.
fn enclosing(model: &StructureModel) -> Vec<Option<usize>> {
    let mut enclosing = vec![None; model.elements.len()];
    for (index, element) in model.elements.iter().enumerate() {
        let mapped = element.mapped.as_str();
        let own = WHITESPACE_ROLES.contains(&mapped) || matches!(mapped, "TD" | "TH");
        let around = if own { Some(index) } else { enclosing[index] };
        for kid in model.kid_elements(index) {
            enclosing[kid] = enclosing[kid].or(around);
        }
    }
    enclosing
}

/// `blank-element` (Quality): warns on text-bearing structure elements
/// whose content consists solely of whitespace. An empty table cell is no fault, whatever it
/// holds, and the elements in a blank element are not reported as well.
pub fn check_whitespace_tags(
    model: &StructureModel,
    pages: &[PageContent],
    collector: &mut IssueCollector,
) {
    const CHECK: &str = "blank-element";
    let blank_when_no_page = model.hooks.rule_policy().blank_when_no_page;
    let mut around: Option<Vec<Option<usize>>> = None;
    let mut blank_around: FastMap<usize, bool> = Default::default();
    let page_has_replacements: Vec<bool> = pages
        .iter()
        .map(|p| p.marked.iter().any(|r| !r["marks"].is_null()))
        .collect();
    for index in 0..model.elements.len() {
        if !WHITESPACE_ROLES.contains(&model.elements[index].mapped.as_str())
            || !model.is_reached(index)
        {
            continue;
        }
        if !collector.reaches(CHECK, index) {
            return;
        }
        let walked = if collector.is_terminated(CHECK) {
            Ok((first_page(model, index, false).ok().flatten(), None))
        } else {
            model.at(index, CHECK);
            first_page(model, index, true)
                .map_err(Stop::Kids)
                .and_then(|page| {
                    Ok((
                        page,
                        page.map(|p| {
                            let only = blank_when_no_page.then_some(p);
                            blank_element(model, index, only, pages, &page_has_replacements, true)
                        })
                        .transpose()?,
                    ))
                })
        };
        let (page, blank) = match walked {
            Ok(result) => result,
            Err(Stop::Kids(message)) | Err(Stop::Decode(message)) => {
                collector.terminate_at_element(model, CHECK, message, &["quality"], index);
                return;
            }
            Err(Stop::Invalid(message)) => {
                collector.content_stream_invalid(CHECK, &message, &["quality"]);
                continue;
            }
        };
        let blank = match (page, blank) {
            (None, _) => {
                blank_when_no_page
                    || blank_element(model, index, None, pages, &page_has_replacements, false)
                        .unwrap_or(true)
            }
            (Some(page), None) => {
                let only = blank_when_no_page.then_some(page);
                blank_element(model, index, only, pages, &page_has_replacements, false)
                    .unwrap_or(false)
            }
            (Some(_), Some(blank)) => blank,
        };
        let mut in_blank = || {
            let around = around.get_or_insert_with(|| enclosing(model))[index];
            around.is_some_and(|around| {
                *blank_around.entry(around).or_insert_with(|| {
                    blank_element(model, around, None, pages, &page_has_replacements, false)
                        .unwrap_or(false)
                })
            })
        };
        if !blank || (!blank_when_no_page && in_blank()) {
            collector.record_pass(&["quality"]);
            continue;
        }
        if page.is_some() && !collector.is_terminated(CHECK) && model.bounds_walk_throws(index) {
            collector.terminate_at_element(
                model,
                CHECK,
                crate::structure_model::NULL_REFERENCE,
                &["quality"],
                index,
            );
            return;
        }
        match page {
            Some(page) if model.location(index).page_number.is_none() => collector.add_issue(
                "blank-element/whitespace",
                "Structure element holds nothing but whitespace",
                "warning",
                &["quality"],
                model.named(index, Occurrence::page(page)),
            ),
            Some(_) => collector.add_element_issue(
                model,
                index,
                "blank-element/whitespace",
                "Structure element holds nothing but whitespace",
                "warning",
                &["quality"],
            ),
            None => report_approximately(model, index, collector),
        }
    }
}

/// First page reachable by walking an element's kids in document order.
pub fn first_page(
    model: &StructureModel,
    index: usize,
    build: bool,
) -> Result<Option<u32>, &'static str> {
    if !build || !model.failure_reachable(index) {
        return model.first_kid_page(index);
    }
    model.materialize(index)?;
    let strict_objr = model.hooks.rule_policy().strict_objr_placement;
    let element = &model.elements[index];
    for kid in model.built_kids(index) {
        match *kid {
            Kid::Element(child) => {
                if let Some(page) = first_page(model, child, build)? {
                    return Ok(Some(page));
                }
            }
            Kid::Content(k) => match element.content.get(k) {
                Some(
                    ContentRef::Mcid {
                        page: Some(page), ..
                    }
                    | ContentRef::Objr {
                        own_page: Some(page),
                        ..
                    },
                ) => return Ok(Some(*page)),
                Some(ContentRef::Objr {
                    unindexed: true, ..
                }) if strict_objr => return Err(crate::structure_model::NULL_REFERENCE),
                _ => {}
            },
        }
    }
    Ok(None)
}

enum Stop {
    Kids(&'static str),
    Decode(&'static str),
    Invalid(String),
}

#[inline]
fn page_index_by_number(pages: &[PageContent], page: u32) -> Option<usize> {
    (page as usize)
        .checked_sub(1)
        .filter(|&i| pages.get(i).is_some_and(|pc| pc.page_number == page))
        .or_else(|| pages.iter().position(|pc| pc.page_number == page))
}

#[inline]
pub(crate) fn page_by_number(pages: &[PageContent], page: u32) -> Option<&PageContent> {
    page_index_by_number(pages, page).map(|i| &pages[i])
}

/// Whether part of `page` could not be analysed, so that what seems to be missing may be there.
pub fn is_unchecked(pages: &[PageContent], page: u32) -> bool {
    page_by_number(pages, page).is_some_and(|p| !p.unread.is_empty())
}

/// Whether nothing in an element can be read. With `only`, what is on other pages does not
/// count.
fn blank_element(
    model: &StructureModel,
    index: usize,
    only: Option<u32>,
    pages: &[PageContent],
    page_has_replacements: &[bool],
    build: bool,
) -> Result<bool, Stop> {
    if let Some(actual) = model.text_entry(index, b"ActualText") {
        return Ok(actual.chars().all(char::is_whitespace));
    }
    if build {
        model.materialize(index).map_err(Stop::Kids)?;
    }
    let element = &model.elements[index];
    for kid in model.built_kids(index) {
        let blank = match *kid {
            Kid::Element(child) => {
                blank_element(model, child, only, pages, page_has_replacements, build)?
            }
            Kid::Content(k) => match element.content.get(k) {
                Some(content) => blank_content(model, content, only, pages, page_has_replacements)?,
                None => true,
            },
        };
        if !blank {
            return Ok(false);
        }
    }
    Ok(true)
}

/// Whether a piece of the content of an element holds nothing that can be read.
fn blank_content(
    model: &StructureModel,
    content: &ContentRef,
    only: Option<u32>,
    pages: &[PageContent],
    page_has_replacements: &[bool],
) -> Result<bool, Stop> {
    let ContentRef::Mcid {
        page, stream, mcid, ..
    } = *content
    else {
        return Ok(false);
    };
    let checked = only.or(page);
    if let Some(message) = checked.and_then(|page| model.unparsable_page(page)) {
        return Err(Stop::Invalid(message.to_string()));
    }
    let Some(page) = page else {
        return Ok(model.hooks.rule_policy().blank_when_no_page);
    };
    if checked != Some(page) {
        return Ok(true);
    }
    let stream = stream.map(|(n, g)| format!("{n}:{g}"));
    let Some((at, leaves)) = page_index_by_number(pages, page)
        .and_then(|at| Some((at, pages[at].sequences.get(&(stream.clone(), mcid))?)))
    else {
        return Ok(!is_unchecked(pages, page));
    };
    for &leaf in leaves {
        if !blank_leaf(&pages[at].leaves[leaf], mcid).map_err(Stop::Decode)? {
            return Ok(false);
        }
    }
    let replaced =
        || page_has_replacements[at] && replaced_text_in(&pages[at], stream.as_deref(), mcid);
    Ok(pages[at].unread.is_empty() && !replaced())
}

fn replaced_text_in(page: &PageContent, stream: Option<&str>, mcid: i64) -> bool {
    page.marked.iter().any(|record| {
        if record["marks"].is_null() {
            return false;
        }
        let marks = crate::content_model::parse_marks(&record["marks"]);
        let Some(start) = marks
            .iter()
            .position(|m| m.mcid == Some(mcid) && m.stream.as_deref() == stream)
        else {
            return false;
        };
        marks[start..]
            .iter()
            .find_map(|m| m.actual_text.as_deref())
            .is_some_and(|t| !t.chars().all(char::is_whitespace))
    })
}

fn blank_leaf(leaf: &Leaf, mcid: i64) -> Result<bool, &'static str> {
    let start = leaf
        .marks
        .iter()
        .rposition(|m| m.mcid == Some(mcid))
        .unwrap_or(0);
    if let Some(actual) = leaf.marks[start..]
        .iter()
        .find_map(|m| m.actual_text.as_deref())
    {
        return Ok(actual.chars().all(char::is_whitespace));
    }
    Ok(match leaf.kind {
        LeafKind::Text => match leaf.decode_throws {
            Some(message) if !leaf.strings.is_empty() => return Err(message),
            _ => leaf.strings.items().all(|g| {
                g.nul
                    || g.text
                        .as_deref()
                        .is_some_and(|t| t.chars().all(|c| c == '\0' || c.is_whitespace()))
            }),
        },
        _ => false,
    })
}

fn report_approximately(model: &StructureModel, index: usize, collector: &mut IssueCollector) {
    const CHECK: &str = "blank-element";
    if !collector.reaches(CHECK, index) {
        return;
    }
    let mut page = None;
    let mut climbed = false;
    let mut seen = HashSet::new();
    let chain = std::iter::successors(Some(index), |&i| model.parent_element(i))
        .take_while(|&i| seen.insert(i));
    let mut last = index;
    for element in chain {
        last = element;
        climbed = element != index;
        let found = if collector.is_terminated(CHECK) {
            first_page(model, element, false).ok().flatten()
        } else {
            model.at(index, CHECK);
            match first_page(model, element, true) {
                Ok(found) => found,
                Err(message) => {
                    collector.terminate_at_element(model, CHECK, message, &["quality"], index);
                    return;
                }
            }
        };
        if !collector.is_terminated(CHECK) {
            if let Err(message) = model.checked_location(element) {
                collector.terminate(CHECK, message, &["quality"], Occurrence::document(), index);
                return;
            }
        }
        if !collector.is_terminated(CHECK) && model.bounds_walk_throws(element) {
            collector.terminate_at_element(
                model,
                CHECK,
                crate::structure_model::NULL_REFERENCE,
                &["quality"],
                index,
            );
            return;
        }
        if found.is_some() {
            page = found;
            break;
        }
    }
    if page.is_none() {
        let (further, found) = model.climb(last);
        climbed |= further;
        page = found;
    }
    if let Some(message) = page.and_then(|p| model.unparsable_page(p)) {
        let message = message.to_string();
        return collector.content_stream_invalid(CHECK, &message, &["quality"]);
    }
    let occurrence = page.map_or_else(Occurrence::document, Occurrence::page);
    let occurrence = model.named(index, occurrence);
    if climbed && model.hooks.rule_policy().blank_when_no_page {
        collector.add_issue(
            "blank-element/whitespace-approximate",
            "Structure element holds nothing but whitespace (approximate location)",
            "warning",
            &["quality"],
            occurrence,
        );
    } else {
        collector.add_issue(
            "blank-element/whitespace",
            "Structure element holds nothing but whitespace",
            "warning",
            &["quality"],
            occurrence,
        );
    }
}

/// How much of the text of a marked-content sequence to read.
#[derive(Clone, Copy)]
pub(crate) struct Extent {
    /// Stops after so many bytes of text.
    pub bytes: usize,
    /// Stops after so many drawing operations, whether they show text or not.
    pub leaves: usize,
}

impl Extent {
    pub const ALL: Extent = Extent {
        bytes: usize::MAX,
        leaves: usize::MAX,
    };
}

/// The text of a marked-content sequence within `extent`.
pub(crate) fn sequence_text_with(
    pc: &PageContent,
    stream: Option<String>,
    mcid: i64,
    extent: Extent,
    error: &mut Option<&'static str>,
) -> String {
    let key = (stream, mcid);
    if let Some(own) = pc.sequence_texts.get(&key) {
        return own.clone();
    }
    let Some(leaves) = pc.sequences.get(&key) else {
        return String::new();
    };
    let mut text = String::new();
    let mut emitted = HashSet::new();
    for &l in leaves.iter().take(extent.leaves) {
        if text.len() >= extent.bytes {
            break;
        }
        let leaf = &pc.leaves[l];
        let Some(depth) = leaf.marks.iter().rposition(|m| m.mcid == Some(mcid)) else {
            continue;
        };
        match leaf.marks[depth..]
            .iter()
            .find(|m| m.alt.is_some() || m.actual_text.is_some())
        {
            Some(mark) => {
                if emitted.insert(mark.seq) {
                    text.push_str(mark.alt.as_ref().or(mark.actual_text.as_ref()).unwrap());
                }
            }
            None if leaf.kind == LeafKind::Text => {
                if !leaf.strings.is_empty() && error.is_none() {
                    *error = leaf.decode_throws;
                }
                text.extend(leaf.strings.items().filter_map(|g| g.text.as_deref()))
            }
            None => {}
        }
    }
    text
}

pub(crate) fn element_text(model: &StructureModel, index: usize, pages: &[PageContent]) -> String {
    element_text_with(model, index, pages, &mut None)
}

pub(crate) fn element_text_checked(
    model: &StructureModel,
    index: usize,
    pages: &[PageContent],
) -> Result<String, &'static str> {
    let mut error = None;
    let text = element_text_with(model, index, pages, &mut error);
    error.map_or(Ok(text), Err)
}

fn element_text_with(
    model: &StructureModel,
    index: usize,
    pages: &[PageContent],
    error: &mut Option<&'static str>,
) -> String {
    let element = &model.elements[index];
    let mut text = String::new();
    for kid in &element.kids {
        match *kid {
            Kid::Element(child) => text.push_str(&element_text_with(model, child, pages, error)),
            Kid::Content(k) => {
                if let Some(ContentRef::Mcid {
                    page: Some(page),
                    stream,
                    mcid,
                    ..
                }) = element.content.get(k)
                {
                    if let Some(pc) = page_by_number(pages, *page) {
                        text.push_str(&sequence_text_with(
                            pc,
                            stream.map(|(n, g)| format!("{n}:{g}")),
                            *mcid,
                            Extent::ALL,
                            error,
                        ));
                    }
                }
            }
        }
    }
    text
}

/// Detects URLs (`www.*`, `http://`, `https://`) and e-mail addresses inside text.
fn contains_link(text: &str) -> bool {
    if !text.as_bytes().contains(&b'.') {
        return false;
    }
    let chars: Vec<char> = text.chars().collect();
    let lower = |i: usize| chars.get(i).map(|c| c.to_ascii_lowercase());
    let host_char = |c: char| c.is_ascii_alphanumeric() || "-@:%._+~#=".contains(c);
    let tld_char = |c: char| c.is_ascii_alphanumeric() || c == '(' || c == ')';
    let word = |i: usize| {
        chars
            .get(i)
            .is_some_and(|&c| c.is_alphanumeric() || c == '_')
    };
    let starts = |i: usize, s: &str| s.chars().enumerate().all(|(k, c)| lower(i + k) == Some(c));
    for i in 0..chars.len() {
        let start = if starts(i, "www") && chars.get(i + 3).is_some_and(|&c| c != '\n') {
            Some(i + 4)
        } else if starts(i, "http://") {
            Some(i + 7)
        } else if starts(i, "https://") {
            Some(i + 8)
        } else {
            None
        };
        let Some(j) = start else { continue };
        let run = (j..chars.len().min(j + 256))
            .take_while(|&k| host_char(chars[k]))
            .count();
        for k in 1..=run {
            if chars.get(j + k) != Some(&'.') {
                continue;
            }
            let tld = (j + k + 1..chars.len().min(j + k + 7))
                .take_while(|&m| tld_char(chars[m]))
                .count();
            if (1..=tld).any(|m| word(j + k + m) != word(j + k + m + 1)) {
                return true;
            }
        }
    }
    chars.iter().enumerate().any(|(q, &c)| {
        if c != '@'
            || q == 0
            || !(chars[q - 1].is_ascii_alphanumeric() || chars[q - 1] == '.' || chars[q - 1] == '_')
        {
            return false;
        }
        let host = chars[q + 1..]
            .iter()
            .take_while(|c| c.is_ascii_alphanumeric())
            .count();
        host > 0
            && chars.get(q + 1 + host) == Some(&'.')
            && chars
                .get(q + 2 + host)
                .is_some_and(|c| c.is_ascii_alphabetic())
    })
}

/// Evaluates one page for `url-text` when `cutoff` is absent and no text leaf throws
/// on Unicode decoding, returning `(owner, bounds)` candidates for link-role checking on the
/// calling thread.
#[cfg(not(target_arch = "wasm32"))]
type LinkCandidate<'a> = (u32, Option<&'a str>, Option<Bounds>);

#[cfg(not(target_arch = "wasm32"))]
fn collect_link_candidates_on_page<'a>(
    pc: &'a PageContent,
    stream_local: bool,
    indices: &mut Vec<usize>,
    text_buf: &mut String,
    emitted: &mut crate::fasthash::FastSet<Option<u64>>,
    out: &mut Vec<LinkCandidate<'a>>,
) {
    if pc.leaves.is_empty() {
        return;
    }
    type SequenceLeaves<'a> = (&'a crate::content_model::Mark, Vec<(usize, usize)>);
    let mut order: Vec<u64> = Vec::new();
    let mut sequences: crate::fasthash::FastMap<u64, SequenceLeaves<'_>> = Default::default();
    for (index, leaf) in pc.leaves.iter().enumerate() {
        if leaf.marks.is_empty() {
            continue;
        }
        for (depth, mark) in leaf.marks.iter().enumerate() {
            let Some(seq) = mark.seq else { continue };
            if mark.mcid.is_none() || mark.tag == "Artifact" {
                continue;
            }
            sequences
                .entry(seq)
                .or_insert_with(|| {
                    order.push(seq);
                    (mark, Vec::new())
                })
                .1
                .push((index, depth));
        }
    }
    let crop = pc.crop_box.or(pc.media_box);
    for seq in order {
        let (mark, leaves) = &sequences[&seq];
        let text_str: &str = match mark.alt.as_deref().or(mark.actual_text.as_deref()) {
            Some(own) => own,
            None => {
                text_buf.clear();
                if !emitted.is_empty() {
                    emitted.clear();
                }
                for &(l, depth) in leaves {
                    let leaf = &pc.leaves[l];
                    match leaf.marks[depth + 1..]
                        .iter()
                        .find(|m| m.alt.is_some() || m.actual_text.is_some())
                    {
                        Some(nested) => {
                            if emitted.insert(nested.seq) {
                                text_buf.push_str(
                                    nested.alt.as_ref().or(nested.actual_text.as_ref()).unwrap(),
                                );
                            }
                        }
                        None if leaf.kind == LeafKind::Text
                            && (if leaf.in_form {
                                leaf.raw.get_str("streamObjectId")
                            } else {
                                None
                            }) == mark.stream.as_deref() =>
                        {
                            text_buf.extend(leaf.strings.items().filter_map(|g| {
                                g.text.as_deref().or((!g.nul).then_some("\u{FFFD}"))
                            }))
                        }
                        None => {}
                    }
                }
                &*text_buf
            }
        };
        if !contains_link(text_str) {
            continue;
        }
        indices.clear();
        indices.extend(leaves.iter().map(|&(l, _)| l));
        let extent = crate::structure_model::node_bounds(
            pc,
            indices,
            mark.stream.as_deref(),
            mark.placement,
        );
        let tested = if stream_local {
            extent
        } else {
            extent.map(|b| {
                mark.placement
                    .map_or(b, |p| crate::content_model::place(p, b))
            })
        };
        let on_page = tested.zip(crop).is_some_and(|(e, c)| {
            let (l, r, b, t) = (
                e.left.min(e.right),
                e.left.max(e.right),
                e.bottom.min(e.top),
                e.bottom.max(e.top),
            );
            c.right > l && c.left < r && c.top > b && c.bottom < t
        });
        if !on_page {
            continue;
        }
        let bounds = extent.map(|b| {
            mark.placement
                .map_or(b, |p| crate::content_model::place(p, b))
        });
        out.push((pc.page_number, mark.owner.as_deref(), bounds));
    }
}

/// `url-text` (Quality): checks that URLs or e-mail addresses inside tagged,
/// on-page marked-content sequences reside inside a `Link` structure element.
pub fn check_link_text(
    model: &StructureModel,
    pages: &[PageContent],
    collector: &mut IssueCollector,
) {
    let stream_local = model.hooks.rule_policy().stream_local_geometry;
    let cutoff = collector.content_cutoff_for("url-text");

    #[cfg(not(target_arch = "wasm32"))]
    if cutoff.is_none() && pages.len() >= 2 {
        let total_leaves: usize = pages.iter().map(|p| p.leaves.len()).sum();
        let workers = std::thread::available_parallelism()
            .map_or(1, usize::from)
            .min(8);
        if workers >= 2
            && total_leaves >= 16_384
            && !pages
                .iter()
                .any(|p| p.leaves.iter().any(|l| l.decode_throws.is_some()))
        {
            let total_weight: usize = pages.iter().map(|p| p.leaves.len() + 64).sum();
            let target = total_weight.div_ceil(workers);
            let mut ranges: Vec<(usize, usize)> = Vec::with_capacity(workers);
            let mut start = 0usize;
            let mut acc = 0usize;
            for (i, p) in pages.iter().enumerate() {
                acc += p.leaves.len() + 64;
                if acc >= target && ranges.len() + 1 < workers && i + 1 < pages.len() {
                    ranges.push((start, i + 1));
                    start = i + 1;
                    acc = 0;
                }
            }
            if start < pages.len() {
                ranges.push((start, pages.len()));
            }
            if ranges.len() >= 2 {
                let chunks: Vec<Vec<LinkCandidate<'_>>> = std::thread::scope(|scope| {
                    let handles: Vec<_> = ranges
                        .into_iter()
                        .map(|(s, e)| {
                            scope.spawn(move || {
                                let mut indices = Vec::new();
                                let mut text_buf = String::new();
                                let mut emitted = crate::fasthash::FastSet::default();
                                let mut out = Vec::new();
                                for pc in &pages[s..e] {
                                    collect_link_candidates_on_page(
                                        pc,
                                        stream_local,
                                        &mut indices,
                                        &mut text_buf,
                                        &mut emitted,
                                        &mut out,
                                    );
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
                    for (page_number, owner, bounds) in chunk {
                        let in_link = owner.is_some_and(|o| {
                            model.owner_attached(o) && model.owner_chain_role(o, "Link")
                        });
                        if in_link {
                            collector.record_pass(&["quality"]);
                        } else {
                            collector.add_issue(
                                "url-text/no-link",
                                "Web address in the text is not a link",
                                "failed",
                                &["quality"],
                                Occurrence::at(Some(page_number), bounds),
                            );
                        }
                    }
                }
                return;
            }
        }
    }

    let mut indices: Vec<usize> = Vec::new();
    let mut text_buf = String::new();
    let mut emitted: crate::fasthash::FastSet<Option<u64>> = Default::default();
    for pc in pages {
        if pc.leaves.is_empty() {
            continue;
        }
        let any_throws = pc
            .leaves
            .iter()
            .any(|l| l.kind == LeafKind::Text && l.decode_throws.is_some());
        type SequenceLeaves<'a> = (&'a crate::content_model::Mark, Vec<(usize, usize)>);
        let mut order: Vec<u64> = Vec::new();
        let mut sequences: crate::fasthash::FastMap<u64, SequenceLeaves<'_>> = Default::default();
        for (index, leaf) in pc.leaves.iter().enumerate() {
            if leaf.marks.is_empty() {
                continue;
            }
            for (depth, mark) in leaf.marks.iter().enumerate() {
                let Some(seq) = mark.seq else { continue };
                if !any_throws && (mark.mcid.is_none() || mark.tag == "Artifact") {
                    continue;
                }
                sequences
                    .entry(seq)
                    .or_insert_with(|| {
                        order.push(seq);
                        (mark, Vec::new())
                    })
                    .1
                    .push((index, depth));
            }
        }
        let crop = pc.crop_box.or(pc.media_box);
        for seq in order {
            let (mark, leaves) = &sequences[&seq];
            if leaves
                .first()
                .is_some_and(|&(l, _)| cutoff.is_some_and(|cut| (pc.page_number, l) >= cut))
            {
                continue;
            }
            if any_throws && mark.alt.is_none() && mark.actual_text.is_none() {
                let throws = leaves
                    .iter()
                    .map(|&(l, depth)| (&pc.leaves[l], depth))
                    .filter(|(leaf, depth)| {
                        leaf.kind == LeafKind::Text
                            && leaf.decode_throws.is_some()
                            && !leaf.strings.is_empty()
                            && (if leaf.in_form {
                                leaf.raw.get_str("streamObjectId")
                            } else {
                                None
                            }) == mark.stream.as_deref()
                            && !leaf.marks[depth + 1..]
                                .iter()
                                .any(|m| m.alt.is_some() || m.actual_text.is_some())
                    })
                    .find_map(|(leaf, _)| leaf.decode_throws);
                if let Some(message) = throws {
                    return collector.terminate_in_content(
                        "url-text",
                        message,
                        &["quality"],
                        (pc.page_number, leaves[0].0),
                    );
                }
            }
            if mark.mcid.is_none() || mark.tag == "Artifact" {
                continue;
            }
            let text_str: &str = match mark.alt.as_deref().or(mark.actual_text.as_deref()) {
                Some(own) => own,
                None => {
                    text_buf.clear();
                    if !emitted.is_empty() {
                        emitted.clear();
                    }
                    for &(l, depth) in leaves {
                        let leaf = &pc.leaves[l];
                        match leaf.marks[depth + 1..]
                            .iter()
                            .find(|m| m.alt.is_some() || m.actual_text.is_some())
                        {
                            Some(nested) => {
                                if emitted.insert(nested.seq) {
                                    text_buf.push_str(
                                        nested
                                            .alt
                                            .as_ref()
                                            .or(nested.actual_text.as_ref())
                                            .unwrap(),
                                    );
                                }
                            }
                            None if leaf.kind == LeafKind::Text
                                && (if leaf.in_form {
                                    leaf.raw.get_str("streamObjectId")
                                } else {
                                    None
                                }) == mark.stream.as_deref() =>
                            {
                                text_buf.extend(leaf.strings.items().filter_map(|g| {
                                    g.text.as_deref().or((!g.nul).then_some("\u{FFFD}"))
                                }))
                            }
                            None => {}
                        }
                    }
                    &text_buf
                }
            };
            if !contains_link(text_str) {
                continue;
            }
            indices.clear();
            indices.extend(leaves.iter().map(|&(l, _)| l));
            let extent = crate::structure_model::node_bounds(
                pc,
                &indices,
                mark.stream.as_deref(),
                mark.placement,
            );
            let tested = if stream_local {
                extent
            } else {
                extent.map(|b| {
                    mark.placement
                        .map_or(b, |p| crate::content_model::place(p, b))
                })
            };
            let on_page = tested.zip(crop).is_some_and(|(e, c)| {
                let (l, r, b, t) = (
                    e.left.min(e.right),
                    e.left.max(e.right),
                    e.bottom.min(e.top),
                    e.bottom.max(e.top),
                );
                c.right > l && c.left < r && c.top > b && c.bottom < t
            });
            if !on_page {
                continue;
            }
            let in_link = mark
                .owner
                .as_deref()
                .is_some_and(|o| model.owner_attached(o) && model.owner_chain_role(o, "Link"));
            if in_link {
                collector.record_pass(&["quality"]);
                continue;
            }
            let bounds = extent.map(|b| {
                mark.placement
                    .map_or(b, |p| crate::content_model::place(p, b))
            });
            collector.add_issue(
                "url-text/no-link",
                "Web address in the text is not a link",
                "failed",
                &["quality"],
                Occurrence::at(Some(pc.page_number), bounds),
            );
        }
    }
}

fn mark_scope(model: &StructureModel, marks: &[crate::content_model::Mark], key: &[u8]) -> bool {
    marks.iter().any(|m| {
        let owned = m
            .owner
            .as_deref()
            .filter(|o| m.mcid.is_some() && model.owner_attached(o));
        let own = if key == b"ActualText" {
            m.actual_text.is_some()
        } else {
            m.lang.is_some() && owned.is_none()
        };
        (own && m.tag == "Span") || owned.is_some_and(|o| model.owner_chain_has(o, key))
    })
}

/// Checks `alt-language`, `actual-text-language`, and `expansion-language`.
pub fn check_languages(
    model: &StructureModel,
    pages: &[PageContent],
    document_has_lang: bool,
    collector: &mut IssueCollector,
) {
    const ALT: (&str, &str) = (
        "alt-language/undetermined",
        "Language of the alternative text is not declared",
    );
    const ACTUAL: (&str, &str) = (
        "actual-text-language/undetermined",
        "Language of the replacement text (/ActualText) is not declared",
    );
    const EXPANSION: (&str, &str) = (
        "expansion-language/undetermined",
        "Language of the abbreviation expansion (/E) is not declared",
    );
    for index in 0..model.elements.len() {
        if !model.is_reached(index) {
            continue;
        }
        let has_alt = model.has_text_entry(index, b"Alt");
        let has_actual = model.has_text_entry(index, b"ActualText");
        let has_e = model.has_text_entry(index, b"E");
        if !has_alt && !has_actual && !has_e {
            continue;
        }
        let in_actual_text = (has_alt || has_actual)
            && model
                .ancestors(index)
                .any(|a| model.has_text_entry(a, b"ActualText"));
        let lang = document_has_lang
            || std::iter::once(index)
                .chain(model.ancestors(index))
                .any(|a| model.has_text_entry(a, b"Lang"));
        for ((id, message), present, skipped) in [
            (ALT, has_alt, in_actual_text),
            (ACTUAL, has_actual, in_actual_text),
            (EXPANSION, has_e, false),
        ] {
            if skipped || !present {
                continue;
            }
            if lang {
                collector.record_pass(UA_WCAG);
            } else {
                collector.add_element_issue(model, index, id, message, "failed", UA_WCAG);
            }
        }
    }
    for page in pages {
        let mut findings: Vec<(u64, &str, &str, Option<Bounds>)> = Vec::new();
        let mut seen: HashSet<(u64, &str)> = HashSet::new();
        let mut last_empty_ptr: Option<usize> = None;
        for leaf in &page.leaves {
            if leaf.marks.is_empty() {
                continue;
            }
            let ptr = std::sync::Arc::as_ptr(&leaf.marks) as *const () as usize;
            if last_empty_ptr == Some(ptr) {
                continue;
            }
            let mut any_text_prop = false;
            for (depth, mark) in leaf.marks.iter().enumerate() {
                let Some(seq) = mark.seq else { continue };
                for ((id, message), present) in [
                    (ALT, mark.alt.is_some()),
                    (ACTUAL, mark.actual_text.is_some()),
                    (EXPANSION, mark.expansion_text.is_some()),
                ] {
                    if !present {
                        continue;
                    }
                    any_text_prop = true;
                    if seen.insert((seq, id)) {
                        if id != EXPANSION.0
                            && mark_scope(model, &leaf.marks[..depth], b"ActualText")
                        {
                            continue;
                        }
                        if document_has_lang || mark_scope(model, &leaf.marks[..=depth], b"Lang") {
                            collector.record_pass(UA_WCAG);
                            continue;
                        }
                        findings.push((seq, id, message, None));
                    }
                    if matches!(leaf.kind, LeafKind::Text | LeafKind::Image) {
                        if let Some(f) = findings.iter_mut().find(|f| f.0 == seq && f.1 == id) {
                            for r in leaf.rects.iter().flatten() {
                                f.3 = union(f.3, *r);
                            }
                        }
                    }
                }
            }
            if !any_text_prop {
                last_empty_ptr = Some(ptr);
            }
        }
        for record in &page.marked {
            if record["marks"].is_null() {
                continue;
            }
            let marks = crate::content_model::parse_marks(&record["marks"]);
            let Some((mark, outer)) = marks.split_last() else {
                continue;
            };
            let Some(seq) = mark.seq else { continue };
            for ((id, message), present) in [
                (ALT, mark.alt.is_some()),
                (ACTUAL, mark.actual_text.is_some()),
                (EXPANSION, mark.expansion_text.is_some()),
            ] {
                if !present
                    || !seen.insert((seq, id))
                    || (id != EXPANSION.0 && mark_scope(model, outer, b"ActualText"))
                {
                    continue;
                }
                if document_has_lang || mark_scope(model, &marks, b"Lang") {
                    collector.record_pass(UA_WCAG);
                    continue;
                }
                findings.push((seq, id, message, None));
            }
        }
        for (_, id, message, bounds) in findings {
            collector.add_issue(
                id,
                message,
                "failed",
                UA_WCAG,
                Occurrence::at(Some(page.page_number), bounds),
            );
        }
    }
}

/// WCAG 2.x relative luminance of an sRGB colour (`0.0..=1.0`).
pub fn luminance(c: [f64; 3]) -> f64 {
    0.2126 * linear(c[0]) + 0.7152 * linear(c[1]) + 0.0722 * linear(c[2])
}

/// Linearizes one sRGB channel per WCAG 2.0 relative luminance definition.
pub fn linear(v: f64) -> f64 {
    if v <= 0.03928 {
        v / 12.92
    } else {
        ((v + 0.055) / 1.055).powf(2.4)
    }
}

static LINEAR_BYTES: std::sync::LazyLock<[f64; 256]> =
    std::sync::LazyLock::new(|| std::array::from_fn(|v| linear(v as f64 / 255.)));

/// WCAG 2.x relative luminance of an 8-bit sRGB pixel.
pub fn pixel_luminance(p: [u8; 3]) -> f64 {
    let t = &*LINEAR_BYTES;
    0.2126 * t[p[0] as usize] + 0.7152 * t[p[1] as usize] + 0.0722 * t[p[2] as usize]
}

/// WCAG 2.x contrast ratio `(L1 + 0.05) / (L2 + 0.05)` between two relative luminances.
pub fn luminance_ratio(x: f64, y: f64) -> f64 {
    (x.max(y) + 0.05) / (x.min(y) + 0.05)
}

/// WCAG 2.x contrast ratio between two sRGB colours (`0.0..=1.0`).
pub fn contrast_ratio(a: [f64; 3], b: [f64; 3]) -> f64 {
    luminance_ratio(luminance(a), luminance(b))
}

/// Terminates text/contrast content checks when an optional hook marks a text leaf's
/// font as throwing during Unicode decoding (`Leaf::decode_throws`).
pub fn check_unicode_decoding(
    model: &StructureModel,
    pages: &[PageContent],
    collector: &mut IssueCollector,
) {
    for page in pages {
        for (index, leaf) in page
            .leaves
            .iter()
            .enumerate()
            .filter(|(_, l)| l.kind == LeafKind::Text)
        {
            if !leaf.strings.any_present() {
                continue;
            }
            if let Some(message) = leaf.decode_throws {
                let mappable = !mark_scope(model, &leaf.marks, b"ActualText");
                if mappable {
                    collector.terminate_in_content(
                        "unicode-mapping",
                        message,
                        UA_WCAG,
                        (page.page_number, index),
                    );
                }
                collector.terminate_in_content(
                    "text-contrast",
                    message,
                    &["wcag"],
                    (page.page_number, index),
                );
                if mappable {
                    return;
                }
            }
        }
    }
}

/// `content-placement` (ISO 14289-1): flags direct marked-content kids of
/// container/grouping structure elements (`TOC`, `Table`, `TR`, `L`, `Document`, `Div`, etc.).
pub fn check_marked_content_position(
    model: &StructureModel,
    pages: &[PageContent],
    collector: &mut IssueCollector,
) {
    const CHECK: &str = "content-placement";
    let strict_missing_mcid = !model.hooks.rule_policy().report_extra_defects;
    for index in 0..model.elements.len() {
        if !model.is_reached(index) {
            continue;
        }
        if !collector.reaches(CHECK, index) {
            break;
        }
        let element = &model.elements[index];
        let fail = matches!(
            element.mapped.as_str(),
            "TOC" | "TR" | "THead" | "TFoot" | "TBody" | "Table" | "L"
        );
        if !fail
            && !matches!(
                element.mapped.as_str(),
                "Document" | "Div" | "Part" | "Sect" | "Art"
            )
        {
            continue;
        }
        model.at(index, CHECK);
        if let Err(message) = model.materialize(index) {
            return collector.terminate_at_element(model, CHECK, message, &["pdfua"], index);
        }
        for content in &element.content {
            let ContentRef::Mcid {
                page: Some(page),
                stream,
                mcid,
                ..
            } = content
            else {
                continue;
            };
            if let Some(message) = model.unparsable_page(*page) {
                collector.content_stream_invalid(CHECK, message, &["pdfua"]);
                break;
            }
            let key = (stream.map(|(n, g)| format!("{n}:{g}")), *mcid);
            let Some((pc, leaves)) =
                page_by_number(pages, *page).and_then(|pc| Some((pc, pc.sequences.get(&key)?)))
            else {
                if strict_missing_mcid {
                    return collector.terminate_at_element(
                        model,
                        CHECK,
                        "Marked-content sequence key is missing.",
                        &["pdfua"],
                        index,
                    );
                }
                continue;
            };
            let turned = |p: [f64; 6]| {
                (p[0].abs() > 1e-9 && p[1].abs() > 1e-9) || (p[2].abs() > 1e-9 && p[3].abs() > 1e-9)
            };
            let bounds = if leaves
                .iter()
                .any(|&l| pc.leaves[l].placement.is_some_and(turned))
            {
                let placement = leaves
                    .iter()
                    .find_map(|&l| {
                        pc.leaves[l]
                            .marks
                            .iter()
                            .rev()
                            .find(|m| m.mcid == Some(*mcid) && m.stream == key.0)
                    })
                    .and_then(|m| m.placement);
                crate::structure_model::node_bounds(pc, leaves, key.0.as_deref(), placement)
                    .map(|b| placement.map_or(b, |p| crate::content_model::place(p, b)))
            } else {
                union_all(
                    leaves
                        .iter()
                        .map(|&l| &pc.leaves[l])
                        .filter(|l| {
                            l.kind != LeafKind::Form && !(l.kind == LeafKind::Path && !l.in_form)
                        })
                        .flat_map(|l| l.rects.iter().flatten().copied()),
                )
            };
            let occurrence = Occurrence::at(Some(*page), bounds);
            if fail {
                collector.add_issue(
                    "content-placement/not-allowed",
                    "Content sits directly in an element that may only hold other elements",
                    "failed",
                    &["pdfua"],
                    occurrence,
                );
            } else {
                collector.add_issue(
                    "content-placement/questionable",
                    "Content sits directly in a grouping element instead of a paragraph or similar",
                    "warning",
                    &["pdfua"],
                    occurrence,
                );
            }
        }
    }
}

#[inline]
fn is_blank_outside_text(leaf: &Leaf) -> bool {
    leaf.strings.items().all(|g| {
        g.text
            .as_deref()
            .is_some_and(|t| t.chars().all(|c| matches!(c, '\r' | '\n' | '|')))
    })
}

#[cfg(not(target_arch = "wasm32"))]
fn collect_outside_page_findings(
    pc: &PageContent,
    stream_local: bool,
    out: &mut Vec<(u32, Bounds)>,
) {
    if pc.unparsable.is_some() {
        return;
    }
    let Some(page_box) = pc.crop_box.or(pc.media_box) else {
        return;
    };
    type ArtifactSeq = (Option<Bounds>, bool, Option<[f64; 6]>);
    let mut order: Vec<u64> = Vec::new();
    let mut sequences: crate::fasthash::FastMap<u64, ArtifactSeq> = Default::default();
    let mut last_artifact_ptr: Option<usize> = None;
    for leaf in &pc.leaves {
        if leaf.marks.is_empty() {
            continue;
        }
        let ptr = std::sync::Arc::as_ptr(&leaf.marks) as *const () as usize;
        if last_artifact_ptr == Some(ptr) {
            continue;
        }
        let artifact = leaf
            .marks
            .iter()
            .position(|m| m.tag == "Artifact")
            .unwrap_or(leaf.marks.len());
        if artifact == 0 {
            last_artifact_ptr = Some(ptr);
            continue;
        }
        let bounded =
            leaf.kind != LeafKind::Form && !(leaf.kind == LeafKind::Path && !leaf.in_form);
        let blank = match leaf.kind {
            LeafKind::Form => true,
            LeafKind::Text => is_blank_outside_text(leaf),
            _ => false,
        };
        for mark in &leaf.marks[..artifact] {
            let Some(seq) = mark.seq else { continue };
            let entry = sequences.entry(seq).or_insert_with(|| {
                order.push(seq);
                (None, true, mark.placement)
            });
            let to_stream = mark.placement.and_then(crate::content_model::invert);
            if bounded {
                for rect in leaf.rects.iter().flatten() {
                    entry.0 = union(
                        entry.0,
                        to_stream.map_or(*rect, |m| crate::content_model::map_box(m, *rect)),
                    );
                }
            }
            entry.1 &= blank;
        }
    }
    for seq in order {
        let (bounds, blank, placement) = sequences[&seq];
        let Some(b) = bounds else { continue };
        let located = placement.map_or(b, |m| crate::content_model::place(m, b));
        let tested = if stream_local { b } else { located };
        let (l, r, bo, t) = (
            tested.left.min(tested.right),
            tested.left.max(tested.right),
            tested.bottom.min(tested.top),
            tested.bottom.max(tested.top),
        );
        let overlaps =
            r > page_box.left && l < page_box.right && t > page_box.bottom && bo < page_box.top;
        if overlaps || blank {
            continue;
        }
        out.push((pc.page_number, located));
    }
}

/// `off-page-content` (Quality): warns on non-artifact marked-content
/// sequences whose non-blank content lies entirely outside the page crop/media box.
pub fn check_content_outside_page(
    model: &StructureModel,
    pages: &[PageContent],
    collector: &mut IssueCollector,
) {
    const CHECK: &str = "off-page-content";
    let stream_local = model.hooks.rule_policy().stream_local_geometry;

    #[cfg(not(target_arch = "wasm32"))]
    if collector.content_cutoff_for(CHECK).is_none() && pages.len() >= 2 {
        let total_leaves: usize = pages.iter().map(|p| p.leaves.len()).sum();
        let workers = std::thread::available_parallelism()
            .map_or(1, usize::from)
            .min(8);
        if workers >= 2
            && total_leaves >= 16_384
            && !pages
                .iter()
                .any(|p| p.leaves.iter().any(|l| l.decode_throws.is_some()))
        {
            let total_weight: usize = pages.iter().map(|p| p.leaves.len() + 64).sum();
            let target = total_weight.div_ceil(workers);
            let mut ranges: Vec<(usize, usize)> = Vec::with_capacity(workers);
            let mut start = 0usize;
            let mut acc = 0usize;
            for (i, p) in pages.iter().enumerate() {
                acc += p.leaves.len() + 64;
                if acc >= target && ranges.len() + 1 < workers && i + 1 < pages.len() {
                    ranges.push((start, i + 1));
                    start = i + 1;
                    acc = 0;
                }
            }
            if start < pages.len() {
                ranges.push((start, pages.len()));
            }
            if ranges.len() >= 2 {
                let chunks: Vec<Vec<(u32, Bounds)>> = std::thread::scope(|scope| {
                    let handles: Vec<_> = ranges
                        .into_iter()
                        .map(|(s, e)| {
                            scope.spawn(move || {
                                let mut out = Vec::new();
                                for pc in &pages[s..e] {
                                    collect_outside_page_findings(pc, stream_local, &mut out);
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
                    for (page_number, located) in chunk {
                        collector.add_issue(
                            "off-page-content/tagged",
                            "Tagged content lies outside the visible page",
                            "warning",
                            &["quality"],
                            Occurrence::at(Some(page_number), Some(located)),
                        );
                    }
                }
                return;
            }
        }
    }

    let blank_text = is_blank_outside_text;
    for pc in pages {
        if pc.unparsable.is_some() {
            continue;
        }
        let Some(page_box) = pc.crop_box.or(pc.media_box) else {
            continue;
        };
        type ArtifactSeq = (
            usize,
            Option<Bounds>,
            bool,
            Option<[f64; 6]>,
            Option<&'static str>,
        );
        let mut order: Vec<u64> = Vec::new();
        let mut sequences: crate::fasthash::FastMap<u64, ArtifactSeq> = Default::default();
        let mut last_artifact_ptr: Option<usize> = None;
        for (index, leaf) in pc.leaves.iter().enumerate() {
            if leaf.marks.is_empty() {
                continue;
            }
            let ptr = std::sync::Arc::as_ptr(&leaf.marks) as *const () as usize;
            if last_artifact_ptr == Some(ptr) {
                continue;
            }
            let artifact = leaf
                .marks
                .iter()
                .position(|m| m.tag == "Artifact")
                .unwrap_or(leaf.marks.len());
            if artifact == 0 {
                last_artifact_ptr = Some(ptr);
                continue;
            }
            let bounded =
                leaf.kind != LeafKind::Form && !(leaf.kind == LeafKind::Path && !leaf.in_form);
            let blank = match leaf.kind {
                LeafKind::Form => true,
                LeafKind::Text => blank_text(leaf),
                _ => false,
            };
            let throws = leaf
                .decode_throws
                .filter(|_| leaf.kind == LeafKind::Text && !leaf.strings.is_empty());
            for mark in &leaf.marks[..artifact] {
                let Some(seq) = mark.seq else { continue };
                let entry = sequences.entry(seq).or_insert_with(|| {
                    order.push(seq);
                    (index, None, true, mark.placement, None)
                });
                let to_stream = mark.placement.and_then(crate::content_model::invert);
                if bounded {
                    for rect in leaf.rects.iter().flatten() {
                        entry.1 = union(
                            entry.1,
                            to_stream.map_or(*rect, |m| crate::content_model::map_box(m, *rect)),
                        );
                    }
                }
                if entry.2 && entry.4.is_none() {
                    entry.4 = throws;
                }
                entry.2 &= blank;
            }
        }
        for seq in order {
            let (first, bounds, blank, placement, throws) = sequences[&seq];
            if !collector.content_reaches(CHECK, pc.page_number, first) {
                continue;
            }
            let Some(b) = bounds else { continue };
            let located = placement.map_or(b, |m| crate::content_model::place(m, b));
            let tested = if stream_local { b } else { located };
            let (l, r, bo, t) = (
                tested.left.min(tested.right),
                tested.left.max(tested.right),
                tested.bottom.min(tested.top),
                tested.bottom.max(tested.top),
            );
            let overlaps =
                r > page_box.left && l < page_box.right && t > page_box.bottom && bo < page_box.top;
            if let Some(message) = throws.filter(|_| !overlaps) {
                return collector.terminate_in_content(
                    CHECK,
                    message,
                    &["quality"],
                    (pc.page_number, first),
                );
            }
            if overlaps || blank {
                continue;
            }
            collector.add_issue(
                "off-page-content/tagged",
                "Tagged content lies outside the visible page",
                "warning",
                &["quality"],
                Occurrence::at(Some(pc.page_number), Some(located)),
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pixel_luminance_is_luminance_of_the_bytes() {
        let mut seed = 0x2545F4914F6CDD1Du64;
        let mut next = move || {
            seed ^= seed << 13;
            seed ^= seed >> 7;
            seed ^= seed << 17;
            seed
        };
        let mut pixels: Vec<[u8; 3]> = (0..=255u8)
            .flat_map(|v| [[v, 0, 0], [0, v, 0], [0, 0, v], [v, v, v]])
            .collect();
        pixels.extend((0..20_000).map(|_| {
            let r = next();
            [r as u8, (r >> 8) as u8, (r >> 16) as u8]
        }));
        for p in pixels {
            let background = p.map(|v| v as f64 / 255.);
            assert_eq!(
                pixel_luminance(p).to_bits(),
                luminance(background).to_bits(),
                "{p:?}"
            );
            let text = [
                (next() % 1001) as f64 / 1000.,
                (next() % 1001) as f64 / 1000.,
                0.25,
            ];
            assert_eq!(
                luminance_ratio(luminance(text), pixel_luminance(p)).to_bits(),
                contrast_ratio(text, background).to_bits()
            );
        }
    }
}
