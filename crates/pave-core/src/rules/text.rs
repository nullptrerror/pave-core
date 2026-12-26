// Copyright 2026 Matias Miranda Noriega (NullPtrError)
// SPDX-License-Identifier: MPL-2.0

//! Checks on painted text and marked-content geometry: Unicode mapping, natural language,
//! untagged links, marked-content placement, and WCAG 2.x luminance math.

use crate::collector::IssueCollector;
use crate::content_model::{union, union_all, Leaf, LeafKind, Mark, PageContent};
use crate::language::{self, Tag};
use crate::models::{quoted, Bounds, Occurrence};
use crate::rules::part_2::is_private_use;
use crate::rules::text_runs::TextRun;
use crate::structure_model::{ContentRef, Kid, StructureModel};
use crate::text::Glyph;
use std::collections::hash_map::Entry;
use std::collections::{BTreeMap, HashMap, HashSet};
use std::sync::Arc;

const UA: &[&str] = &["pdfua"];
const UA_WCAG: &[&str] = &["pdfua", "wcag"];
const WCAG: &[&str] = &["wcag"];

#[derive(Clone, Copy)]
struct OwnerScope {
    attached: bool,
    actual_text: bool,
    lang: bool,
    element_actual_text: bool,
    element_alt: bool,
    /// Whether it is in a label (`Lbl`), such as that of a list item.
    is_label: bool,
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
    let around = model.index_of(owner).into_iter().flat_map(|index| {
        let above = model.ancestors(index);
        std::iter::once(index).chain(above)
    });
    let (mut element_alt, mut is_label) = (false, false);
    for index in around {
        element_alt = element_alt || model.has_visible_text(index, b"Alt");
        is_label |= model.elements[index].mapped == "Lbl";
    }
    OwnerScope {
        element_alt,
        is_label,
        attached,
        actual_text: attached && model.owner_chain_has(owner, b"ActualText"),
        lang: need_lang && attached && model.owner_chain_has(owner, b"Lang"),
        element_actual_text,
    }
}

fn mark_scope_of<'p>(
    marks: &'p [Arc<Mark>],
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
            m.declares_language() && owned.is_none()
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

/// What the marks around a text say about it.
#[derive(Clone, Copy)]
struct MarkScope {
    no_actual_scope: bool,
    has_lang: bool,
    actual_text: bool,
    /// Whether an `/Alt` stands for it.
    alt: bool,
    is_label: bool,
}

/// Whether `text` holds a value that stands for no character: U+0000, U+FEFF, or U+FFFE.
fn has_invalid_value(text: &str) -> bool {
    // The UTF-8 forms of U+FEFF and U+FFFE start with 0xEF, so most text needs no second look.
    text.bytes().any(|b| matches!(b, 0 | 0xEF)) && text.contains(['\0', '\u{FEFF}', '\u{FFFE}'])
}

/// unicode-mapping (ISO 14289-1, 7.21.7): judges one painted string. Returns whether it passes.
/// `/ActualText` gives readers other text, so it makes up for a missing value. An invalid value
/// still breaks PDF/UA-1, which has no such exception. The names of Zapf Dingbats say what a symbol
/// is, but ISO 32000-1, 9.10.2 does not take Unicode values from them, so only PDF/UA fails.
fn check_mapping(
    leaf: &Leaf,
    glyphs: &[Glyph],
    actual_text: bool,
    standards: &[&str],
    at: impl Fn() -> Occurrence,
    collector: &mut IssueCollector,
) -> bool {
    if glyphs.is_empty() && leaf.font["subtype"].as_str() != Some("Type0") {
        return false;
    }
    let unmapped = glyphs.iter().any(|g| g.text.is_none());
    let (finding, caption, standards) = if unmapped && !actual_text {
        (
            "unmapped",
            "Text uses characters with no Unicode value, so it cannot be read aloud or searched",
            standards,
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
            if actual_text { UA } else { standards },
        )
    } else if !leaf.to_unicode && !actual_text && glyphs.iter().any(|g| g.is_dingbat) {
        (
            "dingbats",
            "Symbols have no Unicode value that PDF/UA accepts: only the font's own names say what they are",
            UA,
        )
    } else {
        return true;
    };
    let font = leaf.font["baseFontName"].as_str();
    let font = font.map_or("Font without a name".to_string(), |name| {
        format!("Font {name}")
    });
    let wrong = glyphs.iter().find(|g| match &g.text {
        Some(_) if g.is_dingbat => finding == "dingbats",
        Some(text) => finding == "invalid" && has_invalid_value(text),
        None => finding == "unmapped",
    });
    collector.add_issue(
        &format!("unicode-mapping/{finding}"),
        caption,
        "failed",
        standards,
        at().about(match wrong {
            Some(glyph) => format!("{font}: character code {}", glyph.code),
            None => font,
        }),
    );
    false
}

/// The shapes that programs draw in front of list items, as fonts for symbols number them.
const BULLETS: [char; 10] = [
    '\u{f06c}', '\u{f06e}', '\u{f071}', '\u{f072}', '\u{f075}', '\u{f076}', '\u{f0a7}', '\u{f0a8}',
    '\u{f0b7}', '\u{f0d8}',
];
/// The space of fonts for symbols.
const BLANK: char = '\u{f020}';

/// Whether a string has a character that readers cannot make sense of although it has a Unicode
/// value: U+FFFD, or one of a private use area. No text stands for the string.
fn check_meaning(
    leaf: &Leaf,
    glyphs: &[Glyph],
    is_label: bool,
    part: u32,
    at: impl Fn() -> Occurrence,
    collector: &mut IssueCollector,
) -> bool {
    /// All of these characters have UTF-8 forms that start with this byte or a higher one.
    const FIRST: u8 = 0xEE;
    let texts = glyphs.iter().filter_map(|glyph| glyph.text.as_deref());
    let mut texts = texts.filter(|text| text.bytes().any(|byte| byte >= FIRST));
    let Some(first) = texts.next() else {
        return true;
    };
    let chars = || {
        std::iter::once(first)
            .chain(texts.clone())
            .flat_map(str::chars)
    };
    let font = leaf.font["baseFontName"].as_str();
    let font = font.map_or("Font without a name".to_string(), |name| {
        format!("Font {name}")
    });
    let place = |c: char| at().about(format!("{font}: U+{:04X}", c as u32));
    if let Some(c) = chars().find(|c| part == 2 && is_private_use(*c)) {
        collector.add_issue(
            "private-use/in-content",
            "Content has characters without a standard meaning (private use area), and no text stands for them",
            "failed",
            &["pdfua"],
            place(c),
        );
    }
    if chars().any(|c| c == char::REPLACEMENT_CHARACTER) {
        collector.add_issue(
            "unicode-mapping/replacement",
            "Text maps to U+FFFD, which stands for an unknown character, so it cannot be read aloud or searched",
            "failed",
            WCAG,
            place(char::REPLACEMENT_CHARACTER),
        );
        return false;
    }
    let is_plain = |c: &char| BULLETS.contains(c) || *c == BLANK;
    let is_symbol = |c: &char| is_private_use(*c) && !is_label && !is_plain(c);
    let Some(c) = chars().find(is_symbol) else {
        return true;
    };
    collector.add_issue(
        "unicode-mapping/private-use",
        "Text has a symbol without a standard meaning (private use area); if it says something, it needs a text",
        "warning",
        WCAG,
        place(c),
    );
    false
}

fn check_text_on_page<'p>(
    page: &'p PageContent,
    mut scope: impl FnMut(&'p str) -> OwnerScope,
    has_doc_lang: bool,
    part: u32,
    collector: &mut IssueCollector,
) {
    let page_number = page.page_number;
    // Text without a language: content, and artifacts.
    let mut runs = [TextRun::default(), TextRun::default()];
    let report = |place: Option<Occurrence>, standards: &[&str], collector: &mut IssueCollector| {
        if let Some(place) = place {
            collector.add_issue(
                "text-language/undetermined",
                "Language of this text is not declared",
                "failed",
                standards,
                place,
            );
        }
    };
    let mut last_marks: Option<(usize, MarkScope)> = None;
    let (mut page_passes, mut only_mapped) = (0usize, 0usize);
    for leaf in page.leaves.iter().filter(|l| l.kind == LeafKind::Text) {
        // Assistive technology passes over artifacts, such as page numbers, so WCAG does not ask for
        // their language. ISO 14289-1, 7.2 does for all text.
        let standards = if leaf.artifact { UA } else { UA_WCAG };
        let ptr = Arc::as_ptr(&leaf.marks) as *const () as usize;
        let scope = match last_marks {
            Some((cached_ptr, scope)) if cached_ptr == ptr => scope,
            _ => {
                let no_actual_scope = !mark_scope_of(&leaf.marks, b"ActualText", &mut scope);
                let has_lang = has_doc_lang || mark_scope_of(&leaf.marks, b"Lang", &mut scope);
                let actual_text = leaf.marks.iter().any(|m| m.actual_text.is_some())
                    || leaf
                        .mcid_mark()
                        .and_then(|m| m.owner.as_deref())
                        .is_some_and(|owner| scope(owner).element_actual_text);
                let element = leaf.mcid_mark().and_then(|m| m.owner.as_deref());
                let element = element.map(&mut scope);
                let is_alt =
                    |m: &Arc<Mark>| m.alt.as_deref().is_some_and(|alt| !alt.trim().is_empty());
                let found = MarkScope {
                    no_actual_scope,
                    has_lang,
                    actual_text,
                    alt: leaf.marks.iter().any(is_alt) || element.is_some_and(|e| e.element_alt),
                    is_label: element.is_some_and(|e| e.is_label),
                };
                last_marks = Some((ptr, found));
                found
            }
        };
        let MarkScope {
            no_actual_scope,
            has_lang,
            actual_text,
            ..
        } = scope;
        for i in 0..leaf.rects.len() {
            let glyphs = leaf.strings.get(i);
            if let Some(glyphs) = glyphs.as_ref() {
                let at = || Occurrence::at(Some(page_number), leaf.bounds(i));
                if check_mapping(leaf, glyphs, actual_text, UA_WCAG, at, collector) {
                    let is_clear = leaf.artifact
                        || actual_text
                        || scope.alt
                        || check_meaning(leaf, glyphs, scope.is_label, part, at, collector);
                    page_passes += usize::from(is_clear);
                    only_mapped += usize::from(!is_clear);
                }
            }
            let run = &mut runs[usize::from(leaf.artifact)];
            if !no_actual_scope {
                report(run.take(page_number), standards, collector);
                continue;
            }
            if glyphs.is_none() {
                continue;
            }
            if has_lang {
                page_passes += 1;
                report(run.take(page_number), standards, collector);
            } else {
                report(run.add(page_number, leaf, i), standards, collector);
            }
        }
    }
    for (run, standards) in runs.iter_mut().zip([UA_WCAG, UA]) {
        report(run.take(page_number), standards, collector);
    }
    // Readers get the value of a field and the description of another annotation instead of the text
    // in its appearance, so WCAG does not ask for Unicode values there.
    for leaf in page.annotation_texts() {
        let actual_text = leaf.marks.iter().any(|m| m.actual_text.is_some());
        for (i, glyphs) in leaf.strings.iter().enumerate() {
            let at = || Occurrence::at(Some(page_number), leaf.bounds(i));
            if glyphs
                .is_some_and(|glyphs| check_mapping(leaf, glyphs, actual_text, UA, at, collector))
            {
                collector.record_pass(UA);
            }
        }
    }
    collector.record_passes_of("text-language", UA_WCAG, page_passes);
    collector.record_passes_of("text-language", &["pdfua"], only_mapped);
}

pub fn check_text(
    model: &StructureModel,
    pages: &[PageContent],
    document_has_lang: bool,
    part: u32,
    collector: &mut IssueCollector,
) {
    let need_lang = !document_has_lang;

    #[cfg(not(target_arch = "wasm32"))]
    if pages.len() >= 2 {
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
                    let ptr = Arc::as_ptr(&leaf.marks) as *const () as usize;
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
                                            check_text_on_page(
                                                page,
                                                |owner| owners_ref[owner],
                                                document_has_lang,
                                                part,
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
    for page in pages {
        check_text_on_page(page, &mut scope, document_has_lang, part, collector);
    }
}

#[inline]
pub(crate) fn page_index_by_number(pages: &[PageContent], page: u32) -> Option<usize> {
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
pub(crate) fn sequence_text(
    pc: &PageContent,
    stream: Option<String>,
    mcid: i64,
    extent: Extent,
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
                text.extend(leaf.strings.items().filter_map(|g| g.text.as_deref()))
            }
            None => {}
        }
    }
    text
}

pub(crate) fn element_text(model: &StructureModel, index: usize, pages: &[PageContent]) -> String {
    let element = &model.elements[index];
    let mut text = String::new();
    for kid in &element.kids {
        match *kid {
            Kid::Element(child) => text.push_str(&element_text(model, child, pages)),
            Kid::Content(k) => {
                if let Some(ContentRef::Mcid {
                    page: Some(page),
                    stream,
                    mcid,
                    ..
                }) = element.content.get(k)
                {
                    if let Some(pc) = page_by_number(pages, *page) {
                        text.push_str(&sequence_text(
                            pc,
                            stream.map(|(n, g)| format!("{n}:{g}")),
                            *mcid,
                            Extent::ALL,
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

/// The page, the owner, and the bounds of a marked-content sequence whose text has a web address,
/// and the address.
type LinkCandidate<'a> = (u32, Option<&'a str>, Option<Bounds>, String);

/// Finds the web addresses in the marked-content sequences of one page.
fn collect_link_candidates_on_page<'a>(
    pc: &'a PageContent,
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
        let mut words = text_str.split_whitespace();
        let address = quoted(words.find(|w| contains_link(w)).unwrap_or(text_str));
        let bounds = pc.bounds_of(leaves.iter().map(|&(l, _)| l));
        let on_page = bounds.zip(crop).is_some_and(|(e, c)| {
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
        out.push((pc.page_number, mark.owner.as_deref(), bounds, address));
    }
}

/// `url-text` (Quality): checks that URLs or e-mail addresses inside tagged,
/// on-page marked-content sequences reside inside a `Link` structure element.
pub fn check_link_text(
    model: &StructureModel,
    pages: &[PageContent],
    collector: &mut IssueCollector,
) {
    let mut judge = |(page_number, owner, bounds, address): LinkCandidate<'_>| {
        if owner.is_some_and(|o| model.owner_attached(o) && model.owner_chain_role(o, "Link")) {
            collector.record_pass(&["quality"]);
        } else {
            collector.add_issue(
                "url-text/no-link",
                "Web address in the text is not a link",
                "failed",
                &["quality"],
                Occurrence::at(Some(page_number), bounds).about(address),
            );
        }
    };

    #[cfg(not(target_arch = "wasm32"))]
    if pages.len() >= 2 {
        let total_leaves: usize = pages.iter().map(|p| p.leaves.len()).sum();
        let workers = std::thread::available_parallelism()
            .map_or(1, usize::from)
            .min(8);
        if workers >= 2 && total_leaves >= 16_384 {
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
                                let mut text_buf = String::new();
                                let mut emitted = crate::fasthash::FastSet::default();
                                let mut out = Vec::new();
                                for pc in &pages[s..e] {
                                    collect_link_candidates_on_page(
                                        pc,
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
                chunks.into_iter().flatten().for_each(judge);
                return;
            }
        }
    }

    let mut text_buf = String::new();
    let mut emitted: crate::fasthash::FastSet<Option<u64>> = Default::default();
    let mut found = Vec::new();
    for pc in pages {
        collect_link_candidates_on_page(pc, &mut text_buf, &mut emitted, &mut found);
        found.drain(..).for_each(&mut judge);
    }
}

/// Whether readers get another text for content with these marks.
pub(super) fn is_replaced(model: &StructureModel, marks: &[Arc<Mark>]) -> bool {
    marks.iter().any(|m| m.actual_text.is_some()) || mark_scope(model, marks, b"ActualText")
}

fn mark_scope(model: &StructureModel, marks: &[Arc<Mark>], key: &[u8]) -> bool {
    marks.iter().any(|m| {
        let owned = m
            .owner
            .as_deref()
            .filter(|o| m.mcid.is_some() && model.owner_attached(o));
        let own = if key == b"ActualText" {
            m.actual_text.is_some()
        } else {
            m.declares_language() && owned.is_none()
        };
        (own && m.tag == "Span") || owned.is_some_and(|o| model.owner_chain_has(o, key))
    })
}

/// Checks `part-language`: `/Lang` of an element or a sequence is a code that software knows.
fn check_part_languages(
    model: &StructureModel,
    pages: &[PageContent],
    collector: &mut IssueCollector,
) {
    let mut judge = |owner: &str, tag: &str, place: Occurrence| {
        let place = || place.about(format!("The {owner}'s {}", language::describe(tag)));
        match Tag::read(tag).problem() {
            Some((finding, problem, status)) => collector.add_issue(
                &format!("part-language/{finding}"),
                &format!("Language of part of the content {problem}"),
                status,
                UA_WCAG,
                place(),
            ),
            None if language::ends_in_zero(tag) => {
                collector.add_issue(
                    "part-language/zero-byte",
                    &format!("Language of part of the content {}", language::ENDS_IN_ZERO),
                    "failed",
                    UA,
                    place(),
                );
                collector.record_pass_of("part-language", WCAG);
            }
            None => collector.record_pass_of("part-language", UA_WCAG),
        }
    };
    for index in 0..model.elements.len() {
        let dict = model.dict(index);
        let tag = dict.and_then(|dict| language::entry(model.doc, dict));
        if let Some(tag) = tag.filter(|tag| Tag::read(tag) != Tag::Empty) {
            judge("element", &tag, model.place(index));
        }
    }
    for page in pages {
        // The wrong tags by the number of their sequence, with the place of the content.
        let mut wrong: BTreeMap<u64, (&str, Option<Bounds>)> = BTreeMap::new();
        let mut without: Option<*const [Arc<Mark>]> = None;
        for leaf in &page.leaves {
            let marks = Arc::as_ptr(&leaf.marks);
            if without == Some(marks) {
                continue;
            }
            without = Some(marks);
            for mark in leaf.marks.iter().filter(|m| m.tag == "Span") {
                let (Some(sequence), Some(tag)) = (mark.seq, mark.lang.as_deref()) else {
                    continue;
                };
                if Tag::read(tag).problem().is_some() || language::ends_in_zero(tag) {
                    without = None;
                    let (_, bounds) = wrong.entry(sequence).or_insert((tag, None));
                    for r in leaf.rects.iter().flatten() {
                        *bounds = union(*bounds, *r);
                    }
                }
            }
        }
        for (tag, bounds) in wrong.into_values() {
            let place = Occurrence::at(Some(page.page_number), bounds);
            judge("sequence", tag, place);
        }
    }
}

/// Checks `alt-language`, `actual-text-language`, and `expansion-language`, and the languages
/// that parts of the content declare.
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
    check_part_languages(model, pages, collector);
    for index in 0..model.elements.len() {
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
                collector.record_pass_of(id, UA_WCAG);
            } else {
                collector.add_element_issue(model, index, id, message, "failed", UA_WCAG);
            }
        }
    }
    for page in pages {
        let mut findings: Vec<(&str, &str, Option<Bounds>)> = Vec::new();
        // Where the finding about a sequence is, if there is one.
        let mut seen: HashMap<(u64, &str), Option<usize>> = HashMap::new();
        let mut last_empty_ptr: Option<usize> = None;
        for leaf in &page.leaves {
            if leaf.marks.is_empty() {
                continue;
            }
            let ptr = Arc::as_ptr(&leaf.marks) as *const () as usize;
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
                    if let Entry::Vacant(new) = seen.entry((seq, id)) {
                        let finding = new.insert(None);
                        if id != EXPANSION.0
                            && mark_scope(model, &leaf.marks[..depth], b"ActualText")
                        {
                            continue;
                        }
                        if document_has_lang || mark_scope(model, &leaf.marks[..=depth], b"Lang") {
                            collector.record_pass_of(id, UA_WCAG);
                            continue;
                        }
                        *finding = Some(findings.len());
                        findings.push((id, message, None));
                    }
                    if matches!(leaf.kind, LeafKind::Text | LeafKind::Image) {
                        if let Some(finding) = seen[&(seq, id)] {
                            let bounds = &mut findings[finding].2;
                            for r in leaf.rects.iter().flatten() {
                                *bounds = union(*bounds, *r);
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
            let Some(marks) = page.marks_of(record) else {
                continue;
            };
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
                    || seen.insert((seq, id), None).is_some()
                    || (id != EXPANSION.0 && mark_scope(model, outer, b"ActualText"))
                {
                    continue;
                }
                if document_has_lang || mark_scope(model, marks, b"Lang") {
                    collector.record_pass_of(id, UA_WCAG);
                    continue;
                }
                findings.push((id, message, None));
            }
        }
        for (id, message, bounds) in findings {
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

/// `content-placement` (ISO 14289-1): flags direct marked-content kids of
/// container/grouping structure elements (`TOC`, `Table`, `TR`, `L`, `Document`, `Div`, etc.).
pub fn check_marked_content_position(
    model: &StructureModel,
    pages: &[PageContent],
    collector: &mut IssueCollector,
) {
    for index in 0..model.elements.len() {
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
            let key = (stream.map(|(n, g)| format!("{n}:{g}")), *mcid);
            let Some((pc, leaves)) =
                page_by_number(pages, *page).and_then(|pc| Some((pc, pc.sequences.get(&key)?)))
            else {
                continue;
            };
            let bounds = pc.bounds_of(leaves.iter().copied());
            let place = Occurrence::at(Some(*page), bounds).in_element(index);
            let occurrence = place.about(model.in_element(index));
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

/// Finds the tagged marked-content sequences that lie entirely outside one page.
fn collect_outside_page_findings(pc: &PageContent, out: &mut Vec<(u32, Bounds)>) {
    let Some(page_box) = pc.crop_box.or(pc.media_box) else {
        return;
    };
    type ArtifactSeq = (Option<Bounds>, bool);
    let mut order: Vec<u64> = Vec::new();
    let mut sequences: crate::fasthash::FastMap<u64, ArtifactSeq> = Default::default();
    let mut last_artifact_ptr: Option<usize> = None;
    for leaf in &pc.leaves {
        if leaf.marks.is_empty() {
            continue;
        }
        let ptr = Arc::as_ptr(&leaf.marks) as *const () as usize;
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
        let own = leaf.union().filter(|_| leaf.kind != LeafKind::Form);
        let blank = match leaf.kind {
            LeafKind::Form => true,
            LeafKind::Text => is_blank_outside_text(leaf),
            _ => false,
        };
        for mark in &leaf.marks[..artifact] {
            let Some(seq) = mark.seq else { continue };
            let entry = sequences.entry(seq).or_insert_with(|| {
                order.push(seq);
                (None, true)
            });
            entry.0 = union_all(entry.0.into_iter().chain(own));
            entry.1 &= blank;
        }
    }
    for seq in order {
        let (bounds, blank) = sequences[&seq];
        let Some(located) = bounds else { continue };
        let (l, r, bo, t) = (
            located.left.min(located.right),
            located.left.max(located.right),
            located.bottom.min(located.top),
            located.bottom.max(located.top),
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
pub fn check_content_outside_page(pages: &[PageContent], collector: &mut IssueCollector) {
    let mut report = |(page_number, located): (u32, Bounds)| {
        collector.add_issue(
            "off-page-content/tagged",
            "Tagged content lies outside the visible page",
            "warning",
            &["quality"],
            Occurrence::at(Some(page_number), Some(located)),
        );
    };

    #[cfg(not(target_arch = "wasm32"))]
    if pages.len() >= 2 {
        let total_leaves: usize = pages.iter().map(|p| p.leaves.len()).sum();
        let workers = std::thread::available_parallelism()
            .map_or(1, usize::from)
            .min(8);
        if workers >= 2 && total_leaves >= 16_384 {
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
                                    collect_outside_page_findings(pc, &mut out);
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
                chunks.into_iter().flatten().for_each(report);
                return;
            }
        }
    }

    let mut found = Vec::new();
    for pc in pages {
        collect_outside_page_findings(pc, &mut found);
        found.drain(..).for_each(&mut report);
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
