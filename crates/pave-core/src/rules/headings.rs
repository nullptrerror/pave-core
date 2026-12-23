// Copyright 2026 Matias Miranda Noriega (NullPtrError)
// SPDX-License-Identifier: MPL-2.0

//! `heading-text` (Quality): a heading element holds one heading, neither a whole paragraph nor
//! only one line of a heading. People who use a screen reader go from heading to heading.

use crate::collector::IssueCollector;
use crate::content_model::{LeafKind, PageContent};
use crate::models::{Bounds, Occurrence};
use crate::rules::lists::{start_of_text, trimmed};
use crate::rules::text::page_by_number;
use crate::structure_model::{ContentRef, Kid, StructureModel};

const QUALITY: &[&str] = &["quality"];
/// The longest titles of laws and forms have fewer characters.
const LONGEST: usize = 200;
/// How much of the next heading to quote.
const QUOTED: usize = 40;

/// The place and the font of a line of text.
struct Line<'a> {
    page: u32,
    bounds: Bounds,
    font: Option<&'a str>,
}

/// The first and the last piece of text that is directly in element `index`.
fn ends<'a>(
    model: &StructureModel,
    index: usize,
    pages: &'a [PageContent],
) -> Option<(Line<'a>, Line<'a>)> {
    let texts = model.elements[index].content.iter().filter_map(|content| {
        let ContentRef::Mcid {
            page: Some(page),
            stream,
            mcid,
            ..
        } = content
        else {
            return None;
        };
        let content = page_by_number(pages, *page)?;
        let stream = stream.map(|(n, g)| format!("{n}:{g}"));
        let leaves = content.sequences.get(&(stream, *mcid))?;
        let leaves = leaves.iter().map(|&leaf| &content.leaves[leaf]);
        let texts = leaves.filter(|leaf| leaf.kind == LeafKind::Text);
        Some(texts.flat_map(move |leaf| {
            let strings = leaf.rects.iter().enumerate();
            strings.filter_map(move |(i, rect)| {
                let glyphs = leaf.strings.get(i).unwrap_or_default().iter();
                let mut text = glyphs.filter_map(|g| g.text.as_deref());
                let is_blank = text.all(|t| t.chars().all(char::is_whitespace));
                (!is_blank).then_some(Line {
                    page: *page,
                    bounds: (*rect)?,
                    font: leaf.font_object.as_deref(),
                })
            })
        }))
    });
    let mut texts = texts.flatten();
    let first = texts.next()?;
    let last = texts.last();
    let last = last.unwrap_or(Line {
        page: first.page,
        bounds: first.bounds,
        font: first.font,
    });
    Some((first, last))
}

/// Whether `next` is the line right below `line` in the same writing.
fn goes_on(line: &Line, next: &Line) -> bool {
    let (height, next_height) = (line.bounds.height(), next.bounds.height());
    let gap = line.bounds.bottom - next.bounds.top;
    line.page == next.page
        && line.font == next.font
        && (height - next_height).abs() <= 1.0
        && next.bounds.bottom < line.bounds.bottom - 0.5 * height
        && gap.abs() <= 0.5 * height
}

pub fn check_heading_text(
    model: &StructureModel,
    pages: &[PageContent],
    collector: &mut IssueCollector,
) {
    if !model.hooks.rule_policy().report_extra_defects {
        return;
    }
    let is_heading = |index: usize| {
        let tag = model.elements[index].mapped.as_str();
        matches!(tag, "H" | "H1" | "H2" | "H3" | "H4" | "H5" | "H6")
    };
    let mut report = |index: usize, id: &str, caption: &str, context: String| {
        let place = Occurrence {
            context: Some(context),
            ..model.location(index)
        };
        let place = model.named(index, place);
        collector.add_issue(id, caption, "warning", QUALITY, place);
    };
    for index in (0..model.elements.len()).filter(|&i| is_heading(i)) {
        // Each character has up to four bytes.
        let text = start_of_text(model, index, pages, 4 * LONGEST + 4);
        let is_long = trimmed(&text).chars().nth(LONGEST).is_some();
        if is_long {
            report(
                index,
                "heading-text/paragraph",
                "Heading holds a whole paragraph of text",
                format!("The heading has more than {LONGEST} characters"),
            );
        }
    }
    let roots: Vec<Kid> = model.roots.iter().map(|&r| Kid::Element(r)).collect();
    let inner = model.elements.iter().map(|e| e.kids.as_slice());
    for kids in std::iter::once(roots.as_slice()).chain(inner) {
        for pair in kids.windows(2) {
            let &[Kid::Element(heading), Kid::Element(next)] = pair else {
                continue;
            };
            let level = |index: usize| model.elements[index].mapped.as_str();
            if !is_heading(heading) || level(heading) != level(next) {
                continue;
            }
            let (Some((_, line)), Some((below, _))) =
                (ends(model, heading, pages), ends(model, next, pages))
            else {
                continue;
            };
            let text = start_of_text(model, next, pages, 4 * QUOTED);
            let text = trimmed(&text);
            // A number starts a heading of its own.
            if !goes_on(&line, &below) || text.starts_with(char::is_numeric) {
                continue;
            }
            let quoted: String = text.chars().take(QUOTED).collect();
            report(
                heading,
                "heading-text/split",
                "Heading goes on in a separate heading element",
                format!("The next heading goes on with {quoted}"),
            );
        }
    }
}
