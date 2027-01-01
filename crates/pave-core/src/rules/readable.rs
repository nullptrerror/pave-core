// Copyright 2026 Matias Miranda Noriega (NullPtrError)
// SPDX-License-Identifier: MPL-2.0

//! What there is to read in each structure element, and the checks of elements without it:
//! blank elements, links without a name, and images and shapes that no text stands for.

use crate::collector::IssueCollector;
use crate::content_model::{union_all, Leaf, LeafKind, Mark, PageContent};
use crate::context::ValidationContext;
use crate::fasthash::FastMap;
use crate::models::{Bounds, Occurrence};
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
