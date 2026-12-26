// Copyright 2026 Matias Miranda Noriega (NullPtrError)
// SPDX-License-Identifier: MPL-2.0

//! Custom types whose names say what they are, as word processors and layout programs write them.
use super::builder::{name, Doc};
use lopdf::ObjectId;

/// A document whose first text is a real heading, with a next free line.
struct Page {
    d: Doc,
    y: f32,
}

impl Page {
    fn new() -> Page {
        let mut d = Doc::new();
        let title = d.elem(None, "H1");
        d.text(title, 0, 72.0, 720.0, 18.0, "How to plant a tree");
        Page { d, y: 700.0 }
    }

    /// Adds an element of a custom type that is mapped to `standard`.
    fn add(&mut self, parent: Option<ObjectId>, custom: &str, standard: &str, text: &str) {
        self.d.role_map.set(custom, name(standard));
        let element = self.d.elem(parent, custom);
        self.y -= 24.0;
        self.d.text(element, 0, 72.0, self.y, 12.0, text);
    }
}

/// Headings and captions that the role map turns into paragraphs.
pub fn hidden() -> Vec<u8> {
    let mut page = Page::new();
    page.add(None, "heading 1", "P", "Before you start");
    page.add(None, "Heading_2_-_Numbered", "P", "1. The tools");
    // One type leads to the other.
    page.d.role_map.set("Textkörper", name("P"));
    page.add(None, "Überschrift 3", "Textkörper", "The spade");
    page.add(None, "h4-tasks", "P", "Clean it");
    page.add(None, "Caption,Figure", "P", "Figure 1: A spade");
    page.add(None, "Figure_Caption", "P", "Figure 2: A tree");
    page.d.finish()
}

/// Types with such names that are mapped right, stand for something else, or are in an element that
/// says what they are.
pub fn right() -> Vec<u8> {
    let mut page = Page::new();
    page.add(None, "Heading 2", "H2", "Before you start");
    page.add(None, "Title", "P", "A guide for beginners");
    page.add(None, "Heading_1_TOC", "P", "Contents");
    page.add(None, "Table_Heading", "P", "Tools and prices");
    page.add(None, "H2O", "P", "Water it well");
    page.add(None, "Heading 10", "P", "Style number ten");
    // Styles that somebody has used for their looks.
    page.add(None, "heading 2", "P", "Table 1-2: Trees");
    page.add(None, "Figure_Caption", "P", "5.6 Trees on streets");
    page.add(None, "Caption,Figure", "P", "Evergreen");
    page.add(None, "Heading 3", "P", " ");
    // There is no type for a heading of this level.
    page.add(None, "H7", "P", "Wooden handles");
    page.add(None, "Heading 5", "P", "Roots are short in the first year.");
    let sentence =
        "A tree needs water each week of its first summer, and each month until it is three";
    page.add(
        None,
        "Heading 5",
        "P",
        &format!("{sentence} years old, because its roots are short"),
    );
    let paragraph = page.d.elem(None, "P");
    page.add(
        Some(paragraph),
        "Heading 4",
        "Span",
        "Like a heading, but in a line",
    );
    let table = page.d.elem(None, "Table");
    let caption = page.d.elem(Some(table), "Caption");
    page.add(Some(caption), "Caption Text", "P", "Table 1: Trees");
    let row = page.d.elem(Some(table), "TR");
    let cell = page.d.elem(Some(row), "TD");
    page.y -= 24.0;
    page.d.text(cell, 0, 72.0, page.y, 12.0, "Oak");
    page.d.finish()
}
