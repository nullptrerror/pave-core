// Copyright 2026 Matias Miranda Noriega (NullPtrError)
// SPDX-License-Identifier: MPL-2.0

//! `role-map-meaning` (ISO 14289-1, 7.1; Matterhorn 02-002; WCAG 2.2, 1.3.1): a custom type has to
//! stand for a standard type with the same meaning. Programs name the types after the styles of
//! the source document. If the author gave a text the style "Heading 1" and the type is mapped to
//! P, no screen reader says that it is a heading.
//!
//! "Title" and types for lists are left out. PDF 1.7 has no type for the title of a document, and
//! "List Paragraph" is a common style for text that is in no list.

use crate::collector::IssueCollector;
use crate::content_model::PageContent;
use crate::fasthash::FastMap;
use crate::models::quoted;
use crate::rules::lists::start_of_text;
use crate::rules::untagged_headings::is_caption;
use crate::structure_model::StructureModel;

/// What Word calls its headings in different languages, in front of their level, and the tag.
const HEADINGS: [&str; 24] = [
    "h",
    "heading",
    "überschrift",
    "titre",
    "título",
    "titulo",
    "titolo",
    "titlu",
    "kop",
    "rubrik",
    "overskrift",
    "otsikko",
    "nagłówek",
    "nadpis",
    "naslov",
    "címsor",
    "başlık",
    "cabeçalho",
    "заголовок",
    "επικεφαλίδα",
    "見出し",
    "标题",
    "標題",
    "제목",
];
const CAPTIONS: [&str; 5] = [
    "caption",
    "beschriftung",
    "légende",
    "didascalia",
    "bijschrift",
];
/// A longer text is a paragraph, whatever its style is called. So is a sentence.
const LONGEST: usize = 120;

/// What a text is by the name of its style.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Style {
    Heading,
    Caption,
}

impl Style {
    fn of(name: &str) -> Option<Self> {
        let name = name.to_lowercase();
        // A line in a table of contents is no heading and no caption.
        if name.contains("toc") {
            return None;
        }
        if says_heading(&name) {
            Some(Self::Heading)
        } else if CAPTIONS.iter().any(|caption| name.contains(caption)) {
            Some(Self::Caption)
        } else {
            None
        }
    }

    /// Whether an element of this type says it already, for all that is in it.
    fn is_said_by(self, tag: &str) -> bool {
        match self {
            Self::Heading => {
                matches!(tag, "TOC" | "TOCI" | "Artifact")
                    || tag.starts_with('H') && tag[1..].bytes().all(|b| b.is_ascii_digit())
            }
            Self::Caption => matches!(tag, "Caption" | "Artifact"),
        }
    }
}

/// Whether `name`, in small letters, is the name of a heading with its level, such as "heading 1"
/// or "h2_blue". PDF 1.7 has no type for a heading below level 6, and a P is right for it.
fn says_heading(name: &str) -> bool {
    let Some(at) = name.find(|c: char| c.is_ascii_digit()) else {
        return false;
    };
    let (word, level) = name.split_at(at);
    let word = word.trim_matches([' ', '_', '-', '.']);
    let mut level = level.chars();
    matches!(level.next(), Some('1'..='6'))
        && !level.next().is_some_and(char::is_alphanumeric)
        && HEADINGS.contains(&word)
}

/// Whether one of the first two words has a digit, after a letter: "Figure 2", "Fig.3" or "図 1".
fn has_number_after_word(text: &str) -> bool {
    let mut words = text.split_whitespace().take(2);
    text.starts_with(char::is_alphabetic) && words.any(|word| word.contains(char::is_numeric))
}

/// Whether the type `role` has the name of a heading.
pub(super) fn is_heading_name(role: &str) -> bool {
    Style::of(role) == Some(Style::Heading)
}

pub fn check_type_names(
    model: &StructureModel,
    pages: &[PageContent],
    part: u32,
    collector: &mut IssueCollector,
) {
    let standards: &[&str] = if part == 1 {
        &["pdfua", "wcag"]
    } else {
        &["wcag"]
    };
    let mut styles: FastMap<&str, Option<Style>> = Default::default();
    for (index, element) in model.elements.iter().enumerate() {
        if element.role == element.mapped {
            continue;
        }
        let style = styles.entry(&element.role);
        let Some(style) = *style.or_insert_with(|| Style::of(&element.role)) else {
            continue;
        };
        let mut above = std::iter::successors(Some(index), |&at| model.elements[at].parent);
        if above.any(|at| style.is_said_by(&model.elements[at].mapped)) {
            collector.record_pass_of("role-map-meaning", standards);
            continue;
        }
        if element.mapped != "P" || element.pdf2_type().is_some() {
            continue;
        }
        // Each character has up to four bytes.
        let text = start_of_text(model, index, pages, 4 * LONGEST + 4);
        let text = text.trim();
        let is_sentence = text.ends_with(['.', ',', ';']) || text.starts_with('•');
        if text.is_empty() || text.chars().nth(LONGEST).is_some() || is_sentence {
            continue;
        }
        // Some people choose a style for its looks. In all languages, the caption of a figure or
        // table starts with a word and a number.
        let is_other = match style {
            Style::Heading => is_caption(text),
            Style::Caption => !has_number_after_word(text),
        };
        if is_other {
            continue;
        }
        let (id, caption) = match style {
            Style::Heading => (
                "role-map-meaning/heading",
                "Type with the name of a heading is mapped to a paragraph",
            ),
            Style::Caption => (
                "role-map-meaning/caption",
                "Type with the name of a caption is mapped to a paragraph",
            ),
        };
        let context = format!("{} is a P: {}", quoted(&element.role), quoted(text));
        let place = model.named(index, model.location(index)).about(context);
        collector.add_issue(id, caption, "warning", standards, place);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_say_what_a_text_is() {
        for (name, style) in [
            ("heading 1", Style::Heading),
            ("HEADING_3", Style::Heading),
            ("h3-LMS-TASK", Style::Heading),
            ("Heading_1_-_Numbered", Style::Heading),
            ("Heading 1,h1", Style::Heading),
            ("Überschrift 2", Style::Heading),
            ("見出し 1", Style::Heading),
            ("Caption", Style::Caption),
            ("FigureCaption__Text_", Style::Caption),
        ] {
            assert_eq!(Style::of(name), Some(style), "{name}");
        }
        for name in [
            "",
            "1",
            "H",
            "Heading",
            "Heading 0",
            "H7",
            "Heading 10",
            "Heading_1_TOC",
            "H2O",
            "Title",
            "Table_Heading_1",
            "List Bullet 2",
            "Body",
        ] {
            assert_eq!(Style::of(name), None, "{name}");
        }
    }
}
