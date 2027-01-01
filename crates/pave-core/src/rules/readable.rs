// Copyright 2026 Matias Miranda Noriega (NullPtrError)
// SPDX-License-Identifier: MPL-2.0

//! What there is to read in each structure element, and the checks of elements without it:
//! blank elements, links without a name, and images and shapes that no text stands for.

use crate::collector::IssueCollector;
use crate::content_model::{union, union_all, Leaf, LeafKind, Mark, PageContent};
use crate::context::ValidationContext;
use crate::fasthash::FastMap;
use crate::models::{quoted, Bounds, Occurrence};
use crate::packed::PageKeySlots;
use crate::pdf_utils::{get_dict, get_dict_entry, get_rect_resolved, get_str};
use crate::render::image::Transparent;
use crate::rules::annotations::{is_type, link_address, shown_on_page};
use crate::rules::text::page_index_by_number;
use crate::rules::text_runs::neighbours;
use crate::structure_model::{parse_id, ContentRef, Kid, StructureModel};
use crate::text::Glyph;
use lopdf::Dictionary;
use std::collections::BTreeMap;
use std::sync::Arc;

/// The parts of the content of an element, one bit for each.
type Parts = u8;
/// Visible characters, or an `/ActualText` with some.
const TEXT: Parts = 1;
/// A text alternative (`/Alt`).
const ALT: Parts = 1 << 1;
const IMAGES: Parts = 1 << 2;
/// Paths and shadings.
const SHAPES: Parts = 1 << 3;
/// Form XObjects. What they show is there too.
const FORMS: Parts = 1 << 4;
/// Annotations and other objects, and content on a page that is not in the page tree.
const OBJECTS: Parts = 1 << 5;
/// A link annotation, which is also one of the `OBJECTS`.
const LINKS: Parts = 1 << 6;
/// Content of a page that could not be read completely.
const UNREAD: Parts = 1 << 7;

const NOT_BLANK: Parts = TEXT | IMAGES | SHAPES | FORMS | OBJECTS | UNREAD;

/// How many points the outlines of shapes need to be taken for drawn text. A line or a box has up
/// to 5, and so has a letter like `l`.
const DRAWN_TEXT_POINTS: u32 = 100;

/// Shapes that take up more than this share of the width and the height of a page are a frame
/// around it.
const PAGE_FRAME: f64 = 0.75;
/// Shapes that are so many times as high as they are wide are a brace or an ornament.
const BRACE: f64 = 4.0;

/// How wide and high an image must be to show something, in points.
const SMALLEST_IMAGE: f64 = 6.0;

/// An image in the content of an element.
struct TaggedImage {
    element: usize,
    page: usize,
    leaf: usize,
}

/// What there is to read in each structure element.
pub struct Readable {
    /// The parts of each element with all that is in it.
    parts: Vec<Parts>,
    /// The points of the filled shapes in each element with all that is in it.
    points: Vec<u32>,
    /// The first image that is directly in an element, for each element that has one.
    images: Vec<TaggedImage>,
    /// What stands for each element: something that it has itself or an element around it.
    stands_for: Vec<Parts>,
}

/// In `stands_for`: an `/ActualText` or `/Alt` that is not blank.
const NAME: Parts = 1;
/// In `stands_for`: a `Figure` or `Formula`, which has checks of its own.
const PICTURE: Parts = 1 << 1;

fn is_blank(text: &str) -> bool {
    text.chars().all(char::is_whitespace)
}

/// What the marks of a sequence make of what is in it.
#[derive(Clone, Copy)]
enum Replacement {
    /// An `/ActualText` stands for all of it: a blank one or not.
    Text { blank: bool },
    /// It is what it is, with a text alternative or without.
    Nothing { alt: bool },
}

impl Replacement {
    /// The outermost `/ActualText` counts.
    fn of(marks: &[Arc<Mark>]) -> Self {
        match marks.iter().find_map(|m| m.actual_text.as_deref()) {
            Some(text) => Replacement::Text {
                blank: is_blank(text),
            },
            None => Replacement::Nothing {
                alt: (marks.iter()).any(|m| m.alt.as_deref().is_some_and(|alt| !is_blank(alt))),
            },
        }
    }

    fn apply(self, parts: Parts) -> Parts {
        match self {
            Replacement::Text { blank: true } => 0,
            Replacement::Text { blank: false } => TEXT,
            Replacement::Nothing { alt: true } => parts | ALT,
            Replacement::Nothing { alt: false } => parts,
        }
    }
}

type Sequence = (Option<lopdf::ObjectId>, i64);

/// What the replacement texts in and around each sequence of `page` add to it. They count for
/// sequences without any content too.
fn replaced_sequences(page: &PageContent) -> FastMap<Sequence, Parts> {
    let mut found: FastMap<Sequence, Parts> = Default::default();
    for marks in page.marked.iter().filter_map(|r| page.marks_of(r)) {
        for (at, mark) in marks.iter().enumerate() {
            if let Some(mcid) = mark.mcid {
                let parts = Replacement::of(&marks[at..]).apply(0);
                if parts != 0 {
                    *found.entry((mark.stream_id, mcid)).or_default() |= parts;
                }
            }
        }
    }
    found
}

/// Whether the page shows what a drawing operation paints.
#[inline]
pub(crate) fn is_shown(leaf: &Leaf) -> bool {
    leaf.shown
}

/// A direct, solid fill whose visibility does not depend on compositing.
/// Callers still check rectangular clipping against their own geometry.
pub(super) fn plain_fill(leaf: &Leaf) -> bool {
    is_shown(leaf)
        && !leaf.in_form
        && leaf.text_clip == 0
        && leaf.clip_shapes().is_empty()
        && !leaf.raw.is_true("ownSoftMask")
        && !leaf.raw.is_true("lostFill")
        && leaf.raw.get_f64("fillAlpha").unwrap_or(1.0) >= 1.0
        && leaf.raw.is_null("fillPattern")
        && leaf
            .raw
            .get_str("blendModeName")
            .is_none_or(|m| matches!(m, "Normal" | "Compatible"))
}

fn parts_of(leaf: &Leaf) -> Parts {
    match leaf.kind {
        LeafKind::Text if leaf.strings.items().all(Glyph::is_blank) => 0,
        LeafKind::Text => TEXT,
        LeafKind::Image => IMAGES,
        LeafKind::Path | LeafKind::Shading => SHAPES,
        LeafKind::Form => FORMS,
    }
}

fn is_picture(role: &str) -> bool {
    matches!(role, "Figure" | "Formula")
}

impl Readable {
    /// Whether the element holds nothing at all or only white space, as far as could be read.
    pub fn is_empty(&self, index: usize) -> bool {
        self.parts[index] & !UNREAD == 0
    }

    pub fn new(model: &StructureModel, pages: &[PageContent]) -> Self {
        let count = model.elements.len();
        let mut readable = Readable {
            parts: vec![0; count],
            points: vec![0; count],
            images: Vec::new(),
            stands_for: vec![0; count],
        };
        let mut replaced: Vec<Option<FastMap<Sequence, Parts>>> = Vec::new();
        replaced.resize_with(pages.len(), || None);
        // An element comes after the one that it is in.
        for index in (0..count).rev() {
            let element = &model.elements[index];
            let images_start = readable.images.len();
            let (mut parts, mut points) = (0, 0u32);
            for kid in &element.kids {
                match *kid {
                    // What is drawn in a picture is part of this picture, and no text or line.
                    Kid::Element(kid) if is_picture(&model.elements[kid].mapped) => {
                        parts |= match readable.parts[kid] {
                            drawn if drawn & SHAPES != 0 => drawn & !SHAPES | IMAGES,
                            other => other,
                        };
                    }
                    Kid::Element(kid) => {
                        parts |= readable.parts[kid];
                        points = points.saturating_add(readable.points[kid]);
                    }
                    Kid::Content(at) => {
                        let Some(content) = element.content.get(at) else {
                            continue;
                        };
                        let ContentRef::Mcid {
                            page: Some(page),
                            stream,
                            mcid,
                            ..
                        } = *content
                        else {
                            parts |= OBJECTS;
                            continue;
                        };
                        let Some(at) = page_index_by_number(pages, page) else {
                            continue;
                        };
                        let replaced =
                            replaced[at].get_or_insert_with(|| replaced_sequences(&pages[at]));
                        let sequence = (stream, mcid);
                        if !replaced.is_empty() {
                            parts |= replaced.get(&sequence).copied().unwrap_or(0);
                        }
                        if pages[at].unread_all
                            || (!pages[at].unread_sequences.is_empty()
                                && pages[at].unread_sequences.contains(&sequence))
                        {
                            parts |= UNREAD;
                        }
                        let (found, more) = readable.sequence(index, at, &pages[at], sequence);
                        parts |= found;
                        points = points.saturating_add(more);
                    }
                }
            }
            // Reverse this element's per-page image list so the final reverse restores
            // both element order and ascending page order within each element.
            readable.images[images_start..].reverse();
            let is_link = |a: &Dictionary| is_type(model.doc, a, b"Link");
            if parts & OBJECTS != 0 && model.annotations(index).any(is_link) {
                parts |= LINKS;
            }
            if model.has_text_entry(index, b"ActualText") {
                parts &= LINKS;
                if model.has_visible_text(index, b"ActualText") {
                    parts |= TEXT;
                    readable.stands_for[index] |= NAME;
                }
            }
            if model.has_visible_text(index, b"Alt") {
                parts |= ALT;
                readable.stands_for[index] |= NAME;
            }
            if is_picture(&element.mapped) {
                readable.stands_for[index] |= PICTURE;
            }
            readable.parts[index] = parts;
            readable.points[index] = points;
        }
        readable.images.reverse();
        for index in 0..count {
            if let Some(parent) = model.elements[index].parent {
                readable.stands_for[index] |= readable.stands_for[parent];
            }
        }
        readable
    }

    /// The parts of a marked-content sequence of element `element` and the points of its shapes.
    fn sequence(
        &mut self,
        element: usize,
        at: usize,
        page: &PageContent,
        sequence: Sequence,
    ) -> (Parts, u32) {
        let (mut parts, mut points) = (0, 0u32);
        let mut last: Option<(*const Arc<Mark>, Replacement, bool)> = None;
        let mut shadow = None;
        let mut has_image = self
            .images
            .iter()
            .rev()
            .take_while(|i| i.element == element)
            .any(|i| i.page == at);
        for &index in page
            .sequence_leaves(sequence.0, sequence.1)
            .into_iter()
            .flatten()
        {
            let leaf = &page.leaves[index];
            let (replacement, is_inmost) = match last {
                Some((marks, replacement, inmost)) if marks == leaf.marks.as_ptr() => {
                    (replacement, inmost)
                }
                _ => {
                    let is_it =
                        |m: &Arc<Mark>| m.mcid == Some(sequence.1) && m.stream_id == sequence.0;
                    let start = leaf.marks.iter().rposition(is_it).unwrap_or(0);
                    let marks = &leaf.marks[start..];
                    let inmost = marks.iter().skip(1).all(|m| m.mcid.is_none());
                    let replacement = Replacement::of(marks);
                    last = Some((leaf.marks.as_ptr(), replacement, inmost));
                    (replacement, inmost)
                }
            };
            parts |= replacement.apply(parts_of(leaf));
            if !is_inmost || !matches!(replacement, Replacement::Nothing { alt: false }) {
                continue;
            }
            points = points.saturating_add(leaf.points);
            let is_candidate = leaf.kind == LeafKind::Image && !has_image;
            if !is_candidate || !shows_something(page, leaf) {
                continue;
            }
            // Some programs paint a shadow for each word, and even for a blank after it.
            let height = leaf.union().map(|area| (area.bottom, area.top));
            if is_behind_text(page, index) {
                shadow = height;
            } else if shadow.is_none() || shadow != height {
                has_image = true;
                self.images.push(TaggedImage {
                    element,
                    page: at,
                    leaf: index,
                });
            }
        }
        (parts, points)
    }

    fn has(&self, index: usize, parts: Parts) -> bool {
        self.parts[index] & parts != 0
    }

    /// Whether the element holds nothing that somebody could see or hear.
    pub(super) fn is_blank(&self, index: usize) -> bool {
        !self.has(index, NOT_BLANK)
    }
}

/// Whether an image is on the page and large enough to show something.
fn shows_something(page: &PageContent, leaf: &Leaf) -> bool {
    let visible = leaf.union().zip(page.crop_box.or(page.media_box));
    is_shown(leaf)
        && visible.is_none_or(|(image, page)| {
            let width = image.right.min(page.right) - image.left.max(page.left);
            let height = image.top.min(page.top) - image.bottom.max(page.bottom);
            width >= SMALLEST_IMAGE && height >= SMALLEST_IMAGE
        })
}

/// Whether text is painted on a good part of an image right after it. Such an image is the shadow
/// or the background of the text.
fn is_behind_text(page: &PageContent, image: usize) -> bool {
    const NEXT: usize = 64;
    const SHARE: f64 = 0.3;
    let Some(area) = page.leaves[image].union() else {
        return false;
    };
    let next = page.leaves[image + 1..].iter().take(NEXT);
    let text = next.filter(|leaf| parts_of(leaf) == TEXT && is_shown(leaf));
    let on_image = text.filter_map(Leaf::union).map(|text| {
        let width = text.right.min(area.right) - text.left.max(area.left);
        let height = text.top.min(area.top) - text.bottom.max(area.bottom);
        width.max(0.0) * height.max(0.0)
    });
    on_image.sum::<f64>() >= SHARE * (area.right - area.left) * (area.top - area.bottom)
}

/// The checks of what there is to read in the elements.
pub fn check_readable(
    ctx: &ValidationContext,
    model: &StructureModel,
    pages: &[PageContent],
    readable: &Readable,
    collector: &mut IssueCollector,
) {
    check_blank_elements(model, pages, readable, collector);
    check_link_names(ctx, model, readable, collector);
    check_tagged_images(ctx, model, pages, readable, collector);
    let is_told = check_drawn_text(model, pages, readable, collector);
    check_tagged_drawings(model, pages, readable, &is_told, collector);
    check_drawn_checkboxes(ctx, model, pages, readable, collector);
    check_stacked_glyph_icons(model, pages, readable, collector);
}

/// Structure types whose elements should hold text.
const TEXT_TYPES: &[&str] = &[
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

fn is_plain_white_fill(leaf: &Leaf) -> bool {
    leaf.kind == LeafKind::Path
        && plain_fill(leaf)
        && !leaf.raw.is_true("stroked")
        && leaf
            .operator
            .as_deref()
            .is_some_and(|op| matches!(op, "f" | "F" | "f*"))
        && leaf
            .raw
            .get_rgb("fillColor")
            .is_some_and(|[r, g, b]| r >= 0.99 && g >= 0.99 && b >= 0.99)
}

/// Whether `index` is a standalone paragraph (outside table cells) whose only painted content
/// consists of unstroked pure-white fill rectangle(s) over bare white page paper (for example,
/// a blank spacer paragraph exported with a white paragraph background fill).
fn is_invisible_white_fill_paragraph(
    model: &StructureModel,
    pages: &[PageContent],
    readable: &Readable,
    index: usize,
) -> bool {
    if model.elements[index].mapped != "P"
        || readable.parts[index] != SHAPES
        || readable.stands_for[index] != 0
    {
        return false;
    }
    if model.ancestors(index).any(|a| {
        matches!(
            model.elements[a].mapped.as_str(),
            "Table" | "THead" | "TBody" | "TFoot" | "TR" | "TD" | "TH"
        )
    }) {
        return false;
    }
    let mut white_count = 0usize;
    for at in std::iter::once(index).chain(model.descendants(index)) {
        for content in &model.elements[at].content {
            let ContentRef::Mcid {
                page: Some(page_num),
                stream,
                mcid,
                ..
            } = *content
            else {
                return false;
            };
            let Some(page_idx) = page_index_by_number(pages, page_num) else {
                return false;
            };
            let page = &pages[page_idx];
            let Some(leaf_indices) = page.sequence_leaves(stream, mcid) else {
                continue;
            };
            for &leaf_idx in leaf_indices {
                let leaf = &page.leaves[leaf_idx];
                if parts_of(leaf) == 0 {
                    continue;
                }
                if !is_plain_white_fill(leaf) || leaf.points > 8 {
                    return false;
                }
                let Some(area) = leaf.union().map(Bounds::in_order) else {
                    return false;
                };
                if area.width() <= 0.0 || area.height() <= 0.0 || area.height() > 48.0 {
                    return false;
                }
                // If any other painted non-white visible leaf overlaps this area (either before or
                // after), the white fill may be a background canvas for a figure, table, or rule.
                let overlaps_visible = page.leaves.iter().enumerate().any(|(other_idx, other)| {
                    other_idx != leaf_idx
                        && is_shown(other)
                        && parts_of(other) != 0
                        && !is_plain_white_fill(other)
                        && other.union().map(Bounds::in_order).is_some_and(|b| {
                            b.right > area.left
                                && b.left < area.right
                                && b.top > area.bottom
                                && b.bottom < area.top
                        })
                });
                if overlaps_visible {
                    return false;
                }
                white_count += 1;
            }
        }
    }
    white_count > 0
}

/// `blank-element` (Quality): warns on text-bearing structure elements
/// whose content consists solely of whitespace. An empty table cell is no fault, whatever it
/// holds, and the elements in a blank element are not reported as well.
fn check_blank_elements(
    model: &StructureModel,
    pages: &[PageContent],
    readable: &Readable,
    collector: &mut IssueCollector,
) {
    // Whether each element is in a blank one or in a blank table cell. The closest element that
    // is checked or a cell decides.
    let mut in_blank = vec![false; model.elements.len()];
    for (index, element) in model.elements.iter().enumerate() {
        let mapped = element.mapped.as_str();
        let is_checked = TEXT_TYPES.contains(&mapped);
        let is_blank = readable.is_blank(index)
            || is_invisible_white_fill_paragraph(model, pages, readable, index);
        let is_around = if is_checked || matches!(mapped, "TD" | "TH") {
            is_blank
        } else {
            in_blank[index]
        };
        for kid in model.kid_elements(index) {
            in_blank[kid] = is_around;
        }
        if !is_checked {
            continue;
        }
        if !is_blank || in_blank[index] {
            collector.record_pass(&["quality"]);
            continue;
        }
        let mut occurrence = model.location(index);
        if occurrence.page_number.is_none() {
            let mut above = model.ancestors(index);
            occurrence.page_number = above.find_map(|element| model.first_page(element));
        }
        collector.add_issue(
            "blank-element/whitespace",
            "Structure element holds nothing but whitespace",
            "warning",
            &["quality"],
            model.named(index, occurrence),
        );
    }
}

/// A link annotation that a page shows.
struct ShownLink<'a> {
    page: u32,
    annotation: &'a Dictionary,
}

/// The link annotations that pages show for the `Link` element `index`, but not those of another
/// `Link` in it.
fn shown_links<'a>(
    ctx: &ValidationContext,
    model: &StructureModel<'a>,
    index: usize,
) -> Vec<ShownLink<'a>> {
    let mut links = Vec::new();
    let mut open = vec![index];
    while let Some(at) = open.pop() {
        for content in &model.elements[at].content {
            let ContentRef::Objr {
                page: Some(page),
                object,
                ..
            } = *content
            else {
                continue;
            };
            let annotation = (model.doc.get_object(object).ok())
                .and_then(|object| get_dict(model.doc, object))
                .filter(|annotation| is_type(model.doc, annotation, b"Link"));
            let page_id = ctx.pages.get(&page);
            if let Some((annotation, &page_id)) = annotation.zip(page_id) {
                if shown_on_page(ctx, annotation, page_id) {
                    links.push(ShownLink { page, annotation });
                }
            }
        }
        let kids = model.elements[at].children.iter().rev().copied();
        open.extend(kids.filter(|&kid| model.elements[kid].mapped != "Link"));
    }
    links
}

fn has_description(link: &ShownLink, model: &StructureModel) -> bool {
    get_dict_entry(model.doc, link.annotation, b"Contents")
        .and_then(get_str)
        .is_some_and(|text| !is_blank(&text))
}

/// `link-name`: a link must have a name, from the text or the text alternatives in its element or
/// from the description of its annotation. PDF/UA asks for the description in any case
/// (`link-description`), so this is only about WCAG.
fn check_link_names(
    ctx: &ValidationContext,
    model: &StructureModel,
    readable: &Readable,
    collector: &mut IssueCollector,
) {
    const WCAG: &[&str] = &["wcag"];
    for (index, element) in model.elements.iter().enumerate() {
        if element.mapped != "Link" || !readable.has(index, LINKS) {
            continue;
        }
        if readable.has(index, TEXT | ALT) || readable.stands_for[index] & NAME != 0 {
            collector.record_pass_of("link-name", WCAG);
            continue;
        }
        let links = shown_links(ctx, model, index);
        let Some(first) = links.first().filter(|_| !readable.has(index, UNREAD)) else {
            continue;
        };
        if links.iter().any(|link| has_description(link, model)) {
            collector.record_pass_of("link-name", WCAG);
            continue;
        }
        let place = get_dict_entry(model.doc, first.annotation, b"Rect")
            .and_then(|rect| get_rect_resolved(model.doc, rect))
            .map(|r| Bounds::new(r[0], r[1], r[2], r[3]));
        collector.add_issue(
            "link-name/missing",
            "Link has no text, no text alternative, and no description",
            "failed",
            WCAG,
            Occurrence {
                context: link_address(ctx, first.annotation).map(|to| format!("Link to {to}")),
                ..Occurrence::at(Some(first.page), place)
            },
        );
    }
}

/// `tagged-image` (Quality): an image that is part of the text should be in a `Figure` or have a
/// text alternative some other way. Whether it matters is for a person to say.
fn check_tagged_images(
    ctx: &ValidationContext,
    model: &StructureModel,
    pages: &[PageContent],
    readable: &Readable,
    collector: &mut IssueCollector,
) {
    let mut transparent = Transparent::default();
    for image in &readable.images {
        let index = image.element;
        if readable.stands_for[index] & PICTURE != 0 {
            continue;
        }
        if readable.stands_for[index] & NAME != 0 {
            collector.record_pass(&["quality"]);
            continue;
        }
        let mut around = std::iter::once(index).chain(model.ancestors(index));
        let link = around.find(|&at| model.elements[at].mapped == "Link");
        if let Some(link) = link.filter(|&link| readable.has(link, LINKS)) {
            let links = shown_links(ctx, model, link);
            if links.iter().any(|link| has_description(link, model)) {
                collector.record_pass(&["quality"]);
                continue;
            }
            // `link-name` reports it.
            if !links.is_empty() && !readable.has(link, TEXT | ALT) {
                continue;
            }
        }
        let page = &pages[image.page];
        let leaf = &page.leaves[image.leaf];
        let object = leaf.raw.get_str("objectId").and_then(parse_id);
        // Some programs paint such a picture for each box of a text.
        if object.is_some_and(|id| transparent.is(model.doc, id)) {
            continue;
        }
        collector.add_image_issue(
            "tagged-image/no-alternative",
            "Image in the text is not in a Figure and has no alternative text",
            "warning",
            &["quality"],
            Occurrence::at(Some(page.page_number), leaf.bounds(0))
                .in_element(index)
                .about(model.in_element(index)),
            object,
        );
    }
}

/// Where the outlines in element `index` are on the first page that has some, if they
/// may be text.
fn drawn_shapes(model: &StructureModel, pages: &[PageContent], index: usize) -> Option<Occurrence> {
    let mut found: Option<(usize, Bounds)> = None;
    for at in std::iter::once(index).chain(model.descendants(index)) {
        for content in &model.elements[at].content {
            let ContentRef::Mcid {
                page: Some(page),
                stream,
                mcid,
                ..
            } = *content
            else {
                continue;
            };
            let Some(page) = page_index_by_number(pages, page) else {
                continue;
            };
            if found.is_some_and(|(first, _)| first < page) {
                continue;
            }
            let leaves = pages[page]
                .sequence_leaves(stream, mcid)
                .into_iter()
                .flatten();
            let shapes = leaves.map(|&leaf| &pages[page].leaves[leaf]);
            let shapes = shapes
                .filter(|leaf| leaf.points > 0)
                .filter_map(Leaf::union);
            let before = found.filter(|&(first, _)| first == page);
            let shapes = shapes.chain(before.map(|(_, bounds)| bounds));
            if let Some(bounds) = union_all(shapes) {
                found = Some((page, bounds));
            }
        }
    }
    let (page, bounds) = found?;
    let page = &pages[page];
    let is_frame = page.crop_box.or(page.media_box).is_some_and(|area| {
        let share = |from: f64, to: f64, all: f64| (to - from).abs() > PAGE_FRAME * all;
        share(bounds.left, bounds.right, area.right - area.left)
            && share(bounds.bottom, bounds.top, area.top - area.bottom)
    });
    let is_brace = bounds.top - bounds.bottom > BRACE * (bounds.right - bounds.left);
    (!is_frame && !is_brace).then(|| Occurrence::at(Some(page.page_number), Some(bounds)))
}

/// A short word converted to outlines sometimes becomes a Figure in the sentence.
/// A name and a place on the line also fit an icon. Ask for review only for a row
/// of separate paths, one per character, beside text of the same paragraph.
fn inline_word(
    model: &StructureModel,
    pages: &[PageContent],
    readable: &Readable,
    index: usize,
) -> Option<Occurrence> {
    let figure = &model.elements[index];
    let parent = figure.parent?;
    if model.elements[parent].mapped != "P"
        || readable.stands_for[parent] != 0
        || readable.parts[index] != (SHAPES | ALT)
        || readable.points[index] < DRAWN_TEXT_POINTS
        || !matches!(figure.kids.as_slice(), [Kid::Content(_)])
    {
        return None;
    }
    let [ContentRef::Mcid {
        page: Some(number),
        stream,
        mcid,
        ..
    }] = figure.content.as_slice()
    else {
        return None;
    };
    let page = &pages[page_index_by_number(pages, *number)?];
    let paths = page.sequence_leaves(*stream, *mcid)?;
    if !(4..=32).contains(&paths.len()) {
        return None;
    }
    let alt = model.text_entry(index, b"Alt")?;
    let word = alt.trim();
    let letters = word.trim_end_matches(['.', ',', '!', '?', '。', '،', '؟']);
    if word.chars().take(paths.len() + 1).count() != paths.len()
        || !letters.chars().all(char::is_alphabetic)
        || letters.chars().count() < 4
    {
        return None;
    }
    let place = model.location(index);
    let bounds = place.bounds?;
    let height = bounds.height();
    let area = page.crop_box.or(page.media_box)?.in_order();
    if height <= 0.0
        || bounds.width() < 2.0 * height
        || bounds.left < area.left
        || bounds.right > area.right
        || bounds.bottom < area.bottom
        || bounds.top > area.top
    {
        return None;
    }
    let outline = |i: usize| {
        let leaf = &page.leaves[i];
        if leaf.kind != LeafKind::Path || leaf.artifact || !is_shown(leaf) {
            return None;
        }
        leaf.union()
    };
    let first = *paths.first()?;
    let last = *paths.last()?;
    let mut previous = outline(first)?;
    let to_right = previous.left < outline(last)?.left;
    for &i in &paths[1..] {
        let next = outline(i)?;
        let gap = if to_right {
            next.left - previous.right
        } else {
            previous.left - next.right
        };
        if !(-0.1 * height..=0.5 * height).contains(&gap) {
            return None;
        }
        previous = next;
    }
    let beside = |leaf: &Leaf| {
        let owner = leaf
            .marks
            .iter()
            .rev()
            .find(|m| m.mcid.is_some())?
            .owner
            .as_deref()?;
        if model.index_of(owner)? != parent
            || leaf.artifact
            || !is_shown(leaf)
            || parts_of(leaf) != TEXT
        {
            return None;
        }
        let text = leaf.union()?;
        let gap = (bounds.left - text.right).max(text.left - bounds.right);
        neighbours(&bounds, &text)?;
        ((0.45..=1.25).contains(&(height / text.height()))
            && (-0.1..=0.5).contains(&(gap / text.height())))
        .then_some(())
    };
    // A separate space can be painted between the text and the first outline.
    // Look only as far as the next nonblank object on each side.
    let painted = |leaf: &&Leaf| parts_of(leaf) != 0;
    let before = page.leaves[..first].iter().rev().take(4).find(painted);
    let after = page.leaves[last + 1..].iter().take(4).find(painted);
    before.into_iter().chain(after).find_map(beside)?;
    Some(place)
}

/// `drawn-text` (Quality): a heading or paragraph that consists of shapes may be text that was
/// turned into outlines, which nothing can read. Returns which elements have such shapes in them.
fn check_drawn_text(
    model: &StructureModel,
    pages: &[PageContent],
    readable: &Readable,
    collector: &mut IssueCollector,
) -> Vec<bool> {
    let mut found = Vec::new();
    let mut is_told = vec![false; model.elements.len()];
    for (index, element) in model.elements.iter().enumerate().rev() {
        let is_text = matches!(
            element.mapped.as_str(),
            "P" | "H" | "H1" | "H2" | "H3" | "H4" | "H5" | "H6"
        );
        let looks_drawn = is_text
            && !is_told[index]
            && readable.points[index] >= DRAWN_TEXT_POINTS
            && !readable.has(index, TEXT | ALT | IMAGES | OBJECTS | UNREAD)
            && readable.stands_for[index] == 0;
        let place = looks_drawn.then(|| drawn_shapes(model, pages, index));
        is_told[index] |= looks_drawn;
        if let Some(parent) = element.parent {
            is_told[parent] |= is_told[index];
        }
        found.extend(place.flatten().map(|place| (index, place)));
    }
    for (index, place) in found.into_iter().rev() {
        collector.add_issue(
            "drawn-text/no-alternative",
            "Heading or paragraph consists of shapes and has no text",
            "warning",
            &["quality"],
            place.about(model.in_element(index)),
        );
    }
    is_told
}

/// Elements of a page with nothing but lines and areas.
struct TaggedLines {
    first: usize,
    count: usize,
    bounds: Option<Bounds>,
}

/// `tagged-drawing` (Quality): lines and areas that are tagged, but not as a `Figure`, are a
/// decoration, which belongs in an artifact, or a picture without a text. All of a page are one
/// place, because some programs tag the lines of each table cell. `is_told` has the elements that
/// `drawn-text` is about.
fn check_tagged_drawings(
    model: &StructureModel,
    pages: &[PageContent],
    readable: &Readable,
    is_told: &[bool],
    collector: &mut IssueCollector,
) {
    let is_drawing = |index: usize| {
        readable.has(index, SHAPES)
            && !readable.has(index, TEXT | ALT | IMAGES | OBJECTS | UNREAD)
            && readable.stands_for[index] == 0
    };
    let mut lines: BTreeMap<u32, TaggedLines> = BTreeMap::new();
    for (index, element) in model.elements.iter().enumerate() {
        if element.mapped == "Figure" {
            if let Some(place) = inline_word(model, pages, readable, index) {
                collector.add_issue(
                    "drawn-text/inline-figure",
                    "A figure in a sentence may be a word drawn as outlines",
                    "warning",
                    &["quality"],
                    place,
                );
            }
            continue;
        }
        // The outermost element stands for those in it. A label can be a drawn dot, and
        // `form-element` checks what is in a `Form`.
        let is_other = matches!(element.mapped.as_str(), "Lbl" | "Form") || is_told[index];
        if is_other || !is_drawing(index) || element.parent.is_some_and(is_drawing) {
            continue;
        }
        let place = model.location(index);
        let Some(page) = place.page_number else {
            continue;
        };
        let lines = lines.entry(page).or_insert(TaggedLines {
            first: index,
            count: 0,
            bounds: None,
        });
        lines.count += 1;
        lines.bounds = union_all(lines.bounds.into_iter().chain(place.bounds));
    }
    for (page, lines) in lines {
        let about = match lines.count {
            1 => model.in_element(lines.first),
            count => format!("In {count} elements"),
        };
        collector.add_issue(
            "tagged-drawing/no-figure",
            "Lines or areas are tagged as content, but not as a Figure",
            "warning",
            &["quality"],
            Occurrence::at(Some(page), lines.bounds)
                .in_element(lines.first)
                .about(about),
        );
    }
}

const CB_STROKE_ALPHA: usize = 0;
const CB_STROKE_COLOR: usize = 1;
const CB_FILL_ALPHA: usize = 2;
const CB_FILL_COLOR: usize = 3;
const CB_CLIP_BOUNDS: usize = 4;
const CB_SUBPATHS: usize = 5;
const CB_STROKE_SUBPATHS: usize = 6;
const CB_PATH_KEYS: &[&str] = &[
    "strokeAlpha",
    "strokeColor",
    "fillAlpha",
    "fillColor",
    "clipBounds",
    "subpaths",
    "strokeSubpaths",
];

fn cb_color_is_white(rgb: [f64; 3]) -> bool {
    rgb[0] >= 0.96 && rgb[1] >= 0.96 && rgb[2] >= 0.96
}

fn cb_clip_bounds(raw: Bounds, clip: Option<Bounds>, page_box: Option<Bounds>) -> Option<Bounds> {
    let mut b = raw.in_order();
    if let Some(c) = clip {
        b.left = b.left.max(c.left);
        b.right = b.right.min(c.right);
        b.bottom = b.bottom.max(c.bottom);
        b.top = b.top.min(c.top);
    }
    if let Some(pb) = page_box {
        b.left = b.left.max(pb.left);
        b.right = b.right.min(pb.right);
        b.bottom = b.bottom.max(pb.bottom);
        b.top = b.top.min(pb.top);
    }
    (b.is_finite() && b.right > b.left && b.top > b.bottom).then_some(b)
}

/// Whether `outer` and `inner` are concentric axis-aligned 4-corner squares forming a hollow
/// checkbox frame drawn by even-odd/nonzero cutout fill (`f` / `f*`).
fn is_hollow_square_pair(
    outer_pts: &[[f64; 2]],
    outer_b: Bounds,
    inner_pts: &[[f64; 2]],
    inner_b: Bounds,
) -> bool {
    if !is_square_frame_points(outer_pts, outer_b) {
        return false;
    }
    let n = inner_pts.len();
    if !(4..=5).contains(&n) {
        return false;
    }
    let (ow, oh) = (outer_b.width(), outer_b.height());
    let (iw, ih) = (inner_b.width(), inner_b.height());
    if iw < 0.45 * ow || ih < 0.45 * oh {
        return false;
    }
    let dl = inner_b.left - outer_b.left;
    let dr = outer_b.right - inner_b.right;
    let db = inner_b.bottom - outer_b.bottom;
    let dt = outer_b.top - inner_b.top;
    let max_wall = (0.25 * ow.min(oh)).min(2.8);
    if dl < 0.25
        || dr < 0.25
        || db < 0.25
        || dt < 0.25
        || dl > max_wall
        || dr > max_wall
        || db > max_wall
        || dt > max_wall
    {
        return false;
    }
    let tol = (0.15 * iw.min(ih)).max(0.75);
    let mut corners = 0u8;
    for &[x, y] in inner_pts {
        let near_l = (x - inner_b.left).abs() <= tol;
        let near_r = (x - inner_b.right).abs() <= tol;
        let near_b = (y - inner_b.bottom).abs() <= tol;
        let near_t = (y - inner_b.top).abs() <= tol;
        let bit = match (near_l, near_r, near_b, near_t) {
            (true, false, true, false) => 1u8,
            (true, false, false, true) => 2u8,
            (false, true, true, false) => 4u8,
            (false, true, false, true) => 8u8,
            _ => return false,
        };
        corners |= bit;
    }
    corners == 0b1111
}

/// Whether `pts` forms an axis-aligned 4-corner rectangle/square outline (not a diagonal line,
/// triangle, or open hook).
fn is_square_frame_points(pts: &[[f64; 2]], bounds: Bounds) -> bool {
    let n = pts.len();
    if !(4..=5).contains(&n) {
        return false;
    }
    let w = bounds.width();
    let h = bounds.height();
    if !(5.0..=22.0).contains(&w) || !(5.0..=22.0).contains(&h) || w < 0.75 * h || w > 1.35 * h {
        return false;
    }
    let tol = (0.15 * w.min(h)).max(0.75);
    let mut corners = 0u8;
    for &[x, y] in pts {
        let near_l = (x - bounds.left).abs() <= tol;
        let near_r = (x - bounds.right).abs() <= tol;
        let near_b = (y - bounds.bottom).abs() <= tol;
        let near_t = (y - bounds.top).abs() <= tol;
        let bit = match (near_l, near_r, near_b, near_t) {
            (true, false, true, false) => 1u8,
            (true, false, false, true) => 2u8,
            (false, true, true, false) => 4u8,
            (false, true, false, true) => 8u8,
            _ => return false,
        };
        corners |= bit;
    }
    if corners != 0b1111 {
        return false;
    }
    for pair in pts.windows(2) {
        let dx = (pair[1][0] - pair[0][0]).abs();
        let dy = (pair[1][1] - pair[0][1]).abs();
        if dx > tol && dy > tol {
            return false;
        }
    }
    true
}

fn is_checkbox_block_role(role: &str) -> bool {
    matches!(
        role,
        "P" | "H"
            | "H1"
            | "H2"
            | "H3"
            | "H4"
            | "H5"
            | "H6"
            | "TD"
            | "TH"
            | "LBody"
            | "LI"
            | "Caption"
            | "Note"
            | "Quote"
            | "BlockQuote"
    )
}

/// Enclosing block element for an inline tagged drawing leaf, skipping `Figure`/`Formula`/`Form`/`Lbl`
/// and any element or ancestor with `/Alt` or `/ActualText`.
fn checkbox_block_owner(model: &StructureModel, readable: &Readable, leaf: &Leaf) -> Option<usize> {
    let start = leaf.marks.iter().rposition(|m| m.mcid.is_some())?;
    if !matches!(
        Replacement::of(&leaf.marks[start..]),
        Replacement::Nothing { alt: false }
    ) {
        return None;
    }
    let owner = model.index_of(leaf.marks[start].owner.as_deref()?)?;
    if readable.stands_for[owner] != 0 {
        return None;
    }
    let mut block = None;
    for elem in std::iter::once(owner).chain(model.ancestors(owner)) {
        let role = model.elements[elem].mapped.as_str();
        if matches!(role, "Figure" | "Formula" | "Form" | "Lbl") || readable.stands_for[elem] != 0 {
            return None;
        }
        if block.is_none() && is_checkbox_block_role(role) {
            block = Some(elem);
        }
    }
    let block = block?;
    readable.has(block, TEXT).then_some(block)
}

#[derive(Clone, Copy)]
struct CheckboxFrame {
    block: usize,
    leaf_idx: usize,
    subpath_idx: usize,
    bounds: Bounds,
    checked: bool,
    /// When reconstructed from 4 separate stroked edge segments, the 4 leaf indices to ignore as marks.
    edge_leaves: [Option<usize>; 4],
}

struct MarkPath {
    leaf_idx: usize,
    subpath_idx: usize,
    bounds: Bounds,
    is_stroked: bool,
    is_filled: bool,
    is_square_frame: bool,
    /// Up to 16 vertices on the stack for diagonal/interior-segment verification.
    pts: [[f64; 2]; 16],
    pts_len: usize,
}

fn collect_small_pts<const N: usize>(
    pts_iter: impl Iterator<Item = [f64; 2]>,
) -> Option<([[f64; 2]; N], usize, Bounds)> {
    let mut arr = [[0.0f64; 2]; N];
    let mut len = 0usize;
    let mut min_x = f64::INFINITY;
    let mut min_y = f64::INFINITY;
    let mut max_x = f64::NEG_INFINITY;
    let mut max_y = f64::NEG_INFINITY;
    for p in pts_iter {
        if len >= N {
            return None;
        }
        arr[len] = p;
        len += 1;
        min_x = min_x.min(p[0]);
        min_y = min_y.min(p[1]);
        max_x = max_x.max(p[0]);
        max_y = max_y.max(p[1]);
    }
    if len < 2 {
        return None;
    }
    Some((arr, len, Bounds::new(min_x, min_y, max_x, max_y)))
}

fn collect_mark_pts(
    pts_iter: impl Iterator<Item = [f64; 2]>,
) -> Option<([[f64; 2]; 16], usize, Bounds)> {
    let mut arr = [[0.0f64; 2]; 16];
    let mut len = 0usize;
    let mut total = 0usize;
    let mut min_x = f64::INFINITY;
    let mut min_y = f64::INFINITY;
    let mut max_x = f64::NEG_INFINITY;
    let mut max_y = f64::NEG_INFINITY;
    for p in pts_iter {
        if len < 16 {
            arr[len] = p;
            len += 1;
        }
        total += 1;
        min_x = min_x.min(p[0]);
        min_y = min_y.min(p[1]);
        max_x = max_x.max(p[0]);
        max_y = max_y.max(p[1]);
    }
    if total < 2 {
        return None;
    }
    Some((arr, len, Bounds::new(min_x, min_y, max_x, max_y)))
}

fn page_widget_rects(ctx: &ValidationContext, page_number: u32) -> Vec<Bounds> {
    let doc = ctx.doc;
    let Some(&page_id) = ctx.pages.get(&page_number) else {
        return Vec::new();
    };
    let Some(page_dict) = doc.get_object(page_id).ok().and_then(|o| get_dict(doc, o)) else {
        return Vec::new();
    };
    let mut rects = Vec::new();
    for item in ctx.page_annotations(page_dict) {
        let Some(annot) = get_dict(doc, item) else {
            continue;
        };
        if !is_type(doc, annot, b"Widget") || !shown_on_page(ctx, annot, page_id) {
            continue;
        }
        if let Some(r) = get_dict_entry(doc, annot, b"Rect").and_then(|o| get_rect_resolved(doc, o))
        {
            let b = Bounds::new(r[0], r[1], r[2], r[3]).in_order();
            if b.is_finite() && b.width() > 0.0 && b.height() > 0.0 {
                rects.push(b);
            }
        }
    }
    rects
}

fn mark_checks_frame(mark: &MarkPath, frame: &CheckboxFrame) -> bool {
    if mark.leaf_idx == frame.leaf_idx && mark.subpath_idx == frame.subpath_idx {
        return false;
    }
    if frame.edge_leaves.contains(&Some(mark.leaf_idx)) {
        return false;
    }
    let f = frame.bounds;
    let (w, h) = (f.width(), f.height());
    let mb = mark.bounds;
    if mb.left < f.left - 0.25 * w
        || mb.bottom < f.bottom - 0.25 * h
        || mb.right > f.right + 0.35 * w
        || mb.top > f.top + 0.35 * h
    {
        return false;
    }
    let (mw, mh) = (mb.width(), mb.height());
    if mw < 0.25 * w || mh < 0.25 * h {
        return false;
    }
    let inner = Bounds::new(
        f.left + 0.20 * w,
        f.bottom + 0.20 * h,
        f.right - 0.20 * w,
        f.top - 0.20 * h,
    );
    let overlaps_inner = mb.right > inner.left
        && mb.left < inner.right
        && mb.top > inner.bottom
        && mb.bottom < inner.top;
    if !overlaps_inner {
        return false;
    }
    let strictly_inside = mb.left >= f.left + 0.08 * w
        && mb.right <= f.right - 0.08 * w
        && mb.bottom >= f.bottom + 0.08 * h
        && mb.top <= f.top - 0.08 * h;
    let pts = &mark.pts[..mark.pts_len];
    if mark.is_stroked && !mark.is_square_frame {
        if strictly_inside {
            return true;
        }
        // Check for a diagonal or interior stroke segment (e.g. X or checkmark).
        let diag_tol_x = 0.15 * w;
        let diag_tol_y = 0.15 * h;
        for pair in pts.windows(2) {
            let dx = (pair[1][0] - pair[0][0]).abs();
            let dy = (pair[1][1] - pair[0][1]).abs();
            let mx = 0.5 * (pair[0][0] + pair[1][0]);
            let my = 0.5 * (pair[0][1] + pair[1][1]);
            let mid_in =
                mx >= inner.left && mx <= inner.right && my >= inner.bottom && my <= inner.top;
            if dx > diag_tol_x && dy > diag_tol_y && mid_in {
                return true;
            }
        }
    }
    if mark.is_filled {
        if strictly_inside {
            return true;
        }
        if !mark.is_square_frame && pts.len() >= 3 && mw >= 0.30 * w && mh >= 0.30 * h {
            return true;
        }
    }
    false
}

/// `drawn-checkbox` (Quality): stroked or hollow square check boxes drawn as inline shapes inside
/// a tagged text element (without a form widget, `Figure`, `/Alt`, or `/ActualText`), where at
/// least one box is visually checked and a sibling box is unchecked, leave assistive technology
/// unable to report which option is selected.
fn check_drawn_checkboxes(
    ctx: &ValidationContext,
    model: &StructureModel,
    pages: &[PageContent],
    readable: &Readable,
    collector: &mut IssueCollector,
) {
    let any_candidate_elem = model.elements.iter().enumerate().any(|(i, e)| {
        is_checkbox_block_role(e.mapped.as_str())
            && readable.has(i, TEXT)
            && readable.has(i, SHAPES)
            && readable.stands_for[i] == 0
    });
    if !any_candidate_elem {
        return;
    }

    for page in pages {
        if page.leaves.is_empty() {
            continue;
        }
        let page_box = page.crop_box.or(page.media_box).map(Bounds::in_order);
        let mut slots = PageKeySlots::new(CB_PATH_KEYS);
        let mut frames: Vec<CheckboxFrame> = Vec::new();
        // Hollow cutout subpaths `(leaf_idx, outer_sub_idx, inner_sub_idx)` so pass 2 does not
        // mistake a cutout hole for a filled check mark.
        let mut hollow_excluded: Vec<(usize, usize)> = Vec::new();
        struct EdgeSeg {
            block: usize,
            leaf_idx: usize,
            horizontal: bool,
            coord: f64,
            min_p: f64,
            max_p: f64,
        }
        let mut edges: Vec<EdgeSeg> = Vec::new();
        let mut last_marks: Option<(*const Arc<Mark>, Option<usize>)> = None;

        // Pass 1: collect candidate checkbox frames ONLY from path leaves owned by eligible
        // text-bearing block elements, without heap allocations per subpath.
        for (leaf_idx, leaf) in page.leaves.iter().enumerate() {
            if leaf.kind != LeafKind::Path || leaf.artifact || !is_shown(leaf) {
                continue;
            }
            let op = leaf.operator.as_deref().unwrap_or("");
            let is_stroke_op = matches!(op, "S" | "s" | "B" | "B*" | "b" | "b*");
            let is_fill_op = matches!(op, "f" | "F" | "f*" | "B" | "B*" | "b" | "b*");
            if !is_stroke_op && !is_fill_op {
                continue;
            }
            let marks_ptr = leaf.marks.as_ptr();
            let block = match last_marks {
                Some((ptr, cached)) if ptr == marks_ptr => cached,
                _ => {
                    let resolved = checkbox_block_owner(model, readable, leaf);
                    last_marks = Some((marks_ptr, resolved));
                    resolved
                }
            };
            let Some(block) = block else {
                continue;
            };
            let strokes = is_stroke_op
                && slots.get_f64(&leaf.raw, CB_STROKE_ALPHA).unwrap_or(1.0) > 0.1
                && !slots
                    .get_rgb(&leaf.raw, CB_STROKE_COLOR)
                    .is_some_and(cb_color_is_white);
            let fills = is_fill_op
                && slots.get_f64(&leaf.raw, CB_FILL_ALPHA).unwrap_or(1.0) > 0.1
                && !slots
                    .get_rgb(&leaf.raw, CB_FILL_COLOR)
                    .is_some_and(cb_color_is_white);
            if !strokes && !fills {
                continue;
            }
            let clip = slots
                .get_rect(&leaf.raw, CB_CLIP_BOUNDS)
                .map(|r| Bounds::new(r[0], r[1], r[2], r[3]).in_order());

            let push_frame = |frames: &mut Vec<CheckboxFrame>,
                              sub_idx: usize,
                              area: Bounds,
                              edge_leaves: [Option<usize>; 4]| {
                let dup = frames.iter().any(|existing| {
                    existing.block == block
                        && (existing.bounds.left - area.left).abs() <= 1.5
                        && (existing.bounds.right - area.right).abs() <= 1.5
                        && (existing.bounds.bottom - area.bottom).abs() <= 1.5
                        && (existing.bounds.top - area.top).abs() <= 1.5
                });
                if !dup {
                    frames.push(CheckboxFrame {
                        block,
                        leaf_idx,
                        subpath_idx: sub_idx,
                        bounds: area,
                        checked: false,
                        edge_leaves,
                    });
                }
            };

            let mut sub_counter = 0usize;
            let mut saw_stroke_subs = false;
            if strokes {
                if let Some(paths) = slots
                    .encoded(&leaf.raw, CB_STROKE_SUBPATHS)
                    .and_then(|b| crate::leafcode::View::new(b).packed_subpaths())
                {
                    saw_stroke_subs = true;
                    for pts_iter in paths {
                        let sub_idx = sub_counter;
                        sub_counter += 1;
                        let Some((pts_arr, len, raw_area)) = collect_small_pts::<5>(pts_iter)
                        else {
                            continue;
                        };
                        let pts = &pts_arr[..len];
                        let mut area = raw_area.in_order();
                        if let Some(c) = clip {
                            area.left = area.left.max(c.left);
                            area.right = area.right.min(c.right);
                            area.bottom = area.bottom.max(c.bottom);
                            area.top = area.top.min(c.top);
                        }
                        if let Some(pb) = page_box {
                            area.left = area.left.max(pb.left);
                            area.right = area.right.min(pb.right);
                            area.bottom = area.bottom.max(pb.bottom);
                            area.top = area.top.min(pb.top);
                        }
                        if !area.is_finite() || area.width() > 28.0 || area.height() > 28.0 {
                            continue;
                        }
                        if len == 2 {
                            let dx = (pts[1][0] - pts[0][0]).abs();
                            let dy = (pts[1][1] - pts[0][1]).abs();
                            if dy <= 0.6 && (5.0..=22.0).contains(&dx) {
                                edges.push(EdgeSeg {
                                    block,
                                    leaf_idx,
                                    horizontal: true,
                                    coord: 0.5 * (pts[0][1] + pts[1][1]),
                                    min_p: pts[0][0].min(pts[1][0]),
                                    max_p: pts[0][0].max(pts[1][0]),
                                });
                            } else if dx <= 0.6 && (5.0..=22.0).contains(&dy) {
                                edges.push(EdgeSeg {
                                    block,
                                    leaf_idx,
                                    horizontal: false,
                                    coord: 0.5 * (pts[0][0] + pts[1][0]),
                                    min_p: pts[0][1].min(pts[1][1]),
                                    max_p: pts[0][1].max(pts[1][1]),
                                });
                            }
                            continue;
                        }
                        if area.right > area.left
                            && area.top > area.bottom
                            && is_square_frame_points(pts, area)
                        {
                            push_frame(&mut frames, sub_idx, area, [None; 4]);
                        }
                    }
                }
            }
            if fills || (strokes && !saw_stroke_subs) {
                if let Some(paths) = slots
                    .encoded(&leaf.raw, CB_SUBPATHS)
                    .and_then(|b| crate::leafcode::View::new(b).packed_subpaths())
                {
                    let mut filled_subs: Vec<(usize, [[f64; 2]; 5], usize, Bounds)> = Vec::new();
                    for pts_iter in paths {
                        let sub_idx = sub_counter;
                        sub_counter += 1;
                        let Some((pts_arr, len, raw_area)) = collect_small_pts::<5>(pts_iter)
                        else {
                            continue;
                        };
                        let Some(area) = cb_clip_bounds(raw_area, clip, page_box) else {
                            continue;
                        };
                        if area.width() > 28.0 || area.height() > 28.0 {
                            continue;
                        }
                        let is_stroked = strokes && !saw_stroke_subs;
                        if is_stroked && is_square_frame_points(&pts_arr[..len], area) {
                            push_frame(&mut frames, sub_idx, area, [None; 4]);
                        }
                        if fills && (4..=5).contains(&len) && filled_subs.len() < 64 {
                            filled_subs.push((sub_idx, pts_arr, len, area));
                        }
                    }
                    if filled_subs.len() >= 2 {
                        for (i, (sub_i, pts_i, len_i, b_i)) in filled_subs.iter().enumerate() {
                            for (j, (sub_j, pts_j, len_j, b_j)) in filled_subs.iter().enumerate() {
                                if i == j {
                                    continue;
                                }
                                if is_hollow_square_pair(
                                    &pts_i[..*len_i],
                                    *b_i,
                                    &pts_j[..*len_j],
                                    *b_j,
                                ) {
                                    push_frame(&mut frames, *sub_i, *b_i, [None; 4]);
                                    hollow_excluded.push((leaf_idx, *sub_i));
                                    hollow_excluded.push((leaf_idx, *sub_j));
                                    break;
                                }
                            }
                        }
                    }
                }
            }
        }

        // Assemble 4-segment stroked boxes inside the same block (e.g. top+bottom+left+right lines).
        if edges.len() >= 4 && edges.len() <= 512 {
            let tol = 1.2;
            for (i, e_bot) in edges.iter().enumerate() {
                if !e_bot.horizontal {
                    continue;
                }
                let w = e_bot.max_p - e_bot.min_p;
                for (j, e_top) in edges.iter().enumerate() {
                    if j == i
                        || !e_top.horizontal
                        || e_top.block != e_bot.block
                        || e_top.coord <= e_bot.coord + 4.5
                    {
                        continue;
                    }
                    let h = e_top.coord - e_bot.coord;
                    if !(5.0..=22.0).contains(&h)
                        || w < 0.75 * h
                        || w > 1.35 * h
                        || (e_top.min_p - e_bot.min_p).abs() > tol
                        || (e_top.max_p - e_bot.max_p).abs() > tol
                    {
                        continue;
                    }
                    let left_e = edges.iter().find(|e| {
                        !e.horizontal
                            && e.block == e_bot.block
                            && (e.coord - e_bot.min_p).abs() <= tol
                            && (e.min_p - e_bot.coord).abs() <= tol
                            && (e.max_p - e_top.coord).abs() <= tol
                    });
                    let right_e = edges.iter().find(|e| {
                        !e.horizontal
                            && e.block == e_bot.block
                            && (e.coord - e_bot.max_p).abs() <= tol
                            && (e.min_p - e_bot.coord).abs() <= tol
                            && (e.max_p - e_top.coord).abs() <= tol
                    });
                    if let (Some(le), Some(re)) = (left_e, right_e) {
                        let area = Bounds::new(e_bot.min_p, e_bot.coord, e_bot.max_p, e_top.coord);
                        let dup = frames.iter().any(|existing| {
                            existing.block == e_bot.block
                                && (existing.bounds.left - area.left).abs() <= 1.5
                                && (existing.bounds.right - area.right).abs() <= 1.5
                                && (existing.bounds.bottom - area.bottom).abs() <= 1.5
                                && (existing.bounds.top - area.top).abs() <= 1.5
                        });
                        if !dup {
                            frames.push(CheckboxFrame {
                                block: e_bot.block,
                                leaf_idx: e_bot.leaf_idx,
                                subpath_idx: usize::MAX,
                                bounds: area,
                                checked: false,
                                edge_leaves: [
                                    Some(e_bot.leaf_idx),
                                    Some(e_top.leaf_idx),
                                    Some(le.leaf_idx),
                                    Some(re.leaf_idx),
                                ],
                            });
                        }
                    }
                }
            }
        }

        if frames.len() < 2 {
            continue;
        }

        // Drop frames covered by interactive `/Widget` annotations.
        let widgets = page_widget_rects(ctx, page.page_number);
        if !widgets.is_empty() {
            frames.retain(|f| {
                let cx = 0.5 * (f.bounds.left + f.bounds.right);
                let cy = 0.5 * (f.bounds.bottom + f.bounds.top);
                let f_area = (f.bounds.width() * f.bounds.height()).max(1.0);
                !widgets.iter().any(|w| {
                    let center_in = cx >= w.left - 2.0
                        && cx <= w.right + 2.0
                        && cy >= w.bottom - 2.0
                        && cy <= w.top + 2.0;
                    if center_in {
                        return true;
                    }
                    let ox = (f.bounds.right.min(w.right) - f.bounds.left.max(w.left)).max(0.0);
                    let oy = (f.bounds.top.min(w.top) - f.bounds.bottom.max(w.bottom)).max(0.0);
                    ox * oy >= 0.35 * f_area
                })
            });
        }
        if frames.len() < 2 {
            continue;
        }

        // Collect visible text runs on the page to verify adjacent text and exclude boxed glyphs.
        struct TextSpan {
            block: Option<usize>,
            bounds: Bounds,
            has_letter: bool,
        }
        let mut text_spans: Vec<TextSpan> = Vec::new();
        let mut glyph_centers: Vec<[f64; 2]> = Vec::new();
        let mut last_text_marks: Option<(*const Arc<Mark>, Option<usize>)> = None;
        for leaf in &page.leaves {
            if leaf.kind != LeafKind::Text || leaf.artifact || !is_shown(leaf) {
                continue;
            }
            let ptr = leaf.marks.as_ptr();
            let block = match last_text_marks {
                Some((p, cached)) if p == ptr => cached,
                _ => {
                    let resolved = checkbox_block_owner(model, readable, leaf);
                    last_text_marks = Some((ptr, resolved));
                    resolved
                }
            };
            for i in 0..leaf.string_count() {
                let Some(glyphs) = leaf.strings.get(i) else {
                    continue;
                };
                let mut has_non_ws = false;
                let mut has_letter = false;
                for g in glyphs {
                    if !g.is_blank() {
                        has_non_ws = true;
                        if g.text
                            .as_deref()
                            .is_some_and(|t| t.chars().any(char::is_alphabetic))
                        {
                            has_letter = true;
                        }
                    }
                }
                if !has_non_ws {
                    continue;
                }
                if let Some(b) = leaf.bounds(i).map(Bounds::in_order) {
                    if b.is_finite() && b.width() > 0.0 && b.height() > 0.0 {
                        text_spans.push(TextSpan {
                            block,
                            bounds: b,
                            has_letter,
                        });
                    }
                }
                if let Some(boxes) = leaf.glyph_rects.get(i) {
                    for (g, cell) in glyphs.iter().zip(boxes) {
                        if g.is_blank() {
                            continue;
                        }
                        let c = cell.in_order();
                        if c.is_finite() {
                            glyph_centers
                                .push([0.5 * (c.left + c.right), 0.5 * (c.bottom + c.top)]);
                        }
                    }
                }
            }
        }

        // Reject frames that enclose a text glyph or lack compatible adjacent text in the same block.
        frames.retain(|f| {
            let b = f.bounds;
            let (w, h) = (b.width(), b.height());
            let has_glyph_inside = glyph_centers.iter().any(|&[cx, cy]| {
                cx > b.left + 0.1 * w
                    && cx < b.right - 0.1 * w
                    && cy > b.bottom + 0.1 * h
                    && cy < b.top - 0.1 * h
            });
            if has_glyph_inside {
                return false;
            }
            text_spans.iter().any(|ts| {
                if ts.block != Some(f.block) || !ts.has_letter {
                    return false;
                }
                let th = ts.bounds.height();
                if th < 6.0 || h < 0.55 * th || h > 2.2 * th {
                    return false;
                }
                let vov = b.top.min(ts.bounds.top) - b.bottom.max(ts.bounds.bottom);
                if vov < 0.35 * h.min(th) {
                    return false;
                }
                let gap = (ts.bounds.left - b.right).max(b.left - ts.bounds.right);
                (-2.0..=4.0 * h).contains(&gap)
            })
        });
        if frames.len() < 2 {
            continue;
        }

        // Pass 2: collect nearby interior check marks ONLY on pages with >= 2 surviving frames.
        let mut frames_bbox = frames[0].bounds;
        for f in &frames[1..] {
            frames_bbox = union(Some(frames_bbox), f.bounds).unwrap_or(frames_bbox);
        }
        let search_bbox = Bounds::new(
            frames_bbox.left - 10.0,
            frames_bbox.bottom - 10.0,
            frames_bbox.right + 10.0,
            frames_bbox.top + 10.0,
        );
        let mut marks: Vec<MarkPath> = Vec::new();
        for (leaf_idx, leaf) in page.leaves.iter().enumerate() {
            if leaf.kind != LeafKind::Path || leaf.artifact || !is_shown(leaf) {
                continue;
            }
            if let Some(u) = leaf.union().map(Bounds::in_order) {
                if u.right < search_bbox.left
                    || u.left > search_bbox.right
                    || u.top < search_bbox.bottom
                    || u.bottom > search_bbox.top
                {
                    continue;
                }
            }
            let op = leaf.operator.as_deref().unwrap_or("");
            let strokes = matches!(op, "S" | "s" | "B" | "B*" | "b" | "b*")
                && slots.get_f64(&leaf.raw, CB_STROKE_ALPHA).unwrap_or(1.0) > 0.1
                && !slots
                    .get_rgb(&leaf.raw, CB_STROKE_COLOR)
                    .is_some_and(cb_color_is_white);
            let fills = matches!(op, "f" | "F" | "f*" | "B" | "B*" | "b" | "b*")
                && slots.get_f64(&leaf.raw, CB_FILL_ALPHA).unwrap_or(1.0) > 0.1
                && !slots
                    .get_rgb(&leaf.raw, CB_FILL_COLOR)
                    .is_some_and(cb_color_is_white);
            if !strokes && !fills {
                continue;
            }
            let clip = slots
                .get_rect(&leaf.raw, CB_CLIP_BOUNDS)
                .map(|r| Bounds::new(r[0], r[1], r[2], r[3]).in_order());
            let mut sub_counter = 0usize;
            let mut saw_stroke_subs = false;
            if strokes {
                if let Some(paths) = slots
                    .encoded(&leaf.raw, CB_STROKE_SUBPATHS)
                    .and_then(|b| crate::leafcode::View::new(b).packed_subpaths())
                {
                    saw_stroke_subs = true;
                    for pts_iter in paths {
                        let sub_idx = sub_counter;
                        sub_counter += 1;
                        let Some((pts, pts_len, raw_area)) = collect_mark_pts(pts_iter) else {
                            continue;
                        };
                        let Some(area) = cb_clip_bounds(raw_area, clip, page_box) else {
                            continue;
                        };
                        if area.width() > 28.0 || area.height() > 28.0 {
                            continue;
                        }
                        let sq = is_square_frame_points(&pts[..pts_len], area);
                        marks.push(MarkPath {
                            leaf_idx,
                            subpath_idx: sub_idx,
                            bounds: area,
                            is_stroked: true,
                            is_filled: fills && !strokes,
                            is_square_frame: sq,
                            pts,
                            pts_len,
                        });
                    }
                }
            }
            if fills || (strokes && !saw_stroke_subs) {
                if let Some(paths) = slots
                    .encoded(&leaf.raw, CB_SUBPATHS)
                    .and_then(|b| crate::leafcode::View::new(b).packed_subpaths())
                {
                    for pts_iter in paths {
                        let sub_idx = sub_counter;
                        sub_counter += 1;
                        if hollow_excluded.contains(&(leaf_idx, sub_idx)) {
                            continue;
                        }
                        let Some((pts, pts_len, raw_area)) = collect_mark_pts(pts_iter) else {
                            continue;
                        };
                        let Some(area) = cb_clip_bounds(raw_area, clip, page_box) else {
                            continue;
                        };
                        if area.width() > 28.0 || area.height() > 28.0 {
                            continue;
                        }
                        let is_stroked = strokes && !saw_stroke_subs;
                        let sq = is_stroked && is_square_frame_points(&pts[..pts_len], area);
                        marks.push(MarkPath {
                            leaf_idx,
                            subpath_idx: sub_idx,
                            bounds: area,
                            is_stroked,
                            is_filled: fills,
                            is_square_frame: sq,
                            pts,
                            pts_len,
                        });
                    }
                }
            }
        }

        for frame in &mut frames {
            frame.checked = marks.iter().any(|m| mark_checks_frame(m, frame));
        }

        // 1. Report blocks that contain their own size-matched checked + unchecked pair.
        let mut reported_blocks: BTreeMap<usize, bool> = BTreeMap::new();
        let mut by_block: BTreeMap<usize, Vec<CheckboxFrame>> = BTreeMap::new();
        for &f in &frames {
            by_block.entry(f.block).or_default().push(f);
        }

        for (&block, bframes) in &by_block {
            if bframes.len() < 2 {
                continue;
            }
            let mut best: Option<(usize, usize, Bounds)> = None;
            for seed in bframes {
                let (sw, sh) = (seed.bounds.width(), seed.bounds.height());
                let mut checked = 0usize;
                let mut unchecked = 0usize;
                let mut area: Option<Bounds> = None;
                for f in bframes {
                    let (fw, fh) = (f.bounds.width(), f.bounds.height());
                    if fw < 0.80 * sw || fw > 1.25 * sw || fh < 0.80 * sh || fh > 1.25 * sh {
                        continue;
                    }
                    if f.checked {
                        checked += 1;
                    } else {
                        unchecked += 1;
                    }
                    area = union(area, f.bounds);
                }
                if checked >= 1 && unchecked >= 1 {
                    let total = checked + unchecked;
                    let replace = best.is_none_or(|(bc, bu, _)| total > bc + bu);
                    if replace {
                        if let Some(a) = area {
                            best = Some((checked, unchecked, a));
                        }
                    }
                }
            }
            let Some((checked, unchecked, mut area)) = best else {
                continue;
            };
            reported_blocks.insert(block, true);
            for ts in &text_spans {
                if ts.block != Some(block) {
                    continue;
                }
                let vov = area.top.min(ts.bounds.top) - area.bottom.max(ts.bounds.bottom);
                if vov >= 0.35 * area.height().min(ts.bounds.height()) {
                    area = union(Some(area), ts.bounds).unwrap_or(area);
                }
            }
            let total = checked + unchecked;
            collector.add_issue(
                "drawn-checkbox/no-alternative",
                "Check boxes are drawn as shapes beside text without a form field or text alternative",
                "warning",
                &["quality"],
                Occurrence::at(Some(page.page_number), Some(area))
                    .in_element(block)
                    .about(format!(
                        "{total} drawn check boxes ({checked} checked, {unchecked} unchecked), {}",
                        model.in_element(block)
                    )),
            );
        }

        // 2. Also detect aligned cross-block groups (e.g. separate P or TD per option) where
        // same-size inline drawn checkboxes align horizontally on one row or vertically in one
        // column and include at least one checked and one unchecked box.
        let remaining: Vec<CheckboxFrame> = frames
            .into_iter()
            .filter(|f| !reported_blocks.contains_key(&f.block))
            .collect();
        if remaining.len() >= 2 {
            let mut visited = vec![false; remaining.len()];
            for seed in 0..remaining.len() {
                if visited[seed] {
                    continue;
                }
                let mut stack = vec![seed];
                visited[seed] = true;
                let mut group = Vec::new();
                while let Some(cur) = stack.pop() {
                    group.push(cur);
                    let a = remaining[cur].bounds;
                    let (aw, ah) = (a.width(), a.height());
                    for (other, is_vis) in visited.iter_mut().enumerate() {
                        if *is_vis {
                            continue;
                        }
                        let b = remaining[other].bounds;
                        let (bw, bh) = (b.width(), b.height());
                        if bw < 0.85 * aw || bw > 1.18 * aw || bh < 0.85 * ah || bh > 1.18 * ah {
                            continue;
                        }
                        let vov = a.top.min(b.top) - a.bottom.max(b.bottom);
                        let hov = a.right.min(b.right) - a.left.max(b.left);
                        let same_row = vov >= 0.50 * ah.min(bh)
                            && (b.left - a.right).max(a.left - b.right) <= 220.0;
                        let same_col = hov >= 0.70 * aw.min(bw)
                            && (b.bottom - a.top).max(a.bottom - b.top) <= 6.0 * ah.max(bh);
                        if same_row || same_col {
                            *is_vis = true;
                            stack.push(other);
                        }
                    }
                }
                let checked = group.iter().filter(|&&i| remaining[i].checked).count();
                let unchecked = group.len() - checked;
                if checked < 1 || unchecked < 1 {
                    continue;
                }
                let first_block = group
                    .iter()
                    .map(|&i| remaining[i].block)
                    .min()
                    .unwrap_or(remaining[group[0]].block);
                let mut area: Option<Bounds> = None;
                let mut group_blocks: Vec<usize> =
                    group.iter().map(|&i| remaining[i].block).collect();
                group_blocks.sort_unstable();
                group_blocks.dedup();
                for &i in &group {
                    area = union(area, remaining[i].bounds);
                }
                for ts in &text_spans {
                    let Some(blk) = ts.block else {
                        continue;
                    };
                    if group_blocks.binary_search(&blk).is_err() {
                        continue;
                    }
                    let aligned = group.iter().any(|&i| {
                        let fb = remaining[i].bounds;
                        remaining[i].block == blk
                            && (fb.top.min(ts.bounds.top) - fb.bottom.max(ts.bounds.bottom))
                                >= 0.35 * fb.height().min(ts.bounds.height())
                    });
                    if aligned {
                        area = union(area, ts.bounds);
                    }
                }
                let total = checked + unchecked;
                collector.add_issue(
                    "drawn-checkbox/no-alternative",
                    "Check boxes are drawn as shapes beside text without a form field or text alternative",
                    "warning",
                    &["quality"],
                    Occurrence::at(Some(page.page_number), area)
                        .in_element(first_block)
                        .about(format!(
                            "{total} drawn check boxes ({checked} checked, {unchecked} unchecked) across {} elements",
                            group_blocks.len()
                        )),
                );
            }
        }
    }
}

/// Returns whether `c` (or a Zapf Dingbats glyph) is a geometric/pictographic symbol capable of
/// serving as the backdrop shape of a composite glyph icon (e.g. `▲`, `●`, `■`, `◆`, `○`, `△`).
#[inline]
fn is_icon_base_symbol(c: char, is_dingbat: bool) -> bool {
    is_dingbat
        || matches!(
            c as u32,
            0x25A0..=0x25FF
                | 0x2600..=0x27BF
                | 0x2B00..=0x2BFF
                | 0xE000..=0xF8FF
                | 0x1F300..=0x1FAFF
        )
}

/// Returns whether `c` is a hollow outline geometric shape that can visibly enclose an interior
/// glyph even when both share the same ink colour.
#[inline]
fn is_hollow_icon_symbol(c: char) -> bool {
    matches!(
        c,
        '□' | '▢'
            | '○'
            | '◌'
            | '◯'
            | '△'
            | '▽'
            | '◁'
            | '▷'
            | '◇'
            | '☆'
            | '⬡'
            | '⬠'
            | '⬜'
            | '⭘'
    )
}

#[inline]
fn colors_clearly_distinct(a: [f64; 3], b: [f64; 3]) -> bool {
    (a[0] - b[0])
        .abs()
        .max((a[1] - b[1]).abs())
        .max((a[2] - b[2]).abs())
        >= 0.25
}

fn elements_related(model: &StructureModel, a: usize, b: usize) -> bool {
    a == b || model.ancestors(a).any(|anc| anc == b) || model.ancestors(b).any(|anc| anc == a)
}

fn icon_leaf_color(leaf: &Leaf, slots: &mut PageKeySlots) -> Option<[f64; 3]> {
    let mode = leaf.raw.get_i64("renderMode").unwrap_or(0);
    if matches!(mode, 3 | 7) {
        return None;
    }
    if matches!(mode, 1 | 5) {
        let a = slots.get_f64(&leaf.raw, CB_STROKE_ALPHA).unwrap_or(1.0);
        if a <= 0.2 {
            return None;
        }
        return slots.get_rgb(&leaf.raw, CB_STROKE_COLOR);
    }
    let a = slots.get_f64(&leaf.raw, CB_FILL_ALPHA).unwrap_or(1.0);
    if a <= 0.2 {
        return None;
    }
    slots.get_rgb(&leaf.raw, CB_FILL_COLOR)
}

/// `drawn-icon/stacked-glyphs` (Quality): warns when a composite pictogram or warning icon is
/// built from layered font glyphs (such as a large geometric symbol `▲` with an overlapping `!`
/// painted on top in a contrasting colour) and tagged as separate text elements without a
/// `Figure` tag or text alternative (`/Alt` / `/ActualText`).
fn check_stacked_glyph_icons(
    model: &StructureModel,
    pages: &[PageContent],
    readable: &Readable,
    collector: &mut IssueCollector,
) {
    if model.elements.is_empty() {
        return;
    }
    let is_eligible_elem = |idx: usize| -> bool {
        if readable.stands_for[idx] & (NAME | PICTURE) != 0 {
            return false;
        }
        let role = model.elements[idx].mapped.as_str();
        if !matches!(
            role,
            "P" | "Span"
                | "Div"
                | "H"
                | "H1"
                | "H2"
                | "H3"
                | "H4"
                | "H5"
                | "H6"
                | "TD"
                | "TH"
                | "LI"
                | "LBody"
                | "Lbl"
                | "Caption"
                | "Note"
                | "Quote"
                | "BlockQuote"
        ) {
            return false;
        }
        !model
            .ancestors(idx)
            .any(|a| matches!(model.elements[a].mapped.as_str(), "Form" | "Artifact"))
    };

    for page in pages {
        if page.leaves.is_empty() {
            continue;
        }
        // Fast zero-alloc pre-scan: skip pages that have no large tagged geometric/dingbat symbol.
        let mut has_base_candidate = false;
        'prescan: for leaf in page.painted() {
            if leaf.kind != LeafKind::Text || leaf.artifact || leaf.invisible || !is_shown(leaf) {
                continue;
            }
            for s in 0..leaf.string_count() {
                let (Some(glyphs), Some(rects)) = (leaf.strings.get(s), leaf.glyph_rects.get(s))
                else {
                    continue;
                };
                for (g, r) in glyphs.iter().zip(rects.iter()) {
                    if g.is_blank() || !r.is_finite() {
                        continue;
                    }
                    let Some(t) = g.text.as_deref() else {
                        continue;
                    };
                    let mut chars = t.chars();
                    let (Some(ch), None) = (chars.next(), chars.next()) else {
                        continue;
                    };
                    if !is_icon_base_symbol(ch, g.is_dingbat) {
                        continue;
                    }
                    let b = r.in_order();
                    let (w, h) = (b.width(), b.height());
                    if (10.0..=96.0).contains(&w)
                        && (10.0..=96.0).contains(&h)
                        && (0.5..=2.0).contains(&(w / h))
                    {
                        has_base_candidate = true;
                        break 'prescan;
                    }
                }
            }
        }
        if !has_base_candidate {
            continue;
        }

        struct ElemPageText {
            elem: usize,
            text: String,
            non_ws_chars: usize,
            bounds: Bounds,
            color: Option<[f64; 3]>,
            first_paint: usize,
            last_paint: usize,
            first_char: Option<char>,
            is_dingbat: bool,
            has_stroke_only: bool,
        }

        let mut slots = PageKeySlots::new(CB_PATH_KEYS);
        let mut by_elem: FastMap<usize, ElemPageText> = FastMap::default();
        for (paint_idx, leaf) in page.painted().enumerate() {
            if leaf.kind != LeafKind::Text || leaf.artifact || leaf.invisible || !is_shown(leaf) {
                continue;
            }
            let Some(owner) = leaf
                .marks
                .iter()
                .rev()
                .find(|m| m.mcid.is_some())
                .and_then(|m| m.owner.as_deref())
            else {
                continue;
            };
            if !model.owner_attached(owner) {
                continue;
            }
            let Some(elem) = model.index_of(owner) else {
                continue;
            };
            if !is_eligible_elem(elem) {
                continue;
            }
            let Some(color) = icon_leaf_color(leaf, &mut slots) else {
                continue;
            };
            let mode = leaf.raw.get_i64("renderMode").unwrap_or(0);
            let stroke_only = matches!(mode, 1 | 5);
            for s in 0..leaf.string_count() {
                let Some(glyphs) = leaf.strings.get(s) else {
                    continue;
                };
                let rects = leaf.glyph_rects.get(s);
                for (gi, g) in glyphs.iter().enumerate() {
                    if g.is_blank() {
                        continue;
                    }
                    let Some(t) = g.text.as_deref() else {
                        continue;
                    };
                    let rect = rects
                        .and_then(|rs| rs.get(gi).copied())
                        .or_else(|| leaf.bounds(s));
                    let Some(rect) = rect.filter(|b| b.is_finite()).map(Bounds::in_order) else {
                        continue;
                    };
                    let entry = by_elem.entry(elem).or_insert_with(|| ElemPageText {
                        elem,
                        text: String::new(),
                        non_ws_chars: 0,
                        bounds: rect,
                        color: Some(color),
                        first_paint: paint_idx,
                        last_paint: paint_idx,
                        first_char: None,
                        is_dingbat: false,
                        has_stroke_only: stroke_only,
                    });
                    if entry.non_ws_chars <= 24 {
                        for ch in t.chars() {
                            if !ch.is_whitespace() {
                                if entry.first_char.is_none() {
                                    entry.first_char = Some(ch);
                                    entry.is_dingbat = g.is_dingbat;
                                }
                                entry.non_ws_chars += 1;
                                entry.text.push(ch);
                            } else if !entry.text.is_empty() && !entry.text.ends_with(' ') {
                                entry.text.push(' ');
                            }
                        }
                    } else {
                        entry.non_ws_chars += 1;
                    }
                    entry.bounds = union(Some(entry.bounds), rect).unwrap_or(rect);
                    entry.last_paint = entry.last_paint.max(paint_idx);
                    entry.has_stroke_only &= stroke_only;
                }
            }
        }

        let mut elems: Vec<ElemPageText> = by_elem.into_values().collect();
        elems.sort_unstable_by_key(|e| (e.first_paint, e.elem));

        let mut bases: Vec<usize> = Vec::new();
        for (idx, e) in elems.iter().enumerate() {
            if e.non_ws_chars != 1 {
                continue;
            }
            let Some(ch) = e.first_char else {
                continue;
            };
            if !is_icon_base_symbol(ch, e.is_dingbat) {
                continue;
            }
            let (w, h) = (e.bounds.width(), e.bounds.height());
            if (10.0..=96.0).contains(&w)
                && (10.0..=96.0).contains(&h)
                && (0.5..=2.0).contains(&(w / h))
            {
                bases.push(idx);
            }
        }
        if bases.is_empty() {
            continue;
        }

        for &base_i in &bases {
            let base = &elems[base_i];
            let base_ch = base.first_char.unwrap();
            let base_hollow = is_hollow_icon_symbol(base_ch) || base.has_stroke_only;
            let base_area = base.bounds.width() * base.bounds.height();
            let Some(base_color) = base.color else {
                continue;
            };

            let mut matched_overlay: Option<usize> = None;
            for (ov_i, ov) in elems.iter().enumerate() {
                if ov_i == base_i || !(1..=3).contains(&ov.non_ws_chars) {
                    continue;
                }
                if elements_related(model, base.elem, ov.elem) {
                    continue;
                }
                let (ow, oh) = (ov.bounds.width(), ov.bounds.height());
                let ov_area = ow * oh;
                if ov_area <= 0.0
                    || ov_area >= 0.85 * base_area
                    || ow > base.bounds.width() + 1.0
                    || oh > base.bounds.height() + 1.0
                {
                    continue;
                }
                let cx = 0.5 * (ov.bounds.left + ov.bounds.right);
                let cy = 0.5 * (ov.bounds.bottom + ov.bounds.top);
                if cx < base.bounds.left
                    || cx > base.bounds.right
                    || cy < base.bounds.bottom
                    || cy > base.bounds.top
                {
                    continue;
                }
                let iw = (base.bounds.right.min(ov.bounds.right)
                    - base.bounds.left.max(ov.bounds.left))
                .max(0.0);
                let ih = (base.bounds.top.min(ov.bounds.top)
                    - base.bounds.bottom.max(ov.bounds.bottom))
                .max(0.0);
                if iw * ih < 0.70 * ov_area {
                    continue;
                }
                let Some(ov_color) = ov.color else {
                    continue;
                };
                let layered_contrast = ov.last_paint > base.first_paint
                    && colors_clearly_distinct(base_color, ov_color);
                if !(base_hollow || layered_contrast) {
                    continue;
                }
                matched_overlay = Some(ov_i);
                break;
            }
            let Some(ov_i) = matched_overlay else {
                continue;
            };
            let ov = &elems[ov_i];
            let mut area = union(Some(base.bounds), ov.bounds).unwrap_or(base.bounds);

            // Include an optional compact label sitting directly below the stacked symbol
            // (such as "CAUTION" under "▲" + "!" in warning signs).
            let mut caption_text: Option<&str> = None;
            for (cap_i, cap) in elems.iter().enumerate() {
                if cap_i == base_i || cap_i == ov_i || !(2..=18).contains(&cap.non_ws_chars) {
                    continue;
                }
                if elements_related(model, base.elem, cap.elem)
                    || elements_related(model, ov.elem, cap.elem)
                {
                    continue;
                }
                let t = cap.text.trim();
                let words = t.split_whitespace().count();
                let letters = t.chars().filter(|c| c.is_alphabetic()).count();
                if words > 2 || letters < 2 {
                    continue;
                }
                let ch_h = cap.bounds.height();
                if ch_h > 0.55 * base.bounds.height() {
                    continue;
                }
                let below = cap.bounds.top <= base.bounds.bottom + 4.0
                    && cap.bounds.top >= base.bounds.bottom - 0.60 * base.bounds.height();
                let aligned_x = cap.bounds.left >= base.bounds.left - 6.0
                    && cap.bounds.right <= base.bounds.right + 6.0;
                if below && aligned_x {
                    area = union(Some(area), cap.bounds).unwrap_or(area);
                    caption_text = Some(t);
                    break;
                }
            }

            let detail = match caption_text {
                Some(label) => format!(
                    "Stacked symbol {} and {} with label {} are tagged as separate text elements instead of a Figure",
                    quoted(base.text.trim()),
                    quoted(ov.text.trim()),
                    quoted(label)
                ),
                None => format!(
                    "Stacked symbol {} and {} are tagged as separate text elements instead of a Figure",
                    quoted(base.text.trim()),
                    quoted(ov.text.trim())
                ),
            };
            let first_elem = base.elem.min(ov.elem);
            collector.add_issue(
                "drawn-icon/stacked-glyphs",
                "Icon made of stacked symbol glyphs is tagged as separate text elements without a Figure",
                "warning",
                &["quality"],
                Occurrence::at(Some(page.page_number), Some(area))
                    .in_element(first_elem)
                    .about(detail),
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn square_frame_and_hollow_cutout_geometry() {
        let sq = [
            [10.0, 20.0],
            [20.0, 20.0],
            [20.0, 30.0],
            [10.0, 30.0],
            [10.0, 20.0],
        ];
        let sq_b = Bounds::new(10.0, 20.0, 20.0, 30.0);
        assert!(is_square_frame_points(&sq, sq_b));
        assert!(is_square_frame_points(&sq[..4], sq_b));

        // Diagonal line is not a square frame.
        assert!(!is_square_frame_points(&[[10.0, 20.0], [20.0, 30.0]], sq_b));
        // Wide rectangle is not a checkbox square.
        let wide = [[10.0, 20.0], [40.0, 20.0], [40.0, 30.0], [10.0, 30.0]];
        assert!(!is_square_frame_points(
            &wide,
            Bounds::new(10.0, 20.0, 40.0, 30.0)
        ));

        // Hollow even-odd square cutout pair.
        let inner = [
            [11.0, 21.0],
            [19.0, 21.0],
            [19.0, 29.0],
            [11.0, 29.0],
            [11.0, 21.0],
        ];
        let inner_b = Bounds::new(11.0, 21.0, 19.0, 29.0);
        assert!(is_hollow_square_pair(&sq, sq_b, &inner, inner_b));
        // Concentric inner square that is too small (solid thick border / inset mark) is not a hollow frame.
        let tiny = [[14.0, 24.0], [16.0, 24.0], [16.0, 26.0], [14.0, 26.0]];
        assert!(!is_hollow_square_pair(
            &sq,
            sq_b,
            &tiny,
            Bounds::new(14.0, 24.0, 16.0, 26.0)
        ));
    }

    #[test]
    fn stacked_glyph_icon_helpers() {
        assert!(is_icon_base_symbol('▲', false));
        assert!(is_icon_base_symbol('○', false));
        assert!(is_icon_base_symbol('●', false));
        assert!(is_icon_base_symbol('A', true));
        assert!(!is_icon_base_symbol('A', false));
        assert!(!is_icon_base_symbol('!', false));

        assert!(is_hollow_icon_symbol('○'));
        assert!(is_hollow_icon_symbol('△'));
        assert!(!is_hollow_icon_symbol('▲'));
        assert!(!is_hollow_icon_symbol('●'));

        assert!(colors_clearly_distinct([1.0, 1.0, 1.0], [0.0, 0.0, 0.0]));
        assert!(colors_clearly_distinct([0.55, 0.0, 0.0], [0.0, 0.0, 0.0]));
        assert!(!colors_clearly_distinct([0.1, 0.1, 0.1], [0.0, 0.0, 0.0]));
    }
}
