// Copyright 2026 Matias Miranda Noriega (NullPtrError)
// SPDX-License-Identifier: MPL-2.0

//! Annotation checks (Matterhorn 28): the structure element an annotation is nested in
//! (resolved via `/StructParent` in the ParentTree) and its alternative description.
//! Findings are located at the annotation's `/Rect` as written.

use crate::collector::IssueCollector;
use crate::content_model::{LeafKind, PageContent};
use crate::context::ValidationContext;
use crate::fasthash::{FastMap, FastSet};
use crate::models::{quoted, Bounds, Occurrence};
use crate::pdf_utils::*;
use crate::role_map::Standard;
use crate::rules::artifacted::text as leaf_text;
use crate::rules::destinations::Destinations;
use crate::rules::placeholder::{is_bare_number_name, is_no_name};
use crate::rules::text::page_by_number;
use crate::structure_model::{Above, Node, StructureModel};
use crate::walker::{paints_content, DocumentReading, PaintCost};
use lopdf::{Dictionary, Object};
use std::rc::Rc;

const ALL: &[&str] = &["pdfua", "wcag", "quality"];

const UA_WCAG: &[&str] = &["pdfua", "wcag"];
const UA: &[&str] = &["pdfua"];
const WCAG: &[&str] = &["wcag"];

/// Whether `annotation` is of the type `subtype`.
pub fn is_type(doc: &lopdf::Document, annotation: &Dictionary, subtype: &[u8]) -> bool {
    let name = get_dict_entry(doc, annotation, b"Subtype");
    name.is_some_and(|name| name.as_name().is_ok_and(|name| name == subtype))
}

/// What the appearances of printer's marks paint (ISO 14289-1, 7.18.8).
#[derive(Default)]
struct PrinterMarks {
    /// Whether an appearance paints anything but artifacts, if it can be read. Marks often share
    /// one.
    judged: FastMap<lopdf::ObjectId, Option<bool>>,
    reading: DocumentReading,
    /// The work so far, in bytes and operations.
    work: usize,
}

impl PrinterMarks {
    /// Whether the normal appearance of `mark`, in any of its states, paints anything but
    /// artifacts. `None` if that cannot be read.
    fn paints_content(&mut self, doc: &lopdf::Document, mark: &Dictionary) -> Option<bool> {
        const STATES: usize = 16;
        const WORK: usize = 32 << 20;
        let looks = get_dict_entry(doc, mark, b"AP").and_then(|looks| get_dict(doc, looks));
        let Some(look) = looks.and_then(|looks| looks.get_opt(b"N")) else {
            return Some(false);
        };
        let forms: Vec<&Object> = match resolve(doc, look) {
            Some(Object::Dictionary(states)) => {
                states.iter().map(|(_, form)| form).take(STATES).collect()
            }
            _ => vec![look],
        };
        let mut is_content = Some(false);
        for form in forms
            .into_iter()
            .filter_map(|form| form.as_reference().ok())
        {
            let judged = match self.judged.get(&form) {
                Some(judged) => *judged,
                None if self.work > WORK => None,
                None => {
                    let mut cost = PaintCost::default();
                    let judged = paints_content(doc, form, &self.reading, &mut cost).ok();
                    self.work += cost.bytes + cost.operations;
                    self.judged.insert(form, judged);
                    judged
                }
            };
            match judged {
                Some(true) => return Some(true),
                Some(false) => {}
                None => is_content = None,
            }
        }
        is_content
    }
}

pub fn check_annotations(
    ctx: &ValidationContext,
    model: &StructureModel,
    collector: &mut IssueCollector,
) {
    let mut marks = PrinterMarks::default();
    let destinations = Destinations::new(ctx.doc, ctx.catalog);
    // Only look up toc-target/invalid when a missing destination could be reported twice.
    let invalid_toc_links = std::cell::LazyCell::new(|| {
        super::toci::entry_targets(model, ctx.catalog)
            .filter(|(.., target)| target.is_none())
            .map(|(_, _, a, _)| std::ptr::from_ref(a))
            .collect::<FastSet<_>>()
    });
    for (&page_number, &page_id) in &ctx.pages {
        let Some(page) = ctx
            .doc
            .get_object(page_id)
            .ok()
            .and_then(|o| get_dict(ctx.doc, o))
        else {
            continue;
        };
        if !ctx.reads_annotations(page) {
            collector.add_unchecked(
                "annotations/not-checked",
                "Pages share long lists of annotations, which were not checked on all of them",
                ALL,
                Occurrence::page(page_number),
            );
        }
        for item in ctx.page_annotations(page) {
            let Some(annot) = get_dict(ctx.doc, item) else {
                continue;
            };
            let subtype = get_dict_entry(ctx.doc, annot, b"Subtype")
                .and_then(get_name_string)
                .unwrap_or_default();
            // Popups are part of their parent annotation's appearance.
            if subtype == "Popup" {
                continue;
            }
            let owner = annot
                .get_opt(b"StructParent")
                .and_then(|o| o.as_i64().ok())
                .and_then(|key| ctx.parent_tree_get(key))
                .filter(|entry| matches!(entry, Object::Reference(_)))
                .and_then(|entry| model.node(entry));
            let is_attached = || owner.is_some_and(|owner| belongs_to_a_tree(model, owner));
            let owner = owner.map(|owner| owner.dict);
            let role = owner.and_then(|e| model.mapped_type(e));
            let is_artifact = ctx.part == 2
                && owner
                    .is_some_and(|e| model.standard_type(e) == Some(Standard::Added("Artifact")));
            let rect =
                get_dict_entry(ctx.doc, annot, b"Rect").and_then(|r| get_rect_resolved(ctx.doc, r));
            let occurrence = || {
                Occurrence::at(
                    Some(page_number),
                    rect.map(|r| Bounds::new(r[0], r[1], r[2], r[3])),
                )
            };

            if subtype.is_empty() {
                collector.add_issue(
                    "annotation-type/missing",
                    "Annotation does not say what type it is (/Subtype)",
                    "failed",
                    UA,
                    occurrence(),
                );
            } else {
                collector.record_pass(UA);
            }
            // trap-network and printer-mark judge every annotation.
            if subtype == "TrapNet" {
                collector.add_issue(
                    "trap-network/present",
                    "Page has a trap network annotation, which PDF/UA forbids",
                    "failed",
                    &["pdfua"],
                    occurrence(),
                );
            } else {
                collector.record_pass(&["pdfua"]);
            }
            if subtype == "PrinterMark" {
                if is_attached() {
                    collector.add_issue(
                        "printer-mark/tagged",
                        "Printer's mark is tagged as content; it must be an artifact",
                        "failed",
                        &["pdfua"],
                        occurrence(),
                    );
                } else {
                    collector.record_pass(&["pdfua"]);
                    match marks.paints_content(ctx.doc, annot) {
                        _ if ctx.part == 2 => {}
                        Some(false) => collector.record_pass(UA),
                        Some(true) => collector.add_issue(
                            "printer-mark/content",
                            "Printer's mark paints something that is not marked as an artifact",
                            "failed",
                            UA,
                            occurrence(),
                        ),
                        None => collector.add_unchecked(
                            "printer-mark/not-checked",
                            "What a printer's mark paints could not be read",
                            UA,
                            occurrence(),
                        ),
                    }
                }
            }

            // Nesting checks: link-tagging, widget-tagging, and annotation-tagging.
            let (check, tag, message) = match subtype.as_str() {
                "Link" => (
                    "link-tagging",
                    "Link",
                    "Link is outside any Link structure element",
                ),
                "Widget" => (
                    "widget-tagging",
                    "Form",
                    "Form field is outside any Form structure element",
                ),
                "PrinterMark" | "TrapNet" => ("", "", ""),
                _ => (
                    "annotation-tagging",
                    "Annot",
                    "Annotation is outside any Annot structure element",
                ),
            };
            // Says which link or field or what type of annotation it is.
            let kind = || match check {
                "link-tagging" => link_address(ctx, annot).map(|to| format!("Link to {to}")),
                "widget-tagging" => widget_name(ctx, annot).map(|name| format!("Field {name}")),
                "annotation-tagging" if subtype.is_empty() => {
                    Some("Annotation without a type".to_string())
                }
                "annotation-tagging" => Some(format!("{subtype} annotation")),
                _ => None,
            };
            let shown = shown_on_page(ctx, annot, page_id) && !is_artifact;
            // In PDF 2.0, an annotation outside the structure tree is an artifact, so only WCAG
            // asks for a tag. A link may also be in a `Reference`.
            let untagged = if ctx.part == 2 { WCAG } else { UA_WCAG };
            let is_right = role.as_deref() == Some(tag)
                || (ctx.part == 2 && tag == "Link" && role.as_deref() == Some("Reference"));
            if !check.is_empty() && shown {
                if !is_attached() {
                    collector.add_issue(
                        &format!("{check}/untagged"),
                        message,
                        "failed",
                        untagged,
                        Occurrence {
                            context: kind(),
                            ..occurrence()
                        },
                    );
                } else if is_right {
                    collector.record_pass_of(check, UA_WCAG);
                } else {
                    let owner = match &role {
                        Some(role) => format!("element {role}"),
                        None => "an element without a type".to_string(),
                    };
                    collector.add_issue(
                        &format!("{check}/wrong-element"),
                        message,
                        "failed",
                        UA_WCAG,
                        occurrence().about(match kind() {
                            Some(kind) => format!("{kind}, in {owner}"),
                            None => format!("In {owner}"),
                        }),
                    );
                }
            }

            // annotation-alt and link-description. ISO 14289-1, 7.18.1 takes `/Contents`, or `/Alt`
            // on the enclosing structure element. For links, 7.18.5 takes only `/Contents`. WCAG
            // 2.x, 2.4.4 names a link by the text inside it, so that finding is PDF/UA only.
            if !shown || matches!(subtype.as_str(), "Widget" | "PrinterMark" | "TrapNet") {
                continue;
            }
            if subtype == "Link"
                && rect.is_some_and(|[x, y, right, top]| x != right && y != top)
                && destinations.missing_for(annot)
                && !get_dict_entry(ctx.doc, annot, b"F")
                    .and_then(|f| f.as_i64().ok())
                    .is_some_and(|flags| flags & 32 != 0)
                && !invalid_toc_links.contains(&std::ptr::from_ref(annot))
            {
                collector.add_issue(
                    "link-destination/missing",
                    "Link points to a missing destination in this document",
                    "warning",
                    &["quality"],
                    occurrence(),
                );
            }
            if subtype == "Link" && sends_position(ctx, annot) {
                collector.add_issue(
                    "link-map/on-server",
                    "Link sends the place of the mouse pointer to a server (/IsMap); readers need another way to do the same",
                    "warning",
                    if ctx.part == 2 { &["quality"] } else { UA },
                    Occurrence {
                        context: kind(),
                        ..occurrence()
                    },
                );
            }
            let contents = get_dict_entry(ctx.doc, annot, b"Contents").and_then(get_str);
            let (rule, standards, description, captions) = if subtype == "Link" {
                (
                    "link-description",
                    UA,
                    Description::of([contents]),
                    [
                        "Link has no description (/Contents)",
                        "Link description (/Contents) is blank",
                    ],
                )
            } else {
                let alt = owner.and_then(|e| text_entry(ctx, e, b"Alt"));
                // PDF/UA-2 names the types that need a text. The icon of a stamp has a name.
                let icon = get_dict_entry(ctx.doc, annot, b"Name").and_then(get_name_string);
                let icon = icon.filter(|_| ctx.part == 2 && subtype == "Stamp");
                let is_named = matches!(
                    subtype.as_str(),
                    "Stamp" | "Ink" | "Screen" | "3D" | "RichMedia"
                );
                (
                    "annotation-alt",
                    if ctx.part == 1 || is_named {
                        UA_WCAG
                    } else {
                        WCAG
                    },
                    Description::of([contents, alt, icon]),
                    [
                        "Annotation has no description",
                        "Annotation description (/Contents) is blank",
                    ],
                )
            };
            let (finding, caption) = match description {
                Description::Present => {
                    collector.record_pass_of(rule, standards);
                    continue;
                }
                Description::Missing => ("missing", captions[0]),
                Description::Blank => ("blank", captions[1]),
            };
            collector.add_issue(
                &format!("{rule}/{finding}"),
                caption,
                "failed",
                standards,
                Occurrence {
                    context: kind(),
                    ..occurrence()
                },
            );
        }
    }
}

/// Whether a link adds the place of the mouse pointer to its address (ISO 32000-1, Table 206), so
/// that a server decides where it leads.
fn sends_position(ctx: &ValidationContext, link: &Dictionary) -> bool {
    let action = get_dict_entry(ctx.doc, link, b"A").and_then(|a| get_dict(ctx.doc, a));
    action.is_some_and(|action| {
        let entry = |key| get_dict_entry(ctx.doc, action, key);
        entry(b"S").and_then(|s| s.as_name().ok()) == Some(b"URI")
            && entry(b"IsMap").and_then(|map| map.as_bool().ok()) == Some(true)
    })
}

/// The web address that a link leads to, in quotation marks.
pub(crate) fn link_address(ctx: &ValidationContext, link: &Dictionary) -> Option<String> {
    let action = get_dict_entry(ctx.doc, link, b"A").and_then(|a| get_dict(ctx.doc, a))?;
    let address = get_dict_entry(ctx.doc, action, b"URI").and_then(get_str)?;
    Some(quoted(&address))
}

/// What the entries that may describe an object say about it.
#[derive(Clone, Copy, PartialEq)]
enum Description {
    Present,
    /// An entry is there, but it holds no visible text.
    Blank,
    Missing,
}

impl Description {
    fn of<const N: usize>(entries: [Option<String>; N]) -> Self {
        let mut found = Description::Missing;
        for text in entries.into_iter().flatten() {
            if !text.trim().is_empty() {
                return Description::Present;
            }
            found = Description::Blank;
        }
        found
    }
}

/// Returns whether the page shows the annotation: its hidden flag is off, and its rectangle
/// overlaps the crop box. ISO 14289-1, 7.18.1 exempts all others.
pub(crate) fn shown_on_page(
    ctx: &ValidationContext,
    annot: &Dictionary,
    page_id: lopdf::ObjectId,
) -> bool {
    let hidden = get_dict_entry(ctx.doc, annot, b"F")
        .and_then(|f| f.as_i64().ok())
        .is_some_and(|f| f & 2 != 0);
    // ISO 32000-1, 7.9.5: a rectangle may name any two diagonally opposite corners.
    let ordered = |b: [f64; 4]| {
        [
            b[0].min(b[2]),
            b[1].min(b[3]),
            b[0].max(b[2]),
            b[1].max(b[3]),
        ]
    };
    let rect = get_dict_entry(ctx.doc, annot, b"Rect").and_then(|r| get_rect_resolved(ctx.doc, r));
    !hidden
        && rect
            .map(ordered)
            .zip(page_crop_box(ctx, page_id).map(ordered))
            .is_some_and(|(r, c)| c[2] > r[0] && c[0] < r[2] && c[3] > r[1] && c[1] < r[3])
}

#[derive(Clone, Copy, PartialEq)]
enum FieldKind {
    Field,
    MergedWidget,
    Widget,
    Invalid,
}

/// What an entry of the field tree is. A kid without a name of its own (`/T`) is a widget of the
/// field above it, also if it repeats what it would inherit (ISO 32000-1, 12.7.3).
fn field_kind(ctx: &ValidationContext, dict: &Dictionary, is_kid: bool) -> FieldKind {
    match get_dict_entry(ctx.doc, dict, b"Subtype").map(|s| s.as_name().ok()) {
        None => FieldKind::Field,
        Some(Some(b"Widget")) if is_kid && !dict.has(b"T") => FieldKind::Widget,
        Some(Some(b"Widget")) => FieldKind::MergedWidget,
        _ => FieldKind::Invalid,
    }
}

fn field_kids<'a>(ctx: &ValidationContext<'a>, dict: &'a Dictionary) -> Vec<&'a Dictionary> {
    get_dict_entry(ctx.doc, dict, b"Kids")
        .and_then(|k| get_array(ctx.doc, k))
        .into_iter()
        .flatten()
        .filter_map(|k| get_dict(ctx.doc, k))
        .collect()
}

/// The name of a field below the one named `above` (ISO 32000-1, 12.7.3.2), or as much of it as a
/// report needs.
fn full_name(ctx: &ValidationContext, field: &Dictionary, above: &str) -> String {
    const LENGTH: usize = 200;
    let name = get_dict_entry(ctx.doc, field, b"T").and_then(get_str);
    let name = name.unwrap_or_default();
    let dot = if above.is_empty() || name.is_empty() {
        ""
    } else {
        "."
    };
    let name = [above, dot, &name].concat();
    name.chars().take(LENGTH).collect()
}

/// The name of the field that a widget belongs to.
pub(crate) fn widget_name(ctx: &ValidationContext, widget: &Dictionary) -> Option<String> {
    let levels: Vec<_> = field_levels(ctx.doc, widget).collect();
    let above = levels.into_iter().rev();
    let name = above.fold(String::new(), |above, field| full_name(ctx, field, &above));
    (!name.is_empty()).then_some(name)
}

/// The caption of a push button. Assistive technology reads it as the name of the button (WCAG
/// technique PDF12).
fn button_caption<'a>(ctx: &ValidationContext<'a>, widget: &'a Dictionary) -> Option<String> {
    const PUSH_BUTTON: i64 = 1 << 16;
    let inherited = |key: &[u8]| inherited_field_entry(ctx.doc, widget, key);
    let kind = inherited(b"FT").and_then(|kind| kind.as_name().ok());
    let flags = inherited(b"Ff").and_then(|flags| flags.as_i64().ok());
    if kind != Some(b"Btn") || flags.unwrap_or(0) & PUSH_BUTTON == 0 {
        return None;
    }
    let look = get_dict_entry(ctx.doc, widget, b"MK").and_then(|look| get_dict(ctx.doc, look))?;
    get_dict_entry(ctx.doc, look, b"CA").and_then(get_str)
}

/// The widgets of the pages, and which page each is on.
#[derive(Default)]
struct Widgets<'a> {
    all: Vec<&'a Dictionary>,
    page_of: FastMap<*const Dictionary, (u32, lopdf::ObjectId)>,
}

impl<'a> Widgets<'a> {
    fn new(ctx: &ValidationContext<'a>) -> Self {
        let mut widgets = Self::default();
        for (&number, &id) in &ctx.pages {
            let page = ctx.doc.get_object(id).ok();
            let Some(page) = page.and_then(|page| get_dict(ctx.doc, page)) else {
                continue;
            };
            for annotation in ctx.page_annotations(page) {
                let Some(annotation) = get_dict(ctx.doc, annotation) else {
                    continue;
                };
                widgets.page_of.insert(annotation, (number, id));
                if is_type(ctx.doc, annotation, b"Widget") {
                    widgets.all.push(annotation);
                }
            }
        }
        widgets
    }

    fn page(&self, widget: &Dictionary) -> Option<(u32, lopdf::ObjectId)> {
        self.page_of.get(&std::ptr::from_ref(widget)).copied()
    }

    /// Whether a page shows `widget`. An annotation that is in the `/Annots` of no page is on none
    /// (ISO 32000-1, 12.5.2). Signatures that nobody should see are often made this way.
    fn is_shown(&self, ctx: &ValidationContext, widget: &Dictionary) -> bool {
        let page = self.page(widget);
        page.is_some_and(|(_, page)| shown_on_page(ctx, widget, page))
    }
}

/// A form field with its widgets.
struct Field<'a> {
    dict: &'a Dictionary,
    /// The name of the field above it.
    above: Rc<str>,
    widgets: Vec<&'a Dictionary>,
}

/// field-name: a form field needs a `/TU`, or an `/Alt` on the structure element around each
/// widget that a page shows (ISO 14289-1, 7.18.1).
pub fn check_form_fields(
    ctx: &ValidationContext,
    model: &StructureModel,
    collector: &mut IssueCollector,
) {
    check_form_fields_on_pages(ctx, model, &[], collector);
}

pub(crate) fn check_form_fields_on_pages(
    ctx: &ValidationContext,
    model: &StructureModel,
    pages: &[PageContent],
    collector: &mut IssueCollector,
) {
    let widgets = Widgets::new(ctx);
    let mut seen = FastSet::default();
    for field in listed_fields(ctx, &mut seen) {
        check_field_name(ctx, model, pages, &widgets, &field, collector);
    }
    for field in unlisted_fields(ctx, &widgets, &seen) {
        check_field_name(ctx, model, pages, &widgets, &field, collector);
    }
}

/// The fields in the tree of `/AcroForm /Fields` that have widgets or nothing below them. What is
/// in the tree is added to `seen`.
fn listed_fields<'a>(
    ctx: &ValidationContext<'a>,
    seen: &mut FastSet<*const Dictionary>,
) -> Vec<Field<'a>> {
    let form = get_dict_entry(ctx.doc, ctx.catalog, b"AcroForm");
    let form = form.and_then(|form| get_dict(ctx.doc, form));
    let roots = form.and_then(|form| get_dict_entry(ctx.doc, form, b"Fields"));
    let roots = roots.and_then(|roots| get_array(ctx.doc, roots));
    // Each field, the name of the field above it, and whether there is one.
    let no_name: Rc<str> = "".into();
    let roots = roots.into_iter().flatten().rev();
    let roots = roots.filter_map(|root| Some((get_dict(ctx.doc, root)?, no_name.clone(), false)));
    let mut queue: Vec<(&Dictionary, Rc<str>, bool)> = roots.collect();
    let mut fields = Vec::new();
    while let Some((dict, above, is_kid)) = queue.pop() {
        if !seen.insert(std::ptr::from_ref(dict)) {
            continue;
        }
        let kind = field_kind(ctx, dict, is_kid);
        if kind == FieldKind::MergedWidget {
            let widgets = vec![dict];
            fields.push(Field {
                dict,
                above,
                widgets,
            });
            continue;
        }
        if kind != FieldKind::Field {
            continue;
        }
        let mut widgets = Vec::new();
        let mut below = Vec::new();
        for kid in field_kids(ctx, dict) {
            match field_kind(ctx, kid, true) {
                FieldKind::Field | FieldKind::MergedWidget => below.push(kid),
                FieldKind::Widget => widgets.push(kid),
                FieldKind::Invalid => {}
            }
        }
        seen.extend(widgets.iter().map(|&widget| std::ptr::from_ref(widget)));
        if !below.is_empty() {
            let name: Rc<str> = full_name(ctx, dict, &above).into();
            queue.extend(below.iter().rev().map(|&kid| (kid, name.clone(), true)));
        }
        if below.is_empty() || !widgets.is_empty() {
            fields.push(Field {
                dict,
                above,
                widgets,
            });
        }
    }
    fields
}

/// The fields of the widgets that a page shows, but that are not in the field tree, which `seen`
/// holds. Whoever reads the page meets them all the same.
fn unlisted_fields<'a>(
    ctx: &ValidationContext<'a>,
    widgets: &Widgets<'a>,
    seen: &FastSet<*const Dictionary>,
) -> Vec<Field<'a>> {
    let mut fields: Vec<Field> = Vec::new();
    let mut place_of: FastMap<*const Dictionary, usize> = FastMap::default();
    for &widget in &widgets.all {
        if seen.contains(&std::ptr::from_ref(widget)) || !widgets.is_shown(ctx, widget) {
            continue;
        }
        let levels: Vec<&Dictionary> = field_levels(ctx.doc, widget).collect();
        let named = levels.iter().position(|dict| dict.has(b"T")).unwrap_or(0);
        let dict = levels[named];
        let place = *place_of.entry(dict).or_insert(fields.len());
        if place == fields.len() {
            let above = levels[named + 1..].iter().rev();
            let above = above.fold(String::new(), |above, dict| full_name(ctx, dict, &above));
            fields.push(Field {
                dict,
                above: above.into(),
                widgets: Vec::new(),
            });
        }
        fields[place].widgets.push(widget);
    }
    fields
}

fn normalize_label(s: &str) -> String {
    let trimmed = s.trim().trim_end_matches([':', '*']).trim();
    let mut out = String::with_capacity(trimmed.len());
    let mut last_space = false;
    for ch in trimmed.chars() {
        if ch.is_whitespace() {
            if !out.is_empty() && !last_space {
                out.push(' ');
                last_space = true;
            }
        } else {
            for low in ch.to_lowercase() {
                out.push(low);
            }
            last_space = false;
        }
    }
    out
}

/// Whether the visible text immediately to the left or directly above one of `widgets` matches
/// `tooltip` verbatim (WCAG 2.5.3 Label in Name), proving `/TU` reflects the actual page label
/// rather than an unedited default placeholder.
fn matches_visible_adjacent_label(
    ctx: &ValidationContext,
    pages: &[PageContent],
    widgets_on_pages: &Widgets,
    widgets: &[&Dictionary],
    tooltip: &str,
) -> bool {
    if pages.is_empty() {
        return false;
    }
    let norm_tu = normalize_label(tooltip);
    if norm_tu.chars().filter(|c| c.is_alphabetic()).count() < 3
        || norm_tu.chars().any(|c| c.is_ascii_digit())
    {
        return false;
    }
    for &widget in widgets {
        let Some((page_num, _)) = widgets_on_pages.page(widget) else {
            continue;
        };
        let Some(page) = page_by_number(pages, page_num) else {
            continue;
        };
        if page.rotation % 360 != 0 {
            continue;
        }
        let Some(rect) = get_dict_entry(ctx.doc, widget, b"Rect")
            .and_then(|r| get_rect_resolved(ctx.doc, r))
            .map(|r| Bounds::new(r[0], r[1], r[2], r[3]).in_order())
        else {
            continue;
        };
        let mut left_pieces: Vec<(Bounds, String)> = Vec::new();
        let mut above_pieces: Vec<(Bounds, String)> = Vec::new();
        for leaf in &page.leaves {
            if leaf.kind != LeafKind::Text || !leaf.shown {
                continue;
            }
            for s in 0..leaf.string_count() {
                let Some(b) = leaf.bounds(s).map(Bounds::in_order) else {
                    continue;
                };
                if !b.is_finite() || b.height() <= 0.0 {
                    continue;
                }
                let piece: String = leaf_text(leaf, s).collect();
                if piece.trim().is_empty() {
                    continue;
                }
                let min_h = b.height().min(rect.height());
                let v_ov = b.top.min(rect.top) - b.bottom.max(rect.bottom);
                if min_h > 0.0
                    && v_ov >= 0.4 * min_h
                    && b.right <= rect.left + 2.0
                    && rect.left - b.right <= 160.0
                {
                    left_pieces.push((b, piece));
                } else if b.bottom >= rect.top - 2.0
                    && b.bottom - rect.top <= 24.0
                    && b.right >= rect.left - 12.0
                    && b.left <= rect.right + 12.0
                {
                    above_pieces.push((b, piece));
                }
            }
        }
        let join_line = |pieces: &mut Vec<(Bounds, String)>| -> String {
            for i in 1..pieces.len() {
                let mut j = i;
                while j > 0 && pieces[j].0.left.total_cmp(&pieces[j - 1].0.left).is_lt() {
                    pieces.swap(j, j - 1);
                    j -= 1;
                }
            }
            let mut joined = String::new();
            let mut prev_right: Option<f64> = None;
            for (b, txt) in pieces.iter() {
                if let Some(pr) = prev_right {
                    if b.left - pr > 0.15 * b.height()
                        && !joined.ends_with(char::is_whitespace)
                        && !txt.starts_with(char::is_whitespace)
                    {
                        joined.push(' ');
                    }
                }
                joined.push_str(txt);
                prev_right = Some(b.right);
            }
            normalize_label(&joined)
        };
        if (!left_pieces.is_empty() && join_line(&mut left_pieces) == norm_tu)
            || (!above_pieces.is_empty() && join_line(&mut above_pieces) == norm_tu)
        {
            return true;
        }
    }
    false
}

fn check_field_name(
    ctx: &ValidationContext,
    model: &StructureModel,
    pages: &[PageContent],
    widgets_on_pages: &Widgets,
    field: &Field,
    collector: &mut IssueCollector,
) {
    let widgets = &field.widgets;
    if widgets.is_empty() {
        collector.record_pass_of("field-name", UA_WCAG);
        return;
    }
    let owner_entry = widgets.iter().find_map(|w| {
        let key = w.get_opt(b"StructParent")?.as_i64().ok()?;
        match ctx.parent_tree_get(key)? {
            Object::Reference(id) => Some(*id),
            _ => None,
        }
    });
    let owner = owner_entry.and_then(|id| model.index_of(&format!("{}:{}", id.0, id.1)));
    let owner_dict = owner_entry
        .and_then(|id| ctx.doc.get_object(id).ok())
        .and_then(|o| get_dict(ctx.doc, o));
    let tooltip = get_dict_entry(ctx.doc, field.dict, b"TU").and_then(get_str);
    // A field that no element on a page contains is where its first widget is.
    let widget_place = || {
        widgets.iter().find_map(|widget| {
            let (number, _) = widgets_on_pages.page(widget)?;
            let rect = get_dict_entry(ctx.doc, widget, b"Rect")
                .and_then(|rect| get_rect_resolved(ctx.doc, rect))
                .map(|r| crate::models::Bounds::new(r[0], r[1], r[2], r[3]));
            Some(Occurrence::at(Some(number), rect))
        })
    };
    let place = || {
        let at = match owner {
            Some(index) => model.location(index),
            None => owner_dict
                .and_then(|d| detached_owner_location(ctx, d))
                .unwrap_or_else(Occurrence::document),
        };
        let at = match at.page_number {
            Some(_) => at,
            None => Occurrence {
                element_index: at.element_index,
                ..widget_place().unwrap_or(at)
            },
        };
        let name = full_name(ctx, field.dict, &field.above);
        let context = (!name.is_empty()).then(|| format!("Field {name}"));
        Occurrence { context, ..at }
    };
    let named = Description::of([tooltip.clone()]) == Description::Present;
    if let Some(tooltip) = tooltip.filter(|_| named) {
        crate::rules::extra::tu_language(ctx, model, owner, collector);
        let is_text_or_choice = matches!(field_type(ctx, field).as_deref(), Some("Tx" | "Ch"));
        let placeholder = (is_no_name(&tooltip)
            && !matches_visible_adjacent_label(ctx, pages, widgets_on_pages, widgets, &tooltip))
            || is_text_or_choice && is_bare_number_name(&tooltip);
        if placeholder {
            collector.add_issue(
                "field-name-quality/placeholder",
                "Name of the form field (/TU) looks like a placeholder",
                "warning",
                &["quality"],
                Occurrence {
                    context: Some(format!("The name is {}", quoted(&tooltip))),
                    ..place()
                },
            );
        } else {
            collector.record_pass(&["quality"]);
        }
    }
    let widget_described = |widget: &&Dictionary| {
        let shown = widgets_on_pages.is_shown(ctx, widget);
        let alt = widget
            .get_opt(b"StructParent")
            .and_then(|key| ctx.parent_tree_get(key.as_i64().ok()?))
            .and_then(|entry| get_dict(ctx.doc, entry))
            .and_then(|element| text_entry(ctx, element, b"Alt"));
        !shown || Description::of([alt]) == Description::Present
    };
    if named || widgets.iter().all(widget_described) {
        collector.record_pass_of("field-name", UA_WCAG);
        return;
    }
    // PDF/UA-1 does not count the caption of a button.
    let has_caption = |widget: &&Dictionary| {
        Description::of([button_caption(ctx, widget)]) == Description::Present
    };
    let is_named = |widget: &&Dictionary| widget_described(widget) || has_caption(widget);
    let standards: &[&str] = if widgets.iter().all(is_named) {
        collector.record_pass_of("field-name", WCAG);
        &["pdfua"]
    } else {
        UA_WCAG
    };
    const CAPTION: &str = "Form field has no accessible name (/TU or /Alt)";
    collector.add_issue("field-name/missing", CAPTION, "failed", standards, place());
}

/// Resolves the inheritable `/FT` field type for `field` (ISO 32000-1, Table 220).
fn field_type(ctx: &ValidationContext, field: &Field) -> Option<String> {
    field_levels(ctx.doc, field.dict)
        .find_map(|dict| get_dict_entry(ctx.doc, dict, b"FT").and_then(get_name_string))
}

/// Locates a form-field finding whose structure owner is detached from the tree, when all
/// of its kids are object references (`OBJR`).
fn detached_owner_location(ctx: &ValidationContext, owner: &Dictionary) -> Option<Occurrence> {
    let kids: Vec<&Dictionary> = match get_dict_entry(ctx.doc, owner, b"K")? {
        k if get_dict(ctx.doc, k).is_some() => vec![get_dict(ctx.doc, k)?],
        k => get_array(ctx.doc, k)?
            .iter()
            .map(|k| get_dict(ctx.doc, k))
            .collect::<Option<Vec<_>>>()?,
    };
    if kids.is_empty()
        || !kids.iter().all(|k| {
            get_dict_entry(ctx.doc, k, b"Type")
                .and_then(get_name_string)
                .as_deref()
                == Some("OBJR")
        })
    {
        return None;
    }
    let page_of = |kid: &Dictionary| -> Option<lopdf::ObjectId> {
        let annot = kid.get_opt(b"Obj").and_then(|o| o.as_reference().ok());
        kid.get_opt(b"Pg")
            .or_else(|| owner.get_opt(b"Pg"))
            .and_then(|p| p.as_reference().ok())
            .or_else(|| {
                annot
                    .and_then(|a| ctx.doc.get_dictionary(a).ok())
                    .and_then(|d| d.get_opt(b"P"))
                    .and_then(|p| p.as_reference().ok())
            })
    };
    let page = page_of(kids[0])?;
    let number = ctx
        .pages
        .iter()
        .find(|(_, id)| **id == page)
        .map(|(n, _)| *n)?;
    let mut bounds: Option<crate::models::Bounds> = None;
    for kid in kids.iter().filter(|k| page_of(k) == Some(page)) {
        let Some(r) = kid
            .get_opt(b"Obj")
            .and_then(|o| get_dict(ctx.doc, o))
            .and_then(|d| get_dict_entry(ctx.doc, d, b"Rect"))
            .and_then(|r| get_rect_resolved(ctx.doc, r))
        else {
            continue;
        };
        let b = crate::models::Bounds::new(r[0], r[1], r[2], r[3]);
        bounds = Some(match bounds {
            None => b,
            Some(a) => crate::models::Bounds::new(
                a.left.min(b.left),
                a.bottom.min(b.bottom),
                a.right.max(b.right),
                a.top.max(b.top),
            ),
        });
    }
    Some(Occurrence::at(Some(number), bounds))
}

/// Whether the way up from `node` ends at the root of a structure tree, over nothing but
/// structure elements.
fn belongs_to_a_tree<'a>(model: &StructureModel<'a>, mut node: Node<'a>) -> bool {
    for _ in 0..256 {
        match model.above(node) {
            Above::Nothing => return false,
            Above::Root => return true,
            Above::Element(parent) => node = parent,
        }
        let kind = node.dict.get_opt(b"Type").and_then(|t| t.as_name().ok());
        if !matches!(kind, None | Some(b"StructElem")) {
            return false;
        }
    }
    false
}

/// Returns a page's inherited `/CropBox`, falling back to `/MediaBox`.
pub(crate) fn page_crop_box(ctx: &ValidationContext, page_id: lopdf::ObjectId) -> Option<[f64; 4]> {
    let mut current = ctx
        .doc
        .get_object(page_id)
        .ok()
        .and_then(|o| get_dict(ctx.doc, o));
    let mut media = None;
    for _ in 0..64 {
        let Some(dict) = current else { break };
        if let Some(crop) = get_dict_entry(ctx.doc, dict, b"CropBox").and_then(get_rect) {
            return Some(crop);
        }
        if media.is_none() {
            media = get_dict_entry(ctx.doc, dict, b"MediaBox").and_then(get_rect);
        }
        current = dict.get_opt(b"Parent").and_then(|p| get_dict(ctx.doc, p));
    }
    media
}

fn text_entry(ctx: &ValidationContext, dict: &Dictionary, key: &[u8]) -> Option<String> {
    match dict.get(key).ok()? {
        Object::Reference(id) => ctx.doc.get_object(*id).ok().and_then(get_str),
        other => get_str(other),
    }
}
