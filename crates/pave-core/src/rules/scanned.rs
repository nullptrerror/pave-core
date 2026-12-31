// Copyright 2026 Matias Miranda Noriega (NullPtrError)
// SPDX-License-Identifier: MPL-2.0

//! `scanned-page` (Quality): pages that show nothing but an image, as scans do. The image may be a
//! photo, and recognised text may be fine, so this asks a person to look.

use crate::collector::IssueCollector;
use crate::content_model::{Leaf, LeafKind, PageContent};
use crate::fasthash::FastMap;
use crate::models::{Bounds, Occurrence};
use crate::pdf_utils::get_dict;
use crate::render::image::{decode_inline_view, decode_xobject, inline_bytes, xobject_bytes};
use crate::rules::artifacted::{body, intersects, text};
use crate::rules::readable::is_shown;
use crate::structure_model::parse_id;
use crate::text::Glyph;
use crate::walker::DocumentReading;
use lopdf::{Document, ObjectId};
use std::sync::Arc;

/// The share of a page that its images must cover.
const COVERED: f64 = 0.8;
/// Images may lie next to and on each other, so points of the page are counted that they lie on:
/// this many in each direction.
const POINTS: usize = 25;

/// How many characters a stamp in the body of a page has at most, without blanks. If artifacts have
/// more there, they are the text of the page.
const ON_STAMPS: usize = 30;

/// Reports the pages that images cover and that show no text of the document. Text that is an
/// artifact, such as a stamp, is none, but a page that shows a lot of it is no scan.
pub fn check_scanned_pages(doc: &Document, pages: &[PageContent], collector: &mut IssueCollector) {
    let mut backgrounds = None;
    let mut blank_white = BlankWhite::default();
    for page in pages.iter().filter(|page| page.unread.is_empty()) {
        let Some(area) = page.crop_box.or(page.media_box) else {
            continue;
        };
        if !is_covered(page, area, None) {
            continue;
        }
        // Some slides mark even the title in the body as a footer. Discount a shared
        // background only for those pages. A separate scan may still cover it.
        let on_slide = || {
            let Some(id) = background_on(page, area) else {
                return false;
            };
            let counts = backgrounds.get_or_insert_with(|| background_counts(pages));
            counts.get(id).is_some_and(|n| *n > 1) && !is_covered(page, area, Some(id))
        };
        let (id, caption) = match text_on(doc, page, area, on_slide) {
            PageText::Shown => {
                collector.record_pass(&["quality"]);
                continue;
            }
            PageText::Hidden => (
                "scanned-page/hidden-text",
                "Page shows only an image; check that its hidden text says the same",
            ),
            PageText::None => {
                if blank_white.is_blank_white_page(doc, page, area) {
                    continue;
                }
                (
                    "scanned-page/no-text",
                    "Page shows only an image and has no text; check what the image shows",
                )
            }
        };
        let occurrence = Occurrence::at(Some(page.page_number), Some(area));
        collector.add_issue(id, caption, "warning", &["quality"], occurrence);
    }
}

/// Caches whether Image XObjects are blank all-white rasters, bounded by a decode budget.
#[derive(Default)]
struct BlankWhite {
    known: FastMap<ObjectId, bool>,
    bytes: usize,
    reading: Option<Arc<DocumentReading>>,
}

impl BlankWhite {
    const MOST_BYTES: usize = 1 << 27;

    fn reading(&mut self) -> &Arc<DocumentReading> {
        self.reading
            .get_or_insert_with(|| Arc::new(DocumentReading::default()))
    }

    fn is_white_image(&mut self, doc: &Document, leaf: &Leaf) -> bool {
        if let Some(id) = leaf.raw.get_str("objectId").and_then(parse_id) {
            if let Some(&cached) = self.known.get(&id) {
                return cached;
            }
            let est = xobject_bytes(doc, id);
            if est == 0 || self.bytes.saturating_add(est) > Self::MOST_BYTES {
                return false;
            }
            self.bytes = self.bytes.saturating_add(est);
            let reading = Arc::clone(self.reading());
            let white = decode_xobject(doc, id, &reading).is_some_and(|img| img.is_all_white());
            self.known.insert(id, white);
            return white;
        }
        let Some(inline) = leaf.raw.view("inlineImage") else {
            return false;
        };
        let est = inline_bytes(doc, inline);
        if est == 0 || self.bytes.saturating_add(est) > Self::MOST_BYTES {
            return false;
        }
        self.bytes = self.bytes.saturating_add(est);
        let reading = Arc::clone(self.reading());
        decode_inline_view(doc, inline, &reading).is_some_and(|img| img.is_all_white())
    }

    /// Whether every visible image covering `area` is blank all-white and the page paints no
    /// non-white vector drawings or shadings.
    fn is_blank_white_page(&mut self, doc: &Document, page: &PageContent, area: Bounds) -> bool {
        let is_white_rgb = |rgb: [f64; 3]| rgb[0] >= 0.985 && rgb[1] >= 0.985 && rgb[2] >= 0.985;
        let has_non_white_art = page.leaves.iter().any(|leaf| {
            if !is_shown(leaf) {
                return false;
            }
            match leaf.kind {
                LeafKind::Shading => true,
                LeafKind::Path => {
                    let op = leaf.operator.as_deref().unwrap_or("");
                    let filled = matches!(op, "f" | "F" | "f*" | "B" | "B*" | "b" | "b*");
                    let stroked = matches!(op, "S" | "s" | "B" | "B*" | "b" | "b*");
                    let fill_visible = filled
                        && leaf.raw.get_f64("fillAlpha").unwrap_or(1.0) > 0.01
                        && leaf
                            .raw
                            .get_rgb("fillColor")
                            .is_none_or(|c| !is_white_rgb(c));
                    let stroke_visible = stroked
                        && leaf.raw.get_f64("strokeAlpha").unwrap_or(1.0) > 0.01
                        && leaf
                            .raw
                            .get_rgb("strokeColor")
                            .is_none_or(|c| !is_white_rgb(c));
                    fill_visible || stroke_visible
                }
                LeafKind::Text | LeafKind::Image | LeafKind::Form => false,
            }
        });
        if has_non_white_art {
            return false;
        }
        let mut any_image = false;
        for (_, leaf, image) in shown_images(page) {
            if on_page(area, image) <= 0.0 {
                continue;
            }
            any_image = true;
            if !self.is_white_image(doc, leaf) {
                return false;
            }
        }
        any_image
    }
}

fn shown_images(page: &PageContent) -> impl Iterator<Item = (usize, &Leaf, Bounds)> {
    let leaves = page.leaves.iter().enumerate();
    leaves
        .filter(|(_, leaf)| leaf.kind == LeafKind::Image && is_shown(leaf))
        .filter_map(|(at, leaf)| Some((at, leaf, leaf.union()?)))
}

fn on_page(area: Bounds, image: Bounds) -> f64 {
    let across = image.right.min(area.right) - image.left.max(area.left);
    let up = image.top.min(area.top) - image.bottom.max(area.bottom);
    across.max(0.0) * up.max(0.0)
}

fn background(leaf: &Leaf) -> Option<&str> {
    let mut marks = leaf.marks.iter();
    let is_background =
        marks.any(|m| m.tag == "Artifact" && m.kind.as_deref() == Some("Background"));
    leaf.raw.get_str("objectId").filter(|_| is_background)
}

/// The first image explicitly marked as a background that covers most of the page.
fn background_on(page: &PageContent, area: Bounds) -> Option<&str> {
    let least = COVERED * area.width() * area.height();
    shown_images(page)
        .filter(|(.., image)| on_page(area, *image) >= least)
        .find_map(|(_, leaf, _)| background(leaf))
}

/// Count distinct pages, even if one paints the same image more than once.
fn background_counts(pages: &[PageContent]) -> FastMap<&str, usize> {
    let mut counts = FastMap::default();
    for page in pages.iter().filter(|page| page.unread.is_empty()) {
        let Some(area) = page.crop_box.or(page.media_box) else {
            continue;
        };
        if let Some(id) = background_on(page, area) {
            *counts.entry(id).or_default() += 1;
        }
    }
    counts
}

fn is_covered(page: &PageContent, area: Bounds, skip: Option<&str>) -> bool {
    let images =
        || shown_images(page).filter(|(_, leaf, _)| skip.is_none() || background(leaf) != skip);
    let sum: f64 = images().map(|(.., image)| on_page(area, image)).sum();
    let size = (area.right - area.left) * (area.top - area.bottom);
    if size <= 0.0 || sum < COVERED * size {
        return false;
    }
    let images = Grid::new(area, images().map(|(at, _, image)| (at, image)));
    let count = images.last.iter().flatten().flatten().count();
    count as f64 >= COVERED * (POINTS * POINTS) as f64
}

/// The last image that lies on each point of a page.
struct Grid {
    area: Bounds,
    last: [[Option<usize>; POINTS]; POINTS],
}

impl Grid {
    fn new(area: Bounds, images: impl Iterator<Item = (usize, Bounds)>) -> Self {
        let mut last = [[None; POINTS]; POINTS];
        let step = |from: f64, to: f64| (to - from) / POINTS as f64;
        for (at, image) in images {
            for (row, points) in last.iter_mut().enumerate() {
                let y = area.bottom + (row as f64 + 0.5) * step(area.bottom, area.top);
                if y < image.bottom || y > image.top {
                    continue;
                }
                for (column, point) in points.iter_mut().enumerate() {
                    let x = area.left + (column as f64 + 0.5) * step(area.left, area.right);
                    if x >= image.left && x <= image.right {
                        *point = Some(at);
                    }
                }
            }
        }
        Grid { area, last }
    }

    /// The last image on the point closest to the middle of `text`.
    fn on(&self, text: Bounds) -> Option<usize> {
        let point = |from: f64, to: f64, middle: f64| {
            let share = (middle - from) / (to - from);
            ((share * POINTS as f64).max(0.0) as usize).min(POINTS - 1)
        };
        let row = point(
            self.area.bottom,
            self.area.top,
            (text.bottom + text.top) / 2.0,
        );
        let column = point(
            self.area.left,
            self.area.right,
            (text.left + text.right) / 2.0,
        );
        self.last[row][column]
    }
}

enum PageText {
    Shown,
    Hidden,
    None,
}

fn text_on(
    doc: &Document,
    page: &PageContent,
    area: Bounds,
    on_slide: impl FnOnce() -> bool,
) -> PageText {
    let mut found = PageText::None;
    let mut has_title = false;
    let (body, mut on_artifacts) = (body(&area), 0);
    let opaque = shown_images(page).filter(|(_, leaf, _)| is_opaque(doc, leaf));
    let opaque = Grid::new(area, opaque.map(|(at, _, image)| (at, image)));
    for (at, leaf) in page.leaves.iter().enumerate() {
        if leaf.kind != LeafKind::Text || !is_shown(leaf) {
            continue;
        }
        let is_painted = !matches!(leaf.raw.get_i64("renderMode"), Some(3 | 7))
            && leaf.raw.get_f64("fillAlpha") != Some(0.0);
        for (i, bounds) in leaf.rects.iter().enumerate() {
            let glyphs = leaf.strings.get(i).unwrap_or_default();
            if glyphs.iter().all(Glyph::is_blank) {
                continue;
            }
            let is_under = |text: Bounds| opaque.on(text).is_some_and(|image| image > at);
            let is_seen = is_painted && !bounds.is_some_and(is_under);
            let is_in_body = bounds.is_none_or(|text| intersects(&text, &body));
            if leaf.artifact && is_seen && is_in_body {
                on_artifacts += glyphs.iter().filter(|glyph| !glyph.is_blank()).count();
                has_title = has_title
                    || (bounds.is_some()
                        && leaf.marks.iter().any(|mark| {
                            mark.tag == "Artifact"
                                && mark.kind.as_deref() == Some("Pagination")
                                && matches!(mark.subtype.as_deref(), Some("Header" | "Footer"))
                        })
                        && text(leaf, i).any(|s| s.contains(char::is_alphabetic)));
            }
            if is_seen && (!leaf.artifact || on_artifacts > ON_STAMPS) {
                return PageText::Shown;
            }
            if !leaf.artifact {
                found = PageText::Hidden;
            }
        }
    }
    if matches!(found, PageText::None) && has_title && on_slide() {
        return PageText::Shown;
    }
    found
}

/// Whether nothing shows through an image, as far as its dictionary and the graphics state tell.
fn is_opaque(doc: &Document, image: &Leaf) -> bool {
    let raw = &image.raw;
    let is_plain = !raw.is_true("stencil")
        && !raw.is_true("ownSoftMask")
        && raw.get_f64("fillAlpha").is_none_or(|alpha| alpha >= 1.0)
        && raw
            .get_str("blendModeName")
            .is_none_or(|mode| matches!(mode, "Normal" | "Compatible"));
    let object = raw.get_str("objectId").and_then(parse_id);
    let dict = object.and_then(|id| get_dict(doc, doc.get_object(id).ok()?));
    is_plain && dict.is_none_or(|dict| !dict.has(b"SMask") && !dict.has(b"Mask"))
}
