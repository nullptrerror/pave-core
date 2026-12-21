// Copyright 2026 Matias Miranda Noriega (NullPtrError)
// SPDX-License-Identifier: MPL-2.0

use crate::collector::IssueCollector;
use crate::context::ValidationContext;
use crate::models::Occurrence;
use crate::pdf_utils::*;
use roxmltree::Document as XmlDocument;

pub fn check_catalog_and_metadata(ctx: &ValidationContext, collector: &mut IssueCollector) {
    let standards = &["pdfua", "wcag"];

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
        collector.record_pass(standards);
    } else {
        collector.add_issue(
            "MarkedIsTrue-NotMarked",
            "Document is not marked as tagged",
            "failed",
            standards,
            Occurrence {
                page_number: None,
                bounds: None,
                context: Some("Catalog /MarkInfo /Marked is missing or false".to_string()),
                snippet: None,
            },
        );
    }

    // 1b. SuspectsIsFalse: /MarkInfo /Suspects true fails (ISO 14289-1, 7.1).
    let suspects = get_dict_entry(ctx.doc, ctx.catalog, b"MarkInfo")
        .and_then(|m| get_dict(ctx.doc, m))
        .and_then(|m| get_dict_entry(ctx.doc, m, b"Suspects"))
        .and_then(get_bool)
        == Some(true);
    if suspects {
        collector.add_issue(
            "SuspectsIsFalse-SuspectEntryIsSet",
            "\"Suspects\" entry is set",
            "failed",
            standards,
            Occurrence::document(),
        );
    }

    // 1c. XFAIsNotDynamic (ISO 14289-1, 7.15; ISO 32000-1, 7.7.2 Table 28 & 12.7.8 Table 218):
    // Dynamic XFA forms are prohibited in PDF/UA-1. A document without `/AcroForm /XFA` does not
    // contain an XFA form even when `/NeedsRendering true` is present; when `/AcroForm /XFA` is
    // present, the form is dynamic if `/NeedsRendering` is `true` or the XFA `config` packet
    // requests `<dynamicRender>required</dynamicRender>`.
    if has_dynamic_xfa(ctx.doc, ctx.catalog) {
        collector.add_issue(
            "XFAIsNotDynamic-DynamicXFAFormContained",
            "PDF contains a dynamic XFA form",
            "failed",
            &["pdfua"],
            Occurrence::document(),
        );
    }

    // 2. StructTreeRoot presence pass.
    if ctx.struct_tree_root.is_some() && !suspects {
        collector.record_pass(standards);
    }

    // 3. Document language (PDF/UA & WCAG 3.1.1).
    let lang = get_dict_entry(ctx.doc, ctx.catalog, b"Lang").and_then(get_str);
    match document_language_finding(lang.as_deref()) {
        None => {
            collector.record_pass(&["pdfua"]);
            collector.record_pass(&["wcag"]);
        }
        Some((suffix, caption, status)) => {
            collector.add_issue(
                &format!("ValidLanguageCheck-{suffix}"),
                caption,
                status,
                &["pdfua"],
                Occurrence::document(),
            );
            collector.add_issue(
                &format!("WCAG2LanguageOfPageCheckSet-{suffix}"),
                caption,
                status,
                &["wcag"],
                Occurrence::document(),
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
        collector.record_pass(standards);
    } else {
        collector.add_issue(
            "DisplayDocTitleIsTrue-NotSet",
            "\"DisplayDocTitle\" entry is not set",
            "failed",
            standards,
            Occurrence {
                page_number: None,
                bounds: None,
                context: Some("ViewerPreferences /DisplayDocTitle is missing or false".to_string()),
                snippet: None,
            },
        );
    }

    // 5. Metadata stream & XMP checks
    let metadata_obj = get_dict_entry(ctx.doc, ctx.catalog, b"Metadata");
    if let Some(meta_obj) = metadata_obj {
        collector.record_pass(standards);

        let mut xmp_bytes = None;
        if let lopdf::Object::Stream(stream) = resolve(ctx.doc, meta_obj).unwrap_or(meta_obj) {
            xmp_bytes = Some(crate::pdf_utils::decompress_stream_or_raw(
                stream,
                crate::pdf_utils::MAX_AUX_DECOMPRESSED_BYTES,
            ));
        }

        if let Some(bytes) = xmp_bytes {
            let xml_str = String::from_utf8(bytes).unwrap_or_default();
            let parsed = XmlDocument::parse(&xml_str);
            let empty = XmlDocument::parse("<x/>").expect("constant XML");
            let xml_doc = parsed.as_ref().unwrap_or(&empty);

            // Check for PDF/UA identifier (ISO 14289-1, Clause 5: `pdfuaid:part` in namespace
            // `http://www.aiim.org/pdfua/ns/id/` with the required `pdfuaid` prefix written on
            // the property itself, even if another prefix is bound to the same namespace URI).
            const PDFUA_ID_NS: &str = "http://www.aiim.org/pdfua/ns/id/";
            let has_pdfua_id = xml_doc.descendants().any(|n| {
                if !n.is_element() {
                    return false;
                }
                let elem_match = n.tag_name().name() == "part"
                    && n.tag_name().namespace() == Some(PDFUA_ID_NS)
                    && xml_str.get(n.range()).is_some_and(|raw| {
                        raw.starts_with("<pdfuaid:part")
                            && raw.as_bytes().get("<pdfuaid:part".len()).is_some_and(|b| {
                                b.is_ascii_whitespace() || *b == b'>' || *b == b'/'
                            })
                    })
                    && n.text()
                        .map(str::trim)
                        .is_some_and(|v| !v.is_empty() && v.chars().all(|c| c.is_ascii_digit()));
                let attr_match = n.attributes().any(|a| {
                    a.name() == "part"
                        && a.namespace() == Some(PDFUA_ID_NS)
                        && xml_str.get(a.range()).is_some_and(|raw| {
                            raw.starts_with("pdfuaid:part")
                                && raw
                                    .as_bytes()
                                    .get("pdfuaid:part".len())
                                    .is_some_and(|b| b.is_ascii_whitespace() || *b == b'=')
                        })
                        && !a.value().trim().is_empty()
                        && a.value().trim().chars().all(|c| c.is_ascii_digit())
                });
                elem_match || attr_match
            });

            if has_pdfua_id {
                collector.record_pass(&["pdfua"]);
            } else {
                collector.add_issue(
                    "DocumentContainsPDFUAIdentification-PdfUaMissing",
                    "PDF/UA identifier missing",
                    "failed",
                    &["pdfua"],
                    Occurrence {
                        page_number: None,
                        bounds: None,
                        context: Some("pdfuaid:part not found in XMP metadata".to_string()),
                        snippet: None,
                    },
                );
            }

            // Check for Document Title in XMP (`dc:title`)
            let has_title = xml_doc.descendants().any(|n| {
                n.tag_name().name() == "title"
                    && n.descendants()
                        .any(|d| d.is_text() && !d.text().unwrap_or("").trim().is_empty())
            });

            if has_title {
                collector.record_pass(standards);
            } else {
                collector.add_issue(
                    "DocumentContainsTitle-TitleMissingInXmp",
                    "Title missing in document's XMP metadata",
                    "failed",
                    standards,
                    Occurrence {
                        page_number: None,
                        bounds: None,
                        context: Some("dc:title missing or empty in XMP metadata".to_string()),
                        snippet: None,
                    },
                );
            }
        }
    } else {
        collector.add_issue(
            "MetadataInCatalogExists-XmpMetadataMissing",
            "XMP metadata missing in document",
            "failed",
            standards,
            Occurrence::document(),
        );
        collector.add_issue(
            "DocumentContainsPDFUAIdentification-PdfUaMissing",
            "PDF/UA identifier missing",
            "failed",
            &["pdfua"],
            Occurrence {
                page_number: None,
                bounds: None,
                context: Some("Catalog /Metadata stream is missing".to_string()),
                snippet: None,
            },
        );
        collector.add_issue(
            "DocumentContainsTitle-TitleMissingInXmp",
            "Title missing in document's XMP metadata",
            "failed",
            standards,
            Occurrence {
                page_number: None,
                bounds: None,
                context: Some("Catalog /Metadata stream is missing".to_string()),
                snippet: None,
            },
        );
    }

    check_title_generated(ctx, collector);

    // 6. Tab order: every page with annotations must use structure order (`/Tabs /S`).
    for (&page_num, &page_id) in &ctx.pages {
        let Some(page) = ctx
            .doc
            .get_object(page_id)
            .ok()
            .and_then(|o| get_dict(ctx.doc, o))
        else {
            continue;
        };
        let has_annots = !ctx.page_annotations(page).0.is_empty();
        if !has_annots {
            continue;
        }
        if get_dict_entry(ctx.doc, page, b"Tabs")
            .and_then(get_name_string)
            .as_deref()
            == Some("S")
        {
            collector.record_pass(standards);
        } else {
            collector.add_issue(
                "PagesWithAnnotsHaveTabOrderS-TabOrderNotS",
                "Tab order entry in page with annotations not set to \"S\" (structure)",
                "failed",
                standards,
                Occurrence::page(page_num),
            );
        }
    }
}

/// Checks whether the active document title (newer of XMP `dc:title` and Info `/Title`)
/// looks auto-generated from a file path or file name.
fn check_title_generated(ctx: &ValidationContext, collector: &mut IssueCollector) {
    let meta_bad = ctx
        .hooks
        .is_metadata_undecodable(ctx.doc)
        .unwrap_or_else(|| metadata_undecodable(ctx.doc));
    if ctx.hooks.rule_policy().abort_on_undecodable_metadata && meta_bad {
        collector.terminate_generic(
            "DocumentTitleIsNotGenerated",
            crate::structure_model::NULL_REFERENCE,
            &["quality"],
        );
        return;
    }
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
            const DC: &str = "http://purl.org/dc/elements/1.1/";
            const RDF: &str = "http://www.w3.org/1999/02/22-rdf-syntax-ns#";
            let is = |n: &roxmltree::Node, ns: &str, name: &str| {
                n.tag_name().namespace() == Some(ns) && n.tag_name().name() == name
            };
            let items: Vec<_> = xml
                .descendants()
                .filter(|n| is(n, DC, "title"))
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
            "DocumentTitleIsNotGenerated-Autogenerated",
            "Document metadata title may have been automatically generated (path or file name)",
            "warning",
            &["quality"],
            Occurrence::document(),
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

/// Validates BCP 47 / RFC 5646 document language tag syntax and primary language subtag
/// registration on catalog `/Lang` (ISO 14289-1, 7.2).
fn document_language_finding(
    lang: Option<&str>,
) -> Option<(&'static str, &'static str, &'static str)> {
    const SYNTAX: (&str, &str, &str) = (
        "SyntaxError",
        "Document language metadata contains a syntax error",
        "failed",
    );
    const UNKNOWN: (&str, &str, &str) = (
        "PrimarySubtagUnknown",
        "Document language metadata primary subtag is unknown",
        "failed",
    );
    let Some(tag) = lang else {
        return Some(SYNTAX);
    };
    if tag.is_empty() {
        return None;
    }
    let mut parts = tag.split('-');
    let primary = parts.next().unwrap_or("");
    let syntax_ok = (1..=8).contains(&primary.len())
        && primary.chars().all(|c| c.is_ascii_alphabetic())
        && parts
            .all(|p| (1..=8).contains(&p.len()) && p.chars().all(|c| c.is_ascii_alphanumeric()));
    if !syntax_ok {
        return Some(SYNTAX);
    }
    match primary.len() {
        1 if primary.eq_ignore_ascii_case("i") => Some((
            "IANANotRecommended",
            "IANA-defined registrations are not recommended for document language metadata",
            "warning",
        )),
        1 if primary.eq_ignore_ascii_case("x") => Some((
            "PrivateUseSubtags",
            "Private use subtags are not allowed for document language metadata",
            "failed",
        )),
        2 => {
            if is_registered_two_letter_language(primary) {
                None
            } else {
                Some(UNKNOWN)
            }
        }
        3 => None,
        _ => Some(UNKNOWN),
    }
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
