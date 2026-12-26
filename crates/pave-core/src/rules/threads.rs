// Copyright 2026 Matias Miranda Noriega (NullPtrError)
// SPDX-License-Identifier: MPL-2.0

//! `article-thread` (ISO 14289-1, 7.12; Matterhorn 22-001): a thread leads readers through the
//! parts of an article, and has to do so in the logical order. The tags have that order too. If the
//! two contradict each other, a person has to say which one is wrong.

use crate::collector::IssueCollector;
use crate::content_model::{LeafKind, PageContent};
use crate::context::ValidationContext;
use crate::fasthash::{FastMap, FastSet};
use crate::models::{quoted, Bounds, Occurrence};
use crate::pdf_utils::*;
use crate::rules::lists::start_of_text;
use crate::rules::reading_order::each_sequence;
use crate::structure_model::StructureModel;
use lopdf::{Dictionary, Object, ObjectId};

/// How many beads are read, and how many texts are compared with their boxes.
const BEADS: usize = 10_000;
const TEXTS: usize = 20_000_000;

/// The place of a text on its page, and in the order of the tags.
struct Text {
    x: f64,
    y: f64,
    order: usize,
    element: usize,
}

/// One part of a thread: a box on a page.
struct Bead {
    page: usize,
    bounds: Bounds,
}

pub fn check_threads(
    ctx: &ValidationContext,
    model: &StructureModel,
    pages: &[PageContent],
    collector: &mut IssueCollector,
) {
    let doc = ctx.doc;
    let threads = get_dict_entry(doc, ctx.catalog, b"Threads").and_then(|t| get_array(doc, t));
    let threads = threads.into_iter().flatten().take(BEADS);
    let numbers = pages.iter().map(|page| page.page_number).zip(0..);
    let numbers: FastMap<u32, usize> = numbers.collect();
    let indices = ctx.pages.iter();
    let indices: FastMap<ObjectId, usize> = indices
        .filter_map(|(number, id)| Some((*id, *numbers.get(number)?)))
        .collect();
    let mut left = BEADS;
    let threads: Vec<(&Dictionary, Vec<Bead>)> = threads
        .filter_map(|thread| get_dict(doc, thread))
        .map(|thread| (thread, beads(ctx, thread, &indices, &mut left)))
        .collect();
    let texts = texts(model, pages, &threads);

    let standards: &[&str] = if ctx.part == 1 {
        &["pdfua"]
    } else {
        &["quality"]
    };
    let mut left = TEXTS;
    for (index, (thread, beads)) in threads.iter().enumerate() {
        let places = beads.iter().filter_map(|bead| {
            let texts = texts.get(&bead.page)?;
            left = left.checked_sub(texts.len())?;
            Some((bead, middle_of(texts, &bead.bounds)?))
        });
        let places: Vec<(&Bead, &Text)> = places.collect();
        let mut steps = places.array_windows::<2>();
        let back = steps.find(|[(_, from), (_, to)]| to.order < from.order);
        let Some([(_, from), (bead, to)]) = back else {
            collector.record_passes_of("article-thread", standards, usize::from(places.len() > 1));
            continue;
        };
        let about = get_dict_entry(doc, thread, b"I").and_then(|about| get_dict(doc, about));
        let title = about.and_then(|about| get_str(get_dict_entry(doc, about, b"Title")?));
        let title = match title.filter(|title| !title.trim().is_empty()) {
            Some(title) => quoted(&title),
            None => (index + 1).to_string(),
        };
        let start = |text: &Text| quoted(start_of_text(model, text.element, pages, 40).trim());
        let context = format!(
            "Thread {title} goes from {} back to {}",
            start(from),
            start(to)
        );
        let place = Occurrence::at(Some(pages[bead.page].page_number), Some(bead.bounds));
        collector.add_issue(
            "article-thread/other-order",
            "Thread of an article has another order than the tags; a person has to check which one is right",
            "warning",
            standards,
            place.in_element(to.element).about(context),
        );
    }
}

/// The parts of a thread in its order (ISO 32000-1, 12.4.3). The last one leads to the first.
fn beads(
    ctx: &ValidationContext,
    thread: &Dictionary,
    pages: &FastMap<ObjectId, usize>,
    left: &mut usize,
) -> Vec<Bead> {
    let doc = ctx.doc;
    let mut beads = Vec::new();
    let mut seen: FastSet<*const Dictionary> = Default::default();
    let mut next: Option<&Object> = thread.get_opt(b"F");
    while let Some(bead) = next.and_then(|bead| get_dict(doc, bead)) {
        if *left == 0 || !seen.insert(bead) {
            break;
        }
        *left -= 1;
        next = bead.get_opt(b"N");
        let page = get_reference(bead, b"P").and_then(|page| pages.get(&page));
        let bounds = get_dict_entry(doc, bead, b"R").and_then(|r| get_rect_resolved(doc, r));
        if let (Some(&page), Some(r)) = (page, bounds) {
            let bounds = Bounds::new(r[0], r[1], r[2], r[3]).in_order();
            beads.push(Bead { page, bounds });
        }
    }
    beads
}

/// The texts of the pages that threads lead through, in the order of the tags.
fn texts(
    model: &StructureModel,
    pages: &[PageContent],
    threads: &[(&Dictionary, Vec<Bead>)],
) -> FastMap<usize, Vec<Text>> {
    let beads = threads.iter().filter(|(_, beads)| beads.len() > 1);
    let beads = beads.flat_map(|(_, beads)| beads);
    let mut texts: FastMap<usize, Vec<Text>> = beads.map(|bead| (bead.page, Vec::new())).collect();
    if texts.is_empty() {
        return texts;
    }
    let mut order = 0;
    each_sequence(model, pages, |number, leaves, element| {
        order += 1;
        let Some(texts) = texts.get_mut(&number) else {
            return;
        };
        let leaves = leaves.iter().map(|&leaf| &pages[number].leaves[leaf]);
        let leaves = leaves.filter(|leaf| leaf.kind == LeafKind::Text && !leaf.artifact);
        for bounds in leaves.flat_map(|leaf| (0..leaf.string_count()).map(|i| leaf.bounds(i))) {
            texts.extend(bounds.map(|b| Text {
                x: (b.left + b.right) / 2.0,
                y: (b.bottom + b.top) / 2.0,
                order,
                element,
            }));
        }
    });
    texts
}

/// The text in the middle of those that are in `bounds`, by the order of the tags. A box can have
/// a line of its neighbour, or a page number.
fn middle_of<'t>(texts: &'t [Text], bounds: &Bounds) -> Option<&'t Text> {
    let is_inside = |text: &&Text| {
        (bounds.left..=bounds.right).contains(&text.x)
            && (bounds.bottom..=bounds.top).contains(&text.y)
    };
    let count = texts.iter().filter(is_inside).count();
    texts.iter().filter(is_inside).nth(count / 2)
}
