// Copyright 2026 Matias Miranda Noriega (NullPtrError)
// SPDX-License-Identifier: MPL-2.0

//! Typed page content from the content-stream walker (`crate::walker`): painted text runs,
//! paths, images, shadings, and Form XObjects with their marked-content stacks and geometry.

use crate::cmap::CMaps;
use crate::hooks::{ColorHooks, DefaultHooks, ScanHooks};
use crate::models::Bounds;
pub use crate::packed::Raw;
use crate::page_budget::{self, PageBudget, PageShare, Reading};
use crate::rules::field_outline;
use crate::text::{Decoders, Glyph};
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
    /// Parsed Form XObject stream object id (`None` for page content).
    pub(crate) stream_id: Option<ObjectId>,
    pub lang: Option<String>,
    pub actual_text: Option<String>,
    pub alt: Option<String>,
    pub expansion_text: Option<String>,
    /// Property list `/Type` and `/Subtype` (artifact kinds).
    pub kind: Option<String>,
    pub subtype: Option<String>,
}

/// Typed record for a single marked-content sequence (`BMC`/`BDC`) in painting order.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MarkedSequence {
    pub seq: u64,
    pub mcid: Option<i64>,
    pub is_artifact_tag: bool,
    pub stream: Option<String>,
    pub(crate) stream_id: Option<ObjectId>,
    pub owner: Option<String>,
    pub tagged_owners: Vec<String>,
    pub mark_list: Option<u32>,
    pub in_artifact: bool,
    pub repeated: bool,
}

/// The marks around some content, outermost first.
pub type MarkList = std::sync::Arc<[std::sync::Arc<Mark>]>;

fn marks_of<'a>(lists: &'a [MarkList], sequence: &MarkedSequence) -> Option<&'a MarkList> {
    lists.get(sequence.mark_list? as usize)
}

impl Mark {
    /// Bytes of its texts.
    pub(crate) fn text_bytes(&self) -> usize {
        let texts = [
            &self.owner,
            &self.stream,
            &self.lang,
            &self.actual_text,
            &self.alt,
            &self.expansion_text,
            &self.kind,
            &self.subtype,
        ];
        let texts = texts.into_iter().flatten();
        self.tag.len() + texts.map(String::len).sum::<usize>()
    }

    /// Whether the property list declares a language for the sequence.
    pub fn declares_language(&self) -> bool {
        let tag = self.lang.as_deref();
        tag.is_some_and(|tag| crate::language::Tag::read(tag).is_declaration())
    }
}

/// Inline storage for run end indices: avoids a heap allocation on 0- and 1-run text leaves.
#[derive(Debug, Clone, Default)]
enum RunEnds {
    #[default]
    Empty,
    One(u32),
    Many(Vec<u32>),
}

impl RunEnds {
    #[inline]
    fn from_slice(slice: &[u32]) -> Self {
        match slice {
            [] => Self::Empty,
            [one] => Self::One(*one),
            many => Self::Many(many.to_vec()),
        }
    }

    #[inline]
    fn as_slice(&self) -> &[u32] {
        match self {
            Self::Empty => &[],
            Self::One(one) => std::slice::from_ref(one),
            Self::Many(v) => v.as_slice(),
        }
    }

    #[inline]
    fn push(&mut self, value: u32) {
        match self {
            Self::Empty => *self = Self::One(value),
            Self::One(first) => {
                let first = *first;
                *self = Self::Many(vec![first, value]);
            }
            Self::Many(v) => v.push(value),
        }
    }

    #[inline]
    fn shrink_to_fit(&mut self) {
        if let Self::Many(v) = self {
            match v.as_slice() {
                [] => *self = Self::Empty,
                [one] => *self = Self::One(*one),
                _ => v.shrink_to_fit(),
            }
        }
    }
}

/// Flattened storage for per-item runs (glyphs or glyph bounding boxes) across a text leaf.
#[derive(Debug, Clone)]
pub struct Runs<T> {
    items: Vec<T>,
    ends: RunEnds,
}

const ABSENT_RUN: u32 = 1 << 31;

impl<T> Default for Runs<T> {
    fn default() -> Self {
        Runs {
            items: Vec::new(),
            ends: RunEnds::Empty,
        }
    }
}

impl<T> Runs<T> {
    #[inline]
    pub(crate) fn from_slice(items: Vec<T>, ends: &[u32]) -> Self {
        Runs {
            items,
            ends: RunEnds::from_slice(ends),
        }
    }

    pub fn push<I: IntoIterator<Item = T>>(&mut self, run: Option<I>) {
        let absent = run.is_none();
        if let Some(run) = run {
            self.items.extend(run);
        }
        self.ends
            .push(self.items.len() as u32 | if absent { ABSENT_RUN } else { 0 });
    }

    #[inline]
    pub fn len(&self) -> usize {
        self.ends.as_slice().len()
    }

    #[inline]
    pub fn is_empty(&self) -> bool {
        self.ends.as_slice().is_empty()
    }

    #[inline]
    pub fn get(&self, i: usize) -> Option<&[T]> {
        let ends = self.ends.as_slice();
        let end = *ends.get(i)?;
        if end & ABSENT_RUN != 0 {
            return None;
        }
        let start = if i == 0 { 0 } else { ends[i - 1] & !ABSENT_RUN };
        Some(&self.items[start as usize..end as usize])
    }

    pub fn iter(&self) -> impl Iterator<Item = Option<&[T]>> + '_ {
        (0..self.len()).map(|i| self.get(i))
    }

    pub fn items(&self) -> std::slice::Iter<'_, T> {
        self.items.iter()
    }

    pub fn any_present(&self) -> bool {
        self.ends.as_slice().iter().any(|e| e & ABSENT_RUN == 0)
    }

    fn shrink_to_fit(&mut self) {
        self.items.shrink_to_fit();
        self.ends.shrink_to_fit();
    }

    /// Merges contiguous monotonically non-decreasing groups (`0..count`) in place without
    /// copying or reallocating `items`, provided every run is present.
    fn merge_monotonic(&mut self, groups: &[usize], count: usize) -> bool {
        let ends_slice = self.ends.as_slice();
        if ends_slice.len() != groups.len() || ends_slice.iter().any(|&e| e & ABSENT_RUN != 0) {
            return false;
        }
        if count == 0 {
            self.ends = RunEnds::Empty;
            return true;
        }
        if count == 1 {
            let last = *ends_slice.last().unwrap_or(&0);
            self.ends = RunEnds::One(last);
            return true;
        }
        if let RunEnds::Many(ends) = &mut self.ends {
            for (i, &g) in groups.iter().enumerate() {
                ends[g] = ends[i];
            }
            ends.truncate(count);
        }
        true
    }

    fn collect_in<X>(
        mut runs: impl ExactSizeIterator<Item = X>,
        scratch: &mut Vec<T>,
        mut fill: impl FnMut(X, &mut Vec<T>) -> bool,
    ) -> Self {
        scratch.clear();
        let len = runs.len();
        let ends = if len == 0 {
            RunEnds::Empty
        } else if len == 1 {
            let present = fill(runs.next().unwrap(), scratch);
            RunEnds::One(scratch.len() as u32 | if present { 0 } else { ABSENT_RUN })
        } else {
            let mut ends = Vec::with_capacity(len);
            for run in runs {
                let present = fill(run, scratch);
                ends.push(scratch.len() as u32 | if present { 0 } else { ABSENT_RUN });
            }
            RunEnds::Many(ends)
        };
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
            ends: if runs.size_hint().0 > 1 {
                RunEnds::Many(Vec::with_capacity(runs.size_hint().0))
            } else {
                RunEnds::Empty
            },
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

/// Font size and linear 2x2 device-space transform (`CTM[0..4] * Tm[0..4]`) shared across text
/// leaves with identical styling on a page.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct TextTransform {
    /// Effective `fontSize.abs()` (`12.0` if non-finite or unset).
    pub font_size: f64,
    /// Linear 2x2 product `CTM[0..4] * Tm[0..4]` (`[m0, m1, m2, m3]`).
    pub dir: [f64; 4],
}

#[derive(Debug, Clone)]
pub struct Leaf {
    pub kind: LeafKind,
    /// One rectangle per content item (each string of a text operator, or the object).
    pub rects: Rects,
    /// Enclosing marked-content stack, shared across adjacent leaves with identical marks.
    pub marks: MarkList,
    pub artifact: bool,
    /// True when the leaf originates inside a Form XObject stream.
    pub in_form: bool,
    pub operator: Option<std::borrow::Cow<'static, str>>,
    /// Font object id (`"num:gen"`), shared across leaves using the same font.
    pub font_object: Option<std::sync::Arc<str>>,
    /// Font metadata JSON object, shared across leaves.
    pub font: std::sync::Arc<Value>,
    /// Text leaves: effective font size and linear `CTM * Tm` direction, shared across leaves.
    pub text_transform: Option<std::sync::Arc<TextTransform>>,
    /// Packed walker fields for downstream geometry/renderer consumers.
    pub raw: Raw,
    /// See [`Leaf::clip_shapes`].
    pub clips: Option<ClipList>,
    /// Text leaves: decoded glyphs per string (aligned with `rects`).
    pub strings: Runs<Glyph>,
    /// Text leaves: glyph cells in device space per string.
    pub glyph_rects: Runs<Bounds>,
    /// Text leaves: whether the font has a `/ToUnicode` stream.
    pub to_unicode: bool,
    /// Precomputed `!ocHidden && !streamUnpainted && !clipNull` from the walker record.
    pub(crate) shown: bool,
    /// Precomputed `kind == Text && renderMode == 3` from the walker record.
    pub(crate) invisible: bool,
    /// Tagged paths that are filled: how many points their outlines have, if more than a box.
    pub points: u32,
    /// The clip made of the shapes of a text (render modes 4 to 7) that the leaf is painted
    /// through. For a text, the one that it is part of. 0 is none.
    pub text_clip: u32,
}

/// Clip paths that apply together. Objects that are painted one after the other mostly share a list.
pub type ClipList = std::sync::Arc<[std::sync::Arc<Value>]>;

impl Leaf {
    /// Non-rectangular clipping paths active when painting this leaf.
    pub fn clip_shapes(&self) -> &[std::sync::Arc<Value>] {
        self.clips.as_deref().unwrap_or_default()
    }

    fn compact(&mut self) {
        self.rects.shrink_to_fit();
        if self.kind == LeafKind::Text {
            self.strings.shrink_to_fit();
            self.glyph_rects.shrink_to_fit();
        }
    }

    pub fn mcid_mark(&self) -> Option<&Mark> {
        self.marks.iter().map(|m| &**m).rfind(|m| m.mcid.is_some())
    }

    /// The box on the page around content item `i`.
    pub fn bounds(&self, i: usize) -> Option<Bounds> {
        self.rects.get(i).copied().flatten()
    }

    /// The box on the page around all of it.
    #[inline]
    pub fn union(&self) -> Option<Bounds> {
        match &self.rects {
            Rects::Empty => None,
            Rects::One(b) => *b,
            Rects::Many(v) => union_all(v.iter().flatten().copied()),
        }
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

/// Compact lookup table from `(stream, mcid)` to painted leaf indices on a page.
/// Dense page-level MCIDs (`stream == None`, `0 <= mcid < dense_len`) are stored in a flat CSR
/// array with a presence bitset (zero hashing, single backing buffer); Form XObject sequences and
/// sparse/negative MCIDs fall back to `sparse`.
#[derive(Clone, Default)]
pub struct SequenceTable {
    present: Vec<u64>,
    offsets: Vec<u32>,
    leaves: Vec<usize>,
    sparse: crate::fasthash::FastMap<(Option<ObjectId>, i64), Vec<usize>>,
}

impl SequenceTable {
    #[inline]
    pub fn get(&self, stream: Option<ObjectId>, mcid: i64) -> Option<&[usize]> {
        if stream.is_none() && mcid >= 0 {
            let idx = mcid as usize;
            let dense_len = self.offsets.len().saturating_sub(1);
            if idx < dense_len {
                return if (self.present[idx >> 6] >> (idx & 63)) & 1 != 0 {
                    let start = self.offsets[idx] as usize;
                    let end = self.offsets[idx + 1] as usize;
                    if start == end {
                        Some(&[])
                    } else {
                        Some(&self.leaves[start..end])
                    }
                } else {
                    None
                };
            }
        }
        if self.sparse.is_empty() {
            None
        } else {
            self.sparse.get(&(stream, mcid)).map(Vec::as_slice)
        }
    }

    #[inline]
    pub fn contains(&self, stream: Option<ObjectId>, mcid: i64) -> bool {
        if stream.is_none() && mcid >= 0 {
            let idx = mcid as usize;
            let dense_len = self.offsets.len().saturating_sub(1);
            if idx < dense_len {
                return (self.present[idx >> 6] >> (idx & 63)) & 1 != 0;
            }
        }
        !self.sparse.is_empty() && self.sparse.contains_key(&(stream, mcid))
    }

    pub fn form_sequences(&self) -> impl Iterator<Item = (ObjectId, i64)> + '_ {
        self.sparse.keys().filter_map(|&(s, m)| Some((s?, m)))
    }

    fn build(marked: &[MarkedSequence], leaves: &[Leaf]) -> Self {
        let max_dense = (marked.len() + leaves.len())
            .max(64)
            .saturating_mul(4)
            .min(65_536);
        let mut max_mcid: Option<usize> = None;
        for seq in marked {
            if seq.stream_id.is_none() {
                if let Some(m) = seq.mcid.filter(|&m| m >= 0 && (m as usize) < max_dense) {
                    let idx = m as usize;
                    max_mcid = Some(max_mcid.map_or(idx, |prev| prev.max(idx)));
                }
            }
        }
        for l in leaves {
            for m in l.marks.iter() {
                if m.stream_id.is_none() {
                    if let Some(mcid) = m.mcid.filter(|&m| m >= 0 && (m as usize) < max_dense) {
                        let idx = mcid as usize;
                        max_mcid = Some(max_mcid.map_or(idx, |prev| prev.max(idx)));
                    }
                }
            }
        }
        let dense_len = max_mcid.map_or(0, |m| m + 1);
        let mut present = if dense_len > 0 {
            vec![0u64; dense_len.div_ceil(64)]
        } else {
            Vec::new()
        };
        let mut offsets = if dense_len > 0 {
            vec![0u32; dense_len + 1]
        } else {
            Vec::new()
        };
        let mut sparse: crate::fasthash::FastMap<(Option<ObjectId>, i64), Vec<usize>> =
            Default::default();

        for seq in marked {
            let Some(mcid) = seq.mcid else {
                continue;
            };
            if seq.stream_id.is_none() && mcid >= 0 && (mcid as usize) < dense_len {
                let idx = mcid as usize;
                present[idx >> 6] |= 1u64 << (idx & 63);
            } else {
                sparse.entry((seq.stream_id, mcid)).or_default();
            }
        }
        for (i, l) in leaves.iter().enumerate() {
            for m in l.marks.iter() {
                let Some(mcid) = m.mcid else {
                    continue;
                };
                if m.stream_id.is_none() && mcid >= 0 && (mcid as usize) < dense_len {
                    let idx = mcid as usize;
                    present[idx >> 6] |= 1u64 << (idx & 63);
                    offsets[idx + 1] += 1;
                } else {
                    sparse.entry((m.stream_id, mcid)).or_default().push(i);
                }
            }
        }

        let mut csr_leaves = Vec::new();
        if dense_len > 0 {
            let mut sum = 0u32;
            for o in &mut offsets[1..] {
                sum += *o;
                *o = sum;
            }
            if sum > 0 {
                csr_leaves.resize(sum as usize, 0);
                let mut cursor = offsets[..dense_len].to_vec();
                for (i, l) in leaves.iter().enumerate() {
                    for m in l.marks.iter() {
                        if m.stream_id.is_none() {
                            if let Some(mcid) =
                                m.mcid.filter(|&m| m >= 0 && (m as usize) < dense_len)
                            {
                                let idx = mcid as usize;
                                let pos = cursor[idx] as usize;
                                csr_leaves[pos] = i;
                                cursor[idx] += 1;
                            }
                        }
                    }
                }
            }
        }
        Self {
            present,
            offsets,
            leaves: csr_leaves,
            sparse,
        }
    }
}

impl PageContent {
    /// The box around what `leaves` paint on the page.
    pub fn bounds_of(&self, leaves: impl IntoIterator<Item = usize>) -> Option<Bounds> {
        let leaves = leaves.into_iter().map(|leaf| &self.leaves[leaf]);
        // What a form paints has leaves of its own.
        union_all(
            leaves
                .filter(|leaf| leaf.kind != LeafKind::Form)
                .filter_map(Leaf::union),
        )
    }

    /// Looks up the leaves painted inside a marked-content sequence on this page.
    #[inline]
    pub fn sequence_leaves(&self, stream: Option<(u32, u16)>, mcid: i64) -> Option<&[usize]> {
        self.sequences.get(stream, mcid)
    }

    /// Looks up `/Alt` or `/ActualText` directly on the marked-content sequence property list.
    #[inline]
    pub fn sequence_text(&self, stream: Option<(u32, u16)>, mcid: i64) -> Option<&str> {
        if self.sequence_texts.is_empty() {
            None
        } else {
            self.sequence_texts.get(&(stream, mcid)).map(String::as_str)
        }
    }
}

const _: fn() = || {
    fn shared<T: Send + Sync>() {}
    shared::<PageContent>();
};

#[derive(Clone)]
pub struct PageContent {
    pub page_number: u32,
    /// What the content of the page paints.
    pub leaves: Vec<Leaf>,
    /// What its annotations paint after that. Text is only here if it is that of a form field or
    /// free text. Only for the contrast of texts.
    pub appearances: Vec<Leaf>,
    /// The text of the other annotations, such as the marks of check boxes. Only for its fonts.
    pub other_texts: Vec<Leaf>,
    /// Whether there is more, which cannot be read.
    pub lacks_appearances: bool,
    /// The places of the form fields that can be filled in and have an appearance.
    pub fields: Vec<Bounds>,
    /// Whether the page has such fields, but the appearances cannot be read.
    pub lacks_fields: bool,
    pub media_box: Option<Bounds>,
    pub crop_box: Option<Bounds>,
    /// Page `/Rotate` normalized modulo 360.
    pub rotation: i64,
    /// Why parts of the page could not be analysed; empty when the whole page was.
    pub unread: Vec<String>,
    /// Whether an unread failure affected the page as a whole (rather than specific MCIDs).
    pub unread_all: bool,
    /// Specific `(stream, mcid)` sequences that experienced an unread XObject/form failure.
    pub unread_sequences: crate::fasthash::FastSet<(Option<ObjectId>, i64)>,
    /// Colour operators with mismatched operand counts (ISO 32000-1, 8.6.8).
    pub invalid_colours: Vec<String>,
    /// Defects of the content streams.
    pub content_defects: Vec<String>,
    /// `(stream_id, mcid)` -> leaf indices belonging to that marked-content sequence.
    pub sequences: SequenceTable,
    /// All marked-content sequence records in painting order (including empty sequences).
    pub marked: Vec<MarkedSequence>,
    /// The marks around leaves and sequences, see [`PageContent::marks_of`].
    pub marks: Vec<MarkList>,
    /// `(stream_id, mcid)` -> `/Alt` or `/ActualText` directly on the sequence property list.
    pub sequence_texts: crate::fasthash::FastMap<(Option<ObjectId>, i64), String>,
}

impl PageContent {
    /// A page of which nothing was read, and why.
    fn unread(page_number: u32, unread: Vec<String>) -> Self {
        Self {
            page_number,
            leaves: Vec::new(),
            appearances: Vec::new(),
            other_texts: Vec::new(),
            lacks_appearances: false,
            fields: Vec::new(),
            lacks_fields: false,
            media_box: None,
            crop_box: None,
            rotation: 0,
            unread_all: !unread.is_empty(),
            unread_sequences: Default::default(),
            unread,
            invalid_colours: Vec::new(),
            content_defects: Vec::new(),
            sequences: SequenceTable::default(),
            marked: Vec::new(),
            marks: Vec::new(),
            sequence_texts: Default::default(),
        }
    }

    /// The marks around a sequence that has replacement texts, and its own.
    pub fn marks_of(&self, sequence: &MarkedSequence) -> Option<&MarkList> {
        marks_of(&self.marks, sequence)
    }

    /// All that the page shows, in the order of painting.
    pub fn painted(&self) -> impl Iterator<Item = &Leaf> {
        self.leaves.iter().chain(&self.appearances)
    }

    /// The leaf at a position in `painted`.
    #[inline]
    pub fn painted_at(&self, index: usize) -> &Leaf {
        match index.checked_sub(self.leaves.len()) {
            None => &self.leaves[index],
            Some(index) => &self.appearances[index],
        }
    }

    pub fn painted_len(&self) -> usize {
        self.leaves.len() + self.appearances.len()
    }

    /// All texts, also those that do not matter for what the page looks like, and the position of
    /// each for `text_at`.
    pub fn texts(&self) -> impl Iterator<Item = (usize, &Leaf)> {
        let all = self.painted().chain(&self.other_texts).enumerate();
        all.filter(|(_, leaf)| leaf.kind == LeafKind::Text)
    }

    /// The texts of all annotations.
    pub fn annotation_texts(&self) -> impl Iterator<Item = &Leaf> {
        let all = self.appearances.iter().chain(&self.other_texts);
        all.filter(|leaf| leaf.kind == LeafKind::Text)
    }

    /// The text at a position that `texts` gives.
    pub fn text_at(&self, index: usize) -> &Leaf {
        match index.checked_sub(self.painted_len()) {
            None => self.painted_at(index),
            Some(index) => &self.other_texts[index],
        }
    }

    /// A page past the limit for the content of the whole document.
    fn past_limit(index: usize) -> Self {
        let reason = page_budget::DOCUMENT_LIMIT.to_string();
        Self::unread(index as u32 + 1, vec![reason])
    }
}

pub fn invert(m: [f64; 6]) -> Option<[f64; 6]> {
    let det = m[0] * m[3] - m[1] * m[2];
    if det.abs() < 1e-12 {
        return None;
    }
    let (a, b, c, d) = (m[3] / det, -m[1] / det, -m[2] / det, m[0] / det);
    Some([a, b, c, d, -(a * m[4] + c * m[5]), -(b * m[4] + d * m[5])])
}

pub const IDENTITY: [f64; 6] = [1.0, 0.0, 0.0, 1.0, 0.0, 0.0];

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

/// The box of a page. A rectangle can name any two opposite corners (ISO 32000-1, 7.9.5).
fn finite_box(b: [f64; 4]) -> Option<Bounds> {
    let bounds = Bounds::new(b[0], b[1], b[2], b[3]);
    bounds.is_finite().then(|| bounds.in_order())
}

trait Node<'a>: Copy {
    type Items: Iterator<Item = Self>;
    fn items(self) -> Option<Self::Items>;
    fn f64(self) -> Option<f64>;
    fn u64(self) -> Option<u64>;
    fn boolean(self) -> Option<bool>;
    fn str(self) -> Option<&'a str>;
    fn null(self) -> bool;
}

impl<'a> Node<'a> for &'a Value {
    type Items = std::slice::Iter<'a, Value>;
    fn items(self) -> Option<Self::Items> {
        self.as_array().map(|a| a.iter())
    }
    fn f64(self) -> Option<f64> {
        self.as_f64()
    }
    fn u64(self) -> Option<u64> {
        self.as_u64()
    }
    fn boolean(self) -> Option<bool> {
        self.as_bool()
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
    fn f64(self) -> Option<f64> {
        self.as_f64()
    }
    fn u64(self) -> Option<u64> {
        self.as_u64()
    }
    fn boolean(self) -> Option<bool> {
        self.as_bool()
    }
    fn str(self) -> Option<&'a str> {
        self.as_str()
    }
    fn null(self) -> bool {
        self.is_null()
    }
}

mod leaf_key {
    pub const KIND: usize = 0;
    pub const BOUNDS: usize = 1;
    pub const LINE_WIDTH: usize = 2;
    pub const STROKED: usize = 3;
    pub const CTM: usize = 4;
    pub const MARK_LIST: usize = 5;
    pub const ARTIFACT: usize = 6;
    pub const STREAM_OBJECT_ID: usize = 7;
    pub const RASTER_OPERATOR: usize = 8;
    pub const OPERATOR: usize = 9;
    pub const CLIP_LIST: usize = 10;
    pub const POINTS: usize = 11;
    pub const TEXT_CLIP: usize = 12;
    pub const OC_HIDDEN: usize = 13;
    pub const STREAM_UNPAINTED: usize = 14;
    pub const CLIP_NULL: usize = 15;
    pub const RENDER_MODE: usize = 16;
    pub const COUNT: usize = 17;
    pub const KEYS: [&str; COUNT] = {
        let mut k = [""; COUNT];
        k[KIND] = "kind";
        k[BOUNDS] = "bounds";
        k[LINE_WIDTH] = "lineWidth";
        k[STROKED] = "stroked";
        k[CTM] = "ctm";
        k[MARK_LIST] = "markList";
        k[ARTIFACT] = "artifact";
        k[STREAM_OBJECT_ID] = "streamObjectId";
        k[RASTER_OPERATOR] = "rasterOperator";
        k[OPERATOR] = "operator";
        k[CLIP_LIST] = "clipList";
        k[POINTS] = "points";
        k[TEXT_CLIP] = "textClip";
        k[OC_HIDDEN] = "ocHidden";
        k[STREAM_UNPAINTED] = "streamUnpainted";
        k[CLIP_NULL] = "clipNull";
        k[RENDER_MODE] = "renderMode";
        k
    };
}

mod string_key {
    pub const FONT_NAME: usize = 0;
    pub const STREAM_OBJECT_ID: usize = 1;
    pub const KEYS: [&str; 2] = {
        let mut k = [""; 2];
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

type SharedFont = (std::sync::Arc<Value>, Option<std::sync::Arc<str>>);
type SharedFonts = std::sync::Arc<std::sync::Mutex<HashMap<Vec<u8>, SharedFont>>>;

struct FontShare {
    last: Option<(Vec<u8>, SharedFont)>,
    all: SharedFonts,
    none: Option<SharedFont>,
    no_marks: MarkList,
}

impl Default for FontShare {
    fn default() -> Self {
        Self {
            last: None,
            all: SharedFonts::default(),
            none: None,
            no_marks: std::sync::Arc::from([]),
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

    fn get(&mut self, encoded: Option<&[u8]>) -> SharedFont {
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

    #[inline]
    fn none_font(&mut self) -> SharedFont {
        self.none
            .get_or_insert_with(|| (std::sync::Arc::new(Value::Null), None))
            .clone()
    }
}

#[allow(clippy::too_many_arguments)]
fn leaf_from_record_ref(
    rec: crate::leafcode::RecordRef<'_>,
    positions: &[Option<usize>; leaf_key::COUNT],
    clips: &[ClipList],
    marks: &[MarkList],
    no_marks: &MarkList,
    none_font: &SharedFont,
    page_fonts: &[SharedFont],
    page_transforms: &[std::sync::Arc<TextTransform>],
    text_op: (usize, u32, u32),
    text_geom: &crate::walker::TextGeometry,
    geom: Option<crate::walker::TextGeometryLeaf>,
) -> Option<Leaf> {
    use leaf_key::*;
    let (string_count, font_meta_id, transform_id) = text_op;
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
        LeafKind::Text => match geom {
            Some(entry) => text_geom.rects_of(entry),
            None => {
                let count = string_count.max(1);
                if count == 1 {
                    Rects::One(None)
                } else {
                    Rects::Many(vec![None; count])
                }
            }
        },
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
    let clip_list = field(CLIP_LIST).and_then(|b| crate::leafcode::View::new(b).u64());
    let mark_list = field(MARK_LIST).and_then(|b| crate::leafcode::View::new(b).u64());
    let marks = mark_list.and_then(|list| marks.get(list as usize));
    let marks = marks.unwrap_or(no_marks).clone();
    let ((font, font_object), text_transform) = if kind == LeafKind::Text {
        let shared = page_fonts
            .get(font_meta_id as usize)
            .unwrap_or(none_font)
            .clone();
        let transform = page_transforms.get(transform_id as usize).cloned();
        (shared, transform)
    } else {
        (none_font.clone(), None)
    };
    let glyph_rects = geom
        .filter(|_| kind == LeafKind::Text)
        .map(|entry| text_geom.glyph_rects_of(entry));
    let count = |slot| {
        let count = field(slot).and_then(|b| crate::leafcode::View::new(b).as_i64());
        count
            .and_then(|count| u32::try_from(count).ok())
            .unwrap_or(0)
    };
    let is_true = |slot| {
        field(slot)
            .and_then(|b| bool_of(crate::leafcode::View::new(b)))
            .unwrap_or(false)
    };
    let shown = !is_true(OC_HIDDEN) && !is_true(STREAM_UNPAINTED) && !is_true(CLIP_NULL);
    let invisible = kind == LeafKind::Text
        && field(RENDER_MODE).and_then(|b| crate::leafcode::View::new(b).as_i64()) == Some(3);
    Some(Leaf {
        kind,
        rects,
        marks,
        artifact: is_true(ARTIFACT),
        in_form: !field(STREAM_OBJECT_ID).is_none_or(|b| null_of(crate::leafcode::View::new(b))),
        operator: field_str(RASTER_OPERATOR)
            .or_else(|| field_str(OPERATOR))
            .map(lopdf::content::operator_name),
        font_object,
        font,
        text_transform,
        raw: Raw::default(),
        clips: clip_list.and_then(|list| clips.get(list as usize).cloned()),
        strings: Runs::default(),
        glyph_rects: glyph_rects.unwrap_or_default(),
        to_unicode: false,
        shown,
        invisible,
        points: count(POINTS),
        text_clip: count(TEXT_CLIP),
    })
}

#[allow(clippy::too_many_arguments)]
fn decode_strings_from_ref(
    doc: &Document,
    decoders: &mut Decoders,
    page_decoders: &mut [Option<Option<usize>>],
    glyphs: &mut Vec<Glyph>,
    groups_buf: &mut Vec<usize>,
    rec: crate::leafcode::RecordRef<'_>,
    positions: &[Option<usize>; 2],
    leaf: &mut Leaf,
    page: ObjectId,
    (ops, strings, font_id): (&crate::walker::TextOperands, std::ops::Range<usize>, u32),
    kept: Option<&[u32]>,
) {
    if leaf.kind != LeafKind::Text {
        return;
    }
    use string_key::*;
    let field = |k: usize| -> Option<&[u8]> { positions[k].map(|i| rec.value_bytes(i)) };
    let decoder = if let Some(slot) = page_decoders.get_mut(font_id as usize) {
        if let Some(cached) = *slot {
            cached.and_then(|idx| decoders.at(idx))
        } else if let Some(font) = leaf.font_object.as_deref() {
            let idx = decoders.get_index(doc, font);
            *slot = Some(Some(idx));
            decoders.at(idx)
        } else {
            *slot = Some(None);
            None
        }
    } else {
        None
    };
    let decoder = match decoder {
        Some(d) => Some(d),
        None if leaf.font_object.is_some() => decoders.get(doc, leaf.font_object.as_deref()),
        None => match field(FONT_NAME).and_then(|b| str_of(crate::leafcode::View::new(b))) {
            Some(name) => {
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
                    Some(lopdf::Object::Dictionary(font)) => {
                        decoders.get_direct(doc, format!("direct:{form:?}:{page:?}:{name}"), font)
                    }
                    _ => None,
                }
            }
            None => None,
        },
    };

    let (start, end) = (strings.start, strings.end);
    let total = end - start;
    let run_count = leaf.rects.len();
    leaf.strings = Runs::collect_in(0..run_count, glyphs, |i, out| {
        let entry_idx = match kept {
            Some(k) => match k.get(i) {
                Some(&idx) if (idx as usize) < total => start + idx as usize,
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
    let need_merge = match kept {
        None => total == run_count && total > 1 && (ops.entry_group(end - 1) as usize) + 1 < total,
        Some(k) => k.len() == run_count && k.len() > 1,
    };
    if need_merge {
        groups_buf.clear();
        match kept {
            None => {
                groups_buf.extend((start..end).map(|idx| ops.entry_group(idx) as usize));
            }
            Some(k) => {
                let mut last: Option<(u32, usize)> = None;
                for &idx in k {
                    let idx = idx as usize;
                    if idx >= total {
                        break;
                    }
                    let g = ops.entry_group(start + idx);
                    let next = match last {
                        Some((prev, n)) if prev == g => n,
                        Some((_, n)) => n + 1,
                        None => 0,
                    };
                    last = Some((g, next));
                    groups_buf.push(next);
                }
            }
        }
        merge_leaf_groups(leaf, groups_buf);
        leaf.compact();
    }
}

fn merge_leaf_groups(leaf: &mut Leaf, groups: &[usize]) {
    if groups.len() != leaf.rects.len() || !groups.last().is_some_and(|&g| g + 1 < groups.len()) {
        return;
    }
    let count = groups.last().map_or(0, |&g| g + 1);
    let is_monotonic =
        groups.first() == Some(&0) && groups.windows(2).all(|w| w[1] == w[0] || w[1] == w[0] + 1);
    if is_monotonic {
        if count == 1 {
            let mut acc = None;
            for r in leaf.rects.as_slice().iter().flatten() {
                acc = union(acc, *r);
            }
            leaf.rects = Rects::One(acc);
        } else if let Rects::Many(v) = &mut leaf.rects {
            let mut prev_g = usize::MAX;
            for (i, &g) in groups.iter().enumerate() {
                let r = v[i];
                if g != prev_g {
                    v[g] = r;
                    prev_g = g;
                } else if let Some(r) = r {
                    v[g] = union(v[g], r);
                }
            }
            v.truncate(count);
        }
        if !leaf.strings.merge_monotonic(groups, count) {
            let mut strings: Vec<Option<Vec<Glyph>>> = vec![Some(Vec::new()); count];
            for (i, &g) in groups.iter().enumerate() {
                strings[g] = match (strings[g].take(), leaf.strings.get(i)) {
                    (Some(mut a), Some(b)) => {
                        a.extend_from_slice(b);
                        Some(a)
                    }
                    _ => None,
                };
            }
            leaf.strings = strings.into_iter().collect();
        }
        if leaf.glyph_rects.len() == groups.len()
            && !leaf.glyph_rects.merge_monotonic(groups, count)
        {
            let mut glyph_rects: Vec<Vec<Bounds>> = vec![Vec::new(); count];
            for (i, &g) in groups.iter().enumerate() {
                if let Some(r) = leaf.glyph_rects.get(i) {
                    glyph_rects[g].extend(r);
                }
            }
            leaf.glyph_rects = glyph_rects.into_iter().map(Some).collect();
        }
        return;
    }
    let mut rects = vec![None; count];
    let mut strings: Vec<Option<Vec<Glyph>>> = vec![Some(Vec::new()); count];
    let mut glyph_rects: Vec<Vec<Bounds>> = vec![Vec::new(); count];
    for (i, &g) in groups.iter().enumerate() {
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
}

pub(crate) fn page_resources(doc: &Document, page: ObjectId) -> Option<&lopdf::Dictionary> {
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

/// Marker prefix for pre-computed ISO 32000-1 content syntax defects.
const SYNTAX_DEFECT: &str = "\u{2}";

/// Collects ISO 32000-1 content-stream defects for a page (lone-CR streams, syntax/operator
/// defects, operator state/operand violations, and indirect references inside embedded CMaps).
/// `cmap_references` are the fonts whose CMap holds one.
fn content_defects(
    streams: &[ObjectId],
    failing: &HashMap<ObjectId, String>,
    state_violation: Option<&str>,
    cmap_references: &[&str],
) -> Vec<String> {
    let mut defects = Vec::new();
    for &id in streams {
        let Some(message) = failing.get(&id) else {
            continue;
        };
        defects.push(match message.strip_prefix(SYNTAX_DEFECT) {
            Some(defect) => defect.to_string(),
            None => lone_cr_defect(id),
        });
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

/// Why the content of a page that could not be walked cannot be read: the filter of a stream, or
/// else the syntax. A stream that is over the limit is no fault of the document.
fn undecodable_content(doc: &Document, contents: &[ObjectId], share: &PageShare) -> Option<String> {
    let mut data = Vec::new();
    for (i, &id) in contents.iter().enumerate() {
        if i > 0 {
            data.push(b'\n');
        }
        let Some(stream) = doc.get_object(id).ok().and_then(|o| o.as_stream().ok()) else {
            continue;
        };
        let remaining = crate::pdf_utils::MAX_CONTENT_DECOMPRESSED_BYTES.saturating_sub(data.len());
        match stream.decompressed_content_with_limit(remaining) {
            Ok(decoded) => {
                // Its syntax is read as well.
                share.add_work(8 * decoded.len() as u64);
                data.extend(decoded);
            }
            Err(lopdf::Error::Decompress(lopdf::DecompressError::MemoryLimitExceeded {
                ..
            })) => return None,
            Err(reason) => {
                return Some(format!(
                    "Content stream cannot be decoded: {reason} (ISO 32000-1, 7.4)"
                ))
            }
        }
    }
    content_syntax_defect(&data)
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

/// Evaluates `work` across `0..count` in parallel within memory `budget`, returning results
/// in index order and propagating `lopdf::real_parser()` to worker threads.
/// Work may also run on the calling thread.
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
            // The caller takes item zero. Reserve one item before starting each
            // worker, since earlier workers may have claimed all the rest.
            let next = AtomicUsize::new(1);
            let real_parser = lopdf::real_parser();
            let active = threads.min(count);
            let run = |mut index| {
                let mut mine = Vec::new();
                while index < count {
                    let result =
                        std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| work(index)));
                    mine.push((index, result));
                    index = next.fetch_add(1, Ordering::Relaxed);
                }
                mine
            };
            let per_worker = std::thread::scope(|scope| {
                let mut handles = Vec::with_capacity(active - 1);
                for _ in 1..active {
                    let index = next.fetch_add(1, Ordering::Relaxed);
                    if index >= count {
                        break;
                    }
                    handles.push(scope.spawn(move || {
                        lopdf::set_real_parser(real_parser);
                        run(index)
                    }));
                }
                let mut results = Vec::with_capacity(handles.len() + 1);
                results.push(run(0));
                for handle in handles {
                    results.push(
                        handle
                            .join()
                            .unwrap_or_else(|p| std::panic::resume_unwind(p)),
                    );
                }
                results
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
        hooks.colors(),
    )
}

/// Limits for the content of all pages, see [`PageBudget`].
#[derive(Clone, Copy)]
struct Limits {
    kept_bytes: u64,
    work: u64,
}

/// The first pages, as long as they are within both limits.
struct KeptPages<'r> {
    memory: PageBudget,
    /// Has the limit for the work, and knows which pages are past one of the limits.
    room: &'r Reading,
    pages: BTreeMap<usize, std::thread::Result<PageContent>>,
}

impl<'r> KeptPages<'r> {
    fn new(kept_bytes: u64, room: &'r Reading) -> Self {
        Self {
            memory: PageBudget::new(kept_bytes),
            room,
            pages: BTreeMap::new(),
        }
    }

    fn keeps(&self, page: usize) -> bool {
        page < self.room.end()
    }

    /// Whether pages should now be read from the first on.
    #[cfg(not(target_arch = "wasm32"))]
    fn is_busy(&self) -> bool {
        self.memory.wastes() || self.room.is_busy()
    }

    /// Adds a page that was read. Returns the pages that are past a limit now.
    #[must_use = "it takes time to drop them"]
    fn add(
        &mut self,
        index: usize,
        page: std::thread::Result<PageContent>,
        cost: u64,
        share: &PageShare,
    ) -> BTreeMap<usize, std::thread::Result<PageContent>> {
        self.memory.add(index, cost + share.extra());
        self.room.stop_at(self.memory.end());
        share.count_work();
        self.pages.insert(index, page);
        self.pages.split_off(&self.room.end())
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
pub(crate) fn stream_bytes(doc: &Document) -> u64 {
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
    colors: Option<Arc<dyn ColorHooks>>,
) -> Vec<PageContent> {
    let room = Reading::new(page_budget::MAX_READING_BYTES, limits.work);
    let mut kept = KeptPages::new(limits.kept_bytes, &room);
    let threads = if cfg!(target_arch = "wasm32") || pages.len() < 2 {
        0
    } else {
        threads.min(pages.len())
    };
    let all_fonts = SharedFonts::default();
    let reading = crate::walker::DocumentReading::new(colors);
    if threads == 0 {
        let mut builder = PageBuilder::new(&all_fonts, &reading.font_values.cmaps);
        for index in 0..pages.len() {
            crate::wasm_memory::grow_ahead();
            if !kept.keeps(index) {
                break;
            }
            let share = room.page(index);
            let walked = crate::walker::walk_page(doc, pages, index, &reading, Some(&share));
            let mut page = builder.build(doc, pages, failing, index, walked, &share);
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
        let weights = page_weights(doc, pages);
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
        let run_worker = || {
            let mut builder = PageBuilder::new(&all_fonts, &reading.font_values.cmaps);
            let kept = || kept.lock().unwrap_or_else(|e| e.into_inner());
            let (lock, wake) = &queue;
            loop {
                let from_first = kept().is_busy();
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
                let res = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                    let mut guard = WalkGuard {
                        queue: &queue,
                        weight: w,
                        released: false,
                    };
                    if !kept().keeps(page_idx) {
                        return PageContent::past_limit(page_idx);
                    }
                    let walked =
                        crate::walker::walk_page(doc, pages, page_idx, &reading, Some(&share));
                    if !kept().keeps(page_idx) {
                        return PageContent::past_limit(page_idx);
                    }
                    let mut page = {
                        let _slot = builds.enter(w, budget, small_limit);
                        guard.release();
                        builder.build(doc, pages, failing, page_idx, walked, &share)
                    };
                    page.leaves.shrink_to_fit();
                    page
                }));
                let cost = res.as_ref().map_or(0, page_budget::cost);
                // The pages past a limit know it before those that wait for this one go on.
                let past = kept().add(page_idx, res, cost, &share);
                drop(past);
                drop(share);
            }
        };
        std::thread::scope(|scope| {
            let handles: Vec<_> = (1..threads)
                .map(|_| {
                    scope.spawn(|| {
                        lopdf::set_real_parser(real_parser);
                        run_worker();
                    })
                })
                .collect();
            run_worker();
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
        crate::fasthash::sort_indices_by_weight_desc(&mut order, &weights);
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
    cmap_references: HashMap<String, bool>,
    fonts: FontShare,
    glyphs: Vec<Glyph>,
    groups: Vec<usize>,
}

impl PageBuilder {
    fn new(fonts: &SharedFonts, cmaps: &Arc<CMaps>) -> Self {
        Self {
            decoders: Decoders::sharing(cmaps.clone()),
            cmaps: cmaps.clone(),
            cmap_references: HashMap::new(),
            fonts: FontShare::sharing(fonts),
            glyphs: Vec::new(),
            groups: Vec::new(),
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
        share: &PageShare,
    ) -> PageContent {
        let page_number = index as u32 + 1;
        match walked {
            Ok(crate::walker::PageWalk {
                media_box,
                crop_box,
                rotation,
                leaves: mut batch,
                text_operands: text_ops,
                text_geometry: text_geom,
                font_metas,
                text_transforms,
                clips,
                marks,
                sequences: marked,
                state_violation,
                syntax_defects,
                invalid_colours,
                unread,
                unread_all,
                unread_sequences,
                appearances,
            }) => {
                let page_fonts: Vec<SharedFont> = font_metas
                    .iter()
                    .map(|bytes| self.fonts.get(Some(bytes)))
                    .collect();
                let mut page_decoders: Vec<Option<Option<usize>>> = vec![None; page_fonts.len()];
                let none_font = self.fonts.none_font();
                let no_marks = self.fonts.no_marks.clone();
                let page_transforms: Vec<Arc<TextTransform>> =
                    text_transforms.into_iter().map(Arc::new).collect();
                let kl_count = batch.key_lists().len();
                let leaf_pos_table: Vec<[Option<usize>; leaf_key::COUNT]> = batch
                    .key_lists()
                    .iter()
                    .map(|kl| crate::leafcode::key_positions(kl, &leaf_key::KEYS))
                    .collect();
                let mut str_pos_table: Vec<Option<[Option<usize>; 2]>> = vec![None; kl_count];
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
                        let clip_ref = &clips;
                        let mark_ref = &marks;
                        let no_marks_ref = &no_marks;
                        let none_font_ref = &none_font;
                        let page_fonts_ref = &page_fonts;
                        let page_transforms_ref = &page_transforms;
                        let ops_ref = &text_ops;
                        let geom_ref = &text_geom;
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
                                        let mut ops_cursor = ops_ref.cursor_at(start);
                                        let mut geom_cursor = geom_ref.cursor_at(start);
                                        let mut local_leaves = Vec::with_capacity(end - start);
                                        let mut local_indices = Vec::with_capacity(end - start);
                                        let mut local_dropped = Vec::new();
                                        for i in start..end {
                                            let (strings, font_id, transform_id) =
                                                ops_ref.next_for_leaf(i, &mut ops_cursor);
                                            let geom = geom_ref.next_for_leaf(i, &mut geom_cursor);
                                            let rec = batch_ref.get(i);
                                            let lpos = &pos_ref[rec.key_list_id()];
                                            let Some(l) = leaf_from_record_ref(
                                                rec,
                                                lpos,
                                                clip_ref,
                                                mark_ref,
                                                no_marks_ref,
                                                none_font_ref,
                                                page_fonts_ref,
                                                page_transforms_ref,
                                                (strings.len(), font_id, transform_id),
                                                geom_ref,
                                                geom,
                                            ) else {
                                                local_dropped.push(i);
                                                continue;
                                            };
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
                        let mut geom_cursor = 0usize;
                        for (mut chunk_leaves, chunk_indices, chunk_dropped) in chunks {
                            for idx in chunk_dropped {
                                batch.mark_dropped(idx);
                            }
                            for (l, &i) in chunk_leaves.iter_mut().zip(&chunk_indices) {
                                if l.kind == LeafKind::Text {
                                    let (strings, font_id, _) =
                                        text_ops.next_for_leaf(i, &mut ops_cursor);
                                    let geom = text_geom.next_for_leaf(i, &mut geom_cursor);
                                    let kept = geom.and_then(|g| text_geom.kept_of(g));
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
                                        &mut page_decoders,
                                        &mut self.glyphs,
                                        &mut self.groups,
                                        rec,
                                        &spos,
                                        l,
                                        pages[index],
                                        (&text_ops, strings, font_id),
                                        kept,
                                    );
                                }
                            }
                            leaves.append(&mut chunk_leaves);
                            leaf_rec_indices.extend_from_slice(&chunk_indices);
                        }
                    }
                } else {
                    let mut ops_cursor = 0usize;
                    let mut geom_cursor = 0usize;
                    for i in 0..batch_len {
                        let (strings, font_id, transform_id) =
                            text_ops.next_for_leaf(i, &mut ops_cursor);
                        let geom = text_geom.next_for_leaf(i, &mut geom_cursor);
                        let rec = batch.get(i);
                        let kl = rec.key_list_id();
                        let lpos = &leaf_pos_table[kl];
                        let Some(mut l) = leaf_from_record_ref(
                            rec,
                            lpos,
                            &clips,
                            &marks,
                            &no_marks,
                            &none_font,
                            &page_fonts,
                            &page_transforms,
                            (strings.len(), font_id, transform_id),
                            &text_geom,
                            geom,
                        ) else {
                            batch.mark_dropped(i);
                            continue;
                        };
                        if l.kind == LeafKind::Text {
                            let kept = geom.and_then(|g| text_geom.kept_of(g));
                            let spos = *str_pos_table[kl].get_or_insert_with(|| {
                                crate::leafcode::key_positions(rec.keys(), &string_key::KEYS)
                            });
                            decode_strings_from_ref(
                                doc,
                                &mut self.decoders,
                                &mut page_decoders,
                                &mut self.glyphs,
                                &mut self.groups,
                                rec,
                                &spos,
                                &mut l,
                                pages[index],
                                (&text_ops, strings, font_id),
                                kept,
                            );
                        }
                        leaves.push(l);
                        leaf_rec_indices.push(i);
                    }
                }
                // Of the text of other annotations, only the fonts are looked at, and what they paint
                // only matters behind the text of these and around fields.
                let own_leaves = leaf_rec_indices.partition_point(|&i| i < appearances.start);
                let is_content = |leaf: &Leaf, record: usize| {
                    let ranges = &appearances.with_text;
                    let next = ranges.partition_point(|range| range.end <= record);
                    let is_in = ranges
                        .get(next)
                        .is_some_and(|range| range.contains(&record));
                    leaf.kind == LeafKind::Text && is_in
                };
                let mut painted = leaves[own_leaves..]
                    .iter()
                    .zip(&leaf_rec_indices[own_leaves..]);
                let is_needed = !appearances.fields.is_empty()
                    || painted.any(|(leaf, &record)| is_content(leaf, record));
                let is_seen = |leaf: &Leaf, record: usize| {
                    is_needed
                        && record < appearances.needed
                        && (leaf.kind != LeafKind::Text || is_content(leaf, record))
                };
                let mut kept = own_leaves;
                for at in own_leaves..leaves.len() {
                    let record = leaf_rec_indices[at];
                    if leaves[at].kind == LeafKind::Text || is_seen(&leaves[at], record) {
                        leaves.swap(kept, at);
                        leaf_rec_indices.swap(kept, at);
                        kept += 1;
                    } else {
                        batch.mark_dropped(record);
                    }
                }
                leaves.truncate(kept);
                leaf_rec_indices.truncate(kept);
                let sequences = SequenceTable::build(&marked, &leaves[..own_leaves]);
                let mut walker_failing: Option<HashMap<ObjectId, String>> = None;
                let streams: Vec<ObjectId> = if syntax_defects.is_empty() && failing.is_empty() {
                    Vec::new()
                } else {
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
                            .take(appearances.start)
                            .filter(|r| r.kept())
                            .filter_map(|r| {
                                let pos = obj_id_pos[r.key_list_id()]?;
                                str_of(crate::leafcode::View::new(r.value_bytes(pos)))
                            })
                            .filter_map(|id| id.split_once(':'))
                            .filter_map(|(n, g)| Some((n.parse().ok()?, g.parse().ok()?)))
                    };
                    if !syntax_defects.is_empty() {
                        let mut merged = failing.clone();
                        for (key, defect) in &syntax_defects {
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
                    let eff = walker_failing.as_ref().unwrap_or(failing);
                    if eff.is_empty() {
                        Vec::new()
                    } else {
                        contents.iter().copied().chain(painted()).collect()
                    }
                };
                let eff_failing = walker_failing.as_ref().unwrap_or(failing);
                let mut cmap_references: Vec<&str> = Vec::new();
                let mut last_cmap_font: Option<(*const u8, usize, bool)> = None;
                for l in &leaves[..own_leaves] {
                    let Some(f) = l.font_object.as_deref() else {
                        continue;
                    };
                    let key = (f.as_ptr(), f.len());
                    let has_ref = match last_cmap_font {
                        Some((p, n, known)) if p == key.0 && n == key.1 => known,
                        _ => {
                            let known = self.cmap_has_reference(doc, f);
                            last_cmap_font = Some((key.0, key.1, known));
                            known
                        }
                    };
                    if has_ref {
                        cmap_references.push(f);
                    }
                }
                let content_defects = content_defects(
                    &streams,
                    eff_failing,
                    state_violation.as_deref(),
                    &cmap_references,
                );
                if !leaves.is_empty() {
                    // Fields already extracted onto typed `Leaf` members do not need to be
                    // hashed or retained inside `packed::Data`. On pages without
                    // text, the paths behind it are not read either.
                    const EXTRACTED_KEYS: [&str; 9] = [
                        "kind",
                        "bounds",
                        "markList",
                        "artifact",
                        "clipList",
                        "operator",
                        "rasterOperator",
                        "points",
                        "textClip",
                    ];
                    const EXTRACTED_NO_TEXT_KEYS: [&str; 14] = [
                        "kind",
                        "bounds",
                        "markList",
                        "artifact",
                        "clipList",
                        "operator",
                        "rasterOperator",
                        "points",
                        "textClip",
                        "subpaths",
                        "strokeSubpaths",
                        "strokeClosed",
                        "inlineImage",
                        "clipBounds",
                    ];
                    let has_text = !appearances.fields.is_empty()
                        || leaves.iter().any(|l| l.kind == LeafKind::Text);
                    if !has_text {
                        for (leaf_idx, l) in leaves.iter().enumerate() {
                            if matches!(l.kind, LeafKind::Path | LeafKind::Image) && !l.in_form {
                                batch.mark_drop_ctm(leaf_rec_indices[leaf_idx]);
                            }
                        }
                    } else {
                        // Prune contrast-only path and inline-image payloads (`subpaths`,
                        // `strokeSubpaths`, `strokeClosed`, `inlineImage`) for leaves painted
                        // after the last visible text leaf or whose padded bounds do not overlap
                        // any occupied cell of a 256x256 bitgrid covering the page's visible text.
                        // What is around a form field counts too, also after the last text.
                        let fields = appearances.fields.iter();
                        let fields: Vec<Bounds> = fields.map(field_outline::around).collect();
                        let texts = leaves.iter().filter(|l| l.kind == LeafKind::Text);
                        let boxes = texts.flat_map(|l| {
                            let strings = l.rects.iter().flatten();
                            strings.chain(l.glyph_rects.items())
                        });
                        let boxes = boxes.chain(&fields).copied();
                        let mut last_visible_text: Option<usize> = None;
                        let mut prunable_before_text = 0usize;
                        let mut seen_prunable = 0usize;
                        for (leaf_idx, l) in leaves.iter().enumerate() {
                            if matches!(l.kind, LeafKind::Path | LeafKind::Image) {
                                seen_prunable += 1;
                                continue;
                            }
                            if l.kind != LeafKind::Text {
                                continue;
                            }
                            last_visible_text = Some(leaf_idx);
                            prunable_before_text = seen_prunable;
                        }
                        if !fields.is_empty() {
                            last_visible_text = Some(leaves.len());
                            prunable_before_text = seen_prunable;
                        }
                        if seen_prunable > 0 {
                            let padded_roi = (prunable_before_text > 0)
                                .then(|| {
                                    let mut roi: Option<[f64; 4]> = None;
                                    for b in boxes.clone() {
                                        let x0 = b.left.min(b.right);
                                        let y0 = b.bottom.min(b.top);
                                        let x1 = b.left.max(b.right);
                                        let y1 = b.bottom.max(b.top);
                                        if !(x1 > x0 && y1 > y0) {
                                            continue;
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
                                    }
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
                                    let mark_box = |b: Bounds| {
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
                                    boxes.clone().for_each(mark_box);
                                    (r, inv_w, inv_h, TextGrid::Small(grid))
                                } else {
                                    let inv_w = 256.0 / (r[2] - r[0]);
                                    let inv_h = 256.0 / (r[3] - r[1]);
                                    let mut grid = Box::new([[0u64; 4]; 256]);
                                    let mark_box = |b: Bounds| {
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
                                    boxes.clone().for_each(mark_box);
                                    (r, inv_w, inv_h, TextGrid::Fine(grid))
                                }
                            });
                            // Keep compact subpath geometry for small tagged paths (e.g. inline
                            // drawn check boxes and their interior marks) on non-CAD pages so
                            // downstream structural checks can inspect their exact outlines even
                            // when they sit beside text rather than overlapping a text glyph box.
                            let is_small_tagged_path = |l: &Leaf| {
                                l.kind == LeafKind::Path
                                    && !l.artifact
                                    && l.shown
                                    && l.points <= 16
                                    && l.marks.iter().any(|m| m.mcid.is_some())
                                    && l.rects.first().copied().flatten().is_some_and(|b| {
                                        let b = b.in_order();
                                        b.width() <= 24.0 && b.height() <= 24.0
                                    })
                            };
                            let keep_small_tagged = leaves
                                .iter()
                                .filter(|l| is_small_tagged_path(l))
                                .take(513)
                                .count()
                                <= 512;
                            for (leaf_idx, l) in leaves.iter().enumerate() {
                                if !matches!(l.kind, LeafKind::Path | LeafKind::Image) {
                                    continue;
                                }
                                if keep_small_tagged && is_small_tagged_path(l) {
                                    continue;
                                }
                                let drop_it = match (last_visible_text, &text_grid) {
                                    // What is painted through the shapes of a text is its colour.
                                    _ if l.text_clip != 0 => false,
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
                                    if !l.in_form {
                                        batch.mark_drop_ctm(leaf_rec_indices[leaf_idx]);
                                    }
                                }
                            }
                        }
                    }
                    let excluded: &[&str] = if has_text {
                        &EXTRACTED_KEYS
                    } else {
                        &EXTRACTED_NO_TEXT_KEYS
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
                let mut sequence_texts: crate::fasthash::FastMap<(Option<ObjectId>, i64), String> =
                    Default::default();
                for seq in &marked {
                    if seq.mark_list.is_none() {
                        continue;
                    }
                    let own = marks_of(&marks, seq).and_then(|marks| marks.last());
                    let own = own.and_then(|m| m.alt.as_ref().or(m.actual_text.as_ref()));
                    let (Some(mcid), Some(own)) = (seq.mcid, own) else {
                        continue;
                    };
                    sequence_texts
                        .entry((seq.stream_id, mcid))
                        .or_insert_with(|| own.to_string());
                }
                let of_annotations = leaves.split_off(own_leaves).into_iter();
                let of_annotations = of_annotations.zip(leaf_rec_indices.drain(own_leaves..));
                let (seen, others): (Vec<_>, Vec<_>) =
                    of_annotations.partition(|(leaf, record)| is_seen(leaf, *record));
                let without_records =
                    |leaves: Vec<(Leaf, usize)>| leaves.into_iter().map(|(leaf, _)| leaf).collect();
                PageContent {
                    page_number,
                    appearances: without_records(seen),
                    other_texts: without_records(others),
                    lacks_appearances: appearances.is_incomplete,
                    fields: appearances.fields,
                    lacks_fields: appearances.lacks_fields,
                    media_box: media_box.and_then(finite_box),
                    crop_box: crop_box.and_then(finite_box),
                    rotation: rotation.rem_euclid(360),
                    leaves,
                    unread,
                    unread_all,
                    unread_sequences,
                    invalid_colours,
                    content_defects,
                    sequences,
                    marked,
                    marks,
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
                let content_defects = if contents.iter().any(|id| failing.contains_key(id)) {
                    content_defects(&contents, failing, None, &[])
                } else if error.ends_with("invalid page Contents") {
                    vec![
                        "Page /Contents entry must be a stream or an array of streams (ISO 32000-1, Table 30)"
                            .to_string(),
                    ]
                } else if error.ends_with("invalid page MediaBox") {
                    vec![
                        "Page /MediaBox entry must be an array of four numbers (ISO 32000-1, 7.9.5 & Table 30)"
                            .to_string(),
                    ]
                } else if error.ends_with("invalid page CropBox") {
                    vec![
                        "Page /CropBox entry must be an array of four numbers (ISO 32000-1, 7.9.5 & Table 30)"
                            .to_string(),
                    ]
                } else if error.contains("limit") || error.contains("MemoryLimitExceeded") {
                    // No fault of the document.
                    Vec::new()
                } else {
                    undecodable_content(doc, &contents, share)
                        .into_iter()
                        .collect()
                };
                PageContent {
                    content_defects,
                    ..PageContent::unread(page_number, vec![error])
                }
            }
        }
    }
}

type Walked = Result<crate::walker::PageWalk, String>;

/// About how many bytes of content each page has, with the forms in its resources. Pages may share
/// one dictionary of forms, which is added up once.
#[cfg(not(target_arch = "wasm32"))]
fn page_weights(doc: &Document, pages: &[ObjectId]) -> Vec<usize> {
    let mut forms = HashMap::new();
    let mut weight = |&page: &ObjectId| {
        let listed = page_resources(doc, page)
            .and_then(|r| r.get_opt(b"XObject"))
            .and_then(|x| crate::pdf_utils::get_dict(doc, x));
        let forms = listed.map_or(0, |xobjects| {
            *forms
                .entry(std::ptr::from_ref(xobjects))
                .or_insert_with(|| forms_weight(doc, xobjects))
        });
        contents_weight(doc, page).saturating_add(forms)
    };
    pages.iter().map(&mut weight).collect()
}

#[cfg(not(target_arch = "wasm32"))]
fn forms_weight(doc: &Document, xobjects: &lopdf::Dictionary) -> usize {
    let is_form = |s: &&lopdf::Stream| {
        s.dict.get_opt(b"Subtype").and_then(|t| t.as_name().ok()) == Some(b"Form")
    };
    xobjects
        .iter()
        .filter_map(|(_, o)| o.as_reference().ok())
        .filter_map(|id| doc.get_object(id).ok()?.as_stream().ok())
        .filter(is_form)
        .map(|s| s.content.len())
        .sum()
}

#[cfg(not(target_arch = "wasm32"))]
fn contents_weight(doc: &Document, page: ObjectId) -> usize {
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
    match doc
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
    }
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

    const CLIP: &str = "0 0 m 90 0 l 50 90 l W n ";

    const UNLIMITED: Limits = Limits {
        kept_bytes: u64::MAX,
        work: u64::MAX,
    };

    /// Estimated bytes of the first page, and the work for it.
    fn first_page(doc: &Document, pages: &[ObjectId]) -> (u64, u64) {
        let room = Reading::new(u64::MAX, u64::MAX);
        let share = room.page(0);
        let reading = Default::default();
        let read = crate::walker::walk_page(doc, pages, 0, &reading, Some(&share));
        read.unwrap();
        let page = &load_with_hooks(doc, &pages[..1], &HashMap::new(), &DEFAULT_HOOKS)[0];
        (page_budget::cost(page) + share.extra(), share.work())
    }

    /// A page with `content`. `/R` is a property list with an `/ActualText` and an `/Alt` of a
    /// million letters, `/F` a form that paints a box.
    fn with_long_texts(content: &str) -> (Document, Vec<ObjectId>) {
        use lopdf::{dictionary, Object, Stream};
        let (mut doc, pages) = with_contents(1, |_| content.to_string());
        let text = doc.add_object(Object::string_literal(vec![b'a'; 1_000_000]));
        let form = dictionary! {
            "Type" => "XObject",
            "Subtype" => "Form",
            "BBox" => vec![0.into(), 0.into(), 99.into(), 99.into()]
        };
        let form = doc.add_object(Stream::new(form, b"0 0 9 9 re f".to_vec()));
        let resources = dictionary! {
            "Properties" => dictionary! {
                "R" => dictionary! { "ActualText" => text, "Alt" => text }
            },
            "XObject" => dictionary! { "F" => form }
        };
        let page = doc.get_object_mut(pages[0]).unwrap();
        page.as_dict_mut().unwrap().set("Resources", resources);
        (doc, pages)
    }

    #[test]
    fn content_shares_the_marks_around_it() {
        const BOX: &str = "0 0 9 9 re f ";
        let (open, close) = ("/Span /R BDC ".repeat(60), "EMC ".repeat(60));
        let boxes = BOX.repeat(5000);
        let (doc, pages) = with_long_texts(&format!(
            "{open}{boxes}/F Do /Span /R BDC {BOX}EMC {BOX}{close}{BOX}"
        ));
        let page = &load(&doc, &pages)[0];
        assert_eq!(page.unread, Vec::<String>::new());
        let marks: Vec<_> = page.leaves.iter().map(|leaf| &leaf.marks).collect();
        let is_shared = |list: &&MarkList| std::sync::Arc::ptr_eq(list, marks[0]);
        // The last three: inside one more mark, after its end, and outside of all.
        let (inner, last) = (marks.len() - 3, marks.len() - 1);
        assert!(marks[..inner].iter().all(is_shared));
        assert!(is_shared(&marks[last - 1]));
        assert_eq!((marks[inner].len(), marks[last].len()), (61, 0));
        assert!(marks[inner]
            .iter()
            .zip(marks[0].iter())
            .all(|(a, b)| std::sync::Arc::ptr_eq(a, b)));
        for text in marks[inner].iter().map(|m| &m.actual_text) {
            assert_eq!(
                text.as_ref().unwrap().len(),
                crate::pdf_utils::MAX_TEXT_BYTES
            );
        }
        assert_eq!(page.marked.len(), 61);
        let lists = page.marked.iter().map(|sequence| page.marks_of(sequence));
        assert!(lists
            .enumerate()
            .all(|(i, list)| list.unwrap().len() == i + 1));
        assert!(first_page(&doc, &pages).0 < 20_000_000);
    }

    #[test]
    fn texts_of_marks_count_for_a_page() {
        let bytes = |mark: &str| {
            let (doc, pages) = with_long_texts(&format!("/Span {mark} BDC EMC ").repeat(1000));
            first_page(&doc, &pages).0
        };
        let texts = 2 * 1000 * crate::pdf_utils::MAX_TEXT_BYTES as u64;
        assert!(bytes("/R") >= bytes("<<>>") + texts);
    }

    #[test]
    fn clip_paths_and_their_uses_count_for_a_page() {
        let bytes = |clips: usize, shapes: usize| {
            let (doc, pages) =
                with_contents(1, |_| CLIP.repeat(clips) + &"0 0 9 9 re f ".repeat(shapes));
            first_page(&doc, &pages).0
        };
        let (none, some) = (bytes(0, 1), bytes(1000, 1));
        assert!(some > none + 1_000_000, "{none} {some}");
        // Shapes that all clip paths apply to share a list of them.
        assert_eq!(bytes(1000, 101) - bytes(0, 101), some - none);
        // With each clip path there is a new list.
        let (doc, pages) = with_contents(1, |_| format!("{CLIP}0 0 9 9 re f ").repeat(1000));
        let lists = first_page(&doc, &pages).0 - bytes(1000, 1000);
        assert_eq!(lists, 1000 * 999 / 2 * page_budget::CLIP_USE_BYTES);
    }

    #[test]
    fn objects_keep_the_clip_paths_that_apply_to_them() {
        let shape = "0 0 9 9 re f ";
        let content =
            format!("{shape}q {CLIP}{shape}{shape}q {CLIP}{shape}Q {shape}Q {shape}{CLIP}{shape}");
        let (doc, pages) = with_contents(1, |_| content.clone());
        let page = &load(&doc, &pages)[0];
        let lists: Vec<_> = page.leaves.iter().map(|leaf| leaf.clips.clone()).collect();
        let lengths = page.leaves.iter().map(|leaf| leaf.clip_shapes().len());
        assert_eq!(lengths.collect::<Vec<_>>(), [0, 1, 1, 2, 1, 0, 1]);
        let is_shared = |a: usize, b: usize| {
            let [a, b] = [a, b].map(|at| lists[at].as_ref().unwrap());
            std::sync::Arc::ptr_eq(a, b)
        };
        assert!(is_shared(1, 2) && is_shared(1, 4) && !is_shared(1, 3) && !is_shared(1, 6));
    }

    #[test]
    fn axis_aligned_wide_clip_rectangles_omit_clip_shapes() {
        let shape = "0 0 9 9 re f ";
        let wide_rect = "0 0 612 792 re W* n ";
        let narrow_rect = "0 0 1 10 re W* n ";
        let content = format!("q {wide_rect}{shape}Q q {narrow_rect}{shape}Q q {CLIP}{shape}Q");
        let (doc, pages) = with_contents(1, |_| content.clone());
        let page = &load(&doc, &pages)[0];
        let lengths: Vec<_> = page
            .leaves
            .iter()
            .map(|leaf| leaf.clip_shapes().len())
            .collect();
        assert_eq!(lengths, [0, 1, 1]);
    }

    #[test]
    fn operands_in_arrays_and_dictionaries_take_work() {
        let work = |content: &str| {
            let (doc, pages) = with_contents(1, |_| content.to_string());
            first_page(&doc, &pages).1 - content.len() as u64
        };
        let one = page_budget::work(0, 0, 1);
        // Reading them takes longer than numbers alone, by two operands for each operation.
        assert_eq!(work("[] 0 d"), work("0 w") + 4 * one);
        // The bytes of names and strings are copied.
        assert_eq!(work("[() 1 [2 3]] TJ"), work("[] TJ") + 6 * one);
        let marked = work("/P << /A [1 2] /B << /C (c) >> >> DP");
        assert_eq!(marked, work("/P <<>> DP") + 6 * one);
    }

    #[test]
    fn operations_that_take_longer_count_for_more() {
        let work = |content: &str| {
            let (doc, pages) = with_contents(1, |_| content.to_string());
            first_page(&doc, &pages).1 - content.len() as u64
        };
        let one = page_budget::work(0, 0, 1);
        assert!(work("/P BMC EMC") > work("/P MP q") + 4 * one);
        assert!(work("0 0 m 1 2 3 4 5 6 c n") > work("0 0 m 1 2 l n"));
        assert!(work(CLIP) > work(&CLIP.replace('W', "q")) + 8 * one);
        // Longer strings take longer, and replacement texts even more.
        let string = "a".repeat(1600);
        assert_eq!(work(&format!("({string}) Tj")), work("() Tj") + 100 * one);
        let marks = |text: &str| work(&format!("/P << /ActualText ({text}) >> BDC EMC"));
        assert!(marks(&string) > marks("") + 400 * one);
        // Large streams are decoded in several tries.
        let large = 3 * page_budget::SHARE_STEP as usize;
        assert_eq!(work(&" ".repeat(large)), page_budget::SHARE_STEP);
        // What follows damage is read twice.
        assert!(work("1 2 ] w q Q q Q") > work("1 2 w q Q q Q") + 8 * one);
    }

    #[test]
    fn long_lists_of_a_page_take_work() {
        let (mut doc, pages) = with_contents(1, |_| String::new());
        let before = first_page(&doc, &pages).1;
        let page = doc.get_dictionary_mut(pages[0]).unwrap();
        let content = page.get(b"Contents").unwrap().clone();
        page.set("Contents", vec![content; 1000]);
        page.set("Annots", vec![lopdf::Object::Null; 1000]);
        // Two operands for each entry.
        let lists = page_budget::work(0, 0, 4000);
        assert_eq!(first_page(&doc, &pages).1, before + lists);
    }

    #[test]
    fn looking_for_what_is_wrong_with_a_page_takes_work() {
        let (doc, pages) = with_contents(1, |_| "q Q ".repeat(1000));
        let room = Reading::new(u64::MAX, u64::MAX);
        let share = room.page(0);
        let contents = doc.get_page_contents(pages[0]);
        assert_eq!(undecodable_content(&doc, &contents, &share), None);
        assert!(share.work() >= 4 * 4000);
    }

    #[test]
    fn a_page_can_have_many_clip_paths() {
        let (doc, pages) = with_contents(1, |_| CLIP.repeat(50_000) + "0 0 9 9 re f");
        let page = &load(&doc, &pages)[0];
        assert_eq!(page.unread, [""; 0]);
        assert_eq!(page.leaves[0].clip_shapes().len(), 50_000);
    }

    #[test]
    fn a_page_ends_at_an_operation_with_too_many_operands() {
        let (doc, pages) = with_contents(1, |_| {
            let numbers = "1 ".repeat(1_000_001);
            format!("0 0 9 9 re f [{numbers}] 0 d 0 0 9 9 re f")
        });
        let page = &load(&doc, &pages)[0];
        assert_eq!(page.leaves.len(), 1);
        assert_eq!(page.unread, ["SEMANTIC_PDF_INVALID: too many values"]);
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
                None,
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
                None,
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
        let alone = load_pages(&doc, &pages, &HashMap::new(), 0, 0, UNLIMITED, None);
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
                        None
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
            None,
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
    #[cfg(not(target_arch = "wasm32"))]
    fn the_caller_works_on_pages_and_reports_the_first_panic_in_order() {
        use std::sync::atomic::{AtomicUsize, Ordering};

        let caller = std::thread::current().id();
        let pages = each_parallel(2, 8, &[], usize::MAX, &|i| {
            (i, std::thread::current().id() == caller)
        });
        assert_eq!(pages, [(0, true), (1, false)]);
        for (caller_panics, expected) in [(true, "first"), (false, "second")] {
            let visits = [const { AtomicUsize::new(0) }; 4];
            let panic = std::panic::catch_unwind(|| {
                each_parallel(4, 2, &[1; 4], 2, &|i| {
                    visits[i].fetch_add(1, Ordering::Relaxed);
                    match i {
                        0 if caller_panics => panic!("first"),
                        1 => panic!("second"),
                        _ => i,
                    }
                })
            });
            assert_eq!(panic.unwrap_err().downcast_ref::<&str>(), Some(&expected));
            assert_eq!(visits.map(AtomicUsize::into_inner), [1; 4]);
        }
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
    fn an_extgstate_sets_the_line_width_on_every_thread() {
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
        for threads in [0, 2] {
            let pages = load_pages(
                &doc,
                &pages,
                &HashMap::new(),
                threads,
                usize::MAX,
                UNLIMITED,
                None,
            );
            assert_eq!(pages[1].leaves[0].raw.get_f64("lineWidth"), Some(5.));
        }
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
    fn a_path_in_a_form_has_its_place_on_the_page() {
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
            None,
        );
        let path_leaf = loaded[0]
            .leaves
            .iter()
            .find(|l| l.kind == LeafKind::Path)
            .expect("path leaf inside Form XObject");
        assert!(path_leaf.in_form);
        let place = path_leaf.bounds(0).unwrap();
        // From (5, 7) to (25, 27) in the form, with a line that is 2 wide there.
        let sides = [place.left, place.bottom, place.right, place.top];
        assert_eq!(sides, [102.0, 203.0, 113.0, 214.0]);
    }
}
