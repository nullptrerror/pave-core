// Copyright 2026 Matias Miranda Noriega (NullPtrError)
// SPDX-License-Identifier: MPL-2.0

//! Prints the tags of a page with their text, in the order in which a screen reader reads them, and
//! then what it leaves out. Compare this with the page to see what is wrong with it. This is not a
//! report: no rule of PAVE plays a role here.
//!
//! ```text
//! cargo run --release -p pave-core --example page_tags -- <file> <page number>
//! ```
//!
//! The numbers are the left, bottom, right and top side of a place, as in `accuracy/judged.json`.

use lopdf::{Dictionary, Document, ObjectId};
use pave_core::content_model::{self, union, union_all, Leaf, LeafKind, PageContent};
use pave_core::context::ValidationContext;
use pave_core::pdf_utils::{
    get_dict, get_dict_entry, get_rect_resolved, get_str, load_document_bounded,
};
use pave_core::structure_model::{ContentRef, Kid, StructureModel};
use pave_core::Bounds;
use std::collections::{HashMap, HashSet};

/// A wider gap, in heights of the text, stands for a space.
const SPACE: f64 = 0.15;

struct Page<'a> {
    content: &'a PageContent,
    model: &'a StructureModel<'a>,
}

fn place(bounds: Option<Bounds>) -> String {
    let sides = |b: Bounds| [b.left, b.bottom, b.right, b.top].map(|side| side.round() as i64);
    bounds.map_or(String::new(), |bounds| format!(" {:?}", sides(bounds)))
}

/// The dictionary above a field.
fn parent<'a>(doc: &'a Document, dict: &'a Dictionary) -> Option<&'a Dictionary> {
    get_dict(doc, get_dict_entry(doc, dict, b"Parent")?)
}

/// The kind of a link, field or comment with its texts and its place.
fn annotation(doc: &Document, dict: &Dictionary) -> String {
    let name = |key| get_dict_entry(doc, dict, key).and_then(|name| name.as_name().ok());
    let kind = String::from_utf8_lossy(name(b"Subtype").unwrap_or(b"object"));
    let text = |dict, key: &str| get_dict_entry(doc, dict, key.as_bytes()).and_then(get_str);
    // A button of a group has its names in the field above it.
    let inherited = |key| {
        let mut fields = std::iter::successors(Some(dict), |dict| parent(doc, dict)).take(8);
        fields.find_map(|field| text(field, key))
    };
    let action = get_dict_entry(doc, dict, b"A").and_then(|action| get_dict(doc, action));
    let texts = [
        ("Contents", text(dict, "Contents")),
        ("TU", inherited("TU")),
        ("T", inherited("T")),
        ("URI", action.and_then(|action| text(action, "URI"))),
    ];
    let texts = texts
        .into_iter()
        .filter_map(|(key, text)| Some(format!(" {key} {:?}", text?)));
    let rect = dict.get(b"Rect").ok();
    let sides = rect.and_then(|rect| get_rect_resolved(doc, rect));
    let bounds = sides.map(|[left, bottom, right, top]| Bounds {
        left: left.min(right),
        bottom: bottom.min(top),
        right: left.max(right),
        top: bottom.max(top),
    });
    format!("{kind}{}{}", texts.collect::<String>(), place(bounds))
}

/// What some leaves show, as a text in quotation marks and the numbers of pictures and drawings.
fn shown<'l>(leaves: impl Iterator<Item = &'l Leaf>) -> String {
    let (mut text, mut images, mut drawings) = (String::new(), 0, 0);
    let mut last: Option<Bounds> = None;
    for leaf in leaves {
        match leaf.kind {
            LeafKind::Image => images += 1,
            LeafKind::Path | LeafKind::Shading => drawings += 1,
            LeafKind::Form => {}
            LeafKind::Text => {
                for (string, glyphs) in leaf.strings.iter().enumerate() {
                    let next = leaf.bounds(string);
                    let is_apart = last.zip(next).is_some_and(|(last, next)| {
                        let gap = (next.left - last.right).max(last.left - next.right);
                        let below = last.bottom.max(next.bottom) >= last.top.min(next.top);
                        below || gap > SPACE * next.height()
                    });
                    if is_apart && !text.ends_with(' ') {
                        text.push(' ');
                    }
                    last = next.or(last);
                    let glyphs = glyphs.unwrap_or_default().iter();
                    text.extend(glyphs.map(|glyph| glyph.text.as_deref().unwrap_or("\u{FFFD}")));
                }
            }
        }
    }
    let counted = |count, name| match count {
        0 => String::new(),
        _ => format!(" ({count} {name})"),
    };
    let text = match text.trim() {
        "" => String::new(),
        text => format!(" {text:?}"),
    };
    [
        text,
        counted(images, "images"),
        counted(drawings, "drawings"),
    ]
    .concat()
}

impl Page<'_> {
    /// The name of a sequence of an element, if it is on this page.
    fn key(&self, content: &ContentRef) -> Option<(Option<ObjectId>, i64)> {
        let ContentRef::Mcid {
            page, stream, mcid, ..
        } = content
        else {
            return None;
        };
        let is_here = *page == Some(self.content.page_number);
        is_here.then_some((*stream, *mcid))
    }

    /// What a sequence of an element shows, if it is on this page.
    fn sequence(&self, content: &ContentRef) -> Option<(String, Option<Bounds>)> {
        let (stream, mcid) = self.key(content)?;
        let leaves = self.content.sequence_leaves(stream, mcid);
        let leaves = leaves
            .into_iter()
            .flatten()
            .map(|&l| &self.content.leaves[l]);
        let own = self.content.sequence_text(stream, mcid);
        let own = own.map_or(String::new(), |own| format!(" replaced by {own:?}"));
        let bounds = union_all(leaves.clone().filter_map(Leaf::union));
        Some((shown(leaves) + &own, bounds))
    }

    fn object(&self, content: &ContentRef) -> Option<String> {
        let ContentRef::Objr { page, object, .. } = content else {
            return None;
        };
        if *page != Some(self.content.page_number) {
            return None;
        }
        let doc = self.model.doc;
        let dict = get_dict(doc, doc.get_object(*object).ok()?)?;
        Some(format!("-> {}", annotation(doc, dict)))
    }

    /// The links, fields and comments of the page that are in no element.
    fn untagged_annotations(&self, page: ObjectId) -> Vec<String> {
        let doc = self.model.doc;
        let contents = self.model.elements.iter().flat_map(|e| &e.content);
        let tagged: Vec<ObjectId> = contents
            .filter_map(|content| match content {
                ContentRef::Objr { object, .. } => Some(*object),
                _ => None,
            })
            .collect();
        let page = doc
            .get_object(page)
            .ok()
            .and_then(|page| get_dict(doc, page));
        let list = page.and_then(|page| get_dict_entry(doc, page, b"Annots"));
        let list = list.and_then(|list| list.as_array().ok());
        let others = list.into_iter().flatten().filter(|one| {
            let id = one.as_reference().ok();
            !id.is_some_and(|id| tagged.contains(&id))
        });
        others
            .filter_map(|one| Some(format!("  {}", annotation(doc, get_dict(doc, one)?))))
            .collect()
    }

    /// The lines for the element `index` and those in it, or none if it has nothing on this page.
    fn element(&self, index: usize, depth: usize, lines: &mut Vec<String>) -> bool {
        let element = &self.model.elements[index];
        let at = lines.len();
        lines.push(String::new());
        let mut is_here = false;
        let (mut texts, mut bounds) = (String::new(), None);
        // What comes after a kid has a line of its own, so that the order can be seen.
        let mut later: Option<Option<usize>> = None;
        for kid in &element.kids {
            let content = match *kid {
                Kid::Element(kid) => {
                    if self.element(kid, depth + 1, lines) {
                        is_here = true;
                        later = Some(None);
                    }
                    continue;
                }
                Kid::Content(content) => &element.content[content],
            };
            if let Some(object) = self.object(content) {
                lines.push(format!("{}{object}", "  ".repeat(depth + 1)));
                is_here = true;
                later = Some(None);
            }
            let Some((text, place)) = self.sequence(content) else {
                continue;
            };
            is_here = true;
            let Some(line) = &mut later else {
                texts.push_str(&text);
                bounds = place.map_or(bounds, |place| union(bounds, place));
                continue;
            };
            let line = *line.get_or_insert_with(|| {
                lines.push(format!("{}...", "  ".repeat(depth + 1)));
                lines.len() - 1
            });
            lines[line].push_str(&text);
        }
        if !is_here {
            lines.truncate(at);
            return false;
        }
        let mut line = format!("{}{}", "  ".repeat(depth), element.role);
        if element.role != element.mapped {
            line.push_str(&format!(" (= {})", element.mapped));
        }
        for key in ["Scope", "ColSpan", "RowSpan", "ListNumbering"] {
            let value = self.model.attribute(index, key.as_bytes());
            let number = |value: &lopdf::Object| value.as_i64().ok().map(|n| n.to_string());
            let name = |value: &lopdf::Object| {
                Some(String::from_utf8_lossy(value.as_name().ok()?).into_owned())
            };
            if let Some(value) = value.and_then(|value| number(value).or_else(|| name(value))) {
                line.push_str(&format!(" {key}={value}"));
            }
        }
        for key in ["Alt", "ActualText", "E", "Lang"] {
            if let Some(text) = self.model.text_entry(index, key.as_bytes()) {
                line.push_str(&format!(" {key}={text:?}"));
            }
        }
        lines[at] = line + &texts + &place(bounds);
        true
    }

    /// The leaves that are in no element, line by line. A sequence can have a number that no
    /// element uses.
    fn others(&self, are_artifacts: bool) -> Vec<String> {
        let contents = self.model.elements.iter().flat_map(|e| &e.content);
        let keys = contents.filter_map(|content| self.key(content));
        let sequences =
            keys.filter_map(|(stream, mcid)| self.content.sequence_leaves(stream, mcid));
        let tagged: HashSet<usize> = sequences.flatten().copied().collect();
        let leaves = self.content.leaves.iter().enumerate();
        let leaves = leaves.filter(|(index, leaf)| {
            let is_kind = leaf.kind != LeafKind::Form && leaf.artifact == are_artifacts;
            is_kind && !tagged.contains(index)
        });
        let leaves = leaves.map(|(_, leaf)| leaf);
        let mut rows: Vec<(Option<Bounds>, Vec<&Leaf>)> = Vec::new();
        let mut row_of: HashMap<Option<i64>, usize> = HashMap::new();
        for leaf in leaves {
            let bounds = leaf.union();
            let is_text = leaf.kind == LeafKind::Text;
            let line = bounds.filter(|_| is_text).map(|b| b.bottom.round() as i64);
            let row = *row_of.entry(line).or_insert(rows.len());
            if row == rows.len() {
                rows.push((None, Vec::new()));
            }
            rows[row].0 = bounds.map_or(rows[row].0, |bounds| union(rows[row].0, bounds));
            rows[row].1.push(leaf);
        }
        let rows = rows.into_iter();
        let lines = rows.map(|(bounds, row)| (shown(row.into_iter()), bounds));
        let lines = lines.filter(|(text, _)| !text.is_empty());
        lines
            .map(|(text, bounds)| format!(" {text}{}", place(bounds)))
            .collect()
    }
}

fn main() -> Result<(), String> {
    let mut args = std::env::args().skip(1);
    let path = args.next().ok_or("A file is missing.")?;
    let number: u32 = args
        .next()
        .ok_or("The number of a page is missing.")?
        .parse()
        .map_err(|e| format!("This is no page number: {e}"))?;
    let bytes = std::fs::read(path).map_err(|e| e.to_string())?;
    let doc = load_document_bounded(&bytes).map_err(|e| e.to_string())?;
    let ctx = ValidationContext::new(&doc)?;
    let ids: Vec<_> = ctx.pages.values().copied().collect();
    let pages = content_model::load(&doc, &ids);
    let role_map = ctx.role_map.clone();
    let model = StructureModel::new(&doc, ctx.struct_tree_root, role_map, &ctx.pages, &pages);
    let content = pages.iter().find(|page| page.page_number == number);
    let content = content.ok_or("The file has no such page.")?;
    let page = Page {
        content,
        model: &model,
    };
    let bounds = content.crop_box.or(content.media_box);
    println!("Page {number} of {}{}", pages.len(), place(bounds));
    let mut lines = Vec::new();
    for index in 0..model.elements.len() {
        if model.elements[index].parent.is_none() {
            page.element(index, 0, &mut lines);
        }
    }
    println!("\nTags\n\n{}", lines.join("\n"));
    println!("\nArtifacts\n\n{}", page.others(true).join("\n"));
    let mut others = page.others(false);
    others.extend(page.untagged_annotations(ctx.pages[&number]));
    println!("\nNot tagged\n\n{}", others.join("\n"));
    Ok(())
}
