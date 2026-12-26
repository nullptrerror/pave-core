// Copyright 2026 Matias Miranda Noriega (NullPtrError)
// SPDX-License-Identifier: MPL-2.0

//! `heading-text` (Quality) in a document without headings: short lines in bold or larger letters
//! with text below them look like headings. Nothing else in such a document says where a part
//! starts, so people who use a screen reader have to read it from the start to the end.

use std::collections::BTreeMap;

use crate::collector::IssueCollector;
use crate::content_model::{union, LeafKind, PageContent};
use crate::fasthash::FastMap;
use crate::models::{quoted, Bounds, Occurrence};
use crate::rules::artifacted::text;
use crate::rules::contrast::{effective_font_size_pt, is_bold_font, is_drawn_bold};
use crate::rules::lists::trimmed;
use crate::rules::reading_order::each_sequence;
use crate::rules::text_runs::neighbours;
use crate::structure_model::StructureModel;

/// How much larger than most of the text a heading is at least if it is not bold.
const LARGER: f64 = 1.15;
/// How much smaller a bold one can be: letters of the same size look larger in some fonts.
const SMALLER: f64 = 0.85;
/// A heading has at most as many characters and lines.
const LONGEST: usize = 120;
const MOST_LINES: usize = 3;
/// Fewer letters are a number or a sign.
const LEAST_LETTERS: usize = 3;
/// The text below a heading has at least as many characters. Shorter lines are often an address.
const LEAST_BELOW: usize = 25;
/// How many short lines can be between a heading and the text, such as the name of the author.
const BETWEEN: usize = 3;
/// How far below a line the next one can be, in heights of the line.
const FURTHEST: f64 = 4.0;

/// With a number after them, these words start the text of a figure or table.
const CAPTIONS: &[&str] = &[
    "figure",
    "fig",
    "table",
    "tab",
    "chart",
    "exhibit",
    "abbildung",
    "abb",
    "tabelle",
    "tableau",
    "figura",
    "tabla",
    "tabela",
    "tabella",
    "figuur",
    "tabel",
];

/// Whether a short text in large or bold letters is something else than a heading: the text of a
/// figure, a line of a table of contents, a term or a source that is explained, a name or a date.
fn is_other(text: &str) -> bool {
    let words: Vec<&str> = text.split_whitespace().collect();
    let letters = |word: &str| word.chars().filter(|c| c.is_alphabetic()).count();
    let is_caption = words.first().is_some_and(|word| {
        let word = word.trim_end_matches('.').to_lowercase();
        CAPTIONS.contains(&word.as_str())
    }) && words
        .get(1)
        .is_some_and(|word| word.starts_with(char::is_numeric))
        && words.len() > 2;
    let is_term = text.starts_with('[')
        || text.starts_with(char::is_lowercase) && !text.contains(char::is_uppercase);
    let is_year = |word: &&str| word.len() == 4 && word.bytes().all(|b| b.is_ascii_digit());
    let is_date = words.last().is_some_and(is_year)
        && words.iter().filter(|word| letters(word) > 0).count() == 1;
    // "Paul A. David", or "Ada Miller, PhD"
    let is_initial = |word: &&str| word.len() == 2 && word.ends_with('.') && letters(word) == 1;
    let has_initial = words.len() == 3 && is_initial(&words[1]) && letters(words[0]) > 1;
    let is_degree = |word: &str| {
        let capitals = word.chars().filter(|c| c.is_uppercase()).count();
        capitals >= 2 && letters(word) <= 5
    };
    let has_degree = text
        .split_once(", ")
        .is_some_and(|(name, rest)| !name.contains(',') && rest.split(", ").all(is_degree));
    is_caption || is_term || is_date || has_initial || has_degree || text.contains("....")
}

/// Whether a text is likely to be an address or an entry of an index, such as "Fire doors  2.4" or
/// "See also Doors". In bold letters, the line above it is a name or a term.
fn is_entry(text: &str) -> bool {
    let is_number = |word: &&str| word.contains(|c: char| c.is_ascii_digit());
    let words = text.split_whitespace();
    let count = words.clone().count();
    let has_many_numbers = count > 3 && 4 * words.clone().filter(is_number).count() >= count;
    let text = trimmed(text);
    let ends_with_number =
        words.last().as_ref().is_some_and(is_number) && !text.ends_with(['.', ':', ')', ']']);
    let is_short = text.chars().count() <= LONGEST;
    let is_reference = text.starts_with("See ");
    has_many_numbers || is_short && (ends_with_number || is_reference)
}

/// The text that a paragraph or an item of a list has in one place of a page.
struct Block {
    element: usize,
    page: u32,
    bounds: Bounds,
    last: Bounds,
    lines: usize,
    /// Its first characters, and how many there are.
    text: String,
    characters: usize,
    /// The least size of its letters.
    size: f64,
    is_bold: bool,
}

/// The paragraph, or the item of a list, that a text belongs to.
fn unit(model: &StructureModel, element: usize) -> usize {
    let role = |index: usize| model.elements[index].mapped.as_str();
    let parent = |index: usize| model.elements[index].parent;
    let part = match role(element) {
        "P" => parent(element).filter(|&p| role(p) == "LBody"),
        _ => Some(element),
    };
    let item = part
        .filter(|&part| matches!(role(part), "Lbl" | "LBody"))
        .and_then(parent);
    item.filter(|&item| role(item) == "LI").unwrap_or(element)
}

fn blocks(model: &StructureModel, pages: &[PageContent]) -> (Vec<Block>, Usual) {
    let mut blocks: Vec<Block> = Vec::new();
    // How many characters have a size, in tenths, and are bold or not.
    let mut styles: BTreeMap<(i64, bool), usize> = BTreeMap::new();
    let mut bold: FastMap<usize, bool> = FastMap::default();
    each_sequence(model, pages, |number, leaves, element| {
        let page = &pages[number];
        let element = unit(model, element);
        let leaves = leaves.iter().map(|&leaf| &page.leaves[leaf]);
        for leaf in leaves.filter(|leaf| leaf.kind == LeafKind::Text && !leaf.artifact) {
            let size = effective_font_size_pt(leaf);
            let font = std::sync::Arc::as_ptr(&leaf.font) as usize;
            let is_bold = *(bold.entry(font)).or_insert_with(|| is_bold_font(model.doc, leaf));
            let is_bold = is_bold || is_drawn_bold(leaf, size);
            for string in 0..leaf.string_count() {
                let characters = text(leaf, string).flat_map(str::chars);
                let characters = characters.filter(|c| !c.is_whitespace()).count();
                let Some(bounds) = leaf.bounds(string).map(Bounds::in_order) else {
                    continue;
                };
                if characters == 0 {
                    continue;
                }
                let tenths = (10.0 * size).round() as i64;
                *styles.entry((tenths, is_bold)).or_default() += characters;
                let last = blocks.last_mut().filter(|last| {
                    let goes_on = bounds.bottom < last.last.top + bounds.height();
                    last.element == element && last.page == page.page_number && goes_on
                });
                if let Some(last) = last {
                    let beside = neighbours(&last.last, &bounds);
                    last.lines += usize::from(beside.is_none());
                    if last.characters <= LONGEST {
                        if beside != Some(false) {
                            last.text.push(' ');
                        }
                        last.text.extend(text(leaf, string));
                    }
                    last.bounds = union(Some(last.bounds), bounds).unwrap_or(bounds);
                    last.last = bounds;
                    last.characters += characters;
                    last.size = last.size.min(size);
                    last.is_bold &= is_bold;
                } else {
                    blocks.push(Block {
                        element,
                        page: page.page_number,
                        bounds,
                        last: bounds,
                        lines: 1,
                        text: text(leaf, string).collect(),
                        characters,
                        size,
                        is_bold,
                    });
                }
            }
        }
    });
    let most = styles.iter().max_by_key(|(_, &count)| count);
    let (size, is_bold) = most.map_or((f64::MAX, true), |(&(tenths, is_bold), _)| {
        (tenths as f64 / 10.0, is_bold)
    });
    (blocks, Usual { size, is_bold })
}

/// The size of most of the text, and whether it is bold.
struct Usual {
    size: f64,
    is_bold: bool,
}

impl Usual {
    fn is_smaller_than(&self, block: &Block) -> bool {
        block.size >= LARGER * self.size
    }

    fn is_less_bold_than(&self, block: &Block) -> bool {
        block.is_bold && !self.is_bold && block.size >= SMALLER * self.size
    }

    /// Whether a text has larger or bold letters.
    fn is_unlike(&self, block: &Block) -> bool {
        self.is_smaller_than(block) || self.is_less_bold_than(block)
    }
}

impl Block {
    /// Whether the text alone can be a heading.
    fn is_title(&self) -> bool {
        let text = trimmed(&self.text);
        let letters = text.chars().filter(|c| c.is_alphabetic()).count();
        self.characters <= LONGEST
            && self.lines <= MOST_LINES
            && letters >= LEAST_LETTERS
            && !text.ends_with(['.', ',', ';'])
            && !is_other(text)
    }

    /// Whether a box is right below this text.
    fn is_above(&self, below: &Bounds, height: f64) -> bool {
        let gap = self.bounds.bottom - below.top;
        let shared = self.bounds.right.min(below.right) - self.bounds.left.max(below.left);
        shared > 0.0
            && gap >= -0.5 * self.last.height()
            && gap <= FURTHEST * self.last.height().max(height)
    }
}

/// Whether one of the next blocks is the text of a part that starts with `block`. Other headings
/// and some short lines can be between them.
fn has_text(block: &Block, next: &[Block], usual: &Usual) -> bool {
    let (mut above, mut between) = (block, 0);
    for below in next {
        if above.page != below.page || !above.is_above(&below.bounds, below.last.height()) {
            return false;
        }
        if !usual.is_unlike(below) {
            if below.characters >= LEAST_BELOW {
                return usual.is_smaller_than(block) || !is_entry(&below.text);
            }
            between += 1;
            if between > BETWEEN {
                return false;
            }
        }
        above = below;
    }
    false
}

/// Those of `elements`, which are sorted, whose text is bold and starts a part of the document.
pub(super) fn starts_of_parts(
    model: &StructureModel,
    pages: &[PageContent],
    elements: &[usize],
) -> Vec<usize> {
    if elements.is_empty() {
        return Vec::new();
    }
    let (blocks, usual) = blocks(model, pages);
    let starts = blocks.iter().enumerate().filter(|(at, block)| {
        elements.binary_search(&block.element).is_ok()
            && usual.is_less_bold_than(block)
            && block.is_title()
            // This can be the label of a field.
            && !trimmed(&block.text).ends_with(':')
            && has_text(block, &blocks[at + 1..], &usual)
    });
    let mut starts: Vec<usize> = starts.map(|(_, block)| block.element).collect();
    starts.sort_unstable();
    starts
}

pub(super) fn check_untagged_headings(
    model: &StructureModel,
    pages: &[PageContent],
    collector: &mut IssueCollector,
) {
    let (blocks, usual) = blocks(model, pages);
    let is = |index: usize, tag: &str| model.elements[index].mapped == tag;
    let is_only_item = |index: usize| {
        let list = model.elements[index].parent;
        list.is_some_and(|list| {
            model
                .kid_elements(list)
                .filter(|&kid| is(kid, "LI"))
                .count()
                == 1
        })
    };
    let tables: Vec<usize> = (0..model.elements.len())
        .filter(|&i| is(i, "Table"))
        .collect();
    // The text above a table is often its caption, which is rarely larger.
    let has_table = |block: &Block| {
        let mut places = tables
            .iter()
            .filter_map(|&t| model.pages(t).bounds_on(block.page));
        usual.is_smaller_than(block) && places.any(|table| block.is_above(&table, 0.0))
    };
    for (at, block) in blocks.iter().enumerate() {
        let (id, caption) = if is(block.element, "P") {
            (
                "heading-text/in-paragraph",
                "Paragraph looks like a heading but is not tagged as one",
            )
        } else if is(block.element, "LI") && is_only_item(block.element) {
            (
                "heading-text/in-list",
                "List with one item looks like a heading but is not tagged as one",
            )
        } else {
            continue;
        };
        if !usual.is_unlike(block)
            || !block.is_title()
            || !has_text(block, &blocks[at + 1..], &usual) && !has_table(block)
        {
            continue;
        }
        let how = match (usual.is_smaller_than(block), usual.is_less_bold_than(block)) {
            (true, true) => "is larger than most of the text, and bold",
            (true, false) => "is larger than most of the text",
            _ => "is bold",
        };
        let place = Occurrence::at(Some(block.page), Some(block.bounds)).in_element(block.element);
        let context = format!("{} {how}", quoted(trimmed(&block.text)));
        collector.add_issue(id, caption, "warning", &["quality"], place.about(context));
    }
}
