// Copyright 2026 Matias Miranda Noriega (NullPtrError)
// SPDX-License-Identifier: MPL-2.0

//! Text in another language than the declared one, in the same letters, such as a French document
//! marked as English. Software would read it with the wrong voice, and nobody can understand it. The
//! small words of a text say what language it is in.

use crate::collector::IssueCollector;
use crate::content_model::{union, Mark, PageContent};
use crate::function_words::{Known, Likely, Words};
use crate::models::{quoted, Bounds, Occurrence};
use crate::rules::other_script::{between, is_read, Between, Languages, UNDECLARED};
use crate::rules::reading_order::is_in_a_line;
use crate::structure_model::StructureModel;
use std::sync::Arc;

/// How much of a text the report shows, in characters.
const SHOWN: usize = 60;

/// The start of a text, its small words and its place.
#[derive(Default)]
struct Text {
    words: Words,
    start: String,
    shown: usize,
    bounds: Option<Bounds>,
}

impl Text {
    fn add(&mut self, c: char) {
        self.words.add(c);
        if self.shown < SHOWN && (self.shown > 0 || !c.is_whitespace()) {
            self.start.push(c);
            self.shown += 1;
        }
    }

    fn append(&mut self, next: Text) {
        self.words.append(next.words);
        if self.shown == 0 {
            (self.start, self.shown) = (next.start, next.shown);
        }
        if let Some(bounds) = next.bounds {
            self.bounds = union(self.bounds, bounds);
        }
    }
}

/// Texts of a page, one after the other, that look like the same other language.
struct Found {
    language: usize,
    likely: Likely,
    text: Text,
}

/// The texts of a page.
struct Texts {
    /// The number of the declared language, and which one it is, if its words are known.
    language: usize,
    declared: Option<Known>,
    /// The paragraph that is read now.
    paragraph: Text,
    /// The paragraphs right above it that are too short to tell.
    block: Text,
    found: Vec<Found>,
}

impl Texts {
    /// Another language starts.
    fn start(&mut self, language: usize, languages: &Languages) {
        self.end_block();
        self.language = language;
        self.declared = Known::of_tag(&languages.all[language].tag);
    }

    /// Whether this text looks like another language. If so, it is a finding.
    fn is_other(&mut self, text: &mut Text) -> bool {
        let declared = self.declared;
        let Some(likely) = declared.and_then(|declared| text.words.other_than(declared)) else {
            return false;
        };
        let text = std::mem::take(text);
        let language = self.language;
        let last = self.found.last_mut();
        match last.filter(|last| (last.language, last.likely) == (language, likely)) {
            Some(last) => last.text.append(text),
            None => self.found.push(Found {
                language,
                likely,
                text,
            }),
        }
        true
    }

    fn end_paragraph(&mut self) {
        let mut paragraph = std::mem::take(&mut self.paragraph);
        if !self.is_other(&mut paragraph) {
            self.block.append(paragraph);
        }
    }

    fn end_block(&mut self) {
        self.end_paragraph();
        let mut block = std::mem::take(&mut self.block);
        self.is_other(&mut block);
    }
}

/// The paragraph, or another element with lines, that an element is in.
fn paragraph_of(model: &StructureModel, mut element: usize) -> usize {
    while is_in_a_line(&model.elements[element].mapped) {
        let Some(parent) = model.elements[element].parent else {
            break;
        };
        element = parent;
    }
    element
}

/// Checks `language-words`: text has the small words of its declared language.
pub fn check_other_words(
    model: &StructureModel,
    pages: &[PageContent],
    document: Option<&str>,
    collector: &mut IssueCollector,
) {
    let mut languages = Languages::new(model, document);
    for page in pages {
        let mut texts = Texts {
            language: UNDECLARED,
            declared: None,
            paragraph: Text::default(),
            block: Text::default(),
            found: Vec::new(),
        };
        let mut element = None;
        let mut marks: Option<*const [Arc<Mark>]> = None;
        let mut last: Option<Bounds> = None;
        for leaf in page.leaves.iter().filter(|leaf| is_read(leaf)) {
            if marks != Some(Arc::as_ptr(&leaf.marks)) {
                marks = Some(Arc::as_ptr(&leaf.marks));
                let (language, owner) = languages.of(&leaf.marks);
                if language != texts.language {
                    texts.start(language, &languages);
                }
                let owner = owner.map(|owner| paragraph_of(model, owner));
                if owner != element {
                    texts.end_paragraph();
                }
                element = owner;
            }
            if texts.declared.is_none() {
                continue;
            }
            for (i, place) in leaf.rects.iter().enumerate() {
                let (Some(glyphs), &Some(place)) = (leaf.strings.get(i), place) else {
                    continue;
                };
                match last.map_or(Between::Nothing, |last| between(last, place)) {
                    Between::Nothing => {}
                    Between::Space => texts.paragraph.add(' '),
                    Between::End => texts.end_block(),
                }
                last = Some(place);
                texts.paragraph.bounds = union(texts.paragraph.bounds, place);
                let glyphs = glyphs.iter().filter_map(|glyph| glyph.text.as_deref());
                let letters = glyphs.flat_map(str::chars);
                letters.for_each(|c| texts.paragraph.add(c));
            }
        }
        texts.end_block();
        for Found {
            language,
            likely,
            text,
        } in texts.found
        {
            let place = Occurrence::at(Some(page.page_number), text.bounds);
            collector.add_issue(
                "language-words/other",
                "Text is not in its declared language",
                "warning",
                &["quality"],
                place.about(format!(
                    "/Lang is {}, but this looks like {}: {}",
                    quoted(&languages.all[language].tag),
                    likely.names(),
                    quoted(text.start.trim()),
                )),
            );
        }
    }
}
