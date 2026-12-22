// Copyright 2026 Matias Miranda Noriega (NullPtrError)
// SPDX-License-Identifier: MPL-2.0

//! Typed page content from the content-stream walker (`crate::walker`): painted text runs,
//! paths, images, shadings, and Form XObjects with their marked-content stacks and geometry.

use crate::cmap::CMaps;
use crate::hooks::{DefaultHooks, ScanHooks};
use crate::models::Bounds;
pub use crate::packed::Raw;
use crate::page_budget::{self, PageBudget, PageShare, Reading};
use crate::text::{Decoders, Glyph};
use crate::walker::Unread;
use lopdf::{Document, ObjectId};
use serde_json::Value;
use std::collections::{BTreeMap, HashMap};
use std::sync::Arc;

static DEFAULT_HOOKS: DefaultHooks = DefaultHooks;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LeafKind {
    Text,
    Path,
    Image,
    Shading,
    Form,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Mark {
    /// Sequence number within its page (unique per BMC/BDC).
    pub seq: Option<u64>,
    pub tag: String,
    pub mcid: Option<i64>,
    /// Structure element owning the MCID (`"num:gen"`), from the ParentTree.
    pub owner: Option<String>,
    /// Form XObject stream holding the sequence (`"num:gen"`), `None` for page content.
    pub stream: Option<String>,
    pub lang: Option<String>,
    pub actual_text: Option<String>,
    pub alt: Option<String>,
    pub expansion_text: Option<String>,
    /// Property list `/Type` and `/Subtype` (artifact kinds).
    pub kind: Option<String>,
    pub subtype: Option<String>,
    /// Sequence inside a Form XObject: matrix from form space to page space.
    pub placement: Option<[f64; 6]>,
}

/// Flattened storage for per-item runs (glyphs or glyph bounding boxes) across a text leaf.
#[derive(Debug, Clone)]
pub struct Runs<T> {
    items: Vec<T>,
    ends: Vec<u32>,
}

const ABSENT_RUN: u32 = 1 << 31;

impl<T> Default for Runs<T> {
    fn default() -> Self {
        Runs {
            items: Vec::new(),
            ends: Vec::new(),
        }
    }
}

impl<T> Runs<T> {
    pub fn push<I: IntoIterator<Item = T>>(&mut self, run: Option<I>) {
        let absent = run.is_none();
        if let Some(run) = run {
            self.items.extend(run);
        }
        self.ends
            .push(self.items.len() as u32 | if absent { ABSENT_RUN } else { 0 });
    }

    pub fn len(&self) -> usize {
        self.ends.len()
    }

    pub fn is_empty(&self) -> bool {
        self.ends.is_empty()
    }

    pub fn get(&self, i: usize) -> Option<&[T]> {
        let end = *self.ends.get(i)?;
        if end & ABSENT_RUN != 0 {
            return None;
        }
        let start = if i == 0 {
            0
        } else {
            self.ends[i - 1] & !ABSENT_RUN
        };
        Some(&self.items[start as usize..end as usize])
    }

    pub fn iter(&self) -> impl Iterator<Item = Option<&[T]>> + '_ {
        (0..self.len()).map(|i| self.get(i))
    }

    pub fn items(&self) -> std::slice::Iter<'_, T> {
        self.items.iter()
    }

    pub fn any_present(&self) -> bool {
        self.ends.iter().any(|e| e & ABSENT_RUN == 0)
    }

    fn shrink_to_fit(&mut self) {
        self.items.shrink_to_fit();
        self.ends.shrink_to_fit();
    }

    fn collect_in<X>(
        runs: impl Iterator<Item = X>,
        scratch: &mut Vec<T>,
        mut fill: impl FnMut(X, &mut Vec<T>) -> bool,
    ) -> Self {
        scratch.clear();
        let mut ends = Vec::with_capacity(runs.size_hint().0);
        for run in runs {
            let present = fill(run, scratch);
            ends.push(scratch.len() as u32 | if present { 0 } else { ABSENT_RUN });
        }
        let mut items = Vec::with_capacity(scratch.len());
        items.append(scratch);
        if scratch.capacity() > 1 << 16 {
            scratch.shrink_to_fit();
        }
        Runs { items, ends }
    }
}

impl<T, I: IntoIterator<Item = T>> FromIterator<Option<I>> for Runs<T> {
    fn from_iter<R: IntoIterator<Item = Option<I>>>(runs: R) -> Self {
        let runs = runs.into_iter();
        let mut all = Runs {
            items: Vec::new(),
            ends: Vec::with_capacity(runs.size_hint().0),
        };
        for run in runs {
            all.push(run);
        }
        all
    }
}

/// Inline storage for a leaf's per-item rectangles (`0` or `1` without heap allocation;
/// `Many` only for multi-string `TJ` text leaves). Derefs transparently to `[Option<Bounds>]`.
#[derive(Clone, Default)]
pub enum Rects {
    #[default]
    Empty,
    One(Option<Bounds>),
    Many(Vec<Option<Bounds>>),
}

impl Rects {
    #[inline]
    pub fn one(bounds: Option<Bounds>) -> Self {
        Rects::One(bounds)
    }

    #[inline]
    pub fn as_slice(&self) -> &[Option<Bounds>] {
        match self {
            Rects::Empty => &[],
            Rects::One(b) => std::slice::from_ref(b),
            Rects::Many(v) => v.as_slice(),
        }
    }

    #[inline]
    fn shrink_to_fit(&mut self) {
        if let Rects::Many(v) = self {
            if v.capacity() > v.len() {
                v.shrink_to_fit();
            }
        }
    }
}

impl std::ops::Deref for Rects {
    type Target = [Option<Bounds>];

    #[inline]
    fn deref(&self) -> &[Option<Bounds>] {
        self.as_slice()
    }
}

impl std::fmt::Debug for Rects {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        self.as_slice().fmt(f)
    }
}

impl From<Vec<Option<Bounds>>> for Rects {
    #[inline]
    fn from(mut v: Vec<Option<Bounds>>) -> Self {
        match v.len() {
            0 => Rects::Empty,
            1 => Rects::One(v.pop().unwrap()),
            _ => Rects::Many(v),
        }
    }
}

#[derive(Debug, Clone)]
pub struct Leaf {
    pub kind: LeafKind,
    /// One rectangle per content item (each string of a text operator, or the object).
    pub rects: Rects,
    /// Enclosing marked-content stack, shared across adjacent leaves with identical marks.
    pub marks: std::sync::Arc<[Mark]>,
    pub artifact: bool,
    /// True when the leaf originates inside a Form XObject stream.
    pub in_form: bool,
    pub operator: Option<std::borrow::Cow<'static, str>>,
    /// Font object id (`"num:gen"`), shared across leaves using the same font.
    pub font_object: Option<std::sync::Arc<str>>,
    /// Font metadata JSON object, shared across leaves.
    pub font: std::sync::Arc<Value>,
    /// Packed walker fields for downstream geometry/renderer consumers.
    pub raw: Raw,
    /// Non-rectangular clipping paths active when painting this leaf.
    pub clip_shapes: Vec<std::sync::Arc<Value>>,
    /// Text leaves: decoded glyphs per string (aligned with `rects`).
    pub strings: Runs<Glyph>,
    /// Text leaves: glyph cells in device space per string.
    pub glyph_rects: Runs<Bounds>,
    /// Text leaves: per-string axis flip flags for rotated text corner reporting.
    pub flips: Vec<[bool; 2]>,
    /// Text leaves: optional error message when strict font decoding throws.
    pub decode_throws: Option<&'static str>,
    /// Text leaves: whether the font has a `/ToUnicode` stream.
    pub to_unicode: bool,
    /// Form XObject placement matrix (`/Matrix` * CTM at `Do`).
    pub placement: Option<[f64; 6]>,
    /// Optional cached filled-rectangle geometry for external renderers.
    pub fill_rect: std::sync::OnceLock<Option<Vec<(f64, f64)>>>,
    /// Optional cached scanline edge index for filled paths.
    pub fill_index: std::sync::OnceLock<Option<std::sync::Arc<FillIndex>>>,
    /// Opaque per-leaf cache slot for external renderers (`ScanHooks::check_contrast`).
    pub render_cache: std::sync::OnceLock<std::sync::Arc<dyn std::any::Any + Send + Sync>>,
}

impl Leaf {
    fn without_glyphs(&self) -> Leaf {
        Leaf {
            kind: self.kind,
            rects: self.rects.clone(),
            marks: self.marks.clone(),
            artifact: self.artifact,
            in_form: self.in_form,
            operator: self.operator.clone(),
            font_object: self.font_object.clone(),
            font: self.font.clone(),
            raw: self.raw.clone(),
            clip_shapes: self.clip_shapes.clone(),
            strings: Runs::default(),
            glyph_rects: Runs::default(),
            flips: Vec::new(),
            decode_throws: self.decode_throws,
            to_unicode: self.to_unicode,
            placement: self.placement,
            fill_rect: self.fill_rect.clone(),
            fill_index: self.fill_index.clone(),
            render_cache: self.render_cache.clone(),
        }
    }

    fn compact(&mut self) {
        self.rects.shrink_to_fit();
        if self.clip_shapes.capacity() > self.clip_shapes.len() {
            self.clip_shapes.shrink_to_fit();
        }
        if self.kind == LeafKind::Text {
            if self.flips.capacity() > self.flips.len() {
                self.flips.shrink_to_fit();
            }
            self.strings.shrink_to_fit();
            self.glyph_rects.shrink_to_fit();
        }
    }

    /// Reported bounding box for content item `i`, preserving rotated/flipped corner order.
    pub fn reported(&self, i: usize) -> Option<Bounds> {
        let r = self.rects.get(i).copied().flatten()?;
        if self.kind == LeafKind::Image && self.placement.is_some() {
            if let Some(b) = self.raw.get_mat("ctm").and_then(|ctm| {
                user_box_oriented_raw(Bounds::new(0.0, 0.0, 1.0, 1.0), ctm, self.placement)
            }) {
                return Some(b);
            }
        }
        if self.kind != LeafKind::Text {
            if let Some(local) = self.placement.and_then(|p| Some(map_box(invert(p)?, r))) {
                return Some(place(self.placement.unwrap(), local));
            }
        }
        let [fx, fy] = self.flips.get(i).copied().unwrap_or_default();
        let (left, right) = if fx {
            (r.right, r.left)
        } else {
            (r.left, r.right)
        };
        let (bottom, top) = if fy {
            (r.top, r.bottom)
        } else {
            (r.bottom, r.top)
        };
        Some(Bounds::new(left, bottom, right, top))
    }

    /// Normalised box in the leaf's own stream mapped onto the page via `placement`.
    pub fn placed(&self, i: usize) -> Option<Bounds> {
        let r = self.rects.get(i).copied().flatten()?;
        match self.placement {
            Some(p) => Some(map_box(p, self.own_box(i)?)),
            None => Some(r),
        }
    }

    /// Normalised box of content item `i` in its own (Form XObject) stream coordinate space.
    pub fn own_box(&self, i: usize) -> Option<Bounds> {
        let lp = self.placement.unwrap_or(IDENTITY);
        let inner = || Some(then(matrix(&self.raw["ctm"])?, invert(lp)?));
        let user = match self.kind {
            LeafKind::Image => Some(Bounds::new(0.0, 0.0, 1.0, 1.0)),
            LeafKind::Path => {
                rect(&self.raw["userBounds"]).map(|u| match self.raw["userLineWidth"].as_f64() {
                    Some(w) if self.raw["stroked"] == true => Bounds::new(
                        u.left - w / 2.0,
                        u.bottom - w / 2.0,
                        u.right + w / 2.0,
                        u.top + w / 2.0,
                    ),
                    _ => u,
                })
            }
            _ => None,
        };
        if self.kind == LeafKind::Text {
            if let Some(own) = rect(&self.raw["textRunsOwn"][i]) {
                return Some(own);
            }
        }
        match (user, inner()) {
            (Some(u), Some(m)) => Some(map_box(m, u)),
            _ => Some(map_box(invert(lp)?, self.rects.get(i).copied().flatten()?)),
        }
    }

    /// Box of content item `i` in the coordinate space of a Form XObject placed by `stream`.
    pub fn in_stream_box(&self, i: usize, stream: [f64; 6]) -> Option<Bounds> {
        let lp = self.placement.unwrap_or(IDENTITY);
        let own = self.own_box(i)?;
        if lp == stream {
            return Some(own);
        }
        Some(map_box(then(lp, invert(stream)?), own))
    }

    pub fn mcid_mark(&self) -> Option<&Mark> {
        self.marks.iter().rev().find(|m| m.mcid.is_some())
    }

    pub fn tagged(&self) -> bool {
        self.mcid_mark().is_some()
    }

    pub fn union(&self) -> Option<Bounds> {
        union_all(self.rects.iter().flatten().copied())
    }

    pub fn string_count(&self) -> usize {
        self.rects.len()
    }
}

/// Rows of a `FillIndex` that an edge may be in on average.
const MAX_ROWS_PER_EDGE: usize = 8;

/// Flattened polygon edges bucketed into horizontal bands for fast scanline queries.
#[derive(Debug)]
pub struct FillIndex {
    pub edges: Vec<((f64, f64), (f64, f64))>,
    pub bottom: f64,
    pub band: f64,
    pub rows: Vec<Vec<u32>>,
}

impl FillIndex {
    pub fn new(subpaths: &[Value]) -> Self {
        let mut edges = Vec::new();
        for sub in subpaths {
            let points: Vec<(f64, f64)> = sub
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(|p| Some((p[0].as_f64()?, p[1].as_f64()?)))
                .collect();
            for i in 0..points.len() {
                edges.push((points[i], points[(i + 1) % points.len()]));
            }
        }
        Self::from_edges(edges)
    }

    /// Builds a scanline edge index directly from a `leafcode::View` of `subpaths`
    /// without allocating intermediate `serde_json::Value` trees.
    pub fn from_view(subpaths: crate::leafcode::View<'_>) -> Self {
        let mut edges = Vec::new();
        let mut points: Vec<(f64, f64)> = Vec::new();
        if let Some(subs) = subpaths.packed_subpaths() {
            for pts in subs {
                points.clear();
                points.reserve(pts.len());
                for [x, y] in pts {
                    points.push((x, y));
                }
                for i in 0..points.len() {
                    edges.push((points[i], points[(i + 1) % points.len()]));
                }
            }
            return Self::from_edges(edges);
        }
        if let Some(subs) = subpaths.items() {
            for sub in subs {
                points.clear();
                if let Some(pts) = sub.items() {
                    for p in pts {
                        if let Some(mut coords) = p.items() {
                            if let (Some(x), Some(y)) = (
                                coords.next().and_then(|v| v.as_f64()),
                                coords.next().and_then(|v| v.as_f64()),
                            ) {
                                points.push((x, y));
                            }
                        }
                    }
                }
                for i in 0..points.len() {
                    edges.push((points[i], points[(i + 1) % points.len()]));
                }
            }
        }
        Self::from_edges(edges)
    }

    pub fn from_edges(edges: Vec<((f64, f64), (f64, f64))>) -> Self {
        let bottom = edges
            .iter()
            .map(|e| e.0 .1.min(e.1 .1))
            .fold(f64::INFINITY, f64::min);
        let top = edges
            .iter()
            .map(|e| e.0 .1.max(e.1 .1))
            .fold(f64::NEG_INFINITY, f64::max);
        let height = |n: usize| {
            if top > bottom {
                (top - bottom) / n as f64
            } else {
                1.
            }
        };
        let rows_of = |e: &((f64, f64), (f64, f64)), n: usize| {
            let row = |y| Self::row_of(bottom, height(n), n, y);
            row(e.0 .1.min(e.1 .1))..=row(e.0 .1.max(e.1 .1))
        };
        // Long edges are in many rows. With fewer rows they take less memory, and a row has no more
        // edges than before.
        let mut n = (edges.len() / 8).clamp(1, 4096);
        while n > 1
            && edges.iter().map(|e| rows_of(e, n).count()).sum::<usize>()
                > MAX_ROWS_PER_EDGE * edges.len()
        {
            n /= 2;
        }
        let band = height(n);
        let mut rows = vec![Vec::new(); n];
        for (k, e) in edges.iter().enumerate() {
            for row in &mut rows[rows_of(e, n)] {
                row.push(k as u32);
            }
        }
        Self {
            edges,
            bottom,
            band,
            rows,
        }
    }

    fn row_of(bottom: f64, band: f64, n: usize, y: f64) -> usize {
        (((y - bottom) / band).floor().max(0.) as usize).min(n - 1)
    }

    /// The edges that a horizontal line at `y` may meet.
    pub fn at(&self, y: f64) -> impl Iterator<Item = &((f64, f64), (f64, f64))> {
        self.row(y).iter().map(move |&k| &self.edges[k as usize])
    }

    pub(crate) fn row(&self, y: f64) -> &[u32] {
        if self.edges.is_empty()
            || y.partial_cmp(&(self.bottom - 1e-9))
                .is_none_or(|o| o.is_lt())
        {
            &[][..]
        } else {
            &self.rows[Self::row_of(self.bottom, self.band, self.rows.len(), y)][..]
        }
    }
}

impl PageContent {
    /// Clones page geometry with fresh unpacked `Raw` storage and without glyph vectors,
    /// so external page renderers release decoded fields when dropped.
    pub fn fresh(&self) -> PageContent {
        let mut page = PageContent {
            page_number: self.page_number,
            leaves: self.leaves.iter().map(Leaf::without_glyphs).collect(),
            media_box: self.media_box,
            crop_box: self.crop_box,
            rotation: self.rotation,
            unread: self.unread.clone(),
            unparsable: self.unparsable.clone(),
            unparsable_escapes: self.unparsable_escapes,
            invalid_colours: Vec::new(),
            content_defects: Vec::new(),
            sequences: Default::default(),
            marked: Vec::new(),
            sequence_texts: Default::default(),
        };
        crate::packed::refresh(page.leaves.iter_mut().map(|l| &mut l.raw));
        page
    }
}

const _: fn() = || {
    fn shared<T: Send + Sync>() {}
    shared::<PageContent>();
};

#[derive(Clone)]
pub struct PageContent {
    pub page_number: u32,
    pub leaves: Vec<Leaf>,
    pub media_box: Option<Bounds>,
    pub crop_box: Option<Bounds>,
    /// Page `/Rotate` normalized modulo 360.
    pub rotation: i64,
    /// What could not be analysed; empty when the whole page was.
    pub unread: Vec<Unread>,
    /// Diagnostic when the page was dropped as unparsable under `RulePolicy::drop_unparsable_pages`.
    pub unparsable: Option<String>,
    /// True when `unparsable` escapes element visitor callbacks to terminate the active check.
    pub unparsable_escapes: bool,
    /// Colour operators with mismatched operand counts (ISO 32000-1, 8.6.8).
    pub invalid_colours: Vec<String>,
    /// Content-stream defects detected during lenient page analysis.
    pub content_defects: Vec<String>,
    /// `(stream_id, mcid)` -> leaf indices belonging to that marked-content sequence.
    pub sequences: HashMap<(Option<String>, i64), Vec<usize>>,
    /// All marked-content sequence records in painting order (including empty sequences).
    pub marked: Vec<Value>,
    /// `(stream_id, mcid)` -> `/Alt` or `/ActualText` directly on the sequence property list.
    pub sequence_texts: HashMap<(Option<String>, i64), String>,
}

impl PageContent {
    /// A page of which nothing was read, and why.
    fn unread(page_number: u32, unread: Vec<Unread>) -> Self {
        Self {
            page_number,
            leaves: Vec::new(),
            media_box: None,
            crop_box: None,
            rotation: 0,
            unread,
            unparsable: None,
            unparsable_escapes: false,
            invalid_colours: Vec::new(),
            content_defects: Vec::new(),
            sequences: HashMap::new(),
            marked: Vec::new(),
            sequence_texts: HashMap::new(),
        }
    }

    /// A page past the limit for the content of the whole document.
    fn past_limit(index: usize) -> Self {
        let reason = page_budget::DOCUMENT_LIMIT.to_string();
        let reported = false;
        Self::unread(index as u32 + 1, vec![Unread { reason, reported }])
    }
}

fn apply(m: [f64; 6], x: f64, y: f64) -> (f64, f64) {
    (m[0] * x + m[2] * y + m[4], m[1] * x + m[3] * y + m[5])
}

pub fn invert(m: [f64; 6]) -> Option<[f64; 6]> {
    let det = m[0] * m[3] - m[1] * m[2];
    if det.abs() < 1e-12 {
        return None;
    }
    let (a, b, c, d) = (m[3] / det, -m[1] / det, -m[2] / det, m[0] / det);
    Some([a, b, c, d, -(a * m[4] + c * m[5]), -(b * m[4] + d * m[5])])
}

pub fn map_box(m: [f64; 6], r: Bounds) -> Bounds {
    let (lo, hi) = (r.left.min(r.right), r.right.max(r.left));
    let (bottom, top) = (r.bottom.min(r.top), r.top.max(r.bottom));
    let corners = [
        apply(m, lo, bottom),
        apply(m, hi, bottom),
        apply(m, hi, top),
        apply(m, lo, top),
    ];
    let xs = corners.iter().map(|c| c.0);
    let ys = corners.iter().map(|c| c.1);
    Bounds::new(
        xs.clone().fold(f64::MAX, f64::min),
        ys.clone().fold(f64::MAX, f64::min),
        xs.fold(f64::MIN, f64::max),
        ys.fold(f64::MIN, f64::max),
    )
}

pub const IDENTITY: [f64; 6] = [1.0, 0.0, 0.0, 1.0, 0.0, 0.0];

pub fn then(a: [f64; 6], b: [f64; 6]) -> [f64; 6] {
    [
        a[0] * b[0] + a[1] * b[2],
        a[0] * b[1] + a[1] * b[3],
        a[2] * b[0] + a[3] * b[2],
        a[2] * b[1] + a[3] * b[3],
        a[4] * b[0] + a[5] * b[2] + b[4],
        a[4] * b[1] + a[5] * b[3] + b[5],
    ]
}

pub fn place(m: [f64; 6], local: Bounds) -> Bounds {
    let (p, q) = (
        apply(m, local.left, local.bottom),
        apply(m, local.right, local.top),
    );
    Bounds::new(p.0, p.1, q.0, q.1)
}

/// Maps a user-space box through its stream-local CTM and then places its corners via `placement`.
pub fn user_box_oriented(user: &Value, ctm: &Value, placement: Option<[f64; 6]>) -> Option<Bounds> {
    user_box_oriented_raw(rect(user)?, matrix(ctm)?, placement)
}

/// Zero-allocation variant of [`user_box_oriented`] taking decoded `Bounds` and `ctm` directly.
pub fn user_box_oriented_raw(
    u: Bounds,
    m: [f64; 6],
    placement: Option<[f64; 6]>,
) -> Option<Bounds> {
    let p = placement.unwrap_or(IDENTITY);
    let i = invert(p)?;
    let inner = [
        m[0] * i[0] + m[1] * i[2],
        m[0] * i[1] + m[1] * i[3],
        m[2] * i[0] + m[3] * i[2],
        m[2] * i[1] + m[3] * i[3],
        m[4] * i[0] + m[5] * i[2] + i[4],
        m[4] * i[1] + m[5] * i[3] + i[5],
    ];
    Some(place(p, map_box(inner, u)))
}

pub fn oriented(r: Bounds, ctm: &Value) -> Bounds {
    let Some(m6) = matrix(ctm) else {
        return r;
    };
    oriented_raw(r, m6)
}

/// Zero-allocation variant of [`oriented`] taking a decoded 6-element `ctm`.
pub fn oriented_raw(r: Bounds, m: [f64; 6]) -> Bounds {
    let (w, h) = match invert(m).map(|inv| map_box(inv, r)) {
        Some(u) => (u.right - u.left, u.top - u.bottom),
        None => (1., 1.),
    };
    let (flip_x, flip_y) = (m[0] * w + m[2] * h < 0., m[1] * w + m[3] * h < 0.);
    Bounds::new(
        if flip_x { r.right } else { r.left },
        if flip_y { r.top } else { r.bottom },
        if flip_x { r.left } else { r.right },
        if flip_y { r.bottom } else { r.top },
    )
}

pub fn union(a: Option<Bounds>, b: Bounds) -> Option<Bounds> {
    Some(match a {
        Some(a) => Bounds::new(
            a.left.min(b.left),
            a.bottom.min(b.bottom),
            a.right.max(b.right),
            a.top.max(b.top),
        ),
        None => b,
    })
}

pub fn union_all(rects: impl IntoIterator<Item = Bounds>) -> Option<Bounds> {
    rects.into_iter().fold(None, union)
}

fn rect(value: &Value) -> Option<Bounds> {
    rect_of(value)
}

trait Node<'a>: Copy {
    type Items: Iterator<Item = Self>;
    fn items(self) -> Option<Self::Items>;
    fn field(self, key: &str) -> Option<Self>;
    fn f64(self) -> Option<f64>;
    fn u64(self) -> Option<u64>;
    fn i64(self) -> Option<i64>;
    fn boolean(self) -> Option<bool>;
    fn number(self) -> bool;
    fn str(self) -> Option<&'a str>;
    fn null(self) -> bool;
    fn at(self, i: usize) -> Option<Self> {
        self.items()?.nth(i)
    }
}

impl<'a> Node<'a> for &'a Value {
    type Items = std::slice::Iter<'a, Value>;
    fn items(self) -> Option<Self::Items> {
        self.as_array().map(|a| a.iter())
    }
    fn field(self, key: &str) -> Option<Self> {
        self.get(key)
    }
    fn f64(self) -> Option<f64> {
        self.as_f64()
    }
    fn u64(self) -> Option<u64> {
        self.as_u64()
    }
    fn i64(self) -> Option<i64> {
        self.as_i64()
    }
    fn boolean(self) -> Option<bool> {
        self.as_bool()
    }
    fn number(self) -> bool {
        self.is_number()
    }
    fn str(self) -> Option<&'a str> {
        self.as_str()
    }
    fn null(self) -> bool {
        self.is_null()
    }
}

impl<'a> Node<'a> for crate::leafcode::View<'a> {
    type Items = crate::leafcode::ViewItems<'a>;
    fn items(self) -> Option<Self::Items> {
        self.items()
    }
    fn field(self, key: &str) -> Option<Self> {
        self.get(key)
    }
    fn f64(self) -> Option<f64> {
        self.as_f64()
    }
    fn u64(self) -> Option<u64> {
        self.as_u64()
    }
    fn i64(self) -> Option<i64> {
        self.as_i64()
    }
    fn boolean(self) -> Option<bool> {
        self.as_bool()
    }
    fn number(self) -> bool {
        self.is_number()
    }
    fn str(self) -> Option<&'a str> {
        self.as_str()
    }
    fn null(self) -> bool {
        self.is_null()
    }
}

static NULL_VALUE: Value = Value::Null;

struct Found<'v, const N: usize> {
    value: &'v Raw,
    keys: &'static [&'static str; N],
    encoded: Option<[Option<&'v [u8]>; N]>,
}

impl<'v, const N: usize> Found<'v, N> {
    fn of_cached(
        value: &'v Raw,
        keys: &'static [&'static str; N],
        cache: &mut crate::packed::FieldPositionsCache<N>,
    ) -> Self {
        Found {
            value,
            keys,
            encoded: value.encoded_fields_cached(keys, cache),
        }
    }

    fn encoded(&self, k: usize) -> Option<&'v [u8]> {
        self.encoded.as_ref().and_then(|e| e[k])
    }

    fn read<R>(
        &self,
        k: usize,
        view: impl FnOnce(crate::leafcode::View<'v>) -> R,
        object: impl FnOnce(&'v Value) -> R,
    ) -> R {
        match &self.encoded {
            Some(encoded) => match encoded[k] {
                Some(bytes) => view(crate::leafcode::View::new(bytes)),
                None => object(&NULL_VALUE),
            },
            None => object(&self.value[self.keys[k]]),
        }
    }
}

mod leaf_key {
    pub const KIND: usize = 0;
    pub const TEXT_RUNS: usize = 1;
    pub const OPERANDS: usize = 2;
    pub const BOUNDS: usize = 3;
    pub const LINE_WIDTH: usize = 4;
    pub const STROKED: usize = 5;
    pub const CTM: usize = 6;
    pub const MARKED_CONTENT: usize = 7;
    pub const FONT_METADATA: usize = 8;
    pub const ARTIFACT: usize = 9;
    pub const STREAM_OBJECT_ID: usize = 10;
    pub const RASTER_OPERATOR: usize = 11;
    pub const OPERATOR: usize = 12;
    pub const GLYPH_RECTS: usize = 13;
    pub const PLACEMENT: usize = 14;
    pub const TEXT_RUN_FLIPS: usize = 15;
    pub const CLIP_SHAPE_IDS: usize = 16;
    pub const KEYS: [&str; 17] = {
        let mut k = [""; 17];
        k[KIND] = "kind";
        k[TEXT_RUNS] = "textRuns";
        k[OPERANDS] = "operands";
        k[BOUNDS] = "bounds";
        k[LINE_WIDTH] = "lineWidth";
        k[STROKED] = "stroked";
        k[CTM] = "ctm";
        k[MARKED_CONTENT] = "markedContent";
        k[FONT_METADATA] = "fontMetadata";
        k[ARTIFACT] = "artifact";
        k[STREAM_OBJECT_ID] = "streamObjectId";
        k[RASTER_OPERATOR] = "rasterOperator";
        k[OPERATOR] = "operator";
        k[GLYPH_RECTS] = "glyphRects";
        k[PLACEMENT] = "placement";
        k[TEXT_RUN_FLIPS] = "textRunFlips";
        k[CLIP_SHAPE_IDS] = "clipShapeIds";
        k
    };
}

mod string_key {
    pub const OPERANDS: usize = 0;
    pub const TEXT_RUN_STRINGS: usize = 1;
    pub const FONT_NAME: usize = 2;
    pub const STREAM_OBJECT_ID: usize = 3;
    pub const KEYS: [&str; 4] = {
        let mut k = [""; 4];
        k[OPERANDS] = "operands";
        k[TEXT_RUN_STRINGS] = "textRunStrings";
        k[FONT_NAME] = "fontName";
        k[STREAM_OBJECT_ID] = "streamObjectId";
        k
    };
}

fn rect_of<'a, N: Node<'a>>(value: N) -> Option<Bounds> {
    let mut a = value.items()?;
    let mut next = || a.next();
    let (l, b, r, t) = (next(), next(), next(), next());
    if next().is_some() {
        return None;
    }
    Some(Bounds::new(l?.f64()?, b?.f64()?, r?.f64()?, t?.f64()?))
}

fn str_of<'a, N: Node<'a>>(value: N) -> Option<&'a str> {
    value.str()
}
fn bool_of<'a, N: Node<'a>>(value: N) -> Option<bool> {
    value.boolean()
}
fn f64_of<'a, N: Node<'a>>(value: N) -> Option<f64> {
    value.f64()
}
fn null_of<'a, N: Node<'a>>(value: N) -> bool {
    value.null()
}
fn indices_of<'a, N: Node<'a>>(value: N) -> Option<Vec<usize>> {
    Some(
        value
            .items()?
            .filter_map(|i| i.u64().map(|i| i as usize))
            .collect(),
    )
}
fn matrix_of<'a, N: Node<'a>>(value: N) -> Option<[f64; 6]> {
    let mut items = value.items()?;
    let mut m = [0.0; 6];
    for v in &mut m {
        *v = items.next()?.f64()?;
    }
    if items.next().is_some() {
        return None;
    }
    Some(m)
}

fn run_rects<'a, N: Node<'a>>(runs: N) -> Option<Rects> {
    let mut it = runs.items()?;
    let Some(first) = it.next() else {
        return Some(Rects::Empty);
    };
    let first_b = rect_of(first);
    let Some(second) = it.next() else {
        return Some(Rects::One(first_b));
    };
    let mut out = Vec::with_capacity(it.size_hint().0 + 2);
    out.push(first_b);
    out.push(rect_of(second));
    out.extend(it.map(rect_of));
    Some(Rects::Many(out))
}

fn run_cells<'a, N: Node<'a>>(runs: N) -> Runs<Bounds> {
    thread_local! { static CELLS: std::cell::RefCell<Vec<Bounds>> = const { std::cell::RefCell::new(Vec::new()) }; }
    let Some(runs) = runs.items() else {
        return Runs::default();
    };
    CELLS.with_borrow_mut(|cells| {
        Runs::collect_in(runs, cells, |r, out| {
            out.extend(r.items().into_iter().flatten().filter_map(rect_of));
            true
        })
    })
}

fn run_flips<'a, N: Node<'a>>(runs: N) -> Vec<[bool; 2]> {
    let flag = |f: N, i: usize| f.at(i).and_then(Node::boolean).unwrap_or(false);
    runs.items()
        .map(|runs| runs.map(|f| [flag(f, 0), flag(f, 1)]).collect())
        .unwrap_or_default()
}

fn text(value: &Value) -> Option<String> {
    value.as_str().map(str::to_string)
}

/// Decodes a walker marked-content stack (outermost first).
pub fn parse_marks(value: &Value) -> Vec<Mark> {
    marks_of(value)
}

fn matrix(value: &Value) -> Option<[f64; 6]> {
    matrix_of(value)
}

fn marks_of<'a, N: Node<'a>>(value: N) -> Vec<Mark> {
    let text = |m: N, key: &str| m.field(key).and_then(N::str).map(str::to_string);
    value
        .items()
        .map(|marks| {
            marks
                .map(|m| Mark {
                    seq: m.field("seq").and_then(N::u64),
                    tag: m
                        .field("tag")
                        .and_then(N::str)
                        .unwrap_or_default()
                        .to_string(),
                    mcid: m.field("mcid").and_then(N::i64),
                    owner: text(m, "ownerId"),
                    stream: text(m, "streamObjectId"),
                    lang: text(m, "lang"),
                    actual_text: text(m, "actualText"),
                    alt: text(m, "alt"),
                    expansion_text: text(m, "expansionText"),
                    kind: text(m, "type"),
                    subtype: text(m, "subtype"),
                    placement: m.field("placement").and_then(matrix_of),
                })
                .collect()
        })
        .unwrap_or_default()
}

pub fn leaves_with_clips(values: Vec<Value>, table: Vec<Value>) -> Vec<Leaf> {
    raw_leaves_with_clips(
        values.into_iter().map(Raw::owned),
        table,
        &mut FontShare::default(),
    )
}

type SharedFont = (std::sync::Arc<Value>, Option<std::sync::Arc<str>>);
type SharedFonts = std::sync::Arc<std::sync::Mutex<HashMap<Vec<u8>, SharedFont>>>;

struct FontShare {
    last: Option<(Vec<u8>, SharedFont)>,
    all: SharedFonts,
    none: Option<SharedFont>,
    marks: Option<(Vec<u8>, std::sync::Arc<[Mark]>)>,
    empty_marks: std::sync::Arc<[Mark]>,
    key_lists: crate::leafcode::KeyLists,
    leaf_pos: crate::packed::FieldPositionsCache<17>,
}

impl Default for FontShare {
    fn default() -> Self {
        Self {
            last: None,
            all: SharedFonts::default(),
            none: None,
            marks: None,
            empty_marks: std::sync::Arc::from(Vec::<Mark>::new()),
            key_lists: crate::leafcode::KeyLists::default(),
            leaf_pos: crate::packed::FieldPositionsCache::default(),
        }
    }
}

impl FontShare {
    fn sharing(all: &SharedFonts) -> Self {
        Self {
            all: all.clone(),
            ..Self::default()
        }
    }

    fn marks_encoded(&mut self, encoded: Option<&[u8]>) -> std::sync::Arc<[Mark]> {
        let Some(bytes) = encoded else {
            return self.empty_marks.clone();
        };
        if bytes == [8, 0, 0, 0, 0] {
            return self.empty_marks.clone();
        }
        if let Some((last, marks)) = &self.marks {
            if last.as_slice() == bytes {
                return marks.clone();
            }
        }
        let marks: std::sync::Arc<[Mark]> = marks_of(crate::leafcode::View::new(bytes)).into();
        match &mut self.marks {
            Some((last, kept)) => {
                last.clear();
                last.extend_from_slice(bytes);
                *kept = marks.clone();
            }
            None => self.marks = Some((bytes.to_vec(), marks.clone())),
        }
        marks
    }

    fn get_encoded(&mut self, encoded: Option<&[u8]>) -> SharedFont {
        let shared = |font: Value| {
            let id = font["objectId"].as_str().map(std::sync::Arc::from);
            (std::sync::Arc::new(font), id)
        };
        let Some(bytes) = encoded else {
            return self.none.get_or_insert_with(|| shared(Value::Null)).clone();
        };
        if let Some((last, font)) = &self.last {
            if last.as_slice() == bytes {
                return font.clone();
            }
        }
        let font = {
            let mut all = self.all.lock().unwrap_or_else(|e| e.into_inner());
            match all.get(bytes) {
                Some(font) => font.clone(),
                None => all
                    .entry(bytes.to_vec())
                    .or_insert_with(|| shared(crate::leafcode::decode(&mut &*bytes)))
                    .clone(),
            }
        };
        match &mut self.last {
            Some((last, kept)) => {
                last.clear();
                last.extend_from_slice(bytes);
                *kept = font.clone();
            }
            None => self.last = Some((bytes.to_vec(), font.clone())),
        }
        font
    }

    fn marks(&mut self, value: &Raw, encoded: Option<&[u8]>) -> std::sync::Arc<[Mark]> {
        let Some(bytes) = encoded else {
            return parse_marks(&value["markedContent"]).into();
        };
        self.marks_encoded(Some(bytes))
    }

    #[inline]
    fn none_font(&mut self) -> SharedFont {
        self.none
            .get_or_insert_with(|| (std::sync::Arc::new(Value::Null), None))
            .clone()
    }

    fn get(&mut self, value: &Raw, encoded: Option<&[u8]>) -> SharedFont {
        let shared = |font: Value| {
            let id = font["objectId"].as_str().map(std::sync::Arc::from);
            (std::sync::Arc::new(font), id)
        };
        let Some(bytes) = encoded else {
            if value["fontMetadata"].is_null() {
                return self.none.get_or_insert_with(|| shared(Value::Null)).clone();
            }
            return shared(value["fontMetadata"].clone());
        };
        self.get_encoded(Some(bytes))
    }
}

fn leaf_from_record_ref(
    rec: crate::leafcode::RecordRef<'_>,
    positions: &[Option<usize>; 17],
    table: &[std::sync::Arc<Value>],
    fonts: &mut FontShare,
    sidecar_string_count: Option<usize>,
) -> Option<Leaf> {
    use leaf_key::*;
    let field = |k: usize| -> Option<&[u8]> { positions[k].map(|i| rec.value_bytes(i)) };
    let field_str = |k: usize| -> Option<&str> {
        field(k).and_then(|b| crate::leafcode::View::new(b).as_str())
    };
    let kind = match field_str(KIND)? {
        "text" => LeafKind::Text,
        "path" => LeafKind::Path,
        "image" => LeafKind::Image,
        "shading" => LeafKind::Shading,
        "form" => LeafKind::Form,
        _ => return None,
    };
    let rects = match kind {
        LeafKind::Text => {
            match field(TEXT_RUNS).and_then(|b| run_rects(crate::leafcode::View::new(b))) {
                Some(rects) => rects,
                None => {
                    let count = sidecar_string_count
                        .unwrap_or_else(|| {
                            field(OPERANDS)
                                .map_or(0, |b| string_count(crate::leafcode::View::new(b)))
                        })
                        .max(1);
                    if count == 1 {
                        Rects::One(None)
                    } else {
                        Rects::Many(vec![None; count])
                    }
                }
            }
        }
        _ => Rects::one(
            field(BOUNDS)
                .and_then(|b| rect_of(crate::leafcode::View::new(b)))
                .map(|r| {
                    match field(LINE_WIDTH).and_then(|b| f64_of(crate::leafcode::View::new(b))) {
                        Some(w)
                            if field(STROKED)
                                .and_then(|b| bool_of(crate::leafcode::View::new(b)))
                                == Some(true) =>
                        {
                            let (hx, hy) = match field(CTM)
                                .and_then(|b| matrix_of(crate::leafcode::View::new(b)))
                            {
                                Some(m) => {
                                    let det = (m[0] * m[3] - m[1] * m[2]).abs().sqrt();
                                    if det > 0.0 {
                                        let h = w / 2.0 / det;
                                        (h * m[0].hypot(m[2]), h * m[1].hypot(m[3]))
                                    } else {
                                        (w / 2.0, w / 2.0)
                                    }
                                }
                                None => (w / 2.0, w / 2.0),
                            };
                            Bounds::new(r.left - hx, r.bottom - hy, r.right + hx, r.top + hy)
                        }
                        _ => r,
                    }
                }),
        ),
    };
    let clip_shapes = if table.is_empty() {
        Vec::new()
    } else if let Some(ids) =
        field(CLIP_SHAPE_IDS).and_then(|b| indices_of(crate::leafcode::View::new(b)))
    {
        let mut shapes = Vec::with_capacity(ids.len());
        shapes.extend(ids.into_iter().filter_map(|i| table.get(i).cloned()));
        shapes
    } else {
        Vec::new()
    };
    let marks = fonts.marks_encoded(field(MARKED_CONTENT));
    let (font, font_object) = if kind == LeafKind::Text {
        fonts.get_encoded(field(FONT_METADATA))
    } else {
        fonts.none_font()
    };
    let (glyph_rects, flips) = if kind == LeafKind::Text {
        (
            field(GLYPH_RECTS)
                .map(|b| run_cells(crate::leafcode::View::new(b)))
                .unwrap_or_default(),
            field(TEXT_RUN_FLIPS)
                .map(|b| run_flips(crate::leafcode::View::new(b)))
                .unwrap_or_default(),
        )
    } else {
        (Runs::default(), Vec::new())
    };
    Some(Leaf {
        kind,
        rects,
        marks,
        artifact: field(ARTIFACT)
            .and_then(|b| bool_of(crate::leafcode::View::new(b)))
            .unwrap_or(false),
        in_form: !field(STREAM_OBJECT_ID).is_none_or(|b| null_of(crate::leafcode::View::new(b))),
        operator: field_str(RASTER_OPERATOR)
            .or_else(|| field_str(OPERATOR))
            .map(lopdf::content::operator_name),
        font_object,
        font,
        raw: Raw::default(),
        clip_shapes,
        strings: Runs::default(),
        glyph_rects,
        fill_rect: std::sync::OnceLock::new(),
        fill_index: std::sync::OnceLock::new(),
        render_cache: std::sync::OnceLock::new(),
        placement: field(PLACEMENT).and_then(|b| matrix_of(crate::leafcode::View::new(b))),
        flips,
        decode_throws: None,
        to_unicode: false,
    })
}

#[allow(clippy::too_many_arguments)]
fn decode_strings_from_ref(
    doc: &Document,
    decoders: &mut Decoders,
    glyphs: &mut Vec<Glyph>,
    rec: crate::leafcode::RecordRef<'_>,
    positions: &[Option<usize>; 4],
    leaf: &mut Leaf,
    page: ObjectId,
    hooks: &dyn ScanHooks,
    text_ops: Option<(&crate::walker::TextOperands, usize, usize)>,
) {
    if leaf.kind != LeafKind::Text {
        return;
    }
    use string_key::*;
    let field = |k: usize| -> Option<&[u8]> { positions[k].map(|i| rec.value_bytes(i)) };
    let decoder = match (
        leaf.font_object.as_deref(),
        field(FONT_NAME).and_then(|b| str_of(crate::leafcode::View::new(b))),
    ) {
        (Some(font), _) => decoders.get_with_hooks(doc, Some(font), hooks),
        (None, Some(name)) => {
            let form = field(STREAM_OBJECT_ID)
                .and_then(|b| str_of(crate::leafcode::View::new(b)))
                .and_then(|s| s.split_once(':'))
                .and_then(|(n, g)| Some((n.parse::<u32>().ok()?, g.parse::<u16>().ok()?)));
            let resources = form
                .and_then(|id| doc.get_object(id).ok())
                .and_then(|o| o.as_stream().ok())
                .and_then(|s| s.dict.get_opt(b"Resources"))
                .and_then(|r| crate::pdf_utils::get_dict(doc, r))
                .or_else(|| page_resources(doc, page));
            match resources
                .and_then(|r| crate::pdf_utils::get_dict_entry(doc, r, b"Font"))
                .and_then(|f| crate::pdf_utils::get_dict(doc, f))
                .and_then(|f| f.get(name.as_bytes()).ok())
            {
                Some(lopdf::Object::Dictionary(font)) => decoders.get_direct_with_hooks(
                    doc,
                    format!("direct:{form:?}:{page:?}:{name}"),
                    font,
                    hooks,
                ),
                _ => None,
            }
        }
        _ => None,
    };

    // Zero-allocation fast path when raw text operands were captured into the sidecar.
    if let Some((ops, start, end)) = text_ops {
        let kept = field(TEXT_RUN_STRINGS).and_then(|b| indices_of(crate::leafcode::View::new(b)));
        let total = end - start;
        let run_count = leaf.rects.len();
        leaf.strings = Runs::collect_in(0..run_count, glyphs, |i, out| {
            let entry_idx = match &kept {
                Some(k) => match k.get(i) {
                    Some(&idx) if idx < total => start + idx,
                    _ => return false,
                },
                None if i < total => start + i,
                None => return false,
            };
            match decoder {
                Some(decoder) => {
                    decoder.decode_into(ops.entry_bytes(entry_idx), out);
                    true
                }
                None => false,
            }
        });
        leaf.to_unicode = decoder.is_some_and(|d| d.has_to_unicode_stream());
        // Only build dense group mapping when multiple strings collapse into fewer groups.
        let need_merge = match &kept {
            None => {
                total == run_count && total > 1 && (ops.entry_group(end - 1) as usize) + 1 < total
            }
            Some(k) => k.len() == run_count && k.len() > 1,
        };
        if need_merge {
            let groups: Vec<usize> = match &kept {
                None => (start..end)
                    .map(|idx| ops.entry_group(idx) as usize)
                    .collect(),
                Some(k) => {
                    let mut dense: Vec<(u32, usize)> = Vec::with_capacity(k.len());
                    for &idx in k {
                        if idx >= total {
                            break;
                        }
                        let g = ops.entry_group(start + idx);
                        let next = match dense.last() {
                            Some(&(last, n)) if last == g => n,
                            Some(&(_, n)) => n + 1,
                            None => 0,
                        };
                        dense.push((g, next));
                    }
                    dense.into_iter().map(|(_, n)| n).collect()
                }
            };
            merge_leaf_groups(leaf, &groups);
        }
        return;
    }

    let mut strings = field(OPERANDS)
        .map(|b| string_bytes(crate::leafcode::View::new(b)))
        .unwrap_or_default();
    let mut groups = field(OPERANDS)
        .map(|b| string_groups(crate::leafcode::View::new(b)))
        .unwrap_or_else(|| vec![0]);
    if let Some(kept) =
        field(TEXT_RUN_STRINGS).and_then(|b| indices_of(crate::leafcode::View::new(b)))
    {
        strings = kept
            .iter()
            .filter_map(|&k| strings.get(k).cloned())
            .collect();
        let mut dense = Vec::new();
        for &k in &kept {
            let Some(&g) = groups.get(k) else { break };
            let next = match dense.last() {
                Some(&(last, n)) if last == g => n,
                Some(&(_, n)) => n + 1,
                None => 0,
            };
            dense.push((g, next));
        }
        groups = dense.into_iter().map(|(_, n)| n).collect();
    }
    leaf.strings = Runs::collect_in(0..leaf.rects.len(), glyphs, |i, out| {
        match (decoder, strings.get(i)) {
            (Some(decoder), Some(bytes)) => {
                decoder.decode_into(bytes, out);
                true
            }
            _ => false,
        }
    });
    leaf.to_unicode = decoder.is_some_and(|d| d.has_to_unicode_stream());
    merge_leaf_groups(leaf, &groups);
}

fn merge_leaf_groups(leaf: &mut Leaf, groups: &[usize]) {
    if groups.len() == leaf.rects.len() && groups.last().is_some_and(|&g| g + 1 < groups.len()) {
        let count = groups.last().map_or(0, |&g| g + 1);
        let mut rects = vec![None; count];
        let mut strings: Vec<Option<Vec<Glyph>>> = vec![Some(Vec::new()); count];
        let mut glyph_rects: Vec<Vec<Bounds>> = vec![Vec::new(); count];
        let mut flips: Vec<Option<[bool; 2]>> = vec![None; count];
        for (i, &g) in groups.iter().enumerate() {
            if flips[g].is_none() {
                flips[g] = leaf.flips.get(i).copied();
            }
            if let Some(r) = leaf.rects[i] {
                rects[g] = union(rects[g], r);
            }
            if let Some(r) = leaf.glyph_rects.get(i) {
                glyph_rects[g].extend(r);
            }
            strings[g] = match (strings[g].take(), leaf.strings.get(i)) {
                (Some(mut a), Some(b)) => {
                    a.extend_from_slice(b);
                    Some(a)
                }
                _ => None,
            };
        }
        leaf.rects = Rects::from(rects);
        leaf.strings = strings.into_iter().collect();
        if leaf.glyph_rects.len() == groups.len() {
            leaf.glyph_rects = glyph_rects.into_iter().map(Some).collect();
        }
        if leaf.flips.len() == groups.len() {
            leaf.flips = flips.into_iter().map(Option::unwrap_or_default).collect();
        }
    }
}

fn raw_leaves_with_clips(
    raws: impl Iterator<Item = Raw>,
    table: Vec<Value>,
    fonts: &mut FontShare,
) -> Vec<Leaf> {
    let table: Vec<std::sync::Arc<Value>> = table.into_iter().map(std::sync::Arc::new).collect();
    let mut last: Option<std::sync::Arc<[Mark]>> = None;
    let mut out = Vec::with_capacity(raws.size_hint().0);
    for raw in raws {
        let Some(mut l) = leaf_owned(raw, &table, fonts) else {
            continue;
        };
        match &last {
            Some(marks) if std::sync::Arc::ptr_eq(marks, &l.marks) || **marks == *l.marks => {
                l.marks = marks.clone()
            }
            _ => last = Some(l.marks.clone()),
        }
        out.push(l);
    }
    out
}

fn leaf_owned(
    mut value: Raw,
    table: &[std::sync::Arc<Value>],
    fonts: &mut FontShare,
) -> Option<Leaf> {
    use leaf_key::*;
    let found = Found::of_cached(&value, &KEYS, &mut fonts.leaf_pos);
    let kind = match found.read(KIND, str_of, str_of)? {
        "text" => LeafKind::Text,
        "path" => LeafKind::Path,
        "image" => LeafKind::Image,
        "shading" => LeafKind::Shading,
        "form" => LeafKind::Form,
        _ => return None,
    };
    let rects = match kind {
        LeafKind::Text => match found.read(TEXT_RUNS, run_rects, run_rects) {
            Some(rects) => rects,
            None => {
                let count = found.read(OPERANDS, string_count, string_count).max(1);
                if count == 1 {
                    Rects::One(None)
                } else {
                    Rects::Many(vec![None; count])
                }
            }
        },
        _ => Rects::one(found.read(BOUNDS, rect_of, rect_of).map(|r| {
            match found.read(LINE_WIDTH, f64_of, f64_of) {
                Some(w) if found.read(STROKED, bool_of, bool_of) == Some(true) => {
                    let (hx, hy) = match found.read(CTM, matrix_of, matrix_of) {
                        Some(m) => {
                            let det = (m[0] * m[3] - m[1] * m[2]).abs().sqrt();
                            if det > 0.0 {
                                let h = w / 2.0 / det;
                                (h * m[0].hypot(m[2]), h * m[1].hypot(m[3]))
                            } else {
                                (w / 2.0, w / 2.0)
                            }
                        }
                        None => (w / 2.0, w / 2.0),
                    };
                    Bounds::new(r.left - hx, r.bottom - hy, r.right + hx, r.top + hy)
                }
                _ => r,
            }
        })),
    };
    let clip_shapes = if table.is_empty() {
        Vec::new()
    } else if let Some(ids) = found.read(CLIP_SHAPE_IDS, indices_of, indices_of) {
        let mut shapes = Vec::with_capacity(ids.len());
        shapes.extend(ids.into_iter().filter_map(|i| table.get(i).cloned()));
        shapes
    } else {
        Vec::new()
    };
    let marks = fonts.marks(&value, found.encoded(MARKED_CONTENT));
    let (font, font_object) = fonts.get(&value, found.encoded(FONT_METADATA));
    let (glyph_rects, flips) = if kind == LeafKind::Text {
        (
            found.read(GLYPH_RECTS, run_cells, run_cells),
            found.read(TEXT_RUN_FLIPS, run_flips, run_flips),
        )
    } else {
        (Runs::default(), Vec::new())
    };
    let mut leaf = Leaf {
        kind,
        rects,
        marks,
        artifact: found.read(ARTIFACT, bool_of, bool_of).unwrap_or(false),
        in_form: !found.read(STREAM_OBJECT_ID, null_of, null_of),
        operator: found
            .read(RASTER_OPERATOR, str_of, str_of)
            .or_else(|| found.read(OPERATOR, str_of, str_of))
            .map(lopdf::content::operator_name),
        font_object,
        font,
        raw: Raw::default(),
        clip_shapes,
        strings: Runs::default(),
        glyph_rects,
        fill_rect: std::sync::OnceLock::new(),
        fill_index: std::sync::OnceLock::new(),
        render_cache: std::sync::OnceLock::new(),
        placement: found.read(PLACEMENT, matrix_of, matrix_of),
        flips,
        decode_throws: None,
        to_unicode: false,
    };
    if kind == LeafKind::Text {
        value.remove(
            &["textRuns", "textRunFlips", "glyphOrigins", "glyphRects"],
            &mut fonts.key_lists,
        );
    }
    leaf.raw = value;
    Some(leaf)
}

fn string_count<'a, N: Node<'a>>(operands: N) -> usize {
    string_bytes(operands).len()
}

fn string_bytes<'a, N: Node<'a>>(operands: N) -> Vec<Vec<u8>> {
    let bytes = |v: N| -> Option<Vec<u8>> {
        v.field("bytes")?
            .items()?
            .map(|b| b.u64().map(|b| b as u8))
            .collect()
    };
    let last = operands.items().and_then(|o| o.last());
    match last.map(|l| (l, l.items())) {
        Some((_, Some(items))) => items.filter_map(bytes).collect(),
        Some((other, None)) => bytes(other).into_iter().collect(),
        None => Vec::new(),
    }
}

fn string_groups<'a, N: Node<'a>>(operands: N) -> Vec<usize> {
    let Some(items) = operands
        .items()
        .and_then(|o| o.last())
        .and_then(Node::items)
    else {
        return vec![0];
    };
    let mut groups = Vec::new();
    let mut group = 0usize;
    let mut pending_split = false;
    for item in items {
        if item.field("bytes").is_some() {
            if pending_split && !groups.is_empty() {
                group += 1;
            }
            pending_split = false;
            groups.push(group);
        } else if item.number() {
            pending_split = true;
        }
    }
    groups
}

fn page_resources(doc: &Document, page: ObjectId) -> Option<&lopdf::Dictionary> {
    let mut node = doc.get_dictionary(page).ok();
    for _ in 0..64 {
        let dict = node?;
        if let Some(r) = dict
            .get_opt(b"Resources")
            .and_then(|r| crate::pdf_utils::get_dict(doc, r))
        {
            return Some(r);
        }
        node = dict
            .get_opt(b"Parent")
            .and_then(|p| p.as_reference().ok())
            .and_then(|p| doc.get_dictionary(p).ok());
    }
    None
}

/// Leaves of a Form XObject painted with `ctm` (using default hooks).
pub fn form_leaves(doc: &Document, form: ObjectId, ctm: [f64; 6]) -> Option<Vec<Leaf>> {
    form_leaves_with_hooks(doc, form, ctm, &DEFAULT_HOOKS)
}

/// Leaves of a Form XObject painted with `ctm` and `hooks`.
pub fn form_leaves_with_hooks(
    doc: &Document,
    form: ObjectId,
    ctm: [f64; 6],
    hooks: &dyn ScanHooks,
) -> Option<Vec<Leaf>> {
    crate::walker::form_leaves_with_hooks(doc, form, ctm, hooks)
        .ok()
        .map(|(values, clips)| leaves_with_clips(values, clips))
}

/// Leaves of a tiling pattern cell painted with `matrix` (using default hooks).
pub fn pattern_leaves(doc: &Document, pattern: ObjectId, matrix: [f64; 6]) -> Option<Vec<Leaf>> {
    pattern_leaves_with_hooks(doc, pattern, matrix, &DEFAULT_HOOKS)
}

/// Leaves of a tiling pattern cell painted with `matrix` and `hooks`.
pub fn pattern_leaves_with_hooks(
    doc: &Document,
    pattern: ObjectId,
    matrix: [f64; 6],
    hooks: &dyn ScanHooks,
) -> Option<Vec<Leaf>> {
    crate::walker::pattern_leaves_with_hooks(doc, pattern, matrix, hooks)
        .ok()
        .map(|(values, clips)| leaves_with_clips(values, clips))
}

/// Leaves parsed from raw content bytes with `ctm`, `clip`, and `hooks`.
pub fn content_leaves_with_hooks(
    doc: &Document,
    bytes: &[u8],
    ctm: [f64; 6],
    clip: [f64; 4],
    label: &str,
    hooks: &dyn ScanHooks,
) -> Option<Vec<Leaf>> {
    crate::walker::content_leaves_with_hooks(doc, bytes, ctm, clip, label, hooks)
        .ok()
        .map(|(values, clips)| leaves_with_clips(values, clips))
}

/// Stream objects whose `stream` keyword is followed by a lone CR (ISO 32000-1, 7.3.8.1).
pub fn lone_cr_streams(doc: &Document, bytes: &[u8]) -> HashMap<ObjectId, String> {
    let mut failing = HashMap::new();
    for (&id, object) in &doc.objects {
        let lopdf::Object::Stream(stream) = object else {
            continue;
        };
        if !stream.lone_cr_eol {
            continue;
        }
        let Some(lopdf::xref::XrefEntry::Normal { offset, .. }) = doc.reference_table.get(id.0)
        else {
            continue;
        };
        let start = *offset as usize;
        let Some(at) = bytes
            .get(start..)
            .and_then(|b| b.windows(6).position(|w| w == b"stream"))
        else {
            continue;
        };
        let mut cr = start + at + 6;
        while bytes.get(cr).is_some_and(|&b| matches!(b, b' ' | 9)) {
            cr += 1;
        }
        failing.insert(
            id,
            format!("missing line feed after stream keyword ({})", cr + 2),
        );
    }
    failing
}

/// Diagnostic message for a stream whose `stream` keyword ends in a lone CR.
pub fn lone_cr_defect(id: ObjectId) -> String {
    format!(
        "Stream keyword of object {} {} followed by a lone carriage return (ISO 32000-1, 7.3.8.1)",
        id.0, id.1
    )
}

/// Marker prefix for escaping content-parser exceptions supplied by `ScanHooks::pre_scan`.
pub const PARSE_EXCEPTION: &str = "\u{1}";
/// Marker prefix for pre-computed ISO 32000-1 content syntax defects.
const SYNTAX_DEFECT: &str = "\u{2}";

/// Collects ISO 32000-1 content-stream defects for a page (lone-CR streams, syntax/operator
/// defects, operator state/operand violations, and indirect references inside embedded CMaps).
/// `cmap_references` are the fonts whose CMap holds one.
pub fn content_defects(
    doc: &Document,
    contents: &[ObjectId],
    streams: &[ObjectId],
    failing: &HashMap<ObjectId, String>,
    state_violation: Option<&str>,
    cmap_references: &[&str],
) -> Vec<String> {
    let mut defects = Vec::new();
    let decoded = |id: ObjectId| {
        doc.get_object(id)
            .ok()
            .and_then(|o| o.as_stream().ok())
            .map(|s| {
                crate::pdf_utils::decompress_stream_or_raw(
                    s,
                    crate::pdf_utils::MAX_CONTENT_DECOMPRESSED_BYTES,
                )
            })
    };
    for &id in streams {
        let Some(message) = failing.get(&id) else {
            continue;
        };
        if let Some(defect) = message.strip_prefix(SYNTAX_DEFECT) {
            defects.push(defect.to_string());
            continue;
        }
        if !message.starts_with(PARSE_EXCEPTION) {
            defects.push(lone_cr_defect(id));
            continue;
        }
        let data = if contents.first() == Some(&id) {
            let mut data = Vec::new();
            for (i, &c) in contents.iter().enumerate() {
                if i > 0 {
                    data.push(b'\n');
                }
                data.extend(decoded(c).unwrap_or_default());
            }
            data
        } else {
            decoded(id).unwrap_or_default()
        };
        if let Some(defect) = content_syntax_defect(&data) {
            defects.push(defect);
        }
    }
    if let Some(violation) = state_violation {
        let operator = violation.split('\'').nth(1).unwrap_or("?");
        defects.push(if violation.contains("' needs ") {
            format!("Operator '{operator}' with the wrong number of operands (ISO 32000-1, Annex A)")
        } else if violation.contains(" of the wrong type; ") {
            format!("Operator '{operator}' with an operand of the wrong type (ISO 32000-1, Annex A)")
        } else {
            format!(
                "Operator '{operator}' where the content stream's state does not allow it (ISO 32000-2, Figure 9)"
            )
        });
    }
    let mut seen = std::collections::HashSet::new();
    for font in cmap_references.iter().filter(|f| seen.insert(**f)) {
        defects.push(format!(
            "Embedded CMap of font {} holds an indirect reference (ISO 32000-1, 9.7.5.3)",
            font.replace(':', " ")
        ));
    }
    defects
}

/// Returns true when `op` is a standard PDF content-stream operator (ISO 32000-1, Annex A).
#[inline]
pub(crate) fn is_known_pdf_operator(op: &str) -> bool {
    matches!(
        op,
        "'" | "\""
            | "b"
            | "B"
            | "b*"
            | "B*"
            | "BDC"
            | "BI"
            | "BMC"
            | "BT"
            | "BX"
            | "c"
            | "cm"
            | "cs"
            | "CS"
            | "d"
            | "d0"
            | "d1"
            | "Do"
            | "DP"
            | "EI"
            | "EMC"
            | "ET"
            | "EX"
            | "f"
            | "F"
            | "f*"
            | "g"
            | "G"
            | "gs"
            | "h"
            | "i"
            | "ID"
            | "j"
            | "J"
            | "k"
            | "K"
            | "l"
            | "m"
            | "M"
            | "MP"
            | "n"
            | "q"
            | "Q"
            | "re"
            | "rg"
            | "RG"
            | "ri"
            | "s"
            | "S"
            | "sc"
            | "SC"
            | "scn"
            | "SCN"
            | "sh"
            | "T*"
            | "Tc"
            | "Td"
            | "TD"
            | "Tf"
            | "Tj"
            | "TJ"
            | "TL"
            | "Tm"
            | "Tr"
            | "Ts"
            | "Tw"
            | "Tz"
            | "v"
            | "w"
            | "W"
            | "W*"
            | "y"
    )
}

/// Checks a content stream for strict PDF syntax errors, indirect references (`R`), and unknown
/// operators outside `BX`/`EX`, per ISO 32000-1, 7.8.2 and Annex A.
pub fn content_syntax_defect(data: &[u8]) -> Option<String> {
    let cleaned = crate::walker::nul_as_whitespace(data);
    let mut compatibility = 0usize;
    let mut unknown = None;
    // The operations are not kept: those of a large stream would take many times its size.
    let read = lopdf::content::Operations::for_each_strict::<()>(&cleaned, |op| {
        match op.operator {
            "BX" => compatibility += 1,
            "EX" => compatibility = compatibility.saturating_sub(1),
            operator
                if compatibility == 0 && unknown.is_none() && !is_known_pdf_operator(operator) =>
            {
                unknown = Some(if operator == "R" {
                    "Indirect reference in a content stream (ISO 32000-1, 7.8.2)".to_string()
                } else {
                    format!(
                        "Unknown operator '{operator}' outside a BX/EX section (ISO 32000-1, 7.8.2 and Annex A)"
                    )
                });
            }
            _ => {}
        }
        Ok(())
    });
    if read.is_ok() {
        return unknown;
    }
    let mut first = None;
    let _ = lopdf::content::Operations::for_each_fast::<()>(
        &cleaned,
        Some(&mut |damage, _| {
            first.get_or_insert(damage);
        }),
        |_| Ok(()),
    );
    first.map(syntax_error)
}

/// The finding about a content stream that breaks the syntax rules.
pub(crate) fn syntax_error(damage: lopdf::ObjectDamage) -> String {
    format!("Content stream syntax error: {damage} (ISO 32000-1, 7.8.2)")
}

/// Scans page content streams and Form XObject streams in parallel for ISO 32000-1 syntax
/// and Annex A operator defects.
pub fn invalid_content_streams(doc: &Document, pages: &[ObjectId]) -> HashMap<ObjectId, String> {
    let decoded = |id: ObjectId| {
        doc.get_object(id)
            .ok()
            .and_then(|o| o.as_stream().ok())
            .map(|s| {
                crate::pdf_utils::decompress_stream_or_raw(
                    s,
                    crate::pdf_utils::MAX_CONTENT_DECOMPRESSED_BYTES,
                )
            })
    };
    let compressed = |id: ObjectId| {
        doc.get_object(id)
            .ok()
            .and_then(|o| o.as_stream().ok())
            .map_or(0, |s| s.content.len())
    };
    let page_streams = pages.iter().filter_map(|&page| {
        let contents = doc
            .get_object(page)
            .ok()
            .and_then(|p| p.as_dict().ok())
            .and_then(|p| p.get_opt(b"Contents"))?;
        let ids: Vec<ObjectId> = match contents {
            lopdf::Object::Reference(id) => match doc.get_object(*id) {
                Ok(lopdf::Object::Array(items)) => {
                    items.iter().filter_map(|i| i.as_reference().ok()).collect()
                }
                _ => vec![*id],
            },
            lopdf::Object::Array(items) => {
                items.iter().filter_map(|i| i.as_reference().ok()).collect()
            }
            _ => Vec::new(),
        };
        (!ids.is_empty()).then_some(ids)
    });
    let forms = doc
        .objects
        .iter()
        .filter(|(_, o)| {
            matches!(
                o,
                lopdf::Object::Stream(s)
                    if s.dict.get_opt(b"Subtype").and_then(|s| s.as_name().ok()) == Some(b"Form")
            )
        })
        .map(|(&id, _)| vec![id]);
    let jobs: Vec<Vec<ObjectId>> = page_streams.chain(forms).collect();
    let weights: Vec<usize> = jobs
        .iter()
        .map(|ids| ids.iter().map(|&id| compressed(id)).sum())
        .collect();
    let errors = each_parallel(
        jobs.len(),
        walk_threads(jobs.len()),
        &weights,
        STREAM_BUDGET,
        &|j| {
            let data = match jobs[j].as_slice() {
                &[id] => decoded(id).unwrap_or_default(),
                ids => {
                    let mut joiner = crate::walker::ContentStreamJoiner::new();
                    for &id in ids {
                        joiner.push_owned(decoded(id).unwrap_or_default());
                    }
                    joiner.into_bytes()
                }
            };
            content_syntax_defect(&data)
        },
    );
    let mut failing = HashMap::new();
    for (ids, error) in jobs.iter().zip(errors) {
        if failing.contains_key(&ids[0]) {
            continue;
        }
        if let Some(defect) = error {
            failing.insert(ids[0], format!("{SYNTAX_DEFECT}{defect}"));
        }
    }
    failing
}

const STREAM_BUDGET: usize = 8 << 20;

/// Evaluates `work` across `0..count` in parallel within memory `budget`, returning results
/// in index order and propagating `lopdf::real_parser()` to worker threads.
pub fn each_parallel<T: Send>(
    count: usize,
    threads: usize,
    weights: &[usize],
    budget: usize,
    work: &(dyn Fn(usize) -> T + Sync),
) -> Vec<T> {
    if threads < 2 || count < 2 || cfg!(target_arch = "wasm32") {
        return (0..count).map(work).collect();
    }
    #[cfg(target_arch = "wasm32")]
    {
        let _ = (weights, budget);
        unreachable!()
    }
    #[cfg(not(target_arch = "wasm32"))]
    {
        // Lock-free work-stealing fast path when memory budget does not constrain concurrency
        // (e.g. unit-weight contrast page passes and image-preview encoding).
        if budget == usize::MAX || (budget >= threads && weights.iter().all(|&w| w <= 1)) {
            use std::sync::atomic::{AtomicUsize, Ordering};
            let next = AtomicUsize::new(0);
            let real_parser = lopdf::real_parser();
            let active = threads.min(count);
            let per_worker: Vec<Vec<(usize, std::thread::Result<T>)>> =
                std::thread::scope(|scope| {
                    let handles: Vec<_> = (0..active)
                        .map(|_| {
                            let next = &next;
                            scope.spawn(move || {
                                lopdf::set_real_parser(real_parser);
                                let mut mine = Vec::new();
                                loop {
                                    let index = next.fetch_add(1, Ordering::Relaxed);
                                    if index >= count {
                                        break;
                                    }
                                    let res = std::panic::catch_unwind(
                                        std::panic::AssertUnwindSafe(|| work(index)),
                                    );
                                    mine.push((index, res));
                                }
                                mine
                            })
                        })
                        .collect();
                    handles
                        .into_iter()
                        .map(|h| h.join().unwrap_or_else(|p| std::panic::resume_unwind(p)))
                        .collect()
                });
            let mut slots: Vec<Option<std::thread::Result<T>>> = (0..count).map(|_| None).collect();
            for chunk in per_worker {
                for (index, res) in chunk {
                    slots[index] = Some(res);
                }
            }
            return slots
                .into_iter()
                .map(|slot| {
                    slot.expect("every item evaluated")
                        .unwrap_or_else(|panic| std::panic::resume_unwind(panic))
                })
                .collect();
        }
        use std::sync::{Condvar, Mutex};
        let shared = (
            Mutex::new((
                0usize,
                0usize,
                Vec::<(usize, std::thread::Result<T>)>::with_capacity(count),
            )),
            Condvar::new(),
        );
        let real_parser = lopdf::real_parser();
        std::thread::scope(|scope| {
            for _ in 0..threads {
                scope.spawn(|| {
                    lopdf::set_real_parser(real_parser);
                    let (lock, wake) = &shared;
                    loop {
                        let index = {
                            let mut state = lock.lock().unwrap_or_else(|e| e.into_inner());
                            loop {
                                if state.0 >= count {
                                    return;
                                }
                                if state.1 == 0 || state.1 + weights[state.0] <= budget {
                                    break;
                                }
                                state = wake.wait(state).unwrap_or_else(|e| e.into_inner());
                            }
                            state.1 += weights[state.0];
                            state.0 += 1;
                            state.0 - 1
                        };
                        let result =
                            std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| work(index)));
                        let mut state = lock.lock().unwrap_or_else(|e| e.into_inner());
                        state.1 -= weights[index];
                        state.2.push((index, result));
                        drop(state);
                        wake.notify_all();
                    }
                });
            }
        });
        let (_, _, mut results) = shared.0.into_inner().unwrap_or_else(|e| e.into_inner());
        results.sort_by_key(|(index, _)| *index);
        results
            .into_iter()
            .map(|(_, result)| result.unwrap_or_else(|panic| std::panic::resume_unwind(panic)))
            .collect()
    }
}

/// Checks whether a Type0 font's embedded `/Encoding` CMap stream contains an indirect
/// PDF reference (`n g R`), which is invalid PostScript (ISO 32000-1, 9.7.5.3).
fn cmap_has_reference(doc: &Document, cmaps: &CMaps, font: &str) -> bool {
    let id = font.split_once(':');
    let id = id.and_then(|(n, g)| Some((n.parse().ok()?, g.parse().ok()?)));
    let Some(font) = id.and_then(|id: ObjectId| doc.get_dictionary(id).ok()) else {
        return false;
    };
    let subtype = font.get_opt(b"Subtype").and_then(|s| s.as_name().ok());
    subtype == Some(b"Type0")
        && cmaps
            .embedded(doc, font, b"Encoding")
            .is_some_and(|cmap| cmap.has_reference)
}

pub fn load(doc: &Document, pages: &[ObjectId]) -> Vec<PageContent> {
    load_with_hooks(doc, pages, &HashMap::new(), &DEFAULT_HOOKS)
}

pub fn load_with(
    doc: &Document,
    pages: &[ObjectId],
    failing: &HashMap<ObjectId, String>,
) -> Vec<PageContent> {
    load_with_hooks(doc, pages, failing, &DEFAULT_HOOKS)
}

pub fn load_with_hooks(
    doc: &Document,
    pages: &[ObjectId],
    failing: &HashMap<ObjectId, String>,
    hooks: &dyn ScanHooks,
) -> Vec<PageContent> {
    load_pages(
        doc,
        pages,
        failing,
        walk_threads(pages.len()),
        walk_budget(),
        Limits {
            kept_bytes: page_budget::MAX_KEPT_BYTES,
            work: page_budget::max_work(stream_bytes(doc)),
        },
        hooks,
    )
}

/// Limits for the content of all pages, see [`PageBudget`].
#[derive(Clone, Copy)]
struct Limits {
    kept_bytes: u64,
    work: u64,
}

/// The first pages, as long as they are within both limits.
struct KeptPages {
    memory: PageBudget,
    work: PageBudget,
    pages: BTreeMap<usize, std::thread::Result<PageContent>>,
}

impl KeptPages {
    fn new(limits: Limits) -> Self {
        Self {
            memory: PageBudget::new(limits.kept_bytes),
            work: PageBudget::new(limits.work),
            pages: BTreeMap::new(),
        }
    }

    fn end(&self) -> usize {
        self.memory.end().min(self.work.end())
    }

    fn keeps(&self, page: usize) -> bool {
        page < self.end()
    }

    fn wastes(&self) -> bool {
        self.memory.wastes() || self.work.wastes()
    }

    /// Adds a page that was read. Returns the pages that are past a limit now.
    #[must_use = "it takes time to drop them"]
    fn add(
        &mut self,
        index: usize,
        page: std::thread::Result<PageContent>,
        cost: u64,
        share: &PageShare<'_>,
    ) -> BTreeMap<usize, std::thread::Result<PageContent>> {
        self.memory.add(index, cost + share.extra());
        self.work.add(index, share.work());
        self.pages.insert(index, page);
        self.pages.split_off(&self.end())
    }

    /// All `count` pages of the document. Those past a limit are empty.
    fn into_pages(mut self, count: usize) -> Vec<PageContent> {
        (0..count)
            .map(|index| match self.pages.remove(&index) {
                Some(page) => page.unwrap_or_else(|panic| std::panic::resume_unwind(panic)),
                None => {
                    assert!(!self.keeps(index), "every page is read");
                    PageContent::past_limit(index)
                }
            })
            .collect()
    }
}

/// Size of all streams in the file.
fn stream_bytes(doc: &Document) -> u64 {
    let streams = doc.objects.values().filter_map(|o| o.as_stream().ok());
    streams.map(|s| s.content.len() as u64).sum()
}

fn load_pages(
    doc: &Document,
    pages: &[ObjectId],
    failing: &HashMap<ObjectId, String>,
    threads: usize,
    budget: usize,
    limits: Limits,
    hooks: &dyn ScanHooks,
) -> Vec<PageContent> {
    let mut kept = KeptPages::new(limits);
    let room = Reading::new(page_budget::MAX_READING_BYTES);
    let threads = if cfg!(target_arch = "wasm32") || pages.len() < 2 {
        0
    } else {
        threads.min(pages.len())
    };
    let all_fonts = SharedFonts::default();
    let reading = crate::walker::DocumentReading::default();
    if threads == 0 {
        let mut builder = PageBuilder::new(&all_fonts, &reading.font_values.cmaps);
        for index in 0..pages.len() {
            crate::wasm_memory::grow_ahead();
            if !kept.keeps(index) {
                break;
            }
            let share = room.page(index);
            let walked = crate::walker::validator_inventory_batch_with_hooks(
                doc,
                pages,
                index as u32,
                &reading,
                &share,
                hooks,
            );
            let mut page = builder.build(doc, pages, failing, index, walked, hooks);
            page.leaves.shrink_to_fit();
            let cost = page_budget::cost(&page);
            drop(kept.add(index, Ok(page), cost, &share));
        }
        return kept.into_pages(pages.len());
    }
    #[cfg(target_arch = "wasm32")]
    {
        let _ = budget;
        unreachable!()
    }
    #[cfg(not(target_arch = "wasm32"))]
    {
        use std::sync::{Condvar, Mutex};
        let weights: Vec<usize> = pages.iter().map(|&page| page_weight(doc, page)).collect();
        let small_limit = budget / 32;
        struct WalkGuard<'a> {
            queue: &'a (Mutex<PageQueue>, Condvar),
            weight: usize,
            released: bool,
        }
        impl WalkGuard<'_> {
            fn release(&mut self) {
                if self.released {
                    return;
                }
                self.released = true;
                let (lock, wake) = self.queue;
                let mut q = lock.lock().unwrap_or_else(|e| e.into_inner());
                q.working -= 1;
                q.in_flight_weight -= self.weight;
                drop(q);
                wake.notify_all();
            }
        }
        impl Drop for WalkGuard<'_> {
            fn drop(&mut self) {
                self.release();
            }
        }
        let queue = (
            Mutex::new(PageQueue::new(weights, budget, small_limit)),
            Condvar::new(),
        );
        let builds = Builds::default();
        let kept = Mutex::new(kept);
        let real_parser = lopdf::real_parser();
        std::thread::scope(|scope| {
            let handles: Vec<_> = (0..threads)
                .map(|_| {
                    let queue = &queue;
                    let builds = &builds;
                    let kept = &kept;
                    let room = &room;
                    let all_fonts = &all_fonts;
                    let reading = &reading;
                    scope.spawn(move || {
                        lopdf::set_real_parser(real_parser);
                        let mut builder = PageBuilder::new(all_fonts, &reading.font_values.cmaps);
                        let kept = || kept.lock().unwrap_or_else(|e| e.into_inner());
                        let (lock, wake) = queue;
                        loop {
                            let from_first = kept().wastes();
                            let (page_idx, w) = {
                                let mut q = lock.lock().unwrap_or_else(|e| e.into_inner());
                                loop {
                                    match q.take(from_first) {
                                        Next::Page(page, weight) => break (page, weight),
                                        Next::Wait => {
                                            q = wake.wait(q).unwrap_or_else(|e| e.into_inner());
                                        }
                                        Next::Done => return,
                                    }
                                }
                            };
                            let share = room.page(page_idx);
                            let res =
                                std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                                    let mut guard = WalkGuard {
                                        queue,
                                        weight: w,
                                        released: false,
                                    };
                                    if !kept().keeps(page_idx) {
                                        return PageContent::past_limit(page_idx);
                                    }
                                    let walked =
                                        crate::walker::validator_inventory_batch_with_hooks(
                                            doc,
                                            pages,
                                            page_idx as u32,
                                            reading,
                                            &share,
                                            hooks,
                                        );
                                    if !kept().keeps(page_idx) {
                                        return PageContent::past_limit(page_idx);
                                    }
                                    let mut page = {
                                        let _slot = builds.enter(w, budget, small_limit);
                                        guard.release();
                                        builder.build(doc, pages, failing, page_idx, walked, hooks)
                                    };
                                    page.leaves.shrink_to_fit();
                                    page
                                }));
                            let cost = res.as_ref().map_or(0, page_budget::cost);
                            let past = kept().add(page_idx, res, cost, &share);
                            // Before the pages that wait for this one go on.
                            room.stop_at(kept().end());
                            drop(past);
                            drop(share);
                        }
                    })
                })
                .collect();
            for handle in handles {
                handle
                    .join()
                    .unwrap_or_else(|p| std::panic::resume_unwind(p));
            }
        });
        let kept = kept.into_inner().unwrap_or_else(|e| e.into_inner());
        kept.into_pages(pages.len())
    }
}

/// The pages still to read. The heaviest come first, so that they overlap with all lighter ones
/// instead of ending last. While the next heavy page would exceed the budget, small ones are taken
/// from the other end, so that no thread is idle behind a giant page.
#[cfg(not(target_arch = "wasm32"))]
struct PageQueue {
    weights: Vec<usize>,
    /// The pages by weight, of which `front..back` are left.
    order: Vec<usize>,
    front: usize,
    back: usize,
    taken: Vec<bool>,
    /// The pages before this one are taken.
    first: usize,
    working: usize,
    in_flight_weight: usize,
    budget: usize,
    small_limit: usize,
}

#[cfg(not(target_arch = "wasm32"))]
enum Next {
    /// A page and its weight.
    Page(usize, usize),
    /// Until another page is done.
    Wait,
    Done,
}

#[cfg(not(target_arch = "wasm32"))]
impl PageQueue {
    fn new(weights: Vec<usize>, budget: usize, small_limit: usize) -> Self {
        let mut order: Vec<usize> = (0..weights.len()).collect();
        order.sort_by(|&a, &b| weights[b].cmp(&weights[a]).then_with(|| a.cmp(&b)));
        Self {
            front: 0,
            back: order.len(),
            taken: vec![false; order.len()],
            first: 0,
            working: 0,
            in_flight_weight: 0,
            weights,
            order,
            budget,
            small_limit,
        }
    }

    /// `from_first`: takes the pages in their order. Once much was read in vain, because pages
    /// past a limit were heavy and came first, this keeps the work within a few times the limit.
    fn take(&mut self, from_first: bool) -> Next {
        while self.front < self.back && self.taken[self.order[self.front]] {
            self.front += 1;
        }
        while self.front < self.back && self.taken[self.order[self.back - 1]] {
            self.back -= 1;
        }
        if self.front == self.back {
            return Next::Done;
        }
        while self.taken[self.first] {
            self.first += 1;
        }
        let small = |weight| self.small_limit > 0 && weight <= self.small_limit;
        let fits = |weight| {
            self.working == 0 || self.in_flight_weight + weight <= self.budget || small(weight)
        };
        let last = self.order[self.back - 1];
        let next = if from_first {
            self.first
        } else {
            self.order[self.front]
        };
        let page = if fits(self.weights[next]) {
            next
        } else if !from_first && small(self.weights[last]) {
            last
        } else {
            return Next::Wait;
        };
        self.taken[page] = true;
        self.working += 1;
        self.in_flight_weight += self.weights[page];
        Next::Page(page, self.weights[page])
    }
}

#[cfg(not(target_arch = "wasm32"))]
#[derive(Default)]
struct Builds {
    state: std::sync::Mutex<(usize, usize)>,
    changed: std::sync::Condvar,
}

#[cfg(not(target_arch = "wasm32"))]
impl Builds {
    fn enter(&self, weight: usize, budget: usize, small_limit: usize) -> BuildSlot<'_> {
        let mut s = self.state.lock().unwrap_or_else(|e| e.into_inner());
        while s.1 > 0 && s.0 + weight > budget && !(small_limit > 0 && weight <= small_limit) {
            s = self.changed.wait(s).unwrap_or_else(|e| e.into_inner());
        }
        s.0 += weight;
        s.1 += 1;
        BuildSlot {
            builds: self,
            weight,
        }
    }
}

#[cfg(not(target_arch = "wasm32"))]
struct BuildSlot<'b> {
    builds: &'b Builds,
    weight: usize,
}

#[cfg(not(target_arch = "wasm32"))]
impl Drop for BuildSlot<'_> {
    fn drop(&mut self) {
        let mut s = self.builds.state.lock().unwrap_or_else(|e| e.into_inner());
        s.0 -= self.weight;
        s.1 -= 1;
        drop(s);
        self.builds.changed.notify_all();
    }
}

struct PageBuilder {
    decoders: Decoders,
    cmaps: Arc<CMaps>,
    throws: HashMap<String, Option<&'static str>>,
    cmap_references: HashMap<String, bool>,
    fonts: FontShare,
    glyphs: Vec<Glyph>,
}

impl PageBuilder {
    fn new(fonts: &SharedFonts, cmaps: &Arc<CMaps>) -> Self {
        Self {
            decoders: Decoders::sharing(cmaps.clone()),
            cmaps: cmaps.clone(),
            throws: HashMap::new(),
            cmap_references: HashMap::new(),
            fonts: FontShare::sharing(fonts),
            glyphs: Vec::new(),
        }
    }

    fn cmap_has_reference(&mut self, doc: &Document, font: &str) -> bool {
        if let Some(&known) = self.cmap_references.get(font) {
            return known;
        }
        let found = cmap_has_reference(doc, &self.cmaps, font);
        self.cmap_references.insert(font.to_string(), found);
        found
    }

    fn build(
        &mut self,
        doc: &Document,
        pages: &[ObjectId],
        failing: &HashMap<ObjectId, String>,
        index: usize,
        walked: Walked,
        hooks: &dyn ScanHooks,
    ) -> PageContent {
        let page_number = index as u32 + 1;
        let drop_unparsable = hooks.rule_policy().drop_unparsable_pages;
        match walked {
            Ok((mut inventory, mut batch, text_ops)) => {
                let clips = match inventory["clipShapes"].take() {
                    Value::Array(c) => c,
                    _ => Vec::new(),
                };
                let clip_table: Vec<std::sync::Arc<Value>> =
                    clips.into_iter().map(std::sync::Arc::new).collect();
                let kl_count = batch.key_lists().len();
                let leaf_pos_table: Vec<[Option<usize>; 17]> = batch
                    .key_lists()
                    .iter()
                    .map(|kl| crate::leafcode::key_positions(kl, &leaf_key::KEYS))
                    .collect();
                let mut str_pos_table: Vec<Option<[Option<usize>; 4]>> = vec![None; kl_count];
                let mut last_marks: Option<std::sync::Arc<[Mark]>> = None;
                let batch_len = batch.len();
                let mut leaves: Vec<Leaf> = Vec::with_capacity(batch_len);
                let mut leaf_rec_indices: Vec<usize> = Vec::with_capacity(batch_len);
                #[cfg(not(target_arch = "wasm32"))]
                let par_workers = if batch_len >= 65_536 {
                    std::thread::available_parallelism()
                        .map_or(1, usize::from)
                        .min(8)
                        .min(batch_len / 16_384)
                } else {
                    1
                };
                #[cfg(target_arch = "wasm32")]
                let par_workers = 1usize;

                if par_workers >= 2 {
                    #[cfg(not(target_arch = "wasm32"))]
                    {
                        let chunk_size = batch_len.div_ceil(par_workers);
                        let batch_ref = &batch;
                        let pos_ref = &leaf_pos_table;
                        let clip_ref = &clip_table;
                        let ops_ref = &text_ops;
                        let all_fonts = &self.fonts.all;
                        let chunks: Vec<(Vec<Leaf>, Vec<usize>, Vec<usize>)> =
                            std::thread::scope(|scope| {
                                let mut handles = Vec::with_capacity(par_workers);
                                for w in 0..par_workers {
                                    let start = w * chunk_size;
                                    if start >= batch_len {
                                        break;
                                    }
                                    let end = (start + chunk_size).min(batch_len);
                                    handles.push(scope.spawn(move || {
                                        let mut local_fonts = FontShare::sharing(all_fonts);
                                        let mut ops_cursor = ops_ref.cursor_at(start);
                                        let mut local_leaves = Vec::with_capacity(end - start);
                                        let mut local_indices = Vec::with_capacity(end - start);
                                        let mut local_dropped = Vec::new();
                                        for i in start..end {
                                            let sidecar_range =
                                                ops_ref.next_for_leaf(i, &mut ops_cursor);
                                            let rec = batch_ref.get(i);
                                            let lpos = &pos_ref[rec.key_list_id()];
                                            let Some(mut l) = leaf_from_record_ref(
                                                rec,
                                                lpos,
                                                clip_ref,
                                                &mut local_fonts,
                                                sidecar_range.map(|(s, e)| e - s),
                                            ) else {
                                                local_dropped.push(i);
                                                continue;
                                            };
                                            if !l.clip_shapes.is_empty() {
                                                l.compact();
                                            }
                                            local_leaves.push(l);
                                            local_indices.push(i);
                                        }
                                        (local_leaves, local_indices, local_dropped)
                                    }));
                                }
                                handles
                                    .into_iter()
                                    .map(|h| {
                                        h.join().unwrap_or_else(|p| std::panic::resume_unwind(p))
                                    })
                                    .collect()
                            });
                        let mut ops_cursor = 0usize;
                        let mut last_mapped_ptr: Option<usize> = None;
                        for (mut chunk_leaves, chunk_indices, chunk_dropped) in chunks {
                            for idx in chunk_dropped {
                                batch.mark_dropped(idx);
                            }
                            for (l, &i) in chunk_leaves.iter_mut().zip(&chunk_indices) {
                                if !l.marks.is_empty() {
                                    let ptr =
                                        std::sync::Arc::as_ptr(&l.marks) as *const () as usize;
                                    match &last_marks {
                                        Some(marks) if std::sync::Arc::ptr_eq(marks, &l.marks) => {}
                                        Some(marks) if last_mapped_ptr == Some(ptr) => {
                                            l.marks = marks.clone();
                                        }
                                        Some(marks) if **marks == *l.marks => {
                                            last_mapped_ptr = Some(ptr);
                                            l.marks = marks.clone();
                                        }
                                        _ => {
                                            last_mapped_ptr = None;
                                            last_marks = Some(l.marks.clone());
                                        }
                                    }
                                }
                                if l.kind == LeafKind::Text {
                                    let sidecar_range = text_ops.next_for_leaf(i, &mut ops_cursor);
                                    let rec = batch.get(i);
                                    let kl = rec.key_list_id();
                                    let spos = *str_pos_table[kl].get_or_insert_with(|| {
                                        crate::leafcode::key_positions(
                                            rec.keys(),
                                            &string_key::KEYS,
                                        )
                                    });
                                    decode_strings_from_ref(
                                        doc,
                                        &mut self.decoders,
                                        &mut self.glyphs,
                                        rec,
                                        &spos,
                                        l,
                                        pages[index],
                                        hooks,
                                        sidecar_range.map(|(s, e)| (&text_ops, s, e)),
                                    );
                                    if let Some(font) = l.font_object.as_deref() {
                                        l.decode_throws = match self.throws.get(font) {
                                            Some(&known) => known,
                                            None => {
                                                *self.throws.entry(font.to_string()).or_insert_with(
                                                    || hooks.text_decoding_throws(doc, font),
                                                )
                                            }
                                        };
                                    }
                                    l.compact();
                                    batch.mark_strip_text_runs(i);
                                }
                            }
                            leaves.append(&mut chunk_leaves);
                            leaf_rec_indices.extend_from_slice(&chunk_indices);
                        }
                    }
                } else {
                    let mut ops_cursor = 0usize;
                    for i in 0..batch_len {
                        let sidecar_range = text_ops.next_for_leaf(i, &mut ops_cursor);
                        let rec = batch.get(i);
                        let kl = rec.key_list_id();
                        let lpos = &leaf_pos_table[kl];
                        let Some(mut l) = leaf_from_record_ref(
                            rec,
                            lpos,
                            &clip_table,
                            &mut self.fonts,
                            sidecar_range.map(|(s, e)| e - s),
                        ) else {
                            batch.mark_dropped(i);
                            continue;
                        };
                        match &last_marks {
                            Some(marks) if std::sync::Arc::ptr_eq(marks, &l.marks) => {}
                            Some(marks) if **marks == *l.marks => {
                                l.marks = marks.clone();
                            }
                            _ => last_marks = Some(l.marks.clone()),
                        }
                        if l.kind == LeafKind::Text {
                            let spos = *str_pos_table[kl].get_or_insert_with(|| {
                                crate::leafcode::key_positions(rec.keys(), &string_key::KEYS)
                            });
                            decode_strings_from_ref(
                                doc,
                                &mut self.decoders,
                                &mut self.glyphs,
                                rec,
                                &spos,
                                &mut l,
                                pages[index],
                                hooks,
                                sidecar_range.map(|(s, e)| (&text_ops, s, e)),
                            );
                            if let Some(font) = l.font_object.as_deref() {
                                l.decode_throws = match self.throws.get(font) {
                                    Some(&known) => known,
                                    None => *self
                                        .throws
                                        .entry(font.to_string())
                                        .or_insert_with(|| hooks.text_decoding_throws(doc, font)),
                                };
                            }
                            batch.mark_strip_text_runs(i);
                            l.compact();
                        } else if !l.clip_shapes.is_empty() {
                            l.compact();
                        }
                        leaves.push(l);
                        leaf_rec_indices.push(i);
                    }
                }
                let mut sequences: HashMap<(Option<String>, i64), Vec<usize>> = HashMap::new();
                for seq in inventory["markedSequences"]
                    .as_array()
                    .into_iter()
                    .flatten()
                {
                    if let Some(mcid) = seq["mcid"].as_i64() {
                        sequences
                            .entry((text(&seq["streamObjectId"]), mcid))
                            .or_default();
                    }
                }
                for (i, l) in leaves.iter().enumerate() {
                    for m in l.marks.iter() {
                        if let Some(mcid) = m.mcid {
                            sequences
                                .entry((m.stream.clone(), mcid))
                                .or_default()
                                .push(i);
                        }
                    }
                }
                let contents: Vec<ObjectId> = doc
                    .get_object(pages[index])
                    .ok()
                    .and_then(|p| p.as_dict().ok())
                    .and_then(|p| p.get_opt(b"Contents"))
                    .map(|c| match c {
                        lopdf::Object::Reference(id) => match doc.get_object(*id) {
                            Ok(lopdf::Object::Array(items)) => {
                                items.iter().filter_map(|i| i.as_reference().ok()).collect()
                            }
                            _ => vec![*id],
                        },
                        lopdf::Object::Array(items) => {
                            items.iter().filter_map(|i| i.as_reference().ok()).collect()
                        }
                        _ => Vec::new(),
                    })
                    .unwrap_or_default();
                let obj_id_pos: Vec<Option<usize>> = batch
                    .key_lists()
                    .iter()
                    .map(|kl| kl.iter().rposition(|k| k.as_str() == "objectId"))
                    .collect();
                let painted = || {
                    batch
                        .iter()
                        .filter(|r| r.kept())
                        .filter_map(|r| {
                            let pos = obj_id_pos[r.key_list_id()]?;
                            str_of(crate::leafcode::View::new(r.value_bytes(pos)))
                        })
                        .filter_map(|id| id.split_once(':'))
                        .filter_map(|(n, g)| Some((n.parse().ok()?, g.parse().ok()?)))
                };
                let mut walker_failing: Option<HashMap<ObjectId, String>> = None;
                if !drop_unparsable {
                    if let Some(map) = inventory["streamSyntaxDefects"].as_object() {
                        if !map.is_empty() {
                            let mut merged = failing.clone();
                            for (key, val) in map {
                                let Some(defect) = val.as_str() else {
                                    continue;
                                };
                                let id = if key.is_empty() {
                                    contents.first().copied()
                                } else {
                                    key.split_once(':')
                                        .and_then(|(n, g)| Some((n.parse().ok()?, g.parse().ok()?)))
                                };
                                if let Some(id) = id {
                                    merged
                                        .entry(id)
                                        .or_insert_with(|| format!("{SYNTAX_DEFECT}{defect}"));
                                }
                            }
                            walker_failing = Some(merged);
                        }
                    }
                }
                let eff_failing = walker_failing.as_ref().unwrap_or(failing);
                let unparsable = contents
                    .iter()
                    .find_map(|id| eff_failing.get(id).cloned())
                    .or_else(|| text(&inventory["operatorStateViolation"]))
                    .or_else(|| {
                        if eff_failing.is_empty() {
                            None
                        } else {
                            painted().find_map(|id: ObjectId| eff_failing.get(&id).cloned())
                        }
                    });
                let (unparsable, unparsable_escapes) = match unparsable {
                    Some(m) => (
                        Some(
                            m.trim_start_matches(PARSE_EXCEPTION)
                                .trim_start_matches(SYNTAX_DEFECT)
                                .to_string(),
                        ),
                        m.starts_with(PARSE_EXCEPTION),
                    ),
                    None => match leaves
                        .iter()
                        .filter_map(|l| l.font_object.as_deref())
                        .find(|f| self.cmap_has_reference(doc, f))
                    {
                        Some(_) => (
                            Some(
                                "found reference while parsing but no indirect object repository set"
                                    .to_string(),
                            ),
                            true,
                        ),
                        None => (None, false),
                    },
                };
                let (unparsable, unparsable_escapes, content_defects) =
                    if drop_unparsable || unparsable.is_none() {
                        (unparsable, unparsable_escapes, Vec::new())
                    } else {
                        let streams: Vec<ObjectId> =
                            contents.iter().copied().chain(painted()).collect();
                        let cmap_references: Vec<&str> = leaves
                            .iter()
                            .filter_map(|l| l.font_object.as_deref())
                            .filter(|f| self.cmap_has_reference(doc, f))
                            .collect();
                        (
                            None,
                            false,
                            content_defects(
                                doc,
                                &contents,
                                &streams,
                                eff_failing,
                                text(&inventory["operatorStateViolation"]).as_deref(),
                                &cmap_references,
                            ),
                        )
                    };
                if unparsable.is_some() {
                    leaves.clear();
                    sequences.clear();
                } else if !leaves.is_empty() {
                    // Fields already extracted onto typed `Leaf` members do not need to be
                    // hashed or retained inside `packed::Data`. On text-free pages in default
                    // mode, contrast backdrop path geometry is also never read.
                    const EXTRACTED_KEYS: [&str; 13] = [
                        "kind",
                        "bounds",
                        "markedContent",
                        "artifact",
                        "fontMetadata",
                        "clipShapeIds",
                        "placement",
                        "operands",
                        "textRunStrings",
                        "textRuns",
                        "textRunFlips",
                        "glyphOrigins",
                        "glyphRects",
                    ];
                    const EXTRACTED_DEFAULT_KEYS: [&str; 15] = [
                        "kind",
                        "bounds",
                        "markedContent",
                        "artifact",
                        "fontMetadata",
                        "clipShapeIds",
                        "placement",
                        "operands",
                        "textRunStrings",
                        "textRuns",
                        "textRunFlips",
                        "glyphOrigins",
                        "glyphRects",
                        "operator",
                        "rasterOperator",
                    ];
                    const EXTRACTED_NO_TEXT_KEYS: [&str; 20] = [
                        "kind",
                        "bounds",
                        "markedContent",
                        "artifact",
                        "fontMetadata",
                        "clipShapeIds",
                        "placement",
                        "operands",
                        "textRunStrings",
                        "textRuns",
                        "textRunFlips",
                        "glyphOrigins",
                        "glyphRects",
                        "operator",
                        "rasterOperator",
                        "subpaths",
                        "strokeSubpaths",
                        "strokeClosed",
                        "inlineImage",
                        "clipBounds",
                    ];
                    let has_text = leaves.iter().any(|l| l.kind == LeafKind::Text);
                    if !hooks.retain_path_details() && !has_text {
                        for (leaf_idx, l) in leaves.iter().enumerate() {
                            if matches!(l.kind, LeafKind::Path | LeafKind::Image)
                                && !l.in_form
                                && l.placement.is_none()
                            {
                                batch.mark_drop_ctm(leaf_rec_indices[leaf_idx]);
                            }
                        }
                    } else if !hooks.retain_path_details() && has_text {
                        // Prune contrast-only path and inline-image payloads (`subpaths`,
                        // `strokeSubpaths`, `strokeClosed`, `inlineImage`) for leaves painted
                        // after the last visible text leaf or whose padded bounds do not overlap
                        // any occupied cell of a 256x256 bitgrid covering the page's visible text.
                        let mut last_visible_text: Option<usize> = None;
                        let mut prunable_before_text = 0usize;
                        let mut seen_prunable = 0usize;
                        let mut roi: Option<[f64; 4]> = None;
                        let mut add_roi = |b: Bounds| {
                            let x0 = b.left.min(b.right);
                            let y0 = b.bottom.min(b.top);
                            let x1 = b.left.max(b.right);
                            let y1 = b.bottom.max(b.top);
                            if !(x1 > x0 && y1 > y0) {
                                return;
                            }
                            roi = Some(match roi {
                                None => [x0, y0, x1, y1],
                                Some(cur) => [
                                    cur[0].min(x0),
                                    cur[1].min(y0),
                                    cur[2].max(x1),
                                    cur[3].max(y1),
                                ],
                            });
                        };
                        for (leaf_idx, l) in leaves.iter().enumerate() {
                            if matches!(l.kind, LeafKind::Path | LeafKind::Image) {
                                seen_prunable += 1;
                                continue;
                            }
                            if l.kind != LeafKind::Text || l.artifact {
                                continue;
                            }
                            last_visible_text = Some(leaf_idx);
                            prunable_before_text = seen_prunable;
                            for r in l.rects.iter().flatten() {
                                add_roi(*r);
                            }
                            for g in l.glyph_rects.items() {
                                add_roi(*g);
                            }
                        }
                        if seen_prunable > 0 {
                            let padded_roi = (prunable_before_text > 0)
                                .then(|| {
                                    roi.map(|r| [r[0] - 4.0, r[1] - 4.0, r[2] + 4.0, r[3] + 4.0])
                                })
                                .flatten();
                            #[allow(clippy::large_enum_variant)]
                            enum TextGrid {
                                Small([u64; 64]),
                                Fine(Box<[[u64; 4]; 256]>),
                            }
                            let text_grid = padded_roi.map(|r| {
                                if prunable_before_text < 1024 {
                                    let inv_w = 64.0 / (r[2] - r[0]);
                                    let inv_h = 64.0 / (r[3] - r[1]);
                                    let mut grid = [0u64; 64];
                                    let mut mark_box = |b: Bounds| {
                                        let bx0 = b.left.min(b.right) - 4.0;
                                        let by0 = b.bottom.min(b.top) - 4.0;
                                        let bx1 = b.left.max(b.right) + 4.0;
                                        let by1 = b.bottom.max(b.top) + 4.0;
                                        if bx1 <= r[0] || bx0 >= r[2] || by1 <= r[1] || by0 >= r[3]
                                        {
                                            return;
                                        }
                                        let c0 = (((bx0 - r[0]) * inv_w).floor() as isize)
                                            .clamp(0, 63)
                                            as usize;
                                        let c1 = (((bx1 - r[0]) * inv_w).floor() as isize)
                                            .clamp(0, 63)
                                            as usize;
                                        let r0 = (((by0 - r[1]) * inv_h).floor() as isize)
                                            .clamp(0, 63)
                                            as usize;
                                        let r1 = (((by1 - r[1]) * inv_h).floor() as isize)
                                            .clamp(0, 63)
                                            as usize;
                                        let mask = (u64::MAX >> (63 - (c1 - c0))) << c0;
                                        for row in &mut grid[r0..=r1] {
                                            *row |= mask;
                                        }
                                    };
                                    for l in &leaves {
                                        if l.kind != LeafKind::Text || l.artifact {
                                            continue;
                                        }
                                        for rect in l.rects.iter().flatten() {
                                            mark_box(*rect);
                                        }
                                        for g in l.glyph_rects.items() {
                                            mark_box(*g);
                                        }
                                    }
                                    (r, inv_w, inv_h, TextGrid::Small(grid))
                                } else {
                                    let inv_w = 256.0 / (r[2] - r[0]);
                                    let inv_h = 256.0 / (r[3] - r[1]);
                                    let mut grid = Box::new([[0u64; 4]; 256]);
                                    let mut mark_box = |b: Bounds| {
                                        let bx0 = b.left.min(b.right) - 4.0;
                                        let by0 = b.bottom.min(b.top) - 4.0;
                                        let bx1 = b.left.max(b.right) + 4.0;
                                        let by1 = b.bottom.max(b.top) + 4.0;
                                        if bx1 <= r[0] || bx0 >= r[2] || by1 <= r[1] || by0 >= r[3]
                                        {
                                            return;
                                        }
                                        let c0 = (((bx0 - r[0]) * inv_w).floor() as isize)
                                            .clamp(0, 255)
                                            as usize;
                                        let c1 = (((bx1 - r[0]) * inv_w).floor() as isize)
                                            .clamp(0, 255)
                                            as usize;
                                        let r0 = (((by0 - r[1]) * inv_h).floor() as isize)
                                            .clamp(0, 255)
                                            as usize;
                                        let r1 = (((by1 - r[1]) * inv_h).floor() as isize)
                                            .clamp(0, 255)
                                            as usize;
                                        let w0 = c0 >> 6;
                                        let w1 = c1 >> 6;
                                        if w0 == w1 {
                                            let mask = (u64::MAX >> (63 - (c1 - c0))) << (c0 & 63);
                                            for row in &mut grid[r0..=r1] {
                                                row[w0] |= mask;
                                            }
                                        } else {
                                            let m0 = u64::MAX << (c0 & 63);
                                            let m1 = u64::MAX >> (63 - (c1 & 63));
                                            for row in &mut grid[r0..=r1] {
                                                row[w0] |= m0;
                                                row[(w0 + 1)..w1].fill(u64::MAX);
                                                row[w1] |= m1;
                                            }
                                        }
                                    };
                                    for l in &leaves {
                                        if l.kind != LeafKind::Text || l.artifact {
                                            continue;
                                        }
                                        for rect in l.rects.iter().flatten() {
                                            mark_box(*rect);
                                        }
                                        for g in l.glyph_rects.items() {
                                            mark_box(*g);
                                        }
                                    }
                                    (r, inv_w, inv_h, TextGrid::Fine(grid))
                                }
                            });
                            for (leaf_idx, l) in leaves.iter().enumerate() {
                                if !matches!(l.kind, LeafKind::Path | LeafKind::Image) {
                                    continue;
                                }
                                let drop_it = match (last_visible_text, &text_grid) {
                                    (None, _) | (_, None) => true,
                                    (Some(last_t), Some((r, inv_w, inv_h, grid))) => {
                                        if leaf_idx > last_t {
                                            true
                                        } else if let Some(b) = l.rects.first().copied().flatten() {
                                            let bx0 = b.left.min(b.right) - 4.0;
                                            let by0 = b.bottom.min(b.top) - 4.0;
                                            let bx1 = b.left.max(b.right) + 4.0;
                                            let by1 = b.bottom.max(b.top) + 4.0;
                                            if bx1 <= r[0]
                                                || bx0 >= r[2]
                                                || by1 <= r[1]
                                                || by0 >= r[3]
                                            {
                                                true
                                            } else {
                                                match grid {
                                                    TextGrid::Small(g) => {
                                                        let c0 = (((bx0 - r[0]) * *inv_w).floor()
                                                            as isize)
                                                            .clamp(0, 63)
                                                            as usize;
                                                        let c1 = (((bx1 - r[0]) * *inv_w).floor()
                                                            as isize)
                                                            .clamp(0, 63)
                                                            as usize;
                                                        let r0 = (((by0 - r[1]) * *inv_h).floor()
                                                            as isize)
                                                            .clamp(0, 63)
                                                            as usize;
                                                        let r1 = (((by1 - r[1]) * *inv_h).floor()
                                                            as isize)
                                                            .clamp(0, 63)
                                                            as usize;
                                                        let mask =
                                                            (u64::MAX >> (63 - (c1 - c0))) << c0;
                                                        !g[r0..=r1]
                                                            .iter()
                                                            .any(|&row| row & mask != 0)
                                                    }
                                                    TextGrid::Fine(g) => {
                                                        let c0 = (((bx0 - r[0]) * *inv_w).floor()
                                                            as isize)
                                                            .clamp(0, 255)
                                                            as usize;
                                                        let c1 = (((bx1 - r[0]) * *inv_w).floor()
                                                            as isize)
                                                            .clamp(0, 255)
                                                            as usize;
                                                        let r0 = (((by0 - r[1]) * *inv_h).floor()
                                                            as isize)
                                                            .clamp(0, 255)
                                                            as usize;
                                                        let r1 = (((by1 - r[1]) * *inv_h).floor()
                                                            as isize)
                                                            .clamp(0, 255)
                                                            as usize;
                                                        let w0 = c0 >> 6;
                                                        let w1 = c1 >> 6;
                                                        if w0 == w1 {
                                                            let mask = (u64::MAX
                                                                >> (63 - (c1 - c0)))
                                                                << (c0 & 63);
                                                            !g[r0..=r1]
                                                                .iter()
                                                                .any(|row| row[w0] & mask != 0)
                                                        } else {
                                                            let m0 = u64::MAX << (c0 & 63);
                                                            let m1 = u64::MAX >> (63 - (c1 & 63));
                                                            !g[r0..=r1].iter().any(|row| {
                                                                (row[w0] & m0 != 0)
                                                                    || (row[w1] & m1 != 0)
                                                                    || ((w0 + 1)..w1)
                                                                        .any(|w| row[w] != 0)
                                                            })
                                                        }
                                                    }
                                                }
                                            }
                                        } else {
                                            false
                                        }
                                    }
                                };
                                if drop_it {
                                    batch.mark_drop_geometry(leaf_rec_indices[leaf_idx]);
                                    if !l.in_form && l.placement.is_none() {
                                        batch.mark_drop_ctm(leaf_rec_indices[leaf_idx]);
                                    }
                                }
                            }
                        }
                    }
                    let excluded: &[&str] = if !hooks.retain_path_details() {
                        if !has_text {
                            &EXTRACTED_NO_TEXT_KEYS
                        } else {
                            &EXTRACTED_DEFAULT_KEYS
                        }
                    } else {
                        &EXTRACTED_KEYS
                    };
                    match crate::packed::encode_batch_excluding(&batch, excluded) {
                        Some(packing) => {
                            crate::packed::attach(packing, leaves.iter_mut().map(|l| &mut l.raw));
                        }
                        None => {
                            let records = batch.into_records();
                            crate::packed::restore(records, leaves.iter_mut().map(|l| &mut l.raw));
                        }
                    }
                }
                let marked = if unparsable.is_some() {
                    Vec::new()
                } else {
                    match inventory["markedSequences"].take() {
                        Value::Array(m) => m,
                        _ => Vec::new(),
                    }
                };
                let mut unread: Vec<Unread> = if unparsable.is_some() {
                    Vec::new()
                } else {
                    serde_json::from_value(inventory["unread"].take()).unwrap_or_default()
                };
                for part in &mut unread {
                    part.reported &= !content_defects.is_empty();
                }
                let mut sequence_texts = HashMap::new();
                if unparsable.is_none() {
                    for seq in &marked {
                        let (Some(mcid), Some(own)) = (
                            seq["mcid"].as_i64(),
                            seq["alt"].as_str().or(seq["actualText"].as_str()),
                        ) else {
                            continue;
                        };
                        sequence_texts
                            .entry((text(&seq["streamObjectId"]), mcid))
                            .or_insert_with(|| own.to_string());
                    }
                }
                PageContent {
                    page_number,
                    media_box: rect(&inventory["mediaBox"]),
                    crop_box: rect(&inventory["cropBox"]),
                    rotation: inventory["rotation"].as_i64().unwrap_or(0).rem_euclid(360),
                    leaves,
                    unread,
                    unparsable,
                    unparsable_escapes,
                    invalid_colours: inventory["invalidColourOperands"]
                        .as_array()
                        .map(|a| {
                            a.iter()
                                .filter_map(|m| m.as_str().map(str::to_string))
                                .collect()
                        })
                        .unwrap_or_default(),
                    content_defects,
                    sequences,
                    marked,
                    sequence_texts,
                }
            }
            Err(error) => {
                let contents: Vec<ObjectId> = doc
                    .get_object(pages[index])
                    .ok()
                    .and_then(|p| p.as_dict().ok())
                    .and_then(|p| p.get_opt(b"Contents"))
                    .map(|c| match c {
                        lopdf::Object::Reference(id) => match doc.get_object(*id) {
                            Ok(lopdf::Object::Array(items)) => {
                                items.iter().filter_map(|i| i.as_reference().ok()).collect()
                            }
                            _ => vec![*id],
                        },
                        lopdf::Object::Array(items) => {
                            items.iter().filter_map(|i| i.as_reference().ok()).collect()
                        }
                        _ => Vec::new(),
                    })
                    .unwrap_or_default();
                let rejected = contents.iter().find_map(|id| failing.get(id).cloned());
                let (unparsable, unparsable_escapes, content_defects) = match rejected {
                    Some(m) if drop_unparsable => (
                        Some(m.trim_start_matches(PARSE_EXCEPTION).to_string()),
                        m.starts_with(PARSE_EXCEPTION),
                        Vec::new(),
                    ),
                    Some(_) => (
                        None,
                        false,
                        content_defects(doc, &contents, &contents, failing, None, &[]),
                    ),
                    None if !drop_unparsable && error.ends_with("invalid page Contents") => (
                        None,
                        false,
                        vec![
                            "Page /Contents entry must be a stream or an array of streams (ISO 32000-1, Table 30)"
                                .to_string(),
                        ],
                    ),
                    None if !drop_unparsable && error.ends_with("invalid page MediaBox") => (
                        None,
                        false,
                        vec![
                            "Page /MediaBox entry must be an array of four numbers (ISO 32000-1, 7.9.5 & Table 30)"
                                .to_string(),
                        ],
                    ),
                    None if !drop_unparsable && error.ends_with("invalid page CropBox") => (
                        None,
                        false,
                        vec![
                            "Page /CropBox entry must be an array of four numbers (ISO 32000-1, 7.9.5 & Table 30)"
                                .to_string(),
                        ],
                    ),
                    None if !drop_unparsable
                        && (error.contains("memory limit")
                            || error.contains("byte limit")
                            || error.contains("MemoryLimitExceeded")) =>
                    {
                        (
                            None,
                            false,
                            vec![
                                "Content stream exceeds decompression limit (ISO 32000-1, 7.4)"
                                    .to_string(),
                            ],
                        )
                    }
                    None if !drop_unparsable && !contents.is_empty() => {
                        let mut data = Vec::new();
                        let mut bomb = false;
                        for (i, &c) in contents.iter().enumerate() {
                            if i > 0 {
                                data.push(b'\n');
                            }
                            if let Some(s) = doc.get_object(c).ok().and_then(|o| o.as_stream().ok())
                            {
                                let remaining = crate::pdf_utils::MAX_CONTENT_DECOMPRESSED_BYTES
                                    .saturating_sub(data.len());
                                match s.decompressed_content_with_limit(remaining) {
                                    Ok(dec) => data.extend(dec),
                                    Err(lopdf::Error::Decompress(
                                        lopdf::DecompressError::MemoryLimitExceeded { .. },
                                    )) => {
                                        bomb = true;
                                        break;
                                    }
                                    Err(_) if s.content.len() <= remaining => {
                                        data.extend_from_slice(&s.content);
                                    }
                                    Err(_) => {
                                        bomb = true;
                                        break;
                                    }
                                }
                            }
                        }
                        let defects = if bomb {
                            vec![
                                "Content stream exceeds decompression limit (ISO 32000-1, 7.4)"
                                    .to_string(),
                            ]
                        } else {
                            content_syntax_defect(&data).into_iter().collect()
                        };
                        (None, false, defects)
                    }
                    None => (None, false, Vec::new()),
                };
                let unread = if unparsable.is_some() {
                    Vec::new()
                } else {
                    let reported = !content_defects.is_empty();
                    vec![Unread {
                        reason: error,
                        reported,
                    }]
                };
                PageContent {
                    unparsable,
                    unparsable_escapes,
                    content_defects,
                    ..PageContent::unread(page_number, unread)
                }
            }
        }
    }
}

type Walked = Result<
    (
        Value,
        crate::leafcode::RecordBatch,
        crate::walker::TextOperands,
    ),
    String,
>;

#[cfg(not(target_arch = "wasm32"))]
fn page_weight(doc: &Document, page: ObjectId) -> usize {
    use lopdf::Object;
    let stream_bytes = |id: ObjectId| {
        doc.get_object(id)
            .ok()
            .and_then(|o| o.as_stream().ok())
            .map_or(0, |s| s.content.len())
    };
    let listed = |items: &[Object]| {
        items
            .iter()
            .filter_map(|i| i.as_reference().ok())
            .map(stream_bytes)
            .sum::<usize>()
    };
    let contents = match doc
        .get_dictionary(page)
        .ok()
        .and_then(|d| d.get_opt(b"Contents"))
    {
        Some(Object::Reference(id)) => match doc.get_object(*id) {
            Ok(Object::Array(items)) => listed(items),
            _ => stream_bytes(*id),
        },
        Some(Object::Array(items)) => listed(items),
        _ => 0,
    };
    let forms = page_resources(doc, page)
        .and_then(|r| r.get_opt(b"XObject"))
        .and_then(|x| crate::pdf_utils::get_dict(doc, x))
        .map_or(0, |xobjects| {
            xobjects
                .iter()
                .filter_map(|(_, o)| o.as_reference().ok())
                .filter_map(|id| doc.get_object(id).ok()?.as_stream().ok())
                .filter(|s| {
                    s.dict.get_opt(b"Subtype").and_then(|t| t.as_name().ok()) == Some(b"Form")
                })
                .map(|s| s.content.len())
                .sum()
        });
    contents + forms
}

/// Memory budget for pages walked ahead concurrently (`PAVE_WALK_BUDGET_MB`, default 16 MB).
fn walk_budget() -> usize {
    static BUDGET: std::sync::OnceLock<usize> = std::sync::OnceLock::new();
    *BUDGET.get_or_init(|| {
        std::env::var("PAVE_WALK_BUDGET_MB")
            .ok()
            .and_then(|v| v.trim().parse::<f64>().ok())
            .map_or(16 << 20, |mb| (mb.max(0.) * 1048576.) as usize)
    })
}

/// Worker thread count for page walking and stream checking (`PAVE_WALK_THREADS`, default up to 16).
pub fn walk_threads(pages: usize) -> usize {
    #[cfg(target_arch = "wasm32")]
    {
        let _ = pages;
        0
    }
    #[cfg(not(target_arch = "wasm32"))]
    {
        static THREADS: std::sync::OnceLock<usize> = std::sync::OnceLock::new();
        let threads = *THREADS.get_or_init(|| {
            std::env::var("PAVE_WALK_THREADS")
                .ok()
                .and_then(|v| v.trim().parse().ok())
                .unwrap_or_else(|| {
                    std::thread::available_parallelism()
                        .map_or(1, |n| n.get())
                        .saturating_sub(1)
                        .min(16)
                })
        });
        if pages < 2 {
            0
        } else {
            threads.min(pages)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::hooks::WalkerPolicy;

    fn squares(n: usize) -> (Document, Vec<ObjectId>) {
        with_contents(n, |i| format!("q 0 0 {0} {0} re f Q", i + 1))
    }

    fn with_contents(n: usize, content: impl Fn(usize) -> String) -> (Document, Vec<ObjectId>) {
        use lopdf::{dictionary, Object, Stream};
        let mut doc = Document::with_version("1.7");
        let tree = doc.new_object_id();
        let pages: Vec<ObjectId> = (0..n)
            .map(|i| {
                let content = doc.add_object(Stream::new(dictionary! {}, content(i).into_bytes()));
                doc.add_object(dictionary! {
                    "Type" => "Page",
                    "Parent" => tree,
                    "MediaBox" => vec![0.into(), 0.into(), 100.into(), 100.into()],
                    "Contents" => content
                })
            })
            .collect();
        doc.objects.insert(
            tree,
            Object::Dictionary(dictionary! {
                "Type" => "Pages",
                "Kids" => pages.iter().map(|&p| Object::Reference(p)).collect::<Vec<_>>(),
                "Count" => n as i64
            }),
        );
        (doc, pages)
    }

    fn summary(pages: &[PageContent]) -> Vec<String> {
        pages
            .iter()
            .map(|p| {
                p.leaves
                    .iter()
                    .map(|l| {
                        format!(
                            "{:?} {:?} {:?} {:?} {} {} {:?}",
                            l.kind, l.rects, l.strings, l.marks, l.font, l.raw, l.font_object
                        )
                    })
                    .collect::<Vec<_>>()
                    .join("\n")
            })
            .collect()
    }

    const UNLIMITED: Limits = Limits {
        kept_bytes: u64::MAX,
        work: u64::MAX,
    };

    /// Estimated bytes of the first page, and the work for it.
    fn first_page(doc: &Document, pages: &[ObjectId]) -> (u64, u64) {
        let room = Reading::new(u64::MAX);
        let share = room.page(0);
        let reading = Default::default();
        let read = crate::walker::validator_inventory_batch_with_hooks(
            doc,
            pages,
            0,
            &reading,
            &share,
            &DEFAULT_HOOKS,
        );
        read.unwrap();
        let page = &load_with_hooks(doc, &pages[..1], &HashMap::new(), &DEFAULT_HOOKS)[0];
        (page_budget::cost(page) + share.extra(), share.work())
    }

    #[test]
    fn clip_paths_and_their_uses_count_for_a_page() {
        let bytes = |clips: usize, shapes: usize| {
            let (doc, pages) = with_contents(1, |_| {
                "0 0 m 90 0 l 50 90 l W n ".repeat(clips) + &"0 0 9 9 re f ".repeat(shapes)
            });
            first_page(&doc, &pages).0
        };
        let (none, some) = (bytes(0, 1), bytes(1000, 1));
        assert!(some > none + 1_000_000, "{none} {some}");
        // Every shape refers to all clip paths that apply to it.
        let more = bytes(1000, 101) - bytes(0, 101);
        assert_eq!(more, some - none + 100 * 1000 * page_budget::CLIP_USE_BYTES);
    }

    #[test]
    fn pages_that_cannot_be_decompressed_take_no_work() {
        let (mut doc, pages) = squares(40);
        for page in &pages[..39] {
            let contents = doc.get_dictionary(*page).unwrap().get(b"Contents").unwrap();
            let contents = contents.as_reference().unwrap();
            let stream = doc.get_object_mut(contents).unwrap();
            let stream = stream.as_stream_mut().unwrap();
            stream.dict.set("Filter", "ASCIIHexDecode");
        }
        let limits = Limits {
            work: 10_000,
            ..UNLIMITED
        };
        let load = |threads| {
            load_pages(
                &doc,
                &pages,
                &HashMap::new(),
                threads,
                usize::MAX,
                limits,
                &DEFAULT_HOOKS,
            )
        };
        for threads in [0, 3] {
            let read = load(threads);
            assert!(!read[0].unread.is_empty());
            assert_eq!(read[39].leaves.len(), 1, "{threads} threads");
        }
    }

    #[test]
    fn pages_past_a_limit_are_left_out_on_any_number_of_threads() {
        let (doc, pages) = squares(40);
        let load = |count: usize, threads: usize, limits: Limits| {
            load_pages(
                &doc,
                &pages[..count],
                &HashMap::new(),
                threads,
                usize::MAX,
                limits,
                &DEFAULT_HOOKS,
            )
        };
        let nothing = Limits {
            kept_bytes: 0,
            work: 0,
        };
        // The first page is always read.
        assert_eq!(load(1, 0, nothing)[0].leaves.len(), 1);
        let (memory, work) = first_page(&doc, &pages);
        let (kept_bytes, work) = (6 * memory, 6 * work);
        for limits in [
            Limits {
                kept_bytes,
                ..UNLIMITED
            },
            Limits { work, ..UNLIMITED },
            Limits {
                kept_bytes,
                work: 9 * work,
            },
            Limits {
                kept_bytes: 9 * kept_bytes,
                work,
            },
        ] {
            for threads in [0, 1, 3, 8] {
                for _ in 0..10 {
                    for (i, page) in load(40, threads, limits).iter().enumerate() {
                        let read = i < 7;
                        assert_eq!(page.page_number, i as u32 + 1);
                        assert_eq!(page.leaves.len(), usize::from(read), "page {i}");
                        assert_eq!(page.unread.is_empty(), read, "page {i}, {threads} threads");
                    }
                }
            }
        }
    }

    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn every_page_is_taken_once_in_both_orders() {
        let mut queue = PageQueue::new(vec![1, 90, 2, 50, 3, 60, 40, 1], 100, 3);
        let mut take = |from_first: bool, done: usize| {
            queue.working -= usize::from(done > 0);
            queue.in_flight_weight -= done;
            match queue.take(from_first) {
                Next::Page(page, _) => page as i32,
                Next::Wait => -1,
                Next::Done => -2,
            }
        };
        assert_eq!(take(false, 0), 1);
        // The next heavy page does not fit, so small ones come from the other end.
        assert_eq!([take(false, 0), take(false, 0)], [7, 0]);
        assert_eq!(take(true, 0), 2);
        assert_eq!(take(true, 0), -1);
        assert_eq!(take(true, 90), 3);
        assert_eq!(take(false, 0), 4);
        assert_eq!([take(false, 0), take(false, 50)], [-1, 5]);
        assert_eq!([take(true, 60), take(true, 0), take(false, 0)], [6, -2, -2]);
    }

    #[test]
    fn pages_built_on_threads_come_in_order_as_built_alone() {
        let (doc, pages) = squares(9);
        let alone = load_pages(
            &doc,
            &pages,
            &HashMap::new(),
            0,
            0,
            UNLIMITED,
            &DEFAULT_HOOKS,
        );
        assert_eq!(alone.len(), 9);
        assert_eq!(
            format!("{:?}", alone[4].leaves[0].rects),
            format!("{:?}", vec![Some(Bounds::new(0., 0., 5., 5.))])
        );
        assert!(alone
            .iter()
            .enumerate()
            .all(|(i, p)| p.page_number == i as u32 + 1));
        for threads in [1, 3, 8] {
            for budget in [0, usize::MAX] {
                assert_eq!(
                    summary(&load_pages(
                        &doc,
                        &pages,
                        &HashMap::new(),
                        threads,
                        budget,
                        UNLIMITED,
                        &DEFAULT_HOOKS
                    )),
                    summary(&alone),
                    "{threads} threads, budget {budget}"
                );
            }
        }
    }

    #[test]
    fn pages_built_on_threads_share_their_fonts() {
        let (mut doc, pages) = squares(6);
        let font = doc.add_object(lopdf::dictionary! {
            "Type" => "Font",
            "Subtype" => "Type1",
            "BaseFont" => "Helvetica"
        });
        for &page in &pages {
            let content = doc.add_object(lopdf::Stream::new(
                lopdf::dictionary! {},
                b"BT /F1 12 Tf 10 10 Td (Text) Tj ET".to_vec(),
            ));
            let page = doc.get_dictionary_mut(page).unwrap();
            page.set("Contents", content);
            page.set(
                "Resources",
                lopdf::dictionary! { "Font" => lopdf::dictionary! { "F1" => font } },
            );
        }
        let loaded = load_pages(
            &doc,
            &pages,
            &HashMap::new(),
            3,
            usize::MAX,
            UNLIMITED,
            &DEFAULT_HOOKS,
        );
        let fonts: Vec<&std::sync::Arc<Value>> = loaded.iter().map(|p| &p.leaves[0].font).collect();
        assert!(
            fonts[0]["baseFontName"] == "Helvetica"
                && fonts.iter().all(|f| std::sync::Arc::ptr_eq(f, fonts[0]))
        );
        assert!(loaded
            .iter()
            .all(|p| p.leaves[0].strings.get(0).is_some_and(|g| g.len() == 4)));
    }

    #[test]
    fn work_on_threads_comes_back_in_order() {
        let weights: Vec<usize> = (0..50).map(|i| i % 7).collect();
        let work = |i: usize| i * 3;
        let alone = each_parallel(50, 0, &weights, 0, &work);
        assert_eq!(alone, (0..50).map(|i| i * 3).collect::<Vec<_>>());
        for threads in [2, 4] {
            for budget in [0, 5, usize::MAX] {
                assert_eq!(
                    each_parallel(50, threads, &weights, budget, &work),
                    alone,
                    "{threads} threads, budget {budget}"
                );
            }
        }
        let panicked = std::panic::catch_unwind(|| {
            each_parallel(20, 3, &[1; 20], 2, &|i| {
                if i == 7 {
                    panic!("seven")
                } else {
                    i
                }
            })
        });
        assert!(panicked.is_err());
    }

    #[test]
    fn walking_threads_respect_walker_policy_hooks() {
        struct NoExtGStateLines;
        impl ScanHooks for NoExtGStateLines {
            fn walker_policy(&self) -> WalkerPolicy {
                WalkerPolicy {
                    apply_extgstate_line_state: false,
                    cache_namespace: 1,
                    ..WalkerPolicy::default()
                }
            }
        }
        let (mut doc, pages) = squares(3);
        let id = doc.add_object(lopdf::Stream::new(
            lopdf::dictionary! {},
            b"/G gs 0 0 m 10 10 l S".to_vec(),
        ));
        let page = doc.get_dictionary_mut(pages[1]).unwrap();
        page.set("Contents", id);
        page.set(
            "Resources",
            lopdf::dictionary! {
                "ExtGState" => lopdf::dictionary! { "G" => lopdf::dictionary! { "LW" => 5 } }
            },
        );
        let modes = |threads: usize, hooks: &dyn ScanHooks| -> Vec<String> {
            load_pages(
                &doc,
                &pages,
                &HashMap::new(),
                threads,
                usize::MAX,
                UNLIMITED,
                hooks,
            )
            .iter()
            .map(|p| {
                p.leaves
                    .iter()
                    .map(|l| l.raw["rasterUserLineWidth"].to_string())
                    .collect::<Vec<_>>()
                    .join(",")
            })
            .collect()
        };
        let std_default = modes(0, &DEFAULT_HOOKS);
        assert_eq!(modes(2, &DEFAULT_HOOKS), std_default);
        let alt_hooks = NoExtGStateLines;
        let alt_mode = modes(0, &alt_hooks);
        assert_eq!(modes(2, &alt_hooks), alt_mode);
        assert_ne!(std_default, alt_mode);
    }

    #[test]
    fn form_path_box_is_bounded_in_form_space_then_placed() {
        let user = serde_json::json!([0.0, 0.0, 10.0, 20.0]);
        let b = user_box_oriented(
            &user,
            &serde_json::json!([1.0, 0.0, 0.0, -1.0, 5.0, 50.0]),
            Some([1.0, 0.0, 0.0, 1.0, 5.0, 50.0]),
        )
        .unwrap();
        assert_eq!((b.left, b.bottom, b.right, b.top), (5.0, 30.0, 15.0, 50.0));
        let b = user_box_oriented(
            &user,
            &serde_json::json!([1.0, 0.0, 0.0, -1.0, 5.0, 50.0]),
            Some([1.0, 0.0, 0.0, -1.0, 5.0, 50.0]),
        )
        .unwrap();
        assert_eq!((b.left, b.bottom, b.right, b.top), (5.0, 50.0, 15.0, 30.0));
    }

    #[test]
    fn inline_image_with_nul_ei_nul_in_flate_data_is_valid() {
        // ISO 32000-1 §8.9.7 / §7.2.2: NUL bytes inside binary inline image data
        // must not be rewritten to ASCII space (which turns `\0EI\0` into ` EI `).
        let mut stream = Vec::new();
        stream.extend_from_slice(
            b"q 10 0 0 10 0 0 cm BI /CS /DeviceGray /W 1 /H 1 /BPC 8 /F /Fl ID ",
        );
        // Arbitrary binary bytes containing `\0EI\0` followed by a non-ASCII byte,
        // before the real `\nEI ` terminator.
        stream.extend_from_slice(&[0x78, 0x9c, 0x00, b'E', b'I', 0x00, 0x89]);
        stream.extend_from_slice(b"\nEI Q\n");
        assert_eq!(content_syntax_defect(&stream), None);
        // NUL as token whitespace outside inline images remains valid (ISO 32000-1, Table 1).
        assert_eq!(content_syntax_defect(b"q\x001 0 0 1 0 0 cm\x00Q"), None);
        // Genuine syntax errors are still caught.
        assert!(content_syntax_defect(b"q (unterminated").is_some());
    }

    #[test]
    fn form_path_leaf_records_local_ctm() {
        use lopdf::{dictionary, Object, Stream};
        let mut doc = Document::with_version("1.7");
        let pages_id = doc.new_object_id();
        let form_id = doc.add_object(Stream::new(
            dictionary! {
                "Type" => "XObject",
                "Subtype" => "Form",
                "BBox" => vec![0.into(), 0.into(), 100.into(), 100.into()],
            },
            b"q 2 0 0 2 5 7 cm 0 0 m 10 10 l S Q".to_vec(),
        ));
        let content_id = doc.add_object(Stream::new(
            dictionary! {},
            b"q 0.5 0 0 0.5 100 200 cm /Fm0 Do Q".to_vec(),
        ));
        let page_id = doc.add_object(dictionary! {
            "Type" => "Page",
            "Parent" => pages_id,
            "MediaBox" => vec![0.into(), 0.into(), 612.into(), 792.into()],
            "Contents" => content_id,
            "Resources" => dictionary! {
                "XObject" => dictionary! { "Fm0" => form_id }
            },
        });
        doc.objects.insert(
            pages_id,
            Object::Dictionary(dictionary! {
                "Type" => "Pages",
                "Kids" => vec![page_id.into()],
                "Count" => 1,
            }),
        );
        let loaded = load_pages(
            &doc,
            &[page_id],
            &HashMap::new(),
            0,
            usize::MAX,
            UNLIMITED,
            &DEFAULT_HOOKS,
        );
        let path_leaf = loaded[0]
            .leaves
            .iter()
            .find(|l| l.kind == LeafKind::Path)
            .expect("path leaf inside Form XObject");
        assert!(path_leaf.in_form);
        assert_eq!(
            path_leaf.placement,
            Some([0.5, 0.0, 0.0, 0.5, 100.0, 200.0])
        );
        assert_eq!(
            path_leaf.raw["localCtm"],
            serde_json::json!([2.0, 0.0, 0.0, 2.0, 5.0, 7.0])
        );
    }
}
