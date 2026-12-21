// Copyright 2026 Matias Miranda Noriega (NullPtrError)
// SPDX-License-Identifier: MPL-2.0

//! Artifact checks:
//! - `ArtifactedBodyParagraphs` (quality): text marked as an artifact in the page body
//!   (crop/media box excluding top and bottom 15% margins), unless inside a described Figure.
//! - `NoArtifactInTaggedContent` and `NoTaggedContentInArtifact` (PDF/UA & WCAG).

use crate::collector::IssueCollector;
use crate::content_model::{union, LeafKind, PageContent};
use crate::fasthash::FastMap;
use crate::models::{Bounds, Occurrence};
use crate::pdf_utils::get_rect;
use crate::structure_model::{ContentRef, Kid, StructureModel};

const CHECK: &str = "ArtifactedBodyParagraphs";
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
        if model.visits(index) == 0 {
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
            let stream = if leaf.in_form {
                leaf.raw.get_str("streamObjectId")
            } else {
                None
            };
            let own: Vec<&crate::content_model::Mark> = leaf
                .marks
                .iter()
                .filter(|m| m.stream.as_deref() == stream)
                .collect();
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
    for page in pages {
        let Some(page_box) = page.crop_box.or(page.media_box) else {
            continue;
        };
        let margin = page_box.height() * 0.15;
        let body = Bounds::new(
            page_box.left.min(page_box.right),
            page_box.bottom.min(page_box.top) + margin,
            page_box.left.max(page_box.right),
            page_box.bottom.max(page_box.top) - margin,
        );
        let on_page = figures
            .get(&page.page_number)
            .map(Vec::as_slice)
            .unwrap_or_default();
        if !page
            .leaves
            .iter()
            .any(|l| l.kind == LeafKind::Text && l.artifact)
        {
            continue;
        }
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
        for leaf in page
            .leaves
            .iter()
            .filter(|l| l.kind == LeafKind::Text && l.artifact)
        {
            let stream = if leaf.in_form {
                leaf.raw.get_str("streamObjectId")
            } else {
                None
            };
            let own: Vec<&crate::content_model::Mark> = leaf
                .marks
                .iter()
                .filter(|m| m.stream.as_deref() == stream)
                .collect();
            if nested_artifact(&own).is_some() {
                continue;
            }
            let to_stream = leaf
                .placement
                .and_then(crate::content_model::invert)
                .filter(|_| stream_local);
            let container = own
                .last()
                .and_then(|m| m.seq)
                .and_then(|s| sequences.get(&s).copied().flatten());
            for _ in own.iter().filter(|m| m.tag == "Artifact") {
                for (i, rect) in leaf.rects.iter().enumerate() {
                    let Some(rect) = rect else { continue };
                    let rect = to_stream.map_or(*rect, |m| crate::content_model::map_box(m, *rect));
                    let letters = leaf
                        .strings
                        .get(i)
                        .unwrap_or_default()
                        .iter()
                        .filter_map(|g| g.text.as_deref())
                        .any(|t| t.chars().any(char::is_alphabetic));
                    if !letters || !intersects(&rect, &body) {
                        continue;
                    }
                    if container.is_some_and(|c| on_page.iter().any(|f| intersects(&c, f))) {
                        collector.record_pass(QUALITY);
                    } else {
                        collector.add_issue(
                            "ArtifactedBodyParagraphs-ContainsTextTaggedArtifact",
                            "The page body contains marked content that contains text and is tagged as an artifact.",
                            "warning",
                            QUALITY,
                            Occurrence::at(
                                (!leaf.in_form || !stream_local).then_some(page.page_number),
                                leaf.reported(i),
                            ),
                        );
                    }
                }
            }
        }
    }
}

/// Returns the outermost Artifact mark when enclosed inside a tagged (MCID) sequence.
fn nested_artifact<'m>(
    marks: &[&'m crate::content_model::Mark],
) -> Option<&'m crate::content_model::Mark> {
    let k = marks.iter().position(|m| m.tag == "Artifact")?;
    marks[..k]
        .iter()
        .any(|m| m.mcid.is_some())
        .then(|| marks[k])
}

/// Checks `NoArtifactInTaggedContent` and `NoTaggedContentInArtifact` across marked-content
/// sequences (ISO 14289-1, 7.1).
pub fn check_artifacts_in_tagged_content(
    model: &StructureModel,
    pages: &[PageContent],
    collector: &mut IssueCollector,
) {
    const STANDARDS: &[&str] = &["pdfua", "wcag"];
    let cutoff = collector.content_cutoff_for("NoArtifactInTaggedContent");
    for page in pages {
        if page.marked.is_empty() {
            continue;
        }
        if cutoff.is_some_and(|cut| (page.page_number, 0) >= cut) {
            continue;
        }
        let mut by_seq: Option<FastMap<u64, Vec<usize>>> = None;
        let mut bounds = |seq: u64| -> Option<Bounds> {
            let by_seq = by_seq.get_or_insert_with(|| {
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
            let b = crate::structure_model::node_bounds(
                page,
                leaves,
                mark.stream.as_deref(),
                mark.placement,
            )?;
            Some(
                mark.placement
                    .map_or(b, |p| crate::content_model::place(p, b)),
            )
        };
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
                        "NoArtifactInTaggedContent-ArtifactInTaggedContent",
                        "Artifact present inside tagged content",
                        "failed",
                        STANDARDS,
                        Occurrence::at(Some(page.page_number), bounds(id)),
                    );
                } else {
                    page_passes += 1;
                }
            }
            if tagged {
                if seq["inArtifact"] == true {
                    collector.add_issue(
                        "NoTaggedContentInArtifact-TaggedContentInArtifact",
                        "Tagged content present inside an artifact",
                        "failed",
                        STANDARDS,
                        Occurrence::at(Some(page.page_number), bounds(id)),
                    );
                } else {
                    page_passes += 1;
                }
            }
        }
        collector.record_passes(STANDARDS, page_passes);
    }
}
