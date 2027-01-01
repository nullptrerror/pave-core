// Copyright 2026 Matias Miranda Noriega (NullPtrError)
// SPDX-License-Identifier: MPL-2.0

//! Clean-room WCAG 2.1/2.2 contrast validation (SC 1.4.3 Contrast (Minimum) AA and
//! SC 1.4.6 Contrast (Enhanced) AAA) built on `crate::render::BackdropScene`.

use crate::collector::IssueCollector;
use crate::content_model::{
    each_parallel, stream_bytes, Leaf, LeafKind, Mark, PageContent, IDENTITY,
};
use crate::fasthash::FastMap;
use crate::hooks::ColorHooks;
use crate::models::{Bounds, Occurrence};
use crate::packed::PageKeySlots;
use crate::page_budget::{self, PageShare, Reading};
use crate::pdf_utils::{get_dict, get_dict_entry};
use crate::render::{parse_object_id, BackdropScene, SharedImageCache, TextPaintStyle, Work};
use crate::rules::field_outline::{self, Outline};
use crate::rules::readable::is_shown;
use crate::rules::text_runs::TextRun;
use crate::text::Glyph;
use lopdf::Document;
#[cfg(not(target_arch = "wasm32"))]
use lopdf::ObjectId;
use std::rc::Rc;
use std::sync::{Arc, Mutex, OnceLock, PoisonError};

const WCAG: &[&str] = &["wcag"];

/// WCAG 2.1/2.2 SC 1.4.3 (AA) minimum contrast ratios.
const AA_NORMAL_RATIO: f64 = 4.5;
const AA_LARGE_RATIO: f64 = 3.0;

/// WCAG 2.1/2.2 SC 1.4.6 (AAA) enhanced contrast ratios.
const AAA_NORMAL_RATIO: f64 = 7.0;
const AAA_LARGE_RATIO: f64 = 4.5;

/// WCAG 2.1/2.2 large-scale text thresholds (in PDF points, 1/72 inch).
const LARGE_REGULAR_PT: f64 = 18.0;
const LARGE_BOLD_PT: f64 = 14.0;
/// How wide a stroke around the glyphs has to be to make a text bold, as a share of its size.
const BOLD_STROKE: f64 = 0.02;
const PT_EPSILON: f64 = 1e-2;
const RATIO_EPSILON: f64 = 1e-4;

/// Deterministic 3x3 interior sample coordinates inside a glyph cell.
/// Vertical fractions focus on the core glyph body above the baseline (avoiding false hits
/// on underlines and table borders below the baseline in the font descent band).
const SAMPLE_U: [f64; 3] = [0.25, 0.50, 0.75];
const SAMPLE_V: [f64; 3] = [0.40, 0.55, 0.70];

#[inline]
fn wcag_linearize_exact(c: f64) -> f64 {
    if c <= 0.04045 {
        c / 12.92
    } else {
        ((c + 0.055) / 1.055).powf(2.4)
    }
}

#[inline]
fn srgb_u8_linear() -> &'static [f64; 256] {
    static LUT: OnceLock<[f64; 256]> = OnceLock::new();
    LUT.get_or_init(|| std::array::from_fn(|i| wcag_linearize_exact(i as f64 / 255.0)))
}

/// Linearizes one sRGB component (`0.0..=1.0`) per WCAG 2.1/2.2 relative luminance definition
/// (using the updated `0.04045` piecewise threshold from IEC 61966-2-1 / WCAG 2.1).
#[inline]
pub fn wcag_linearize(channel: f64) -> f64 {
    let c = channel.clamp(0.0, 1.0);
    let q = (c * 255.0 + 0.5) as usize;
    if q <= 255 && (q as f64 / 255.0) == c {
        return srgb_u8_linear()[q];
    }
    wcag_linearize_exact(c)
}

/// Relative luminance `L` of an sRGB colour (`0.0..=1.0`) per WCAG 2.1/2.2.
#[inline]
pub fn wcag_luminance(rgb: [f64; 3]) -> f64 {
    0.2126 * wcag_linearize(rgb[0])
        + 0.7152 * wcag_linearize(rgb[1])
        + 0.0722 * wcag_linearize(rgb[2])
}

#[inline]
fn contrast_from_lums(la: f64, lb: f64) -> f64 {
    let (hi, lo) = if la >= lb { (la, lb) } else { (lb, la) };
    (hi + 0.05) / (lo + 0.05)
}

/// Contrast ratio `(L1 + 0.05) / (L2 + 0.05)` per WCAG 2.1/2.2 (`1.0..=21.0`).
#[inline]
pub fn wcag_contrast_ratio(a: [f64; 3], b: [f64; 3]) -> f64 {
    contrast_from_lums(wcag_luminance(a), wcag_luminance(b))
}

/// Why the contrast of a text is unknown.
const TOO_COMPLEX: &str = "Text contrast could not be fully checked: the background is too complex";
const PAST_LIMIT: &str =
    "Text contrast was not checked: the backgrounds on the pages before are too complex";
const LOST_BACKGROUND: &str =
    "Text contrast could not be checked: the background of the text cannot be read";
const LOST_PAINT: &str =
    "Text contrast could not be checked: the pattern of the text or its background cannot be read";
const LOST_COLOR: &str =
    "Text contrast could not be checked: the colour of the text cannot be read";
const ON_SIGN: &str =
    "Text contrast could not be checked: the text is on a sign of a font, and its shape is not read";
const LOST_APPEARANCE: &str =
    "Text contrast could not be checked: the appearance of an annotation cannot be read";

/// What a text with little contrast is reported as.
#[derive(Clone, Copy, PartialEq)]
enum Level {
    BelowAa,
    BelowAaa,
    /// Text in an artifact below the minimum of AA.
    Artifact,
}

/// The contrast of a string, and what decides how much it needs.
#[derive(Clone, Copy)]
struct Measured {
    ratio: f64,
    points: f64,
    is_large: bool,
}

impl Measured {
    fn needs(&self) -> [f64; 2] {
        if self.is_large {
            [AA_LARGE_RATIO, AAA_LARGE_RATIO]
        } else {
            [AA_NORMAL_RATIO, AAA_NORMAL_RATIO]
        }
    }

    fn is_below(&self, least: f64) -> bool {
        self.ratio + RATIO_EPSILON < least
    }

    fn describe(&self, least: &str) -> String {
        let scale = if self.is_large { "large" } else { "normal" };
        let Self { ratio, points, .. } = self;
        format!("Contrast ratio {ratio:.2}:1 ({least} for {scale} text, {points:.1} pt)")
    }
}

/// What a report says about a string.
#[derive(Clone, Copy)]
enum Lack {
    Contrast {
        level: Level,
        /// The least contrast of the strings before it that it belongs to.
        least: Measured,
        /// Its own contrast.
        ratio: f64,
    },
    Unknown(&'static str),
}

impl Lack {
    /// Whether a string beside this one belongs to it. Its contrast can differ a little, because the
    /// background can be a gradient or a picture.
    fn goes_on(&self, next: &Self) -> bool {
        const DIFFERENCE: f64 = 0.1;
        match (self, next) {
            (
                Self::Contrast {
                    level,
                    least,
                    ratio,
                },
                Self::Contrast {
                    level: next_level,
                    least: next,
                    ratio: next_ratio,
                },
            ) => {
                level == next_level
                    && least.is_large == next.is_large
                    && (least.points - next.points).abs() < 0.05
                    && (ratio - next_ratio).abs() <= DIFFERENCE * ratio
            }
            (Self::Unknown(reason), Self::Unknown(next)) => reason == next,
            _ => false,
        }
    }

    /// Both together, with the contrast of the worse one.
    fn joined(self, next: Self) -> Self {
        match (self, next) {
            (Self::Contrast { least, .. }, Self::Contrast { level, ratio, .. })
                if least.ratio < ratio =>
            {
                Self::Contrast {
                    level,
                    least,
                    ratio,
                }
            }
            _ => next,
        }
    }
}

#[derive(Default)]
struct PageContrastOutput {
    passes: usize,
    issues: Vec<(Level, Occurrence)>,
    /// The number of the artifact that the last issue is about, and its contrast.
    last_artifact: Option<(u64, f64)>,
    /// Texts whose contrast is unknown, and why.
    unchecked: Vec<(&'static str, Occurrence)>,
    /// Whether the page needs too much work. What follows the last unchecked text is unknown.
    gave_up: bool,
    /// The page and the place of each form field, and how it looks.
    fields: Vec<(u32, Option<Bounds>, Outline)>,
}

impl PageContrastOutput {
    /// Counts a string, and says what a report has to say about it.
    fn judge(&mut self, text: Measured) -> Option<Lack> {
        let [aa, aaa] = text.needs();
        let is_failure = text.is_below(aa);
        self.passes += usize::from(!is_failure);
        let level = match is_failure {
            true => Level::BelowAa,
            false => Level::BelowAaa,
        };
        text.is_below(aaa).then_some(Lack::Contrast {
            level,
            least: text,
            ratio: text.ratio,
        })
    }

    /// Records strings that stand beside each other. `place` quotes their text.
    fn record(&mut self, mut place: Occurrence, lack: Lack) {
        let (level, text) = match lack {
            Lack::Contrast { level, least, .. } => (level, least),
            Lack::Unknown(reason) => {
                self.unchecked.push((reason, place));
                return;
            }
        };
        let [aa, aaa] = text.needs();
        let ratio = text.describe(&match level {
            Level::BelowAaa => format!("enhanced {aaa:.1}:1 recommended"),
            Level::BelowAa | Level::Artifact => format!("minimum {aa:.1}:1"),
        });
        place.context = Some(match place.context {
            Some(quoted) => format!("{ratio}: {quoted}"),
            None => ratio,
        });
        self.issues.push((level, place));
    }

    /// Records a string of an artifact. All strings of the artifact `number` are one place, with
    /// the least contrast of them.
    fn record_artifact(&mut self, mut place: Occurrence, text: &Measured, number: Option<u64>) {
        let [aa, _] = text.needs();
        if !text.is_below(aa) {
            return;
        }
        place.context = Some(text.describe(&format!("minimum {aa:.1}:1")));
        let last = self.last_artifact.filter(|(last, _)| Some(*last) == number);
        if let (Some((_, ratio)), Some((_, whole))) = (last, self.issues.last_mut()) {
            whole.bounds = match (whole.bounds, place.bounds) {
                (Some(a), Some(b)) => Some(Bounds::new(
                    a.left.min(b.left),
                    a.bottom.min(b.bottom),
                    a.right.max(b.right),
                    a.top.max(b.top),
                )),
                (a, b) => a.or(b),
            };
            if text.ratio >= ratio {
                return;
            }
            whole.context = place.context;
        } else {
            self.issues.push((Level::Artifact, place));
        }
        self.last_artifact = number.map(|number| (number, text.ratio));
    }
}

#[cfg(not(target_arch = "wasm32"))]
fn stream_decode_weight(doc: &Document, id: ObjectId) -> usize {
    let Some(stream) = doc.get_object(id).ok().and_then(|o| o.as_stream().ok()) else {
        return 2048;
    };
    let mut mult = 1usize;
    if let Some(filter) = get_dict_entry(doc, &stream.dict, b"Filter") {
        let mut check_name = |name: &[u8]| {
            if name == b"JPXDecode" {
                mult = mult.max(4);
            } else if name == b"JBIG2Decode" {
                mult = mult.max(2);
            }
        };
        match filter {
            lopdf::Object::Name(n) => check_name(n),
            lopdf::Object::Array(arr) => {
                for item in arr {
                    if let Some(n) =
                        crate::pdf_utils::resolve(doc, item).and_then(|o| o.as_name().ok())
                    {
                        check_name(n);
                    }
                }
            }
            _ => {}
        }
    }
    stream
        .content
        .len()
        .saturating_mul(mult)
        .saturating_add(1024)
}

/// Evaluates WCAG 2.1/2.2 SC 1.4.3 (AA) and SC 1.4.6 (AAA) contrast for all visible painted
/// text runs across `pages`.
///
/// `colors` has the transforms that the colours in `pages` were made with, if they are not the ones
/// of this crate.
pub fn check_contrast(
    doc: &Document,
    pages: &[PageContent],
    colors: Option<Arc<dyn ColorHooks>>,
    collector: &mut IssueCollector,
) {
    let active_pages: Vec<usize> = pages
        .iter()
        .enumerate()
        .filter(|(_, p)| {
            let has_fields = p.lacks_fields || !p.fields.is_empty();
            let has_text = || p.painted().any(|l| l.kind == LeafKind::Text);
            p.lacks_appearances || has_fields || has_text()
        })
        .map(|(i, _)| i)
        .collect();

    if active_pages.is_empty() {
        return;
    }

    #[cfg(not(target_arch = "wasm32"))]
    let threads = std::thread::available_parallelism()
        .map_or(1, usize::from)
        .saturating_sub(2)
        .clamp(1, 32)
        .min(active_pages.len());
    #[cfg(target_arch = "wasm32")]
    let threads = 1usize;

    // Schedule heaviest pages first (LPT), weighting unique Image XObjects by compressed
    // stream size and codec cost (JPX/JBIG2) to prevent tail stalls on multi-image pages.
    #[cfg_attr(target_arch = "wasm32", allow(unused_mut))]
    let mut order: Vec<usize> = (0..active_pages.len()).collect();
    #[cfg(not(target_arch = "wasm32"))]
    if threads > 1 {
        let mut seen_on_page: crate::fasthash::FastSet<ObjectId> = Default::default();
        let page_cost: Vec<usize> = active_pages
            .iter()
            .map(|&pi| {
                let leaves = &pages[pi].leaves;
                let mut cost = leaves.len();
                seen_on_page.clear();
                for leaf in leaves {
                    if leaf.kind != LeafKind::Image {
                        continue;
                    }
                    if let Some(id) = leaf.raw.get_str("objectId").and_then(parse_object_id) {
                        if seen_on_page.insert(id) {
                            cost = cost.saturating_add(stream_decode_weight(doc, id));
                        }
                    } else {
                        cost = cost.saturating_add(2048);
                    }
                }
                cost
            })
            .collect();
        crate::fasthash::sort_indices_by_weight_desc(&mut order, &page_cost);
    }

    let pages: Vec<&PageContent> = active_pages.iter().map(|&page| &pages[page]).collect();
    let steps = page_budget::max_painting_steps(stream_bytes(doc));
    for res in evaluate_pages(doc, &pages, order, threads, steps, colors) {
        collector.record_passes_of("text-contrast", WCAG, res.passes);
        for (reason, place) in res.unchecked {
            collector.add_unchecked("text-contrast/not-checked", reason, WCAG, place);
        }
        for (level, place) in res.issues {
            let (id, caption, status, standards) = match level {
                Level::BelowAa => (
                    "text-contrast/below-aa",
                    "Text contrast is below the WCAG AA minimum",
                    "failed",
                    WCAG,
                ),
                Level::BelowAaa => (
                    "text-contrast/below-aaa",
                    "Text contrast is below the WCAG AAA level",
                    "warning",
                    &["quality"][..],
                ),
                Level::Artifact => (
                    "text-contrast/artifact",
                    "Text in an artifact has less contrast than text needs",
                    "warning",
                    &["quality"][..],
                ),
            };
            collector.add_issue(id, caption, status, standards, place);
        }
        for (page, place, look) in res.fields {
            let place = Occurrence::at(Some(page), place);
            match look {
                Outline::None => {}
                Outline::Ratio(ratio) if ratio >= field_outline::LEAST_RATIO => {
                    collector.record_pass_of("field-outline", WCAG);
                }
                Outline::Ratio(ratio) => collector.add_issue(
                    "field-outline/low-contrast",
                    "Form field can only be recognised by a border or background with too little contrast",
                    "failed",
                    WCAG,
                    place.about(format!(
                        "Contrast ratio {ratio:.2}:1 (minimum {:.1}:1)",
                        field_outline::LEAST_RATIO
                    )),
                ),
                Outline::Unknown => collector.add_unchecked(
                    "field-outline/not-checked",
                    "What is painted at a form field could not be read",
                    WCAG,
                    place,
                ),
            }
        }
    }
}

/// The pages in the order in which they are checked.
struct PageQueue {
    /// The heaviest come first, so that no thread is still busy with one when all others are done.
    heaviest: std::vec::IntoIter<usize>,
    in_order: std::ops::Range<usize>,
    taken: Vec<bool>,
}

impl PageQueue {
    fn next(&mut self, from_first: bool) -> Option<usize> {
        let is_left = |&page: &usize| !std::mem::replace(&mut self.taken[page], true);
        if from_first {
            self.in_order.find(is_left)
        } else {
            self.heaviest.find(is_left)
        }
    }
}

/// Checks `pages`, which may take `steps` together. What takes the first ones past that is not
/// checked on the others, however many threads there are.
fn evaluate_pages(
    doc: &Document,
    pages: &[&PageContent],
    order: Vec<usize>,
    threads: usize,
    steps: u64,
    colors: Option<Arc<dyn ColorHooks>>,
) -> Vec<PageContrastOutput> {
    let reading = Reading::new(page_budget::MAX_PAINTING_BYTES, steps);
    let shared_images = Arc::new(SharedImageCache::new(colors));
    let queue = Mutex::new(PageQueue {
        heaviest: order.into_iter(),
        in_order: 0..pages.len(),
        taken: vec![false; pages.len()],
    });
    let weights = vec![1usize; pages.len()];
    let evaluated = each_parallel(pages.len(), threads, &weights, threads.max(1), &|_| {
        let mut queue = queue.lock().unwrap_or_else(PoisonError::into_inner);
        let page = queue.next(reading.is_busy())?;
        drop(queue);
        if page >= reading.end() {
            return None;
        }
        let share = reading.page(page);
        let result = evaluate_page_contrast(doc, pages[page], Arc::clone(&shared_images), share);
        Some((page, result))
    });
    let mut results: Vec<Option<PageContrastOutput>> = pages.iter().map(|_| None).collect();
    let kept = evaluated.into_iter().flatten();
    for (page, result) in kept.filter(|(page, _)| *page < reading.end()) {
        results[page] = Some(result);
    }
    let results = results.into_iter().zip(pages);
    let results = results.map(|(result, page)| result.unwrap_or_else(|| past_limit(page)));
    results.collect()
}

/// What is known of a page that comes after others that took too much work.
fn past_limit(page: &PageContent) -> PageContrastOutput {
    let number = page.page_number;
    let mut out = PageContrastOutput::default();
    let is_reported = |leaf: &Leaf| !leaf.artifact && is_checked(leaf);
    if page.painted().any(is_reported) || page.lacks_appearances {
        let place = Occurrence::at(Some(number), None);
        out.unchecked.push((PAST_LIMIT, place));
    }
    let fields = page.fields.iter().map(|place| Some(*place));
    let fields = fields.chain(page.lacks_fields.then_some(None));
    let fields = fields.map(|place| (number, place, Outline::Unknown));
    out.fields = fields.collect();
    out
}

fn page_text_roi(page: &PageContent, page_box: Option<Bounds>) -> Option<[f64; 4]> {
    let mut roi: Option<[f64; 4]> = None;
    let mut add = |b: Bounds| {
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
    for leaf in page.painted().filter(|leaf| is_checked(leaf)) {
        for r in leaf.rects.iter().flatten() {
            add(*r);
        }
        for g in leaf.glyph_rects.items() {
            add(*g);
        }
    }
    roi.map(|mut r| {
        if let Some(pb) = page_box {
            r[0] = r[0].max(pb.left.min(pb.right));
            r[1] = r[1].max(pb.bottom.min(pb.top));
            r[2] = r[2].min(pb.left.max(pb.right));
            r[3] = r[3].min(pb.bottom.max(pb.top));
        }
        // Small conservative padding for floating-point boundary queries.
        [r[0] - 1.0, r[1] - 1.0, r[2] + 1.0, r[3] + 1.0]
    })
}

/// Whether the contrast of a leaf is checked: a text that the page shows, unless it is an artifact
/// that says that it is decoration.
pub(crate) fn is_checked(leaf: &Leaf) -> bool {
    let is_decoration = |mark: &Arc<Mark>| {
        mark.kind.as_deref() == Some("Background") || mark.subtype.as_deref() == Some("Watermark")
    };
    leaf.kind == LeafKind::Text
        && is_shown(leaf)
        && !leaf.invisible
        && !(leaf.artifact && leaf.marks.iter().any(is_decoration))
}

const S_RENDER_MODE: usize = 0;
const S_OWN_FILL_ALPHA: usize = 1;
const S_FILL_ALPHA: usize = 2;
const S_FILL_PATTERN: usize = 3;
const S_LOST_FILL: usize = 4;
const S_FILL_COLOR: usize = 5;
const S_OWN_STROKE_ALPHA: usize = 6;
const S_STROKE_ALPHA: usize = 7;
const S_STROKE_PATTERN: usize = 8;
const S_LOST_STROKE: usize = 9;
const S_STROKE_COLOR: usize = 10;
const S_GROUPS: usize = 11;
const S_BLEND_MODE: usize = 12;
const S_OWN_SOFT_MASK: usize = 13;
const S_CLIP_BOUNDS: usize = 14;
const CONTRAST_KEYS: &[&str] = &[
    "renderMode",
    "ownFillAlpha",
    "fillAlpha",
    "fillPattern",
    "lostFill",
    "fillColor",
    "ownStrokeAlpha",
    "strokeAlpha",
    "strokePattern",
    "lostStroke",
    "strokeColor",
    "groups",
    "blendModeName",
    "ownSoftMask",
    "clipBounds",
];

fn evaluate_page_contrast(
    doc: &Document,
    page: &PageContent,
    shared_images: Arc<SharedImageCache>,
    share: PageShare,
) -> PageContrastOutput {
    let work = Rc::new(Work::new(share));
    let is_backdrop = |leaf: &Leaf| {
        matches!(
            leaf.kind,
            LeafKind::Path | LeafKind::Image | LeafKind::Shading
        )
    };
    let mut check = PageCheck {
        doc,
        page,
        page_box: page.crop_box.or(page.media_box),
        shared_images: Arc::clone(&shared_images),
        work: Rc::clone(&work),
        first_backdrop: page.painted().position(is_backdrop),
        last_area: (0..page.painted_len())
            .rev()
            .find(|&at| page.painted_at(at).kind == LeafKind::Path),
        signs: None,
        scene: None,
        slots: PageKeySlots::new(CONTRAST_KEYS),
        last_paint: None,
        paint_cache: FastMap::default(),
        bold_fonts: FastMap::default(),
        run_entries: Vec::new(),
        cell_entries: Vec::new(),
        run: TextRun::default(),
        lack: None,
        out: PageContrastOutput::default(),
    };
    // The content comes first, so artifacts cannot use up the work for it.
    let mut has_artifact_text = false;
    for (index, leaf) in page.painted().enumerate() {
        if check.out.gave_up {
            break;
        }
        if leaf.artifact {
            if !has_artifact_text && is_checked(leaf) {
                has_artifact_text = true;
            }
        } else if is_checked(leaf) {
            check.check_text(index, leaf);
        }
    }
    check.end_run();
    if has_artifact_text && !check.out.gave_up {
        for (index, leaf) in page.painted().enumerate() {
            if check.out.gave_up {
                break;
            }
            if leaf.artifact && is_checked(leaf) {
                check.check_text(index, leaf);
            }
        }
        check.end_run();
    }
    if page.lacks_appearances {
        let place = Occurrence::at(Some(page.page_number), None);
        check.out.unchecked.push((LOST_APPEARANCE, place));
    }
    // The fields need another scene.
    let mut out = check.out;
    drop(check.scene);
    let looks = field_outline::outlines(doc, page, shared_images, Rc::clone(&work));
    let fields = page.fields.iter().zip(looks);
    let fields = fields.map(|(place, look)| (page.page_number, Some(*place), look));
    let lost = page
        .lacks_fields
        .then_some((page.page_number, None, Outline::Unknown));
    out.fields = fields.chain(lost).collect();
    work.report();
    out
}

/// What the shapes of a text show.
enum Ink {
    Solid([f64; 3]),
    /// A shading or a tiling pattern.
    Pattern,
    /// What is painted later through a clip made of these shapes.
    Through(u32),
    /// A colour that cannot be read.
    Lost,
}

/// One way in which a text is painted. A text can be filled and stroked.
struct Paint {
    ink: Ink,
    style: TextPaintStyle,
    alpha: f64,
    /// The luminance of the text, if it is the same on every background.
    luminance: Option<f64>,
}

impl Paint {
    fn new(ink: Ink, style: TextPaintStyle, alpha: f64) -> Self {
        let is_fixed = style.is_plain_uniform_eligible() && style.blend().is_normal();
        let luminance = match ink {
            Ink::Solid(rgb) if is_fixed && alpha >= 1.0 - 1e-12 => Some(wcag_luminance(rgb)),
            _ => None,
        };
        Self {
            ink,
            style,
            alpha,
            luminance,
        }
    }

    /// The fill or the stroke of a text using pre-resolved page key slots.
    fn of_slots(slots: &mut PageKeySlots, leaf: &Leaf, stroke: bool) -> Option<Self> {
        let (pattern_slot, pattern_key, color_slot, lost_slot, own_alpha_slot, whole_alpha_slot) =
            if stroke {
                (
                    S_STROKE_PATTERN,
                    "strokePattern",
                    S_STROKE_COLOR,
                    S_LOST_STROKE,
                    S_OWN_STROKE_ALPHA,
                    S_STROKE_ALPHA,
                )
            } else {
                (
                    S_FILL_PATTERN,
                    "fillPattern",
                    S_FILL_COLOR,
                    S_LOST_FILL,
                    S_OWN_FILL_ALPHA,
                    S_FILL_ALPHA,
                )
            };
        let own_alpha = slots
            .get_f64(&leaf.raw, own_alpha_slot)
            .unwrap_or(1.0)
            .clamp(0.0, 1.0);
        let whole_alpha = slots
            .get_f64(&leaf.raw, whole_alpha_slot)
            .unwrap_or(own_alpha);
        if own_alpha <= 1e-6 || whole_alpha <= 1e-6 {
            return None;
        }
        let has_groups = slots.has_nonempty_array(&leaf.raw, S_GROUPS);
        let has_soft_mask = slots.is_true(&leaf.raw, S_OWN_SOFT_MASK);
        let has_pattern = !slots.is_null(&leaf.raw, pattern_slot);
        let blend_name = slots.get_str(&leaf.raw, S_BLEND_MODE);
        let style = TextPaintStyle::from_leaf_parts(
            leaf,
            pattern_key,
            has_groups,
            blend_name,
            has_soft_mask,
            has_pattern,
        );
        let ink = if slots.is_true(&leaf.raw, lost_slot) {
            Ink::Lost
        } else if style.has_fg_pattern() {
            Ink::Pattern
        } else if has_pattern {
            Ink::Lost
        } else {
            Ink::Solid(slots.get_rgb(&leaf.raw, color_slot)?)
        };
        Some(Self::new(ink, style, own_alpha))
    }

    /// All paints of a text using pre-resolved page key slots, without heap allocation.
    fn all_of_slots(slots: &mut PageKeySlots, leaf: &Leaf) -> [Option<Self>; 2] {
        match slots.get_i64(&leaf.raw, S_RENDER_MODE).unwrap_or(0) {
            1 | 5 => [Self::of_slots(slots, leaf, true), None],
            2 | 6 => {
                let (fill, stroke) = (
                    Self::of_slots(slots, leaf, false),
                    Self::of_slots(slots, leaf, true),
                );
                let is_same = is_stroked_like_filled(leaf) && fill.is_some();
                match (fill, stroke.filter(|_| !is_same)) {
                    (Some(f), s) => [Some(f), s],
                    (None, s) => [s, None],
                }
            }
            7 => {
                let has_groups = slots.has_nonempty_array(&leaf.raw, S_GROUPS);
                let has_soft_mask = slots.is_true(&leaf.raw, S_OWN_SOFT_MASK);
                let blend_name = slots.get_str(&leaf.raw, S_BLEND_MODE);
                let style = TextPaintStyle::from_leaf_parts(
                    leaf,
                    "",
                    has_groups,
                    blend_name,
                    has_soft_mask,
                    false,
                );
                [
                    Some(Self::new(Ink::Through(leaf.text_clip), style, 1.0)),
                    None,
                ]
            }
            _ => [Self::of_slots(slots, leaf, false), None],
        }
    }

    /// The contrast of a text in one colour on a background in one colour.
    #[inline]
    fn ratio_on(&self, backdrop: [f64; 3], color: [f64; 3]) -> f64 {
        match self.luminance {
            Some(luminance) => {
                let bg = if backdrop == [1.0, 1.0, 1.0] {
                    1.0
                } else if backdrop == [0.0, 0.0, 0.0] {
                    0.0
                } else {
                    wcag_luminance(backdrop)
                };
                contrast_from_lums(luminance, bg)
            }
            None => {
                let rendered = self.style.composite_uniform(backdrop, color, self.alpha);
                wcag_contrast_ratio(rendered, backdrop)
            }
        }
    }
}

/// Whether the stroke of a text has the colour of its fill and is as opaque.
pub(crate) fn is_stroked_like_filled(leaf: &Leaf) -> bool {
    const TOLERANCE: f64 = 0.05;
    let is_close = |a: f64, b: f64| (a - b).abs() < TOLERANCE;
    let colors = (
        leaf.raw.get_rgb("fillColor"),
        leaf.raw.get_rgb("strokeColor"),
    );
    let alpha = |key| leaf.raw.get_f64(key).unwrap_or(1.0);
    let (Some(fill), Some(stroke)) = colors else {
        return false;
    };
    fill.iter().zip(stroke).all(|(a, b)| is_close(*a, b))
        && is_close(alpha("ownFillAlpha"), alpha("ownStrokeAlpha"))
}

/// A string of a text, or what the page shows of it.
struct Run<'r> {
    visible: Bounds,
    /// Pre-intersected page box and leaf clip bounds (`[-inf, -inf, +inf, +inf]` when unbounded).
    clip_box: [f64; 4],
    /// Each glyph with its cell. Nothing if the cells are unknown.
    glyphs: &'r [Glyph],
    cells: &'r [Bounds],
}

impl Run<'_> {
    /// Tight boxes around the sample points of the cells of all visible glyphs, with these cells.
    fn cells(&self) -> impl Iterator<Item = (Bounds, Bounds)> + '_ {
        let clip_box = self.clip_box;
        let glyphs = self.glyphs.iter().zip(self.cells);
        let shown = glyphs
            .filter(|(glyph, _)| !is_whitespace_glyph(glyph.text.as_deref(), glyph.nul))
            .filter_map(move |(_, cell)| intersect_box(*cell, clip_box));
        let whole = (self.glyphs.is_empty() || self.cells.is_empty()).then_some(self.visible);
        let cells = shown.chain(whole);
        cells.filter_map(|cell| Some((cell_sample_box(cell)?, cell)))
    }

    /// The box around all sample points. Staying inside of it avoids the lines under a text and
    /// the borders of table cells.
    fn envelope(&self) -> Option<Bounds> {
        if self.glyphs.is_empty() || self.cells.is_empty() {
            return cell_sample_box(self.visible);
        }
        let clip_box = self.clip_box;
        let mut left = f64::INFINITY;
        let mut bottom = f64::INFINITY;
        let mut right = f64::NEG_INFINITY;
        let mut top = f64::NEG_INFINITY;
        let mut any = false;
        for (glyph, cell) in self.glyphs.iter().zip(self.cells) {
            if is_whitespace_glyph(glyph.text.as_deref(), glyph.nul) {
                continue;
            }
            let Some(clipped) = intersect_box(*cell, clip_box) else {
                continue;
            };
            let Some(samples) = cell_sample_box(clipped) else {
                continue;
            };
            left = left.min(samples.left);
            bottom = bottom.min(samples.bottom);
            right = right.max(samples.right);
            top = top.max(samples.top);
            any = true;
        }
        any.then(|| Bounds::new(left, bottom, right, top))
    }
}

/// A glyph that can be the background of a smaller text, such as a black circle below a number.
struct Sign {
    /// Its position in `PageContent::painted`.
    index: usize,
    cell: Bounds,
}

impl Sign {
    /// How many times as high as a text a sign below it is at least, and at most. A text that is
    /// painted twice is no sign for itself, and a huge letter is no sign for a small text.
    const HIGHER: [f64; 2] = [1.2, 10.0];
    /// Compares each text only with so many of the largest signs.
    const MOST: usize = 1_000;

    /// The strings of a page with one visible glyph, from the largest to the smallest.
    fn all_of(page: &PageContent) -> Vec<Sign> {
        let mut signs = Vec::new();
        for (index, leaf) in page.painted().enumerate() {
            if leaf.kind != LeafKind::Text || !is_shown(leaf) {
                continue;
            }
            for string in 0..leaf.rects.len() {
                let glyphs = leaf.strings.get(string).unwrap_or_default();
                let is_seen = |g: &Glyph| !is_whitespace_glyph(g.text.as_deref(), g.nul);
                let mut seen = (0..glyphs.len()).filter(|&at| is_seen(&glyphs[at]));
                let (Some(glyph), None) = (seen.next(), seen.next()) else {
                    continue;
                };
                let cells = leaf.glyph_rects.get(string).unwrap_or_default();
                let cell = cells.get(glyph).copied().or(leaf.bounds(string));
                if let Some(cell) = cell.map(Bounds::in_order) {
                    signs.push(Sign { index, cell });
                }
            }
        }
        crate::fasthash::shell_sort_by(&mut signs, |a, b| {
            b.cell
                .height()
                .total_cmp(&a.cell.height())
                .then_with(|| a.index.cmp(&b.index))
        });
        signs
    }

    /// The colour that it is painted with, if it is one that hides what is below.
    fn color(&self, page: &PageContent, slots: &mut PageKeySlots) -> Option<[f64; 3]> {
        let paints = Paint::all_of_slots(slots, page.painted_at(self.index));
        paints.iter().flatten().find_map(|paint| match paint.ink {
            Ink::Solid(color) if paint.alpha > 0.5 => Some(color),
            _ => None,
        })
    }

    fn holds(&self, text: &Bounds) -> bool {
        self.cell.left <= text.left
            && self.cell.right >= text.right
            && self.cell.bottom <= text.bottom
            && self.cell.top >= text.top
    }
}

/// The contrast of one paint of a string.
enum Contrast {
    /// It shows nothing.
    None,
    Ratio(f64),
    Unknown(&'static str),
}

type PaintCacheKey = (usize, u32, u32, u32);
type PaintPair = Rc<[Option<Paint>; 2]>;
type CachedPaint = (PaintPair, [f64; 4]);
type LastPaint = (PaintCacheKey, PaintPair, [f64; 4]);

/// The check of one page.
struct PageCheck<'a> {
    doc: &'a Document,
    page: &'a PageContent,
    page_box: Option<Bounds>,
    shared_images: Arc<SharedImageCache>,
    work: Rc<Work>,
    first_backdrop: Option<usize>,
    /// The last path of the page.
    last_area: Option<usize>,
    /// Found when a text is the first to have too little contrast.
    signs: Option<Vec<Sign>>,
    /// Built when a text is the first to need it.
    scene: Option<BackdropScene<'a>>,
    slots: PageKeySlots,
    last_paint: Option<LastPaint>,
    paint_cache: FastMap<PaintCacheKey, CachedPaint>,
    bold_fonts: FastMap<usize, bool>,
    run_entries: Vec<u32>,
    cell_entries: Vec<u32>,
    /// The strings that are beside each other so far, and what is reported about them.
    run: TextRun,
    lack: Option<Lack>,
    out: PageContrastOutput,
}

impl<'a> PageCheck<'a> {
    /// Reports a string together with those beside it. One that has no lack ends them.
    fn report(&mut self, leaf: &Leaf, string: usize, lack: Option<Lack>) {
        let goes_on = |next: &Lack| self.lack.is_some_and(|lack| lack.goes_on(next));
        if !lack.as_ref().is_some_and(goes_on) {
            self.end_run();
        }
        let Some(lack) = lack else { return };
        let before = self.run.add(self.page.page_number, leaf, string);
        self.lack = Some(match (self.lack, before) {
            (Some(last), None) => last.joined(lack),
            (Some(last), Some(place)) => {
                self.out.record(place, last);
                lack
            }
            (None, _) => lack,
        });
    }

    fn end_run(&mut self) {
        let place = self.run.take(self.page.page_number);
        if let (Some(place), Some(lack)) = (place, self.lack.take()) {
            self.out.record(place, lack);
        }
    }

    fn paints_and_clip(&mut self, leaf: &Leaf) -> (PaintPair, [f64; 4]) {
        if let Some((ptr, shape, start)) = leaf.raw.packed_identity() {
            let key = (ptr, shape, start, leaf.text_clip);
            if let Some((last_key, ref paints, clip_box)) = self.last_paint {
                if last_key == key {
                    return (Rc::clone(paints), clip_box);
                }
            }
            if let Some((paints, clip_box)) = self.paint_cache.get(&key) {
                let paints = Rc::clone(paints);
                let clip_box = *clip_box;
                self.last_paint = Some((key, Rc::clone(&paints), clip_box));
                return (paints, clip_box);
            }
            let paints = Rc::new(Paint::all_of_slots(&mut self.slots, leaf));
            let clip = self.slots.get_rect(&leaf.raw, S_CLIP_BOUNDS);
            let clip_box = merged_clip_box(self.page_box, clip);
            self.paint_cache.insert(key, (Rc::clone(&paints), clip_box));
            self.last_paint = Some((key, Rc::clone(&paints), clip_box));
            return (paints, clip_box);
        }
        let paints = Rc::new(Paint::all_of_slots(&mut self.slots, leaf));
        let clip = self.slots.get_rect(&leaf.raw, S_CLIP_BOUNDS);
        let clip_box = merged_clip_box(self.page_box, clip);
        (paints, clip_box)
    }

    fn check_text(&mut self, index: usize, leaf: &Leaf) {
        let (paints, clip_box) = self.paints_and_clip(leaf);
        if paints[0].is_none() {
            return;
        }
        // Most text has high contrast (>= 7.0:1, passing both AA and AAA regardless of size), so
        // defer font-size and bold lookups until a string actually falls below the AAA normal bar.
        let mut scale: Option<(f64, bool)> = None;
        for item in 0..leaf.rects.len() {
            let rect = leaf.rects[item];
            let visible = rect.and_then(|r| intersect_box(r, clip_box));
            let Some(visible) = visible else { continue };
            let glyphs = leaf.strings.get(item);
            let is_blank = |g: &Glyph| is_whitespace_glyph(g.text.as_deref(), g.nul);
            if glyphs.is_some_and(|glyphs| glyphs.iter().all(is_blank)) {
                continue;
            }
            let run = Run {
                visible,
                clip_box,
                glyphs: glyphs.unwrap_or_default(),
                cells: leaf.glyph_rects.get(item).unwrap_or_default(),
            };
            // A text can be read if either its fill or its stroke can be.
            let (mut best, mut unknown): (Option<f64>, _) = (None, None);
            for paint in paints.iter().flatten() {
                match self.contrast(index, paint, &run) {
                    Contrast::None => {}
                    Contrast::Ratio(ratio) => best = Some(best.map_or(ratio, |b| b.max(ratio))),
                    Contrast::Unknown(reason) => unknown = Some(reason),
                }
            }
            if !self.out.gave_up && best.is_some_and(|r| r + RATIO_EPSILON >= AAA_NORMAL_RATIO) {
                if !leaf.artifact {
                    self.out.passes += 1;
                    self.end_run();
                }
                continue;
            }
            let text = best.map(|ratio| {
                let (points, is_large) = *scale.get_or_insert_with(|| {
                    let points = effective_font_size_pt(leaf);
                    let font = Arc::as_ptr(&leaf.font) as usize;
                    let is_bold = *(self.bold_fonts.entry(font))
                        .or_insert_with(|| is_bold_font(self.doc, leaf))
                        || is_drawn_bold(leaf, points);
                    (points, is_large_scale(points, is_bold))
                });
                Measured {
                    ratio,
                    points,
                    is_large,
                }
            });
            if text.is_some_and(|text| self.is_hidden(index, leaf, &run, &text)) {
                continue;
            }
            if text.is_some_and(|text| self.is_on_sign(index, &paints, &run, &text)) {
                unknown = Some(ON_SIGN);
            }
            // What is unknown does not matter if the rest can be read.
            let is_enough = |text: &Measured| !text.is_below(text.needs()[0]) && !self.out.gave_up;
            let text = text.filter(|text| unknown.is_none() || is_enough(text));
            match (text, unknown) {
                (Some(text), _) if leaf.artifact => {
                    let artifact = leaf.marks.iter().find(|mark| mark.tag == "Artifact");
                    let number = artifact.and_then(|mark| mark.seq);
                    let place = Occurrence::at(Some(self.page.page_number), leaf.bounds(item));
                    self.out.record_artifact(place, &text, number);
                }
                (Some(text), _) => {
                    let lack = self.out.judge(text);
                    self.report(leaf, item, lack);
                }
                (None, Some(reason)) if !leaf.artifact => {
                    self.report(leaf, item, Some(Lack::Unknown(reason)));
                }
                _ => {}
            }
            if self.out.gave_up {
                return;
            }
        }
    }

    /// Whether nobody can see a text with too little contrast: an area that is painted later covers
    /// it, or an artifact has the colour of its background.
    fn is_hidden(&mut self, at: usize, leaf: &Leaf, run: &Run, text: &Measured) -> bool {
        const SAME_COLOR: f64 = 1.05;
        let Some(envelope) = run.envelope().filter(|_| text.is_below(text.needs()[0])) else {
            return false;
        };
        if leaf.artifact && text.ratio < SAME_COLOR {
            return true;
        }
        if self.last_area.is_none_or(|last| last < at) {
            return false;
        }
        self.build_scene();
        let scene = self.scene.as_ref();
        scene.is_some_and(|scene| scene.is_covered_after(at, envelope))
    }

    fn build_scene(&mut self) {
        self.scene.get_or_insert_with(|| {
            let roi = page_text_roi(self.page, self.page_box);
            let (images, work) = (Arc::clone(&self.shared_images), Rc::clone(&self.work));
            BackdropScene::new(self.doc, self.page, images, work, roi)
        });
    }

    /// Whether a text with too little contrast is on a glyph with whose colour it has enough.
    fn is_on_sign(
        &mut self,
        at: usize,
        paints: &[Option<Paint>; 2],
        run: &Run,
        text: &Measured,
    ) -> bool {
        let least = text.needs()[0];
        let Some(envelope) = run.envelope().filter(|_| text.is_below(least)) else {
            return false;
        };
        let [least_height, most_height] = Sign::HIGHER.map(|by| by * run.visible.height());
        let signs = self.signs.get_or_insert_with(|| Sign::all_of(self.page));
        let mut signs = signs
            .iter()
            .skip_while(|sign| sign.cell.height() > most_height)
            .take(Sign::MOST)
            .take_while(|sign| sign.cell.height() >= least_height);
        let slots = &mut self.slots;
        let page = self.page;
        signs.any(|sign| {
            let is_below = sign.index < at && sign.holds(&envelope);
            let Some(below) = is_below.then(|| sign.color(page, slots)).flatten() else {
                return false;
            };
            paints.iter().flatten().any(|paint| match paint.ink {
                Ink::Solid(color) => paint.ratio_on(below, color) + RATIO_EPSILON >= least,
                _ => false,
            })
        })
    }

    fn contrast(&mut self, index: usize, paint: &Paint, run: &Run) -> Contrast {
        if matches!(paint.ink, Ink::Lost) {
            return Contrast::Unknown(LOST_COLOR);
        }
        let solid = match paint.ink {
            Ink::Solid(color) => Some(color),
            _ => None,
        };
        let is_on_paper = self.first_backdrop.is_none_or(|first| first > index);
        if let (Some(color), true) = (solid, is_on_paper) {
            if paint.style.is_plain_uniform_eligible() {
                if run.cells().next().is_none() {
                    return Contrast::None;
                }
                return Contrast::Ratio(paint.ratio_on([1.0; 3], color));
            }
        }
        if is_on_paper {
            let Some(envelope) = run.envelope() else {
                return Contrast::None;
            };
            if let Some(color) = solid {
                if paint.style.is_uniform_backdrop_eligible(envelope) {
                    return Contrast::Ratio(paint.ratio_on([1.0; 3], color));
                }
            }
        }
        self.build_scene();
        let Some(scene) = &self.scene else {
            return Contrast::None;
        };
        if let Some(color) = solid {
            if scene.is_empty() && paint.style.is_plain_uniform_eligible() && !scene.gave_up() {
                if run.cells().next().is_none() {
                    return Contrast::None;
                }
                return Contrast::Ratio(paint.ratio_on([1.0; 3], color));
            }
        }
        let Some(envelope) = run.envelope() else {
            return Contrast::None;
        };
        let uniform = solid.and_then(|color| {
            let backdrop = scene.uniform_backdrop_for_box(index, &paint.style, envelope)?;
            Some(paint.ratio_on(backdrop, color))
        });
        let ratio = uniform.or_else(|| {
            scene.collect_run_entries(index, run.visible, &mut self.run_entries);
            let is_crowded = self.run_entries.len() > 8;
            let mut worst: Option<f64> = None;
            for (samples, cell) in run.cells() {
                let entries: &[u32] = if is_crowded {
                    let entries = &mut self.cell_entries;
                    scene.filter_entries_for_box(&self.run_entries, samples, entries);
                    entries
                } else {
                    &self.run_entries
                };
                let uniform = solid.and_then(|color| {
                    let style = &paint.style;
                    let backdrop = scene.uniform_backdrop_in_entries(entries, style, samples)?;
                    Some(paint.ratio_on(backdrop, color))
                });
                if let Some(ratio) = uniform.or_else(|| median_ratio(scene, entries, paint, cell)) {
                    worst = Some(worst.map_or(ratio, |worst| worst.min(ratio)));
                }
            }
            worst
        });
        if scene.gave_up() {
            self.out.gave_up = true;
            return Contrast::Unknown(TOO_COMPLEX);
        }
        if scene.missed_paint() {
            return Contrast::Unknown(match paint.ink {
                Ink::Solid(_) => LOST_BACKGROUND,
                _ => LOST_PAINT,
            });
        }
        ratio.map_or(Contrast::None, Contrast::Ratio)
    }
}

/// The median contrast of 3 x 3 points in the middle of the cell of a glyph. It passes over stray
/// edges, but not over patches, gradients and pictures.
fn median_ratio(
    scene: &BackdropScene<'_>,
    entries: &[u32],
    paint: &Paint,
    cell: Bounds,
) -> Option<f64> {
    let (width, height) = (cell.right - cell.left, cell.top - cell.bottom);
    let mut ratios = [0.0f64; 9];
    let mut count = 0usize;
    for &v in &SAMPLE_V {
        let y = cell.bottom + height * v;
        for &u in &SAMPLE_U {
            let x = cell.left + width * u;
            let ink = match paint.ink {
                Ink::Solid(color) => Some((color, 1.0)),
                Ink::Pattern => scene.sample_text_pattern(&paint.style, x, y),
                Ink::Through(clip) => scene.sample_through_text(clip, x, y),
                Ink::Lost => None,
            };
            let Some((color, alpha)) = ink else { continue };
            let alpha = (paint.alpha * alpha).clamp(0.0, 1.0);
            let (backdrop, rendered) = scene.sample_backdrop_and_text_in_entries(
                entries,
                &paint.style,
                color,
                alpha,
                x,
                y,
            );
            ratios[count] = match paint.luminance {
                Some(luminance) => contrast_from_lums(luminance, wcag_luminance(backdrop)),
                None => wcag_contrast_ratio(rendered, backdrop),
            };
            count += 1;
        }
    }
    let ratios = &mut ratios[..count];
    ratios.sort_by(f64::total_cmp);
    ratios.get(count / 2).copied()
}

/// Tight bounding box of the 3x3 interior sample coordinates (`SAMPLE_U` x `SAMPLE_V`) inside `cell`.
#[inline]
fn cell_sample_box(cell: Bounds) -> Option<Bounds> {
    let x0 = cell.left.min(cell.right);
    let x1 = cell.left.max(cell.right);
    let y0 = cell.bottom.min(cell.top);
    let y1 = cell.bottom.max(cell.top);
    let w = x1 - x0;
    let h = y1 - y0;
    if w <= 1e-6 || h <= 1e-6 {
        return None;
    }
    Some(Bounds {
        left: x0 + w * SAMPLE_U[0],
        bottom: y0 + h * SAMPLE_V[0],
        right: x0 + w * SAMPLE_U[2],
        top: y0 + h * SAMPLE_V[2],
    })
}

/// Returns whether a decoded glyph represents invisible whitespace or NUL.
#[inline]
fn is_whitespace_glyph(text: Option<&str>, nul: bool) -> bool {
    if nul {
        return true;
    }
    let Some(t) = text else {
        // Unmapped non-NUL glyph still draws visible ink.
        return false;
    };
    let bytes = t.as_bytes();
    if bytes.len() == 1 {
        let b = bytes[0];
        return b == 0 || b == b' ' || (0x09..=0x0D).contains(&b);
    }
    if t.is_ascii() {
        return bytes
            .iter()
            .all(|&b| b == 0 || b == b' ' || (0x09..=0x0D).contains(&b));
    }
    t.chars().all(|c| {
        c == '\0' || c.is_whitespace() || matches!(c, '\u{200B}' | '\u{FEFF}' | '\u{00AD}')
    })
}

/// Effective rendered font size in PDF points (1/72 inch) from `Tf * Tm * CTM` (ISO 32000-1, 9.4.4).
pub fn effective_font_size_pt(leaf: &Leaf) -> f64 {
    if let Some(t) = &leaf.text_transform {
        let scale_y = t.dir[2].hypot(t.dir[3]);
        let scale_x = t.dir[0].hypot(t.dir[1]);
        let scale = if scale_y > 1e-9 { scale_y } else { scale_x };
        return t.font_size * scale;
    }
    let font_size = leaf.raw.get_f64("fontSize").unwrap_or(12.0).abs();
    let ctm = leaf.raw.get_mat("ctm").unwrap_or(IDENTITY);
    let tm = leaf.raw.get_mat("textMatrix").unwrap_or(IDENTITY);
    let m = [
        ctm[0] * tm[0] + ctm[2] * tm[1],
        ctm[1] * tm[0] + ctm[3] * tm[1],
        ctm[0] * tm[2] + ctm[2] * tm[3],
        ctm[1] * tm[2] + ctm[3] * tm[3],
        ctm[0] * tm[4] + ctm[2] * tm[5] + ctm[4],
        ctm[1] * tm[4] + ctm[3] * tm[5] + ctm[5],
    ];
    let scale_y = m[2].hypot(m[3]);
    let scale_x = m[0].hypot(m[1]);
    let scale = if scale_y > 1e-9 { scale_y } else { scale_x };
    font_size * scale
}

/// WCAG 2.1/2.2 large-scale text classification: `>= 18 pt` regular or `>= 14 pt` bold.
#[inline]
pub fn is_large_scale(pt_size: f64, bold: bool) -> bool {
    if bold {
        pt_size + PT_EPSILON >= LARGE_BOLD_PT
    } else {
        pt_size + PT_EPSILON >= LARGE_REGULAR_PT
    }
}

/// Whether a font is bold, which is a weight of 700 or more: by its descriptor or its name.
pub(crate) fn is_bold_font(doc: &Document, leaf: &Leaf) -> bool {
    /// Bit 19 of the flags (ISO 32000-1, Table 123).
    const FORCE_BOLD: i64 = 1 << 18;
    if leaf.font["fontWeight"].as_f64().is_some_and(|w| w >= 700.0) {
        return true;
    }
    let id = leaf.font["fontDescriptorObjectId"].as_str();
    let descriptor = id
        .and_then(parse_object_id)
        .and_then(|id| get_dict(doc, doc.get_object(id).ok()?));
    let flags = descriptor
        .and_then(|descriptor| get_dict_entry(doc, descriptor, b"Flags"))
        .and_then(|flags| flags.as_i64().ok());
    if flags.is_some_and(|flags| flags & FORCE_BOLD != 0) {
        return true;
    }
    let names = ["baseFontName", "descendantBaseFontName", "fontName"];
    let mut names = names.iter().filter_map(|key| leaf.font[*key].as_str());
    names.any(font_name_indicates_bold)
}

/// Whether a text is made bold by a stroke around its glyphs in the colour of the fill.
pub(crate) fn is_drawn_bold(leaf: &Leaf, points: f64) -> bool {
    let is_both = matches!(leaf.raw.get_i64("renderMode"), Some(2 | 6));
    let width = leaf.raw.get_f64("lineWidth").unwrap_or(0.0);
    is_both && width >= BOLD_STROKE * points && is_stroked_like_filled(leaf)
}

/// Whether the name of a font says that it is bold. A semi-bold font (600) is not.
pub fn font_name_indicates_bold(name: &str) -> bool {
    const BOLD: [&str; 3] = ["bold", "bolditalic", "boldoblique"];
    const HEAVIER: [&str; 3] = ["extrabold", "ultrabold", "xbold"];
    /// These say something about the weight only after the name of the family.
    const AFTER_FAMILY: [&str; 5] = ["black", "heavy", "bd", "blk", "hv"];
    let is_one_of = |word: &str, list: &[&str]| list.iter().any(|w| word.eq_ignore_ascii_case(w));
    // `ABCDEF+` stands before the name of a font that is a subset.
    let name = match name.split_once('+') {
        Some((tag, name)) if tag.len() == 6 && tag.bytes().all(|b| b.is_ascii_uppercase()) => name,
        _ => name,
    };
    // Not `SimSun-ExtB`, which has the characters of an extension B.
    if parts_of(name)
        .skip(1)
        .any(|part| part.eq_ignore_ascii_case("b"))
    {
        return true;
    }
    let mut previous = "";
    for word in parts_of(name).flat_map(words_of) {
        // Some programs number the parts of a font, such as `Bold2`.
        let weight = word.trim_end_matches(|c: char| c.is_ascii_digit());
        let is_half = is_one_of(previous, &["semi", "demi"]);
        let is_after_family = !previous.is_empty() && is_one_of(word, &AFTER_FAMILY);
        if is_one_of(weight, &HEAVIER) || !is_half && (is_one_of(weight, &BOLD) || is_after_family)
        {
            return true;
        }
        previous = word;
    }
    false
}

/// What stands between hyphens, commas and the like in the name of a font.
fn parts_of(name: &str) -> impl Iterator<Item = &str> {
    let parts = name.split(|c: char| !c.is_alphanumeric());
    parts.filter(|part| !part.is_empty())
}

/// The words of a part of the name of a font, such as `Open` and `Sans`.
fn words_of(part: &str) -> impl Iterator<Item = &str> {
    let mut rest = part;
    std::iter::from_fn(move || {
        let mut last = ' ';
        let end = rest.find(|c: char| {
            let is_next = last.is_ascii_lowercase() && c.is_ascii_uppercase()
                || last.is_ascii_digit() && c.is_ascii_alphabetic();
            last = c;
            is_next
        });
        let (word, after) = rest.split_at(end.unwrap_or(rest.len()));
        rest = after;
        (!word.is_empty()).then_some(word)
    })
}

#[inline]
fn merged_clip_box(page_box: Option<Bounds>, clip_rect: Option<[f64; 4]>) -> [f64; 4] {
    let mut b = [
        f64::NEG_INFINITY,
        f64::NEG_INFINITY,
        f64::INFINITY,
        f64::INFINITY,
    ];
    if let Some(p) = page_box {
        b[0] = b[0].max(p.left.min(p.right));
        b[1] = b[1].max(p.bottom.min(p.top));
        b[2] = b[2].min(p.left.max(p.right));
        b[3] = b[3].min(p.bottom.max(p.top));
    }
    if let Some(c) = clip_rect {
        b[0] = b[0].max(c[0]);
        b[1] = b[1].max(c[1]);
        b[2] = b[2].min(c[2]);
        b[3] = b[3].min(c[3]);
    }
    b
}

#[inline]
fn intersect_box(rect: Bounds, clip_box: [f64; 4]) -> Option<Bounds> {
    let x0 = rect.left.min(rect.right).max(clip_box[0]);
    let y0 = rect.bottom.min(rect.top).max(clip_box[1]);
    let x1 = rect.left.max(rect.right).min(clip_box[2]);
    let y1 = rect.bottom.max(rect.top).min(clip_box[3]);
    (x1 > x0 && y1 > y0).then(|| Bounds::new(x0, y0, x1, y1))
}

pub(super) fn visible_intersection(
    rect: Bounds,
    page_box: Option<Bounds>,
    clip_rect: Option<[f64; 4]>,
) -> Option<Bounds> {
    intersect_box(rect, merged_clip_box(page_box, clip_rect))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wcag_luminance_and_contrast_endpoints() {
        assert!((wcag_luminance([0.0, 0.0, 0.0])).abs() < 1e-12);
        assert!((wcag_luminance([1.0, 1.0, 1.0]) - 1.0).abs() < 1e-12);
        assert!((wcag_contrast_ratio([0.0, 0.0, 0.0], [1.0, 1.0, 1.0]) - 21.0).abs() < 1e-9);
        assert!((wcag_contrast_ratio([0.5, 0.5, 0.5], [0.5, 0.5, 0.5]) - 1.0).abs() < 1e-9);

        // #767676 on #FFFFFF is the canonical WCAG AA 4.54:1 threshold gray.
        let gray_aa = [0x76 as f64 / 255.0; 3];
        let r_aa = wcag_contrast_ratio(gray_aa, [1.0; 3]);
        assert!((4.5..4.6).contains(&r_aa), "expected ~4.54, got {r_aa}");

        // #777777 on #FFFFFF is 4.48:1 (fails AA normal, passes AA large).
        let gray_fail = [0x77 as f64 / 255.0; 3];
        let r_fail = wcag_contrast_ratio(gray_fail, [1.0; 3]);
        assert!(r_fail > 4.4 && r_fail < 4.5, "expected ~4.48, got {r_fail}");

        // #595959 on #FFFFFF is 7.00:1 (passes AAA normal).
        let gray_aaa = [0x59 as f64 / 255.0; 3];
        let r_aaa = wcag_contrast_ratio(gray_aaa, [1.0; 3]);
        assert!(r_aaa >= 7.0, "expected >= 7.0, got {r_aaa}");
    }

    #[test]
    fn large_scale_and_bold_detection() {
        assert!(!is_large_scale(12.0, false));
        assert!(!is_large_scale(17.9, false));
        assert!(is_large_scale(18.0, false));
        assert!(!is_large_scale(13.9, true));
        assert!(is_large_scale(14.0, true));

        for name in [
            "ABCDEF+Helvetica-Bold",
            "ArialMT-Black",
            "Times-BD",
            "Arial,BoldItalic",
            "Arial-BoldItalicMT",
            "OpenSans-ExtraBold",
            "OpenSansExtrabold",
            "Frutiger-65Bold",
            "TIMES BOLD",
            "Avenir_Heavy",
            "MyriadBd",
            "MSungHK-Xbold",
            "Times-Bold~37",
            "CondensedBold24",
            "Frutiger-B",
        ] {
            assert!(font_name_indicates_bold(name), "{name}");
        }
        for name in [
            "",
            "ABCDEF+Helvetica",
            "CoboldRegular",
            "OpenSans-SemiBold",
            "OpenSans-SemiBoldItalic",
            "Myriad-Semibold",
            "FranklinGothic-Demi",
            "Futura Demi Bold",
            "MyriadPro-SemiCn",
            "Black-Chancery",
            "SimSun-ExtB",
            "TheSans-B6SemiBold",
        ] {
            assert!(!font_name_indicates_bold(name), "{name}");
        }
    }

    /// Text on `images` that cannot be decoded, on each of `count` pages.
    fn on_lost_images(count: usize, images: usize) -> (Document, Vec<PageContent>) {
        use lopdf::{dictionary, Dictionary, Stream};
        let mut doc = Document::with_version("1.7");
        let dict = dictionary! {
            "Type" => "XObject", "Subtype" => "Image", "Width" => 9, "Height" => 9,
            "ColorSpace" => "DeviceRGB", "BitsPerComponent" => 8, "Filter" => "DCTDecode"
        };
        let image = |i| {
            let image = doc.add_object(Stream::new(dict.clone(), vec![0; 9]));
            (format!("I{i}"), image.into())
        };
        let names: Dictionary = (0..images).map(image).collect();
        let draw = |i| format!("q 200 0 0 200 0 0 cm /I{i} Do Q ");
        let content =
            (0..images).map(draw).collect::<String>() + "BT /F 12 Tf 10 10 Td (Text) Tj ET";
        let content = doc.add_object(Stream::new(dictionary! {}, content.into_bytes()));
        let font =
            dictionary! { "Type" => "Font", "Subtype" => "Type1", "BaseFont" => "Helvetica" };
        let pages: Vec<_> = (0..count)
            .map(|_| {
                doc.add_object(dictionary! {
                    "Type" => "Page", "MediaBox" => vec![0.into(), 0.into(), 200.into(), 200.into()],
                    "Contents" => content,
                    "Resources" => dictionary! {
                        "Font" => dictionary! { "F" => font.clone() }, "XObject" => names.clone()
                    },
                })
            })
            .collect();
        let pages = crate::content_model::load(&doc, &pages);
        (doc, pages)
    }

    #[test]
    fn pages_after_those_that_took_all_steps_are_not_checked_on_any_number_of_threads() {
        // Each image counts for more than a million steps.
        let (doc, mut pages) = on_lost_images(12, 40);
        pages[11].fields = vec![Bounds::new(20.0, 20.0, 60.0, 60.0)];
        let pages: Vec<&PageContent> = pages.iter().collect();
        for threads in [1, 3, 8] {
            let last_first = (0..pages.len()).rev().collect();
            let found = evaluate_pages(&doc, &pages, last_first, threads, 6 * (41 << 20), None);
            assert_eq!(found.len(), pages.len());
            for (i, page) in found.iter().enumerate() {
                let [(reason, place)] = &page.unchecked[..] else {
                    panic!("page {i}: {} texts", page.unchecked.len());
                };
                let expected = if i < 7 { LOST_BACKGROUND } else { PAST_LIMIT };
                assert_eq!(*reason, expected, "page {i}, {threads} threads");
                assert_eq!(place.page_number, Some(i as u32 + 1));
                let is_unknown = |(_, _, look): &(_, _, Outline)| matches!(look, Outline::Unknown);
                let unknown = page.fields.iter().filter(|field| is_unknown(field));
                assert_eq!(unknown.count(), usize::from(i == 11));
            }
        }
    }
}
