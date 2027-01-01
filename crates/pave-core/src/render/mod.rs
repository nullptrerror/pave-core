// Copyright 2026 Matias Miranda Noriega (NullPtrError)
// SPDX-License-Identifier: MPL-2.0

//! Clean-room ISO 32000-1 on-demand page backdrop evaluator for WCAG 2.x contrast analysis.
//!
//! Evaluates the composited sRGB colour behind any painted text object at arbitrary page
//! coordinates, supporting filled/stroked/dashed paths, non-rectangular clipping paths,
//! raster & stencil images, axial/radial/function shadings, tiling & shading patterns,
//! all 16 PDF blend modes, isolated & non-isolated transparency groups, and Alpha/Luminosity
//! soft masks.

pub mod blend;
pub mod image;
pub mod mesh;
pub mod shading;

use crate::color::{parse_space, to_rgb, Space};
use crate::content_model::{invert, FillIndex, Leaf, LeafKind, PageContent, IDENTITY};
use crate::fasthash::FastMap;
use crate::function::Function;
use crate::hooks::ColorHooks;
use crate::models::Bounds;
use crate::packed::Raw;
use crate::page_budget::{PageShare, WORK_STEP};
use crate::pdf_utils::{get_array, get_dict, get_dict_entry, get_number, resolve};
use crate::walker::{DocumentReading, PaintCost, Painted};
use blend::{composite, composite_over_opaque, lum, remove_initial_backdrop, BlendMode};
use image::DecodedImage;
use lopdf::{Document, ObjectId};
use serde_json::Value;
use shading::Shading;
use std::cell::{Cell, OnceCell, RefCell};
use std::collections::VecDeque;
use std::rc::Rc;
use std::sync::{Arc, Condvar, Mutex};

/// Steps for the colours behind the text of one page.
const MAX_WORK: u64 = 1 << 30;
/// Steps that painting one leaf at one point counts for besides those of its geometry.
const PAINT_WORK: usize = 32;
/// Lines of a stroke that are looked at together.
const STROKE_RUN: usize = 32;
/// Bytes of an image that are decoded in the time of a step.
const BYTES_PER_STEP: usize = 16;
/// Steps for an image or a shading that cannot be decoded, which may show only at its end.
const MAX_IMAGE_WORK: usize = 1 << 20;
/// Rows that a page is divided into to find what lies at a height.
const MAX_BANDS: usize = 256;
/// Entries in all rows together. With more there are fewer rows.
const MAX_BAND_ENTRIES: usize = 1 << 24;
/// Maximum total decoded raster bytes cached on a single page scene.
const MAX_SCENE_IMAGE_BYTES: usize = 128 * 1024 * 1024;
/// Maximum total decoded raster bytes retained in a document-level `SharedImageCache`.
const MAX_SHARED_IMAGE_BYTES: usize = 192 * 1024 * 1024;
/// Estimated memory of the patterns and masks of a page that are kept for the next point, with
/// their images.
const MAX_SUB_SCENE_BYTES: usize = 256 * 1024 * 1024;
/// Memory of a leaf of a pattern or mask besides its points.
const BYTES_PER_LEAF: usize = 1024;
/// Maximum recursion depth for nested tiling patterns and soft-mask forms.
const MAX_SUBSCENE_DEPTH: usize = 4;

type InFlightSlot = Arc<(Mutex<Option<Option<Arc<DecodedImage>>>>, Condvar)>;

/// Bounded, thread-safe document-level cache of decoded Image XObjects shared across pages
/// during a single contrast scan. Deduplicates both shared `ObjectId` references (including
/// concurrent in-flight decodes) and distinct XObjects that carry byte-identical compressed
/// streams and dictionaries (common in merged PDFs with repeated backgrounds, watermarks,
/// or letterheads).
#[derive(Default)]
pub struct SharedImageCache {
    inner: Mutex<SharedImageCacheInner>,
    /// What images, shadings, patterns and masks share besides.
    reading: Arc<DocumentReading>,
}

#[derive(Default)]
struct SharedImageCacheInner {
    by_id: FastMap<ObjectId, Option<Arc<DecodedImage>>>,
    by_fp: FastMap<(usize, u64, u64), Vec<ObjectId>>,
    in_flight: FastMap<ObjectId, InFlightSlot>,
    order: VecDeque<ObjectId>,
    total_bytes: usize,
}

impl SharedImageCache {
    pub fn new(colors: Option<Arc<dyn ColorHooks>>) -> Self {
        Self {
            reading: Arc::new(DocumentReading::new(colors)),
            ..Self::default()
        }
    }

    fn fingerprint(content: &[u8]) -> (usize, u64, u64) {
        // Two independent 64-bit FNV-1a/Fx-style hashes over raw stream bytes; collisions are
        // strictly guarded by full byte-for-byte content + dictionary equality below.
        let mut h1: u64 = 0xcbf29ce484222325;
        let mut h2: u64 = 0x9e3779b97f4a7c15;
        let (chunks, rem) = content.as_chunks::<8>();
        for &c in chunks {
            let v = u64::from_le_bytes(c);
            h1 = (h1 ^ v).wrapping_mul(0x100000001b3);
            h2 = h2
                .rotate_left(13)
                .wrapping_add(v)
                .wrapping_mul(0x9e3779b185ebca87);
        }
        for &b in rem {
            h1 = (h1 ^ b as u64).wrapping_mul(0x100000001b3);
            h2 = h2
                .rotate_left(7)
                .wrapping_add(b as u64)
                .wrapping_mul(0x9e3779b185ebca87);
        }
        (content.len(), h1, h2)
    }

    /// Whether the image is there already.
    fn has(&self, id: ObjectId) -> bool {
        let inner = self.inner.lock();
        inner.is_ok_and(|inner| inner.by_id.contains_key(&id))
    }

    fn wait_in_flight(slot: &InFlightSlot) -> Option<Arc<DecodedImage>> {
        let (lock, cvar) = &**slot;
        let Ok(mut state) = lock.lock() else {
            return None;
        };
        while state.is_none() {
            match cvar.wait(state) {
                Ok(g) => state = g,
                Err(_) => return None,
            }
        }
        state.clone().flatten()
    }

    fn get_or_decode(&self, doc: &Document, id: ObjectId) -> Option<Arc<DecodedImage>> {
        // 1. Fast O(1) lookup by ObjectId or concurrent in-flight decode.
        if let Ok(guard) = self.inner.lock() {
            if let Some(cached) = guard.by_id.get(&id) {
                return cached.clone();
            }
            if let Some(slot) = guard.in_flight.get(&id).cloned() {
                drop(guard);
                return Self::wait_in_flight(&slot);
            }
        }

        // 2. Compute stream fingerprint outside the lock for collision-free dedup.
        let stream_ref = doc.get_object(id).ok().and_then(|o| o.as_stream().ok());
        let fp = stream_ref.map(|s| Self::fingerprint(&s.content));

        // 3. Re-check cache / in-flight / content-fingerprint dedup, and claim in-flight slot.
        let claimed_slot = if let Ok(mut guard) = self.inner.lock() {
            if let Some(cached) = guard.by_id.get(&id) {
                return cached.clone();
            }
            if let Some(slot) = guard.in_flight.get(&id).cloned() {
                drop(guard);
                return Self::wait_in_flight(&slot);
            }
            if let (Some(stream), Some(fp_key)) = (stream_ref, fp) {
                let matched_entry = guard.by_fp.get(&fp_key).and_then(|cand_ids| {
                    cand_ids.iter().find_map(|&cid| {
                        let other = doc.get_object(cid).ok()?.as_stream().ok()?;
                        if other.content == stream.content && other.dict == stream.dict {
                            guard.by_id.get(&cid).cloned()
                        } else {
                            None
                        }
                    })
                });
                if let Some(entry) = matched_entry {
                    // Alias this ObjectId to the existing Arc without extra image memory cost.
                    guard.by_id.insert(id, entry.clone());
                    return entry;
                }
            }
            let slot: InFlightSlot = Arc::new((Mutex::new(None), Condvar::new()));
            guard.in_flight.insert(id, Arc::clone(&slot));
            Some(slot)
        } else {
            None
        };

        // Ensure waiters are always released even if decoding unwinds.
        struct InFlightGuard<'a> {
            cache: &'a SharedImageCache,
            id: ObjectId,
            slot: Option<InFlightSlot>,
        }
        impl Drop for InFlightGuard<'_> {
            fn drop(&mut self) {
                if let Some(slot) = self.slot.take() {
                    if let Ok(mut guard) = self.cache.inner.lock() {
                        guard.in_flight.remove(&self.id);
                    }
                    let (lock, cvar) = &*slot;
                    if let Ok(mut state) = lock.lock() {
                        *state = Some(None);
                    }
                    cvar.notify_all();
                }
            }
        }
        let mut inflight_guard = InFlightGuard {
            cache: self,
            id,
            slot: claimed_slot,
        };

        // 4. Decode outside the lock so sibling page threads never block on JPEG/JPX decoding.
        let decoded = image::decode_xobject(doc, id, &self.reading).map(Arc::new);

        let result = if let Ok(mut guard) = self.inner.lock() {
            guard.in_flight.remove(&id);
            if let Some(cached) = guard.by_id.get(&id) {
                cached.clone()
            } else {
                if let Some(ref img) = decoded {
                    let need = img.byte_size();
                    if need <= MAX_SHARED_IMAGE_BYTES {
                        while guard.total_bytes + need > MAX_SHARED_IMAGE_BYTES {
                            let Some(old_id) = guard.order.pop_front() else {
                                break;
                            };
                            if let Some(Some(old_img)) = guard.by_id.remove(&old_id) {
                                guard.total_bytes =
                                    guard.total_bytes.saturating_sub(old_img.byte_size());
                            }
                        }
                        guard.total_bytes += need;
                        guard.order.push_back(id);
                        guard.by_id.insert(id, decoded.clone());
                        if let Some(fp_key) = fp {
                            guard.by_fp.entry(fp_key).or_default().push(id);
                        }
                    }
                } else {
                    guard.by_id.insert(id, None);
                }
                decoded
            }
        } else {
            decoded
        };

        if let Some(slot) = inflight_guard.slot.take() {
            let (lock, cvar) = &*slot;
            if let Ok(mut state) = lock.lock() {
                *state = Some(result.clone());
            }
            cvar.notify_all();
        }
        result
    }
}

/// Pre-parsed rendering attributes of a text leaf reused across all glyph samples.
#[derive(Debug, Clone)]
pub struct TextPaintStyle {
    groups: Vec<GroupSpec>,
    blend: BlendMode,
    own_soft_mask: Option<SoftMaskSpec>,
    fg_pattern: Option<PatternSpec>,
}

impl TextPaintStyle {
    pub fn from_leaf(leaf: &Leaf, fg_pattern_key: &str) -> Self {
        let has_groups = leaf.raw.has_nonempty_array("groups");
        let blend_name = leaf.raw.get_str("blendModeName");
        let has_soft_mask = leaf.raw.is_true("ownSoftMask");
        let has_pattern = !leaf.raw.is_null(fg_pattern_key);
        Self::from_leaf_parts(
            leaf,
            fg_pattern_key,
            has_groups,
            blend_name,
            has_soft_mask,
            has_pattern,
        )
    }

    pub fn from_leaf_parts(
        leaf: &Leaf,
        fg_pattern_key: &str,
        has_groups: bool,
        blend_name: Option<&str>,
        has_soft_mask: bool,
        has_pattern: bool,
    ) -> Self {
        let groups = if has_groups {
            leaf.raw
                .decode_transient("groups")
                .map(|v| parse_groups(&v))
                .unwrap_or_default()
        } else {
            Vec::new()
        };
        let blend = BlendMode::from_name(blend_name);
        let own_soft_mask = if has_soft_mask {
            leaf.raw
                .decode_transient("softMaskGroup")
                .and_then(|val| parse_soft_mask_value(&val))
        } else {
            None
        };
        let fg_pattern = if has_pattern {
            leaf.raw
                .decode_transient(fg_pattern_key)
                .and_then(|v| parse_pattern(&v))
        } else {
            None
        };
        Self {
            groups,
            blend,
            own_soft_mask,
            fg_pattern,
        }
    }

    pub fn blend(&self) -> BlendMode {
        self.blend
    }

    pub fn has_fg_pattern(&self) -> bool {
        self.fg_pattern.is_some()
    }

    pub fn is_plain_uniform_eligible(&self) -> bool {
        self.groups.is_empty() && self.own_soft_mask.is_none() && self.fg_pattern.is_none()
    }

    /// True when the text's style has no per-pixel soft mask, no foreground pattern, and every
    /// enclosing transparency group has no mask and covers `rect` (or is unbounded), so a uniform
    /// root-level backdrop yields a single uniform `(bg, rendered_fg)` across the entire box.
    pub fn is_uniform_backdrop_eligible(&self, rect: Bounds) -> bool {
        if self.own_soft_mask.is_some() || self.fg_pattern.is_some() {
            return false;
        }
        if self.groups.is_empty() {
            return true;
        }
        let r = bounds_arr(rect);
        self.groups.iter().all(|g| {
            g.mask.is_none()
                && g.bbox
                    .is_none_or(|b| b[0] <= r[0] && b[1] <= r[1] && b[2] >= r[2] && b[3] >= r[3])
        })
    }

    /// Composites `(fg_rgb, fg_alpha)` over a uniform opaque root-level backdrop `bg` through
    /// `self.groups` and `self.blend` (valid whenever `self.is_uniform_backdrop_eligible` holds).
    pub fn composite_uniform(&self, bg: [f64; 3], fg_rgb: [f64; 3], fg_alpha: f64) -> [f64; 3] {
        if self.groups.is_empty() {
            return composite_over_opaque(bg, fg_rgb, fg_alpha, self.blend);
        }
        let mut cur_rgb = bg;
        let mut cur_alpha = 1.0;
        let mut stack: Vec<GroupFrame<'_>> = Vec::with_capacity(self.groups.len());
        for spec in &self.groups {
            let parent_rgb = cur_rgb;
            let parent_alpha = cur_alpha;
            let initial_backdrop = if spec.isolated { [0.0; 3] } else { parent_rgb };
            if spec.isolated {
                cur_rgb = [0.0; 3];
                cur_alpha = 0.0;
            }
            stack.push(GroupFrame {
                spec,
                parent_rgb,
                parent_alpha,
                initial_backdrop,
                group_alpha: 0.0,
            });
        }
        apply_paint_step(
            &mut stack,
            &mut cur_rgb,
            &mut cur_alpha,
            fg_rgb,
            fg_alpha,
            self.blend,
        );
        while let Some(frame) = stack.pop() {
            let group_alpha = frame.group_alpha;
            let (parent_rgb, parent_alpha) = (frame.parent_rgb, frame.parent_alpha);
            if group_alpha <= 1e-12 {
                cur_rgb = parent_rgb;
                continue;
            }
            let intrinsic_rgb = if frame.spec.isolated {
                cur_rgb
            } else {
                remove_initial_backdrop(cur_rgb, frame.initial_backdrop, group_alpha)
            };
            let eff_alpha = (group_alpha * frame.spec.alpha).clamp(0.0, 1.0);
            let (out_rgb, _) = composite(
                parent_rgb,
                parent_alpha,
                intrinsic_rgb,
                eff_alpha,
                frame.spec.blend,
            );
            cur_rgb = out_rgb;
            if let Some(outer) = stack.last_mut() {
                outer.group_alpha = outer.group_alpha + eff_alpha - outer.group_alpha * eff_alpha;
            }
        }
        cur_rgb
    }
}

/// Owned spatial backdrop index and lazy caches for one `PageContent` (main page, pattern cell,
/// or soft-mask form). Kept separate from `&Document` / `&PageContent` so nested sub-scenes
/// are constructed and cached once per page rather than rebuilt per sample point.
struct SceneIndex {
    entries: Vec<BackdropEntry>,
    parsed_entries: Box<[OnceCell<ParsedLeaf>]>,
    y_min: f64,
    band_height: f64,
    bands: Vec<Vec<u32>>,
    cache: RefCell<SceneCache>,
    shared: Arc<SharedImageCache>,
    work: Rc<Work>,
    depth: usize,
}

impl Drop for SceneIndex {
    fn drop(&mut self) {
        let images = self.cache.get_mut().image_bytes;
        let held = self.work.images_at(self.depth);
        self.work.resize(held, images, 0);
    }
}

/// Counts the steps for a page, its patterns and its masks, and the memory that they take. What
/// takes long is counted, not measured, so the result does not depend on the computer.
pub(crate) struct Work {
    steps: Cell<u64>,
    /// The steps that the other pages know of.
    reported: Cell<u64>,
    /// With more steps, they get to know of them.
    next_report: Cell<u64>,
    /// The memory of all meshes, patterns and masks that exist now.
    sub_scene_bytes: Cell<usize>,
    /// The memory of the images that the page itself keeps now.
    image_bytes: Cell<usize>,
    /// Whether a colour depends on something that cannot be read, such as a damaged image.
    needs_lost_paint: Cell<bool>,
    share: PageShare,
}

impl Work {
    pub fn new(share: PageShare) -> Self {
        Self {
            steps: Cell::new(0),
            reported: Cell::new(0),
            next_report: Cell::new(WORK_STEP),
            sub_scene_bytes: Cell::new(0),
            image_bytes: Cell::new(0),
            needs_lost_paint: Cell::new(false),
            share,
        }
    }
    /// Counts `steps` and returns whether there are any left.
    #[inline]
    fn add(&self, steps: usize) -> bool {
        self.steps
            .set(self.steps.get().saturating_add(steps as u64));
        if self.steps.get() > self.next_report.get() {
            self.report();
        }
        !self.is_over()
    }
    /// Lets the other pages know of the steps so far. Stops if those before took all there are.
    #[cold]
    pub fn report(&self) {
        let steps = self.steps.get().min(MAX_WORK);
        self.share.add_work(steps - self.reported.replace(steps));
        self.share.count_work();
        self.next_report
            .set(self.steps.get().saturating_add(WORK_STEP));
        if !self.share.is_kept() {
            self.stop();
        }
    }
    fn stop(&self) {
        self.steps.set(u64::MAX);
    }
    /// What counts the images of the page itself, or those of its patterns and masks.
    fn images_at(&self, depth: usize) -> &Cell<usize> {
        match depth {
            0 => &self.image_bytes,
            _ => &self.sub_scene_bytes,
        }
    }
    /// Changes a part of the memory of the page that `held` counts. Waits for other pages if there
    /// is no room for more.
    fn resize(&self, held: &Cell<usize>, before: usize, now: usize) {
        held.set(held.get() - before + now);
        if now < before {
            self.share.shrink(self.bytes());
        } else if !self.share.need(self.bytes()) {
            self.stop();
        }
    }
    fn bytes(&self) -> u64 {
        // Patterns and masks take up to twice their estimate.
        (self.image_bytes.get() + 2 * self.sub_scene_bytes.get()) as u64
    }
    /// Reads the content of a pattern or a mask, and counts what that takes.
    fn read(
        &self,
        read: impl FnOnce(Option<&PageShare>, &mut PaintCost) -> Result<Painted, String>,
    ) -> Option<Painted> {
        let mut cost = PaintCost::default();
        let besides = self.bytes();
        let painted = (self.share).read_besides(besides, |share| read(Some(share), &mut cost));
        self.add_reading(&cost);
        painted.ok()
    }
    /// Counts what it takes to read the content of a pattern or a mask and prepare it.
    fn add_reading(&self, cost: &PaintCost) {
        self.add(cost.bytes + 4 * (cost.operations + cost.operands + cost.record_bytes));
    }
    /// Notes that something is painted here, but not what.
    fn lose<T>(&self) -> Option<T> {
        self.needs_lost_paint.set(true);
        None
    }
    #[inline]
    fn is_over(&self) -> bool {
        self.steps.get() > MAX_WORK
    }
}

/// Page backdrop evaluator borrowing `PageContent` directly and reading packed leaf fields
/// via zero-allocation views so no page clone or persistent `Value` cache is retained.
pub struct BackdropScene<'a> {
    doc: &'a Document,
    page: &'a PageContent,
    index: SceneIndex,
    /// What is painted through each clip made of the shapes of a text.
    through_text: FastMap<u32, Vec<usize>>,
    /// The last of these clips that was asked for, with an index of what is painted through it.
    text_clip: RefCell<Option<(u32, SceneIndex)>>,
}

#[derive(Debug, Clone)]
struct BackdropEntry {
    leaf_idx: usize,
    bounds: [f64; 4],
    has_groups: bool,
}

#[derive(Default)]
struct SceneCache {
    clips: FastMap<usize, Arc<ParsedClip>>,
    images: FastMap<ImageKey, Option<Arc<DecodedImage>>>,
    last_image: Option<(ImageKey, Option<Arc<DecodedImage>>)>,
    image_order: VecDeque<ImageKey>,
    image_bytes: usize,
    shadings: FastMap<ResourceSource, Option<Arc<CountedShading>>>,
    patterns: FastMap<PatternKey, Option<Arc<ParsedPattern>>>,
    soft_masks: FastMap<SoftMaskKey, Option<Arc<ParsedSoftMask>>>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
enum ResourceLookupKind {
    SubDict,
    Resources,
    Object,
}

/// Identifies a PDF `/Shading` or `/Pattern` resource either by indirect `ObjectId` or by its
/// direct inline entry inside an indirect resource container (ISO 32000-1, 7.8.3 Table 33).
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
enum ResourceSource {
    Object(ObjectId),
    Direct {
        owner: ObjectId,
        kind: ResourceLookupKind,
        name: Vec<u8>,
    },
}

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
enum ImageKey {
    XObject(ObjectId),
    Inline(usize),
}

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
struct PatternKey {
    source: ResourceSource,
    matrix: [u64; 6],
    uncolored: Option<[u64; 3]>,
}

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
struct SoftMaskKey {
    group_id: ObjectId,
    matrix: [u64; 6],
    is_luminosity: bool,
    backdrop: Option<Vec<u64>>,
    transfer: Option<ObjectId>,
}

#[derive(Debug, Clone)]
struct GroupSpec {
    id: String,
    blend: BlendMode,
    alpha: f64,
    isolated: bool,
    mask: Option<SoftMaskSpec>,
    bbox: Option<[f64; 4]>,
}

#[derive(Debug, Clone)]
struct SoftMaskSpec {
    group_id: ObjectId,
    matrix: [f64; 6],
    is_luminosity: bool,
    /// The colour outside the group in the colour space of the group. Black if there is none.
    backdrop: Option<Vec<f64>>,
    transfer: Option<ObjectId>,
}

#[derive(Debug, Clone)]
struct PatternSpec {
    source: ResourceSource,
    inv_matrix: [f64; 6],
    matrix_bits: [u64; 6],
    uncolored: Option<[f64; 3]>,
}

#[derive(Debug)]
struct ParsedClip {
    even_odd: bool,
    bounds: [f64; 4],
    fill_index: FillIndex,
}

#[derive(Debug)]
struct ParsedLeaf {
    clip_bounds: Option<[f64; 4]>,
    blend: BlendMode,
    groups: Vec<GroupSpec>,
    own_soft_mask: Option<SoftMaskSpec>,
    payload: LeafPayload,
}

/// What a fill or a stroke is painted with. Nothing at all with the colorant `/None`.
#[derive(Debug)]
struct Ink {
    color: Option<[f64; 3]>,
    pattern: Option<PatternSpec>,
    /// Whether the colour or the pattern cannot be read.
    is_lost: bool,
}

impl Ink {
    const FILL: [&str; 3] = ["fillColor", "fillPattern", "lostFill"];
    const STROKE: [&str; 3] = ["strokeColor", "strokePattern", "lostStroke"];

    fn of(leaf: &Leaf, [color, pattern, lost]: [&str; 3]) -> Self {
        let has_pattern = !leaf.raw.is_null(pattern);
        let spec = has_pattern.then(|| leaf.raw.decode_transient(pattern));
        let pattern = spec.flatten().and_then(|spec| parse_pattern(&spec));
        Self {
            color: leaf.raw.get_rgb(color),
            is_lost: leaf.raw.is_true(lost) || has_pattern && pattern.is_none(),
            pattern,
        }
    }
}

#[derive(Debug)]
struct PathPayload {
    fills: bool,
    even_odd: bool,
    fill: Ink,
    fill_alpha: f64,
    /// Exact axis-aligned filled rectangle (clipped, non-stroked, no groups/masks/clips).
    solid_axis_rect: Option<([f64; 4], [f64; 3])>,
    fill_index: Option<FillIndex>,
    strokes: bool,
    stroke: Ink,
    stroke_alpha: f64,
    half_width: f64,
    line_cap: i64,
    dash: Option<(Vec<f64>, f64)>,
    stroke_subpaths: Vec<StrokedSubpath>,
}

#[derive(Debug)]
struct StrokedSubpath {
    points: Vec<[f64; 2]>,
    /// One for every `STROKE_RUN` lines, so that most lines need no look at a point far from them.
    runs: Vec<StrokeRun>,
    /// Whether a line leads from the last point to the first.
    closed: bool,
}

#[derive(Debug)]
struct StrokeRun {
    bounds: [f64; 4],
    /// The length of the subpath before the run.
    start: f64,
}

impl StrokedSubpath {
    fn new((points, closed): (Vec<[f64; 2]>, bool)) -> Self {
        let mut subpath = StrokedSubpath {
            points,
            runs: Vec::new(),
            closed,
        };
        let lines = subpath.lines();
        let mut start = 0.0;
        for first in (0..lines).step_by(STROKE_RUN) {
            let mut bounds = [f64::MAX, f64::MAX, f64::MIN, f64::MIN];
            let mut length = start;
            for line in first..(first + STROKE_RUN).min(lines) {
                let (a, b) = subpath.line(line);
                bounds[0] = bounds[0].min(a[0]).min(b[0]);
                bounds[1] = bounds[1].min(a[1]).min(b[1]);
                bounds[2] = bounds[2].max(a[0]).max(b[0]);
                bounds[3] = bounds[3].max(a[1]).max(b[1]);
                length += line_length(a, b).unwrap_or(0.0);
            }
            subpath.runs.push(StrokeRun { bounds, start });
            start = length;
        }
        subpath
    }

    fn lines(&self) -> usize {
        match self.points.len() {
            0 | 1 => 0,
            n if self.closed => n,
            n => n - 1,
        }
    }

    fn line(&self, line: usize) -> ([f64; 2], [f64; 2]) {
        let next = (line + 1) % self.points.len();
        (self.points[line], self.points[next])
    }
}

/// The length of a line, unless it is too short to have a direction.
fn line_length(a: [f64; 2], b: [f64; 2]) -> Option<f64> {
    let (dx, dy) = (b[0] - a[0], b[1] - a[1]);
    let squared = dx * dx + dy * dy;
    (squared > 1e-12 || squared.is_nan()).then(|| squared.sqrt())
}

#[derive(Debug)]
enum LeafPayload {
    Path(Box<PathPayload>),
    Image {
        key: ImageKey,
        inv_ctm: [f64; 6],
        /// What a stencil is painted with.
        ink: Option<Ink>,
        alpha: f64,
    },
    Shading {
        source: ResourceSource,
        inv_ctm: [f64; 6],
        alpha: f64,
    },
    /// Painted text run(s) inside a sub-scene (`/SMask` Form XObject or `PatternType 1`
    /// tiling pattern, ISO 32000-1 11.6.5.2 and 8.7.3).
    Text {
        rects: Vec<[f64; 4]>,
        ink: Ink,
        alpha: f64,
    },
    Empty,
}

impl LeafPayload {
    /// The number of points and boxes.
    fn size(&self) -> usize {
        match self {
            LeafPayload::Path(p) => {
                let stroked = p.stroke_subpaths.iter().map(|s| s.points.len());
                stroked.sum::<usize>() + p.fill_index.as_ref().map_or(0, |f| f.edges.len())
            }
            LeafPayload::Text { rects, .. } => rects.len(),
            _ => 0,
        }
    }
}

enum ParsedPattern {
    Shading(CountedShading),
    Tiling {
        x_step: f64,
        y_step: f64,
        bbox: [f64; 4],
        uncolored_rgb: Option<[f64; 3]>,
        scene: Box<SubScene>,
    },
}

/// A shading whose mesh counts as memory of the page.
struct CountedShading {
    shading: Shading,
    work: Rc<Work>,
}

impl CountedShading {
    fn read(
        doc: &Document,
        shading: &lopdf::Object,
        shared: &SharedImageCache,
        work: &Rc<Work>,
    ) -> Option<Self> {
        let Some(shading) = Shading::parse(doc, shading, &shared.reading.colors) else {
            work.add(MAX_IMAGE_WORK);
            return None;
        };
        let bytes = shading.bytes();
        work.add(bytes);
        work.resize(&work.sub_scene_bytes, 0, bytes);
        let work = Rc::clone(work);
        Some(Self { shading, work })
    }
}

impl Drop for CountedShading {
    fn drop(&mut self) {
        let held = &self.work.sub_scene_bytes;
        self.work.resize(held, self.shading.bytes(), 0);
    }
}

/// What a pattern cell or a mask paints.
struct SubScene {
    page: PageContent,
    index: SceneIndex,
    /// Estimated memory, without images.
    bytes: usize,
}

impl SubScene {
    fn new(
        painted: Painted,
        bbox: Option<[f64; 4]>,
        depth: usize,
        shared: &Arc<SharedImageCache>,
        work: &Rc<Work>,
    ) -> Self {
        let bytes = painted.leaves.byte_len() * 4 + painted.leaves.len() * BYTES_PER_LEAF;
        work.resize(&work.sub_scene_bytes, 0, bytes);
        let page = page_content(painted, bbox);
        // What is painted through the shapes of a text covers little.
        let is_backdrop = |leaf: &Leaf| leaf.text_clip == 0 || leaf.kind == LeafKind::Text;
        let leaves = (0..page.painted_len()).filter(|&idx| is_backdrop(page.painted_at(idx)));
        let (shared, work) = (Arc::clone(shared), Rc::clone(work));
        let index = SceneIndex::new(&page, depth, shared, work, None, leaves);
        SubScene { page, index, bytes }
    }
}

impl Drop for SubScene {
    fn drop(&mut self) {
        let work = &self.index.work;
        work.resize(&work.sub_scene_bytes, self.bytes, 0);
    }
}

struct ParsedSoftMask {
    is_luminosity: bool,
    backdrop: [f64; 3],
    transfer: Option<Arc<Function>>,
    bbox: Option<[f64; 4]>,
    scene: SubScene,
}

impl<'a> BackdropScene<'a> {
    /// Builds a spatial backdrop index sharing `shared` and optionally culling backdrop
    /// leaves outside `roi` (e.g. the union bounding box of all visible text on the page).
    pub(crate) fn new(
        doc: &'a Document,
        page: &'a PageContent,
        shared: Arc<SharedImageCache>,
        work: Rc<Work>,
        roi: Option<[f64; 4]>,
    ) -> Self {
        // Texts are no background, and nothing behind the last one is.
        let is_text = |idx: &usize| page.painted_at(*idx).kind == LeafKind::Text;
        let end = (0..page.painted_len()).rfind(is_text);
        Self::up_to(doc, page, shared, work, roi, end.unwrap_or(0))
    }

    /// A scene of all that the page paints in `area`, without the texts.
    pub(crate) fn of_all(
        doc: &'a Document,
        page: &'a PageContent,
        shared: Arc<SharedImageCache>,
        work: Rc<Work>,
        area: [f64; 4],
    ) -> Self {
        Self::up_to(doc, page, shared, work, Some(area), page.painted_len())
    }

    /// Builds the scene from the leaves before `end`.
    fn up_to(
        doc: &'a Document,
        page: &'a PageContent,
        shared: Arc<SharedImageCache>,
        work: Rc<Work>,
        roi: Option<[f64; 4]>,
        end: usize,
    ) -> Self {
        let is_text = |leaf: &Leaf| leaf.kind == LeafKind::Text;
        let mut through_text: FastMap<u32, Vec<usize>> = FastMap::default();
        for (idx, leaf) in page.painted().enumerate() {
            if leaf.text_clip != 0 && !is_text(leaf) {
                through_text.entry(leaf.text_clip).or_default().push(idx);
            }
        }
        let backdrop = (0..end).filter(|&idx| page.painted_at(idx).text_clip == 0);
        let index = SceneIndex::new(page, 0, shared, work, roi, backdrop);
        Self {
            doc,
            page,
            index,
            through_text,
            text_clip: RefCell::default(),
        }
    }

    /// Counts work that was done outside the scene.
    pub fn add_work(&self, steps: usize) {
        self.index.work.add(steps);
    }

    /// Whether the page needs more work than `MAX_WORK`, or than the pages before it left. The
    /// colours found since are wrong.
    pub fn gave_up(&self) -> bool {
        self.index.work.is_over()
    }

    /// Whether a colour found since the last call depends on something that cannot be read or is too
    /// large.
    pub fn missed_paint(&self) -> bool {
        self.index.work.needs_lost_paint.take()
    }

    /// Fast-path check: returns `Some(rgb)` when `rect` has a provably uniform solid backdrop
    /// before `before_leaf`.
    pub fn uniform_backdrop_for_box(
        &self,
        before_leaf: usize,
        style: &TextPaintStyle,
        rect: Bounds,
    ) -> Option<[f64; 3]> {
        if !style.is_uniform_backdrop_eligible(rect) {
            return None;
        }
        self.index
            .uniform_backdrop_for_box(self.page, before_leaf, rect)
    }

    /// Whether the page has no backdrop entries overlapping the text region of interest.
    #[inline]
    pub fn is_empty(&self) -> bool {
        self.index.entries.is_empty()
    }

    /// Whether an opaque rectangle that is painted after `leaf` hides all of `rect`.
    pub fn is_covered_after(&self, leaf: usize, rect: Bounds) -> bool {
        self.index.is_covered_after(self.page, leaf, rect)
    }

    /// Collects all backdrop entry indices strictly before `before_leaf` whose bounds overlap
    /// `rect`, in ascending paint order without duplicates, so per-glyph queries across a text
    /// run scan only overlapping backdrop objects instead of the full page Y-band.
    pub fn collect_run_entries(&self, before_leaf: usize, rect: Bounds, out: &mut Vec<u32>) {
        self.index.collect_run_entries(before_leaf, rect, out);
    }

    /// Filters a pre-collected `entries` slice to those overlapping `rect` in paint order.
    #[inline]
    pub fn filter_entries_for_box(&self, entries: &[u32], rect: Bounds, out: &mut Vec<u32>) {
        out.clear();
        self.index.work.add(entries.len());
        let r = bounds_arr(rect);
        for &entry_idx in entries {
            if rects_overlap(self.index.entry(entry_idx).bounds, r) {
                out.push(entry_idx);
            }
        }
    }

    /// Evaluates whether the backdrop strictly before `before_leaf` is uniformly a single
    /// opaque solid colour across `rect` using a pre-collected overlapping entry slice.
    pub fn uniform_backdrop_in_entries(
        &self,
        entries: &[u32],
        style: &TextPaintStyle,
        rect: Bounds,
    ) -> Option<[f64; 3]> {
        if !style.is_uniform_backdrop_eligible(rect) {
            return None;
        }
        self.index
            .uniform_backdrop_in_entries(self.page, entries, rect)
    }

    /// Evaluates the composited sRGB page backdrop and rendered text colour at `(x, y)` using
    /// a pre-collected slice of overlapping backdrop entries in ascending paint order.
    #[allow(clippy::too_many_arguments)]
    pub fn sample_backdrop_and_text_in_entries(
        &self,
        entries: &[u32],
        style: &TextPaintStyle,
        fg_rgb: [f64; 3],
        fg_alpha: f64,
        x: f64,
        y: f64,
    ) -> ([f64; 3], [f64; 3]) {
        self.index.sample_backdrop_and_text_from_slice(
            self.doc, self.page, entries, style, fg_rgb, fg_alpha, x, y,
        )
    }

    /// The colour of the page at `(x, y)` after `entries` are painted.
    pub fn color_at(&self, entries: &[u32], x: f64, y: f64) -> [f64; 3] {
        let all = 0..entries.len();
        let paper = [1.0; 3];
        let index = &self.index;
        let (color, _) =
            index.composite_backdrop(self.doc, self.page, entries, all, paper, 1.0, x, y, None);
        color
    }

    /// Evaluates a foreground tiling/shading pattern on a text leaf at `(x, y)`, returning
    /// `(rgb, alpha)` per ISO 32000-1 8.7.3 and 11.3.4.
    pub fn sample_text_pattern(
        &self,
        style: &TextPaintStyle,
        x: f64,
        y: f64,
    ) -> Option<([f64; 3], f64)> {
        let spec = style.fg_pattern.as_ref()?;
        let (rgb, a) = self.index.eval_pattern(self.doc, spec, x, y)?;
        (a > 1e-6).then_some((rgb, a))
    }

    /// The colour and the opacity at `(x, y)` of what is painted through the clip `clip`, which is
    /// made of the shapes of a text.
    pub fn sample_through_text(&self, clip: u32, x: f64, y: f64) -> Option<([f64; 3], f64)> {
        let leaves = self.through_text.get(&clip)?;
        let mut last = self.text_clip.borrow_mut();
        if last.as_ref().is_none_or(|(id, _)| *id != clip) {
            let work = Rc::clone(&self.index.work);
            work.add(leaves.len() + MAX_BANDS);
            let shared = Arc::clone(&self.index.shared);
            let leaves = leaves.iter().copied();
            let index = SceneIndex::new(self.page, 0, shared, work, None, leaves);
            *last = Some((clip, index));
        }
        let (_, index) = last.as_ref()?;
        let (rgb, a) = index.sample_whole(self.doc, self.page, x, y, None);
        (a > 1e-6).then_some((rgb, a))
    }
}

impl SceneIndex {
    fn new(
        page: &PageContent,
        depth: usize,
        shared: Arc<SharedImageCache>,
        work: Rc<Work>,
        roi: Option<[f64; 4]>,
        leaves: impl Iterator<Item = usize>,
    ) -> Self {
        work.add(page.painted_len());
        const CLIP_BOUNDS: usize = 0;
        const STROKED: usize = 1;
        const LINE_WIDTH: usize = 2;
        const GROUPS: usize = 3;
        const SUBPATHS: usize = 4;
        const STROKE_SUBPATHS: usize = 5;
        const OBJECT_ID: usize = 6;
        const INLINE_IMAGE: usize = 7;

        const SCENE_KEYS: &[&str] = &[
            "clipBounds",
            "stroked",
            "lineWidth",
            "groups",
            "subpaths",
            "strokeSubpaths",
            "objectId",
            "inlineImage",
        ];
        let mut slots = crate::packed::PageKeySlots::new(SCENE_KEYS);

        let include_text = depth > 0;
        let page_box = page.crop_box.or(page.media_box).map(bounds_arr);
        let mut entries = Vec::new();
        let mut y_min = f64::INFINITY;
        let mut y_max = f64::NEG_INFINITY;

        for idx in leaves {
            let leaf = page.painted_at(idx);
            if !leaf.shown
                || (!matches!(
                    leaf.kind,
                    LeafKind::Path | LeafKind::Image | LeafKind::Shading
                ) && !(include_text && leaf.kind == LeafKind::Text))
            {
                continue;
            }
            // Skip paths and images whose geometry/image payloads were pruned by the page's
            // text-ROI bitgrid (or exceeded outline cap) and therefore paint zero pixels.
            if leaf.kind == LeafKind::Path
                && slots.is_null(&leaf.raw, SUBPATHS)
                && slots.is_null(&leaf.raw, STROKE_SUBPATHS)
            {
                continue;
            }
            if leaf.kind == LeafKind::Image
                && slots.is_null(&leaf.raw, OBJECT_ID)
                && slots.is_null(&leaf.raw, INLINE_IMAGE)
            {
                continue;
            }
            // Fast pre-cull for images and non-stroked paths outside the text ROI before
            // touching packed leaf fields.
            if let (Some(r), Some(b)) = (roi, leaf.rects.first().copied().flatten()) {
                if !rects_overlap(bounds_arr(b), r)
                    && (leaf.kind == LeafKind::Image
                        || (leaf.kind == LeafKind::Path && !slots.is_true(&leaf.raw, STROKED)))
                {
                    continue;
                }
            }
            let clip = slots.get_rect(&leaf.raw, CLIP_BOUNDS);
            let raw_bounds = match leaf.kind {
                LeafKind::Path => {
                    let Some(mut b) = leaf.rects.first().copied().flatten().map(bounds_arr) else {
                        continue;
                    };
                    if slots.is_true(&leaf.raw, STROKED) {
                        let lw = slots.get_f64(&leaf.raw, LINE_WIDTH).unwrap_or(1.0).abs();
                        let pad = (lw * 0.5).max(0.5) + 1.0;
                        b[0] -= pad;
                        b[1] -= pad;
                        b[2] += pad;
                        b[3] += pad;
                    }
                    b
                }
                LeafKind::Image => {
                    let Some(b) = leaf.rects.first().copied().flatten().map(bounds_arr) else {
                        continue;
                    };
                    b
                }
                LeafKind::Shading => {
                    let Some(b) = leaf
                        .rects
                        .first()
                        .copied()
                        .flatten()
                        .map(bounds_arr)
                        .or(clip)
                        .or(page_box)
                    else {
                        continue;
                    };
                    b
                }
                LeafKind::Text => {
                    // ISO 32000-1 Table 106: render modes 3 and 7 neither fill nor stroke.
                    if matches!(leaf.raw.get_i64("renderMode").unwrap_or(0), 3 | 7) {
                        continue;
                    }
                    let mut union: Option<[f64; 4]> = None;
                    for r in leaf.rects.as_slice().iter().flatten() {
                        let arr = bounds_arr(*r);
                        union = Some(match union {
                            Some(cur) => [
                                cur[0].min(arr[0]),
                                cur[1].min(arr[1]),
                                cur[2].max(arr[2]),
                                cur[3].max(arr[3]),
                            ],
                            None => arr,
                        });
                    }
                    let Some(b) = union else {
                        continue;
                    };
                    b
                }
                _ => continue,
            };
            let Some(bounds) = (match clip {
                Some(c) => intersect_rects(raw_bounds, c),
                None => Some(raw_bounds),
            }) else {
                continue;
            };
            if bounds[2] <= bounds[0] || bounds[3] <= bounds[1] {
                continue;
            }
            if let Some(r) = roi {
                if !rects_overlap(bounds, r) {
                    continue;
                }
            }
            let has_groups = slots.has_nonempty_array(&leaf.raw, GROUPS);
            y_min = y_min.min(bounds[1]);
            y_max = y_max.max(bounds[3]);
            entries.push(BackdropEntry {
                leaf_idx: idx,
                bounds,
                has_groups,
            });
        }

        if entries.is_empty() {
            return Self {
                entries,
                parsed_entries: Box::new([]),
                y_min: 0.0,
                band_height: 1.0,
                bands: Vec::new(),
                cache: RefCell::new(SceneCache::default()),
                shared,
                work,
                depth,
            };
        }

        if let Some(pb) = page_box {
            if !y_min.is_finite() {
                y_min = pb[1];
                y_max = pb[3];
            }
        }

        if !y_min.is_finite() || !y_max.is_finite() || y_max <= y_min {
            y_min = 0.0;
            y_max = 1.0;
        }
        let mut count = MAX_BANDS;
        let (band_height, rows) = loop {
            let height = ((y_max - y_min) / count as f64).max(1e-6);
            let row = move |y| band_index(y_min, height, count, y);
            let rows = move |entry: &BackdropEntry| row(entry.bounds[1])..=row(entry.bounds[3]);
            let all = entries.iter().map(|e| rows(e).count()).sum::<usize>();
            if all <= MAX_BAND_ENTRIES || count == 1 {
                break (height, rows);
            }
            count /= 2;
        };
        let mut bands = vec![Vec::new(); count];
        for (entry_idx, entry) in (0u32..).zip(&entries) {
            for band in &mut bands[rows(entry)] {
                band.push(entry_idx);
            }
        }

        let parsed_entries = (0..entries.len())
            .map(|_| OnceCell::new())
            .collect::<Vec<_>>()
            .into_boxed_slice();

        Self {
            entries,
            parsed_entries,
            y_min,
            band_height,
            bands,
            cache: RefCell::new(SceneCache::default()),
            shared,
            work,
            depth,
        }
    }

    fn band_index(&self, y: f64) -> usize {
        band_index(self.y_min, self.band_height, self.bands.len(), y)
    }

    fn entry(&self, entry_idx: u32) -> &BackdropEntry {
        &self.entries[entry_idx as usize]
    }

    fn uniform_backdrop_for_box(
        &self,
        page: &PageContent,
        before_leaf: usize,
        rect: Bounds,
    ) -> Option<[f64; 3]> {
        if self.entries.is_empty() {
            return Some([1.0, 1.0, 1.0]);
        }
        let r = bounds_arr(rect);
        let b0 = self.band_index(r[1]);
        let b1 = self.band_index(r[3]);

        let mut topmost: Option<u32> = None;
        for band in &self.bands[b0..=b1] {
            let limit = band.partition_point(|&e| self.entry(e).leaf_idx < before_leaf);
            for &entry_idx in band[..limit].iter().rev() {
                self.work.add(1);
                if let Some(best) = topmost {
                    if entry_idx <= best {
                        break;
                    }
                }
                if rects_overlap(self.entry(entry_idx).bounds, r) {
                    topmost = Some(entry_idx);
                    break;
                }
            }
        }

        let Some(top_idx) = topmost else {
            return Some([1.0, 1.0, 1.0]);
        };
        let entry = self.entry(top_idx);
        if entry.has_groups {
            return None;
        }
        let parsed = self.parsed_entry(page, top_idx);
        if let LeafPayload::Path(p) = &parsed.payload {
            if let Some((rect_bounds, rgb)) = p.solid_axis_rect {
                if rect_bounds[0] <= r[0]
                    && rect_bounds[1] <= r[1]
                    && rect_bounds[2] >= r[2]
                    && rect_bounds[3] >= r[3]
                {
                    return Some(rgb);
                }
            }
        }
        None
    }

    fn is_covered_after(&self, page: &PageContent, leaf: usize, rect: Bounds) -> bool {
        if self.entries.is_empty() {
            return false;
        }
        let r = bounds_arr(rect);
        let holds = |area: [f64; 4]| {
            area[0] <= r[0] && area[1] <= r[1] && area[2] >= r[2] && area[3] >= r[3]
        };
        // What covers the text is in each band that the text is in.
        let band = &self.bands[self.band_index(r[1])];
        let start = band.partition_point(|&entry| self.entry(entry).leaf_idx <= leaf);
        self.work.add(band.len() - start);
        band[start..].iter().any(|&at| {
            let entry = self.entry(at);
            if entry.has_groups || !holds(entry.bounds) {
                return false;
            }
            match &self.parsed_entry(page, at).payload {
                LeafPayload::Path(path) => {
                    path.solid_axis_rect.is_some_and(|(area, _)| holds(area))
                }
                _ => false,
            }
        })
    }

    fn collect_run_entries(&self, before_leaf: usize, rect: Bounds, out: &mut Vec<u32>) {
        out.clear();
        if self.entries.is_empty() {
            return;
        }
        let r = bounds_arr(rect);
        let b0 = self.band_index(r[1]);
        let b1 = self.band_index(r[3]);
        if b0 == b1 {
            let band = &self.bands[b0];
            let limit = band.partition_point(|&e| self.entry(e).leaf_idx < before_leaf);
            self.work.add(limit);
            for &entry_idx in &band[..limit] {
                if rects_overlap(self.entry(entry_idx).bounds, r) {
                    out.push(entry_idx);
                }
            }
            return;
        }
        for band in &self.bands[b0..=b1] {
            let limit = band.partition_point(|&e| self.entry(e).leaf_idx < before_leaf);
            self.work.add(limit);
            for &entry_idx in &band[..limit] {
                if rects_overlap(self.entry(entry_idx).bounds, r) {
                    out.push(entry_idx);
                }
            }
        }
        out.sort_unstable();
        out.dedup();
    }

    fn uniform_backdrop_in_entries(
        &self,
        page: &PageContent,
        entries: &[u32],
        rect: Bounds,
    ) -> Option<[f64; 3]> {
        if entries.is_empty() {
            return Some([1.0, 1.0, 1.0]);
        }
        let r = bounds_arr(rect);
        let mut topmost: Option<u32> = None;
        for &entry_idx in entries.iter().rev() {
            self.work.add(1);
            if rects_overlap(self.entry(entry_idx).bounds, r) {
                topmost = Some(entry_idx);
                break;
            }
        }
        let Some(top_idx) = topmost else {
            return Some([1.0, 1.0, 1.0]);
        };
        let entry = self.entry(top_idx);
        if entry.has_groups {
            return None;
        }
        let parsed = self.parsed_entry(page, top_idx);
        if let LeafPayload::Path(p) = &parsed.payload {
            if let Some((rect_bounds, rgb)) = p.solid_axis_rect {
                if rect_bounds[0] <= r[0]
                    && rect_bounds[1] <= r[1]
                    && rect_bounds[2] >= r[2]
                    && rect_bounds[3] >= r[3]
                {
                    return Some(rgb);
                }
            }
        }
        None
    }

    /// Scans backwards through `slice[..upto]` for the highest root-level (`!entry.has_groups`)
    /// opaque normal-blend fill covering `(x, y)`. Anything below that entry is completely
    /// occluded once all preceding groups close back to root, so forward compositing can start
    /// at `(pos + 1, rgb)` without touching or decoding occluded images underneath.
    fn find_opaque_root_cutoff(
        &self,
        doc: &Document,
        page: &PageContent,
        slice: &[u32],
        upto: usize,
        x: f64,
        y: f64,
    ) -> (usize, [f64; 3]) {
        for pos in (0..upto).rev() {
            if !self.work.add(1) {
                break;
            }
            let entry_idx = slice[pos];
            let entry = self.entry(entry_idx);
            if entry.has_groups || !point_in_rect(entry.bounds, x, y) {
                continue;
            }
            if let PlainEval::Painted(rgb, a, mode) =
                self.eval_plain_entry(doc, page, entry_idx, x, y, None)
            {
                if a >= 1.0 - 1e-6 && mode.is_normal() {
                    return (pos + 1, rgb);
                }
            }
        }
        (0, [1.0, 1.0, 1.0])
    }

    #[allow(clippy::too_many_arguments)]
    fn sample_backdrop_and_text_from_slice(
        &self,
        doc: &Document,
        page: &PageContent,
        slice: &[u32],
        style: &TextPaintStyle,
        fg_rgb: [f64; 3],
        fg_alpha: f64,
        x: f64,
        y: f64,
    ) -> ([f64; 3], [f64; 3]) {
        let text_mask_alpha = match &style.own_soft_mask {
            Some(spec) => self.eval_soft_mask(doc, spec, x, y),
            None => 1.0,
        };
        let eff_fg_alpha = (fg_alpha * text_mask_alpha).clamp(0.0, 1.0);
        let limit = slice.len();

        // Fast path: no enclosing transparency groups on the text leaf.
        if style.groups.is_empty() {
            if limit == 0 {
                let bg = [1.0, 1.0, 1.0];
                let rendered_fg = composite_over_opaque(bg, fg_rgb, eff_fg_alpha, style.blend);
                return (bg, rendered_fg);
            }
            let mut base_rgb = [1.0, 1.0, 1.0];
            let mut group_pos: Option<usize> = None;
            // Record non-opaque plain layers and complex leaves encountered while walking
            // backwards to the first opaque layer so no entry is ever evaluated twice.
            enum AboveStep {
                Painted([f64; 3], f64, BlendMode),
                Complex(u32),
            }
            let mut above: Vec<AboveStep> = Vec::new();

            for pos in (0..limit).rev() {
                if !self.work.add(1) {
                    break;
                }
                let entry_idx = slice[pos];
                let entry = self.entry(entry_idx);
                if !point_in_rect(entry.bounds, x, y) {
                    continue;
                }
                if entry.has_groups {
                    group_pos = Some(pos);
                    break;
                }
                match self.eval_plain_entry(doc, page, entry_idx, x, y, None) {
                    PlainEval::Miss => {}
                    PlainEval::Painted(rgb, a, mode) => {
                        if a >= 1.0 - 1e-6 && mode.is_normal() {
                            base_rgb = rgb;
                            break;
                        }
                        above.push(AboveStep::Painted(rgb, a, mode));
                    }
                    PlainEval::Complex => {
                        above.push(AboveStep::Complex(entry_idx));
                    }
                }
            }

            let mut cur = if let Some(g_pos) = group_pos {
                let (start, init_rgb) = self.find_opaque_root_cutoff(doc, page, slice, g_pos, x, y);
                self.composite_backdrop(
                    doc,
                    page,
                    slice,
                    start..(g_pos + 1),
                    init_rgb,
                    1.0,
                    x,
                    y,
                    None,
                )
                .0
            } else {
                base_rgb
            };
            if !above.is_empty() {
                let mut dummy_stack = Vec::new();
                let mut dummy_alpha = 1.0;
                for step in above.into_iter().rev() {
                    match step {
                        AboveStep::Painted(rgb, a, mode) => {
                            apply_paint_step(
                                &mut dummy_stack,
                                &mut cur,
                                &mut dummy_alpha,
                                rgb,
                                a,
                                mode,
                            );
                        }
                        AboveStep::Complex(entry_idx) => {
                            let entry = self.entry(entry_idx);
                            let parsed = self.parsed_entry(page, entry_idx);
                            self.paint_leaf_into_frame(
                                doc,
                                page,
                                parsed,
                                entry.leaf_idx,
                                x,
                                y,
                                None,
                                &mut dummy_stack,
                                &mut cur,
                                &mut dummy_alpha,
                            );
                        }
                    }
                }
            }

            let rendered_fg = composite_over_opaque(cur, fg_rgb, eff_fg_alpha, style.blend);
            return (cur, rendered_fg);
        }

        // Single-pass compositing when text resides inside transparency groups:
        // skip occluded layers below the topmost root-level opaque fill, composite remaining
        // backdrop leaves up to `before_leaf` once, then fork the active group stack.
        let (start, mut cur_rgb) = self.find_opaque_root_cutoff(doc, page, slice, limit, x, y);
        let mut stack: Vec<GroupFrame<'_>> = Vec::new();
        let mut cur_alpha = 1.0;

        for &entry_idx in &slice[start..] {
            if !self.work.add(1) {
                break;
            }
            let entry = self.entry(entry_idx);
            if !point_in_rect(entry.bounds, x, y) {
                continue;
            }
            let parsed = self.parsed_entry(page, entry_idx);
            self.sync_groups(
                doc,
                &mut stack,
                &mut cur_rgb,
                &mut cur_alpha,
                &parsed.groups,
                x,
                y,
            );
            self.paint_leaf_into_frame(
                doc,
                page,
                parsed,
                entry.leaf_idx,
                x,
                y,
                None,
                &mut stack,
                &mut cur_rgb,
                &mut cur_alpha,
            );
        }

        // Close a snapshot without text to compute the surrounding backdrop.
        let mut bg_stack = stack.clone();
        let mut bg_rgb = cur_rgb;
        let mut bg_alpha = cur_alpha;
        self.sync_groups(doc, &mut bg_stack, &mut bg_rgb, &mut bg_alpha, &[], x, y);

        // Paint the text foreground into the live group stack and close all groups.
        self.sync_groups(
            doc,
            &mut stack,
            &mut cur_rgb,
            &mut cur_alpha,
            &style.groups,
            x,
            y,
        );
        apply_paint_step(
            &mut stack,
            &mut cur_rgb,
            &mut cur_alpha,
            fg_rgb,
            eff_fg_alpha,
            style.blend,
        );
        self.sync_groups(doc, &mut stack, &mut cur_rgb, &mut cur_alpha, &[], x, y);

        (bg_rgb, cur_rgb)
    }

    fn sample_whole(
        &self,
        doc: &Document,
        page: &PageContent,
        x: f64,
        y: f64,
        uncolored_rgb: Option<[f64; 3]>,
    ) -> ([f64; 3], f64) {
        if self.entries.is_empty() {
            return ([0.0; 3], 0.0);
        }
        let band = &self.bands[self.band_index(y)];
        self.composite_backdrop(
            doc,
            page,
            band,
            0..band.len(),
            [0.0; 3],
            0.0,
            x,
            y,
            uncolored_rgb,
        )
    }

    #[allow(clippy::too_many_arguments)]
    fn composite_backdrop(
        &self,
        doc: &Document,
        page: &PageContent,
        band: &[u32],
        range: std::ops::Range<usize>,
        init_rgb: [f64; 3],
        init_alpha: f64,
        x: f64,
        y: f64,
        uncolored_rgb: Option<[f64; 3]>,
    ) -> ([f64; 3], f64) {
        let mut stack: Vec<GroupFrame<'_>> = Vec::new();
        let mut cur_rgb = init_rgb;
        let mut cur_alpha = init_alpha;

        for &entry_idx in &band[range] {
            if !self.work.add(1) {
                break;
            }
            let entry = self.entry(entry_idx);
            if !point_in_rect(entry.bounds, x, y) {
                continue;
            }
            let parsed = self.parsed_entry(page, entry_idx);
            self.sync_groups(
                doc,
                &mut stack,
                &mut cur_rgb,
                &mut cur_alpha,
                &parsed.groups,
                x,
                y,
            );
            self.paint_leaf_into_frame(
                doc,
                page,
                parsed,
                entry.leaf_idx,
                x,
                y,
                uncolored_rgb,
                &mut stack,
                &mut cur_rgb,
                &mut cur_alpha,
            );
        }

        self.sync_groups(doc, &mut stack, &mut cur_rgb, &mut cur_alpha, &[], x, y);
        (cur_rgb, cur_alpha)
    }

    #[allow(clippy::too_many_arguments)]
    fn sync_groups<'s>(
        &self,
        doc: &Document,
        stack: &mut Vec<GroupFrame<'s>>,
        cur_rgb: &mut [f64; 3],
        cur_alpha: &mut f64,
        target: &'s [GroupSpec],
        x: f64,
        y: f64,
    ) {
        let common = stack
            .iter()
            .zip(target.iter())
            .take_while(|(frame, spec)| frame.spec.id == spec.id)
            .count();

        while stack.len() > common {
            let frame = stack.pop().unwrap();
            let group_alpha = frame.group_alpha;
            let (parent_rgb, parent_alpha) = (frame.parent_rgb, frame.parent_alpha);
            if group_alpha <= 1e-12 {
                *cur_rgb = parent_rgb;
                *cur_alpha = parent_alpha;
                continue;
            }
            let intrinsic_rgb = if frame.spec.isolated {
                *cur_rgb
            } else {
                remove_initial_backdrop(*cur_rgb, frame.initial_backdrop, group_alpha)
            };
            let mask_alpha = match &frame.spec.mask {
                Some(spec) => self.eval_soft_mask(doc, spec, x, y),
                None => 1.0,
            };
            let eff_alpha = (group_alpha * frame.spec.alpha * mask_alpha).clamp(0.0, 1.0);
            let (out_rgb, out_alpha) = composite(
                parent_rgb,
                parent_alpha,
                intrinsic_rgb,
                eff_alpha,
                frame.spec.blend,
            );
            *cur_rgb = out_rgb;
            *cur_alpha = out_alpha;
            if let Some(outer) = stack.last_mut() {
                outer.group_alpha = outer.group_alpha + eff_alpha - outer.group_alpha * eff_alpha;
            }
        }

        self.work.add(common + PAINT_WORK * (target.len() - common));
        for spec in &target[common..] {
            let parent_rgb = *cur_rgb;
            let parent_alpha = *cur_alpha;
            let initial_backdrop = if spec.isolated { [0.0; 3] } else { parent_rgb };
            if spec.isolated {
                *cur_rgb = [0.0; 3];
                *cur_alpha = 0.0;
            }
            stack.push(GroupFrame {
                spec,
                parent_rgb,
                parent_alpha,
                initial_backdrop,
                group_alpha: 0.0,
            });
        }
    }

    fn eval_plain_entry(
        &self,
        doc: &Document,
        page: &PageContent,
        entry_idx: u32,
        x: f64,
        y: f64,
        uncolored_rgb: Option<[f64; 3]>,
    ) -> PlainEval {
        self.work.add(PAINT_WORK);
        let leaf_idx = self.entry(entry_idx).leaf_idx;
        let parsed = self.parsed_entry(page, entry_idx);
        let leaf = page.painted_at(leaf_idx);
        if let Some(cb) = parsed.clip_bounds {
            if !point_in_rect(cb, x, y) {
                return PlainEval::Miss;
            }
        }
        if !self.inside_clip_shapes(leaf, x, y) {
            return PlainEval::Miss;
        }
        if parsed.own_soft_mask.is_some() {
            return PlainEval::Complex;
        }
        match &parsed.payload {
            LeafPayload::Path(p) => {
                if let Some((rect_bounds, rgb)) = p.solid_axis_rect {
                    if point_in_rect(rect_bounds, x, y) {
                        return PlainEval::Painted(uncolored_rgb.unwrap_or(rgb), 1.0, parsed.blend);
                    }
                    return PlainEval::Miss;
                }
                if p.fills && !p.strokes {
                    if p.fill_alpha <= 1e-6 {
                        return PlainEval::Miss;
                    }
                    let hit = p
                        .fill_index
                        .as_ref()
                        .is_some_and(|idx| self.inside(idx, x, y, p.even_odd));
                    if !hit {
                        return PlainEval::Miss;
                    }
                    let ink = self.ink_at(doc, uncolored_rgb, &p.fill, x, y);
                    let Some((rgb, pat_alpha)) = ink else {
                        return PlainEval::Miss;
                    };
                    let a = (p.fill_alpha * pat_alpha).clamp(0.0, 1.0);
                    return if a > 1e-12 {
                        PlainEval::Painted(rgb, a, parsed.blend)
                    } else {
                        PlainEval::Miss
                    };
                }
                if p.strokes {
                    return PlainEval::Complex;
                }
                PlainEval::Miss
            }
            LeafPayload::Image {
                key,
                inv_ctm,
                ink,
                alpha,
            } => {
                if *alpha <= 1e-6 {
                    return PlainEval::Miss;
                }
                let (u, v) = apply_mat(*inv_ctm, x, y);
                if !(0.0..=1.0).contains(&u) || !(0.0..=1.0).contains(&v) {
                    return PlainEval::Miss;
                }
                let sampled = self.sample_image(doc, key, leaf, u, v);
                let Some((rgb, img_a)) = sampled.and_then(|sampled| {
                    self.ink_stencil(doc, uncolored_rgb, ink.as_ref(), sampled, x, y)
                }) else {
                    return PlainEval::Miss;
                };
                let a = (img_a * *alpha).clamp(0.0, 1.0);
                if a > 1e-6 {
                    PlainEval::Painted(rgb, a, parsed.blend)
                } else {
                    PlainEval::Miss
                }
            }
            LeafPayload::Shading {
                source,
                inv_ctm,
                alpha,
            } => {
                if *alpha <= 1e-6 {
                    return PlainEval::Miss;
                }
                let (sx, sy) = apply_mat(*inv_ctm, x, y);
                let Some(rgb) = self.shade(doc, source, sx, sy) else {
                    return PlainEval::Miss;
                };
                PlainEval::Painted(rgb, *alpha, parsed.blend)
            }
            LeafPayload::Text { rects, ink, alpha } => {
                self.work.add(rects.len());
                if *alpha <= 1e-6 || !rects.iter().any(|&r| point_in_rect(r, x, y)) {
                    return PlainEval::Miss;
                }
                let ink = self.ink_at(doc, uncolored_rgb, ink, x, y);
                let Some((rgb, pat_alpha)) = ink else {
                    return PlainEval::Miss;
                };
                let a = (*alpha * pat_alpha).clamp(0.0, 1.0);
                if a > 1e-12 {
                    PlainEval::Painted(rgb, a, parsed.blend)
                } else {
                    PlainEval::Miss
                }
            }
            LeafPayload::Empty => PlainEval::Miss,
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn paint_leaf_into_frame(
        &self,
        doc: &Document,
        page: &PageContent,
        parsed: &ParsedLeaf,
        leaf_idx: usize,
        x: f64,
        y: f64,
        uncolored_rgb: Option<[f64; 3]>,
        stack: &mut [GroupFrame<'_>],
        cur_rgb: &mut [f64; 3],
        cur_alpha: &mut f64,
    ) {
        self.work.add(PAINT_WORK);
        if let Some(cb) = parsed.clip_bounds {
            if !point_in_rect(cb, x, y) {
                return;
            }
        }
        for g in &parsed.groups {
            if let Some(b) = g.bbox {
                if !point_in_rect(b, x, y) {
                    return;
                }
            }
        }
        let leaf = page.painted_at(leaf_idx);
        if !self.inside_clip_shapes(leaf, x, y) {
            return;
        }
        let mask_alpha = || match &parsed.own_soft_mask {
            Some(spec) => self.eval_soft_mask(doc, spec, x, y),
            None => 1.0,
        };

        match &parsed.payload {
            LeafPayload::Path(p) => {
                let mut cached_mask: Option<f64> = None;
                let mut get_mask = || *cached_mask.get_or_insert_with(mask_alpha);
                if p.fills && p.fill_alpha > 1e-6 {
                    let hit = if let Some((rect_bounds, _)) = p.solid_axis_rect {
                        point_in_rect(rect_bounds, x, y)
                    } else {
                        p.fill_index
                            .as_ref()
                            .is_some_and(|idx| self.inside(idx, x, y, p.even_odd))
                    };
                    if hit {
                        let ink = self.ink_at(doc, uncolored_rgb, &p.fill, x, y);
                        if let Some((rgb, pat_a)) = ink {
                            let a = (p.fill_alpha * pat_a * get_mask()).clamp(0.0, 1.0);
                            apply_paint_step(stack, cur_rgb, cur_alpha, rgb, a, parsed.blend);
                        }
                    }
                }
                if p.strokes && p.stroke_alpha > 1e-6 && !p.stroke_subpaths.is_empty() {
                    let hit = point_in_stroke(
                        &p.stroke_subpaths,
                        x,
                        y,
                        p.half_width,
                        p.line_cap,
                        p.dash.as_ref(),
                        &self.work,
                    );
                    if hit {
                        let ink = self.ink_at(doc, uncolored_rgb, &p.stroke, x, y);
                        if let Some((rgb, pat_a)) = ink {
                            let a = (p.stroke_alpha * pat_a * get_mask()).clamp(0.0, 1.0);
                            apply_paint_step(stack, cur_rgb, cur_alpha, rgb, a, parsed.blend);
                        }
                    }
                }
            }
            LeafPayload::Image {
                key,
                inv_ctm,
                ink,
                alpha,
            } => {
                if *alpha <= 1e-6 {
                    return;
                }
                let (u, v) = apply_mat(*inv_ctm, x, y);
                if !(0.0..=1.0).contains(&u) || !(0.0..=1.0).contains(&v) {
                    return;
                }
                let sampled = self.sample_image(doc, key, leaf, u, v);
                let Some((rgb, img_a)) = sampled.and_then(|sampled| {
                    self.ink_stencil(doc, uncolored_rgb, ink.as_ref(), sampled, x, y)
                }) else {
                    return;
                };
                let a = (img_a * *alpha * mask_alpha()).clamp(0.0, 1.0);
                apply_paint_step(stack, cur_rgb, cur_alpha, rgb, a, parsed.blend);
            }
            LeafPayload::Shading {
                source,
                inv_ctm,
                alpha,
            } => {
                if *alpha <= 1e-6 {
                    return;
                }
                let (sx, sy) = apply_mat(*inv_ctm, x, y);
                let Some(rgb) = self.shade(doc, source, sx, sy) else {
                    return;
                };
                let a = (*alpha * mask_alpha()).clamp(0.0, 1.0);
                apply_paint_step(stack, cur_rgb, cur_alpha, rgb, a, parsed.blend);
            }
            LeafPayload::Text { rects, ink, alpha } => {
                self.work.add(rects.len());
                if *alpha <= 1e-6 || !rects.iter().any(|&r| point_in_rect(r, x, y)) {
                    return;
                }
                let ink = self.ink_at(doc, uncolored_rgb, ink, x, y);
                if let Some((rgb, pat_a)) = ink {
                    let a = (*alpha * pat_a * mask_alpha()).clamp(0.0, 1.0);
                    apply_paint_step(stack, cur_rgb, cur_alpha, rgb, a, parsed.blend);
                }
            }
            LeafPayload::Empty => {}
        }
    }

    #[inline]
    fn parsed_entry(&self, page: &PageContent, entry_idx: u32) -> &ParsedLeaf {
        self.parsed_entries[entry_idx as usize].get_or_init(|| {
            let leaf_idx = self.entry(entry_idx).leaf_idx;
            let parsed = parse_leaf(page.painted_at(leaf_idx), leaf_idx);
            self.work.add(parsed.payload.size());
            parsed
        })
    }

    /// Whether a point is inside a filled path.
    fn inside(&self, index: &FillIndex, x: f64, y: f64, even_odd: bool) -> bool {
        self.work.add(index.row(y).len());
        point_in_fill_index(index, x, y, even_odd)
    }

    fn inside_clip_shapes(&self, leaf: &Leaf, x: f64, y: f64) -> bool {
        if leaf.clip_shapes().is_empty() {
            return true;
        }
        for shape in leaf.clip_shapes() {
            self.work.add(1);
            let ptr = Arc::as_ptr(shape) as usize;
            let clip = {
                let existing = self.cache.borrow().clips.get(&ptr).cloned();
                match existing {
                    Some(c) => c,
                    None => {
                        let parsed = Arc::new(parse_clip_shape(shape));
                        self.work.add(parsed.fill_index.edges.len());
                        self.cache.borrow_mut().clips.insert(ptr, parsed.clone());
                        parsed
                    }
                }
            };
            if !point_in_rect(clip.bounds, x, y)
                || !self.inside(&clip.fill_index, x, y, clip.even_odd)
            {
                return false;
            }
        }
        true
    }

    #[inline]
    fn sample_image(
        &self,
        doc: &Document,
        key: &ImageKey,
        leaf: &Leaf,
        u: f64,
        v: f64,
    ) -> Option<([f64; 3], f64)> {
        let sample = |image: &Option<Arc<DecodedImage>>| {
            let Some(image) = image else {
                return self.work.lose();
            };
            self.work.add(image.sample_cost());
            Some(image.sample(doc, u, v, [0.0; 3]))
        };
        {
            let cache = self.cache.borrow();
            if let Some((last_key, last_val)) = &cache.last_image {
                if last_key == key {
                    return sample(last_val);
                }
            }
            if let Some(cached) = cache.images.get(key) {
                return sample(cached);
            }
        }
        // Room to decode the image. No page may wait for that while others wait for an image that it
        // decodes.
        let held = self.work.images_at(self.depth);
        let expected = match key {
            ImageKey::XObject(id) if self.shared.has(*id) => 0,
            ImageKey::XObject(id) => image::xobject_bytes(doc, *id),
            ImageKey::Inline(_) => {
                let view = leaf.raw.view("inlineImage");
                view.map_or(0, |view| image::inline_bytes(doc, view))
            }
        };
        self.work.resize(held, 0, expected);
        let entry = match key {
            ImageKey::XObject(id) => self.shared.get_or_decode(doc, *id),
            ImageKey::Inline(_) => {
                if let Some(view) = leaf.raw.view("inlineImage") {
                    image::decode_inline_view(doc, view, &self.shared.reading).map(Arc::new)
                } else {
                    leaf.raw
                        .decode_transient("inlineImage")
                        .and_then(|v| image::decode_inline(doc, &v, &self.shared.reading))
                        .map(Arc::new)
                }
            }
        };
        // Another page may have decoded the image. It counts all the same, so that the result does
        // not depend on the order of the pages.
        self.work.add(match &entry {
            Some(image) => image.byte_size() / BYTES_PER_STEP,
            None => MAX_IMAGE_WORK,
        });
        let sampled = sample(&entry);
        let mut cache = self.cache.borrow_mut();
        let before = cache.image_bytes + expected;
        if let Some(ref img) = entry {
            let need = img.byte_size();
            while cache.image_bytes + need > MAX_SCENE_IMAGE_BYTES {
                let Some(old_key) = cache.image_order.pop_front() else {
                    break;
                };
                if let Some(Some(old_img)) = cache.images.remove(&old_key) {
                    cache.image_bytes = cache.image_bytes.saturating_sub(old_img.byte_size());
                }
                if cache
                    .last_image
                    .as_ref()
                    .is_some_and(|(lk, _)| *lk == old_key)
                {
                    cache.last_image = None;
                }
            }
            cache.image_bytes += need;
            cache.image_order.push_back(key.clone());
        }
        self.work.resize(held, before, cache.image_bytes);
        cache.images.insert(key.clone(), entry.clone());
        cache.last_image = Some((key.clone(), entry));
        sampled
    }

    /// The colour of a shading at a point in its space, if it paints there.
    fn shade(&self, doc: &Document, source: &ResourceSource, x: f64, y: f64) -> Option<[f64; 3]> {
        let Some(shading) = self.get_shading(doc, source) else {
            return self.work.lose();
        };
        let spend = |steps| self.work.add(steps);
        let color = shading.shading.sample(x, y, &spend);
        color.unwrap_or_else(|_| self.work.lose())
    }

    /// The colour and the opacity of a fill or a stroke at a point, if it paints there. The cell of
    /// an uncoloured pattern has the colour `uncolored`.
    fn ink_at(
        &self,
        doc: &Document,
        uncolored: Option<[f64; 3]>,
        ink: &Ink,
        x: f64,
        y: f64,
    ) -> Option<([f64; 3], f64)> {
        if let Some(rgb) = uncolored {
            return Some((rgb, 1.0));
        }
        if ink.is_lost {
            return self.work.lose();
        }
        match &ink.pattern {
            Some(pattern) => self.eval_pattern(doc, pattern, x, y),
            None => ink.color.map(|rgb| (rgb, 1.0)),
        }
    }

    /// The colour and the opacity of an image at a point where it has the value `sampled`. The ink
    /// of a stencil gives the colour.
    fn ink_stencil(
        &self,
        doc: &Document,
        uncolored: Option<[f64; 3]>,
        ink: Option<&Ink>,
        sampled: ([f64; 3], f64),
        x: f64,
        y: f64,
    ) -> Option<([f64; 3], f64)> {
        if sampled.1 <= 1e-6 {
            return None;
        }
        let Some(ink) = ink else {
            return Some(sampled);
        };
        let (rgb, alpha) = self.ink_at(doc, uncolored, ink, x, y)?;
        Some((rgb, alpha * sampled.1))
    }

    fn get_shading(&self, doc: &Document, source: &ResourceSource) -> Option<Arc<CountedShading>> {
        if let Some(cached) = self.cache.borrow().shadings.get(source) {
            return cached.clone();
        }
        let shading = resolve_resource_object(doc, source, b"Shading");
        let parsed = shading
            .and_then(|shading| CountedShading::read(doc, shading, &self.shared, &self.work))
            .map(Arc::new);
        self.make_room();
        self.cache
            .borrow_mut()
            .shadings
            .insert(source.clone(), parsed.clone());
        parsed
    }

    fn eval_pattern(
        &self,
        doc: &Document,
        spec: &PatternSpec,
        x: f64,
        y: f64,
    ) -> Option<([f64; 3], f64)> {
        self.work.add(PAINT_WORK);
        let key = PatternKey {
            source: spec.source.clone(),
            matrix: spec.matrix_bits,
            uncolored: spec
                .uncolored
                .map(|c| [c[0].to_bits(), c[1].to_bits(), c[2].to_bits()]),
        };
        let pat = {
            let existing = self.cache.borrow().patterns.get(&key).cloned();
            let pattern = match existing {
                Some(p) => p,
                None => {
                    let parsed = build_pattern(doc, spec, self.depth + 1, &self.shared, &self.work)
                        .map(Arc::new);
                    self.make_room();
                    self.cache.borrow_mut().patterns.insert(key, parsed.clone());
                    parsed
                }
            };
            match pattern {
                Some(pattern) => pattern,
                None => return self.work.lose(),
            }
        };
        let (px, py) = apply_mat(spec.inv_matrix, x, y);
        match pat.as_ref() {
            ParsedPattern::Shading(sh) => {
                let spend = |steps| self.work.add(steps);
                let color = sh.shading.sample_pattern(px, py, &spend);
                let rgb = color.unwrap_or_else(|_| self.work.lose())?;
                Some((rgb, 1.0))
            }
            ParsedPattern::Tiling {
                x_step,
                y_step,
                bbox,
                uncolored_rgb,
                scene,
            } => {
                let sx = x_step.abs();
                let sy = y_step.abs();
                if sx <= 1e-9 || sy <= 1e-9 {
                    return None;
                }
                let tx = bbox[0] + (px - bbox[0]).rem_euclid(sx);
                let ty = bbox[1] + (py - bbox[1]).rem_euclid(sy);
                if tx < bbox[0] || tx > bbox[2] || ty < bbox[1] || ty > bbox[3] {
                    return None;
                }
                let (rgb, a) = scene
                    .index
                    .sample_whole(doc, &scene.page, tx, ty, *uncolored_rgb);
                (a > 1e-6).then_some((rgb, a))
            }
        }
    }

    /// Gives back what it took to read something. Forgets the shadings, patterns and masks if the
    /// page has too much memory for them.
    fn make_room(&self) {
        self.work.share.shrink(self.work.bytes());
        if self.work.sub_scene_bytes.get() > MAX_SUB_SCENE_BYTES {
            let mut cache = self.cache.borrow_mut();
            cache.shadings.clear();
            cache.patterns.clear();
            cache.soft_masks.clear();
        }
    }

    fn eval_soft_mask(&self, doc: &Document, spec: &SoftMaskSpec, x: f64, y: f64) -> f64 {
        if self.depth >= MAX_SUBSCENE_DEPTH || !self.work.add(PAINT_WORK) {
            return 1.0;
        }
        let key = SoftMaskKey {
            group_id: spec.group_id,
            matrix: spec.matrix.map(f64::to_bits),
            is_luminosity: spec.is_luminosity,
            backdrop: spec
                .backdrop
                .as_ref()
                .map(|c| c.iter().map(|v| v.to_bits()).collect()),
            transfer: spec.transfer,
        };
        let mask = {
            let existing = self.cache.borrow().soft_masks.get(&key).cloned();
            match existing {
                Some(m) => m,
                None => {
                    let parsed =
                        build_soft_mask(doc, spec, self.depth + 1, &self.shared, &self.work)
                            .map(Arc::new);
                    self.make_room();
                    self.cache
                        .borrow_mut()
                        .soft_masks
                        .insert(key, parsed.clone());
                    parsed
                }
            }
        };
        let Some(mask) = mask else {
            return self.work.lose().unwrap_or(1.0);
        };

        let mut value = if mask.bbox.is_some_and(|b| !point_in_rect(b, x, y)) {
            if mask.is_luminosity {
                lum(mask.backdrop)
            } else {
                0.0
            }
        } else {
            let (rgb, alpha) = mask
                .scene
                .index
                .sample_whole(doc, &mask.scene.page, x, y, None);
            if mask.is_luminosity {
                let over_bc = composite_over_opaque(mask.backdrop, rgb, alpha, BlendMode::Normal);
                lum(over_bc)
            } else {
                alpha
            }
        };

        let transferred = mask.transfer.as_ref().and_then(|t| {
            self.work.add(t.cost() as usize);
            t.evaluate(&[value])
        });
        if let Some(&v) = transferred.iter().flatten().next() {
            value = v;
        }
        value.clamp(0.0, 1.0)
    }
}

enum PlainEval {
    Miss,
    Painted([f64; 3], f64, BlendMode),
    Complex,
}

#[derive(Clone)]
struct GroupFrame<'a> {
    spec: &'a GroupSpec,
    parent_rgb: [f64; 3],
    parent_alpha: f64,
    initial_backdrop: [f64; 3],
    group_alpha: f64,
}

#[inline]
fn apply_paint_step(
    stack: &mut [GroupFrame<'_>],
    cur_rgb: &mut [f64; 3],
    cur_alpha: &mut f64,
    src_rgb: [f64; 3],
    src_alpha: f64,
    mode: BlendMode,
) {
    let a = src_alpha.clamp(0.0, 1.0);
    if a <= 1e-12 {
        return;
    }
    let (next_rgb, next_alpha) = composite(*cur_rgb, *cur_alpha, src_rgb, a, mode);
    *cur_rgb = next_rgb;
    *cur_alpha = next_alpha;
    if let Some(top) = stack.last_mut() {
        top.group_alpha = top.group_alpha + a - top.group_alpha * a;
    }
}

fn resolve_resource_object<'a>(
    doc: &'a Document,
    source: &ResourceSource,
    category: &[u8],
) -> Option<&'a lopdf::Object> {
    match source {
        ResourceSource::Object(id) => doc.get_object(*id).ok(),
        ResourceSource::Direct { owner, kind, name } => {
            let owner_obj = doc.get_object(*owner).ok()?;
            let owner_dict = get_dict(doc, owner_obj)?;
            let cat_dict = match kind {
                ResourceLookupKind::SubDict => owner_dict,
                ResourceLookupKind::Resources => {
                    let cat_obj = get_dict_entry(doc, owner_dict, category)?;
                    get_dict(doc, cat_obj)?
                }
                ResourceLookupKind::Object => {
                    let res_obj = get_dict_entry(doc, owner_dict, b"Resources")?;
                    let res_dict = get_dict(doc, res_obj)?;
                    let cat_obj = get_dict_entry(doc, res_dict, category)?;
                    get_dict(doc, cat_obj)?
                }
            };
            cat_dict.get(name).ok().and_then(|o| resolve(doc, o))
        }
    }
}

fn build_pattern(
    doc: &Document,
    spec: &PatternSpec,
    depth: usize,
    shared: &Arc<SharedImageCache>,
    work: &Rc<Work>,
) -> Option<ParsedPattern> {
    let obj = resolve_resource_object(doc, &spec.source, b"Pattern")?;
    let dict = get_dict(doc, obj)?;
    let pattern_type = get_dict_entry(doc, dict, b"PatternType")?.as_i64().ok()?;
    if pattern_type == 2 {
        let sh_obj = get_dict_entry(doc, dict, b"Shading")?;
        return CountedShading::read(doc, sh_obj, shared, work).map(ParsedPattern::Shading);
    }
    if pattern_type != 1 || depth > MAX_SUBSCENE_DEPTH {
        return None;
    }
    let ResourceSource::Object(pattern_id) = spec.source else {
        return None;
    };
    let x_step = get_dict_entry(doc, dict, b"XStep").and_then(get_number)?;
    let y_step = get_dict_entry(doc, dict, b"YStep").and_then(get_number)?;
    let bbox_arr = get_dict_entry(doc, dict, b"BBox")
        .and_then(|o| get_array(doc, o))
        .and_then(|a| {
            let v: Option<Vec<f64>> = a
                .iter()
                .map(|o| resolve(doc, o).and_then(get_number))
                .collect();
            let v = v?;
            (v.len() >= 4).then(|| {
                [
                    v[0].min(v[2]),
                    v[1].min(v[3]),
                    v[0].max(v[2]),
                    v[1].max(v[3]),
                ]
            })
        })?;
    let paint_type = get_dict_entry(doc, dict, b"PaintType")
        .and_then(|o| o.as_i64().ok())
        .unwrap_or(1);
    let uncolored_rgb = match paint_type {
        2 => Some(spec.uncolored?),
        _ => None,
    };
    let reading = &shared.reading;
    let painted = work.read(|share, cost| {
        crate::walker::pattern_painted(doc, pattern_id, IDENTITY, reading, share, cost)
    })?;
    Some(ParsedPattern::Tiling {
        x_step,
        y_step,
        bbox: bbox_arr,
        uncolored_rgb,
        scene: Box::new(SubScene::new(painted, Some(bbox_arr), depth, shared, work)),
    })
}

fn build_soft_mask(
    doc: &Document,
    spec: &SoftMaskSpec,
    depth: usize,
    shared: &Arc<SharedImageCache>,
    work: &Rc<Work>,
) -> Option<ParsedSoftMask> {
    let stream = doc.get_object(spec.group_id).ok()?.as_stream().ok()?;
    let mut ctm = spec.matrix;
    if let Some(mat_arr) = get_dict_entry(doc, &stream.dict, b"Matrix")
        .and_then(|o| get_array(doc, o))
        .and_then(|a| {
            let v: Option<Vec<f64>> = a
                .iter()
                .map(|o| resolve(doc, o).and_then(get_number))
                .collect();
            let v = v?;
            (v.len() >= 6).then(|| [v[0], v[1], v[2], v[3], v[4], v[5]])
        })
    {
        ctm = multiply_mat(ctm, mat_arr);
    }
    let bbox = get_dict_entry(doc, &stream.dict, b"BBox")
        .and_then(|o| get_array(doc, o))
        .and_then(|a| {
            let v: Option<Vec<f64>> = a
                .iter()
                .map(|o| resolve(doc, o).and_then(get_number))
                .collect();
            let v = v?;
            (v.len() >= 4).then(|| transform_rect(ctm, [v[0], v[1], v[2], v[3]]))
        });

    let backdrop = spec.backdrop.as_ref().and_then(|color| {
        let group = get_dict_entry(doc, &stream.dict, b"Group").and_then(|o| get_dict(doc, o));
        let space = match (group.and_then(|g| g.get(b"CS").ok()), color.len()) {
            (Some(space), _) => parse_space(doc, space, &shared.reading.colors),
            (None, 1) => Space::Gray,
            (None, 3) => Space::Rgb,
            (None, 4) => shared.reading.colors.cmyk(),
            _ => return None,
        };
        (color.len() == space.components()).then(|| to_rgb(&space, color))?
    });

    let reading = &shared.reading;
    let painted = work.read(|share, cost| {
        crate::walker::form_painted(doc, spec.group_id, spec.matrix, reading, share, cost)
    })?;
    let transfer = spec.transfer.map(lopdf::Object::Reference);
    Some(ParsedSoftMask {
        is_luminosity: spec.is_luminosity,
        backdrop: backdrop.unwrap_or_default(),
        transfer: transfer.and_then(|t| shared.reading.colors.functions.read(doc, &t)),
        bbox,
        scene: SubScene::new(painted, bbox, depth, shared, work),
    })
}

/// The page that a pattern or a mask is, clipped to `bbox`.
fn page_content(painted: Painted, bbox: Option<[f64; 4]>) -> PageContent {
    let mut raws: Vec<Raw> = Vec::new();
    raws.resize_with(painted.leaves.len(), Raw::default);
    match crate::packed::encode_batch(&painted.leaves) {
        Some(packing) => crate::packed::attach(packing, raws.iter_mut()),
        None => crate::packed::restore(painted.leaves.into_records(), raws.iter_mut()),
    }
    let bounds = |b: [f64; 4]| Bounds::new(b[0], b[1], b[2], b[3]);
    let mut geom_cursor = 0usize;
    let typed_leaves: Vec<Leaf> = raws
        .into_iter()
        .enumerate()
        .map(|(leaf_idx, raw)| {
            let kind = match raw.get_str("kind") {
                Some("text") => LeafKind::Text,
                Some("path") => LeafKind::Path,
                Some("image") => LeafKind::Image,
                Some("shading") => LeafKind::Shading,
                _ => LeafKind::Form,
            };
            let rects = if kind == LeafKind::Text {
                painted
                    .text_geometry
                    .next_for_leaf(leaf_idx, &mut geom_cursor)
                    .map(|entry| painted.text_geometry.rects_of(entry))
                    .unwrap_or(crate::content_model::Rects::Empty)
            } else {
                crate::content_model::Rects::one(raw.get_rect("bounds").map(bounds))
            };
            let clips = raw.get_i64("clipList");
            let clips = clips.and_then(|list| painted.clips.get(list as usize).cloned());
            let operator = raw.get_str("operator").map(lopdf::content::operator_name);
            let text_clip = raw.get_i64("textClip").unwrap_or(0) as u32;
            let shown = !raw.is_true("ocHidden")
                && !raw.is_true("streamUnpainted")
                && !raw.is_true("clipNull");
            let invisible = kind == LeafKind::Text && raw.get_i64("renderMode") == Some(3);
            Leaf {
                kind,
                rects,
                marks: Arc::from([]),
                artifact: false,
                in_form: false,
                operator,
                font_object: None,
                font: Arc::new(Value::Null),
                text_transform: None,
                raw,
                clips,
                strings: Default::default(),
                glyph_rects: Default::default(),
                to_unicode: false,
                shown,
                invisible,
                points: 0,
                text_clip,
            }
        })
        .collect();
    let media_box = bbox.map(|b| Bounds::new(b[0], b[1], b[2], b[3]));
    PageContent {
        marks: Vec::new(),
        page_number: 0,
        leaves: typed_leaves,
        appearances: Vec::new(),
        other_texts: Vec::new(),
        lacks_appearances: false,
        fields: Vec::new(),
        lacks_fields: false,
        media_box,
        crop_box: media_box,
        rotation: 0,
        unread: Vec::new(),
        unread_all: false,
        unread_sequences: Default::default(),
        invalid_colours: Vec::new(),
        content_defects: Vec::new(),
        sequences: Default::default(),
        marked: Vec::new(),
        sequence_texts: Default::default(),
    }
}

/// The visible box of a single, opaque, unstroked rectangle, using the same
/// geometry, paint and clipping checks as the contrast renderer.
pub(crate) fn solid_rectangle(leaf: &Leaf) -> Option<(Bounds, [f64; 3])> {
    let LeafPayload::Path(path) = parse_leaf(leaf, 0).payload else {
        return None;
    };
    let ([left, bottom, right, top], rgb) = path.solid_axis_rect?;
    Some((Bounds::new(left, bottom, right, top), rgb))
}

fn parse_leaf(leaf: &Leaf, leaf_idx: usize) -> ParsedLeaf {
    let clip_bounds = leaf.raw.get_rect("clipBounds");
    let blend = BlendMode::from_name(leaf.raw.get_str("blendModeName"));
    let groups = if leaf.raw.has_nonempty_array("groups") {
        leaf.raw
            .decode_transient("groups")
            .map(|v| parse_groups(&v))
            .unwrap_or_default()
    } else {
        Vec::new()
    };
    let own_soft_mask = parse_soft_mask(leaf);

    let payload = match leaf.kind {
        LeafKind::Path => {
            let op = leaf
                .raw
                .get_str("rasterOperator")
                .or(leaf.operator.as_deref())
                .unwrap_or("");
            let fills = matches!(op, "f" | "F" | "f*" | "B" | "B*" | "b" | "b*");
            let strokes = matches!(op, "S" | "s" | "B" | "B*" | "b" | "b*");
            let even_odd = matches!(op, "f*" | "B*" | "b*");
            let fill = Ink::of(leaf, Ink::FILL);
            let fill_alpha = leaf
                .raw
                .get_f64("ownFillAlpha")
                .unwrap_or(1.0)
                .clamp(0.0, 1.0);
            let stroke = Ink::of(leaf, Ink::STROKE);
            let stroke_alpha = leaf
                .raw
                .get_f64("ownStrokeAlpha")
                .unwrap_or(1.0)
                .clamp(0.0, 1.0);

            let subpaths_view = leaf.raw.view("subpaths");
            let solid_axis_rect = if fills
                && !strokes
                && groups.is_empty()
                && own_soft_mask.is_none()
                && blend.is_normal()
                && fill.pattern.is_none()
                && fill_alpha >= 1.0 - 1e-6
                && leaf.clip_shapes().is_empty()
            {
                fill.color.and_then(|rgb| {
                    let r = if let Some(v) = subpaths_view {
                        single_axis_rect_from_view(v)?
                    } else {
                        single_axis_rect(leaf.raw["subpaths"].as_array()?)?
                    };
                    let clipped = match clip_bounds {
                        Some(cb) => intersect_rects(r, cb)?,
                        None => r,
                    };
                    Some((clipped, rgb))
                })
            } else {
                None
            };

            let fill_index = if fills && solid_axis_rect.is_none() {
                if let Some(v) = subpaths_view {
                    (!v.is_null()).then(|| FillIndex::from_view(v))
                } else {
                    leaf.raw["subpaths"]
                        .as_array()
                        .map(|subs| FillIndex::new(subs))
                }
            } else {
                None
            };

            let line_width = leaf.raw.get_f64("lineWidth").unwrap_or(1.0).abs();
            let half_width = (line_width * 0.5).max(0.25);
            let line_cap = leaf.raw.get_i64("lineCap").unwrap_or(0);

            let dash = if strokes && leaf.raw.is_true("rasterDash") {
                let ctm = leaf.raw.get_mat("ctm").unwrap_or(IDENTITY);
                let scale = (ctm[0] * ctm[3] - ctm[1] * ctm[2]).abs().sqrt().max(1e-6);
                let pattern: Option<Vec<f64>> = if let Some(v) = leaf.raw.view("rasterDashArray") {
                    v.items().map(|it| {
                        it.filter_map(|x| x.as_f64().map(|n| (n * scale).max(0.0)))
                            .collect()
                    })
                } else {
                    leaf.raw["rasterDashArray"].as_array().map(|arr| {
                        arr.iter()
                            .filter_map(|v| v.as_f64().map(|n| (n * scale).max(0.0)))
                            .collect()
                    })
                };
                pattern.and_then(|pattern| {
                    let sum: f64 = pattern.iter().sum();
                    if pattern.is_empty() || sum <= 1e-6 {
                        None
                    } else {
                        let phase = leaf.raw.get_f64("rasterDashPhase").unwrap_or(0.0) * scale;
                        Some((pattern, phase))
                    }
                })
            } else {
                None
            };

            let stroke_subpaths: Vec<(Vec<[f64; 2]>, bool)> = if strokes {
                if let Some(subs_view) = leaf.raw.view("strokeSubpaths") {
                    let closed_flags: Vec<bool> = leaf
                        .raw
                        .view("strokeClosed")
                        .and_then(|v| v.items())
                        .into_iter()
                        .flatten()
                        .map(|v| v.as_bool().unwrap_or(false))
                        .collect();
                    if let Some(packed_subs) = subs_view.packed_subpaths() {
                        packed_subs
                            .enumerate()
                            .filter_map(|(i, pts_iter)| {
                                let pts: Vec<[f64; 2]> = pts_iter.collect();
                                (!pts.is_empty())
                                    .then(|| (pts, closed_flags.get(i).copied().unwrap_or(false)))
                            })
                            .collect()
                    } else {
                        subs_view
                            .items()
                            .into_iter()
                            .flatten()
                            .enumerate()
                            .filter_map(|(i, sub)| {
                                let pts: Vec<[f64; 2]> = sub
                                    .items()?
                                    .filter_map(|p| {
                                        let mut it = p.items()?;
                                        Some([it.next()?.as_f64()?, it.next()?.as_f64()?])
                                    })
                                    .collect();
                                (!pts.is_empty())
                                    .then(|| (pts, closed_flags.get(i).copied().unwrap_or(false)))
                            })
                            .collect()
                    }
                } else {
                    let closed_flags: Vec<bool> = leaf.raw["strokeClosed"]
                        .as_array()
                        .into_iter()
                        .flatten()
                        .map(|v| v.as_bool().unwrap_or(false))
                        .collect();
                    leaf.raw["strokeSubpaths"]
                        .as_array()
                        .into_iter()
                        .flatten()
                        .enumerate()
                        .filter_map(|(i, sub)| {
                            let pts: Vec<[f64; 2]> = sub
                                .as_array()?
                                .iter()
                                .filter_map(|p| Some([p[0].as_f64()?, p[1].as_f64()?]))
                                .collect();
                            (!pts.is_empty())
                                .then(|| (pts, closed_flags.get(i).copied().unwrap_or(false)))
                        })
                        .collect()
                }
            } else {
                Vec::new()
            };

            LeafPayload::Path(Box::new(PathPayload {
                fills,
                even_odd,
                fill,
                fill_alpha,
                solid_axis_rect,
                fill_index,
                strokes,
                stroke,
                stroke_alpha,
                half_width,
                line_cap,
                dash,
                stroke_subpaths: stroke_subpaths
                    .into_iter()
                    .map(StrokedSubpath::new)
                    .collect(),
            }))
        }
        LeafKind::Image => {
            let inv_ctm = leaf.raw.get_mat("ctm").and_then(invert);
            let key = if let Some(id) = leaf.raw.get_str("objectId").and_then(parse_object_id) {
                Some(ImageKey::XObject(id))
            } else if leaf.raw.is_true("inline") && !leaf.raw.is_null("inlineImage") {
                Some(ImageKey::Inline(leaf_idx))
            } else {
                None
            };
            match (key, inv_ctm) {
                (Some(key), Some(inv_ctm)) => LeafPayload::Image {
                    key,
                    inv_ctm,
                    ink: (leaf.raw.is_true("stencil")).then(|| Ink::of(leaf, Ink::FILL)),
                    alpha: leaf
                        .raw
                        .get_f64("ownFillAlpha")
                        .unwrap_or(1.0)
                        .clamp(0.0, 1.0),
                },
                _ => LeafPayload::Empty,
            }
        }
        LeafKind::Shading => {
            let source = leaf
                .raw
                .get_str("shadingId")
                .and_then(parse_object_id)
                .map(ResourceSource::Object)
                .or_else(|| {
                    leaf.raw
                        .decode_transient("shadingResource")
                        .and_then(|v| parse_direct_resource(&v))
                });
            let inv_ctm = leaf.raw.get_mat("ctm").and_then(invert);
            match (source, inv_ctm) {
                (Some(source), Some(inv_ctm)) => LeafPayload::Shading {
                    source,
                    inv_ctm,
                    alpha: leaf
                        .raw
                        .get_f64("ownFillAlpha")
                        .unwrap_or(1.0)
                        .clamp(0.0, 1.0),
                },
                _ => LeafPayload::Empty,
            }
        }
        LeafKind::Text => {
            let rm = leaf.raw.get_i64("renderMode").unwrap_or(0);
            if matches!(rm, 3 | 7) {
                LeafPayload::Empty
            } else {
                let rects: Vec<[f64; 4]> = leaf
                    .rects
                    .as_slice()
                    .iter()
                    .flatten()
                    .map(|&b| bounds_arr(b))
                    .collect();
                if rects.is_empty() {
                    LeafPayload::Empty
                } else {
                    let stroke_only = matches!(rm, 1 | 5);
                    let (ink, alpha_key) = if stroke_only {
                        (Ink::STROKE, "ownStrokeAlpha")
                    } else {
                        (Ink::FILL, "ownFillAlpha")
                    };
                    let alpha = leaf.raw.get_f64(alpha_key).unwrap_or(1.0).clamp(0.0, 1.0);
                    LeafPayload::Text {
                        rects,
                        ink: Ink::of(leaf, ink),
                        alpha,
                    }
                }
            }
        }
        _ => LeafPayload::Empty,
    };

    ParsedLeaf {
        clip_bounds,
        blend,
        groups,
        own_soft_mask,
        payload,
    }
}

fn parse_clip_shape(shape: &Value) -> ParsedClip {
    let even_odd = shape["evenOdd"].as_bool().unwrap_or(false);
    let empty_vec = Vec::new();
    let subs = shape["subpaths"].as_array().unwrap_or(&empty_vec);
    let fill_index = FillIndex::new(subs);
    let mut bounds = [
        f64::INFINITY,
        f64::INFINITY,
        f64::NEG_INFINITY,
        f64::NEG_INFINITY,
    ];
    for &(a, b) in &fill_index.edges {
        bounds[0] = bounds[0].min(a.0).min(b.0);
        bounds[1] = bounds[1].min(a.1).min(b.1);
        bounds[2] = bounds[2].max(a.0).max(b.0);
        bounds[3] = bounds[3].max(a.1).max(b.1);
    }
    if !bounds[0].is_finite() {
        bounds = [0.0; 4];
    }
    ParsedClip {
        even_odd,
        bounds,
        fill_index,
    }
}

fn parse_groups(val: &Value) -> Vec<GroupSpec> {
    val.as_array()
        .into_iter()
        .flatten()
        .filter_map(|g| {
            let id = g["id"].as_str()?.to_string();
            let blend = BlendMode::from_name(g["blend"].as_str());
            let alpha = g["alpha"].as_f64().unwrap_or(1.0).clamp(0.0, 1.0);
            let isolated = g["isolated"].as_bool().unwrap_or(false);
            let mask = parse_soft_mask_value(&g["mask"]);
            let bbox = rect_arr(&g["bbox"]);
            Some(GroupSpec {
                id,
                blend,
                alpha,
                isolated,
                mask,
                bbox,
            })
        })
        .collect()
}

fn parse_soft_mask(leaf: &Leaf) -> Option<SoftMaskSpec> {
    if !leaf.raw.is_true("ownSoftMask") {
        return None;
    }
    let val = leaf.raw.decode_transient("softMaskGroup")?;
    parse_soft_mask_value(&val)
}

fn parse_soft_mask_value(val: &Value) -> Option<SoftMaskSpec> {
    if val.is_null() {
        return None;
    }
    let group_id = val["group"].as_str().and_then(parse_object_id)?;
    let matrix = mat_arr(&val["matrix"]).unwrap_or(IDENTITY);
    let is_luminosity = val["subtype"].as_str() == Some("Luminosity");
    let backdrop = val["backdrop"].as_array().filter(|_| is_luminosity);
    let backdrop = backdrop.map(|a| a.iter().filter_map(|v| v.as_f64()).collect());
    let transfer = val["transferFunction"].as_str().and_then(parse_object_id);
    Some(SoftMaskSpec {
        group_id,
        matrix,
        is_luminosity,
        backdrop,
        transfer,
    })
}

fn decode_hex_name(hex: &str) -> Option<Vec<u8>> {
    let bytes = hex.as_bytes();
    if !bytes.len().is_multiple_of(2) {
        return None;
    }
    let nibble = |b: u8| match b {
        b'0'..=b'9' => Some(b - b'0'),
        b'a'..=b'f' => Some(b - b'a' + 10),
        b'A'..=b'F' => Some(b - b'A' + 10),
        _ => None,
    };
    let mut out = Vec::with_capacity(bytes.len() / 2);
    for &[hi, lo] in bytes.as_chunks::<2>().0 {
        out.push((nibble(hi)? << 4) | nibble(lo)?);
    }
    Some(out)
}

fn parse_direct_resource(val: &Value) -> Option<ResourceSource> {
    if val.is_null() {
        return None;
    }
    let owner = val["owner"].as_str().and_then(parse_object_id)?;
    let kind = match val["kind"].as_str()? {
        "subdict" => ResourceLookupKind::SubDict,
        "res" => ResourceLookupKind::Resources,
        "obj" => ResourceLookupKind::Object,
        _ => return None,
    };
    let name = val["nameHex"].as_str().and_then(decode_hex_name)?;
    Some(ResourceSource::Direct { owner, kind, name })
}

fn parse_pattern(val: &Value) -> Option<PatternSpec> {
    if val.is_null() {
        return None;
    }
    let source = val["objectId"]
        .as_str()
        .and_then(parse_object_id)
        .map(ResourceSource::Object)
        .or_else(|| parse_direct_resource(&val["resource"]))?;
    let matrix = mat_arr(&val["matrix"]).unwrap_or(IDENTITY);
    let inv_matrix = invert(matrix)?;
    let uncolored = rgb_arr(&val["color"]);
    Some(PatternSpec {
        source,
        inv_matrix,
        matrix_bits: matrix.map(f64::to_bits),
        uncolored,
    })
}

fn single_axis_rect_from_view(subpaths: crate::leafcode::View<'_>) -> Option<[f64; 4]> {
    let mut pts_arr = [[0.0f64; 2]; 5];
    let mut count = 0usize;
    if let Some(mut subs) = subpaths.packed_subpaths() {
        let first = subs.next()?;
        if subs.next().is_some() || first.len() > 5 {
            return None;
        }
        for p in first {
            pts_arr[count] = p;
            count += 1;
        }
    } else {
        let mut subs = subpaths.items()?;
        let first = subs.next()?;
        if subs.next().is_some() {
            return None;
        }
        for p in first.items()? {
            if count >= 5 {
                return None;
            }
            let mut it = p.items()?;
            pts_arr[count] = [it.next()?.as_f64()?, it.next()?.as_f64()?];
            count += 1;
        }
    }
    let is_four = count == 4
        || (count == 5
            && (pts_arr[0][0] - pts_arr[4][0]).abs() < 1e-6
            && (pts_arr[0][1] - pts_arr[4][1]).abs() < 1e-6);
    if !is_four {
        return None;
    }
    let (mut x0, mut y0, mut x1, mut y1) = (
        f64::INFINITY,
        f64::INFINITY,
        f64::NEG_INFINITY,
        f64::NEG_INFINITY,
    );
    for p in &pts_arr[..4] {
        x0 = x0.min(p[0]);
        y0 = y0.min(p[1]);
        x1 = x1.max(p[0]);
        y1 = y1.max(p[1]);
    }
    if x1 <= x0 || y1 <= y0 {
        return None;
    }
    for i in 0..4 {
        let a = pts_arr[i];
        let b = pts_arr[(i + 1) % 4];
        if (a[0] - b[0]).abs() > 1e-5 && (a[1] - b[1]).abs() > 1e-5 {
            return None;
        }
    }
    Some([x0, y0, x1, y1])
}

fn single_axis_rect(subpaths: &[Value]) -> Option<[f64; 4]> {
    if subpaths.len() != 1 {
        return None;
    }
    let arr = subpaths[0].as_array()?;
    let pts: Vec<[f64; 2]> = arr
        .iter()
        .filter_map(|p| Some([p[0].as_f64()?, p[1].as_f64()?]))
        .collect();
    let is_four = pts.len() == 4
        || (pts.len() == 5
            && (pts[0][0] - pts[4][0]).abs() < 1e-6
            && (pts[0][1] - pts[4][1]).abs() < 1e-6);
    if !is_four {
        return None;
    }
    let n = 4;
    let (mut x0, mut y0, mut x1, mut y1) = (
        f64::INFINITY,
        f64::INFINITY,
        f64::NEG_INFINITY,
        f64::NEG_INFINITY,
    );
    for p in &pts[..n] {
        x0 = x0.min(p[0]);
        y0 = y0.min(p[1]);
        x1 = x1.max(p[0]);
        y1 = y1.max(p[1]);
    }
    if x1 <= x0 || y1 <= y0 {
        return None;
    }
    for i in 0..n {
        let a = pts[i];
        let b = pts[(i + 1) % n];
        let dx = (a[0] - b[0]).abs();
        let dy = (a[1] - b[1]).abs();
        if dx > 1e-5 && dy > 1e-5 {
            return None;
        }
    }
    Some([x0, y0, x1, y1])
}

fn point_in_fill_index(index: &FillIndex, x: f64, y: f64, even_odd: bool) -> bool {
    if even_odd {
        let mut inside = false;
        for &((x0, y0), (x1, y1)) in index.at(y) {
            if (y0 > y) != (y1 > y) {
                let x_cross = x0 + (y - y0) * (x1 - x0) / (y1 - y0);
                if x < x_cross {
                    inside = !inside;
                }
            }
        }
        inside
    } else {
        let mut winding = 0i32;
        for &((x0, y0), (x1, y1)) in index.at(y) {
            if y0 <= y {
                if y1 > y && is_left(x0, y0, x1, y1, x, y) > 0.0 {
                    winding += 1;
                }
            } else if y1 <= y && is_left(x0, y0, x1, y1, x, y) < 0.0 {
                winding -= 1;
            }
        }
        winding != 0
    }
}

#[inline]
fn is_left(x0: f64, y0: f64, x1: f64, y1: f64, x: f64, y: f64) -> f64 {
    (x1 - x0) * (y - y0) - (x - x0) * (y1 - y0)
}

fn point_in_stroke(
    subpaths: &[StrokedSubpath],
    x: f64,
    y: f64,
    half_width: f64,
    line_cap: i64,
    dash: Option<&(Vec<f64>, f64)>,
    work: &Work,
) -> bool {
    let hw_sq = half_width * half_width;
    let pad = half_width;
    let misses =
        |[x0, y0, x1, y1]: [f64; 4]| x < x0 - pad || x > x1 + pad || y < y0 - pad || y > y1 + pad;
    for subpath in subpaths {
        work.add(1 + subpath.runs.len());
        if let ([p], 1) = (&subpath.points[..], line_cap) {
            let (dx, dy) = (x - p[0], y - p[1]);
            if dx * dx + dy * dy <= hw_sq {
                return true;
            }
        }
        let lines = subpath.lines();
        for (r, run) in subpath.runs.iter().enumerate() {
            if misses(run.bounds) {
                continue;
            }
            let of_run = (r * STROKE_RUN)..((r + 1) * STROKE_RUN).min(lines);
            if !work.add(of_run.len()) {
                return false;
            }
            let mut arc = run.start;
            for s in of_run {
                let (a, b) = subpath.line(s);
                let Some(len) = line_length(a, b) else {
                    continue;
                };
                let before = arc;
                arc += len;
                if misses([
                    a[0].min(b[0]),
                    a[1].min(b[1]),
                    a[0].max(b[0]),
                    a[1].max(b[1]),
                ]) {
                    continue;
                }
                let (dx, dy) = (b[0] - a[0], b[1] - a[1]);
                let t_raw = ((x - a[0]) * dx + (y - a[1]) * dy) / (dx * dx + dy * dy);
                let is_start_open = !subpath.closed && s == 0;
                let is_end_open = !subpath.closed && s + 1 == lines;

                let hit_geometry = if (0.0..=1.0).contains(&t_raw) {
                    let px = a[0] + t_raw * dx - x;
                    let py = a[1] + t_raw * dy - y;
                    px * px + py * py <= hw_sq
                } else if t_raw < 0.0 {
                    if !is_start_open || line_cap == 1 {
                        let px = x - a[0];
                        let py = y - a[1];
                        px * px + py * py <= hw_sq
                    } else if line_cap == 2 {
                        let proj = t_raw * len;
                        let perp = ((x - a[0]) * (-dy) + (y - a[1]) * dx).abs() / len;
                        proj >= -half_width && perp <= half_width
                    } else {
                        false
                    }
                } else if !is_end_open || line_cap == 1 {
                    let px = x - b[0];
                    let py = y - b[1];
                    px * px + py * py <= hw_sq
                } else if line_cap == 2 {
                    let proj = (t_raw - 1.0) * len;
                    let perp = ((x - a[0]) * (-dy) + (y - a[1]) * dx).abs() / len;
                    proj <= half_width && perp <= half_width
                } else {
                    false
                };

                if hit_geometry {
                    match dash {
                        None => return true,
                        Some((pattern, phase)) => {
                            let dist = before + t_raw.clamp(0.0, 1.0) * len;
                            if !work.add(pattern.len()) || dash_is_on(pattern, *phase, dist) {
                                return true;
                            }
                        }
                    }
                }
            }
        }
    }
    false
}

fn dash_is_on(pattern: &[f64], phase: f64, dist: f64) -> bool {
    let cycle: f64 = if pattern.len().is_multiple_of(2) {
        pattern.iter().sum()
    } else {
        pattern.iter().sum::<f64>() * 2.0
    };
    if cycle <= 1e-9 {
        return true;
    }
    let mut pos = (dist + phase).rem_euclid(cycle);
    let mut on = true;
    for &step in pattern.iter().cycle() {
        if pos <= step + 1e-9 {
            return on;
        }
        pos -= step;
        on = !on;
    }
    true
}

#[inline]
fn band_index(y_min: f64, band_height: f64, bands: usize, y: f64) -> usize {
    (((y - y_min) / band_height).floor().max(0.0) as usize).min(bands - 1)
}

#[inline]
fn bounds_arr(b: Bounds) -> [f64; 4] {
    [
        b.left.min(b.right),
        b.bottom.min(b.top),
        b.left.max(b.right),
        b.bottom.max(b.top),
    ]
}

#[inline]
fn point_in_rect(r: [f64; 4], x: f64, y: f64) -> bool {
    x >= r[0] && x <= r[2] && y >= r[1] && y <= r[3]
}

#[inline]
fn rects_overlap(a: [f64; 4], b: [f64; 4]) -> bool {
    a[2] > b[0] && a[0] < b[2] && a[3] > b[1] && a[1] < b[3]
}

#[inline]
fn intersect_rects(a: [f64; 4], b: [f64; 4]) -> Option<[f64; 4]> {
    let x0 = a[0].max(b[0]);
    let y0 = a[1].max(b[1]);
    let x1 = a[2].min(b[2]);
    let y1 = a[3].min(b[3]);
    (x1 > x0 && y1 > y0).then_some([x0, y0, x1, y1])
}

#[inline]
fn apply_mat(m: [f64; 6], x: f64, y: f64) -> (f64, f64) {
    (m[0] * x + m[2] * y + m[4], m[1] * x + m[3] * y + m[5])
}

#[inline]
fn multiply_mat(a: [f64; 6], b: [f64; 6]) -> [f64; 6] {
    [
        a[0] * b[0] + a[2] * b[1],
        a[1] * b[0] + a[3] * b[1],
        a[0] * b[2] + a[2] * b[3],
        a[1] * b[2] + a[3] * b[3],
        a[0] * b[4] + a[2] * b[5] + a[4],
        a[1] * b[4] + a[3] * b[5] + a[5],
    ]
}

fn transform_rect(m: [f64; 6], r: [f64; 4]) -> [f64; 4] {
    let corners = [
        apply_mat(m, r[0], r[1]),
        apply_mat(m, r[2], r[1]),
        apply_mat(m, r[2], r[3]),
        apply_mat(m, r[0], r[3]),
    ];
    let x0 = corners.iter().map(|c| c.0).fold(f64::INFINITY, f64::min);
    let y0 = corners.iter().map(|c| c.1).fold(f64::INFINITY, f64::min);
    let x1 = corners
        .iter()
        .map(|c| c.0)
        .fold(f64::NEG_INFINITY, f64::max);
    let y1 = corners
        .iter()
        .map(|c| c.1)
        .fold(f64::NEG_INFINITY, f64::max);
    [x0, y0, x1, y1]
}

fn rect_arr(v: &Value) -> Option<[f64; 4]> {
    let a = v.as_array()?;
    if a.len() < 4 {
        return None;
    }
    let (x0, y0, x1, y1) = (
        a[0].as_f64()?,
        a[1].as_f64()?,
        a[2].as_f64()?,
        a[3].as_f64()?,
    );
    Some([x0.min(x1), y0.min(y1), x0.max(x1), y0.max(y1)])
}

fn rgb_arr(v: &Value) -> Option<[f64; 3]> {
    let a = v.as_array()?;
    if a.len() < 3 {
        return None;
    }
    Some([
        a[0].as_f64()?.clamp(0.0, 1.0),
        a[1].as_f64()?.clamp(0.0, 1.0),
        a[2].as_f64()?.clamp(0.0, 1.0),
    ])
}

fn mat_arr(v: &Value) -> Option<[f64; 6]> {
    let a = v.as_array()?;
    if a.len() < 6 {
        return None;
    }
    Some([
        a[0].as_f64()?,
        a[1].as_f64()?,
        a[2].as_f64()?,
        a[3].as_f64()?,
        a[4].as_f64()?,
        a[5].as_f64()?,
    ])
}

pub(crate) fn parse_object_id(s: &str) -> Option<ObjectId> {
    let (num, gen) = s.split_once(':')?;
    Some((num.parse().ok()?, gen.parse().ok()?))
}

#[cfg(test)]
mod tests {
    use super::*;
    use lopdf::{dictionary, Stream};

    #[test]
    fn shared_image_cache_deduplicates_identical_xobjects() {
        let mut doc = Document::with_version("1.7");
        let make_dict = || {
            dictionary! {
                "Type" => "XObject",
                "Subtype" => "Image",
                "Width" => 2,
                "Height" => 2,
                "ColorSpace" => "DeviceRGB",
                "BitsPerComponent" => 8,
            }
        };
        let bytes = vec![255, 0, 0, 0, 255, 0, 0, 0, 255, 255, 255, 255];
        let id1 = doc.add_object(Stream::new(make_dict(), bytes.clone()));
        let id2 = doc.add_object(Stream::new(make_dict(), bytes));
        let id3 = doc.add_object(Stream::new(
            make_dict(),
            vec![0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0],
        ));

        let cache = SharedImageCache::default();
        let a = cache.get_or_decode(&doc, id1).expect("decodes id1");
        let b = cache.get_or_decode(&doc, id2).expect("dedups id2");
        let c = cache
            .get_or_decode(&doc, id3)
            .expect("decodes distinct id3");
        assert!(Arc::ptr_eq(&a, &b), "identical streams must share one Arc");
        assert!(!Arc::ptr_eq(&a, &c), "distinct streams must not collide");
    }

    #[test]
    fn a_page_holds_room_for_its_images_and_patterns_until_they_are_dropped() {
        use crate::page_budget::{Reading, SHARE_STEP};
        let mut doc = Document::with_version("1.7");
        let image = doc.add_object(Stream::new(
            dictionary! {
                "Type" => "XObject", "Subtype" => "Image", "Width" => 4000, "Height" => 4000,
                "ColorSpace" => "DeviceGray", "BitsPerComponent" => 8,
            },
            vec![0; 16_000_000],
        ));
        let cell = "0 0 1 1 re f\n".repeat(20_000);
        let pattern = doc.add_object(Stream::new(
            dictionary! {
                "PatternType" => 1, "PaintType" => 1, "TilingType" => 1, "XStep" => 9, "YStep" => 9,
                "BBox" => vec![0.into(), 0.into(), 9.into(), 9.into()], "Resources" => dictionary! {},
            },
            cell.into_bytes(),
        ));
        let font =
            dictionary! { "Type" => "Font", "Subtype" => "Type1", "BaseFont" => "Helvetica" };
        let draw = "q 100 0 0 100 0 0 cm /I Do Q /Pattern cs /P scn 100 0 100 100 re f \
                    BT /F 99 Tf 5 5 Td (Text) Tj ET";
        let content = doc.add_object(Stream::new(dictionary! {}, draw.into()));
        let page = doc.add_object(dictionary! {
            "Type" => "Page", "MediaBox" => vec![0.into(), 0.into(), 200.into(), 200.into()],
            "Contents" => content,
            "Resources" => dictionary! {
                "Font" => dictionary! { "F" => font },
                "XObject" => dictionary! { "I" => image },
                "Pattern" => dictionary! { "P" => pattern },
            },
        });
        let pages = crate::content_model::load(&doc, &[page]);
        let reading = Reading::new(u64::MAX, u64::MAX);
        let work = Rc::new(Work::new(reading.page(0)));
        let area = [0.0, 0.0, 200.0, 100.0];
        let shared = Arc::new(SharedImageCache::default());
        let scene = BackdropScene::of_all(&doc, &pages[0], shared, Rc::clone(&work), area);
        assert_eq!(work.share.held(), SHARE_STEP);
        let color_at = |x| {
            let mut entries = Vec::new();
            let around = Bounds::new(x - 0.1, 9.1, x + 0.1, 9.5);
            scene.collect_run_entries(pages[0].painted_len(), around, &mut entries);
            scene.color_at(&entries, x, 9.3)
        };
        assert_eq!(color_at(50.0), [0.0; 3]);
        let with_image = work.share.held();
        assert!(
            (16_000_000..32_000_000).contains(&with_image),
            "{with_image}"
        );
        assert_eq!(color_at(108.3), [0.0; 3]);
        let with_both = work.share.held();
        assert!(with_both > with_image + 40_000_000, "{with_both}");
        drop(scene);
        assert_eq!(work.share.held(), SHARE_STEP);
    }
}
