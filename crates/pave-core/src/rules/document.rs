// Copyright 2026 Matias Miranda Noriega (NullPtrError)
// SPDX-License-Identifier: MPL-2.0

//! Document-wide checks: parsability, dates, bookmarks, role mapping, list items,
//! optional content configuration, and structural defect reporting.

use crate::collector::IssueCollector;
use crate::context::ValidationContext;
use crate::fasthash::{FastMap, FastSet};
use crate::models::{quoted, Occurrence};
use crate::pdf_utils::*;
use crate::role_map::{structure_type, type_name};
use crate::rules::destinations::Destinations;
use crate::rules::lists::trimmed;
use crate::structure_model::StructureModel;
use lopdf::{Dictionary, LostPage};
use std::collections::BTreeSet;

const UA: &[&str] = &["pdfua"];
const UA_WCAG: &[&str] = &["pdfua", "wcag"];
/// What unread pages leave open.
const ALL: &[&str] = &["pdfua", "wcag", "quality"];

/// PDF 1.7 standard structure types (ISO 32000-1, 14.8.4).
pub const STANDARD_TYPES: &[&str] = &[
    "Document",
    "Part",
    "Art",
    "Sect",
    "Div",
    "BlockQuote",
    "Caption",
    "TOC",
    "TOCI",
    "Index",
    "NonStruct",
    "Private",
    "P",
    "H",
    "H1",
    "H2",
    "H3",
    "H4",
    "H5",
    "H6",
    "L",
    "LI",
    "Lbl",
    "LBody",
    "Table",
    "TR",
    "TH",
    "TD",
    "THead",
    "TBody",
    "TFoot",
    "Span",
    "Quote",
    "Note",
    "Reference",
    "BibEntry",
    "Code",
    "Link",
    "Annot",
    "Ruby",
    "RB",
    "RT",
    "RP",
    "Warichu",
    "WT",
    "WP",
    "Figure",
    "Formula",
    "Form",
];

/// Reports colour operators whose operand count does not match their colour space (ISO 32000-1, 8.6.8).
pub fn check_colour_operands(
    pages: &[crate::content_model::PageContent],
    collector: &mut IssueCollector,
) {
    for page in pages {
        let mut seen = FastSet::default();
        for message in &page.invalid_colours {
            if seen.insert(message) {
                collector.add_issue(
                    "file-syntax/colour-operands",
                    message,
                    "failed",
                    UA,
                    Occurrence::page(page.page_number),
                );
            }
        }
    }
}

/// Reports streams whose `stream` keyword is followed by a lone CR (ISO 32000-1, 7.3.8.1)
/// that were not already reported as page content defects.
pub fn check_stream_defects(
    doc: &lopdf::Document,
    pages: &[crate::content_model::PageContent],
    collector: &mut IssueCollector,
) {
    let reported: FastSet<&str> = pages
        .iter()
        .flat_map(|p| p.content_defects.iter().map(String::as_str))
        .collect();
    for (&id, object) in &doc.objects {
        if !matches!(object, lopdf::Object::Stream(s) if s.lone_cr_eol) {
            continue;
        }
        let message = crate::content_model::lone_cr_defect(id);
        if !reported.contains(message.as_str()) {
            collector.add_issue(
                "file-syntax/stream",
                &message,
                "failed",
                UA,
                Occurrence::document(),
            );
        }
    }
}

/// Reports streams whose `/Length` is wrong (ISO 32000-1, 7.3.8.2). They are read to their end.
pub fn check_stream_lengths(doc: &lopdf::Document, collector: &mut IssueCollector) {
    for (&(number, generation), object) in &doc.objects {
        if matches!(object, lopdf::Object::Stream(stream) if stream.wrong_length) {
            collector.add_issue(
                "file-syntax/stream-length",
                "Stream whose /Length is not the length of its data (ISO 32000-1, 7.3.8.2)",
                "failed",
                UA,
                Occurrence {
                    context: Some(format!("Object {number} {generation}")),
                    ..Occurrence::document()
                },
            );
        }
    }
}

/// Reports objects that are damaged, so that only a part of them was read (ISO 32000-1, 7.3).
pub fn check_damaged_objects(doc: &lopdf::Document, collector: &mut IssueCollector) {
    for ((number, generation), damage) in &doc.damaged_objects {
        collector.add_issue(
            "file-syntax/damaged-object",
            "Object is damaged and was read only in part",
            "failed",
            UA,
            Occurrence {
                context: Some(format!("Object {number} {generation}: {damage}")),
                ..Occurrence::document()
            },
        );
    }
}

/// Reports content-stream syntax/state/CMap defects detected while analysing pages.
pub fn check_content_defects(
    pages: &[crate::content_model::PageContent],
    collector: &mut IssueCollector,
) {
    collector.record_passes(UA, pages.len());
    for page in pages {
        let mut seen = FastSet::default();
        for message in page.content_defects.iter().filter(|m| seen.insert(*m)) {
            collector.add_issue(
                "file-syntax/content-stream",
                message,
                "failed",
                UA,
                Occurrence::page(page.page_number),
            );
        }
        for part in &page.unread {
            let reason = part.trim_start_matches("SEMANTIC_PDF_INVALID: ");
            collector.add_unchecked(
                "page-content/not-checked",
                &format!("Page content could not be fully checked: {reason}"),
                ALL,
                Occurrence::page(page.page_number),
            );
        }
    }
}

/// Reports structural and kid-list defects recovered during lenient traversal (ISO 32000-1).
pub fn check_structure_kids(
    model: &StructureModel,
    pages: &[crate::content_model::PageContent],
    collector: &mut IssueCollector,
) {
    crate::rules::marked_ids::check_marked_identifiers(model, pages, collector);
    let by_number: FastMap<u32, &crate::content_model::PageContent> = pages
        .iter()
        .filter(|p| p.unread.is_empty())
        .map(|p| (p.page_number, p))
        .collect();
    let mut streams: FastMap<u32, FastSet<&str>> = Default::default();
    for repeated in &model.repeated {
        let (id, message) = if repeated.above {
            (
                "file-syntax/structure-loop",
                "Structure element is one of its own descendants (ISO 32000-1, 14.7.2)",
            )
        } else {
            (
                "file-syntax/structure-parents",
                "Structure element is listed as a kid more than once (ISO 32000-1, Table 323)",
            )
        };
        let location = model.place(repeated.element);
        collector.add_issue(id, message, "failed", UA, location);
    }
    for &index in &model.too_deep {
        collector.add_unchecked(
            "structure-tree/not-checked",
            "Structure elements nested too deeply could not be checked",
            ALL,
            model.place(index),
        );
    }
    for &index in &model.unread_kids {
        collector.add_unchecked(
            "structure-tree/not-checked",
            "Structure elements share long lists of kids, which were not read for all of them",
            ALL,
            model.place(index),
        );
    }
    for (index, element) in model.elements.iter().enumerate() {
        for (id, message) in model.structure_defects(index) {
            let location = model.place(index);
            collector.add_issue(id, &message, "failed", UA, location);
        }
        let missing = element.content.iter().find_map(|c| {
            let crate::structure_model::ContentRef::Mcid {
                page: Some(page),
                stream,
                mcid,
                ..
            } = c
            else {
                return None;
            };
            let pc = by_number.get(page)?;
            let stream = crate::content_model::PageContent::stream_key(*stream);
            if let Some(ref stream_id) = stream {
                let page_streams = streams.entry(*page).or_insert_with(|| {
                    pc.sequences
                        .keys()
                        .filter_map(|(s, _)| s.as_deref())
                        .collect()
                });
                if !page_streams.contains(stream_id.as_str()) {
                    return None;
                }
            }
            (!pc.sequences.contains_key(&(stream.clone(), *mcid))).then_some((*page, stream, *mcid))
        });
        if let Some((page, stream, mcid)) = missing {
            let place = stream.map_or(format!("the content of page {page}"), |s| {
                format!("content stream {} on page {page}", s.replace(':', " "))
            });
            let at = Occurrence {
                context: Some(format!("Identifier {mcid} is not in {place}")),
                ..model.location(index)
            };
            collector.add_issue(
                "file-syntax/marked-content-missing",
                "Structure element whose marked content is missing (ISO 32000-1, 14.7.4.2)",
                "failed",
                UA,
                model.named(index, at),
            );
        }
        if element.content.iter().any(|c| {
            matches!(
                c,
                crate::structure_model::ContentRef::Objr {
                    unindexed: true,
                    ..
                }
            )
        }) {
            collector.add_issue(
                "file-syntax/structure-page-unlisted",
                "Object reference whose page (Pg) is not a page of the document (ISO 32000-1, 14.7.4.3)",
                "failed",
                UA,
                model.place(index),
            );
        }
    }
    use crate::structure_model::{INVALID_KID, MCR_PG_NULL, PG_NOT_SET};
    for (index, defect) in model.kid_defects() {
        let (id, message) = match defect {
            PG_NOT_SET => (
                "file-syntax/structure-page-missing",
                "Structure element with marked-content kids has no page (Pg) (ISO 32000-1, 14.7.4.2)",
            ),
            MCR_PG_NULL => (
                "file-syntax/structure-page-missing",
                "Marked-content reference without a page (Pg) in a structure element without one (ISO 32000-1, 14.7.4.2)",
            ),
            INVALID_KID => (
                "file-syntax/structure-kid",
                "Structure element kid that is no marked-content identifier, structure element, marked-content reference or object reference (ISO 32000-1, 14.7.2)",
            ),
            _ => continue,
        };
        let location = model.place(index);
        collector.add_issue(id, message, "failed", UA, location);
    }
}

/// Validates Info `/ModDate` (ISO 32000-2, 7.9.4) and XMP `xmp:ModifyDate` (ISO 8601). PDF/UA
/// asks for a valid file, but a wrong date keeps nobody from reading it: it is a warning.
pub fn check_dates(doc: &lopdf::Document, collector: &mut IssueCollector) {
    let report =
        |collector: &mut IssueCollector, id: &str, caption: &str, key: &str, date: &str| {
            let mut context = format!("{key} is {}", if date.is_empty() { "empty" } else { date });
            if let Some((end, _)) = context.char_indices().nth(80) {
                context.truncate(end);
            }
            let place = Occurrence {
                context: Some(context),
                ..Occurrence::document()
            };
            collector.add_issue(id, caption, "warning", &["pdfua"], place);
        };
    let info = doc.trailer.get_opt(b"Info").and_then(|i| get_dict(doc, i));
    if let Some(date) = info
        .and_then(|i| get_dict_entry(doc, i, b"ModDate"))
        .and_then(get_str)
    {
        if is_pdf_date(&date) {
            collector.record_pass(UA);
        } else {
            report(
                collector,
                "file-syntax/date",
                "Date does not follow the PDF date format (ISO 32000-1, 7.9.4)",
                "ModDate",
                &date,
            );
        }
    }
    let Some(date) = crate::rules::catalog::xmp_modify_date(doc).filter(|d| !d.is_empty()) else {
        return;
    };
    if !is_xmp_date(&date) {
        report(
            collector,
            "file-syntax/xmp-date",
            "Date does not follow the XMP date format",
            "xmp:ModifyDate",
            &date,
        );
    }
}

/// Validates ISO 8601 XMP date syntax: `YYYY[-MM[-DD[Thh:mm[:ss[.f+]][Z|+hh:mm|-hh:mm]]]]`.
fn is_xmp_date(text: &str) -> bool {
    let chars: Vec<char> = text.chars().collect();
    let mut at = 0;
    let digits = |n: usize, at: &mut usize| -> Option<u32> {
        if *at + n > chars.len() {
            return None;
        }
        let mut v = 0;
        for _ in 0..n {
            let c = chars[*at];
            *at += 1;
            if !c.is_ascii_digit() {
                return None;
            }
            v = v * 10 + c.to_digit(10)?;
        }
        Some(v)
    };
    let next = |at: &mut usize| -> Option<char> {
        let c = chars.get(*at).copied();
        if c.is_some() {
            *at += 1;
        }
        c
    };
    let Some(year) = digits(4, &mut at).filter(|&y| y > 0) else {
        return false;
    };
    let Some(c) = next(&mut at) else {
        return true;
    };
    let Some(month) = (c == '-')
        .then(|| digits(2, &mut at))
        .flatten()
        .filter(|m| (1..=12).contains(m))
    else {
        return false;
    };
    let Some(c) = next(&mut at) else {
        return true;
    };
    let leap = year % 4 == 0 && (year % 100 != 0 || year % 400 == 0);
    let days = [
        31,
        if leap { 29 } else { 28 },
        31,
        30,
        31,
        30,
        31,
        31,
        30,
        31,
        30,
        31,
    ][month as usize - 1];
    if c != '-' || !digits(2, &mut at).is_some_and(|d| (1..=days).contains(&d)) {
        return false;
    }
    let Some(c) = next(&mut at) else {
        return true;
    };
    if c != 'T'
        || !digits(2, &mut at).is_some_and(|h| h <= 23)
        || next(&mut at) != Some(':')
        || !digits(2, &mut at).is_some_and(|m| m <= 59)
    {
        return false;
    }
    let Some(mut c) = next(&mut at) else {
        return true;
    };
    if c == ':' {
        if !digits(2, &mut at).is_some_and(|s| s <= 59) {
            return false;
        }
        let Some(after) = next(&mut at) else {
            return true;
        };
        c = after;
        if c == '.' {
            if !next(&mut at).is_some_and(|d| d.is_ascii_digit()) {
                return false;
            }
            loop {
                match next(&mut at) {
                    None => return true,
                    Some(d) if d.is_ascii_digit() => continue,
                    Some(d) => {
                        c = d;
                        break;
                    }
                }
            }
        }
    }
    match c {
        'Z' => next(&mut at).is_none(),
        '+' | '-' => {
            digits(2, &mut at).is_some_and(|h| h <= 23)
                && next(&mut at) == Some(':')
                && digits(2, &mut at).is_some_and(|m| m <= 59)
                && next(&mut at).is_none()
        }
        _ => false,
    }
}

/// Validates PDF date syntax (ISO 32000-2, 7.9.4): `D:YYYY[MM[DD[HH[mm[SS[O[HH['[mm[']]]]]]]]]]`,
/// ensuring UTC-adjusted timestamps remain within the 4-digit Gregorian range `0001..=9999`.
fn is_pdf_date(text: &str) -> bool {
    let chars: Vec<char> = text.chars().collect();
    let field = |at: &mut usize| -> Result<Option<u32>, ()> {
        let Some(&first) = chars.get(*at) else {
            return Ok(None);
        };
        let second = chars.get(*at + 1).copied();
        *at += 2;
        match (first.to_digit(10), second.and_then(|c| c.to_digit(10))) {
            (Some(a), Some(b)) => Ok(Some(a * 10 + b)),
            _ => Err(()),
        }
    };
    if chars.len() < 6 || chars[0] != 'D' || chars[1] != ':' {
        return false;
    }
    let Some(year) = chars[2..6]
        .iter()
        .map(|c| c.to_digit(10))
        .collect::<Option<Vec<u32>>>()
        .map(|d| d.iter().fold(0, |y, &d| y * 10 + d))
    else {
        return false;
    };
    if year == 0 {
        return false;
    }
    let mut at = 6;
    let leap = (year % 4 == 0 && year % 100 != 0) || year % 400 == 0;
    let mut month = 0;
    let mut fields = [0u32; 5];
    for (k, valid) in [
        (0, 1..=12u32),
        (1, 1..=31),
        (2, 0..=23),
        (3, 0..=59),
        (4, 0..=59),
    ] {
        match field(&mut at) {
            Ok(None) => return true,
            Ok(Some(v)) => {
                let days = match month {
                    2 => {
                        if leap {
                            29
                        } else {
                            28
                        }
                    }
                    4 | 6 | 9 | 11 => 30,
                    _ => 31,
                };
                if !valid.contains(&v) || (k == 1 && v > days) {
                    return false;
                }
                if k == 0 {
                    month = v;
                }
                fields[k] = v;
            }
            Err(()) => return false,
        }
    }
    let days_before = |y: i64| 365 * (y - 1) + (y - 1) / 4 - (y - 1) / 100 + (y - 1) / 400;
    let day_of_year = |y: i64, m: u32, d: u32| {
        let leap = (y % 4 == 0 && y % 100 != 0) || y % 400 == 0;
        [0, 31, 59, 90, 120, 151, 181, 212, 243, 273, 304, 334][m as usize - 1] + d as i64 - 1
            + i64::from(leap && m > 2)
    };
    let seconds = (days_before(year as i64) + day_of_year(year as i64, fields[0], fields[1]))
        * 86_400
        + fields[2] as i64 * 3600
        + fields[3] as i64 * 60
        + fields[4] as i64;
    let max_seconds = (days_before(10_000)) * 86_400;
    let fits = |negative: bool, offset: i64| {
        if negative {
            seconds >= offset
        } else {
            max_seconds - seconds > offset
        }
    };
    let Some(&sign) = chars.get(at) else {
        return true;
    };
    at += 1;
    let zulu = match sign {
        'Z' => true,
        '+' | '-' => false,
        _ => return false,
    };
    let negative = sign == '-';
    let hours = match field(&mut at) {
        Ok(None) => return true,
        Ok(Some(h)) if (zulu && h == 0) || (!zulu && h <= 23) => h as i64,
        _ => return false,
    };
    if !zulu && !fits(negative, hours * 3600) {
        return false;
    }
    match chars.get(at) {
        None => return true,
        Some('\'') => at += 1,
        Some(_) => return false,
    }
    match field(&mut at) {
        Ok(None) => return true,
        Ok(Some(m)) if (zulu && m == 0) || (!zulu && m <= 59) => {
            if !zulu && !fits(negative, hours * 3600 + m as i64 * 60) {
                return false;
            }
        }
        _ => return false,
    }
    match chars.get(at) {
        None => true,
        Some('\'') => at + 1 == chars.len(),
        Some(_) => false,
    }
}

pub fn check_document(
    ctx: &ValidationContext,
    model: &StructureModel,
    collector: &mut IssueCollector,
) {
    check_page_tree(ctx, collector);
    check_dates(ctx.doc, collector);
    check_outline(ctx, collector);
    check_role_map(ctx, collector);
    check_unmapped_types(model, collector);
    check_list_items(model, collector);
    check_reference_xobjects(ctx, collector);
}

/// Reports pages that cannot be found (ISO 32000-1, 7.7.3). No other rule sees them, so without
/// this a document would pass although its content was not checked.
fn check_page_tree(ctx: &ValidationContext, collector: &mut IssueCollector) {
    let lost = ctx.doc.lost_pages();
    for page in &lost {
        let context = match page {
            LostPage::Missing((n, g)) => {
                format!("Page tree entry {n} {g} R leads to no dictionary")
            }
            LostPage::NotAReference => "Page tree entry is not a reference".to_string(),
            // That is no fault of the document.
            LostPage::TooMany => continue,
        };
        collector.add_issue(
            "page-tree/missing-page",
            "Page cannot be found",
            "failed",
            UA,
            Occurrence::document().about(context),
        );
    }
    if ctx.pages.is_empty() {
        collector.add_issue(
            "page-tree/no-pages",
            "Document has no page that can be found",
            "failed",
            UA,
            Occurrence::document(),
        );
    }
    let reason = if lost.contains(&LostPage::TooMany) {
        "Not all pages were checked: the page tree is too deep or has too many entries"
    } else if ctx.pages.is_empty() {
        "No page was checked, because none can be found"
    } else if !lost.is_empty() {
        "Pages that cannot be found were not checked"
    } else {
        return;
    };
    collector.add_unchecked("page-tree/not-checked", reason, ALL, Occurrence::document());
}

/// The forms that `resources` name.
fn listed_forms<'a>(doc: &'a lopdf::Document, resources: &'a Dictionary) -> Option<&'a Dictionary> {
    get_dict_entry(doc, resources, b"XObject").and_then(|o| get_dict(doc, o))
}

/// The pages whose resources lead to one of the forms `wanted`, directly or through other forms,
/// and which of these forms were found. Every dictionary is read once, however many pages and
/// forms share it.
fn pages_leading_to(
    ctx: &ValidationContext,
    wanted: &FastSet<lopdf::ObjectId>,
) -> (BTreeSet<u32>, FastSet<lopdf::ObjectId>) {
    enum User {
        Page(u32),
        Forms(*const Dictionary),
    }
    let doc = ctx.doc;
    let mut users: FastMap<*const Dictionary, Vec<User>> = FastMap::default();
    let mut unread = Vec::new();
    for (&number, &page) in &ctx.pages {
        let resources = crate::content_model::page_resources(doc, page);
        if let Some(forms) = resources.and_then(|r| listed_forms(doc, r)) {
            let of_these = users.entry(forms).or_default();
            if of_these.is_empty() {
                unread.push(forms);
            }
            of_these.push(User::Page(number));
        }
    }
    let mut found = FastSet::default();
    let mut leading = Vec::new();
    while let Some(forms) = unread.pop() {
        for id in forms
            .iter()
            .filter_map(|(_, form)| form.as_reference().ok())
        {
            if wanted.contains(&id) {
                found.insert(id);
                leading.push(std::ptr::from_ref(forms));
            }
            let Ok(lopdf::Object::Stream(form)) = doc.get_object(id) else {
                continue;
            };
            if form.dict.get_opt(b"Subtype").and_then(|v| v.as_name().ok()) != Some(b"Form") {
                continue;
            }
            let resources = get_dict_entry(doc, &form.dict, b"Resources");
            let resources = resources.and_then(|o| get_dict(doc, o));
            if let Some(inner) = resources.and_then(|r| listed_forms(doc, r)) {
                let of_these = users.entry(inner).or_default();
                if of_these.is_empty() {
                    unread.push(inner);
                }
                of_these.push(User::Forms(forms));
            }
        }
    }
    let mut pages = BTreeSet::new();
    while let Some(forms) = leading.pop() {
        for user in users.remove(&forms).unwrap_or_default() {
            match user {
                User::Page(number) => {
                    pages.insert(number);
                }
                User::Forms(outer) => leading.push(outer),
            }
        }
    }
    (pages, found)
}

/// Checks that no Form XObject references an external document via `/Ref` (ISO 14289-1, 7.20),
/// locating each finding on the page(s) that reference the XObject when available.
fn check_reference_xobjects(ctx: &ValidationContext, collector: &mut IssueCollector) {
    let doc = ctx.doc;
    let mut ids: Vec<lopdf::ObjectId> = doc
        .objects
        .iter()
        .filter_map(|(&id, obj)| match obj {
            lopdf::Object::Stream(s)
                if s.dict.get_opt(b"Subtype").and_then(|v| v.as_name().ok()) == Some(b"Form")
                    && s.dict.has(b"Ref") =>
            {
                Some(id)
            }
            _ => None,
        })
        .collect();
    if ids.is_empty() {
        return;
    }
    ids.sort_unstable();
    let (pages, located) = pages_leading_to(ctx, &ids.iter().copied().collect());
    for number in pages {
        collector.add_issue(
            "reference-xobject/present",
            "Page content is imported from another file (reference XObject)",
            "failed",
            UA,
            Occurrence::page(number),
        );
    }
    for id in ids {
        if !located.contains(&id) {
            collector.add_issue(
                "reference-xobject/present",
                "Page content is imported from another file (reference XObject)",
                "failed",
                UA,
                Occurrence::document(),
            );
        }
    }
}

/// Checks bookmark language, destinations and loops in the outline (ISO 32000-1, 12.3.3).
fn check_outline(ctx: &ValidationContext, collector: &mut IssueCollector) {
    let has_lang = crate::language::is_declared(ctx.doc, ctx.catalog);
    let Some(outlines) =
        get_dict_entry(ctx.doc, ctx.catalog, b"Outlines").and_then(|o| get_dict(ctx.doc, o))
    else {
        return;
    };
    let destinations = Destinations::new(ctx.doc, ctx.catalog);
    let mut visited = FastSet::default();
    let mut cycle_reported = false;
    let mut stack: Vec<&Dictionary> = get_dict_entry(ctx.doc, outlines, b"First")
        .and_then(|o| get_dict(ctx.doc, o))
        .into_iter()
        .collect();
    while let Some(item) = stack.pop() {
        if !visited.insert(item as *const Dictionary) {
            if !cycle_reported {
                cycle_reported = true;
                collector.add_issue(
                    "file-syntax/unreadable",
                    "Part of the file could not be read: the bookmark outline loops back on itself (ISO 32000-1, 12.3.3)",
                    "failed",
                    UA,
                    Occurrence::document(),
                );
            }
            continue;
        }
        if has_lang {
            collector.record_pass_of("bookmark-language", UA_WCAG);
        } else {
            collector.add_issue(
                "bookmark-language/undetermined",
                "Language of the bookmark titles is not declared",
                "failed",
                UA_WCAG,
                Occurrence::document(),
            );
        }
        if let Some(next) =
            get_dict_entry(ctx.doc, item, b"Next").and_then(|o| get_dict(ctx.doc, o))
        {
            stack.push(next);
        }
        if let Some(first) =
            get_dict_entry(ctx.doc, item, b"First").and_then(|o| get_dict(ctx.doc, o))
        {
            stack.push(first);
        }
        // A group can just open its children. A structure element can be another way to
        // reach the content. Only ask about a titled leaf with a broken local target.
        if item.has(b"First")
            || item.has(b"Last")
            || item.has(b"SE")
            || !destinations.missing_for(item)
        {
            continue;
        }
        let Some(title) = get_dict_entry(ctx.doc, item, b"Title")
            .filter(|obj| obj.as_str().is_ok())
            .and_then(get_str)
            .filter(|title| !trimmed(title).is_empty())
        else {
            continue;
        };
        let number = visited.len();
        let place = Occurrence::document().about(format!("Bookmark {number} {}", quoted(&title)));
        collector.add_issue(
            "bookmark-destination/missing",
            "Bookmark points to a missing destination in this document",
            "warning",
            &["quality"],
            place,
        );
    }
}

/// Checks that `/RoleMap` does not remap standard PDF/UA structure types or contain circular
/// mappings (ISO 14289-1, 7.1).
fn check_role_map(ctx: &ValidationContext, collector: &mut IssueCollector) {
    let Some(role_map) = ctx
        .struct_tree_root
        .and_then(|r| get_dict_entry(ctx.doc, r, b"RoleMap"))
        .and_then(|m| get_dict(ctx.doc, m))
    else {
        return;
    };
    let mut entries: Vec<(String, String)> = role_map
        .iter()
        .map(|(key, value)| {
            let from = type_name(key);
            let to = structure_type(ctx.doc.dereference(value).map(|(_, o)| o).unwrap_or(value))
                .unwrap_or_default();
            (from, to)
        })
        .collect();
    crate::fasthash::shell_sort_by(&mut entries, |a, b| a.0.cmp(&b.0));

    let map: FastMap<&str, &str> = entries
        .iter()
        .map(|(k, v)| (k.as_str(), v.as_str()))
        .collect();

    let circular = names_on_cycles(&map);
    for (from, to) in &entries {
        // A type that is mapped to itself is on a cycle, but keeps its meaning.
        if STANDARD_TYPES.contains(&from.as_str()) && from != to {
            collector.add_issue(
                "role-map-standard/remapped",
                &format!("Role map changes the meaning of standard type \"{from}\" to \"{to}\""),
                "failed",
                UA,
                Occurrence::document(),
            );
        }
        if circular.contains(from.as_str()) {
            collector.add_issue(
                "role-map-cycle/circular",
                &format!("Role map sends structure type \"{from}\" back to itself"),
                "failed",
                UA_WCAG,
                Occurrence::document(),
            );
        }
    }
}

/// The names that a chain of mappings leads back to. Each name has one mapping, so walking on
/// until a name that an earlier walk has seen finds every cycle in one pass.
fn names_on_cycles<'m>(map: &FastMap<&'m str, &'m str>) -> FastSet<&'m str> {
    let mut walked = FastSet::default();
    let mut circular = FastSet::default();
    for &start in map.keys() {
        let mut path = Vec::new();
        let mut name = start;
        while let Some(&next) = map.get(name).filter(|_| walked.insert(name)) {
            path.push(name);
            name = next;
        }
        // The walk ended on a name of its own path: the path from there on is a cycle.
        if let Some(at) = path.iter().position(|&seen| seen == name) {
            circular.extend(&path[at..]);
        }
    }
    circular
}

/// Checks that non-standard structure types map transitively to a standard PDF 1.7 structure type.
fn check_unmapped_types(model: &StructureModel, collector: &mut IssueCollector) {
    // Every /RoleMap entry (from -> to) must map to a standard PDF 1.7 structure type
    // or to another key in /RoleMap (ISO 14289-1, 7.1). Circular mappings among /RoleMap
    // keys are reported by check_role_map (role-map-cycle) and on used elements below.
    for key in model.role_map.dead_ends() {
        collector.add_issue(
            "role-map-custom/unmapped",
            &format!("Custom structure type \"{key}\" is not mapped to a standard type"),
            "failed",
            UA_WCAG,
            Occurrence::document(),
        );
    }
    for (index, element) in model.elements.iter().enumerate() {
        if element.standard.is_some() {
            if !STANDARD_TYPES.contains(&element.role.as_str()) {
                collector.record_pass_of("role-map-custom", UA_WCAG);
            }
        } else {
            let caption = format!(
                "Custom structure type \"{}\" is not mapped to a standard type",
                element.role
            );
            let place = match model.namespace(index) {
                Some(uri) => Occurrence {
                    context: Some(format!("The type is in the namespace {}", quoted(&uri))),
                    ..model.location(index)
                },
                None => model.location(index),
            };
            collector.add_issue(
                "role-map-custom/unmapped",
                &caption,
                "failed",
                UA_WCAG,
                model.named(index, place),
            );
        }
    }
}

/// Checks that every `LI` contains exactly one `LBody` (skipping nested `L` lists).
fn check_list_items(model: &StructureModel, collector: &mut IssueCollector) {
    for (index, element) in model.elements.iter().enumerate() {
        if element.mapped != "LI" {
            continue;
        }
        fn bodies(model: &StructureModel, index: usize, path: &mut Vec<usize>) -> usize {
            let mut count = 0;
            for c in model.kid_elements(index).collect::<Vec<_>>() {
                if model.elements[c].mapped == "L" || path.contains(&c) {
                    continue;
                }
                path.push(c);
                count += usize::from(model.elements[c].mapped == "LBody") + bodies(model, c, path);
                path.pop();
            }
            count
        }
        let bodies = bodies(model, index, &mut vec![index]);
        if bodies == 1 {
            collector.record_pass(&["quality"]);
        } else {
            collector.add_element_issue_with(
                model,
                index,
                "list-body/not-one",
                "List item does not have exactly one body (LBody)",
                "failed",
                &["quality"],
                match bodies {
                    0 => "The item has no LBody".to_string(),
                    _ => format!("The item has {bodies} LBody elements"),
                },
            );
        }
    }
}

/// Checks that optional content configuration dictionaries (`/D` and `/Configs`) omit `/AS`
/// and carry a `/Name` whenever non-default configurations exist (ISO 14289-1, 7.10).
pub fn check_optional_content(ctx: &ValidationContext, collector: &mut IssueCollector) {
    let doc = ctx.doc;
    let Some(properties) =
        get_dict_entry(doc, ctx.catalog, b"OCProperties").and_then(|p| get_dict(doc, p))
    else {
        return;
    };
    let configs: Vec<&lopdf::Dictionary> = get_dict_entry(doc, properties, b"Configs")
        .and_then(|c| get_array(doc, c))
        .into_iter()
        .flatten()
        .filter_map(|c| get_dict(doc, c))
        .collect();
    let report = |collector: &mut IssueCollector, config: &lopdf::Dictionary, key: &str| {
        let place = || Occurrence {
            context: Some(format!("Layer configuration {key} of /OCProperties")),
            ..Occurrence::document()
        };
        if config.has(b"AS") {
            collector.add_issue(
                "layer-auto-state/present",
                "Layer configuration switches layers automatically (/AS entry)",
                "failed",
                &["pdfua"],
                place(),
            );
        } else {
            collector.record_pass(&["pdfua"]);
        }
        let has_name = get_dict_entry(doc, config, b"Name")
            .and_then(get_str)
            .is_some_and(|s| !s.trim().is_empty());
        if has_name {
            collector.record_pass(&["pdfua"]);
        } else {
            collector.add_issue(
                "layer-name/missing",
                "Layer configuration has no name",
                "failed",
                &["pdfua"],
                place(),
            );
        }
    };
    match get_dict_entry(doc, properties, b"D").and_then(|d| get_dict(doc, d)) {
        Some(config) => report(collector, config, "/D"),
        None => collector.add_issue(
            "file-syntax/layer-settings-missing",
            "Layers without the settings that say which of them are on (/D of /OCProperties) (ISO 32000-1, Table 100)",
            "failed",
            UA,
            Occurrence::document(),
        ),
    }
    for (i, config) in configs.into_iter().enumerate() {
        report(collector, config, &format!("/Configs[{i}]"));
    }
}

#[cfg(test)]
mod tests {
    use super::is_pdf_date;

    #[test]
    fn offsets_must_keep_the_date_within_four_digit_gregorian_range() {
        assert!(!is_pdf_date("D:00010101000000-05'00'"));
        assert!(!is_pdf_date("D:00010101000000-05"));
        assert!(is_pdf_date("D:00010101050000-05'00'"));
        assert!(is_pdf_date("D:00010101000000+05'00'"));
        assert!(is_pdf_date("D:00010101000000Z"));
        assert!(!is_pdf_date("D:99991231230000+01'00'"));
        assert!(is_pdf_date("D:99991231220000+01'00'"));
        assert!(is_pdf_date("D:20191113120000-05'00'"));
    }
}
