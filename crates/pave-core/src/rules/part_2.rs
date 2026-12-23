// Copyright 2026 Matias Miranda Noriega (NullPtrError)
// SPDX-License-Identifier: MPL-2.0

//! The requirements that PDF/UA-2 (ISO 14289-2) has and PDF/UA-1 does not. They are only checked in
//! files that say they are PDF/UA-2.

use crate::collector::IssueCollector;
use crate::context::ValidationContext;
use crate::models::{quoted, Bounds, Occurrence};
use crate::pdf_utils::*;
use crate::role_map::{structure_type, Standard};
use crate::rules::annotations::{is_type, shown_on_page};
use crate::structure_model::{Node, StructureModel};
use lopdf::{Dictionary, Object};
use std::collections::{HashMap, HashSet};

const UA: &[&str] = &["pdfua"];

/// Nodes of a name tree or an outline that are read at most.
const MOST_NODES: usize = 100_000;
/// Levels above an element that are looked at.
const MOST_LEVELS: usize = 256;
/// Bytes of a rich text or a plain text that are compared.
const MOST_TEXT: usize = 64 << 10;

pub fn check_part_2(
    ctx: &ValidationContext,
    model: &StructureModel,
    collector: &mut IssueCollector,
) {
    if ctx.part != 2 {
        return;
    }
    check_version(ctx, collector);
    check_top_elements(model, collector);
    for index in 0..model.elements.len() {
        check_type(model, index, collector);
        check_namespace(model, index, collector);
        check_annotations_inside(model, index, collector);
        check_private_use(model, index, collector);
    }
    let destinations = Destinations::new(ctx);
    check_annotations(ctx, model, &destinations, collector);
    check_bookmarks(ctx, &destinations, collector);
    check_embedded_files(ctx, collector);
}

fn fail(collector: &mut IssueCollector, id: &str, caption: &str, place: Occurrence) {
    collector.add_issue(id, caption, "failed", UA, place);
}

/// pdf-version (6.1): the file is PDF 2.0. The catalog can name a later version than the header.
fn check_version(ctx: &ValidationContext, collector: &mut IssueCollector) {
    let later = get_dict_entry(ctx.doc, ctx.catalog, b"Version").and_then(get_name_string);
    let header = &ctx.doc.version;
    let version = later.filter(|later| later > header);
    let version = version.as_deref().unwrap_or(header);
    if version.starts_with("2.") {
        collector.record_pass(UA);
    } else {
        fail(
            collector,
            "pdf-version/not-2",
            "File is not PDF 2.0, which PDF/UA-2 requires",
            Occurrence::document().about(format!("The version is {}", quoted(version))),
        );
    }
}

/// document-element (8.2.5.2): the structure tree has one element at its top, a `Document` of the
/// PDF 2.0 namespace.
fn check_top_elements(model: &StructureModel, collector: &mut IssueCollector) {
    const LISTED: usize = 5;
    if !model.has_root() {
        return;
    }
    let is_document = |&top: &usize| {
        let element = &model.elements[top];
        element.mapped == "Document" && element.standard.is_some()
    };
    let top = match model.roots.as_slice() {
        [top] if is_document(top) => *top,
        tops => {
            let mut types: Vec<&str> = tops
                .iter()
                .take(LISTED)
                .map(|&top| model.elements[top].mapped.as_str())
                .collect();
            if tops.len() > LISTED {
                types.push("...");
            }
            let types = match types.as_slice() {
                [] => "The structure tree is empty".to_string(),
                types => format!("At the top: {}", types.join(", ")),
            };
            return fail(
                collector,
                "document-element/missing",
                "Structure tree does not have one Document element at its top",
                Occurrence::document().about(types),
            );
        }
    };
    if model.elements[top].standard == Some(Standard::Pdf2) {
        collector.record_pass(UA);
    } else {
        fail(
            collector,
            "document-element/namespace",
            "Document element at the top is not of the PDF 2.0 namespace",
            Occurrence::document(),
        );
    }
}

/// Requirements for elements of one type.
fn check_type(model: &StructureModel, index: usize, collector: &mut IssueCollector) {
    let element = &model.elements[index];
    let mut fail = |id, caption, context: Option<String>| match context {
        Some(context) => {
            collector.add_element_issue_with(model, index, id, caption, "failed", UA, context)
        }
        None => collector.add_element_issue(model, index, id, caption, "failed", UA),
    };
    match (element.mapped.as_str(), element.standard) {
        // 8.2.5.12.
        ("H", Some(_)) => fail(
            "heading-type/unnumbered",
            "Heading has no level: PDF/UA-2 allows H1, H2 and so on, but not H",
            None,
        ),
        // 8.2.5.14.
        ("Note", Some(Standard::Pdf17)) => fail(
            "note-type/old",
            "Note has the type of PDF 1.7: PDF/UA-2 asks for FENote",
            None,
        ),
        ("Note", Some(Standard::Added("FENote"))) => {
            let kind = model.owned_attribute(index, "FENote", b"NoteType");
            let kind = kind.and_then(get_name_string);
            match kind.as_deref() {
                None | Some("Footnote" | "Endnote" | "None") => {}
                Some(kind) => fail(
                    "note-type/unknown",
                    "Note is neither a Footnote nor an Endnote (NoteType)",
                    Some(format!("NoteType is {}", quoted(kind))),
                ),
            }
        }
        // 8.2.5.8.
        ("TOCI", Some(_)) if !refers(model, index) => fail(
            "toc-reference/missing",
            "Table of contents entry does not name the element that it stands for (/Ref)",
            None,
        ),
        // 8.2.5.29.
        ("math", Some(Standard::MathMl)) => {
            let above = model.ancestors(index).take(MOST_LEVELS);
            let mut above = above.map(|above| &model.elements[above]);
            let parent = above.find(|above| above.mapped != "NonStruct");
            let is_formula = parent.is_some_and(|parent| {
                parent.mapped == "Formula" || parent.standard == Some(Standard::MathMl)
            });
            if !is_formula {
                fail(
                    "math-tagging/outside",
                    "MathML is outside any Formula element",
                    None,
                );
            }
        }
        _ => {}
    }
}

/// Whether the entry `toci` of a table of contents or an element of it names other elements. The
/// entries in it stand for themselves.
fn refers(model: &StructureModel, toci: usize) -> bool {
    let has_reference = |index: usize| {
        let to = model
            .dict(index)
            .and_then(|element| get_dict_entry(model.doc, element, b"Ref"));
        to.and_then(|to| get_array(model.doc, to))
            .is_some_and(|to| !to.is_empty())
    };
    let mut stack = vec![toci];
    while let Some(index) = stack.pop() {
        if has_reference(index) {
            return true;
        }
        let kids = model.elements[index].children.iter().copied();
        stack.extend(kids.filter(|&kid| !matches!(&*model.elements[kid].mapped, "TOC" | "TOCI")));
    }
    false
}

/// role-map-namespace (8.2.4): the mappings of a type do not lead back to its own namespace.
fn check_namespace(model: &StructureModel, index: usize, collector: &mut IssueCollector) {
    let element = &model.elements[index];
    let dict = model.node_of(index).dict;
    if let Some(back) = model.role_map.mapped_back(dict, &element.role) {
        collector.add_element_issue_with(
            model,
            index,
            "role-map-namespace/same",
            "Structure type is mapped to another type of its own namespace",
            "failed",
            UA,
            format!("{} to {}", quoted(&element.role), quoted(back)),
        );
    }
}

/// form-element (8.10.1): a `Form` has one widget. link-target (8.2.5.20): links to different
/// targets are in different elements.
fn check_annotations_inside(model: &StructureModel, index: usize, collector: &mut IssueCollector) {
    let element = &model.elements[index];
    let (is_form, is_link) = match element.mapped.as_str() {
        "Form" => (true, false),
        "Link" | "Reference" => (false, true),
        _ => return,
    };
    let annotations = model.annotations(index);
    if is_form {
        let widgets = annotations
            .clone()
            .filter(|a| is_type(model.doc, a, b"Widget"))
            .count();
        if widgets > 1 {
            collector.add_element_issue_with(
                model,
                index,
                "form-element/several-widgets",
                "Form element holds more than one form field",
                "failed",
                UA,
                format!("The element has {widgets} fields"),
            );
        }
    }
    if is_link {
        let mut targets = annotations
            .filter(|a| is_type(model.doc, a, b"Link"))
            .map(|link| target(model.doc, link));
        let first = targets.next();
        if first.is_some_and(|first| targets.any(|other| !is_same_target(&other, &first))) {
            collector.add_element_issue(
                model,
                index,
                "link-target/mixed",
                "Links to different targets share one element",
                "failed",
                UA,
            );
        }
    }
}

/// Where a link leads, to compare it with others.
fn target<'a>(doc: &'a lopdf::Document, link: &'a Dictionary) -> [Option<&'a Object>; 6] {
    let action = get_dict_entry(doc, link, b"A").and_then(|action| get_dict(doc, action));
    let of_action = |key: &[u8]| action.and_then(|action| get_dict_entry(doc, action, key));
    [
        get_dict_entry(doc, link, b"Dest"),
        of_action(b"S"),
        of_action(b"URI"),
        of_action(b"F"),
        of_action(b"D"),
        of_action(b"SD"),
    ]
}

/// Links can share one large object, which is then not read for each of them.
fn is_same_target(a: &[Option<&Object>; 6], b: &[Option<&Object>; 6]) -> bool {
    a.iter().zip(b).all(|parts| match parts {
        (Some(a), Some(b)) => std::ptr::eq(*a, *b) || a == b,
        (None, None) => true,
        _ => false,
    })
}

/// Whether `text` has characters whose meaning only its author knows.
fn has_private_use(text: &str) -> bool {
    // All of them have UTF-8 forms that start with one of these bytes.
    text.bytes().any(|b| matches!(b, 0xEE | 0xEF | 0xF3 | 0xF4))
        && text.chars().any(|c| {
            matches!(c, '\u{E000}'..='\u{F8FF}' | '\u{F0000}'..='\u{FFFFD}' | '\u{100000}'..='\u{10FFFD}')
        })
}

/// private-use (8.4.3): a text for readers has no characters of a private use area.
fn check_private_use(model: &StructureModel, index: usize, collector: &mut IssueCollector) {
    for (key, name) in [
        (b"Alt".as_slice(), "/Alt"),
        (b"ActualText", "/ActualText"),
        (b"E", "/E"),
    ] {
        let text = model.text_entry(index, key);
        if text.is_some_and(|text| has_private_use(&text)) {
            collector.add_element_issue_with(
                model,
                index,
                "private-use/in-text",
                PRIVATE_USE,
                "failed",
                UA,
                format!("In {name}"),
            );
        }
    }
}

const PRIVATE_USE: &str =
    "Text for assistive technology has characters without a standard meaning (private use area)";

/// The named destinations of a file, and what is a destination to a structure element.
struct Destinations<'a> {
    doc: &'a lopdf::Document,
    names: HashMap<&'a [u8], &'a Object>,
}

impl<'a> Destinations<'a> {
    fn new(ctx: &ValidationContext<'a>) -> Self {
        let doc = ctx.doc;
        let mut names = HashMap::new();
        let old = get_dict_entry(doc, ctx.catalog, b"Dests").and_then(|names| get_dict(doc, names));
        for (name, destination) in old.into_iter().flat_map(|old| old.iter()) {
            names.entry(name.as_slice()).or_insert(destination);
        }
        for (name, destination) in name_tree(ctx, b"Dests") {
            names.entry(name).or_insert(destination);
        }
        Self { doc, names }
    }

    /// Whether `destination` leads to a structure element. `None` if it leads nowhere.
    fn is_structured(&self, destination: &'a Object) -> Option<bool> {
        let object = match resolve(self.doc, destination)? {
            Object::Name(name) => resolve(self.doc, self.names.get(name.as_slice())?)?,
            Object::String(name, _) => resolve(self.doc, self.names.get(name.as_slice())?)?,
            object => object,
        };
        let array = match object {
            Object::Array(array) => array,
            Object::Dictionary(names) if names.has(b"SD") => return Some(true),
            Object::Dictionary(names) => get_array(self.doc, names.get_opt(b"D")?)?,
            _ => return None,
        };
        let first = get_dict(self.doc, array.first()?)?;
        Some(first.has(b"S") && !first.has(b"Annots") && !first.has(b"MediaBox"))
    }

    /// Whether what `owner` opens (a link, a bookmark or the document) is a place in this document
    /// without a structure element.
    fn opens_a_page(&self, action: Option<&'a Object>, destination: Option<&'a Object>) -> bool {
        let action = action.and_then(|action| get_dict(self.doc, action));
        let goes = action.filter(|action| {
            get_dict_entry(self.doc, action, b"S")
                .is_some_and(|kind| kind.as_name().is_ok_and(|kind| kind == b"GoTo"))
        });
        let destination = match goes {
            Some(action) if action.has(b"SD") => return false,
            Some(action) => action.get_opt(b"D"),
            None => destination,
        };
        destination.and_then(|to| self.is_structured(to)) == Some(false)
    }
}

/// The names and values of a name tree of the catalog.
fn name_tree<'a>(ctx: &ValidationContext<'a>, name: &[u8]) -> Vec<(&'a [u8], &'a Object)> {
    let doc = ctx.doc;
    let trees = get_dict_entry(doc, ctx.catalog, b"Names").and_then(|names| get_dict(doc, names));
    let tree = trees.and_then(|trees| get_dict(doc, get_dict_entry(doc, trees, name)?));
    let mut found = Vec::new();
    let mut seen = HashSet::new();
    let mut stack: Vec<&Dictionary> = tree.into_iter().collect();
    while let Some(node) = stack.pop() {
        if seen.len() >= MOST_NODES || !seen.insert(node as *const Dictionary) {
            continue;
        }
        let entries = get_dict_entry(doc, node, b"Names").and_then(|names| get_array(doc, names));
        for pair in entries
            .into_iter()
            .flat_map(|entries| entries.as_chunks::<2>().0)
        {
            if let Some(Object::String(name, _)) = resolve(doc, &pair[0]) {
                found.push((name.as_slice(), &pair[1]));
            }
        }
        let kids = get_dict_entry(doc, node, b"Kids").and_then(|kids| get_array(doc, kids));
        let kids = kids.into_iter().flatten().rev();
        stack.extend(kids.filter_map(|kid| get_dict(doc, kid)));
    }
    found
}

/// structure-destination (8.8) for bookmarks and for the place where the document opens.
fn check_bookmarks<'a>(
    ctx: &ValidationContext<'a>,
    destinations: &Destinations<'a>,
    collector: &mut IssueCollector,
) {
    let doc = ctx.doc;
    let start = ctx.catalog.get_opt(b"OpenAction");
    if destinations.opens_a_page(start, start) {
        fail(
            collector,
            "structure-destination/at-opening",
            "Document opens at a place on a page, not at a structure element",
            Occurrence::document(),
        );
    }
    let outlines = get_dict_entry(doc, ctx.catalog, b"Outlines");
    let outlines = outlines.and_then(|outlines| get_dict(doc, outlines));
    let next = |item: &'a Dictionary, key: &[u8]| get_dict(doc, item.get_opt(key)?);
    let mut seen = HashSet::new();
    let mut stack: Vec<&Dictionary> = Vec::new();
    stack.extend(outlines.and_then(|outlines| next(outlines, b"First")));
    while let Some(item) = stack.pop() {
        if seen.len() >= MOST_NODES || !seen.insert(item as *const Dictionary) {
            continue;
        }
        let title = get_dict_entry(doc, item, b"Title").and_then(get_str);
        let title = title.unwrap_or_default();
        let place = || Occurrence::document().about(format!("Bookmark {}", quoted(&title)));
        if destinations.opens_a_page(item.get_opt(b"A"), item.get_opt(b"Dest")) {
            fail(
                collector,
                "structure-destination/of-bookmark",
                "Bookmark leads to a place on a page, not to a structure element",
                place(),
            );
        }
        if has_private_use(&title) {
            fail(collector, "private-use/in-text", PRIVATE_USE, place());
        }
        stack.extend(next(item, b"Next"));
        stack.extend(next(item, b"First"));
    }
}

/// embedded-file-description (8.14.1): the files in the list of embedded files have a description.
fn check_embedded_files(ctx: &ValidationContext, collector: &mut IssueCollector) {
    let doc = ctx.doc;
    for (_, file) in name_tree(ctx, b"EmbeddedFiles") {
        let Some(file) = get_dict(doc, file) else {
            continue;
        };
        let text = |key: &[u8]| get_dict_entry(doc, file, key).and_then(get_str);
        if text(b"Desc").is_some_and(|description| !description.trim().is_empty()) {
            collector.record_pass(UA);
            continue;
        }
        let name = text(b"UF").or_else(|| text(b"F"));
        let place = match name {
            Some(name) => Occurrence::document().about(format!("File {}", quoted(&name))),
            None => Occurrence::document(),
        };
        fail(
            collector,
            "embedded-file-description/missing",
            "Embedded file has no description (/Desc)",
            place,
        );
    }
}

/// The text of rich text, without its tags and white space.
fn plain(rich: &str) -> Option<String> {
    let rich = roxmltree::Document::parse(rich.trim_start_matches('\u{feff}')).ok()?;
    let texts = rich.descendants().filter(|node| node.is_text());
    let texts: String = texts.filter_map(|node| node.text()).collect();
    Some(without_space(&texts))
}

fn without_space(text: &str) -> String {
    text.chars().filter(|c| !c.is_whitespace()).collect()
}

/// A text string or the text of a stream, if it is short enough to be read as a whole.
fn text_or_stream(ctx: &ValidationContext, dict: &Dictionary, key: &[u8]) -> Option<String> {
    match get_dict_entry(ctx.doc, dict, key)? {
        Object::Stream(stream) => {
            // Empty if it is too long.
            let bytes = decompress_stream_or_raw(stream, MOST_TEXT);
            String::from_utf8(bytes)
                .ok()
                .filter(|text| !text.is_empty())
        }
        text @ Object::String(bytes, _) if bytes.len() < MAX_TEXT_BYTES => get_str(text),
        _ => None,
    }
}

/// Whether the rich text in `rich` says something else than the text in `text`.
fn says_something_else(
    ctx: &ValidationContext,
    dict: &Dictionary,
    rich: &[u8],
    text: &[u8],
) -> bool {
    let rich = text_or_stream(ctx, dict, rich).and_then(|rich| plain(&rich));
    let text = text_or_stream(ctx, dict, text);
    match (rich, text) {
        (Some(rich), Some(text)) => rich != without_space(&text),
        _ => false,
    }
}

const FLAG_INVISIBLE: i64 = 1;
const FLAG_NO_VIEW: i64 = 1 << 5;
const FLAG_TOGGLE_NO_VIEW: i64 = 1 << 8;

/// Requirements for the annotations of all pages.
fn check_annotations<'a>(
    ctx: &ValidationContext<'a>,
    model: &StructureModel<'a>,
    destinations: &Destinations<'a>,
    collector: &mut IssueCollector,
) {
    let doc = ctx.doc;
    // Fields can share one element, so each is looked at once.
    let mut labelled: HashMap<*const Dictionary, bool> = HashMap::new();
    for (&number, &page_id) in &ctx.pages {
        let page = doc.get_object(page_id).ok();
        let Some(page) = page.and_then(|page| get_dict(doc, page)) else {
            continue;
        };
        for annotation in ctx.page_annotations(page) {
            let Some(annotation) = get_dict(doc, annotation) else {
                continue;
            };
            let entry = |key: &[u8]| get_dict_entry(doc, annotation, key);
            let subtype = entry(b"Subtype").and_then(get_name_string);
            let subtype = subtype.unwrap_or_default();
            let rect = entry(b"Rect").and_then(|rect| get_rect_resolved(doc, rect));
            let place = || {
                let bounds = rect.map(|r| Bounds::new(r[0], r[1], r[2], r[3]));
                Occurrence::at(Some(number), bounds)
            };
            let kind = || place().about(format!("{subtype} annotation"));
            let owner = annotation
                .get_opt(b"StructParent")
                .and_then(|key| ctx.parent_tree_get(key.as_i64().ok()?))
                .filter(|owner| matches!(owner, Object::Reference(_)))
                .and_then(|owner| model.node(owner))
                .filter(|&owner| !is_in_artifact(model, owner));
            let contents = entry(b"Contents").and_then(get_str);
            let has_contents = contents
                .as_ref()
                .is_some_and(|text| !text.trim().is_empty());

            // hidden-annotation (8.9.2.2).
            let flags = entry(b"F").and_then(|flags| flags.as_i64().ok());
            let flags = flags.unwrap_or(0);
            let is_hidden = flags & FLAG_INVISIBLE != 0
                || flags & (FLAG_NO_VIEW | FLAG_TOGGLE_NO_VIEW) == FLAG_NO_VIEW;
            if is_hidden && owner.is_some() {
                fail(
                    collector,
                    "hidden-annotation/tagged",
                    "Annotation that is never shown is tagged as content",
                    kind(),
                );
            }

            // annotation-alt (8.9.4.2): two descriptions of the same thing are the same.
            let alt = owner.and_then(|owner| get_dict_entry(doc, owner.dict, b"Alt"));
            let alt = alt.and_then(get_str);
            if let (Some(contents), Some(alt)) = (&contents, &alt) {
                if without_space(contents) != without_space(alt) {
                    fail(
                        collector,
                        "annotation-alt/different",
                        "Annotation and its structure element have different descriptions (/Contents and /Alt)",
                        place().about(format!("{} and {}", quoted(contents), quoted(alt))),
                    );
                }
            }
            if contents.as_deref().is_some_and(has_private_use) {
                fail(collector, "private-use/in-text", PRIVATE_USE, kind());
            }

            match subtype.as_str() {
                "Link"
                    if destinations
                        .opens_a_page(annotation.get_opt(b"A"), annotation.get_opt(b"Dest")) =>
                {
                    fail(
                        collector,
                        "structure-destination/of-link",
                        "Link leads to a place on a page, not to a structure element",
                        place(),
                    );
                }
                // 8.9.2.4.9.
                "Popup" if owner.is_some() => fail(
                    collector,
                    "popup-tagging/tagged",
                    "Popup window of a comment is tagged as content",
                    place(),
                ),
                // 8.9.2.4.11.
                "Sound" | "Movie" => fail(
                    collector,
                    "annotation-type/forbidden",
                    "Page has an annotation of a type that PDF/UA-2 forbids",
                    kind(),
                ),
                // 8.9.2.4.10.
                "FileAttachment" => {
                    let file = entry(b"FS").and_then(|file| get_dict(doc, file));
                    if file.is_some_and(|file| !file.has(b"AFRelationship")) {
                        fail(
                            collector,
                            "file-relationship/missing",
                            "Attached file does not say what it is for the document (/AFRelationship)",
                            place(),
                        );
                    }
                }
                "Widget" => {
                    let is_shown = shown_on_page(ctx, annotation, page_id);
                    let form = owner.filter(|_| is_shown);
                    let is_labelled = has_contents
                        || form.is_none_or(|form| {
                            model.mapped_type(form.dict).as_deref() != Some("Form")
                                || *labelled
                                    .entry(form.dict)
                                    .or_insert_with(|| has_label(model, form))
                        });
                    // field-label (8.10.2.3).
                    if !is_labelled {
                        fail(
                            collector,
                            "field-label/missing",
                            "Form field has neither a label (Lbl) nor a description (/Contents)",
                            place(),
                        );
                    } else if form.is_some() && !has_contents && annotation.has(b"AA") {
                        fail(
                            collector,
                            "field-label/actions",
                            "Form field with actions has no description (/Contents)",
                            place(),
                        );
                    }
                    // widget-size (8.9.2.4.13).
                    if owner.is_some() && rect.is_some_and(|r| r[0] == r[2] && r[1] == r[3]) {
                        fail(
                            collector,
                            "widget-size/zero",
                            "Form field without a size is tagged as content",
                            place(),
                        );
                    }
                }
                _ => {}
            }

            // rich-text (8.9.2.3 and 8.10.3.3).
            let (rich, text): (&[u8], &[u8]) = match subtype.as_str() {
                "Widget" => (b"RV", b"V"),
                _ => (b"RC", b"Contents"),
            };
            if annotation.has(rich) && says_something_else(ctx, annotation, rich, text) {
                fail(
                    collector,
                    "rich-text/different",
                    "Text with formatting differs from the plain text for it",
                    kind(),
                );
            }
        }
    }
}

/// Whether `node` is in an `Artifact` element of PDF 2.0.
fn is_in_artifact<'a>(model: &StructureModel<'a>, node: Node<'a>) -> bool {
    model
        .chain(node)
        .any(|node| model.standard_type(node.dict) == Some(Standard::Added("Artifact")))
}

/// Whether the element `form` has a label.
fn has_label(model: &StructureModel, form: Node) -> bool {
    match form.index {
        Some(index) => model
            .kid_elements(index)
            .any(|kid| model.elements[kid].mapped == "Lbl"),
        None => crate::structure_model::kids(model.doc, form.dict)
            .into_iter()
            .filter_map(|kid| get_dict(model.doc, kid))
            .any(|kid| {
                let role = get_dict_entry(model.doc, kid, b"S").and_then(structure_type);
                role.is_some() && model.mapped_type(kid).as_deref() == Some("Lbl")
            }),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_characters_of_private_use_areas() {
        for text in ["", "plain", "\u{FB01}", "\u{FEFF}", "\u{1F600}", "日本語"] {
            assert!(!has_private_use(text), "{text:?}");
        }
        for text in ["a\u{F0B7}", "\u{E000}", "\u{F0001}", "\u{10FFFD}"] {
            assert!(has_private_use(text), "{text:?}");
        }
    }

    #[test]
    fn compares_rich_text_without_its_tags() {
        let rich = "<?xml version=\"1.0\"?><body xmlns=\"http://www.w3.org/1999/xhtml\"><p>Some <b>bold</b> text</p></body>";
        assert_eq!(plain(rich).as_deref(), Some("Someboldtext"));
        assert_eq!(plain("no xml"), None);
    }
}
