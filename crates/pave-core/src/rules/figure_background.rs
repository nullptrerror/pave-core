// Copyright 2026 Matias Miranda Noriega (NullPtrError)
// SPDX-License-Identifier: MPL-2.0

//! A Figure that may be the background of a paragraph. Colour can carry meaning,
//! so even with clear geometry this is a question for the author.

use super::artifacted::{intersects, text};
use super::readable::is_shown;
use super::text_runs::neighbours;
use crate::collector::IssueCollector;
use crate::content_model::{union, Leaf, LeafKind, PageContent};
use crate::models::{Bounds, Occurrence};
use crate::structure_model::{ContentRef, StructureModel};

pub(crate) fn check_figure_backgrounds(
    model: &StructureModel,
    pages: &[PageContent],
    collector: &mut IssueCollector,
) {
    if !model.elements.iter().any(|e| e.mapped == "Figure") {
        return;
    }
    for page in pages {
        if let Some((figure, panel)) = background(model, page) {
            collector.add_issue(
                "figure-background/paragraph",
                "Check whether this Figure is only a background",
                "warning",
                &["quality"],
                Occurrence::at(Some(page.page_number), Some(panel)).in_element(figure)
                    .about("A solid rectangle is tagged as a Figure. A separate paragraph is painted over it.".to_owned()),
            );
        }
    }
}

/// Require one simple, directly tagged sequence. In particular, a Figure with
/// labels of its own or a paragraph continued elsewhere is outside this check.
fn owner(model: &StructureModel, page: &PageContent, at: usize, role: &str) -> Option<usize> {
    let leaf = page.leaves.get(at)?;
    let [mark] = leaf.marks.as_ref() else {
        return None;
    };
    let id = mark.owner.as_deref()?;
    let index = model.index_of(id)?;
    let element = &model.elements[index];
    let [ContentRef::Mcid {
        page: Some(number),
        stream: None,
        mcid,
        ..
    }] = element.content.as_slice()
    else {
        return None;
    };
    let sequence = page.sequences.get(&(None, *mcid))?;
    (element.mapped == role
        && element.children.is_empty()
        && element.listings == 1
        && *number == page.page_number
        && mark.mcid == Some(*mcid)
        && sequence.first() == Some(&at)
        && (role != "Figure" || sequence.len() == 1)
        && model.owner_attached(id)
        && mark.actual_text.is_none()
        && model.text_entry(index, b"ActualText").is_none())
    .then_some(index)
}

fn plain(leaf: &Leaf) -> bool {
    is_shown(leaf)
        && !leaf.artifact
        && !leaf.in_form
        && leaf.text_clip == 0
        && leaf.clip_shapes().is_empty()
        && !leaf.raw.is_true("ownSoftMask")
        && !leaf.raw.is_true("lostFill")
        && leaf.raw.get_f64("fillAlpha").unwrap_or(1.0) >= 1.0
        && leaf.raw.is_null("fillPattern")
        && leaf.raw.get_rect("clipBounds").is_none_or(|[l, b, r, t]| {
            leaf.union()
                .is_some_and(|area| inside(Bounds::new(l, b, r, t), area.in_order()))
        })
        && leaf
            .raw
            .get_str("blendModeName")
            .is_none_or(|m| matches!(m, "Normal" | "Compatible"))
}

fn inside(area: Bounds, item: Bounds) -> bool {
    item.is_finite()
        && area.left <= item.left
        && area.bottom <= item.bottom
        && area.right >= item.right
        && area.top >= item.top
}

fn background(model: &StructureModel, page: &PageContent) -> Option<(usize, Bounds)> {
    // A second graphic or an annotation could be part of a chart, map or form.
    let mut graphics = page
        .leaves
        .iter()
        .enumerate()
        .filter(|(_, leaf)| leaf.kind != LeafKind::Text);
    let (at, shape) = graphics.next()?;
    if shape.kind != LeafKind::Path
        || shape.points > 0
        || graphics.next().is_some()
        || page.rotation != 0
        || !page.unread.is_empty()
        || !page.content_defects.is_empty()
        || !page.appearances.is_empty()
        || page.lacks_appearances
        || page.lacks_fields
        || !page.fields.is_empty()
        || !plain(shape)
    {
        return None;
    }
    let figure = owner(model, page, at, "Figure")?;
    let paragraph = owner(model, page, at + 1, "P")?;
    let parent = model.elements[figure].parent;
    if parent != model.elements[paragraph].parent
        || parent.is_some_and(|p| {
            !matches!(
                model.elements[p].mapped.as_str(),
                "Document" | "Part" | "Sect" | "Div" | "Art"
            )
        })
    {
        return None;
    }
    let (panel, colour) = crate::render::solid_rectangle(shape)?;
    // White on an otherwise blank page, or text the same colour as the
    // panel, is not evidence of a visible background and visible prose.
    if colour == [1.0; 3] || !inside(page.crop_box.or(page.media_box)?.in_order(), panel) {
        return None;
    }
    let mark = page.leaves[at + 1].mcid_mark()?;
    let sequence = mark.seq?;
    let mut line: Option<Bounds> = None;
    let mut lines = 0;
    let mut letters = 0;
    for (i, leaf) in page.leaves.iter().enumerate() {
        if i == at {
            continue;
        }
        if leaf.mcid_mark().and_then(|m| m.mcid) != mark.mcid {
            if intersects(&panel, &leaf.union()?) {
                return None;
            }
            continue;
        }
        if leaf.mcid_mark()?.seq? != sequence
            || !plain(leaf)
            || leaf.raw.get_i64("renderMode").unwrap_or(0) != 0
            || leaf.raw.get_rgb("fillColor")? == colour
        {
            return None;
        }
        for string in 0..leaf.string_count() {
            let next = leaf.bounds(string)?.in_order();
            if !inside(panel, next) || next.height() == 0.0 {
                return None;
            }
            // Look for wrapped prose, not isolated labels or widely separated columns.
            if let Some(last) = line {
                if neighbours(&last, &next).is_none() {
                    let h = last.height();
                    let step = last.bottom - next.bottom;
                    if last.width() < panel.width() / 2.0
                        || (last.left - next.left).abs() > h
                        || !(0.8 * h..=2.0 * h).contains(&step)
                    {
                        return None;
                    }
                    lines += 1;
                    line = None;
                }
            }
            line = union(line, next);
            letters += text(leaf, string)
                .flat_map(str::chars)
                .filter(|c| c.is_alphabetic())
                .count();
        }
    }
    (lines >= 1 && letters >= 40 && line?.width() >= panel.width() / 3.0).then_some((figure, panel))
}
