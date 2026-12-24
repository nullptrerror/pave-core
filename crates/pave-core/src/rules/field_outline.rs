// Copyright 2026 Matias Miranda Noriega (NullPtrError)
// SPDX-License-Identifier: MPL-2.0

//! `field-outline` (WCAG 2.2, 1.4.11): a form field that can be filled in must be recognisable by
//! something with a contrast of 3:1. That is its border or its background, or what the page has
//! drawn around it. Fields that show a text or have no look of their own are left out.

use crate::content_model::{union_all, Leaf, LeafKind, PageContent};
use crate::models::Bounds;
use crate::render::{BackdropScene, SharedImageCache, Work};
use crate::rules::contrast::{wcag_contrast_ratio, wcag_luminance};
use lopdf::Document;
use std::rc::Rc;
use std::sync::Arc;

/// The least contrast of a field with what is around it.
pub(super) const LEAST_RATIO: f64 = 3.0;
/// How far from the edges of a field a line that belongs to it can be.
const OUTSIDE: f64 = 10.0;
const INSIDE: f64 = 30.0;
/// The distance of the points that are looked at.
const STEP: f64 = 0.2;
/// The same for a second look at a field that seems to be faint. Its border can be a thin area.
const FINE_STEP: f64 = 0.04;
/// What a point without anything painted there counts for.
const POINT_WORK: usize = 8;
/// Colours with less contrast look the same.
const SAME: f64 = 1.01;
/// A field that is smaller cannot be seen.
const SMALLEST: f64 = 3.0;

/// How a field looks.
pub(super) enum Outline {
    /// The contrast of its clearest side.
    Ratio(f64),
    /// It has no look of its own, or a text shows where it is.
    None,
    /// What is painted there cannot be read, or takes too much work.
    Unknown,
}

/// The place of a field with what is looked at around it.
pub(crate) fn around(field: &Bounds) -> Bounds {
    const MARGIN: f64 = OUTSIDE + 1.0;
    let Bounds { left, bottom, .. } = *field;
    let (right, top) = (field.right + MARGIN, field.top + MARGIN);
    Bounds::new(left - MARGIN, bottom - MARGIN, right, top)
}

/// Looks at the fields of a page, in their order. Nothing if some of the page was not read.
pub(super) fn outlines(
    doc: &Document,
    page: &PageContent,
    shared_images: Arc<SharedImageCache>,
    work: Rc<Work>,
) -> Vec<Outline> {
    let area = union_all(page.fields.iter().map(around));
    // What was not read may be a box around a field.
    let Some(area) = area.filter(|_| page.unread.is_empty()) else {
        return Vec::new();
    };
    let area = [area.left, area.bottom, area.right, area.top];
    let scene = BackdropScene::of_all(doc, page, shared_images, work, area);
    let mut view = View {
        page,
        page_box: page.crop_box.or(page.media_box),
        scene,
        entries: Vec::new(),
        is_lost: false,
    };
    let outlines = page.fields.iter().map(|field| view.outline(field));
    outlines.collect()
}

struct View<'a> {
    page: &'a PageContent,
    page_box: Option<Bounds>,
    scene: BackdropScene<'a>,
    entries: Vec<u32>,
    /// Whether something that was looked at for the field cannot be read.
    is_lost: bool,
}

/// A line of points from the outside of a field to its inside.
struct Line {
    from: [f64; 2],
    to: [f64; 2],
}

impl View<'_> {
    fn outline(&mut self, field: &Bounds) -> Outline {
        if field.width() < SMALLEST || field.height() < SMALLEST {
            return Outline::None;
        }
        if self.scene.gave_up() {
            return Outline::Unknown;
        }
        // What cannot be read at another field does not count.
        self.scene.missed_paint();
        self.is_lost = false;
        let mut ratio = self.clearest_side(field, STEP);
        if ratio < LEAST_RATIO {
            let (mut own, mut is_lost) = self.own_contrast(field);
            if let Some(shape) = self.shape_in(field).filter(|_| own < LEAST_RATIO) {
                let (of_shape, is_shape_lost) = self.own_contrast(&shape);
                own = own.max(of_shape);
                is_lost |= is_shape_lost;
            }
            if own < SAME && is_lost {
                return Outline::Unknown;
            }
            if own < SAME || own < LEAST_RATIO && self.shows_text(field) {
                return Outline::None;
            }
            ratio = ratio.max(own);
        }
        if ratio < LEAST_RATIO {
            ratio = ratio.max(self.clearest_side(field, FINE_STEP));
        }
        self.misses_paint();
        if self.scene.gave_up() || self.is_lost {
            return Outline::Unknown;
        }
        Outline::Ratio(ratio)
    }

    /// Whether something that was looked at since the last call cannot be read.
    fn misses_paint(&mut self) -> bool {
        let misses_paint = self.scene.missed_paint();
        self.is_lost |= misses_paint;
        misses_paint
    }

    /// The box around what the annotations paint inside a field. The circle of a radio button can be
    /// much smaller than its place.
    fn shape_in(&self, field: &Bounds) -> Option<Bounds> {
        const MARGIN: f64 = 1.0;
        let shapes = self.page.appearances.iter();
        let shapes = shapes.filter(|leaf| matches!(leaf.kind, LeafKind::Path | LeafKind::Image));
        self.scene.add_work(self.page.appearances.len());
        let shapes = shapes.filter_map(|leaf| Some(leaf.union()?.in_order()));
        union_all(shapes.filter(|shape| {
            shape.left >= field.left - MARGIN
                && shape.right <= field.right + MARGIN
                && shape.bottom >= field.bottom - MARGIN
                && shape.top <= field.top + MARGIN
        }))
    }

    /// The contrast of the side of a box that has the most.
    fn clearest_side(&mut self, field: &Bounds, step: f64) -> f64 {
        let end = self.page.painted_len();
        let mut clearest = 1.0_f64;
        for side in sides(field) {
            let mut ratios = side.map(|line| {
                let colors = self.colors(&line, end, step);
                let light = |color: &[f64; 3]| wcag_luminance(*color);
                let darkest = colors.iter().min_by(|a, b| light(a).total_cmp(&light(b)));
                let lightest = colors.iter().max_by(|a, b| light(a).total_cmp(&light(b)));
                let both = darkest.zip(lightest);
                both.map_or(1.0, |(a, b)| wcag_contrast_ratio(*a, *b))
            });
            // A line that only crosses the side somewhere does not count.
            ratios.sort_by(f64::total_cmp);
            clearest = clearest.max(ratios[1]);
            if clearest >= LEAST_RATIO {
                break;
            }
        }
        clearest
    }

    /// The colours along a line, without the parts outside the page.
    fn colors(&mut self, line: &Line, end: usize, step: f64) -> Vec<[f64; 3]> {
        let ([x0, y0], [x1, y1]) = (line.from, line.to);
        let area = Bounds::new(x0, y0, x1, y1).in_order();
        let (scene, entries) = (&self.scene, &mut self.entries);
        scene.collect_run_entries(end, area, entries);
        let count = ((x1 - x0).abs().max((y1 - y0).abs()) / step).ceil() as usize;
        scene.add_work(count * POINT_WORK);
        let points = (0..=count).map(|n| {
            let part = n as f64 / count.max(1) as f64;
            (x0 + (x1 - x0) * part, y0 + (y1 - y0) * part)
        });
        let page_box = self.page_box.map(Bounds::in_order);
        let is_on_page = |&(x, y): &(f64, f64)| {
            page_box.is_none_or(|b| x >= b.left && x <= b.right && y >= b.bottom && y <= b.top)
        };
        let points = points.filter(is_on_page);
        points.map(|(x, y)| scene.color_at(entries, x, y)).collect()
    }

    /// The most contrast of what the annotations paint in a box with what was there before, and
    /// whether some of what they paint cannot be read.
    fn own_contrast(&mut self, field: &Bounds) -> (f64, bool) {
        let (page, all) = (self.page.leaves.len(), self.page.painted_len());
        let (mut most, mut is_lost) = (1.0_f64, false);
        self.misses_paint();
        for line in sides(field).iter().flatten() {
            let without = self.colors(line, page, STEP);
            let is_page_lost = self.misses_paint();
            let with = self.colors(line, all, STEP);
            is_lost |= self.misses_paint() && !is_page_lost;
            for (before, after) in without.iter().zip(&with) {
                most = most.max(wcag_contrast_ratio(*before, *after));
            }
        }
        (most, is_lost)
    }

    /// Whether a text is in the field, or a line of `_` below it.
    fn shows_text(&self, field: &Bounds) -> bool {
        const NEAR: f64 = 4.0;
        let inside = Bounds::new(
            field.left + 1.0,
            field.bottom + 1.0,
            field.right - 1.0,
            field.top - 1.0,
        );
        let around = Bounds::new(field.left, field.bottom - NEAR, field.right, field.top);
        let overlaps = |a: &Bounds, b: &Bounds| {
            a.left < b.right && a.right > b.left && a.bottom < b.top && a.top > b.bottom
        };
        let shows = |leaf: &Leaf, i: usize| {
            let glyphs = leaf.strings.get(i).unwrap_or_default();
            let cells = leaf.glyph_rects.get(i).unwrap_or_default();
            glyphs.iter().zip(cells).any(|(glyph, cell)| {
                let cell = cell.in_order();
                match glyph.text.as_deref() {
                    Some(text) if text.trim().is_empty() => false,
                    Some("_") => overlaps(&cell, &around),
                    _ => overlaps(&cell, &inside),
                }
            })
        };
        self.scene.add_work(self.page.painted_len());
        let texts = self.page.painted();
        let mut texts = texts.filter(|leaf| leaf.kind == LeafKind::Text);
        texts.any(|leaf| {
            (0..leaf.string_count()).any(|i| {
                let place = leaf.bounds(i).map(Bounds::in_order);
                place.is_some_and(|place| overlaps(&place, &around)) && shows(leaf, i)
            })
        })
    }
}

/// Three lines across each side of a field.
fn sides(field: &Bounds) -> [[Line; 3]; 4] {
    let Bounds {
        left,
        bottom,
        right,
        top,
    } = *field;
    let inside = INSIDE.min(field.width() / 2.0).min(field.height() / 2.0);
    let along = |from: f64, to: f64| [0.25, 0.5, 0.75].map(|part| from + (to - from) * part);
    let up = |edge: f64, sign: f64| {
        along(left, right).map(|x| Line {
            from: [x, edge + sign * OUTSIDE],
            to: [x, edge - sign * inside],
        })
    };
    let across = |edge: f64, sign: f64| {
        along(bottom, top).map(|y| Line {
            from: [edge + sign * OUTSIDE, y],
            to: [edge - sign * inside, y],
        })
    };
    [
        up(bottom, -1.0),
        up(top, 1.0),
        across(left, -1.0),
        across(right, 1.0),
    ]
}
