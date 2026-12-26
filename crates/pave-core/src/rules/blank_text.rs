// Copyright 2026 Matias Miranda Noriega (NullPtrError)
// SPDX-License-Identifier: MPL-2.0

//! `actual-text/blank` (Quality): words that everybody sees have a blank as their replacement text
//! (`/ActualText`), so a screen reader says nothing there. A blank is right for a hyphen at the end
//! of a line, for the dots before a page number, or for a label that is the name of a field too.

use crate::collector::IssueCollector;
use crate::content_model::{LeafKind, Mark, PageContent};
use crate::context::ValidationContext;
use crate::models::Occurrence;
use crate::pdf_utils::{get_dict, get_str, inherited_field_entry};
use crate::rules::annotations::is_type;
use crate::rules::fonts::invisible;
use crate::rules::readable::is_shown;
use crate::rules::text_runs::TextRun;
use crate::structure_model::StructureModel;
use std::sync::Arc;

const QUALITY: &[&str] = &["quality"];
/// So many letters or digits next to each other are a word.
const WORD: usize = 2;

/// What stands for the content of an element or of a sequence.
#[derive(Clone, Copy, PartialEq)]
enum Replacement {
    Nothing,
    Blank,
    /// Another text, or the one of a picture, which has checks of its own.
    Other,
}

impl Replacement {
    /// Some programs write an empty text for none.
    fn of(text: Option<&str>) -> Self {
        match text {
            None | Some("") => Replacement::Nothing,
            Some(text) if text.chars().all(char::is_whitespace) => Replacement::Blank,
            Some(_) => Replacement::Other,
        }
    }
}

/// What stands for each element: the outermost replacement counts.
fn of_elements(model: &StructureModel) -> Vec<Replacement> {
    let mut found: Vec<Replacement> = Vec::with_capacity(model.elements.len());
    for (index, element) in model.elements.iter().enumerate() {
        // An element comes after the one that it is in.
        let around = element.parent.map(|parent| found[parent]);
        let own = || {
            let is_picture = matches!(element.mapped.as_str(), "Figure" | "Formula");
            if is_picture || model.has_visible_text(index, b"Alt") {
                return Replacement::Other;
            }
            let has_text = model.has_text_entry(index, b"ActualText");
            let text = has_text.then(|| model.text_entry(index, b"ActualText"));
            Replacement::of(text.flatten().as_deref())
        };
        let around = around.filter(|&around| around != Replacement::Nothing);
        found.push(around.unwrap_or_else(own));
    }
    found
}

/// What stands for content with these marks.
fn of_marks(model: &StructureModel, elements: &[Replacement], marks: &[Arc<Mark>]) -> Replacement {
    let owner = marks.iter().rev().find_map(|mark| {
        let owner = mark.owner.as_deref().filter(|_| mark.mcid.is_some());
        owner.and_then(|owner| model.index_of(owner))
    });
    let Some(owner) = owner else {
        return Replacement::Nothing;
    };
    if elements[owner] != Replacement::Nothing {
        return elements[owner];
    }
    let all = marks.iter().map(|mark| {
        let alt = Replacement::of(mark.alt.as_deref());
        match alt {
            Replacement::Other => alt,
            _ => Replacement::of(mark.actual_text.as_deref()),
        }
    });
    let mut all = all.filter(|&one| one != Replacement::Nothing);
    all.next().unwrap_or(Replacement::Nothing)
}

fn has_word(text: &str) -> bool {
    let mut next = 0;
    text.chars().any(|c| {
        next = if c.is_alphanumeric() { next + 1 } else { 0 };
        next == WORD
    })
}

/// The words of a text, in small letters and with one blank between them.
fn words(text: &str) -> String {
    let parts = text.split(|c: char| !c.is_alphanumeric());
    let parts: Vec<_> = parts.filter(|part| !part.is_empty()).collect();
    parts.join(" ").to_lowercase()
}

/// The names of the fields on a page (`/TU`), which readers hear when they come to a field.
fn field_names(ctx: &ValidationContext, page: u32) -> Vec<String> {
    let page = ctx.pages.get(&page);
    let page = page.and_then(|&id| ctx.doc.get_dictionary(id).ok());
    let annotations = page.map(|page| ctx.page_annotations(page));
    let annotations = annotations.unwrap_or_default().iter();
    let widgets = annotations.filter_map(|annotation| get_dict(ctx.doc, annotation));
    let widgets = widgets.filter(|annotation| is_type(ctx.doc, annotation, b"Widget"));
    let names = widgets.filter_map(|widget| inherited_field_entry(ctx.doc, widget, b"TU"));
    names.filter_map(get_str).map(|name| words(&name)).collect()
}

/// Checks that no blank stands for words.
pub fn check_blank_text(
    ctx: &ValidationContext,
    model: &StructureModel,
    pages: &[PageContent],
    collector: &mut IssueCollector,
) {
    if !model.has_root() {
        return;
    }
    let elements = of_elements(model);
    for page in pages {
        let mut run = TextRun::default();
        let mut names: Option<Vec<String>> = None;
        let mut report = |place: Option<Occurrence>| {
            let Some(place) = place else { return };
            let text = place.context.as_deref().unwrap_or_default();
            if !has_word(text) {
                return;
            }
            let names = names.get_or_insert_with(|| field_names(ctx, page.page_number));
            let text = words(text);
            if names.iter().any(|name| name.contains(&text)) {
                collector.record_pass(QUALITY);
                return;
            }
            collector.add_issue(
                "actual-text/blank",
                "The replacement text (/ActualText) of words is blank, so nobody hears them",
                "warning",
                QUALITY,
                place,
            );
        };
        // Leaves with the same marks follow each other.
        let mut last = (std::ptr::null(), Replacement::Nothing);
        for leaf in &page.leaves {
            if leaf.kind != LeafKind::Text || leaf.artifact {
                continue;
            }
            if last.0 != leaf.marks.as_ptr() {
                last = (leaf.marks.as_ptr(), of_marks(model, &elements, &leaf.marks));
            }
            if last.1 != Replacement::Blank || !is_shown(leaf) || invisible(leaf) {
                continue;
            }
            for string in 0..leaf.strings.len() {
                report(run.add(page.page_number, leaf, string));
            }
        }
        report(run.take(page.page_number));
    }
}
