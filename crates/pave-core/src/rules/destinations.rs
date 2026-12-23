// Copyright 2026 Matias Miranda Noriega (NullPtrError)
// SPDX-License-Identifier: MPL-2.0

//! Where links lead in the document (ISO 32000-1, 12.3.2, and ISO 32000-2, 12.3.2.3).

use crate::models::Bounds;
use crate::pdf_utils::{get_array, get_dict, get_dict_entry, get_name_string, get_number};
use crate::pdf_utils::{name_tree, resolve};
use crate::structure_model::StructureModel;
use lopdf::{Dictionary, Document, Object};
use std::cell::OnceCell;
use std::collections::HashMap;

/// How far a target can be from what it shows, in points.
const NEAR: f64 = 4.0;

/// The place that a destination shows.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct Target {
    pub page: u32,
    /// The upper edge of the place. Without one, the destination shows the page.
    pub top: Option<f64>,
    left: Option<f64>,
    /// The right and the lower edge, if the destination gives an area.
    end: Option<(f64, f64)>,
}

impl Target {
    /// Reads an explicit destination. Its first item is a page, or a structure element.
    fn read(model: &StructureModel, destination: &[Object]) -> Option<Target> {
        let first = destination.first()?;
        let Some(page) = model.page_number(first.as_reference().ok()?) else {
            return Target::of_element(model, model.node(first)?.index?);
        };
        let value = |at: usize| {
            destination
                .get(at)
                .and_then(|value| resolve(model.doc, value))
        };
        let number = |at: usize| value(at).and_then(get_number);
        let (left, top, end) = match value(1).and_then(get_name_string).as_deref() {
            Some("XYZ") => (number(2), number(3), None),
            Some("FitH" | "FitBH") => (None, number(2), None),
            Some("FitR") => (number(2), number(5), number(4).zip(number(3))),
            _ => (None, None, None),
        };
        Some(Target {
            page,
            top,
            left,
            end,
        })
    }

    fn of_element(model: &StructureModel, element: usize) -> Option<Target> {
        let page = model.first_page(element)?;
        let place = model.pages(element).bounds_on(page);
        Some(Target {
            page,
            top: place.map(|place| place.top.max(place.bottom)),
            left: place.map(|place| place.left.min(place.right)),
            end: place.map(|p| (p.left.max(p.right), p.top.min(p.bottom))),
        })
    }

    /// Whether this is the place of content with these bounds on its page.
    pub fn is_at(&self, place: Bounds) -> bool {
        let Some(top) = self.top else {
            return false;
        };
        // Without an area, the place is the corner of a window. Many programs give the edge of the
        // page as its left edge.
        let left = self.left.unwrap_or(f64::NEG_INFINITY);
        let (right, bottom) = self.end.unwrap_or((f64::INFINITY, top));
        place.left.max(place.right) > left - NEAR
            && place.left.min(place.right) < right + NEAR
            && place.top.max(place.bottom) > bottom - NEAR
            && place.top.min(place.bottom) < top + NEAR
    }
}

/// The destinations of a document. Those with a name are read when one of them is needed.
pub(crate) struct Destinations<'a> {
    doc: &'a Document,
    catalog: &'a Dictionary,
    named: OnceCell<HashMap<&'a [u8], &'a Object>>,
}

impl<'a> Destinations<'a> {
    pub fn new(doc: &'a Document, catalog: &'a Dictionary) -> Self {
        let named = OnceCell::new();
        Self {
            doc,
            catalog,
            named,
        }
    }

    fn named(&self, name: &[u8]) -> Option<&'a Object> {
        let read = || {
            let old = get_dict_entry(self.doc, self.catalog, b"Dests");
            let old = old.and_then(|names| get_dict(self.doc, names));
            let old = old.into_iter().flat_map(|names| names.iter());
            let old = old.map(|(name, destination)| (name.as_slice(), destination));
            let mut named = HashMap::new();
            for (name, destination) in old.chain(name_tree(self.doc, self.catalog, b"Dests")) {
                named.entry(name).or_insert(destination);
            }
            named
        };
        self.named.get_or_init(read).get(name).copied()
    }

    /// What `destination` or its name stands for: an array or a dictionary with one.
    pub fn resolve(&self, destination: &'a Object) -> Option<&'a Object> {
        match resolve(self.doc, destination)? {
            Object::Name(name) => resolve(self.doc, self.named(name)?),
            Object::String(name, _) => resolve(self.doc, self.named(name)?),
            object => Some(object),
        }
    }

    /// The array that `destination` stands for.
    fn explicit(&self, destination: &'a Object) -> Option<&'a Vec<Object>> {
        match self.resolve(destination)? {
            Object::Array(array) => Some(array),
            Object::Dictionary(named) => {
                let array = named.get_opt(b"D").or_else(|| named.get_opt(b"SD"))?;
                get_array(self.doc, array)
            }
            _ => None,
        }
    }

    /// The place in this document that an annotation leads to, or `Some(None)` if there is no such
    /// place. `None` is for annotations that are no links, or that lead elsewhere.
    pub fn of_link(
        &self,
        model: &StructureModel<'a>,
        annotation: &'a Dictionary,
    ) -> Option<Option<Target>> {
        let is = |dict: &Dictionary, key: &[u8], name: &str| {
            let value = get_dict_entry(self.doc, dict, key).and_then(get_name_string);
            value.as_deref() == Some(name)
        };
        if !is(annotation, b"Subtype", "Link") {
            return None;
        }
        let action = get_dict_entry(self.doc, annotation, b"A").and_then(|a| get_dict(self.doc, a));
        let destination = match action.filter(|action| is(action, b"S", "GoTo")) {
            Some(action) => action.get_opt(b"D").or_else(|| action.get_opt(b"SD")),
            None => annotation.get_opt(b"Dest"),
        }?;
        let explicit = self.explicit(destination);
        Some(explicit.and_then(|destination| Target::read(model, destination)))
    }
}
