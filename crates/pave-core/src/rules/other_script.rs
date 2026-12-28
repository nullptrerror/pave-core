// Copyright 2026 Matias Miranda Noriega (NullPtrError)
// SPDX-License-Identifier: MPL-2.0

//! Text in letters that its declared language is not written in, such as Russian text in a
//! document marked as English. Software would read it with the wrong voice. A script does not say
//! what language a text is in, and names need no other language, so this is a notice.

use crate::collector::IssueCollector;
use crate::content_model::{union, Leaf, LeafKind, Mark, PageContent};
use crate::fasthash::FastMap;
use crate::language::Tag;
use crate::models::{quoted, Bounds, Occurrence};
use crate::rules::readable::is_shown;
use crate::script::{Script, Scripts};
use crate::structure_model::StructureModel;
use std::sync::Arc;

/// How many letters in a row make a text rather than a name or a term. Only words count.
const LETTERS: usize = 15;
/// The same for Latin letters, which every language uses for many names and terms.
const LATIN_LETTERS: usize = 30;
/// The same for scripts in which a letter is a syllable or a word.
const SYLLABLES: usize = 10;
/// Fewer letters are a sign, as in a formula, rather than a word.
const WORD: usize = 3;
/// How much of a text the report shows, in characters.
const SHOWN: usize = 60;
/// Lines that are further apart than so many times their height are not one text.
const LINE_GAP: f64 = 1.5;
/// Strings on one line with a gap of at most this share of their height are one word.
const WORD_GAP: f64 = 0.15;

/// A declared language, or none, and the scripts that it is written in, if they are known.
pub(super) struct Language {
    pub(super) tag: String,
    scripts: Option<Scripts>,
}

/// The number of the language of texts for which none is declared.
pub(super) const UNDECLARED: usize = 0;
/// The number that stands for the language of elements with another text (`/ActualText`).
const REPLACED: usize = 1;

/// The languages that are declared for the texts, by number.
pub(super) struct Languages<'m> {
    model: &'m StructureModel<'m>,
    pub(super) all: Vec<Language>,
    numbers: FastMap<String, usize>,
    document: usize,
    elements: Vec<usize>,
}

impl<'m> Languages<'m> {
    pub(super) fn new(model: &'m StructureModel<'m>, document: Option<&str>) -> Self {
        let none = || Language {
            tag: String::new(),
            scripts: None,
        };
        let mut languages = Languages {
            model,
            all: vec![none(), none()],
            numbers: Default::default(),
            document: UNDECLARED,
            elements: Vec::with_capacity(model.elements.len()),
        };
        if let Some(number) = document.and_then(|tag| languages.number(tag)) {
            languages.document = number;
        }
        for (index, element) in model.elements.iter().enumerate() {
            // An element comes after the one that it is in.
            let around = element.parent.map(|parent| languages.elements[parent]);
            let number = if around == Some(REPLACED) || model.has_text_entry(index, b"ActualText") {
                REPLACED
            } else {
                let own = model.text_entry(index, b"Lang");
                own.and_then(|tag| languages.number(&tag))
                    .or(around)
                    .unwrap_or(languages.document)
            };
            languages.elements.push(number);
        }
        languages
    }

    /// The number of a language, if the tag declares one.
    fn number(&mut self, tag: &str) -> Option<usize> {
        if let Some(&number) = self.numbers.get(tag) {
            return Some(number);
        }
        if !Tag::read(tag).is_declaration() {
            return None;
        }
        let number = self.all.len();
        self.all.push(Language {
            tag: tag.to_string(),
            scripts: Scripts::of_language(tag),
        });
        self.numbers.insert(tag.to_string(), number);
        Some(number)
    }

    /// The number of the language of content with these marks, and the element that it is in.
    pub(super) fn of(&mut self, marks: &[Arc<Mark>]) -> (usize, Option<usize>) {
        for mark in marks.iter().rev() {
            let owner = mark.owner.as_deref().filter(|_| mark.mcid.is_some());
            if let Some(element) = owner.and_then(|owner| self.model.index_of(owner)) {
                return (self.elements[element], Some(element));
            }
            if let Some(tag) = mark.lang.as_deref().filter(|_| mark.tag == "Span") {
                if let Some(number) = self.number(tag) {
                    return (number, None);
                }
            }
        }
        (self.document, None)
    }
}

/// Letters in a row that their language is not written in: of one script, or of those that are
/// used together in East Asia.
#[derive(Default)]
struct Run {
    script: Option<Script>,
    scripts: Scripts,
    /// The letters of the words before the last one.
    letters: usize,
    word: Word,
    /// The start of the text, and how many characters it has.
    text: String,
    shown: usize,
    bounds: Option<Bounds>,
}

/// Characters without white space between them.
#[derive(Default)]
struct Word {
    letters: usize,
    /// The last character is one that is inside of addresses.
    joined: bool,
    is_address: bool,
}

impl Word {
    fn count(&self) -> usize {
        let is_word = self.letters >= WORD && !self.is_address;
        if is_word {
            self.letters
        } else {
            0
        }
    }
}

impl Run {
    /// Adds a character. White space, digits and signs belong to the text around them.
    fn add(&mut self, c: char, script: Option<Script>) {
        if let Some(script) = script {
            self.script = Some(script);
            self.scripts.add(script);
            self.word.letters += 1;
            self.word.is_address |= self.word.joined;
        } else if self.script.is_none() {
            return;
        }
        self.word.joined = self.word.letters > 0 && matches!(c, '.' | ':' | '/' | '@' | '_');
        if c.is_whitespace() {
            self.letters += std::mem::take(&mut self.word).count();
        }
        if self.shown < SHOWN {
            self.text.push(c);
            self.shown += 1;
        }
    }

    fn goes_on_with(&self, next: Script) -> bool {
        self.script
            .is_none_or(|script| script == next || script.has_syllables() && next.has_syllables())
    }

    fn is_text(&self) -> bool {
        let needed = match self.script {
            None => return false,
            Some(Script::Latin) => LATIN_LETTERS,
            Some(script) if script.has_syllables() => SYLLABLES,
            Some(_) => LETTERS,
        };
        self.letters + self.word.count() >= needed
    }
}

/// What there is between two strings that are painted one after the other.
pub(super) enum Between {
    Nothing,
    Space,
    /// The second one belongs to another text.
    End,
}

pub(super) fn between(last: Bounds, next: Bounds) -> Between {
    let height = next.top - next.bottom;
    let lines = (last.bottom - next.top).max(next.bottom - last.top);
    let gap = (next.left - last.right).max(last.left - next.right);
    if lines > LINE_GAP * height {
        Between::End
    } else if lines >= 0.0 || gap > WORD_GAP * height {
        Between::Space
    } else {
        Between::Nothing
    }
}

pub(super) fn is_read(leaf: &Leaf) -> bool {
    leaf.kind == LeafKind::Text
        && !leaf.artifact
        && is_shown(leaf)
        && leaf.marks.iter().all(|mark| mark.actual_text.is_none())
}

/// Checks `language-script`: text has letters that its declared language is written in.
pub fn check_other_scripts(
    model: &StructureModel,
    pages: &[PageContent],
    document: Option<&str>,
    collector: &mut IssueCollector,
) {
    let mut languages = Languages::new(model, document);
    for page in pages {
        let mut report = |run: Run, language: &Language| {
            if run.is_text() {
                let place = Occurrence::at(Some(page.page_number), run.bounds);
                collector.add_issue(
                    "language-script/other",
                    "Text is not in the script of its declared language",
                    "warning",
                    &["quality"],
                    place.about(format!(
                        "/Lang is {}, but this is in {} script: {}",
                        quoted(&language.tag),
                        run.scripts.names(),
                        quoted(&run.text),
                    )),
                );
            }
        };
        let mut run = Run::default();
        let mut current = (UNDECLARED, None);
        let mut marks: Option<*const [Arc<Mark>]> = None;
        let mut last: Option<Bounds> = None;
        for leaf in page.leaves.iter().filter(|leaf| is_read(leaf)) {
            if marks != Some(Arc::as_ptr(&leaf.marks)) {
                marks = Some(Arc::as_ptr(&leaf.marks));
                let next = languages.of(&leaf.marks);
                if next != current {
                    report(std::mem::take(&mut run), &languages.all[current.0]);
                    current = next;
                }
            }
            let language = &languages.all[current.0];
            let Some(usual) = language.scripts else {
                continue;
            };
            for (i, place) in leaf.rects.iter().enumerate() {
                let (Some(glyphs), &Some(place)) = (leaf.strings.get(i), place) else {
                    continue;
                };
                match last.map_or(Between::Nothing, |last| between(last, place)) {
                    Between::Nothing => {}
                    Between::Space => run.add(' ', None),
                    Between::End => report(std::mem::take(&mut run), language),
                }
                last = Some(place);
                let texts = glyphs.iter().filter_map(|glyph| glyph.text.as_deref());
                for c in texts.flat_map(str::chars) {
                    let script = Script::of(c);
                    if let Some(script) = script {
                        let is_usual = usual.has(script);
                        // A letter in the usual script can only end a run, never start one.
                        if run.script.is_some() && (is_usual || !run.goes_on_with(script)) {
                            report(std::mem::take(&mut run), language);
                        }
                        if is_usual {
                            continue;
                        }
                        run.bounds = union(run.bounds, place);
                    }
                    run.add(c, script);
                }
            }
        }
        report(run, &languages.all[current.0]);
    }
}
