// Copyright 2026 Matias Miranda Noriega (NullPtrError)
// SPDX-License-Identifier: MPL-2.0

//! Text in another language than the declared one, in the same letters, such as a French document
//! marked as English. Software would read it with the wrong voice, and nobody can understand it. The
//! small words of a text say what language it is in.

use crate::collector::IssueCollector;
use crate::content_model::{union, Mark, PageContent};
use crate::fasthash::FastSet;
use crate::function_words::{Known, Likely, Words};
use crate::models::{quoted, Bounds, Occurrence};
use crate::rules::other_script::{between, is_read, ActualTextKey, Between, Languages, UNDECLARED};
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
    has_glyphs: bool,
    has_actual: bool,
}

impl Text {
    fn add(&mut self, c: char) {
        self.words.add(c);
        if self.shown < SHOWN && (self.shown > 0 || !c.is_whitespace()) {
            self.start.push(c);
            self.shown += 1;
        }
    }

    fn add_str(&mut self, s: &str) {
        self.words.add_str(s);
        if self.shown < SHOWN {
            for c in s.chars() {
                if self.shown > 0 || !c.is_whitespace() {
                    self.start.push(c);
                    self.shown += 1;
                    if self.shown >= SHOWN {
                        break;
                    }
                }
            }
        }
    }

    #[inline]
    fn add_glyph_text(&mut self, text: &crate::text::GlyphText) {
        if self.shown >= SHOWN {
            self.words.add_bytes(text.as_bytes());
        } else {
            self.add_str(text.as_str());
        }
    }

    fn clear(&mut self) {
        self.words.clear();
        self.start.clear();
        self.shown = 0;
        self.bounds = None;
        self.has_glyphs = false;
        self.has_actual = false;
    }

    fn append_from(&mut self, next: &mut Text) {
        self.words.append_from(&mut next.words);
        if self.shown == 0 && next.shown > 0 {
            std::mem::swap(&mut self.start, &mut next.start);
            self.shown = next.shown;
        }
        if let Some(bounds) = next.bounds {
            self.bounds = union(self.bounds, bounds);
        }
        self.has_glyphs |= next.has_glyphs;
        self.has_actual |= next.has_actual;
        next.clear();
    }

    fn append(&mut self, mut next: Text) {
        self.append_from(&mut next);
    }

    fn is_only_actual(&self) -> bool {
        self.has_actual && !self.has_glyphs
    }
}

/// Whether two bounding boxes are close enough on the page to merge into one region.
fn is_nearby(a: Option<Bounds>, b: Option<Bounds>) -> bool {
    let (Some(a), Some(b)) = (a, b) else {
        return true;
    };
    const MAX_GAP: f64 = 48.0;
    let dx = (a.left - b.right).max(b.left - a.right).max(0.0);
    let dy = (a.bottom - b.top).max(b.bottom - a.top).max(0.0);
    dx <= MAX_GAP && dy <= MAX_GAP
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
    fn record_if_other(
        language: usize,
        declared: Option<Known>,
        found: &mut Vec<Found>,
        text: &mut Text,
    ) -> bool {
        let Some(likely) = declared.and_then(|declared| text.words.other_than(declared)) else {
            return false;
        };
        let text = std::mem::take(text);
        let last = found.last_mut();
        let can_merge = |last: &&mut Found| {
            (last.language, last.likely) == (language, likely)
                && (last.text.is_only_actual() == text.is_only_actual()
                    || is_nearby(last.text.bounds, text.bounds))
        };
        match last.filter(can_merge) {
            Some(last) => last.text.append(text),
            None => found.push(Found {
                language,
                likely,
                text,
            }),
        }
        true
    }

    fn end_paragraph(&mut self) {
        if !Self::record_if_other(
            self.language,
            self.declared,
            &mut self.found,
            &mut self.paragraph,
        ) {
            self.block.append_from(&mut self.paragraph);
        }
    }

    fn end_block(&mut self) {
        self.end_paragraph();
        if !Self::record_if_other(
            self.language,
            self.declared,
            &mut self.found,
            &mut self.block,
        ) {
            self.block.clear();
        }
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
    check_other_words_with(model, pages, &mut languages, collector);
}

pub(crate) fn check_other_words_with(
    model: &StructureModel,
    pages: &[PageContent],
    languages: &mut Languages,
    collector: &mut IssueCollector,
) {
    for page in pages {
        let mut texts = Texts {
            language: UNDECLARED,
            declared: None,
            paragraph: Text::default(),
            block: Text::default(),
            found: Vec::new(),
        };
        let mut element = None;
        let mut raw_owner = None;
        let mut marks: Option<*const [Arc<Mark>]> = None;
        let mut has_actual = false;
        let mut last: Option<Bounds> = None;
        let mut seen_actual: FastSet<ActualTextKey> = Default::default();
        for leaf in page.leaves.iter().filter(|leaf| is_read(leaf)) {
            if marks != Some(Arc::as_ptr(&leaf.marks)) {
                marks = Some(Arc::as_ptr(&leaf.marks));
                let (language, owner) = languages.of(&leaf.marks);
                raw_owner = owner;
                has_actual = languages.has_actual_text(raw_owner, &leaf.marks);
                if language != texts.language {
                    texts.start(language, languages);
                }
                let owner = owner.map(|owner| paragraph_of(model, owner));
                if owner != element {
                    texts.end_paragraph();
                }
                element = owner;
            }
            if has_actual {
                if let Some((key, elem_lang, replacement)) =
                    languages.actual_text(raw_owner, &leaf.marks)
                {
                    if let Some(lang) = elem_lang.filter(|&l| l != texts.language) {
                        texts.start(lang, languages);
                    }
                    if texts.declared.is_none() {
                        continue;
                    }
                    let Some(place) = leaf.union() else {
                        continue;
                    };
                    if seen_actual.insert(key) {
                        let has_non_ws = replacement.chars().any(|c| !c.is_whitespace());
                        match last.map_or(Between::Nothing, |last| between(last, place)) {
                            Between::Nothing => {}
                            Between::Space => {
                                texts.paragraph.words.add(' ');
                                if has_non_ws
                                    && texts.paragraph.shown > 0
                                    && texts.paragraph.shown < SHOWN
                                    && !texts.paragraph.start.ends_with(char::is_whitespace)
                                    && !replacement.starts_with(char::is_whitespace)
                                {
                                    texts.paragraph.start.push(' ');
                                    texts.paragraph.shown += 1;
                                }
                            }
                            Between::End => texts.end_block(),
                        }
                        if has_non_ws {
                            texts.paragraph.has_actual = true;
                            texts.paragraph.bounds = union(texts.paragraph.bounds, place);
                            texts.paragraph.add_str(&replacement);
                        } else {
                            texts.paragraph.words.add(' ');
                        }
                    } else if texts.paragraph.shown > 0 && texts.paragraph.has_actual {
                        texts.paragraph.bounds = union(texts.paragraph.bounds, place);
                    }
                    last = Some(place);
                    continue;
                }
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
                texts.paragraph.has_glyphs = true;
                texts.paragraph.bounds = union(texts.paragraph.bounds, place);
                for glyph in glyphs {
                    if let Some(s) = &glyph.text {
                        texts.paragraph.add_glyph_text(s);
                    }
                }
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
