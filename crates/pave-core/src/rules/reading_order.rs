// Copyright 2026 Matias Miranda Noriega (NullPtrError)
// SPDX-License-Identifier: MPL-2.0

//! `reading-order` (ISO 14289-1, 7.2; WCAG 2.2, 1.3.2): a screen reader reads the texts of a page in
//! the order of their tags. If that mostly leads up the page, it is likely to be wrong. Columns,
//! margins and boxes give a page more than one good order, so this only asks for a look.

use crate::collector::IssueCollector;
use crate::content_model::{union, LeafKind, PageContent};
use crate::fasthash::{FastMap, FastSet};
use crate::models::{quoted, Bounds, Occurrence};
use crate::rules::artifacted::text;
use crate::rules::lists::start_of_text;
use crate::structure_model::{ContentRef, Element, Kid, StructureModel};

const WCAG: &[&str] = &["wcag"];
/// How many steps have to go up. One is common: a footer can come first.
const LEAST: usize = 2;
/// How many blocks before a block are looked at for the one that is above or below it.
const BEFORE: usize = 8;

/// The text that one paragraph, heading or the like has in one place of a page.
struct Block {
    element: usize,
    /// As a reader sees the page, which can be turned
    bounds: Bounds,
    last_line: Bounds,
    /// In the space of the page
    place: Bounds,
}

/// The way from one block to a later one that is above or below it.
#[derive(Clone, Copy, PartialEq)]
enum Step {
    Up,
    Down,
}

pub fn check_reading_order(
    model: &StructureModel,
    pages: &[PageContent],
    part: u32,
    collector: &mut IssueCollector,
) {
    // The clause about the order of the tags is one of PDF/UA-1.
    let standards: &[&str] = if part == 1 { &["pdfua", "wcag"] } else { WCAG };
    for (page, blocks) in pages.iter().zip(blocks(model, pages)) {
        for (at, side) in blocks.iter().enumerate() {
            if let Some(beside) = late_sidebar(model, &blocks, at) {
                let start = start_of_text(model, beside.element, pages, 32);
                let context = format!(
                    "The text in the margin lines up with the paragraph starting {}",
                    quoted(start.trim())
                );
                let place = Occurrence::at(Some(page.page_number), Some(side.place))
                    .in_element(side.element);
                collector.add_issue(
                    "reading-order/sidebar",
                    "Text in the margin is read between later paragraphs",
                    "warning",
                    &["quality"],
                    place.about(context),
                );
            }
        }
        let steps = steps(&blocks);
        let up = || steps.iter().filter(|(_, _, step)| *step == Step::Up);
        let count = up().count();
        let wrong = up()
            .next()
            .filter(|_| count >= LEAST && 2 * count >= steps.len());
        let Some((from, to, _)) = wrong else {
            collector.record_passes_of("reading-order", standards, usize::from(!steps.is_empty()));
            continue;
        };
        let [from, to] = [from, to].map(|&at| &blocks[at]);
        let start = |block: &Block| quoted(start_of_text(model, block.element, pages, 40).trim());
        let context = format!(
            "{count} of {} steps lead up the page, the first from {} to {}",
            steps.len(),
            start(from),
            start(to)
        );
        let place = Occurrence::at(Some(page.page_number), Some(to.place)).in_element(to.element);
        collector.add_issue(
            "reading-order/upwards",
            "The tags of a page mostly lead from the bottom to the top; a person has to check the reading order",
            "warning",
            standards,
            place.about(context),
        );
    }
}

/// A separate box lines up with a whole paragraph but interrupts the main column
/// further down. The box may come before or after its paragraph, or after the
/// whole section. Only flag a jump back up in the middle of continuous prose.
fn late_sidebar<'a>(model: &StructureModel, blocks: &'a [Block], at: usize) -> Option<&'a Block> {
    let side = &blocks[at];
    let after = blocks.get(at + 1)?;
    let item = &model.elements[side.element];
    let group = &model.elements[item.parent?];
    if item.mapped != "P" || group.mapped != "Div" || group.kids.len() != 1 {
        return None;
    }
    let margin = &side.bounds;
    let line = side.last_line.height();
    if line <= 0.0 || margin.height() < 2.0 * line {
        return None;
    }
    let in_column = |block: &Block| {
        let element = &model.elements[block.element];
        let b = &block.bounds;
        element.mapped == "P"
            && element.parent == group.parent
            && b.width() > 2.0 * margin.width()
            && (b.left - after.bounds.left).abs() <= line
            && (b.left - margin.right >= line || margin.left - b.right >= line)
    };
    if !in_column(after) {
        return None;
    }
    let mut below = after;
    for earlier in blocks[..at].iter().rev().take(BEFORE) {
        let b = &earlier.bounds;
        // A large break can mark the end of a section or contain an illustration
        // omitted from the sequence of text blocks.
        let gap = b.bottom - below.bounds.top;
        if !in_column(earlier) || !(0.0..=2.5 * earlier.last_line.height()).contains(&gap) {
            break;
        }
        if (b.top - margin.top).abs() <= line / 2.0
            && (b.bottom - margin.bottom).abs() <= line / 2.0
        {
            return (below.element != after.element).then_some(earlier);
        }
        below = earlier;
    }
    None
}

/// Each block with the last one before it that it is above or below.
fn steps(blocks: &[Block]) -> Vec<(usize, usize, Step)> {
    let step = |from: &Block, to: &Block| {
        let (from, to) = (&from.bounds, &to.bounds);
        /// How much of the lower one of two blocks may overlap.
        const OVERLAP: f64 = 0.25;
        let overlap = OVERLAP * from.height().min(to.height());
        if to.bottom >= from.top - overlap {
            Some(Step::Up)
        } else if to.top <= from.bottom + overlap {
            Some(Step::Down)
        } else {
            None
        }
    };
    let is_in_line = |a: &Block, b: &Block| {
        let (a, b) = (&a.bounds, &b.bounds);
        let shared = a.right.min(b.right) - a.left.max(b.left);
        a.width().min(b.width()) <= 2.0 * shared
    };
    let steps = blocks.iter().enumerate().filter_map(|(at, to)| {
        let first = at.saturating_sub(BEFORE);
        let mut before = (first..at).rev();
        let from = before
            .find(|&from| blocks[from].element != to.element && is_in_line(&blocks[from], to))?;
        Some((from, at, step(&blocks[from], to)?))
    });
    steps.collect()
}

/// The blocks of each page in the order of the tags. Without what can stand anywhere on a page.
fn blocks(model: &StructureModel, pages: &[PageContent]) -> Vec<Vec<Block>> {
    let mut blocks: Vec<Vec<Block>> = pages.iter().map(|_| Vec::new()).collect();
    each_sequence(model, pages, |number, leaves, block| {
        add_lines(&pages[number], leaves, block, &mut blocks[number]);
    });
    blocks
}

/// Goes through the marked-content sequences in the order of the tags. `see` gets the index of the
/// page, the leaves, and the paragraph, heading or the like that they are part of. Without what can
/// stand anywhere on a page.
pub(super) fn each_sequence(
    model: &StructureModel,
    pages: &[PageContent],
    mut see: impl FnMut(usize, &[usize], usize),
) {
    let numbers = pages.iter().map(|page| page.page_number).zip(0..);
    let numbers: FastMap<u32, usize> = numbers.collect();
    // Elements can share a sequence, which has its first place only.
    let mut seen: FastSet<*const usize> = Default::default();
    // An element, its next kid, and the block that it is part of.
    let mut open: Vec<(usize, usize, usize)> = Vec::new();
    for &root in &model.roots {
        if can_stand_anywhere(&model.elements[root]) {
            continue;
        }
        open.push((root, 0, root));
        while let Some((index, next, block)) = open.pop() {
            let element = &model.elements[index];
            let Some(kid) = element.kids.get(next) else {
                continue;
            };
            open.push((index, next + 1, block));
            let content = match *kid {
                Kid::Element(kid) => {
                    let element = &model.elements[kid];
                    if !can_stand_anywhere(element) {
                        let block = if is_in_a_line(&element.mapped) {
                            block
                        } else {
                            kid
                        };
                        open.push((kid, 0, block));
                    }
                    continue;
                }
                Kid::Content(content) => &element.content[content],
            };
            let ContentRef::Mcid {
                page: Some(page),
                stream,
                mcid,
                ..
            } = content
            else {
                continue;
            };
            let Some(&number) = numbers.get(page) else {
                continue;
            };
            let page = &pages[number];
            let stream = stream.map(|(n, g)| format!("{n}:{g}"));
            let sequence = page.sequences.get(&(stream, *mcid));
            if let Some(leaves) = sequence.filter(|leaves| seen.insert(leaves.as_ptr())) {
                see(number, leaves, block);
            }
        }
    }
}

/// Adds the texts of a marked-content sequence to the blocks of its page.
fn add_lines(page: &PageContent, leaves: &[usize], element: usize, blocks: &mut Vec<Block>) {
    let leaves = leaves.iter().map(|&leaf| &page.leaves[leaf]);
    let texts = leaves.filter(|leaf| leaf.kind == LeafKind::Text && !leaf.artifact);
    for (leaf, i) in texts.flat_map(|leaf| (0..leaf.string_count()).map(move |i| (leaf, i))) {
        let characters = text(leaf, i).flat_map(str::chars);
        let characters = characters.filter(|c| !c.is_whitespace()).take(2).count();
        let Some(place) = leaf.bounds(i).map(Bounds::in_order) else {
            continue;
        };
        let line = turned(&place, page.rotation);
        // For lines that run up or down the page, above and below mean something else.
        let is_upright = characters >= 2 && line.height() > 1.5 * line.width();
        if characters == 0 || is_upright {
            continue;
        }
        // A paragraph can go on in the next column.
        let goes_on = |last: &&mut Block| {
            last.element == element && line.bottom < last.last_line.top + line.height()
        };
        if let Some(last) = blocks.last_mut().filter(goes_on) {
            last.bounds = union(Some(last.bounds), line).unwrap_or(line);
            last.place = union(Some(last.place), place).unwrap_or(place);
            last.last_line = line;
        } else {
            blocks.push(Block {
                element,
                bounds: line,
                last_line: line,
                place,
            });
        }
    }
}

/// A box of a page as a reader sees it, who has the page turned clockwise. Only its place among
/// others is right.
pub(super) fn turned(b: &Bounds, rotation: i64) -> Bounds {
    match rotation {
        90 => Bounds::new(b.bottom, -b.right, b.top, -b.left),
        180 => Bounds::new(-b.right, -b.top, -b.left, -b.bottom),
        270 => Bounds::new(-b.top, b.left, -b.bottom, b.right),
        _ => *b,
    }
}

/// Whether an element of this type is within the text of its parent.
pub(super) fn is_in_a_line(role: &str) -> bool {
    matches!(
        role,
        "Span"
            | "Quote"
            | "Reference"
            | "BibEntry"
            | "Code"
            | "Link"
            | "Ruby"
            | "RB"
            | "RT"
            | "RP"
            | "Warichu"
            | "WT"
            | "WP"
            | "Em"
            | "Strong"
            | "Sub"
    )
}

/// Whether the place of such an element says nothing about its order: cells are read by row or by
/// column, and the others may be far from the text that they belong to. Microsoft Office tags the
/// texts of a chart one by one in a `Chart`, which it maps to `Sect`.
pub(super) fn can_stand_anywhere(element: &Element) -> bool {
    element.role == "Chart"
        || matches!(
            element.mapped.as_str(),
            "Table"
                | "Figure"
                | "Formula"
                | "Caption"
                | "Note"
                | "FENote"
                | "Aside"
                | "Form"
                | "Annot"
                | "Artifact"
        )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_turned_page_keeps_its_first_line_on_top() {
        // Lines of a page that is 200 wide and 100 high for the reader
        let lines = |rotation| match rotation {
            0 => [[10.0, 80.0, 90.0, 90.0], [10.0, 60.0, 90.0, 70.0]],
            90 => [[10.0, 10.0, 20.0, 90.0], [30.0, 10.0, 40.0, 90.0]],
            180 => [[110.0, 10.0, 190.0, 20.0], [110.0, 30.0, 190.0, 40.0]],
            _ => [[80.0, 110.0, 90.0, 190.0], [60.0, 110.0, 70.0, 190.0]],
        };
        for rotation in [0, 90, 180, 270] {
            let lines = lines(rotation).map(|[l, b, r, t]| Bounds::new(l, b, r, t));
            let [first, second] = lines.map(|line| turned(&line, rotation));
            assert!(second.top < first.bottom, "{rotation}");
            assert_eq!(first.left, second.left, "{rotation}");
            assert_eq!([first.width(), first.height()], [80.0, 10.0], "{rotation}");
        }
    }
}
