// Copyright 2026 Matias Miranda Noriega (NullPtrError)
// SPDX-License-Identifier: MPL-2.0

//! `link-color` (WCAG 2.2, 1.4.1): a link within a text must not differ from it only by a similar
//! colour. A contrast of 3:1 to the text around it is enough, and so is another sign: a line, a
//! border, a picture, or another font or size.
//!
//! `link-area` (Quality): the clickable areas of a link should cover its visible text.

use crate::collector::IssueCollector;
use crate::content_model::{
    each_parallel, union, union_all, Leaf, LeafKind, PageContent, IDENTITY,
};
use crate::context::ValidationContext;
use crate::fasthash::{shell_sort_by, FastMap};
use crate::models::{quoted, Bounds, Occurrence};
use crate::pdf_utils::{get_dict, get_dict_entry, get_rect_resolved, get_str, resolve};
use crate::rules::annotations::{is_type, shown_on_page};
use crate::rules::contrast::{
    effective_font_size_pt, is_checked, is_drawn_bold, is_stroked_like_filled,
    visible_intersection, wcag_contrast_ratio,
};
use crate::structure_model::{ContentRef, StructureModel};
use lopdf::{Dictionary, Document, Object};
use std::collections::BTreeMap;

const WCAG: &[&str] = &["wcag"];
const QUALITY: &[&str] = &["quality"];

/// The contrast between a link and the text around it that is enough to tell them apart
/// (WCAG technique G183).
const LEAST_RATIO: f64 = 3.0;
/// Colours that differ by less in each component look the same.
const SAME_COLOR: f64 = 0.1;
/// How far apart, in font sizes, the characters of a text are at most.
const WIDEST_GAP: f64 = 1.0;
/// So many dots in a row lead from an entry of a table of contents to its page number.
const LEADER: usize = 4;
/// How many characters next to a link are looked at.
const NEAR: usize = 48;
/// How many characters the lines of the links of a page may have.
const MOST_CELLS: usize = 500_000;
/// How many characters and shapes are compared with links, for each page.
const MOST_WORK: usize = 20_000_000;

/// A link annotation.
struct Link<'d> {
    /// Where it can be clicked.
    areas: Vec<Bounds>,
    rect: Bounds,
    has_border: bool,
    /// Whether the link carries a custom `/AP` appearance stream that may paint a border or box.
    has_appearance: bool,
    /// The text string of the web address that it leads to.
    address: Option<&'d Object>,
    element: Option<usize>,
    /// Whether it is an entry of a table of contents.
    is_entry: bool,
    /// Nearest enclosing `L` element when this link sits inside a list item (`LI`).
    list: Option<usize>,
}

/// Check the colour and clickable areas of text links using the same annotations.
pub fn check_link_colors(
    ctx: &ValidationContext,
    model: &StructureModel,
    pages: &[PageContent],
    collector: &mut IssueCollector,
) {
    let linked: Vec<(&PageContent, Vec<Link<'_>>)> = pages
        .iter()
        .filter_map(|page| Some((page, links_of(ctx, model, page)?)))
        .collect();
    let threads = std::thread::available_parallelism().map_or(1, usize::from);
    let threads = threads.min(8).min(linked.len());
    let weights: Vec<usize> = linked.iter().map(|(page, _)| page.leaves.len()).collect();
    let judged = each_parallel(linked.len(), threads, &weights, usize::MAX, &|index| {
        let (page, links) = &linked[index];
        PageLinks::new(page, links).judge()
    });
    for ((page, links), judged) in linked.iter().zip(judged) {
        check_areas(model, page, links, collector);
        for (link, verdict) in links.iter().zip(judged) {
            match verdict {
                Verdict::None => {}
                Verdict::Clear => collector.record_pass_of("link-color", WCAG),
                Verdict::OnlyColor { ratio, text } => {
                    let place = Occurrence::at(Some(page.page_number), Some(link.rect));
                    let place = match link.element {
                        Some(element) => place.in_element(element),
                        None => place,
                    };
                    collector.add_issue(
                        "link-color/similar",
                        "Link differs from the text around it only by a similar colour",
                        "failed",
                        WCAG,
                        place.about(format!(
                            "Contrast ratio {ratio:.2}:1 to the text around it (minimum {LEAST_RATIO:.1}:1): {}",
                            quoted(&text)
                        )),
                    );
                }
                Verdict::UnstyledInList { text } => {
                    let place = Occurrence::at(Some(page.page_number), Some(link.rect));
                    let place = match link.element {
                        Some(element) => place.in_element(element),
                        None => place,
                    };
                    collector.add_issue(
                        "link-color/unstyled",
                        "Link has no visual cue distinguishing it from surrounding text",
                        "warning",
                        QUALITY,
                        place.about(format!(
                            "No colour, underline, border or style distinguishes {} from plain text, unlike other links in the same list",
                            quoted(&text)
                        )),
                    );
                }
                Verdict::UnstyledInline { text } => {
                    let place = Occurrence::at(Some(page.page_number), Some(link.rect));
                    let place = match link.element {
                        Some(element) => place.in_element(element),
                        None => place,
                    };
                    collector.add_issue(
                        "link-color/unstyled",
                        "Link has no visual cue distinguishing it from surrounding text",
                        "warning",
                        QUALITY,
                        place.about(format!(
                            "No colour, underline, border or style distinguishes external link {} from adjacent plain text",
                            quoted(&text)
                        )),
                    );
                }
            }
        }
    }
}

/// Several annotations can make one link, including one per line of a wrapped address.
fn check_areas(
    model: &StructureModel,
    page: &PageContent,
    links: &[Link],
    collector: &mut IssueCollector,
) {
    let mut by_element: BTreeMap<usize, Vec<&Bounds>> = BTreeMap::new();
    let mut remaining = MOST_CELLS;
    for link in links {
        let Some(index) = link.element else { continue };
        if !link.is_entry && model.elements[index].mapped == "Link" {
            if link.areas.len() > remaining {
                return;
            }
            remaining -= link.areas.len();
            by_element.entry(index).or_default().extend(&link.areas);
        }
    }
    let mut work = MOST_WORK;
    for (index, areas) in by_element {
        let mut coverage = Coverage::default();
        if coverage
            .read(model, page, index, &areas, &mut work)
            .is_none()
        {
            break;
        }
        // A stray letter at an edge is weak evidence. Require text on both sides.
        if coverage.covered >= 2 && coverage.missed >= 3 {
            collector.add_issue(
                "link-area/partial",
                "Some text in the Link tag falls outside its clickable area",
                "warning",
                &["quality"],
                Occurrence::at(Some(page.page_number), coverage.bounds).in_element(index),
            );
        }
    }
}

/// Letters and digits inside and outside the clickable areas of one Link on one page.
#[derive(Default)]
struct Coverage {
    covered: usize,
    missed: usize,
    bounds: Option<Bounds>,
}

impl Coverage {
    /// Look up the tagged text directly. A line with no annotation can be outside
    /// the bands read for the colour check. Stop on reaching the page's work limit.
    fn read(
        &mut self,
        model: &StructureModel,
        page: &PageContent,
        index: usize,
        areas: &[&Bounds],
        work: &mut usize,
    ) -> Option<()> {
        let mut open = vec![index];
        while let Some(at) = open.pop() {
            let element = &model.elements[at];
            *work = work.checked_sub(element.kids.len() + 1)?;
            open.extend(
                element
                    .children
                    .iter()
                    .filter(|&&kid| model.elements[kid].mapped != "Link"),
            );
            for content in &element.content {
                let ContentRef::Mcid {
                    page: Some(number),
                    stream,
                    mcid,
                    ..
                } = *content
                else {
                    continue;
                };
                if number != page.page_number {
                    continue;
                }
                let Some(leaves) = page.sequence_leaves(stream, mcid) else {
                    continue;
                };
                *work = work.checked_sub(leaves.len())?;
                for &leaf in leaves {
                    self.count(
                        &page.leaves[leaf],
                        page.crop_box.or(page.media_box),
                        areas,
                        work,
                    )?;
                }
            }
        }
        Some(())
    }

    fn count(
        &mut self,
        leaf: &Leaf,
        page_box: Option<Bounds>,
        areas: &[&Bounds],
        work: &mut usize,
    ) -> Option<()> {
        if leaf.artifact
            || !is_checked(leaf)
            || leaf.raw.get_i64("renderMode") == Some(7)
            || leaf.raw.get_f64("fillAlpha") == Some(0.0)
        {
            return Some(());
        }
        let clip = leaf.raw.get_rect("clipBounds");
        *work = work.checked_sub(leaf.string_count())?;
        for (glyphs, boxes) in leaf.strings.iter().zip(leaf.glyph_rects.iter()) {
            let (Some(glyphs), Some(boxes)) = (glyphs, boxes) else {
                continue;
            };
            *work = work.checked_sub(areas.len().checked_mul(glyphs.len())?)?;
            for (glyph, cell) in glyphs.iter().zip(boxes) {
                if !cell.is_finite() || !Kind::of(glyph.text.as_deref(), glyph.nul).is_word() {
                    continue;
                }
                let Some(cell) = visible_intersection(*cell, page_box, clip) else {
                    continue;
                };
                let x = (cell.left + cell.right) / 2.0;
                let y = (cell.bottom + cell.top) / 2.0;
                // Allow one point for rounding and small differences in font metrics.
                if areas.iter().any(|a| {
                    a.left - 1.0 <= x
                        && x <= a.right + 1.0
                        && a.bottom - 1.0 <= y
                        && y <= a.top + 1.0
                }) {
                    self.covered += 1;
                } else {
                    self.missed += 1;
                    self.bounds = union(self.bounds, cell);
                }
            }
        }
        Some(())
    }
}

/// The link annotations that `page` shows, each with its box.
fn shown_links<'d>(
    ctx: &ValidationContext<'d>,
    page: &PageContent,
) -> Vec<(&'d Dictionary, Bounds)> {
    let doc = ctx.doc;
    let Some(&page_id) = ctx.pages.get(&page.page_number) else {
        return Vec::new();
    };
    let dict = (doc.get_object(page_id).ok()).and_then(|page| get_dict(doc, page));
    let annotations = dict.map_or(&[][..], |dict| ctx.page_annotations(dict));
    let links = annotations.iter().filter_map(|item| {
        let link = get_dict(doc, item)?;
        if !is_type(doc, link, b"Link") || !shown_on_page(ctx, link, page_id) {
            return None;
        }
        let rect = get_dict_entry(doc, link, b"Rect").and_then(|r| get_rect_resolved(doc, r))?;
        let rect = Bounds::new(rect[0], rect[1], rect[2], rect[3]).in_order();
        Some((link, rect))
    });
    links.collect()
}

/// Where links of `page` can be clicked.
pub(super) fn link_areas(ctx: &ValidationContext, page: &PageContent) -> Vec<Bounds> {
    let links = shown_links(ctx, page).into_iter();
    links
        .flat_map(|(link, rect)| areas(ctx.doc, link, rect))
        .collect()
}

/// The links that `page` shows, if there are any.
fn links_of<'d>(
    ctx: &ValidationContext<'d>,
    model: &StructureModel,
    page: &PageContent,
) -> Option<Vec<Link<'d>>> {
    let doc = ctx.doc;
    let links = shown_links(ctx, page).into_iter().map(|(link, rect)| {
        let key = get_dict_entry(doc, link, b"StructParent").and_then(|key| key.as_i64().ok());
        let node = key.and_then(|key| model.node(ctx.parent_tree_get(key)?));
        let element = node.and_then(|node| node.index);
        let is_entry = element.is_some_and(|element| {
            let mut around = std::iter::once(element).chain(model.ancestors(element));
            around.any(|e| matches!(model.elements[e].mapped.as_str(), "TOC" | "TOCI" | "Index"))
        });
        let action = get_dict_entry(doc, link, b"A").and_then(|action| get_dict(doc, action));
        let address = action.and_then(|action| get_dict_entry(doc, action, b"URI"));
        let list = if is_entry || address.is_none() {
            None
        } else {
            element.and_then(|element| {
                let mut in_li = false;
                for ancestor in model.ancestors(element) {
                    match model.elements[ancestor].mapped.as_str() {
                        "LI" => in_li = true,
                        "L" => return in_li.then_some(ancestor),
                        "Table" | "TOC" | "TOCI" | "Index" => return None,
                        _ => {}
                    }
                }
                None
            })
        };
        Link {
            areas: areas(doc, link, rect),
            rect,
            has_border: has_border(doc, link),
            has_appearance: get_dict_entry(doc, link, b"AP").is_some(),
            address,
            element,
            is_entry,
            list,
        }
    });
    let links: Vec<Link<'d>> = links.collect();
    (!links.is_empty()).then_some(links)
}

/// Areas that are read of a link. It has one for each line of its text.
const MAX_AREAS: usize = 1000;

#[test]
fn incomplete_quads_do_not_cut_off_part_of_a_link() {
    let doc = Document::new();
    let rect = Bounds::new(0., 0., 100., 12.);
    let mut link = Dictionary::new();
    let quad = [0, 0, 40, 0, 40, 12, 0, 12].map(Object::Integer);
    let rest = [40, 0, 100, 0, 100, 12, 40, 12].map(Object::Integer);
    let mut points = quad.to_vec();
    points.extend(rest.clone());
    link.set("QuadPoints", Object::Array(points.clone()));
    assert_eq!(areas(&doc, &link, rect).len(), 2);
    points[8] = Object::Null;
    link.set("QuadPoints", Object::Array(points));
    assert!(matches!(areas(&doc, &link, rect).as_slice(), [area] if area.width() == 100.));
    let mut many = quad
        .iter()
        .cloned()
        .cycle()
        .take(8 * MAX_AREAS)
        .collect::<Vec<_>>();
    many.extend(rest);
    link.set("QuadPoints", Object::Array(many));
    assert!(matches!(areas(&doc, &link, rect).as_slice(), [area] if area.width() == 100.));
}

/// Where a link can be clicked: its `/QuadPoints` if they are all in its rectangle, or else that
/// (ISO 32000-1, Table 173).
fn areas(doc: &Document, link: &Dictionary, rect: Bounds) -> Vec<Bounds> {
    const TOLERANCE: f64 = 1.0;
    let points = get_dict_entry(doc, link, b"QuadPoints").and_then(|p| p.as_array().ok());
    // A partial list would make the end of a correctly wrapped link look inactive.
    let Some(points) = points.filter(|p| p.len() <= 8 * MAX_AREAS && p.len() % 8 == 0) else {
        return vec![rect];
    };
    let Some(points) = points
        .iter()
        .map(|p| number(doc, p))
        .collect::<Option<Vec<_>>>()
    else {
        return vec![rect];
    };
    let (corners, _) = points.as_chunks::<2>();
    let quads = corners.as_chunks::<4>().0.iter();
    let quads: Vec<Bounds> = quads
        .filter_map(|quad| union_all(quad.map(|[x, y]| Bounds::new(x, y, x, y))))
        .collect();
    let is_inside = |quad: &Bounds| {
        quad.left >= rect.left - TOLERANCE
            && quad.right <= rect.right + TOLERANCE
            && quad.bottom >= rect.bottom - TOLERANCE
            && quad.top <= rect.top + TOLERANCE
    };
    if quads.is_empty() || !quads.iter().all(is_inside) {
        return vec![rect];
    }
    quads
}

fn number(doc: &Document, object: &Object) -> Option<f64> {
    resolve(doc, object)?.as_float().ok()
}

/// Whether a viewer draws a border around or under a link (ISO 32000-1, 12.5.4). It is black
/// unless `/C` says otherwise.
fn has_border(doc: &Document, link: &Dictionary) -> bool {
    // The appearance stands for it.
    if get_dict_entry(doc, link, b"AP").is_some() {
        return false;
    }
    let style = get_dict_entry(doc, link, b"BS").and_then(|style| get_dict(doc, style));
    let width = match style {
        Some(style) => get_dict_entry(doc, style, b"W").and_then(|w| number(doc, w)),
        None => get_dict_entry(doc, link, b"Border")
            .and_then(|border| border.as_array().ok()?.get(2))
            .and_then(|width| number(doc, width)),
    };
    let color = get_dict_entry(doc, link, b"C").and_then(|color| color.as_array().ok());
    let is_seen = color.is_none_or(|color| {
        let is_paper = |part: &Object| number(doc, part).is_some_and(|part| part >= 0.99);
        !(color.is_empty() || color.len() != 4 && color.iter().all(is_paper))
    });
    width.unwrap_or(1.0) > 0.0 && is_seen
}

enum Verdict {
    /// The link is not within a text, has its colour, or it is not known how it looks.
    None,
    Clear,
    OnlyColor {
        ratio: f64,
        text: String,
    },
    UnstyledInList {
        text: String,
    },
    UnstyledInline {
        text: String,
    },
}

/// Visual summary of a link inside an `<L>` list for sibling consistency checks.
struct ListLinkSummary {
    number: usize,
    look: Look,
    color: [f64; 3],
    has_cue_shape: bool,
    matches_neighbor: bool,
    is_addr: bool,
    text: String,
}

#[derive(Clone, Copy, PartialEq)]
enum Kind {
    Blank,
    Letter,
    Digit,
    Comma,
    Dot,
    Other,
}

impl Kind {
    fn of(text: Option<&str>, nul: bool) -> Self {
        let Some(text) = text.filter(|_| !nul) else {
            return if nul { Kind::Blank } else { Kind::Other };
        };
        let mut chars = text.chars().filter(|c| *c != '\0' && !c.is_whitespace());
        match chars.next() {
            None => Kind::Blank,
            Some(c) if c.is_alphabetic() => Kind::Letter,
            Some(c) if c.is_numeric() => Kind::Digit,
            Some('.' | '\u{2026}' | '\u{b7}' | '_') => Kind::Dot,
            Some(',' | '\u{3001}') => Kind::Comma,
            Some(_) => Kind::Other,
        }
    }

    fn is_word(self) -> bool {
        matches!(self, Kind::Letter | Kind::Digit)
    }
}

/// A character of the page.
struct Cell {
    /// Its box, turned so that its line goes to the right.
    cell: Bounds,
    middle: [f64; 2],
    kind: Kind,
    leaf: usize,
    string: u32,
    glyph: u32,
    /// The link that it is in.
    link: Option<u32>,
}

/// How a text looks.
#[derive(Clone)]
struct Look {
    color: Option<[f64; 3]>,
    font: String,
    points: f64,
    slant: f64,
    is_drawn_bold: bool,
}

impl Look {
    fn of(leaf: &Leaf) -> Self {
        let raw = &leaf.raw;
        let is_opaque = |key| raw.get_f64(key).unwrap_or(1.0) >= 0.99;
        let is_plain = !raw.is_true("lostFill")
            && raw.is_null("fillPattern")
            && is_opaque("ownFillAlpha")
            && is_opaque("fillAlpha")
            && match raw.get_i64("renderMode").unwrap_or(0) {
                0 | 4 => true,
                2 | 6 => is_stroked_like_filled(leaf),
                _ => false,
            };
        let names = ["baseFontName", "descendantBaseFontName", "fontName"];
        let name = names.iter().find_map(|key| leaf.font[*key].as_str());
        let name = name.or(leaf.font_object.as_deref()).unwrap_or_default();
        let points = effective_font_size_pt(leaf);
        let [a, b, c, d] = direction(leaf);
        let sizes = a.hypot(b) * c.hypot(d);
        Self {
            color: raw.get_rgb("fillColor").filter(|_| is_plain),
            // `ABCDEF+` stands before the name of a font that is a subset.
            font: match name.split_once('+') {
                Some((tag, name)) if tag.len() == 6 => name.to_string(),
                _ => name.to_string(),
            },
            points,
            slant: if sizes > 0.0 {
                (a * c + b * d) / sizes
            } else {
                0.0
            },
            is_drawn_bold: is_drawn_bold(leaf, points),
        }
    }

    /// Whether two texts look the same but for their colour.
    fn is_like(&self, other: &Self) -> bool {
        self.font == other.font
            && self.is_drawn_bold == other.is_drawn_bold
            && (self.points - other.points).abs() <= 0.06 * self.points.max(other.points)
            && (self.slant - other.slant).abs() < 0.05
    }
}

/// Where the axes of a text point to on the page.
fn direction(leaf: &Leaf) -> [f64; 4] {
    if let Some(t) = &leaf.text_transform {
        return t.dir;
    }
    let ctm = leaf.raw.get_mat("ctm").unwrap_or(IDENTITY);
    let tm = leaf.raw.get_mat("textMatrix").unwrap_or(IDENTITY);
    [
        ctm[0] * tm[0] + ctm[2] * tm[1],
        ctm[1] * tm[0] + ctm[3] * tm[1],
        ctm[0] * tm[2] + ctm[2] * tm[3],
        ctm[1] * tm[2] + ctm[3] * tm[3],
    ]
}

/// How many quarter turns the lines of a text are turned to the left, if they are upright or level.
fn turns(leaf: &Leaf) -> Option<usize> {
    const LEVEL: f64 = 0.02;
    let [x, y, ..] = direction(leaf);
    let length = x.hypot(y);
    if y.abs() <= LEVEL * length {
        Some(if x > 0.0 { 0 } else { 2 })
    } else if x.abs() <= LEVEL * length {
        Some(if y > 0.0 { 1 } else { 3 })
    } else {
        None
    }
}

/// A box of the page after so many quarter turns to the right.
fn turned(b: Bounds, turns: usize) -> Bounds {
    match turns {
        0 => b,
        1 => Bounds::new(b.bottom, -b.right, b.top, -b.left),
        2 => Bounds::new(-b.right, -b.top, -b.left, -b.bottom),
        _ => Bounds::new(-b.top, b.left, -b.bottom, b.right),
    }
}

/// What is painted without being text.
struct Shape {
    area: Bounds,
    /// Whether it may be many shapes that are in different places.
    is_vague: bool,
}

struct PageLinks<'a> {
    page: &'a PageContent,
    links: &'a [Link<'a>],
    /// The characters whose lines are turned so many times, by the height of their middle.
    cells: [Vec<Cell>; 4],
    /// The characters in each link.
    inside: Vec<Vec<(usize, usize)>>,
    looks: FastMap<usize, Look>,
    shapes: Option<Vec<Shape>>,
    work: usize,
}

impl<'a> PageLinks<'a> {
    fn new(page: &'a PageContent, links: &'a [Link<'a>]) -> Self {
        let mut on_page = Self {
            page,
            links,
            cells: Default::default(),
            inside: links.iter().map(|_| Vec::new()).collect(),
            looks: FastMap::default(),
            shapes: None,
            work: 0,
        };
        on_page.read_cells();
        on_page.find_links();
        on_page
    }

    /// Reads the characters in the lines that have links.
    fn read_cells(&mut self) {
        let bands: [Vec<(f64, f64)>; 4] = std::array::from_fn(|turns| {
            let areas = self.links.iter().flat_map(|link| &link.areas);
            let mut all: Vec<(f64, f64)> = areas
                .map(|area| turned(*area, turns))
                .map(|area| (area.bottom, area.top))
                .collect();
            shell_sort_by(&mut all, |a, b| a.0.total_cmp(&b.0));
            let mut bands: Vec<(f64, f64)> = Vec::new();
            for (bottom, top) in all {
                match bands.last_mut() {
                    Some(last) if bottom <= last.1 => last.1 = last.1.max(top),
                    _ => bands.push((bottom, top)),
                }
            }
            bands
        });
        let mut count = 0;
        for (index, leaf) in self.page.painted().enumerate() {
            if leaf.artifact || !is_checked(leaf) {
                continue;
            }
            let Some(turns) = turns(leaf) else { continue };
            for string in 0..leaf.rects.len() {
                let Some(area) = leaf.bounds(string) else {
                    continue;
                };
                let area = turned(area.in_order(), turns);
                let next = bands[turns].partition_point(|(_, top)| *top < area.bottom);
                if !matches!(bands[turns].get(next), Some((bottom, _)) if *bottom <= area.top) {
                    continue;
                }
                let (Some(glyphs), Some(boxes)) =
                    (leaf.strings.get(string), leaf.glyph_rects.get(string))
                else {
                    continue;
                };
                count += glyphs.len();
                if count > MOST_CELLS {
                    self.cells = Default::default();
                    return;
                }
                for (glyph, (what, cell)) in glyphs.iter().zip(boxes).enumerate() {
                    let cell = turned(cell.in_order(), turns);
                    if !cell.is_finite() {
                        continue;
                    }
                    self.cells[turns].push(Cell {
                        cell,
                        middle: [
                            (cell.left + cell.right) / 2.0,
                            (cell.bottom + cell.top) / 2.0,
                        ],
                        kind: Kind::of(what.text.as_deref(), what.nul),
                        leaf: index,
                        string: string as u32,
                        glyph: glyph as u32,
                        link: None,
                    });
                }
            }
        }
        for cells in &mut self.cells {
            cells.sort_by(|a, b| a.middle[1].total_cmp(&b.middle[1]));
        }
    }

    /// The characters whose middle is between two heights.
    fn between(cells: &[Cell], bottom: f64, top: f64) -> std::ops::Range<usize> {
        let start = cells.partition_point(|c| c.middle[1] < bottom);
        let end = cells.partition_point(|c| c.middle[1] <= top);
        start..end.max(start)
    }

    fn find_links(&mut self) {
        for (number, link) in self.links.iter().enumerate() {
            for area in &link.areas {
                for turns in 0..4 {
                    let area = turned(*area, turns);
                    let cells = &mut self.cells[turns];
                    let range = Self::between(cells, area.bottom, area.top);
                    self.work += range.len();
                    if self.work > MOST_WORK {
                        return;
                    }
                    for index in range {
                        let cell = &mut cells[index];
                        let x = cell.middle[0];
                        if cell.link.is_none() && x >= area.left && x <= area.right {
                            cell.link = Some(number as u32);
                            self.inside[number].push((turns, index));
                        }
                    }
                }
            }
        }
    }

    fn judge(mut self) -> Vec<Verdict> {
        let count = self.links.len();
        let mut by_list: FastMap<usize, Vec<usize>> = FastMap::default();
        for (i, link) in self.links.iter().enumerate() {
            if let Some(list) = link.list {
                by_list.entry(list).or_default().push(i);
            }
        }
        let mut list_summaries: FastMap<usize, Vec<ListLinkSummary>> = FastMap::default();
        let mut verdicts = Vec::with_capacity(count);
        let mut uri_has_literal_addr: FastMap<String, bool> = FastMap::default();
        let mut elem_has_literal_addr: FastMap<usize, bool> = FastMap::default();
        let mut inline_candidates: Vec<(usize, String)> = Vec::new();
        for number in 0..count {
            let list = self.links[number].list.filter(|l| by_list[l].len() >= 3);
            let (verdict, summary, is_literal_addr) = self.judge_link(number, list.is_some());
            if is_literal_addr {
                if let Some(uri) = self.links[number].address.and_then(get_str) {
                    uri_has_literal_addr.insert(uri.to_lowercase(), true);
                }
                if let Some(elem) = self.links[number].element {
                    elem_has_literal_addr.insert(elem, true);
                }
            }
            if let (Some(list), Some(summary)) = (list, summary) {
                list_summaries.entry(list).or_default().push(summary);
            }
            match verdict {
                Some(Verdict::UnstyledInline { text }) => {
                    inline_candidates.push((number, text));
                    verdicts.push(Verdict::None);
                }
                Some(v) => verdicts.push(v),
                None => verdicts.push(Verdict::None),
            }
        }
        let mut reported_inline_elems: crate::fasthash::FastSet<usize> = Default::default();
        for (number, text) in inline_candidates {
            let link = &self.links[number];
            let uri_is_literal = link
                .address
                .and_then(get_str)
                .is_some_and(|u| uri_has_literal_addr.contains_key(&u.to_lowercase()));
            let elem_is_literal = link
                .element
                .is_some_and(|e| elem_has_literal_addr.contains_key(&e));
            if uri_is_literal || elem_is_literal {
                continue;
            }
            if let Some(elem) = link.element {
                if !reported_inline_elems.insert(elem) {
                    continue;
                }
            }
            verdicts[number] = Verdict::UnstyledInline { text };
        }
        for summaries in list_summaries.values() {
            if summaries.len() < 3 {
                continue;
            }
            for cand in summaries {
                if !matches!(verdicts[cand.number], Verdict::None)
                    || cand.has_cue_shape
                    || cand.is_addr
                    || !cand.matches_neighbor
                {
                    continue;
                }
                let mut styled = 0usize;
                let mut plain = 0usize;
                for other in summaries {
                    if (other.look.points - cand.look.points).abs()
                        > 0.10 * other.look.points.max(cand.look.points)
                    {
                        continue;
                    }
                    let is_styled = other.has_cue_shape
                        || !is_same(other.color, cand.color)
                        || !other.look.is_like(&cand.look);
                    if is_styled {
                        styled += 1;
                    } else {
                        plain += 1;
                    }
                }
                if styled >= 2 && styled > plain {
                    verdicts[cand.number] = Verdict::UnstyledInList {
                        text: cand.text.clone(),
                    };
                }
            }
        }
        verdicts
    }

    fn look(&mut self, leaf: usize) -> Look {
        let page = self.page;
        let look = self.looks.entry(leaf);
        look.or_insert_with(|| Look::of(page.painted_at(leaf)))
            .clone()
    }

    fn judge_link(
        &mut self,
        number: usize,
        need_summary: bool,
    ) -> (Option<Verdict>, Option<ListLinkSummary>, bool) {
        let link = &self.links[number];
        let inside = std::mem::take(&mut self.inside[number]);
        let Some(&(turns, _)) = inside.first() else {
            return (None, None, false);
        };
        if link.is_entry || self.work > MOST_WORK || inside.iter().any(|(t, _)| *t != turns) {
            return (None, None, false);
        }
        let mut inside: Vec<usize> = inside.into_iter().map(|(_, index)| index).collect();
        // From the first line to the last.
        inside.sort_unstable();
        inside.reverse();
        let mut lines: Vec<Vec<usize>> = Vec::new();
        for index in inside {
            let cells = &self.cells[turns];
            match lines.last_mut() {
                Some(line) if cells[index].middle[1] >= cells[line[0]].cell.bottom => {
                    line.push(index)
                }
                _ => lines.push(vec![index]),
            }
        }

        let mut color = None;
        let mut first_look: Option<Look> = None;
        let mut text = String::new();
        let (mut nearest, mut has_sign) = (None, link.has_border);
        let mut has_cue_shape = link.has_border || link.has_appearance;
        let mut saw_neighbor = false;
        let mut all_neighbors_match = true;
        let mut same_color_prose = false;
        for line in &mut lines {
            let cells = &self.cells[turns];
            shell_sort_by(line, |a, b| {
                cells[*a].middle[0]
                    .total_cmp(&cells[*b].middle[0])
                    .then_with(|| a.cmp(b))
            });
            let start = text.len();
            self.write_text(turns, line, &mut text);
            let words: Vec<usize> = line
                .iter()
                .copied()
                .filter(|index| self.cells[turns][*index].kind.is_word())
                .collect();
            let (Some(&first), Some(&last)) = (words.first(), words.last()) else {
                continue;
            };
            let mut leaf = None;
            for index in &words {
                let next = self.cells[turns][*index].leaf;
                if leaf.replace(next) == Some(next) {
                    continue;
                }
                // The area of the link has other text too if there are several colours.
                let look = self.look(next);
                let Some(own) = look.color else {
                    return (None, None, false);
                };
                if first_look.is_none() {
                    first_look = Some(look);
                }
                if !is_same(*color.get_or_insert(own), own) {
                    return (None, None, false);
                }
            }
            let Some(near) = self.near(turns, number as u32, line) else {
                return (None, None, false);
            };
            let is_external = link.address.is_some();
            let line_has_shape = if need_summary || is_external {
                let s = self.has_shape(turns, line, &near);
                has_cue_shape |= s;
                for (side, end) in near.iter().zip([first, last]) {
                    let own = self.look(self.cells[turns][end].leaf);
                    for &leaf in &side.leaves {
                        saw_neighbor = true;
                        let other = self.look(leaf);
                        match (own.color, other.color) {
                            (Some(a), Some(b)) if is_same(a, b) && own.is_like(&other) => {}
                            _ => all_neighbors_match = false,
                        }
                    }
                }
                Some(s)
            } else {
                None
            };
            if !near.iter().any(|side| side.is_text) {
                continue;
            }
            // The numbers of the pages in an entry of an index, such as `Links, 12, 15`.
            if near[0].is_after_comma && !near[1].is_text && is_number(&text[start..]) {
                return (None, None, false);
            }
            for (side, end) in near.iter().zip([first, last]) {
                let own = self.look(self.cells[turns][end].leaf);
                for &leaf in &side.leaves {
                    let other = self.look(leaf);
                    let (Some(a), Some(b)) = (own.color, other.color) else {
                        return (None, None, false);
                    };
                    if is_same(a, b) {
                        same_color_prose = true;
                        break;
                    }
                    let ratio = wcag_contrast_ratio(a, b);
                    nearest = Some(nearest.map_or(ratio, |nearest: f64| nearest.max(ratio)));
                    has_sign |= !own.is_like(&other);
                }
            }
            if !same_color_prose {
                has_sign = has_sign
                    || line_has_shape.unwrap_or_else(|| self.has_shape(turns, line, &near));
            }
        }
        let is_addr = is_address(&text, self.links[number].address);
        let summary = if need_summary {
            first_look.zip(color).map(|(look, color)| ListLinkSummary {
                number,
                look,
                color,
                has_cue_shape,
                matches_neighbor: saw_neighbor && all_neighbors_match,
                is_addr,
                text: text.clone(),
            })
        } else {
            None
        };
        let is_inline_unstyled = link.address.is_some()
            && !need_summary
            && !has_cue_shape
            && !is_addr
            && lines.len() <= 3
            && saw_neighbor
            && all_neighbors_match
            && is_substantive_link_text(&text)
            && !looks_like_domain(&text);
        if same_color_prose {
            if is_inline_unstyled {
                return (Some(Verdict::UnstyledInline { text }), summary, is_addr);
            }
            return (None, summary, is_addr);
        }
        // Also check external URI links whose only same-line neighbor is non-letter text (e.g. a
        // section number like "3.4" right beside an unstyled heading link).
        if is_inline_unstyled && nearest.is_none() {
            return (Some(Verdict::UnstyledInline { text }), summary, is_addr);
        }
        let Some(ratio) = nearest else {
            return (None, summary, is_addr);
        };
        let is_clear = has_sign || ratio + 1e-4 >= LEAST_RATIO || is_addr;
        let verdict = if is_clear {
            Verdict::Clear
        } else {
            Verdict::OnlyColor { ratio, text }
        };
        (Some(verdict), summary, is_addr)
    }

    /// Adds the text of a line to `text`.
    fn write_text(&self, turns: usize, line: &[usize], text: &mut String) {
        const LONGEST: usize = 1_000;
        if !text.is_empty() {
            text.push(' ');
        }
        let mut end: Option<f64> = None;
        for index in line {
            let Cell { cell, .. } = self.cells[turns][*index];
            let Cell {
                leaf,
                string,
                glyph,
                ..
            } = self.cells[turns][*index];
            if text.len() > LONGEST {
                return;
            }
            if end.is_some_and(|end| cell.left - end > 0.15 * (cell.top - cell.bottom)) {
                text.push(' ');
            }
            end = Some(cell.right);
            let glyphs = self.page.painted_at(leaf).strings.get(string as usize);
            let glyph = glyphs.and_then(|glyphs| glyphs.get(glyph as usize));
            text.push_str(
                glyph
                    .and_then(|glyph| glyph.text.as_deref())
                    .unwrap_or("\u{fffd}"),
            );
        }
    }

    /// The text before and after a line of a link. `None` if the line is an entry of a table of
    /// contents.
    fn near(&mut self, turns: usize, link: u32, line: &[usize]) -> Option<[Side; 2]> {
        let cells = &self.cells[turns];
        let whole = union_all(line.iter().map(|index| cells[*index].cell))?;
        let range = Self::between(cells, whole.bottom, whole.top);
        self.work += range.len();
        let mut around: Vec<&Cell> = cells[range]
            .iter()
            .filter(|c| c.link != Some(link) && c.kind != Kind::Blank)
            .collect();
        shell_sort_by(&mut around, |a, b| {
            a.middle[0]
                .total_cmp(&b.middle[0])
                .then_with(|| a.leaf.cmp(&b.leaf))
                .then_with(|| a.string.cmp(&b.string))
                .then_with(|| a.glyph.cmp(&b.glyph))
        });
        let gap = WIDEST_GAP * (whole.top - whole.bottom);
        let middle = (whole.left + whole.right) / 2.0;
        let split = around.partition_point(|c| c.middle[0] < middle);
        let before = Side::read(around[..split].iter().rev(), |c| whole.left - c.right, gap);
        let after = Side::read(around[split..].iter(), |c| c.left - whole.right, gap);
        Some([before?, after?])
    }

    /// Whether something is painted at a line of a link and not at the text next to it as well: a
    /// line under it, a box around it, or a picture beside it.
    fn has_shape(&mut self, turns: usize, line: &[usize], near: &[Side; 2]) -> bool {
        let page = self.page;
        let shapes = self.shapes.get_or_insert_with(|| shapes_of(page));
        self.work += shapes.len();
        let cells = &self.cells[turns];
        let Some(own) = union_all(line.iter().map(|index| cells[*index].cell)) else {
            return true;
        };
        let height = own.top - own.bottom;
        shapes.iter().any(|shape| {
            let area = turned(shape.area, turns);
            let is_at_link = area.right >= own.left - 0.5 * height
                && area.left <= own.right + 0.5 * height
                && area.top >= own.bottom - 0.25 * height
                && area.bottom <= own.top + 0.25 * height;
            let is_at_text = near.iter().filter_map(|side| side.next).all(|next| {
                area.left <= next.right.min(own.left) && area.right >= next.left.max(own.right)
            });
            let is_unknown = shape.is_vague && area.top - area.bottom > height;
            is_at_link && (!is_at_text || is_unknown)
        })
    }
}

/// The text on one side of a line of a link.
struct Side {
    /// Whether it has a word.
    is_text: bool,
    /// Whether the nearest character is a comma.
    is_after_comma: bool,
    /// The leaves that the nearest letters are in.
    leaves: Vec<usize>,
    /// The box of the nearest letter.
    next: Option<Bounds>,
}

impl Side {
    /// Reads the characters `cells`, from the nearest on. `None` if dots lead to the link or away
    /// from it.
    fn read<'c>(
        cells: impl Iterator<Item = &'c &'c Cell>,
        distance: impl Fn(&Bounds) -> f64,
        gap: f64,
    ) -> Option<Self> {
        const NEAREST: usize = 8;
        let mut side = Side {
            is_text: false,
            is_after_comma: false,
            leaves: Vec::new(),
            next: None,
        };
        let (mut end, mut letters, mut dots, mut words) = (0.0f64, 0, 0, 0);
        for (count, cell) in cells.take(NEAR).enumerate() {
            let start = distance(&cell.cell);
            if start - end > gap {
                break;
            }
            end = end.max(start + cell.cell.right - cell.cell.left);
            letters = if cell.kind == Kind::Letter && cell.link.is_none() {
                letters + 1
            } else {
                0
            };
            dots = if cell.kind == Kind::Dot { dots + 1 } else { 0 };
            if dots >= LEADER {
                return None;
            }
            side.is_text |= letters >= 2;
            side.is_after_comma |= count == 0 && cell.kind == Kind::Comma;
            if cell.link.is_none() && cell.kind.is_word() && words < NEAREST {
                words += 1;
                side.next = side.next.or(Some(cell.cell));
                if !side.leaves.contains(&cell.leaf) {
                    side.leaves.push(cell.leaf);
                }
            }
        }
        Some(side)
    }
}

fn is_same(a: [f64; 3], b: [f64; 3]) -> bool {
    a.iter().zip(b).all(|(a, b)| (a - b).abs() < SAME_COLOR)
}

/// Whether a text is a number, in Roman numerals too.
fn is_number(text: &str) -> bool {
    let mut letters = text.chars().filter(|c| c.is_alphabetic());
    letters.all(|c| "ivxlcdm".contains(c))
}

/// Whether a link's visible text is substantive prose rather than stray punctuation, a single
/// trailing letter, a bare number, or a hyphenated URL-tail fragment captured by a misaligned box.
fn is_substantive_link_text(text: &str) -> bool {
    let trimmed = text.trim();
    let Some(first) = trimmed.chars().next() else {
        return false;
    };
    if matches!(
        first,
        ')' | ']' | '}' | ',' | ';' | '.' | ':' | '-' | '/' | '\'' | '\u{2019}'
    ) {
        return false;
    }
    trimmed
        .split(|c: char| !c.is_alphabetic())
        .any(|word| word.chars().count() >= 3)
}

/// Whether `text` is a single whitespace-free bare domain name (such as `example.org` or
/// `sub.domain.de`) that is recognizable as a web address even without a scheme or `www.` prefix.
fn looks_like_domain(text: &str) -> bool {
    let token = text
        .trim()
        .trim_start_matches(['(', '[', '<', '"', '\''])
        .trim_end_matches([')', ']', '>', '"', '\'', '.', ',', ';', ':']);
    if token.is_empty() || token.chars().any(char::is_whitespace) || !token.contains('.') {
        return false;
    }
    let parts: Vec<&str> = token.split('.').collect();
    if parts.len() < 2 {
        return false;
    }
    let tld = parts[parts.len() - 1];
    (1..=6).contains(&tld.len())
        && tld.bytes().all(|b| b.is_ascii_alphabetic())
        && parts.iter().all(|p| {
            !p.is_empty()
                && p.bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
        })
}

/// Whether a text is an address, which can be recognised as a link by itself.
fn is_address(text: &str, address: Option<&Object>) -> bool {
    let text = text.trim().to_lowercase();
    if text.contains("://") || text.contains("www.") || text.contains('@') {
        return true;
    }
    let is_one = !text.contains(char::is_whitespace);
    // A part of an address that goes over several lines.
    let is_part = || {
        let is_mark = |c: char| !c.is_alphabetic();
        let address = address.and_then(get_str).unwrap_or_default().to_lowercase();
        let part = text.trim_start_matches([':', ',', ';', '(', '[']);
        part.len() >= 3 && part.contains(is_mark) && address.contains(part)
    };
    is_one && (text.contains('.') && text.contains('/') || is_part())
}

/// Where the page has shapes and pictures.
fn shapes_of(page: &PageContent) -> Vec<Shape> {
    let mut shapes = Vec::new();
    for leaf in page.painted() {
        let is_shape = matches!(
            leaf.kind,
            LeafKind::Path | LeafKind::Image | LeafKind::Shading
        );
        if !is_shape || !crate::rules::readable::is_shown(leaf) {
            continue;
        }
        let before = shapes.len();
        for key in ["subpaths", "strokeSubpaths"] {
            let Some(paths) = leaf.raw.view(key).and_then(|view| view.packed_subpaths()) else {
                continue;
            };
            for points in paths {
                let points = points.map(|[x, y]| Bounds::new(x, y, x, y));
                shapes.extend(union_all(points).map(|area| Shape {
                    area,
                    is_vague: false,
                }));
            }
        }
        if shapes.len() == before {
            shapes.extend(leaf.union().map(|area| Shape {
                area: area.in_order(),
                is_vague: leaf.kind == LeafKind::Path,
            }));
        }
    }
    shapes
}
