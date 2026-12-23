// Copyright 2026 Matias Miranda Noriega (NullPtrError)
// SPDX-License-Identifier: MPL-2.0

use crate::collector::IssueCollector;
use crate::context::ValidationContext;
use crate::models::{quoted, Occurrence};
use crate::pdf_utils::*;
use roxmltree::Document as XmlDocument;

const UA: &[&str] = &["pdfua"];
const WCAG: &[&str] = &["wcag"];
const UA_WCAG: &[&str] = &["pdfua", "wcag"];

pub fn check_catalog_and_metadata(ctx: &ValidationContext, collector: &mut IssueCollector) {
    // 1. MarkInfo / Marked
    let mut marked_valid = false;
    if let Some(mark_info_obj) = get_dict_entry(ctx.doc, ctx.catalog, b"MarkInfo") {
        if let Some(mark_info) = get_dict(ctx.doc, mark_info_obj) {
            if let Some(marked_obj) = get_dict_entry(ctx.doc, mark_info, b"Marked") {
                if get_bool(marked_obj) == Some(true) {
                    marked_valid = true;
                }
            }
        }
    }

    if marked_valid {
        collector.record_pass_of("tagged-flag", UA_WCAG);
    } else {
        collector.add_issue(
            "tagged-flag/off",
            "Document does not declare itself as tagged",
            "failed",
            UA_WCAG,
            Occurrence {
                page_number: None,
                bounds: None,
                context: Some("Catalog /MarkInfo /Marked is missing or false".to_string()),
                snippet: None,
            },
        );
    }

    // 1b. tag-suspects: /MarkInfo /Suspects true fails (ISO 14289-1, 7.1).
    let suspects = get_dict_entry(ctx.doc, ctx.catalog, b"MarkInfo")
        .and_then(|m| get_dict(ctx.doc, m))
        .and_then(|m| get_dict_entry(ctx.doc, m, b"Suspects"))
        .and_then(get_bool)
        == Some(true);
    if suspects {
        collector.add_issue(
            "tag-suspects/present",
            "Document says its own tagging may be wrong (/Suspects true)",
            "failed",
            UA,
            Occurrence::document(),
        );
    }

    // 1c. xfa-form (ISO 14289-1, 7.15; ISO 32000-1, 7.7.2 Table 28 & 12.7.8 Table 218):
    // Dynamic XFA forms are prohibited in PDF/UA-1. A document without `/AcroForm /XFA` does not
    // contain an XFA form even when `/NeedsRendering true` is present; when `/AcroForm /XFA` is
    // present, the form is dynamic if `/NeedsRendering` is `true` or the XFA `config` packet
    // requests `<dynamicRender>required</dynamicRender>`.
    let has_xfa = || {
        let form = get_dict_entry(ctx.doc, ctx.catalog, b"AcroForm");
        let form = form.and_then(|form| get_dict(ctx.doc, form));
        form.is_some_and(|form| get_dict_entry(ctx.doc, form, b"XFA").is_some())
    };
    if ctx.part == 2 && has_xfa() {
        collector.add_issue(
            "xfa-form/present",
            "Document has an XFA form, which PDF/UA-2 forbids",
            "failed",
            UA,
            Occurrence::document(),
        );
    } else if has_dynamic_xfa(ctx.doc, ctx.catalog) {
        collector.add_issue(
            "xfa-form/dynamic",
            "Document is a dynamic XFA form, which PDF/UA forbids",
            "failed",
            UA,
            Occurrence::document(),
        );
    }

    // 2. structure-tree (ISO 14289-1, 7.1; ISO 32000-1, 14.7.2).
    if ctx.struct_tree_root.is_some() {
        collector.record_pass_of("structure-tree", UA_WCAG);
    } else {
        collector.add_issue(
            "structure-tree/missing",
            "Document has no structure tree (/StructTreeRoot)",
            "failed",
            UA_WCAG,
            Occurrence::document(),
        );
    }

    let xmp_text = xmp_metadata(ctx.doc, ctx.catalog);
    let empty = XmlDocument::parse("<x/>").expect("constant XML");
    let parsed = xmp_text
        .as_deref()
        .and_then(|text| XmlDocument::parse(text).ok());
    let xml_doc = parsed.as_ref().unwrap_or(&empty);

    // 3. Document language. WCAG 2.x, 3.1.1 asks for a default language for the document. ISO
    // 14289-1, 7.2 asks that the language of each piece of text can be determined. Without a
    // catalog `/Lang`, only the metadata is judged here; other rules judge the rest of the text.
    let lang = get_dict_entry(ctx.doc, ctx.catalog, b"Lang").and_then(get_str);
    match document_language(lang.as_deref()) {
        DocumentLanguage::Declared => {
            collector.record_pass(UA);
            collector.record_pass_of("page-language", WCAG);
        }
        DocumentLanguage::Unknown(context) => {
            let undetermined = metadata_without_language(xml_doc);
            if undetermined.is_empty() {
                collector.record_pass(UA);
            } else {
                collector.add_issue(
                    "metadata-language/undetermined",
                    "Language of the title, description, or rights text in the metadata is not declared",
                    "failed",
                    UA,
                    Occurrence {
                        context: Some(format!(
                            "{} names no language, and the catalog declares none",
                            undetermined.join(", ")
                        )),
                        ..Occurrence::document()
                    },
                );
            }
            collector.add_issue(
                "page-language/missing",
                "Document does not declare its language (/Lang)",
                "failed",
                WCAG,
                Occurrence {
                    context: Some(context.to_string()),
                    ..Occurrence::document()
                },
            );
        }
        DocumentLanguage::Finding(suffix, caption, status) => {
            let lang = quoted(lang.as_deref().unwrap_or_default());
            let place = Occurrence::document().about(format!("The catalog /Lang is {lang}"));
            collector.add_issue(
                &format!("document-language/{suffix}"),
                caption,
                status,
                UA,
                place.clone(),
            );
            collector.add_issue(
                &format!("page-language/{suffix}"),
                caption,
                status,
                WCAG,
                place,
            );
        }
    }

    // 4. ViewerPreferences / DisplayDocTitle
    let mut display_doc_title = false;
    if let Some(vp_obj) = get_dict_entry(ctx.doc, ctx.catalog, b"ViewerPreferences") {
        if let Some(vp) = get_dict(ctx.doc, vp_obj) {
            if let Some(ddt_obj) = get_dict_entry(ctx.doc, vp, b"DisplayDocTitle") {
                if get_bool(ddt_obj) == Some(true) {
                    display_doc_title = true;
                }
            }
        }
    }

    if display_doc_title {
        collector.record_pass_of("title-display", UA_WCAG);
    } else {
        collector.add_issue(
            "title-display/off",
            "Window shows the file name instead of the document title",
            "failed",
            UA_WCAG,
            Occurrence {
                page_number: None,
                bounds: None,
                context: Some("ViewerPreferences /DisplayDocTitle is missing or false".to_string()),
                snippet: None,
            },
        );
    }

    // 5. Metadata stream & XMP checks
    if let Some(text) = &xmp_text {
        collector.record_pass(UA);
        check_identifier(xml_doc, text, ctx.part, collector);
    } else {
        const MISSING: &str = "Catalog /Metadata stream is missing";
        collector.add_issue(
            "xmp-metadata/missing",
            "Document has no XMP metadata",
            "failed",
            UA,
            Occurrence::document(),
        );
        collector.add_issue(
            "pdfua-identifier/missing",
            "Document does not declare itself as PDF/UA-1 in its XMP metadata",
            "failed",
            UA,
            Occurrence::document().about(MISSING.to_string()),
        );
    }
    check_title(ctx, xmp_text.is_some().then_some(xml_doc), collector);

    check_title_generated(ctx, collector);

    // 6. Tab order: every page with annotations must use structure order (`/Tabs /S`). PDF 2.0 has
    // two more orders, and PDF/UA-2 takes them too (ISO 14289-2, 8.9.3.3).
    for (&page_num, &page_id) in &ctx.pages {
        let Some(page) = ctx
            .doc
            .get_object(page_id)
            .ok()
            .and_then(|o| get_dict(ctx.doc, o))
        else {
            continue;
        };
        let annotations = ctx.page_annotations(page);
        if annotations.is_empty() {
            continue;
        }
        let tabs = get_dict_entry(ctx.doc, page, b"Tabs").and_then(get_name_string);
        let is_ordered = match tabs.as_deref() {
            Some("S") => true,
            Some("A" | "W") => ctx.part == 2,
            _ => false,
        };
        if is_ordered {
            collector.record_pass_of("tab-order", UA_WCAG);
            continue;
        }
        // One link or field alone cannot be reached in the wrong order (WCAG 2.4.3).
        let mut stops = annotations.iter().filter(|annotation| {
            let annotation = get_dict(ctx.doc, annotation);
            annotation.is_some_and(|annotation| takes_focus(ctx, annotation, page_id))
        });
        let standards = if stops.nth(1).is_some() {
            UA_WCAG
        } else {
            collector.record_pass_of("tab-order", WCAG);
            UA
        };
        if ctx.part == 2 {
            collector.add_issue(
                "tab-order/not-stated",
                "Page has annotations, but does not state their tab order (/Tabs is not A, S or W)",
                "failed",
                standards,
                Occurrence::page(page_num),
            );
        } else {
            collector.add_issue(
                "tab-order/not-structure",
                "Page has annotations, but its tab order does not follow the structure (/Tabs is not S)",
                "failed",
                standards,
                Occurrence::page(page_num),
            );
        }
    }
}

/// Whether a reader of the page can move to an annotation with the keyboard.
fn takes_focus(
    ctx: &ValidationContext,
    annotation: &lopdf::Dictionary,
    page: lopdf::ObjectId,
) -> bool {
    const NEVER: &[&[u8]] = &[b"Popup", b"PrinterMark", b"TrapNet", b"Watermark"];
    let subtype = get_dict_entry(ctx.doc, annotation, b"Subtype").and_then(|s| s.as_name().ok());
    !subtype.is_some_and(|subtype| NEVER.contains(&subtype))
        && crate::rules::annotations::shown_on_page(ctx, annotation, page)
}

/// The namespace of the title in the metadata.
const DUBLIN_CORE: &str = "http://purl.org/dc/elements/1.1/";

/// document-title: PDF/UA asks for a title in the metadata (ISO 14289-1, 7.1). For WCAG, the title
/// in the document information does as well (technique PDF18).
fn check_title(ctx: &ValidationContext, xmp: Option<&XmlDocument>, collector: &mut IssueCollector) {
    let is_text = |node: roxmltree::Node| node.text().is_some_and(|text| !text.trim().is_empty());
    let has_title = |xmp: &XmlDocument| {
        let mut titles = xmp.descendants().filter(|node| {
            let tag = node.tag_name();
            tag.name() == "title" && tag.namespace() == Some(DUBLIN_CORE)
        });
        titles.any(|title| {
            title
                .descendants()
                .any(|node| node.is_text() && is_text(node))
        })
    };
    if xmp.is_some_and(has_title) {
        return collector.record_pass_of("document-title", UA_WCAG);
    }
    let info = ctx.doc.trailer.get_opt(b"Info");
    let info = info.and_then(|info| get_dict(ctx.doc, info));
    let title = info.and_then(|info| get_dict_entry(ctx.doc, info, b"Title"));
    let in_info = title
        .and_then(get_str)
        .is_some_and(|title| !title.trim().is_empty());
    let mut reason = match xmp {
        Some(_) => "dc:title missing or empty in XMP metadata".to_string(),
        None => "Catalog /Metadata stream is missing".to_string(),
    };
    let standards = if in_info {
        reason += "; only the document information has a title (/Info)";
        collector.record_pass_of("document-title", WCAG);
        UA
    } else {
        UA_WCAG
    };
    collector.add_issue(
        "document-title/missing",
        "Document has no title (dc:title) in its XMP metadata",
        "failed",
        standards,
        Occurrence::document().about(reason),
    );
}

/// The text of the catalog's `/Metadata`, empty if it is no UTF-8.
fn xmp_metadata(doc: &lopdf::Document, catalog: &lopdf::Dictionary) -> Option<String> {
    match get_dict_entry(doc, catalog, b"Metadata").and_then(|meta| resolve(doc, meta))? {
        lopdf::Object::Stream(stream) => {
            let bytes = decompress_stream_or_raw(stream, MAX_AUX_DECOMPRESSED_BYTES);
            Some(String::from_utf8(bytes).unwrap_or_default())
        }
        _ => None,
    }
}

/// The namespace of the properties that name a part of PDF/UA (ISO 14289-1, 5).
const IDENTIFICATION: &str = "http://www.aiim.org/pdfua/ns/id/";

/// The part of PDF/UA that the metadata of a file names.
pub fn declared_part(doc: &lopdf::Document, catalog: &lopdf::Dictionary) -> Option<u32> {
    let text = xmp_metadata(doc, catalog).filter(|text| text.contains(IDENTIFICATION))?;
    let xmp = XmlDocument::parse(&text).ok()?;
    named_part(&identification(&xmp, &text))?.parse().ok()
}

/// A property of the PDF/UA namespace: its name, its value, and whether it has the right prefix.
type Property<'x> = (&'x str, &'x str, bool);

/// The properties of the PDF/UA namespace. The prefix is read from the raw XML, because another
/// prefix can be bound to the same namespace.
fn identification<'x>(xmp: &'x XmlDocument, text: &str) -> Vec<Property<'x>> {
    let written = |range: std::ops::Range<usize>, name: &str| {
        text.get(range).is_some_and(|raw| {
            raw.trim_start_matches('<')
                .strip_prefix("pdfuaid:")
                .and_then(|rest| rest.strip_prefix(name))
                .is_some_and(|rest| {
                    rest.starts_with(|c: char| c.is_ascii_whitespace() || "=/>".contains(c))
                })
        })
    };
    let mut properties = Vec::new();
    for node in xmp.descendants().filter(|n| n.is_element()) {
        let tag = node.tag_name();
        if tag.namespace() == Some(IDENTIFICATION) {
            let prefixed = written(node.range(), tag.name());
            properties.push((tag.name(), node.text().unwrap_or("").trim(), prefixed));
        }
        for a in node
            .attributes()
            .filter(|a| a.namespace() == Some(IDENTIFICATION))
        {
            properties.push((a.name(), a.value().trim(), written(a.range(), a.name())));
        }
    }
    properties
}

/// The number in `pdfuaid:part`.
fn named_part<'x>(properties: &[Property<'x>]) -> Option<&'x str> {
    let mut parts = properties.iter().filter(|(name, value, prefixed)| {
        *name == "part"
            && *prefixed
            && !value.is_empty()
            && value.chars().all(|c| c.is_ascii_digit())
    });
    parts.next().map(|&(_, value, _)| value)
}

/// pdfua-identifier (ISO 14289-1, 5; ISO 14289-2, 5): `pdfuaid:part` must be 1 or 2, a file for
/// part 2 must name the year of the edition, and the properties of the PDF/UA namespace must use
/// the `pdfuaid` prefix.
fn check_identifier(
    xmp: &XmlDocument,
    text: &str,
    part_checked: u32,
    collector: &mut IssueCollector,
) {
    let properties = identification(xmp, text);
    let part = named_part(&properties);
    let mut report = |finding: &str, caption: &str, context: Option<String>| {
        collector.add_issue(
            &format!("pdfua-identifier/{finding}"),
            caption,
            "failed",
            UA,
            Occurrence {
                context,
                ..Occurrence::document()
            },
        );
    };
    match part {
        None => report(
            "missing",
            "Document does not declare itself as PDF/UA-1 in its XMP metadata",
            Some("pdfuaid:part not found in XMP metadata".to_string()),
        ),
        Some(_) if part_checked == 2 => {
            const EDITION: &str = "2024";
            let revisions = properties.iter().filter(|(name, ..)| *name == "rev");
            match revisions.max_by_key(|&&(_, value, prefixed)| (prefixed, value == EDITION)) {
                Some((_, EDITION, true)) => collector.record_pass(UA),
                Some((_, value, true)) => report(
                    "edition",
                    "Document does not name the edition of PDF/UA-2 that it follows (pdfuaid:rev 2024)",
                    Some(format!("pdfuaid:rev is {}", quoted(value))),
                ),
                Some(_) => report(
                    "wrong-prefix",
                    "PDF/UA revision entry does not use the pdfuaid prefix",
                    None,
                ),
                None => report(
                    "edition",
                    "Document does not name the edition of PDF/UA-2 that it follows (pdfuaid:rev 2024)",
                    Some("pdfuaid:rev not found in XMP metadata".to_string()),
                ),
            }
        }
        Some(part) if part.trim_start_matches('0') != "1" => report(
            "other-part",
            "Document declares an unknown part of PDF/UA",
            Some(format!("pdfuaid:part is {part:.20}")),
        ),
        Some(_) => {
            let wrong: Vec<&str> = ["amd", "corr"]
                .into_iter()
                .filter(|&wanted| {
                    properties
                        .iter()
                        .any(|&(name, _, prefixed)| name == wanted && !prefixed)
                })
                .collect();
            if wrong.is_empty() {
                collector.record_pass(UA);
            } else {
                report(
                    "wrong-prefix",
                    "PDF/UA amendment or corrigendum entry does not use the pdfuaid prefix",
                    Some(format!("written with another prefix: {}", wrong.join(", "))),
                );
            }
        }
    }
}

/// Checks whether the active document title (newer of XMP `dc:title` and Info `/Title`)
/// looks auto-generated from a file path or file name.
fn check_title_generated(ctx: &ValidationContext, collector: &mut IssueCollector) {
    let info = ctx
        .doc
        .trailer
        .get_opt(b"Info")
        .and_then(|i| get_dict(ctx.doc, i));
    let info_title = info
        .and_then(|d| get_dict_entry(ctx.doc, d, b"Title"))
        .and_then(get_str);
    let info_date = info
        .and_then(|d| get_dict_entry(ctx.doc, d, b"ModDate"))
        .and_then(get_str)
        .and_then(|s| pdf_date(&s));
    let xmp =
        get_dict_entry(ctx.doc, ctx.catalog, b"Metadata").and_then(|m| match resolve(ctx.doc, m) {
            Some(lopdf::Object::Stream(s)) => {
                String::from_utf8(crate::pdf_utils::decompress_stream_or_raw(
                    s,
                    crate::pdf_utils::MAX_AUX_DECOMPRESSED_BYTES,
                ))
                .ok()
            }
            _ => None,
        });
    let (mut xmp_title, mut xmp_date) = (None, None);
    if let Some(text) = &xmp {
        if let Ok(xml) = XmlDocument::parse_with_options(
            text.trim_start_matches('\u{feff}'),
            roxmltree::ParsingOptions {
                allow_dtd: true,
                ..Default::default()
            },
        ) {
            const RDF: &str = "http://www.w3.org/1999/02/22-rdf-syntax-ns#";
            let is = |n: &roxmltree::Node, ns: &str, name: &str| {
                n.tag_name().namespace() == Some(ns) && n.tag_name().name() == name
            };
            let items: Vec<_> = xml
                .descendants()
                .filter(|n| is(n, DUBLIN_CORE, "title"))
                .flat_map(|t| t.children().filter(|c| is(c, RDF, "Alt")))
                .flat_map(|alt| alt.children().filter(|c| is(c, RDF, "li")))
                .collect();
            let inner_text = |n: &roxmltree::Node| {
                n.descendants()
                    .filter(|d| d.is_text())
                    .filter_map(|d| d.text())
                    .collect::<String>()
            };
            xmp_title = items
                .iter()
                .find(|n| {
                    n.attribute(("http://www.w3.org/XML/1998/namespace", "lang"))
                        == Some("x-default")
                })
                .or(items.first())
                .map(inner_text);
            xmp_date = xml
                .descendants()
                .find(|n| {
                    n.is_element()
                        && n.tag_name().name() == "ModifyDate"
                        && n.lookup_prefix(n.tag_name().namespace().unwrap_or("")) == Some("xmp")
                })
                .map(|n| inner_text(&n))
                .filter(|s| !s.trim().is_empty())
                .and_then(|s| xmp_date_value(&s));
        }
    }
    let title = if xmp_date.unwrap_or(i64::MIN) >= info_date.unwrap_or(i64::MIN) {
        xmp_title.or(info_title)
    } else {
        info_title.or(xmp_title)
    };
    let Some(title) = title.filter(|t| !t.trim().is_empty()) else {
        return;
    };
    if crate::rules::tags::looks_generated(title.trim()) {
        collector.add_issue(
            "title-quality/looks-generated",
            "Document title looks like a file name or path",
            "warning",
            &["quality"],
            Occurrence::document().about(format!("The title is {}", quoted(&title))),
        );
    } else {
        collector.record_pass(&["quality"]);
    }
}

/// Returns whether the catalog `/Metadata` stream declares `/FlateDecode` (`/Fl`) but its
/// bytes fail standard zlib decompression (ISO 32000-1, 7.4.4 / RFC 1950).
pub fn metadata_undecodable(doc: &lopdf::Document) -> bool {
    let Ok(catalog) = doc.catalog() else {
        return false;
    };
    let Some(lopdf::Object::Stream(s)) =
        get_dict_entry(doc, catalog, b"Metadata").and_then(|m| resolve(doc, m))
    else {
        return false;
    };
    if s.content.is_empty() {
        return false;
    }
    s.filters().is_ok_and(|f| {
        f.first()
            .is_some_and(|f| *f == b"FlateDecode" || *f == b"Fl")
    }) && !valid_zlib_stream(&s.content)
}

/// Validates RFC 1950 zlib stream framing, deflate blocks, and Adler-32 checksum.
pub fn valid_zlib_stream(data: &[u8]) -> bool {
    let mut inflater = flate2::Decompress::new(true);
    let mut out = Vec::with_capacity(1 << 16);
    loop {
        let (read, wrote) = (inflater.total_in(), inflater.total_out());
        out.clear();
        match inflater.decompress_vec(
            &data[inflater.total_in() as usize..],
            &mut out,
            flate2::FlushDecompress::None,
        ) {
            Err(_) => return false,
            Ok(flate2::Status::StreamEnd) => return true,
            Ok(_)
                if inflater.total_out() as usize > crate::pdf_utils::MAX_AUX_DECOMPRESSED_BYTES =>
            {
                return false;
            }
            Ok(_) if inflater.total_in() as usize >= data.len() => return true,
            Ok(_) if inflater.total_in() == read && inflater.total_out() == wrote => return true,
            Ok(_) => {}
        }
    }
}

/// Returns the catalog XMP `xmp:ModifyDate` text as written.
pub fn xmp_modify_date(doc: &lopdf::Document) -> Option<String> {
    let catalog = doc.catalog().ok()?;
    let text = match get_dict_entry(doc, catalog, b"Metadata").and_then(|m| resolve(doc, m)) {
        Some(lopdf::Object::Stream(s)) => {
            String::from_utf8(crate::pdf_utils::decompress_stream_or_raw(
                s,
                crate::pdf_utils::MAX_AUX_DECOMPRESSED_BYTES,
            ))
            .ok()?
        }
        _ => return None,
    };
    let xml = XmlDocument::parse_with_options(
        text.trim_start_matches('\u{feff}'),
        roxmltree::ParsingOptions {
            allow_dtd: true,
            ..Default::default()
        },
    )
    .ok()?;
    xml.descendants()
        .find(|n| {
            n.is_element()
                && n.tag_name().name() == "ModifyDate"
                && n.lookup_prefix(n.tag_name().namespace().unwrap_or("")) == Some("xmp")
        })
        .map(|n| {
            n.descendants()
                .filter(|d| d.is_text())
                .filter_map(|d| d.text())
                .collect::<String>()
        })
}

/// Seconds since 0001-01-01 UTC of a civil date-time with a UTC offset in minutes.
fn instant(y: i64, mo: i64, d: i64, h: i64, mi: i64, s: i64, offset: i64) -> Option<i64> {
    if !(1..=12).contains(&mo) || !(1..=31).contains(&d) || h > 23 || mi > 59 || s > 59 {
        return None;
    }
    let (y2, m2) = if mo <= 2 {
        (y - 1, mo + 9)
    } else {
        (y, mo - 3)
    };
    let era = y2.div_euclid(400);
    let yoe = y2 - era * 400;
    let doy = (153 * m2 + 2) / 5 + d - 1;
    let days = era * 146097 + yoe * 365 + yoe / 4 - yoe / 100 + doy;
    Some(days * 86400 + h * 3600 + mi * 60 + s - offset * 60)
}

/// Parses a PDF date (`D:YYYYMMDDHHmmSSOHH'mm'`) to seconds since epoch.
fn pdf_date(text: &str) -> Option<i64> {
    let t = text.trim();
    let t = t.strip_prefix("D:").unwrap_or(t);
    let digits = |from: usize, n: usize| {
        t.get(from..from + n)
            .filter(|s| s.bytes().all(|b| b.is_ascii_digit()))
            .and_then(|s| s.parse::<i64>().ok())
    };
    let year = digits(0, 4)?;
    let mut fields = [1i64, 1, 0, 0, 0];
    let mut at = 4;
    for field in fields.iter_mut() {
        match digits(at, 2) {
            Some(v) => {
                *field = v;
                at += 2;
            }
            None => break,
        }
    }
    let offset = match t.as_bytes().get(at) {
        Some(b'+') | Some(b'-') => {
            let sign = if t.as_bytes()[at] == b'-' { -1 } else { 1 };
            let hours = digits(at + 1, 2).unwrap_or(0);
            let rest = t.get(at + 3..).unwrap_or("").trim_start_matches('\'');
            let minutes = rest
                .get(0..2)
                .and_then(|m| m.parse::<i64>().ok())
                .unwrap_or(0);
            sign * (hours * 60 + minutes)
        }
        _ => 0,
    };
    instant(
        year, fields[0], fields[1], fields[2], fields[3], fields[4], offset,
    )
}

/// Parses an XMP (ISO 8601) date to seconds since epoch.
fn xmp_date_value(text: &str) -> Option<i64> {
    let t = text.trim();
    let num = |s: &str| s.parse::<i64>().ok();
    let (date, time) = t.split_once('T').map_or((t, None), |(d, tm)| (d, Some(tm)));
    let mut parts = date.split('-');
    let year = num(parts.next()?)?;
    let month = parts.next().map_or(Some(1), num)?;
    let day = parts.next().map_or(Some(1), num)?;
    let (mut h, mut mi, mut s, mut offset) = (0, 0, 0, 0);
    if let Some(time) = time {
        let (clock, zone) = match time.find(['Z', '+', '-']) {
            Some(i) => (&time[..i], &time[i..]),
            None => (time, ""),
        };
        let mut fields = clock.split(':');
        h = num(fields.next()?)?;
        mi = fields.next().map_or(Some(0), num)?;
        s = fields
            .next()
            .map_or(Some(0), |f| num(f.split('.').next().unwrap_or("0")))?;
        if let Some(sign) = zone.chars().next().filter(|c| *c != 'Z') {
            let (zh, zm) = zone[1..].split_once(':').unwrap_or((&zone[1..], "0"));
            offset = (num(zh)? * 60 + num(zm)?) * if sign == '-' { -1 } else { 1 };
        }
    }
    instant(year, month, day, h, mi, s, offset)
}

/// All 190 registered two-letter primary language subtags in the IANA BCP 47 Language
/// Subtag Registry (184 active ISO 639-1 subtags plus 6 deprecated registered subtags:
/// `bh`, `in`, `iw`, `ji`, `jw`, `mo`), sorted in ASCII lowercase order.
const IANA_TWO_LETTER_LANGUAGES: &[[u8; 2]] = &[
    *b"aa", *b"ab", *b"ae", *b"af", *b"ak", *b"am", *b"an", *b"ar", *b"as", *b"av", *b"ay", *b"az",
    *b"ba", *b"be", *b"bg", *b"bh", *b"bi", *b"bm", *b"bn", *b"bo", *b"br", *b"bs", *b"ca", *b"ce",
    *b"ch", *b"co", *b"cr", *b"cs", *b"cu", *b"cv", *b"cy", *b"da", *b"de", *b"dv", *b"dz", *b"ee",
    *b"el", *b"en", *b"eo", *b"es", *b"et", *b"eu", *b"fa", *b"ff", *b"fi", *b"fj", *b"fo", *b"fr",
    *b"fy", *b"ga", *b"gd", *b"gl", *b"gn", *b"gu", *b"gv", *b"ha", *b"he", *b"hi", *b"ho", *b"hr",
    *b"ht", *b"hu", *b"hy", *b"hz", *b"ia", *b"id", *b"ie", *b"ig", *b"ii", *b"ik", *b"in", *b"io",
    *b"is", *b"it", *b"iu", *b"iw", *b"ja", *b"ji", *b"jv", *b"jw", *b"ka", *b"kg", *b"ki", *b"kj",
    *b"kk", *b"kl", *b"km", *b"kn", *b"ko", *b"kr", *b"ks", *b"ku", *b"kv", *b"kw", *b"ky", *b"la",
    *b"lb", *b"lg", *b"li", *b"ln", *b"lo", *b"lt", *b"lu", *b"lv", *b"mg", *b"mh", *b"mi", *b"mk",
    *b"ml", *b"mn", *b"mo", *b"mr", *b"ms", *b"mt", *b"my", *b"na", *b"nb", *b"nd", *b"ne", *b"ng",
    *b"nl", *b"nn", *b"no", *b"nr", *b"nv", *b"ny", *b"oc", *b"oj", *b"om", *b"or", *b"os", *b"pa",
    *b"pi", *b"pl", *b"ps", *b"pt", *b"qu", *b"rm", *b"rn", *b"ro", *b"ru", *b"rw", *b"sa", *b"sc",
    *b"sd", *b"se", *b"sg", *b"sh", *b"si", *b"sk", *b"sl", *b"sm", *b"sn", *b"so", *b"sq", *b"sr",
    *b"ss", *b"st", *b"su", *b"sv", *b"sw", *b"ta", *b"te", *b"tg", *b"th", *b"ti", *b"tk", *b"tl",
    *b"tn", *b"to", *b"tr", *b"ts", *b"tt", *b"tw", *b"ty", *b"ug", *b"uk", *b"ur", *b"uz", *b"ve",
    *b"vi", *b"vo", *b"wa", *b"wo", *b"xh", *b"yi", *b"yo", *b"za", *b"zh", *b"zu",
];

fn is_registered_two_letter_language(primary: &str) -> bool {
    let b = primary.as_bytes();
    if b.len() != 2 {
        return false;
    }
    let key = [b[0].to_ascii_lowercase(), b[1].to_ascii_lowercase()];
    IANA_TWO_LETTER_LANGUAGES.binary_search(&key).is_ok()
}

/// What the catalog `/Lang` says about the document's language.
enum DocumentLanguage {
    Declared,
    /// No language is declared; the text says why.
    Unknown(&'static str),
    /// A finding's suffix, caption, and status.
    Finding(&'static str, &'static str, &'static str),
}

/// Reads the catalog `/Lang` as a BCP 47 / RFC 5646 tag and checks that its primary language
/// subtag is registered (ISO 14289-1, 7.2; ISO 32000-1, 14.9.2).
fn document_language(lang: Option<&str>) -> DocumentLanguage {
    use DocumentLanguage::{Declared, Finding, Unknown};
    const SYNTAX: DocumentLanguage = Finding(
        "malformed",
        "Document language is not a valid language tag",
        "failed",
    );
    const UNKNOWN: DocumentLanguage = Finding(
        "unknown",
        "Document language is not a registered language code",
        "failed",
    );
    let Some(tag) = lang else {
        return Unknown("The catalog has no /Lang");
    };
    if tag.is_empty() {
        return Unknown("The catalog /Lang is empty");
    }
    let mut parts = tag.split('-');
    let primary = parts.next().unwrap_or("");
    let syntax_ok = (1..=8).contains(&primary.len())
        && primary.chars().all(|c| c.is_ascii_alphabetic())
        && parts
            .all(|p| (1..=8).contains(&p.len()) && p.chars().all(|c| c.is_ascii_alphanumeric()));
    if !syntax_ok {
        return SYNTAX;
    }
    match primary.len() {
        1 if primary.eq_ignore_ascii_case("i") => Finding(
            "irregular",
            "Document language uses an old \"i-\" registration that few tools support",
            "warning",
        ),
        1 if primary.eq_ignore_ascii_case("x") => Finding(
            "private",
            "Document language is a private \"x-\" code that other software cannot interpret",
            "failed",
        ),
        2 if is_registered_two_letter_language(primary) => Declared,
        3 => Declared,
        _ => UNKNOWN,
    }
}

/// Names the natural-language properties of the XMP packet that hold text but no language. An
/// `x-default` entry only marks the text to show by default; it does not say what language it is
/// in (ISO 16684-1, language alternatives).
fn metadata_without_language(xmp: &XmlDocument) -> Vec<&'static str> {
    const DC: &str = "http://purl.org/dc/elements/1.1/";
    const RDF: &str = "http://www.w3.org/1999/02/22-rdf-syntax-ns#";
    const XML: &str = "http://www.w3.org/XML/1998/namespace";
    let has_text = |n: &roxmltree::Node| {
        n.descendants()
            .any(|d| d.is_text() && d.text().is_some_and(|t| !t.trim().is_empty()))
    };
    let names_language = |n: &roxmltree::Node| {
        n.ancestors()
            .find_map(|a| a.attribute((XML, "lang")))
            .is_some_and(|tag| tag != "x-default" && is_valid_language_tag(tag))
    };
    [
        ("title", "dc:title"),
        ("description", "dc:description"),
        ("rights", "dc:rights"),
    ]
    .into_iter()
    .filter(|(name, _)| {
        xmp.descendants()
            .filter(|n| n.has_tag_name((DC, *name)) && has_text(n))
            .any(|property| {
                let mut entries = property
                    .descendants()
                    .filter(|n| n.has_tag_name((RDF, "li")) && has_text(n))
                    .peekable();
                if entries.peek().is_none() {
                    !names_language(&property)
                } else {
                    !entries.any(|entry| names_language(&entry))
                }
            })
    })
    .map(|(_, property)| property)
    .collect()
}

pub fn is_valid_language_tag(tag: &str) -> bool {
    let mut parts = tag.split('-');
    let Some(primary) = parts.next() else {
        return false;
    };
    let primary_ok = (2..=8).contains(&primary.len())
        && primary.chars().all(|c| c.is_ascii_alphabetic())
        || primary.eq_ignore_ascii_case("x")
        || primary.eq_ignore_ascii_case("i");
    primary_ok
        && parts.all(|p| (1..=8).contains(&p.len()) && p.chars().all(|c| c.is_ascii_alphanumeric()))
}

/// Returns `true` when the PDF contains a dynamic XFA form (ISO 14289-1, 7.15;
/// ISO 32000-1, Table 28 & Table 218; XFA 3.3 `config/acrobat/acrobat7/dynamicRender`).
fn has_dynamic_xfa(doc: &lopdf::Document, catalog: &lopdf::Dictionary) -> bool {
    let Some(acro_form) = get_dict_entry(doc, catalog, b"AcroForm").and_then(|o| get_dict(doc, o))
    else {
        return false;
    };
    let Some(xfa_obj) = get_dict_entry(doc, acro_form, b"XFA") else {
        return false;
    };

    let (has_xfa_stream, config_streams): (bool, Vec<&lopdf::Stream>) = match xfa_obj {
        lopdf::Object::Stream(stream) => (true, vec![stream.as_ref()]),
        lopdf::Object::Array(arr) => {
            let mut any_stream = false;
            let mut configs = Vec::new();
            for pair in arr.chunks(2) {
                let Some(val) = pair.get(1).and_then(|o| resolve(doc, o)) else {
                    continue;
                };
                if let lopdf::Object::Stream(stream) = val {
                    any_stream = true;
                    if resolve(doc, &pair[0])
                        .and_then(get_str)
                        .is_some_and(|key| key == "config")
                    {
                        configs.push(stream.as_ref());
                    }
                }
            }
            (any_stream, configs)
        }
        _ => (false, Vec::new()),
    };

    if !has_xfa_stream {
        return false;
    }

    if get_dict_entry(doc, catalog, b"NeedsRendering").and_then(get_bool) == Some(true) {
        return true;
    }

    config_streams
        .into_iter()
        .any(xfa_stream_requires_dynamic_render)
}

fn decode_xfa_xml(bytes: &[u8]) -> String {
    if bytes.starts_with(&[0xFE, 0xFF]) {
        let units: Vec<u16> = bytes[2..]
            .as_chunks::<2>()
            .0
            .iter()
            .map(|c| u16::from_be_bytes([c[0], c[1]]))
            .collect();
        String::from_utf16_lossy(&units)
    } else if bytes.starts_with(&[0xFF, 0xFE]) {
        let units: Vec<u16> = bytes[2..]
            .as_chunks::<2>()
            .0
            .iter()
            .map(|c| u16::from_le_bytes([c[0], c[1]]))
            .collect();
        String::from_utf16_lossy(&units)
    } else {
        let stripped = bytes.strip_prefix(&[0xEF, 0xBB, 0xBF]).unwrap_or(bytes);
        String::from_utf8_lossy(stripped).into_owned()
    }
}

fn xfa_stream_requires_dynamic_render(stream: &lopdf::Stream) -> bool {
    let bytes = crate::pdf_utils::decompress_stream_or_raw(
        stream,
        crate::pdf_utils::MAX_AUX_DECOMPRESSED_BYTES,
    );
    let xml = decode_xfa_xml(&bytes);
    if !xml.contains("dynamicRender") {
        return false;
    }
    let Ok(xml_doc) = XmlDocument::parse(&xml) else {
        return false;
    };
    xml_doc.descendants().any(|n| {
        n.is_element()
            && n.tag_name().name() == "dynamicRender"
            && n.text().is_some_and(|t| t.trim() == "required")
            && n.ancestors()
                .any(|a| a.is_element() && a.tag_name().name() == "config")
    })
}

#[cfg(test)]
mod xfa_tests {
    use super::*;
    use lopdf::{dictionary, Document, Object, Stream};

    fn catalog_with_acroform(
        needs_rendering: Option<bool>,
        xfa: Option<Object>,
    ) -> (Document, lopdf::Dictionary) {
        let mut doc = Document::with_version("1.7");
        let mut acro = dictionary! { "Fields" => Vec::<Object>::new() };
        if let Some(xfa_obj) = xfa {
            acro.set("XFA", xfa_obj);
        }
        let acro_id = doc.add_object(acro);
        let mut cat = dictionary! {
            "Type" => "Catalog",
            "AcroForm" => Object::Reference(acro_id),
        };
        if let Some(nr) = needs_rendering {
            cat.set("NeedsRendering", nr);
        }
        (doc, cat)
    }

    #[test]
    fn needs_rendering_without_xfa_is_not_dynamic_xfa() {
        let (doc, cat) = catalog_with_acroform(Some(true), None);
        assert!(!has_dynamic_xfa(&doc, &cat));
    }

    #[test]
    fn xfa_stream_with_needs_rendering_is_dynamic_xfa() {
        let mut doc = Document::with_version("1.7");
        let xfa_stream = doc.add_object(Stream::new(
            dictionary! {},
            b"<xdp:xdp xmlns:xdp=\"http://ns.adobe.com/xdp/\"/>".to_vec(),
        ));
        let acro_id = doc.add_object(dictionary! {
            "Fields" => Vec::<Object>::new(),
            "XFA" => Object::Reference(xfa_stream),
        });
        let cat = dictionary! {
            "Type" => "Catalog",
            "AcroForm" => Object::Reference(acro_id),
            "NeedsRendering" => true,
        };
        assert!(has_dynamic_xfa(&doc, &cat));
    }

    #[test]
    fn xfa_config_dynamic_render_required_without_needs_rendering_is_dynamic_xfa() {
        let mut doc = Document::with_version("1.7");
        let cfg = doc.add_object(Stream::new(
            dictionary! {},
            b"<config xmlns=\"http://www.xfa.org/schema/xci/3.0/\"><acrobat><acrobat7><dynamicRender >required</dynamicRender ></acrobat7></acrobat></config>".to_vec(),
        ));
        let acro_id = doc.add_object(dictionary! {
            "Fields" => Vec::<Object>::new(),
            "XFA" => vec![
                Object::string_literal("config"),
                Object::Reference(cfg),
            ],
        });
        let cat = dictionary! {
            "Type" => "Catalog",
            "AcroForm" => Object::Reference(acro_id),
        };
        assert!(has_dynamic_xfa(&doc, &cat));
    }

    #[test]
    fn xfa_config_dynamic_render_forbidden_is_static_xfa() {
        let mut doc = Document::with_version("1.7");
        let cfg = doc.add_object(Stream::new(
            dictionary! {},
            b"<config xmlns=\"http://www.xfa.org/schema/xci/3.0/\"><acrobat><acrobat7><dynamicRender>forbidden</dynamicRender></acrobat7></acrobat></config>".to_vec(),
        ));
        let acro_id = doc.add_object(dictionary! {
            "Fields" => Vec::<Object>::new(),
            "XFA" => vec![
                Object::string_literal("config"),
                Object::Reference(cfg),
            ],
        });
        let cat = dictionary! {
            "Type" => "Catalog",
            "AcroForm" => Object::Reference(acro_id),
        };
        assert!(!has_dynamic_xfa(&doc, &cat));
    }

    #[test]
    fn xfa_dynamic_render_outside_config_does_not_trigger() {
        let mut doc = Document::with_version("1.7");
        let xdp = doc.add_object(Stream::new(
            dictionary! {},
            b"<xdp:xdp xmlns:xdp=\"http://ns.adobe.com/xdp/\"><datasets><dynamicRender>required</dynamicRender></datasets></xdp:xdp>".to_vec(),
        ));
        let acro_id = doc.add_object(dictionary! {
            "Fields" => Vec::<Object>::new(),
            "XFA" => Object::Reference(xdp),
        });
        let cat = dictionary! {
            "Type" => "Catalog",
            "AcroForm" => Object::Reference(acro_id),
        };
        assert!(!has_dynamic_xfa(&doc, &cat));
    }
}
