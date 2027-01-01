// Copyright 2026 Matias Miranda Noriega (NullPtrError)
// SPDX-License-Identifier: MPL-2.0

//! `/RoleMap` and namespaces: which standard structure type a type stands for (ISO 32000-1,
//! 14.7.3; ISO 32000-2, 14.7.4 and 14.8.6).

use crate::pdf_utils::{get_array, get_dict, get_dict_entry, get_str};
use lopdf::{Dictionary, Document, Object, ObjectId};
use std::collections::HashMap;
use std::sync::Arc;

/// Bytes of a structure type name that are read. ISO 32000-1, Annex C, gives 127 as the limit for
/// a name. Many elements can share one name object, so an unlimited one would be copied for each.
const MAX_TYPE_BYTES: usize = 512;

/// The structure type that `name` gives.
pub fn type_name(name: &[u8]) -> String {
    String::from_utf8_lossy(&name[..name.len().min(MAX_TYPE_BYTES)]).into_owned()
}

/// The structure type in the value of `/S` or of an entry of `/RoleMap`.
pub fn structure_type(object: &Object) -> Option<String> {
    object.as_name().ok().map(type_name)
}

/// The types of the PDF 2.0 namespace that PDF 1.7 has as well (ISO 32000-2, 14.8.4).
const KEPT_TYPES: &[&str] = &[
    "Document",
    "Part",
    "Sect",
    "Div",
    "NonStruct",
    "P",
    "H",
    "H1",
    "H2",
    "H3",
    "H4",
    "H5",
    "H6",
    "Lbl",
    "Span",
    "Link",
    "Annot",
    "Form",
    "Ruby",
    "RB",
    "RT",
    "RP",
    "Warichu",
    "WT",
    "WP",
    "L",
    "LI",
    "LBody",
    "Table",
    "TR",
    "TH",
    "TD",
    "THead",
    "TBody",
    "TFoot",
    "Caption",
    "Figure",
    "Formula",
];

/// The types that PDF 2.0 added, each with the type of PDF 1.7 that comes closest to it.
const ADDED_TYPES: &[(&str, &str)] = &[
    ("DocumentFragment", "Art"),
    ("Aside", "Div"),
    ("Title", "P"),
    ("FENote", "Note"),
    ("Sub", "Span"),
    ("Em", "Span"),
    ("Strong", "Span"),
    ("Artifact", "Private"),
];

/// Entries of `/RoleMapNS` that are read for all namespaces of a file together. Many namespaces
/// can share one dictionary, so a small file could ask for any number.
const MAX_NAMESPACE_ENTRIES: usize = 100_000;

/// The namespace of an element without `/NS`. Its mappings are in `/RoleMap`.
const DEFAULT: usize = 0;

pub(crate) fn is_standard(role: &str) -> bool {
    matches!(
        role,
        "P" | "Span"
            | "TD"
            | "TR"
            | "TH"
            | "Table"
            | "L"
            | "LI"
            | "Lbl"
            | "LBody"
            | "Div"
            | "Sect"
            | "Part"
            | "Document"
            | "Figure"
            | "Link"
            | "H"
            | "H1"
            | "H2"
            | "H3"
            | "H4"
            | "H5"
            | "H6"
            | "NonStruct"
            | "Art"
            | "BlockQuote"
            | "Caption"
            | "TOC"
            | "TOCI"
            | "Index"
            | "Private"
            | "THead"
            | "TBody"
            | "TFoot"
            | "Quote"
            | "Note"
            | "Reference"
            | "BibEntry"
            | "Code"
            | "Annot"
            | "Ruby"
            | "RB"
            | "RT"
            | "RP"
            | "Warichu"
            | "WT"
            | "WP"
            | "Formula"
            | "Form"
    )
}

/// The level of a heading type past `H6`, which PDF 1.7 does not define: `H7`, `H8`, ...
fn extended_level(role: &str) -> Option<u32> {
    let digits = role.strip_prefix('H')?;
    if digits.starts_with('0') || !digits.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    digits.parse().ok().filter(|&n| n > 6)
}

/// Which standard a type is from.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Standard {
    /// The namespace of PDF 1.7, which is the default one.
    Pdf17,
    /// The namespace of PDF 2.0. PDF 1.7 has the type as well.
    Pdf2,
    /// The namespace of PDF 2.0. PDF 1.7 does not have the type. Its name is given, and `Hn` for
    /// the headings past `H6`.
    Added(&'static str),
    MathMl,
}

/// What a structure type means after its mappings.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Meaning<S> {
    /// The type that the rules take it for: a type of PDF 1.7 if the mappings lead to a standard
    /// type that has one, otherwise the last name they reach.
    pub mapped: S,
    /// The standard type that the mappings lead to, if they do.
    pub standard: Option<Standard>,
    /// The level of a numbered heading: that of `H1` to `H6` after mapping, or that of the first
    /// of `H7`, `H8`, ... on the way to another type.
    pub heading_level: Option<u32>,
}

impl<'s> Meaning<&'s str> {
    fn of(mapped: &'s str, standard: Option<Standard>) -> Self {
        let heading_level = match mapped.as_bytes() {
            [b'H', digit @ b'1'..=b'6'] => Some(u32::from(digit - b'0')),
            _ => extended_level(mapped),
        };
        Self {
            mapped,
            standard,
            heading_level,
        }
    }

    fn to_owned(self) -> Meaning<Arc<str>> {
        Meaning {
            mapped: self.mapped.into(),
            standard: self.standard,
            heading_level: self.heading_level,
        }
    }
}

impl Meaning<Arc<str>> {
    fn borrowed(&self) -> Meaning<&str> {
        Meaning {
            mapped: &self.mapped,
            standard: self.standard,
            heading_level: self.heading_level,
        }
    }
}

/// The namespaces whose types have a fixed meaning, and all others.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Kind {
    Pdf17,
    Pdf2,
    MathMl,
    Other,
}

impl Kind {
    fn of(namespace: &Dictionary, doc: &Document) -> Self {
        let uri = get_dict_entry(doc, namespace, b"NS")
            .filter(|uri| matches!(uri, Object::String(text, _) if text.len() < 256))
            .and_then(get_str);
        match uri.as_deref() {
            Some("http://iso.org/pdf/ssn") => Kind::Pdf17,
            Some("http://iso.org/pdf2/ssn") => Kind::Pdf2,
            Some("http://www.w3.org/1998/Math/MathML") => Kind::MathMl,
            _ => Kind::Other,
        }
    }

    /// The meaning of `role`, if it is a standard type of this namespace.
    fn standard(self, role: &str) -> Option<Meaning<&str>> {
        match self {
            Kind::Pdf17 => is_standard(role).then(|| Meaning::of(role, Some(Standard::Pdf17))),
            Kind::Pdf2 if KEPT_TYPES.contains(&role) => {
                Some(Meaning::of(role, Some(Standard::Pdf2)))
            }
            Kind::Pdf2 if extended_level(role).is_some() => {
                Some(Meaning::of(role, Some(Standard::Added("Hn"))))
            }
            Kind::Pdf2 => ADDED_TYPES
                .iter()
                .find(|(name, _)| *name == role)
                .map(|&(name, nearest)| Meaning::of(nearest, Some(Standard::Added(name)))),
            Kind::MathMl => Some(Meaning {
                heading_level: None,
                ..Meaning::of(role, Some(Standard::MathMl))
            }),
            Kind::Other => None,
        }
    }
}

/// A namespace: its mappings, each to a type of a namespace, and where each of them leads.
#[derive(Debug, Clone)]
struct Space {
    kind: Kind,
    entries: HashMap<String, (usize, String)>,
    ends: HashMap<String, Meaning<Arc<str>>>,
}

impl Space {
    fn new(kind: Kind) -> Self {
        Self {
            kind,
            entries: HashMap::new(),
            ends: HashMap::new(),
        }
    }
}

/// The mappings of a file, each followed to its end once.
#[derive(Debug, Clone)]
pub struct RoleMap {
    /// The default namespace and those that [`RoleMap::enter`] has met.
    spaces: Vec<Space>,
    /// The places in `spaces` by namespace dictionary, or nothing if the file has no namespaces.
    places: Option<HashMap<ObjectId, usize>>,
    /// How many more entries of `/RoleMapNS` may be read.
    room: usize,
}

impl Default for RoleMap {
    fn default() -> Self {
        Self::new(HashMap::new())
    }
}

impl RoleMap {
    /// The mappings of `/RoleMap`. Namespaces are not used: PDF 1.7 does not have them.
    pub fn new(entries: HashMap<String, String>) -> Self {
        let entries = entries.into_iter().map(|(from, to)| (from, (DEFAULT, to)));
        let mut map = Self {
            spaces: vec![Space {
                entries: entries.collect(),
                ..Space::new(Kind::Pdf17)
            }],
            places: None,
            room: MAX_NAMESPACE_ENTRIES,
        };
        map.follow(DEFAULT);
        map
    }

    /// Uses the namespaces that elements name in `/NS`.
    pub fn with_namespaces(mut self) -> Self {
        self.places.get_or_insert_with(HashMap::new);
        self
    }

    /// Whether the file uses namespaces.
    pub fn has_namespaces(&self) -> bool {
        self.places.is_some()
    }

    /// The meaning of the type `role` of `element`. Its namespace is read if it is a new one.
    pub fn enter<'s>(
        &'s mut self,
        doc: &Document,
        element: &Dictionary,
        role: &'s str,
    ) -> Meaning<&'s str> {
        let space = if let Some(places) = &self.places {
            if let Ok(Object::Reference(id)) = element.get(b"NS") {
                if let Some(&space) = places.get(id) {
                    space
                } else {
                    let first = self.spaces.len();
                    self.load(doc, *id);
                    self.follow(first);
                    self.places
                        .as_ref()
                        .and_then(|p| p.get(id).copied())
                        .unwrap_or(DEFAULT)
                }
            } else {
                DEFAULT
            }
        } else {
            DEFAULT
        };
        self.meaning_of_own(space, role)
    }

    /// The meaning of the type `role` of `element`. A namespace that [`RoleMap::enter`] has not met
    /// is taken for the default one.
    pub fn meaning<'s>(&'s self, element: &Dictionary, role: &'s str) -> Meaning<&'s str> {
        self.meaning_of_own(self.space_of(element), role)
    }

    /// The meaning of a type that an element has. `/RoleMap` can give a standard type another one,
    /// which only counts for the elements that have this type themselves: a chain of mappings ends
    /// at the first standard type (ISO 32000-1, 14.7.3).
    fn meaning_of_own<'s>(&'s self, space: usize, role: &'s str) -> Meaning<&'s str> {
        let ends = &self.spaces[space].ends;
        if space == DEFAULT && !ends.is_empty() {
            if let Some(end) = ends.get(role) {
                return end.borrowed();
            }
        }
        self.meaning_in(space, role)
    }

    fn space_of(&self, element: &Dictionary) -> usize {
        if let Some(places) = &self.places {
            if let Ok(Object::Reference(id)) = element.get(b"NS") {
                if let Some(&space) = places.get(id) {
                    return space;
                }
            }
        }
        DEFAULT
    }

    fn meaning_in<'s>(&'s self, space: usize, role: &'s str) -> Meaning<&'s str> {
        let place = &self.spaces[space];
        if let Some(meaning) = place.kind.standard(role) {
            return meaning;
        }
        match place.ends.get(role) {
            Some(end) => end.borrowed(),
            None => self.unmapped(space, role),
        }
    }

    /// The meaning of a type without a mapping in its namespace. Readers that know no namespaces
    /// use `/RoleMap` for it, so that is the best guess; but only the namespace of PDF 1.7 is the
    /// same as the default one.
    fn unmapped<'s>(&'s self, space: usize, role: &'s str) -> Meaning<&'s str> {
        if space == DEFAULT {
            return Meaning::of(role, None);
        }
        let guess = self.meaning_of_own(DEFAULT, role);
        let same = self.spaces[space].kind == Kind::Pdf17;
        Meaning {
            standard: guess.standard.filter(|_| same),
            ..guess
        }
    }

    /// The name in its own namespace that the mappings of `role` lead back to, if they do before
    /// they reach a standard type. PDF/UA-2 forbids this (ISO 14289-2, 8.2.4).
    pub fn mapped_back<'s>(&'s self, element: &Dictionary, role: &'s str) -> Option<&'s str> {
        const MOST_STEPS: usize = 64;
        let first = self.space_of(element);
        if first == DEFAULT {
            return None;
        }
        let kind = |space: usize| self.spaces[space].kind;
        let (mut space, mut role) = (first, role);
        for _ in 0..MOST_STEPS {
            if kind(space).standard(role).is_some() {
                return None;
            }
            let (to, name) = self.spaces[space].entries.get(role)?;
            if *to == first || (kind(*to) == kind(first) && kind(first) != Kind::Other) {
                return Some(name);
            }
            (space, role) = (*to, name);
        }
        None
    }

    /// Reads the namespace `id` and those that its mappings name.
    fn load(&mut self, doc: &Document, id: ObjectId) {
        let places = self.places.get_or_insert_with(HashMap::new);
        places.insert(id, self.spaces.len());
        self.spaces.push(Space::new(Kind::Other));
        let mut waiting = vec![id];
        while let Some(id) = waiting.pop() {
            let reference = Object::Reference(id);
            let Some(namespace) = get_dict(doc, &reference) else {
                continue;
            };
            let place = places[&id];
            self.spaces[place].kind = Kind::of(namespace, doc);
            let entries =
                get_dict_entry(doc, namespace, b"RoleMapNS").and_then(|m| get_dict(doc, m));
            for (from, to) in entries.into_iter().flat_map(|entries| entries.iter()) {
                if self.room == 0 {
                    return;
                }
                self.room -= 1;
                // A name, or an array of a name and its namespace.
                let pair = get_array(doc, to);
                let name = pair.map_or(Some(to), |pair| pair.first());
                let name = name.and_then(|name| structure_type(doc.dereference(name).ok()?.1));
                let Some(name) = name else {
                    continue;
                };
                let target = match pair.and_then(|pair| pair.get(1)) {
                    Some(&Object::Reference(id)) => *places.entry(id).or_insert_with(|| {
                        waiting.push(id);
                        self.spaces.push(Space::new(Kind::Other));
                        self.spaces.len() - 1
                    }),
                    _ => DEFAULT,
                };
                self.spaces[place]
                    .entries
                    .insert(type_name(from), (target, name));
            }
        }
    }

    /// Follows the mappings of the namespaces from `first` on. Those before it are done, and none
    /// of them leads to a later one.
    fn follow(&mut self, first: usize) {
        let new = &self.spaces[first..];
        let mut ends: Vec<HashMap<String, Meaning<Arc<str>>>> = new
            .iter()
            .map(|space| HashMap::with_capacity(space.entries.len()))
            .collect();
        for (at, space) in self.spaces.iter().enumerate().skip(first) {
            for start in space.entries.keys() {
                let mut path: Vec<(usize, &str)> = Vec::new();
                let mut places: HashMap<(usize, &str), usize> = HashMap::new();
                let mut step = (at, start.as_str());
                let mut end = loop {
                    let (space, role) = step;
                    if space < first {
                        break self.meaning_in(space, role).to_owned();
                    }
                    let standard = self.spaces[space].kind.standard(role);
                    if let Some(meaning) = standard.filter(|_| !(at == DEFAULT && path.is_empty()))
                    {
                        break meaning.to_owned();
                    }
                    if let Some(end) = ends[space - first].get(role) {
                        break end.clone();
                    }
                    if let Some(&at) = places.get(&step) {
                        // A type on a cycle stands for itself.
                        for (space, role) in path.drain(at..) {
                            let end = self.unmapped(space, role).to_owned();
                            ends[space - first].insert(role.to_string(), end);
                        }
                        break self.unmapped(space, role).to_owned();
                    }
                    let Some((space, next)) = self.spaces[space].entries.get(role) else {
                        break self.unmapped(space, role).to_owned();
                    };
                    places.insert(step, path.len());
                    path.push(step);
                    step = (*space, next);
                };
                for (space, role) in path.into_iter().rev() {
                    if !matches!(end.mapped.as_bytes(), [b'H', b'1'..=b'6']) {
                        end.heading_level = extended_level(role).or(end.heading_level);
                    }
                    // A standard type that is mapped to nothing known keeps its meaning.
                    let own = self.spaces[space].kind.standard(role);
                    let own = own
                        .filter(|_| end.standard.is_none())
                        .map(Meaning::to_owned);
                    let end = own.unwrap_or_else(|| end.clone());
                    ends[space - first].insert(role.to_string(), end);
                }
            }
        }
        for (space, ends) in self.spaces[first..].iter_mut().zip(ends) {
            space.ends = ends;
        }
    }

    /// The names in `/RoleMap` whose own mapping leads to a name that is neither standard nor
    /// mapped, sorted.
    pub fn dead_ends(&self) -> Vec<&str> {
        let entries = &self.spaces[DEFAULT].entries;
        let mut names: Vec<&str> = entries
            .iter()
            .filter(|(_, (_, to))| !is_standard(to) && !entries.contains_key(to))
            .map(|(from, _)| from.as_str())
            .collect();
        names.sort_unstable();
        names
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use lopdf::dictionary;

    fn map(entries: &[(&str, &str)]) -> RoleMap {
        RoleMap::new(
            entries
                .iter()
                .map(|(a, b)| (a.to_string(), b.to_string()))
                .collect(),
        )
    }

    #[test]
    fn follows_mappings_to_their_end() {
        let roles = map(&[
            ("Body", "Text"),
            ("Text", "P"),
            ("P", "Span"),
            ("Code", "Text"),
            ("Quote", "Nowhere"),
            ("Note", "Ring"),
            ("Ring", "Note"),
            ("Loose", "Nowhere"),
            ("In", "A"),
            ("A", "B"),
            ("B", "A"),
            ("Self", "Self"),
        ]);
        for (role, mapped) in [
            ("Body", "P"),
            ("Text", "P"),
            // The mapping of a standard type counts for its elements, but a chain ends there.
            ("P", "Span"),
            ("Code", "P"),
            // One that leads to no other standard type changes nothing.
            ("Quote", "Quote"),
            ("Note", "Note"),
            ("Ring", "Note"),
            ("Loose", "Nowhere"),
            ("Unknown", "Unknown"),
            ("In", "A"),
            ("A", "A"),
            ("B", "B"),
            ("Self", "Self"),
        ] {
            let meaning = roles.meaning(&Dictionary::new(), role);
            assert_eq!(meaning.mapped, mapped, "{role}");
            assert_eq!(meaning.standard.is_some(), is_standard(mapped), "{role}");
        }
        assert_eq!(roles.dead_ends(), ["Loose", "Quote"]);
    }

    #[test]
    fn finds_heading_levels() {
        let roles = map(&[
            ("Title", "H2"),
            ("H8", "H3"),
            ("H7", "P"),
            ("Deep", "H9"),
            ("H9", "P"),
            ("H3", "P"),
            ("H10", "H11"),
            ("H11", "H10"),
        ]);
        for (role, level) in [
            ("H1", Some(1)),
            ("H3", None),
            ("Title", Some(2)),
            ("H8", Some(3)),
            ("H7", Some(7)),
            ("Deep", Some(9)),
            ("H10", Some(10)),
            ("H12", Some(12)),
            ("H", None),
            ("H0", None),
            ("H07", None),
            ("H+7", None),
            ("P", None),
            ("H99999999999", None),
        ] {
            let meaning = roles.meaning(&Dictionary::new(), role);
            assert_eq!(meaning.heading_level, level, "{role}");
        }
    }

    /// Adds a namespace. A mapping goes to a type of another one, or of the default one.
    fn add_namespace(
        doc: &mut Document,
        uri: &str,
        to: &[(&str, &str, Option<ObjectId>)],
    ) -> ObjectId {
        let mut entries = Dictionary::new();
        for &(from, to, space) in to {
            let to = Object::Name(to.into());
            entries.set(
                from,
                match space {
                    Some(space) => vec![to, space.into()].into(),
                    None => to,
                },
            );
        }
        doc.add_object(dictionary! { "NS" => Object::string_literal(uri), "RoleMapNS" => entries })
    }

    #[test]
    fn namespaces_give_types_their_meaning() {
        let mut doc = Document::new();
        let pdf17 = add_namespace(&mut doc, "http://iso.org/pdf/ssn", &[]);
        let to_itself = [("Q", "Q"), ("H11", "H11"), ("Document", "Book")];
        let ring = doc.new_object_id();
        let to_itself = to_itself.map(|(from, to)| (from, to, Some(ring)));
        let pdf2 = add_namespace(&mut doc, "http://iso.org/pdf2/ssn", &to_itself);
        let namespace = doc.objects.remove(&pdf2).expect("the namespace");
        doc.objects.insert(ring, namespace);
        let pdf2 = ring;
        let mathml = add_namespace(&mut doc, "http://www.w3.org/1998/Math/MathML", &[]);
        let own = add_namespace(
            &mut doc,
            "https://example.com/ns",
            &[
                ("title", "Title", Some(pdf2)),
                ("deep", "H9", Some(pdf2)),
                ("quote", "BlockQuote", Some(pdf17)),
                ("formula", "math", Some(mathml)),
                ("custom", "Custom", None),
                ("contents", "TOC", Some(pdf2)),
            ],
        );
        let mut roles = map(&[("Custom", "Sect"), ("Title", "H1")]).with_namespaces();
        for (space, role, mapped, standard, level) in [
            (None, "Title", "H1", Some(Standard::Pdf17), Some(1)),
            (None, "Aside", "Aside", None, None),
            (Some(pdf17), "Custom", "Sect", Some(Standard::Pdf17), None),
            (
                Some(pdf2),
                "Title",
                "P",
                Some(Standard::Added("Title")),
                None,
            ),
            (Some(pdf2), "H2", "H2", Some(Standard::Pdf2), Some(2)),
            (
                Some(pdf2),
                "H11",
                "H11",
                Some(Standard::Added("Hn")),
                Some(11),
            ),
            (
                Some(pdf2),
                "Document",
                "Document",
                Some(Standard::Pdf2),
                None,
            ),
            (Some(pdf2), "TOC", "TOC", None, None),
            (Some(pdf2), "Q", "Q", None, None),
            (Some(pdf2), "Custom", "Sect", None, None),
            (Some(mathml), "mi", "mi", Some(Standard::MathMl), None),
            (Some(mathml), "H7", "H7", Some(Standard::MathMl), None),
            (
                Some(own),
                "title",
                "P",
                Some(Standard::Added("Title")),
                None,
            ),
            (
                Some(own),
                "deep",
                "H9",
                Some(Standard::Added("Hn")),
                Some(9),
            ),
            (
                Some(own),
                "quote",
                "BlockQuote",
                Some(Standard::Pdf17),
                None,
            ),
            (Some(own), "formula", "math", Some(Standard::MathMl), None),
            (Some(own), "custom", "Sect", Some(Standard::Pdf17), None),
            (Some(own), "contents", "TOC", None, None),
            (Some(own), "P", "P", None, None),
            (Some((99, 0)), "P", "P", None, None),
        ] {
            let mut element = Dictionary::new();
            if let Some(space) = space {
                element.set("NS", space);
            }
            let expected = Meaning {
                mapped,
                standard,
                heading_level: level,
            };
            assert_eq!(roles.enter(&doc, &element, role), expected, "{role}");
            assert_eq!(roles.meaning(&element, role), expected, "{role}");
        }
        let plain = map(&[("Title", "H1")]);
        let title = dictionary! { "NS" => pdf2 };
        assert_eq!(plain.meaning(&title, "Title").mapped, "H1");
    }

    #[test]
    fn shared_mappings_are_read_a_limited_number_of_times() {
        let mut doc = Document::new();
        let mut entries = Dictionary::new();
        for i in 0..2_000 {
            entries.set(
                format!("T{i}"),
                Object::Name(format!("T{}", i + 1).into_bytes()),
            );
        }
        let entries = doc.add_object(entries);
        let mut roles = RoleMap::default().with_namespaces();
        for _ in 0..500 {
            let namespace = doc.add_object(dictionary! { "RoleMapNS" => entries });
            roles.enter(&doc, &dictionary! { "NS" => namespace }, "T0");
        }
        let read: usize = roles.spaces.iter().map(|space| space.entries.len()).sum();
        assert_eq!((read, roles.room), (MAX_NAMESPACE_ENTRIES, 0));
    }

    #[test]
    fn long_type_names_are_cut() {
        let read = structure_type(&Object::Name(vec![b'A'; 100_000])).expect("a name");
        assert_eq!(read.len(), MAX_TYPE_BYTES);
        assert_eq!(structure_type(&Object::Null), None);
    }

    #[test]
    fn is_standard_matches_standard_types_list() {
        for &role in crate::rules::document::STANDARD_TYPES {
            assert!(is_standard(role), "missing standard role {role}");
        }
        for other in ["", "H7", "Title", "Aside", "Custom", "p", "SPAN"] {
            assert!(!is_standard(other), "unexpected standard role {other}");
        }
    }
}
