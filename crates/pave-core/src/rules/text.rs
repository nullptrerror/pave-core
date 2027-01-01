// Copyright 2026 Matias Miranda Noriega (NullPtrError)
// SPDX-License-Identifier: MPL-2.0

//! Checks on painted text and marked-content geometry: Unicode mapping, natural language,
//! untagged links, marked-content placement, and WCAG 2.x luminance math.

use crate::collector::IssueCollector;
use crate::content_model::{union, union_all, Leaf, LeafKind, Mark, PageContent};
use crate::fasthash::{FastMap, FastSet};
use crate::language::{self, Tag};
use crate::models::{Bounds, Occurrence};
use crate::rules::part_2::is_private_use;
use crate::rules::text_runs::TextRun;
use crate::structure_model::{ContentRef, Kid, StructureModel};
use crate::text::Glyph;
use std::collections::hash_map::Entry;
use std::collections::BTreeMap;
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
    /// Whether it is in an `LBody` whose enclosing `LI` has no `Lbl` element.
    in_unlabelled_lbody: bool,
}

#[derive(Clone, Copy, Default)]
struct ElementScope {
    actual_text: bool,
    alt: bool,
    is_label: bool,
    in_unlabelled_lbody: bool,
    nearest_li_has_label: bool,
    in_lbody_since_li: bool,
}

/// Precomputes inherited `/ActualText`, `/Alt`, `Lbl`, and unlabelled-`LBody` flags for every
/// element in one top-down pass, and collects indices of elements with their own `/ActualText`
/// or `/Alt` text overrides.
fn precompute_element_scopes(
    model: &StructureModel,
) -> (Vec<ElementScope>, Vec<usize>, Vec<(usize, bool)>) {
    let n = model.elements.len();
    let mut scopes = vec![ElementScope::default(); n];
    let mut own_actual = Vec::new();
    let mut own_override = Vec::new();
    for i in 0..n {
        let el = &model.elements[i];
        let parent = el.parent.map(|p| scopes[p]).unwrap_or_default();
        let has_own_actual = model.has_text_entry(i, b"ActualText");
        let has_own_alt = model.has_text_entry(i, b"Alt");
        if has_own_actual {
            own_actual.push(i);
        }
        if has_own_actual || has_own_alt {
            own_override.push((i, has_own_alt));
        }
        let actual_text = parent.actual_text || has_own_actual;
        let alt = parent.alt || (has_own_alt && model.has_visible_text(i, b"Alt"));
        let mapped = el.mapped.as_str();
        let is_label = parent.is_label || mapped == "Lbl";
        let (nearest_li_has_label, in_lbody_since_li) = if mapped == "LI" {
            let li_has_label = model
                .kid_elements(i)
                .any(|kid| model.elements[kid].mapped == "Lbl");
            (li_has_label, false)
        } else if mapped == "LBody" {
            (parent.nearest_li_has_label, true)
        } else {
            (parent.nearest_li_has_label, parent.in_lbody_since_li)
        };
        let in_unlabelled_lbody = in_lbody_since_li && !is_label && !nearest_li_has_label;
        scopes[i] = ElementScope {
            actual_text,
            alt,
            is_label,
            in_unlabelled_lbody,
            nearest_li_has_label,
            in_lbody_since_li,
        };
    }
    (scopes, own_actual, own_override)
}

fn owner_scope(
    model: &StructureModel,
    owner: &str,
    need_lang: bool,
    element_scopes: &[ElementScope],
) -> OwnerScope {
    let attached = model.owner_attached(owner);
    let el = model
        .index_of(owner)
        .map(|i| element_scopes[i])
        .unwrap_or_default();
    OwnerScope {
        element_alt: el.alt,
        is_label: el.is_label,
        in_unlabelled_lbody: el.in_unlabelled_lbody,
        attached,
        actual_text: attached && model.owner_chain_has(owner, b"ActualText"),
        lang: need_lang && attached && model.owner_chain_has(owner, b"Lang"),
        element_actual_text: el.actual_text,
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
    in_unlabelled_lbody: bool,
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

/// Whether `/ActualText` provides standard Unicode text rather than private-use or replacement
/// code points.
fn is_usable_actual_text(text: &str) -> bool {
    !text.is_empty()
        && !text
            .chars()
            .any(|c| is_private_use(c) || c == char::REPLACEMENT_CHARACTER)
}

/// Checks `/ActualText` entries on visible structure elements and non-artifact marked-content
/// sequences for U+FFFD or private-use characters that assistive technology cannot interpret.
/// Private-use bullet shapes inside an `Lbl` element stay quiet because list semantics are present.
fn check_actual_text(
    model: &StructureModel,
    pages: &[PageContent],
    own_actual: &[usize],
    collector: &mut IssueCollector,
) {
    const FIRST: u8 = 0xEE;
    const REP_CAPTION: &str =
        "Replacement text (/ActualText) contains U+FFFD, which stands for an unknown character";
    const PUA_CAPTION: &str = "Replacement text (/ActualText) uses a symbol without a standard meaning (private use area); if it says something, replace it with standard text";

    let find_problem =
        |text: &str, in_lbl: bool| -> Option<(&'static str, &'static str, &'static str, char)> {
            if !text.bytes().any(|b| b >= FIRST) {
                return None;
            }
            if text.contains(char::REPLACEMENT_CHARACTER) {
                return Some((
                    "actual-text/replacement",
                    REP_CAPTION,
                    "failed",
                    char::REPLACEMENT_CHARACTER,
                ));
            }
            let c = text
                .chars()
                .find(|&c| is_private_use(c) && c != BLANK && !(in_lbl && BULLETS.contains(&c)))?;
            Some(("actual-text/private-use", PUA_CAPTION, "warning", c))
        };

    for &index in own_actual {
        let Some(text) = model.text_entry(index, b"ActualText") else {
            continue;
        };
        if !text.bytes().any(|b| b >= FIRST) {
            continue;
        }
        let location = model.location(index);
        if location.page_number.is_none() || location.bounds.is_none() {
            continue;
        }
        let overridden = model.ancestors(index).any(|a| {
            model.has_visible_text(a, b"Alt")
                || model
                    .text_entry(a, b"ActualText")
                    .is_some_and(|outer| is_usable_actual_text(&outer))
        });
        if overridden {
            continue;
        }
        let in_lbl = std::iter::once(index)
            .chain(model.ancestors(index))
            .any(|a| model.elements[a].mapped == "Lbl");
        let Some((id, caption, status, ch)) = find_problem(&text, in_lbl) else {
            continue;
        };
        let place = Occurrence {
            context: Some(format!("In /ActualText: U+{:04X}", ch as u32)),
            ..location
        };
        collector.add_issue(id, caption, status, WCAG, model.named(index, place));
    }

    for page in pages {
        #[allow(clippy::type_complexity)]
        let mut found: BTreeMap<
            u64,
            (
                &'static str,
                &'static str,
                &'static str,
                char,
                Option<Bounds>,
                Option<usize>,
            ),
        > = BTreeMap::new();
        let mut last_clean: Option<*const [Arc<Mark>]> = None;
        for leaf in &page.leaves {
            if leaf.artifact || leaf.marks.is_empty() {
                continue;
            }
            let ptr = Arc::as_ptr(&leaf.marks);
            if last_clean == Some(ptr) {
                continue;
            }
            if !leaf.marks.iter().any(|m| {
                m.actual_text
                    .as_deref()
                    .is_some_and(|t| t.bytes().any(|b| b >= FIRST))
            }) {
                last_clean = Some(ptr);
                continue;
            }
            let owner = leaf
                .mcid_mark()
                .and_then(|m| m.owner.as_deref())
                .and_then(|o| model.index_of(o));
            for (depth, mark) in leaf.marks.iter().enumerate() {
                let Some(text) = mark.actual_text.as_deref() else {
                    continue;
                };
                if !text.bytes().any(|b| b >= FIRST) {
                    continue;
                }
                let Some(seq) = mark.seq else {
                    continue;
                };
                if let Some(entry) = found.get_mut(&seq) {
                    for r in leaf.rects.iter().flatten() {
                        entry.4 = union(entry.4, *r);
                    }
                    continue;
                }
                let outer_replaces = leaf.marks[..depth].iter().any(|outer| {
                    outer.alt.as_deref().is_some_and(|a| !a.trim().is_empty())
                        || outer
                            .actual_text
                            .as_deref()
                            .is_some_and(is_usable_actual_text)
                });
                if outer_replaces {
                    continue;
                }
                let owner_handles = owner.is_some_and(|idx| {
                    std::iter::once(idx).chain(model.ancestors(idx)).any(|a| {
                        model.has_visible_text(a, b"Alt") || model.has_text_entry(a, b"ActualText")
                    })
                });
                if owner_handles {
                    continue;
                }
                let in_lbl = owner.is_some_and(|idx| {
                    std::iter::once(idx)
                        .chain(model.ancestors(idx))
                        .any(|a| model.elements[a].mapped == "Lbl")
                });
                let Some((id, caption, status, ch)) = find_problem(text, in_lbl) else {
                    continue;
                };
                let mut bounds = None;
                for r in leaf.rects.iter().flatten() {
                    bounds = union(bounds, *r);
                }
                found.insert(seq, (id, caption, status, ch, bounds, owner));
            }
        }
        for (id, caption, status, ch, bounds, owner) in found.into_values() {
            let mut place = Occurrence::at(Some(page.page_number), bounds)
                .about(format!("In /ActualText: U+{:04X}", ch as u32));
            if let Some(owner) = owner {
                place = model.named(owner, place.in_element(owner));
            }
            collector.add_issue(id, caption, status, WCAG, place);
        }
    }
}

/// Whether a string has a character that readers cannot make sense of although it has a Unicode
/// value: U+FFFD, or one of a private use area. No text stands for the string.
fn check_meaning(
    leaf: &Leaf,
    glyphs: &[Glyph],
    is_label: bool,
    in_unlabelled_lbody: bool,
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
    let mut saw_alnum = false;
    let symbol = glyphs
        .iter()
        .filter_map(|glyph| glyph.text.as_deref())
        .flat_map(str::chars)
        .find(|&c| {
            let is_plain =
                c == BLANK || (BULLETS.contains(&c) && !in_unlabelled_lbody && !saw_alnum);
            let hit = is_private_use(c) && !is_label && !is_plain;
            saw_alnum |= c.is_alphanumeric();
            hit
        });
    let Some(c) = symbol else {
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
                    in_unlabelled_lbody: element.is_some_and(|e| e.in_unlabelled_lbody),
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
        let check_meaning_here = !(leaf.artifact || actual_text || scope.alt);
        let check_dingbat = !leaf.to_unicode && !actual_text;
        let check_bytes = leaf.to_unicode || check_meaning_here;
        for i in 0..leaf.rects.len() {
            let glyphs = leaf.strings.get(i);
            if let Some(glyphs) = glyphs.as_ref() {
                // Fast single-pass scan over the string's glyphs: in the common clean case
                // (all mapped, no NUL/0xEE+ bytes, no dingbats), skip all slow-path rescans.
                let mut needs_slow = glyphs.is_empty();
                if !needs_slow {
                    for g in glyphs.iter() {
                        let Some(t) = &g.text else {
                            if !actual_text {
                                needs_slow = true;
                                break;
                            }
                            continue;
                        };
                        if check_dingbat && g.is_dingbat {
                            needs_slow = true;
                            break;
                        }
                        if check_bytes {
                            let bytes = t.as_bytes();
                            if bytes.len() == 1 {
                                if bytes[0].wrapping_sub(1) >= 0xED {
                                    needs_slow = true;
                                    break;
                                }
                            } else if bytes.iter().any(|&b| b.wrapping_sub(1) >= 0xED) {
                                needs_slow = true;
                                break;
                            }
                        }
                    }
                }
                if !needs_slow {
                    page_passes += 1;
                } else {
                    let at = || Occurrence::at(Some(page_number), leaf.bounds(i));
                    if check_mapping(leaf, glyphs, actual_text, UA_WCAG, at, collector) {
                        let is_clear = !check_meaning_here
                            || check_meaning(
                                leaf,
                                glyphs,
                                scope.is_label,
                                scope.in_unlabelled_lbody,
                                part,
                                at,
                                collector,
                            );
                        page_passes += usize::from(is_clear);
                        only_mapped += usize::from(!is_clear);
                    }
                }
            }
            if !no_actual_scope {
                if !has_doc_lang {
                    let run = &mut runs[usize::from(leaf.artifact)];
                    report(run.take(page_number), standards, collector);
                }
                continue;
            }
            if glyphs.is_none() {
                continue;
            }
            if has_lang {
                page_passes += 1;
                if !has_doc_lang {
                    let run = &mut runs[usize::from(leaf.artifact)];
                    report(run.take(page_number), standards, collector);
                }
            } else {
                let run = &mut runs[usize::from(leaf.artifact)];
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

/// Bytes in `0x80..=0x9F` where Windows-1252 punctuation/symbols decode to unrelated characters
/// under PDFDocEncoding (ISO 32000-1, 7.9.2.2 and Annex D, Table D.2).
/// Returns `(win1252_char, pdfdoc_char)`.
#[inline]
fn win1252_pdfdoc_collision(byte: u8) -> Option<(char, char)> {
    Some(match byte {
        0x80 => ('\u{20AC}', '\u{2022}'), // € -> •
        0x85 => ('\u{2026}', '\u{2013}'), // … -> –
        0x91 => ('\u{2018}', '\u{201A}'), // ‘ -> ‚
        0x92 => ('\u{2019}', '\u{2122}'), // ’ -> ™
        0x93 => ('\u{201C}', '\u{FB01}'), // “ -> ﬁ
        0x94 => ('\u{201D}', '\u{FB02}'), // ” -> ﬂ
        0x95 => ('\u{2022}', '\u{0141}'), // • -> Ł
        0x96 => ('\u{2013}', '\u{0152}'), // – -> Œ
        0x97 => ('\u{2014}', '\u{0160}'), // — -> Š
        0x99 => ('\u{2122}', '\u{017D}'), // ™ -> Ž
        _ => return None,
    })
}

/// Checks PDFDocEncoding `/Alt` and `/ActualText` strings on visible text-bearing structure
/// elements for Windows-1252 bytes (`0x80..=0x9F`) that decode to unrelated characters while the
/// element's own visible page text carries the corresponding Windows-1252 character.
fn check_actual_text_encoding(
    model: &StructureModel,
    pages: &[PageContent],
    own_override: &[(usize, bool)],
    collector: &mut IssueCollector,
) {
    const CAPTION: &str =
        "Alternative or replacement text uses Windows-1252 bytes in a PDFDocEncoding string, producing wrong characters";
    // Shared indirect string objects may be referenced by thousands of elements; cache raw slice
    // pointers known to contain no PDFDocEncoding/Win1252 collision bytes within MAX_TEXT_BYTES.
    let mut clean_strings: FastSet<usize> = Default::default();

    for &(index, has_own_alt) in own_override {
        let Some(dict) = model.dict(index) else {
            continue;
        };
        let mut candidate: Option<(&[u8], &lopdf::Object, &[u8])> = None;
        if has_own_alt {
            if let Some(obj) = crate::pdf_utils::get_dict_entry(model.doc, dict, b"Alt") {
                if let lopdf::Object::String(bytes, _) = obj {
                    let ptr = bytes.as_ptr() as usize;
                    if !clean_strings.contains(&ptr) {
                        let prefix = &bytes[..bytes.len().min(crate::pdf_utils::MAX_TEXT_BYTES)];
                        if prefix.starts_with(b"\xFE\xFF")
                            || prefix.starts_with(b"\xEF\xBB\xBF")
                            || !prefix
                                .iter()
                                .any(|&b| win1252_pdfdoc_collision(b).is_some())
                        {
                            clean_strings.insert(ptr);
                        } else if model.has_visible_text(index, b"Alt") {
                            candidate = Some((b"Alt", obj, prefix));
                        }
                    }
                }
            }
        }
        if candidate.is_none()
            && model.has_text_entry(index, b"ActualText")
            && !(has_own_alt && model.has_visible_text(index, b"Alt"))
        {
            if let Some(obj) = crate::pdf_utils::get_dict_entry(model.doc, dict, b"ActualText") {
                if let lopdf::Object::String(bytes, _) = obj {
                    let ptr = bytes.as_ptr() as usize;
                    if !clean_strings.contains(&ptr) {
                        let prefix = &bytes[..bytes.len().min(crate::pdf_utils::MAX_TEXT_BYTES)];
                        if prefix.starts_with(b"\xFE\xFF")
                            || prefix.starts_with(b"\xEF\xBB\xBF")
                            || !prefix
                                .iter()
                                .any(|&b| win1252_pdfdoc_collision(b).is_some())
                        {
                            clean_strings.insert(ptr);
                        } else {
                            candidate = Some((b"ActualText", obj, prefix));
                        }
                    }
                }
            }
        }
        let Some((key, obj, prefix)) = candidate else {
            continue;
        };
        let location = model.location(index);
        if location.page_number.is_none() || location.bounds.is_none() {
            continue;
        }
        let overridden = model.ancestors(index).any(|a| {
            model.has_visible_text(a, b"Alt")
                || model
                    .text_entry(a, b"ActualText")
                    .is_some_and(|outer| is_usable_actual_text(&outer))
        });
        if overridden {
            continue;
        }
        let Some(decoded) = crate::pdf_utils::get_str(obj) else {
            continue;
        };
        let visible = element_text(model, index, pages);
        if visible.is_empty() {
            continue;
        }
        let Some((byte, win_ch, pdfdoc_ch)) = prefix.iter().find_map(|&b| {
            let (win_ch, pdfdoc_ch) = win1252_pdfdoc_collision(b)?;
            (visible.contains(win_ch) && !visible.contains(pdfdoc_ch) && !decoded.contains(win_ch))
                .then_some((b, win_ch, pdfdoc_ch))
        }) else {
            continue;
        };
        let key_name = if key == b"Alt" { "/Alt" } else { "/ActualText" };
        let place = Occurrence {
            context: Some(format!(
                "In {key_name}: byte 0x{byte:02X} decodes as '{pdfdoc_ch}' (U+{:04X}) instead of '{win_ch}' (U+{:04X})",
                pdfdoc_ch as u32, win_ch as u32
            )),
            ..location
        };
        collector.add_issue(
            "actual-text/encoding",
            CAPTION,
            "warning",
            WCAG,
            model.named(index, place),
        );
    }
}

pub fn check_text(
    model: &StructureModel,
    pages: &[PageContent],
    document_has_lang: bool,
    part: u32,
    collector: &mut IssueCollector,
) {
    let (element_scopes, own_actual, own_override) = precompute_element_scopes(model);
    check_actual_text(model, pages, &own_actual, collector);
    check_actual_text_encoding(model, pages, &own_override, collector);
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
                                    owner_scope(model, owner, need_lang, &element_scopes)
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
                let list = collector.lists_locations();
                let n_tasks = slices.len();
                let active_workers = workers.min(n_tasks);
                let next_task = std::sync::atomic::AtomicUsize::new(0);
                let slices_ref = &slices;
                let next_ref = &next_task;
                let mut results: Vec<Option<IssueCollector>> = (0..n_tasks).map(|_| None).collect();
                let run_worker = || {
                    let mut mine = Vec::new();
                    loop {
                        let idx = next_ref.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                        if idx >= n_tasks {
                            break;
                        }
                        let mut c = IssueCollector::with_locations(list);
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
                };
                let partial_lists: Vec<Vec<(usize, IssueCollector)>> =
                    std::thread::scope(|scope| {
                        let handles: Vec<_> = (1..active_workers)
                            .map(|_| scope.spawn(run_worker))
                            .collect();
                        let mut out = Vec::with_capacity(active_workers);
                        out.push(run_worker());
                        for h in handles {
                            out.push(h.join().unwrap_or_else(|p| std::panic::resume_unwind(p)));
                        }
                        out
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

    let mut owners: crate::fasthash::FastMap<&str, OwnerScope> = Default::default();
    let mut scope = |owner| {
        *owners
            .entry(owner)
            .or_insert_with(|| owner_scope(model, owner, need_lang, &element_scopes))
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

/// Appends the text of a marked-content sequence within `extent` into `text`.
pub(crate) fn append_sequence_text(
    pc: &PageContent,
    stream: Option<(u32, u16)>,
    mcid: i64,
    extent: Extent,
    text: &mut String,
) {
    if let Some(own) = pc.sequence_text(stream, mcid) {
        text.push_str(own);
        return;
    }
    let Some(leaves) = pc.sequence_leaves(stream, mcid) else {
        return;
    };
    let start_len = text.len();
    let mut emitted: Option<FastSet<Option<u64>>> = None;
    for &l in leaves.iter().take(extent.leaves) {
        if text.len() - start_len >= extent.bytes {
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
                if emitted
                    .get_or_insert_with(FastSet::default)
                    .insert(mark.seq)
                {
                    text.push_str(mark.alt.as_ref().or(mark.actual_text.as_ref()).unwrap());
                }
            }
            None if leaf.kind == LeafKind::Text => {
                text.extend(leaf.strings.items().filter_map(|g| g.text.as_deref()));
            }
            None => {}
        }
    }
}

fn append_element_text(
    model: &StructureModel,
    index: usize,
    pages: &[PageContent],
    text: &mut String,
) {
    let element = &model.elements[index];
    for kid in &element.kids {
        match *kid {
            Kid::Element(child) => append_element_text(model, child, pages, text),
            Kid::Content(k) => {
                if let Some(ContentRef::Mcid {
                    page: Some(page),
                    stream,
                    mcid,
                    ..
                }) = element.content.get(k)
                {
                    if let Some(pc) = page_by_number(pages, *page) {
                        append_sequence_text(pc, *stream, *mcid, Extent::ALL, text);
                    }
                }
            }
        }
    }
}

pub(crate) fn element_text(model: &StructureModel, index: usize, pages: &[PageContent]) -> String {
    let mut text = String::new();
    append_element_text(model, index, pages, &mut text);
    text
}

/// Whether readers get another text for content with these marks.
pub(super) fn is_replaced(model: &StructureModel, marks: &[Arc<Mark>]) -> bool {
    marks.iter().any(|m| m.actual_text.is_some()) || mark_scope(model, marks, b"ActualText")
}

/// Whether content with these marks has non-empty `/Alt` text or sits inside a list label (`Lbl`).
pub(super) fn is_alt_or_label(model: &StructureModel, marks: &[Arc<Mark>]) -> bool {
    let has_mark_alt = marks
        .iter()
        .any(|m| m.alt.as_deref().is_some_and(|a| !a.trim().is_empty()));
    if has_mark_alt {
        return true;
    }
    marks.iter().any(|m| {
        let Some(owner) = m
            .owner
            .as_deref()
            .filter(|o| m.mcid.is_some() && model.owner_attached(o))
        else {
            return false;
        };
        if model.owner_chain_has(owner, b"Alt") {
            return true;
        }
        let Some(idx) = model.index_of(owner) else {
            return false;
        };
        std::iter::once(idx)
            .chain(model.ancestors(idx))
            .any(|i| model.elements[i].mapped == "Lbl")
    })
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
        let mut seen: FastMap<(u64, &str), Option<usize>> = FastMap::default();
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
            let Some((pc, leaves)) = page_by_number(pages, *page)
                .and_then(|pc| Some((pc, pc.sequence_leaves(*stream, *mcid)?)))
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

/// Whether a text outside of a page is nothing that somebody hears. Some programs put a blank or a
/// `|` there.
#[inline]
fn is_blank_outside_text(leaf: &Leaf) -> bool {
    let is_bar = |g: &Glyph| {
        g.text
            .as_deref()
            .is_some_and(|t| t.chars().all(|c| c == '|'))
    };
    leaf.strings.items().all(|g| g.is_blank() || is_bar(g))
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
