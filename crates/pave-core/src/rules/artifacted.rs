// Copyright 2026 Matias Miranda Noriega (NullPtrError)
// SPDX-License-Identifier: MPL-2.0

//! Artifact checks:
//! - `artifact-text` (quality): text marked as an artifact in the page body
//!   (crop/media box without its margins: 15% at the top and bottom, 10% at the sides), unless
//!   it is inside a described Figure or pages repeat it in the same place.
//! - `artifact-nesting` and `tagged-nesting` (PDF/UA & WCAG).

use crate::collector::IssueCollector;
use crate::content_model::{union, Leaf, LeafKind, Mark, PageContent};
use crate::fasthash::{FastHasher, FastMap};
use crate::models::{Bounds, Occurrence};
use crate::pdf_utils::get_rect;
use crate::structure_model::{ContentRef, Kid, StructureModel};
use std::hash::Hasher;

const CHECK: &str = "artifact-text";
const QUALITY: &[&str] = &["quality"];

/// Strict positive-area rectangle intersection.
fn intersects(a: &Bounds, b: &Bounds) -> bool {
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
const REPEATED_ON: u32 = 3;

/// The box of a page without its margins, where running headers, footers and notes stand.
fn body(page_box: &Bounds) -> Bounds {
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
    stream_local: bool,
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
        let to_stream = leaf.placement.and_then(crate::content_model::invert);
        let to_stream = to_stream.filter(|_| stream_local);
        for (i, rect) in leaf.rects.iter().enumerate() {
            let Some(rect) = rect else { continue };
            let rect = to_stream.map_or(*rect, |m| crate::content_model::map_box(m, *rect));
            let letters = text(leaf, i).any(|t| t.chars().any(char::is_alphabetic));
            if letters && intersects(&rect, &body) {
                found(leaf, &own, i, rect);
            }
        }
    }
}

/// The marks of a leaf that its own content stream sets.
fn own_marks(leaf: &Leaf) -> Vec<&Mark> {
    let stream = leaf.in_form.then(|| leaf.raw.get_str("streamObjectId"));
    let stream = stream.flatten();
    let marks = leaf.marks.iter();
    marks.filter(|m| m.stream.as_deref() == stream).collect()
}

/// The text of one string of a leaf, glyph by glyph.
fn text(leaf: &Leaf, string: usize) -> impl Iterator<Item = &str> {
    let glyphs = leaf.strings.get(string).unwrap_or_default().iter();
    glyphs.filter_map(|g| g.text.as_deref())
}

/// A string and its place on the page, to the nearest unit.
fn text_and_place(leaf: &Leaf, string: usize, rect: &Bounds) -> (u64, [i64; 4]) {
    let mut hasher = FastHasher::default();
    for c in text(leaf, string).flat_map(str::chars) {
        hasher.write_u32(c.into());
    }
    let place = [rect.left, rect.bottom, rect.right, rect.top].map(|n| n.round() as i64);
    (hasher.finish(), place)
}

/// First page reachable among an element's kids in document order.
fn first_page(model: &StructureModel, index: usize) -> Result<Option<u32>, &'static str> {
    model.materialize(index)?;
    let element = &model.elements[index];
    for kid in &element.kids {
        let page = match *kid {
            Kid::Element(child) => first_page(model, child)?,
            Kid::Content(i) => match element.content.get(i) {
                Some(ContentRef::Mcid { page, .. } | ContentRef::Objr { own_page: page, .. }) => {
                    *page
                }
                None => None,
            },
        };
        if page.is_some() {
            return Ok(page);
        }
    }
    Ok(None)
}

pub fn check_artifacted_body_paragraphs(
    model: &StructureModel,
    pages: &[PageContent],
    collector: &mut IssueCollector,
) {
    // Collect Figure elements carrying `/Alt` and `/BBox`, grouped by page.
    let mut figures: FastMap<u32, Vec<Bounds>> = Default::default();
    for index in 0..model.elements.len() {
        if !model.is_reached(index) {
            continue;
        }
        if model.elements[index].mapped != "Figure"
            || model.dict(index).is_none_or(|d| !d.has(b"Alt"))
        {
            continue;
        }
        model.at(index, CHECK);
        match first_page(model, index) {
            Ok(Some(page)) => {
                if let Some(b) = model.attribute(index, b"BBox").and_then(get_rect) {
                    figures
                        .entry(page)
                        .or_default()
                        .push(Bounds::new(b[0], b[1], b[2], b[3]));
                }
            }
            Ok(None) => {}
            Err(message) => {
                collector.terminate(CHECK, message, QUALITY, Occurrence::document(), usize::MAX);
                return;
            }
        }
    }
    if !model.has_root() {
        return;
    }
    for page in pages {
        for (index, leaf) in page.leaves.iter().enumerate().filter(|(_, l)| {
            l.kind == LeafKind::Text
                && l.artifact
                && l.decode_throws.is_some()
                && !l.strings.is_empty()
        }) {
            let own = own_marks(leaf);
            if nested_artifact(&own).is_some() || !own.iter().any(|m| m.tag == "Artifact") {
                continue;
            }
            if let Some(message) = leaf.decode_throws {
                return collector.terminate_in_content(
                    CHECK,
                    message,
                    QUALITY,
                    (page.page_number, index),
                );
            }
        }
    }
    let stream_local = model.hooks.rule_policy().stream_local_geometry;
    let mut repeated: FastMap<_, (u32, u32)> = Default::default();
    for page in pages {
        artifacts_in_body(page, stream_local, |leaf, _, i, rect| {
            let (last, times) = repeated.entry(text_and_place(leaf, i, &rect)).or_default();
            if *last != page.page_number {
                (*last, *times) = (page.page_number, *times + 1);
            }
        });
    }
    if repeated.is_empty() {
        return;
    }
    let every_mark = model.hooks.rule_policy().repeat_findings;
    for page in pages {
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
                    let to_stream = mark
                        .placement
                        .and_then(crate::content_model::invert)
                        .filter(|_| stream_local);
                    for r in leaf.rects.iter().flatten() {
                        *entry = union(
                            *entry,
                            to_stream.map_or(*r, |m| crate::content_model::map_box(m, *r)),
                        );
                    }
                }
            }
        }
        artifacts_in_body(page, stream_local, |leaf, own, i, rect| {
            let container = own.last().and_then(|m| m.seq);
            let container = container.and_then(|s| sequences.get(&s).copied().flatten());
            let in_figure = container.is_some_and(|c| on_page.iter().any(|f| intersects(&c, f)));
            let (_, pages) = repeated[&text_and_place(leaf, i, &rect)];
            let artifacts = own.iter().filter(|m| m.tag == "Artifact").count();
            for _ in 0..if every_mark { artifacts } else { 1 } {
                if in_figure || pages >= REPEATED_ON {
                    collector.record_pass(QUALITY);
                    continue;
                }
                collector.add_issue(
                    "artifact-text/in-body",
                    "Body text is marked as an artifact, so assistive technology skips it",
                    "warning",
                    QUALITY,
                    Occurrence::at(
                        (!leaf.in_form || !stream_local).then_some(page.page_number),
                        leaf.reported(i),
                    ),
                );
            }
        });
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
        let mark = leaves
            .first()
            .and_then(|&l| page.leaves[l].marks.iter().find(|m| m.seq == Some(seq)))?;
        let stream = mark.stream.as_deref();
        let b = crate::structure_model::node_bounds(page, leaves, stream, mark.placement)?;
        Some(
            mark.placement
                .map_or(b, |p| crate::content_model::place(p, b)),
        )
    }
}

/// Checks `artifact-nesting` and `tagged-nesting` across marked-content
/// sequences (ISO 14289-1, 7.1).
pub fn check_artifacts_in_tagged_content(
    model: &StructureModel,
    pages: &[PageContent],
    collector: &mut IssueCollector,
) {
    const STANDARDS: &[&str] = &["pdfua", "wcag"];
    let cutoff = collector.content_cutoff_for("artifact-nesting");
    for page in pages {
        if page.marked.is_empty() {
            continue;
        }
        if cutoff.is_some_and(|cut| (page.page_number, 0) >= cut) {
            continue;
        }
        let mut sequences = SequenceBounds::new(page);
        let reached: Option<Vec<Option<u64>>> = cutoff.map(|_| {
            page.leaves
                .iter()
                .scan(None, |most: &mut Option<u64>, l| {
                    *most = (*most).max(l.marks.iter().filter_map(|m| m.seq).max());
                    Some(*most)
                })
                .collect()
        });
        let mut page_passes: usize = 0;
        for seq in &page.marked {
            let id = seq["seq"].as_u64().unwrap_or(0);
            if let (Some(cut), Some(reached)) = (cutoff, reached.as_deref()) {
                let at = reached.partition_point(|&most| most < Some(id));
                if (page.page_number, at) >= cut {
                    break;
                }
            }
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
