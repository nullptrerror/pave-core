// Copyright 2026 Matias Miranda Noriega (NullPtrError)
// SPDX-License-Identifier: MPL-2.0

//! Artifact checks:
//! - `artifact-text` (quality): text marked as an artifact in the page body
//!   (crop/media box without its margins: 15% at the top and bottom, 10% at the sides), unless
//!   it is inside a described Figure, pages repeat it in the same place, or it repeats a tagged
//!   text of a page before, as the header of a table does. Also a one-page notice
//!   whose only sentence is marked as a layout artifact below the first line.
//! - `artifact-nesting` and `tagged-nesting` (PDF/UA).

use crate::collector::IssueCollector;
use crate::content_model::{union, Leaf, LeafKind, Mark, PageContent};
use crate::fasthash::{FastHasher, FastMap, FastSet};
use crate::models::{Bounds, Occurrence};
use crate::pdf_utils::get_rect;
use crate::rules::text_runs::TextRun;
use crate::structure_model::StructureModel;
use std::hash::Hasher;

const QUALITY: &[&str] = &["quality"];

/// Strict positive-area rectangle intersection.
pub(super) fn intersects(a: &Bounds, b: &Bounds) -> bool {
    let (al, ar, ab, at) = (
        a.left.min(a.right),
        a.left.max(a.right),
        a.bottom.min(a.top),
        a.bottom.max(a.top),
    );
    let (bl, br, bb, bt) = (
        b.left.min(b.right),
        b.left.max(b.right),
        b.bottom.min(b.top),
        b.bottom.max(b.top),
    );
    ar > bl && al < br && at > bb && ab < bt
}

/// Text in the same place on this many pages belongs to the design of the pages.
pub(super) const REPEATED_ON: u32 = 3;

/// The box of a page without its margins, where running headers, footers and notes stand.
pub(super) fn body(page_box: &Bounds) -> Bounds {
    let (side, end) = (page_box.width() * 0.1, page_box.height() * 0.15);
    Bounds::new(
        page_box.left.min(page_box.right) + side,
        page_box.bottom.min(page_box.top) + end,
        page_box.left.max(page_box.right) - side,
        page_box.bottom.max(page_box.top) - end,
    )
}

/// Calls `found` with each string of a page's body that has letters and is marked as an
/// artifact by its own content stream: its text leaf, the marks of that stream, the number of
/// the string in the leaf, and its box.
fn artifacts_in_body<'p>(
    page: &'p PageContent,
    mut found: impl FnMut(&'p Leaf, &[&'p Mark], usize, Bounds),
) {
    let Some(body) = page.crop_box.or(page.media_box).map(|b| body(&b)) else {
        return;
    };
    let leaves = page.leaves.iter();
    for leaf in leaves.filter(|l| l.kind == LeafKind::Text && l.artifact) {
        let own = own_marks(leaf);
        if nested_artifact(&own).is_some() || !own.iter().any(|m| m.tag == "Artifact") {
            continue;
        }
        for (i, rect) in leaf.rects.iter().enumerate() {
            let Some(rect) = rect else { continue };
            let letters = text(leaf, i).any(|t| t.chars().any(char::is_alphabetic));
            if letters && intersects(rect, &body) {
                found(leaf, &own, i, *rect);
            }
        }
    }
}

/// The marks of a leaf that its own content stream sets.
fn own_marks(leaf: &Leaf) -> Vec<&Mark> {
    let stream = leaf.in_form.then(|| leaf.raw.get_str("streamObjectId"));
    let stream = stream.flatten();
    let marks = leaf.marks.iter().map(|m| &**m);
    marks.filter(|m| m.stream.as_deref() == stream).collect()
}

/// The text of one string of a leaf, glyph by glyph.
pub(super) fn text(leaf: &Leaf, string: usize) -> impl Iterator<Item = &str> + Clone {
    let glyphs = leaf.strings.get(string).unwrap_or_default().iter();
    glyphs.filter_map(|g| g.text.as_deref())
}

/// A string and its place on the page, to the nearest unit.
pub(super) fn text_and_place(leaf: &Leaf, string: usize, rect: &Bounds) -> (u64, [i64; 4]) {
    let mut hasher = FastHasher::default();
    for c in text(leaf, string).flat_map(str::chars) {
        hasher.write_u32(c.into());
    }
    let place = [rect.left, rect.bottom, rect.right, rect.top].map(|n| n.round() as i64);
    (hasher.finish(), place)
}

/// The header of a table is on one of so many pages before. If more pages repeat it, they do so in
/// the same place.
const PAGES_BEFORE: usize = 3;

/// How a page can repeat the header of a table: at its place across the page, or in another column
/// of the page if it has a tag for header cells.
#[derive(PartialEq, Eq, Hash)]
enum Header {
    At(u64, i64, i64),
    Cell(u64),
}

/// The tagged strings of a page that others can repeat as the header of a table.
fn headers(model: &StructureModel, page: &PageContent) -> FastSet<Header> {
    let mut found: FastSet<Header> = Default::default();
    // Leaves with the same marks follow each other.
    let mut last = (std::ptr::null(), None);
    let texts = page.leaves.iter().filter(|l| l.kind == LeafKind::Text);
    for leaf in texts.filter(|l| !l.artifact) {
        if last.0 != leaf.marks.as_ptr() {
            let owner = leaf.marks.iter().rev().find_map(|m| m.owner.as_deref());
            let is_cell = |o| model.owner_attached(o) && model.owner_chain_role(o, "TH");
            last = (leaf.marks.as_ptr(), owner.map(is_cell));
        }
        let Some(is_cell) = last.1 else { continue };
        for (i, rect) in leaf.rects.iter().enumerate() {
            let Some(rect) = rect else { continue };
            let (string, [left, _, right, _]) = text_and_place(leaf, i, rect);
            found.insert(Header::At(string, left, right));
            if is_cell {
                found.insert(Header::Cell(string));
            }
        }
    }
    found
}

/// A one-page notice can finish before the page body begins. Look only for
/// the much narrower case where the reader gets the first line but would
/// miss all the prose below it. The general margin exclusion still applies.
fn sentence_below_title(
    model: &StructureModel,
    pages: &[PageContent],
    figures: &FastMap<u32, Vec<Bounds>>,
) -> Option<Occurrence> {
    let [page] = pages else { return None };
    let area = page.crop_box.or(page.media_box)?.in_order();
    if area.width() >= area.height()
        || page.rotation != 0
        // An empty sequence can supply the same sentence through ActualText.
        || page.marked.len() != 2
        || !page.unread.is_empty()
        || !page.content_defects.is_empty()
        || !page.appearances.is_empty()
        || !page.fields.is_empty()
        || page.lacks_fields
        || page.lacks_appearances
    {
        return None;
    }
    let first = page.leaves.iter().position(|leaf| leaf.artifact)?;
    let (tagged, skipped) = page.leaves.split_at(first);
    let [tag] = tagged.first()?.marks.as_ref() else {
        return None;
    };
    let [artifact] = skipped.first()?.marks.as_ref() else {
        return None;
    };
    // An explicit watermark, background or pagination mark has its own purpose.
    if artifact.tag != "Artifact"
        || artifact.kind.as_deref() != Some("Layout")
        || artifact.subtype.is_some()
        || artifact.mcid.is_some()
    {
        return None;
    }
    let owner = tag.owner.as_deref()?;
    let element = &model.elements[model.index_of(owner)?];
    if !matches!(element.mapped.as_str(), "P" | "H" | "H1" | "Title")
        || !model.owner_attached(owner)
        || model.owner_chain_has(owner, b"ActualText")
        || model.owner_chain_has(owner, b"Alt")
    {
        return None;
    }

    let mut title = single_line(page.page_number, tagged)?;
    let mut sentence = single_line(page.page_number, skipped)?;
    let heading = title.complete_text()?;
    let prose = sentence.complete_text()?;
    fn letters_and_digits(s: &str) -> impl Iterator<Item = char> + '_ {
        s.chars()
            .filter(|c| c.is_alphanumeric())
            .flat_map(char::to_lowercase)
    }
    if !heading.contains(char::is_alphabetic)
        || super::paragraphs::looks_like_prose(heading)
        || !super::paragraphs::looks_like_prose(prose)
        || letters_and_digits(heading).eq(letters_and_digits(prose))
    {
        return None;
    }
    let above = title.take(page.page_number)?.bounds?;
    let place = sentence.take(page.page_number)?;
    let below = place.bounds?;
    if figures
        .get(&page.page_number)
        .is_some_and(|boxes| boxes.iter().any(|f| intersects(&below, f)))
    {
        return None;
    }
    let inner = body(&area);
    let h = below.height();
    // Both lines are in the top margin. Allow one line of space below
    // the title, with the same relative size contrast as running_headers.
    const TITLE_RATIO: f64 = 1.4;
    (below.bottom >= inner.top
        && above.top <= area.top
        && below.left >= inner.left
        && below.right <= inner.right
        && (above.left - below.left).abs() <= h
        && (0.0..=above.height()).contains(&(above.bottom - below.top))
        && above.height() >= TITLE_RATIO * h
        && below.width() > above.width())
    .then_some(place)
}

/// Exactly one visible line in one marked-content sequence, without any
/// other graphics or text, even if a producer draws it one letter at a time.
fn single_line(page: u32, leaves: &[Leaf]) -> Option<TextRun> {
    let seq = leaves.first()?.marks.first()?.seq?;
    let mut run = TextRun::default();
    for leaf in leaves {
        let [mark] = leaf.marks.as_ref() else {
            return None;
        };
        if mark.seq? != seq
            || mark.actual_text.is_some()
            || mark.alt.is_some()
            || leaf.kind != LeafKind::Text
            || !super::readable::plain_fill(leaf)
            || leaf.raw.get_i64("renderMode").unwrap_or(0) != 0
            || leaf.raw.get_rgb("fillColor")? == [1.0; 3]
            || leaf.raw.get_rect("clipBounds").is_some()
        {
            return None;
        }
        for string in 0..leaf.string_count() {
            let rect = leaf.bounds(string)?;
            if !rect.is_finite() || rect.height() == 0.0 || run.add(page, leaf, string).is_some() {
                return None;
            }
        }
    }
    Some(run)
}

pub fn check_artifacted_body_paragraphs(
    model: &StructureModel,
    pages: &[PageContent],
    collector: &mut IssueCollector,
) {
    // Collect Figure elements carrying `/Alt` and `/BBox`, grouped by page.
    let mut figures: FastMap<u32, Vec<Bounds>> = Default::default();
    for index in 0..model.elements.len() {
        if model.elements[index].mapped != "Figure"
            || model.dict(index).is_none_or(|d| !d.has(b"Alt"))
        {
            continue;
        }
        let Some(page) = model.first_page(index) else {
            continue;
        };
        if let Some(b) = model.attribute(index, b"BBox").and_then(get_rect) {
            let bounds = Bounds::new(b[0], b[1], b[2], b[3]);
            figures.entry(page).or_default().push(bounds);
        }
    }
    if !model.has_root() {
        return;
    }
    if let Some(sentence) = sentence_below_title(model, pages, &figures) {
        collector.add_issue(
            "artifact-text/only-sentence",
            "Check whether the sentence marked as an artifact belongs in the reading order",
            "warning",
            QUALITY,
            sentence,
        );
    }
    let mut repeated: FastMap<_, (u32, u32)> = Default::default();
    for page in pages {
        artifacts_in_body(page, |leaf, _, i, rect| {
            let (last, times) = repeated.entry(text_and_place(leaf, i, &rect)).or_default();
            if *last != page.page_number {
                (*last, *times) = (page.page_number, *times + 1);
            }
        });
    }
    if repeated.is_empty() {
        return;
    }
    // The header of a table is tagged where the table starts, and other pages repeat it before
    // anything else. After another text, a line with the same words is a row that is not tagged.
    let mut other_on = None;
    let mut finish = |line: Occurrence, is_header: Option<bool>, collector: &mut IssueCollector| {
        if is_header == Some(true) && other_on != line.page_number {
            collector.record_pass(QUALITY);
            return;
        }
        other_on = line.page_number;
        collector.add_issue(
            "artifact-text/in-body",
            "Body text is marked as an artifact, so assistive technology skips it",
            "warning",
            QUALITY,
            line,
        );
    };
    let mut tagged: FastMap<u32, FastSet<Header>> = Default::default();
    for (at, page) in pages.iter().enumerate() {
        let mut run = TextRun::default();
        // Whether each word of the line so far is one of a header.
        let mut line: Option<bool> = None;
        let on_page = figures
            .get(&page.page_number)
            .map(Vec::as_slice)
            .unwrap_or_default();
        let mut sequences: FastMap<u64, Option<Bounds>> = Default::default();
        if !on_page.is_empty() {
            for leaf in &page.leaves {
                if !leaf.artifact
                    || leaf.kind == LeafKind::Form
                    || (leaf.kind == LeafKind::Path && !leaf.in_form)
                {
                    continue;
                }
                for mark in leaf.marks.iter() {
                    let Some(seq) = mark.seq else { continue };
                    let entry = sequences.entry(seq).or_default();
                    for r in leaf.rects.iter().flatten() {
                        *entry = union(*entry, *r);
                    }
                }
            }
        }
        artifacts_in_body(page, |leaf, own, i, rect| {
            let container = own.last().and_then(|m| m.seq);
            let container = container.and_then(|s| sequences.get(&s).copied().flatten());
            let in_figure = container.is_some_and(|c| on_page.iter().any(|f| intersects(&c, f)));
            let (string, [left, bottom, right, top]) = text_and_place(leaf, i, &rect);
            let (_, times) = repeated[&(string, [left, bottom, right, top])];
            if in_figure || times >= REPEATED_ON {
                collector.record_pass(QUALITY);
                return;
            }
            // A letter or two can be in the same column by chance.
            let is_word = text(leaf, i).flat_map(str::chars).nth(2).is_some();
            let is_header = is_word.then(|| {
                let keys = [Header::At(string, left, right), Header::Cell(string)];
                let mut before = pages[..at].iter().rev().take(PAGES_BEFORE);
                before.any(|page| {
                    let tagged = tagged.entry(page.page_number);
                    let tagged = tagged.or_insert_with(|| headers(model, page));
                    keys.iter().any(|key| tagged.contains(key))
                })
            });
            if let Some(place) = run.add(page.page_number, leaf, i) {
                finish(place, line.take(), collector);
            }
            line = match (line, is_header) {
                (Some(before), Some(own)) => Some(before && own),
                (before, own) => before.or(own),
            };
        });
        if let Some(place) = run.take(page.page_number) {
            finish(place, line, collector);
        }
    }
}

/// Returns the outermost Artifact mark when enclosed inside a tagged (MCID) sequence.
fn nested_artifact<'m>(marks: &[&'m Mark]) -> Option<&'m Mark> {
    let k = marks.iter().position(|m| m.tag == "Artifact")?;
    marks[..k]
        .iter()
        .any(|m| m.mcid.is_some())
        .then(|| marks[k])
}

/// Where the marked-content sequences of a page are.
pub(super) struct SequenceBounds<'a> {
    page: &'a PageContent,
    /// For each sequence, its leaves. Most pages need none.
    leaves: Option<FastMap<u64, Vec<usize>>>,
}

impl<'a> SequenceBounds<'a> {
    pub(super) fn new(page: &'a PageContent) -> Self {
        Self { page, leaves: None }
    }

    pub(super) fn of(&mut self, seq: u64) -> Option<Bounds> {
        let page = self.page;
        let by_seq = self.leaves.get_or_insert_with(|| {
            let mut by_seq: FastMap<u64, Vec<usize>> = Default::default();
            for (l, leaf) in page.leaves.iter().enumerate() {
                for s in leaf.marks.iter().filter_map(|m| m.seq) {
                    let list = by_seq.entry(s).or_default();
                    if list.last() != Some(&l) {
                        list.push(l);
                    }
                }
            }
            by_seq
        });
        let leaves: &[usize] = by_seq.get(&seq).map_or(&[], Vec::as_slice);
        page.bounds_of(leaves.iter().copied())
    }
}

/// Checks `artifact-nesting` and `tagged-nesting` across marked-content
/// sequences (ISO 14289-1, 7.1).
pub fn check_artifacts_in_tagged_content(
    model: &StructureModel,
    pages: &[PageContent],
    collector: &mut IssueCollector,
) {
    const STANDARDS: &[&str] = &["pdfua"];
    for page in pages {
        if page.marked.is_empty() {
            continue;
        }
        let mut sequences = SequenceBounds::new(page);
        let mut page_passes: usize = 0;
        for seq in &page.marked {
            let id = seq["seq"].as_u64().unwrap_or(0);
            let attached =
                |o: &serde_json::Value| o.as_str().is_some_and(|o| model.owner_attached(o));
            let tagged = !seq["mcid"].is_null() && attached(&seq["ownerId"]);
            if seq["tag"] == "Artifact" {
                if tagged
                    || seq["taggedOwners"]
                        .as_array()
                        .is_some_and(|o| o.iter().any(attached))
                {
                    collector.add_issue(
                        "artifact-nesting/inside-tagged",
                        "Artifact sits inside tagged content",
                        "failed",
                        STANDARDS,
                        Occurrence::at(Some(page.page_number), sequences.of(id)),
                    );
                } else {
                    page_passes += 1;
                }
            }
            if tagged {
                if seq["inArtifact"] == true {
                    collector.add_issue(
                        "tagged-nesting/inside-artifact",
                        "Tagged content sits inside an artifact",
                        "failed",
                        STANDARDS,
                        Occurrence::at(Some(page.page_number), sequences.of(id)),
                    );
                } else {
                    page_passes += 1;
                }
            }
        }
        collector.record_passes(STANDARDS, page_passes);
    }
}
