// Copyright 2026 Matias Miranda Noriega (NullPtrError)
// SPDX-License-Identifier: MPL-2.0

//! Logical structure model: flat element tree with pre-order indices, RoleMap resolution,
//! ParentTree attachment checks, and page/bounding-box location helpers.

use crate::content_model::{union, LeafKind, PageContent};
use crate::fasthash::{FastMap, FastSet};
use crate::hooks::{DefaultHooks, ScanHooks};
use crate::language::Tag;
use crate::models::{quoted, Bounds, ElementPlace, Occurrence, PagePlace};
use crate::pdf_utils::*;
use crate::render::parse_object_id;
use crate::role_map::{structure_type, RoleMap, Standard};
use lopdf::{Dictionary, Document, Object, ObjectId};
use std::collections::BTreeMap;
use std::sync::{Mutex, OnceLock, PoisonError};

static DEFAULT_HOOKS: DefaultHooks = DefaultHooks;

/// Diagnostic raised when an integer MCID kid has no page (`/Pg`) on its owning element.
pub const PG_NOT_SET: &str = "Structure element has marked content but no page (/Pg)";
/// Diagnostic raised when a marked-content reference (`MCR`) and its parent element both lack `/Pg`.
pub const MCR_PG_NULL: &str =
    "Marked-content reference has no page (/Pg), and neither has its structure element";
/// Diagnostic raised for a `/K` entry that is neither an integer MCID nor a valid kid dictionary.
pub const INVALID_KID: &str = "Structure element has a kid (/K) of an unusable type";

#[derive(Debug, Clone)]
pub enum ContentRef {
    /// Marked-content sequence: resolved page number (when listed in `/Pages`), raw `/Pg`
    /// indirect object ID, optional Form XObject stream (`None` = page content), and MCID.
    Mcid {
        page: Option<u32>,
        page_obj: Option<ObjectId>,
        stream: Option<ObjectId>,
        mcid: i64,
    },
    /// Object reference (`OBJR`): resolved page, own `/Pg`, referenced object, and whether the
    /// own `/Pg` is a page that the page tree does not list.
    Objr {
        page: Option<u32>,
        own_page: Option<u32>,
        object: ObjectId,
        unindexed: bool,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum PageRefState {
    None,
    Page,
    Unindexed,
}

#[derive(Debug, Clone)]
pub struct Element {
    pub id: Option<ObjectId>,
    /// Structure type as written (`/S`).
    pub role: String,
    /// The type that it stands for after its mappings: one of PDF 1.7 if there is one (see
    /// [`crate::role_map::Meaning`]).
    pub mapped: String,
    /// The standard type that its mappings lead to, if they do.
    pub standard: Option<Standard>,
    /// The level of a numbered heading.
    pub heading_level: Option<u32>,
    pub parent: Option<usize>,
    /// How often `parent` lists the element. It has one place all the same.
    pub listings: u32,
    pub children: Vec<usize>,
    pub content: Vec<ContentRef>,
    /// Kids in `/K` order as element index or content reference index.
    pub kids: Vec<Kid>,
    pub page: Option<u32>,
    pub depth: usize,
}

impl Element {
    /// The type that it stands for, if only PDF 2.0 has it (see [`Standard::Added`]).
    pub fn pdf2_type(&self) -> Option<&'static str> {
        match self.standard {
            Some(Standard::Added(name)) => Some(name),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, Copy)]
pub enum Kid {
    Element(usize),
    Content(usize),
}

/// By the `/StructParents` of a form and the number of a sequence in it: the first such form that
/// the page draws.
type FormSequences = FastMap<(Option<i64>, i64), ObjectId>;

/// The pages that an element lies on and its bounds on each, by page. Nearly every element lies on
/// one page, so single-page elements are stored inline without a heap allocation.
#[derive(Debug, Clone, Default)]
pub enum Places {
    #[default]
    Empty,
    One((u32, Option<Bounds>)),
    Many(Vec<(u32, Option<Bounds>)>),
}

impl Places {
    #[inline]
    pub fn len(&self) -> usize {
        match self {
            Places::Empty => 0,
            Places::One(_) => 1,
            Places::Many(v) => v.len(),
        }
    }

    #[inline]
    pub fn is_empty(&self) -> bool {
        matches!(self, Places::Empty)
    }

    #[inline]
    fn as_slice(&self) -> &[(u32, Option<Bounds>)] {
        match self {
            Places::Empty => &[],
            Places::One(entry) => std::slice::from_ref(entry),
            Places::Many(v) => v.as_slice(),
        }
    }

    /// The bounds on `page`, if the element lies on it and draws something there.
    #[inline]
    pub fn bounds_on(&self, page: u32) -> Option<Bounds> {
        match self {
            Places::Empty => None,
            Places::One((p, b)) => (*p == page).then_some(*b).flatten(),
            Places::Many(v) => {
                let at = v.binary_search_by_key(&page, |p| p.0).ok()?;
                v[at].1
            }
        }
    }

    /// Iterates `(page_number, bounds)` entries for every page the element appears on.
    #[inline]
    pub fn iter(&self) -> std::slice::Iter<'_, (u32, Option<Bounds>)> {
        self.as_slice().iter()
    }

    /// Adds `page`, and `bounds` to those on it.
    fn add(&mut self, page: u32, bounds: Option<Bounds>) {
        match self {
            Places::Empty => *self = Places::One((page, bounds)),
            Places::One((p, existing)) => {
                if *p == page {
                    if let Some(b) = bounds {
                        *existing = union(*existing, b);
                    }
                } else {
                    let prev = (*p, *existing);
                    let mut v = Vec::with_capacity(2);
                    if page < prev.0 {
                        v.push((page, bounds));
                        v.push(prev);
                    } else {
                        v.push(prev);
                        v.push((page, bounds));
                    }
                    *self = Places::Many(v);
                }
            }
            Places::Many(v) => {
                if let Some(last) = v.last_mut() {
                    if last.0 == page {
                        if let Some(b) = bounds {
                            last.1 = union(last.1, b);
                        }
                        return;
                    }
                    if last.0 < page {
                        v.push((page, bounds));
                        return;
                    }
                }
                let at = v.binary_search_by_key(&page, |p| p.0);
                let at = at.unwrap_or_else(|at| {
                    v.insert(at, (page, None));
                    at
                });
                if let Some(b) = bounds {
                    v[at].1 = union(v[at].1, b);
                }
            }
        }
    }

    fn add_all(&mut self, other: &Places) {
        match other {
            Places::Empty => {}
            Places::One((page, bounds)) => self.add(*page, *bounds),
            Places::Many(v) => {
                for &(page, bounds) in v {
                    self.add(page, bounds);
                }
            }
        }
    }

    #[inline]
    fn first(&self) -> Option<u32> {
        self.as_slice().first().map(|p| p.0)
    }
}

pub struct StructureModel<'a> {
    pub doc: &'a Document,
    pub elements: Vec<Element>,
    /// Elements directly under `StructTreeRoot`.
    pub roots: Vec<usize>,
    pub role_map: RoleMap,
    pub hooks: &'a dyn ScanHooks,
    page_numbers: FastMap<ObjectId, u32>,
    /// Per element: page -> bounds of all that it has there, annotations included.
    locations: Vec<Places>,
    /// Each element's dictionary (including direct dictionaries without an `ObjectId`).
    dicts: Vec<&'a Dictionary>,
    root: Option<&'a Dictionary>,
    /// Page of each annotation from page `/Annots` arrays.
    annotation_pages: FastMap<ObjectId, u32>,
    /// Annotations listed by orphan page dictionaries referenced via `/Pg`.
    orphan_annotations: OnceLock<FastSet<ObjectId>>,
    /// Per element: the first defect of its kid list.
    kid_defects: Vec<Option<&'static str>>,
    attached_memo: Mutex<FastMap<ObjectId, bool>>,
    chain_memo: Mutex<FastMap<(ObjectId, u8), bool>>,
    /// References to an element that already has its place in the tree, in document order.
    pub repeated: Vec<Repeated>,
    /// Elements whose kids lie below the depth limit and were not read.
    pub too_deep: Vec<usize>,
    /// Elements whose kids were not read, because too many elements share a list of them.
    pub unread_kids: Vec<usize>,
    kid_lists: SharedLists,
    index_of: FastMap<ObjectId, usize>,
    /// The elements by the address of their dictionaries.
    index_at: FastMap<usize, usize>,
    /// True if any structure element's `ObjectId` resolved through a chained indirect reference
    /// (rather than directly to a dictionary or stream).
    has_indirect_ref_id: bool,
    /// Per element: bitmask of inherited (bits 0..3) and own (bits 4..7) text flags
    /// (`/ActualText`, `/Lang`, `/Alt`, `/E`) plus own `/C` (bit 8) and `/A` (bit 9).
    element_flags: Vec<u16>,
    /// Cached `/ClassMap` dictionary from `StructTreeRoot`, if present.
    class_map: Option<&'a Dictionary>,
    /// Per element: its number among the kids of its parent with the same type, or 0 if it is
    /// the only one.
    ordinals: OnceLock<Vec<u32>>,
    first_pages: OnceLock<Vec<Option<u32>>>,
    /// Where the values are in long lists of attribute objects, by the address of the list.
    listed_attributes: Mutex<FastMap<ListedAttribute, Option<usize>>>,
}

/// The address of a list of attribute objects, and the owner and the key that are looked for.
type ListedAttribute = (usize, Option<&'static str>, &'static [u8]);

/// What an element's `/P` entry refers to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DeclaredParent {
    /// No `/P` entry.
    Missing,
    /// `/P` is not a reference to an existing dictionary or stream.
    Unresolved,
    Object(ObjectId),
}

/// Levels of structure elements that are read.
pub const MAX_STRUCTURE_DEPTH: usize = 256;

/// Entries that are read of an element's `/A` or `/C` array, or of a class in `/ClassMap`. Real
/// elements have a few, and many elements can share one array.
const MAX_ATTRIBUTE_OBJECTS: usize = 256;

/// A second reference to a structure element.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Repeated {
    pub element: usize,
    /// The reference stands somewhere below the element itself.
    pub above: bool,
}

#[inline]
pub(crate) fn parse_id(id: &str) -> Option<ObjectId> {
    let bytes = id.as_bytes();
    let mut i = 0;
    let mut n: u32 = 0;
    let mut n_digits = 0;
    while i < bytes.len() && bytes[i].is_ascii_digit() {
        n = n.checked_mul(10)?.checked_add(u32::from(bytes[i] - b'0'))?;
        i += 1;
        n_digits += 1;
    }
    if n_digits == 0 || bytes.get(i) != Some(&b':') {
        return None;
    }
    i += 1;
    let mut g: u16 = 0;
    let mut g_digits = 0;
    while i < bytes.len() && bytes[i].is_ascii_digit() {
        g = g.checked_mul(10)?.checked_add(u16::from(bytes[i] - b'0'))?;
        i += 1;
        g_digits += 1;
    }
    (g_digits > 0 && i == bytes.len()).then_some((n, g))
}

/// A structure element on the way up to the root of the tree.
#[derive(Clone, Copy)]
pub struct Node<'a> {
    /// Its index in the model, if the tree lists it.
    pub index: Option<usize>,
    pub dict: &'a Dictionary,
}

/// What a structure element is a kid of.
pub enum Above<'a> {
    Nothing,
    Root,
    Element(Node<'a>),
}

fn is_tree_root(dict: &Dictionary) -> bool {
    dict.get_opt(b"Type").and_then(|t| t.as_name().ok()) == Some(b"StructTreeRoot")
}

/// Logical parent of a structure element, skipping `NonStruct` wrappers.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LogicalParent {
    /// The element is in no tree, and has no `/P` that is a dictionary.
    Missing,
    Root,
    /// A structure element with mapped role (if `/S` is present) and model index (if reached).
    Element(Option<String>, Option<usize>),
}

/// Borrowed logical parent of an element in the model, skipping `NonStruct` wrappers.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum LogicalParentRef<'a> {
    Missing,
    Root,
    Element(Option<&'a str>, usize),
}

/// Standard `/Placement` layout attribute values (ISO 32000-1, Table 343).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Placement {
    Block,
    Inline,
    Before,
    Start,
    End,
}

impl<'a> StructureModel<'a> {
    pub fn has_root(&self) -> bool {
        self.root.is_some()
    }

    pub fn new(
        doc: &'a Document,
        root: Option<&'a Dictionary>,
        role_map: RoleMap,
        pages: &BTreeMap<u32, ObjectId>,
        content: &[PageContent],
    ) -> Self {
        Self::new_with_hooks(doc, root, role_map, pages, content, &DEFAULT_HOOKS)
    }

    pub fn new_with_hooks(
        doc: &'a Document,
        root: Option<&'a Dictionary>,
        role_map: RoleMap,
        pages: &BTreeMap<u32, ObjectId>,
        content: &[PageContent],
        hooks: &'a dyn ScanHooks,
    ) -> Self {
        let mut model = Self::build_tree(doc, root, role_map, pages, hooks);
        model.locate(content);
        model
    }

    /// Builds the structure tree and annotation page index from `doc` without touching page
    /// content, so tree construction can overlap with page content walking. Call [`Self::locate`]
    /// once `PageContent` is available.
    pub(crate) fn build_tree(
        doc: &'a Document,
        root: Option<&'a Dictionary>,
        role_map: RoleMap,
        pages: &BTreeMap<u32, ObjectId>,
        hooks: &'a dyn ScanHooks,
    ) -> Self {
        let page_numbers = pages.iter().map(|(n, id)| (*id, *n)).collect();
        let est = if root.is_some() {
            (doc.objects.len() / 8).clamp(64, 8_192)
        } else {
            0
        };
        let mut model = Self {
            doc,
            elements: Vec::with_capacity(est),
            roots: Vec::new(),
            role_map,
            hooks,
            page_numbers,
            locations: Vec::new(),
            dicts: Vec::with_capacity(est),
            root,
            annotation_pages: FastMap::default(),
            orphan_annotations: OnceLock::new(),
            kid_defects: Vec::with_capacity(est),
            attached_memo: Mutex::new(FastMap::default()),
            listed_attributes: Mutex::new(FastMap::default()),
            chain_memo: Mutex::new(FastMap::default()),
            repeated: Vec::new(),
            too_deep: Vec::new(),
            unread_kids: Vec::new(),
            kid_lists: SharedLists::default(),
            index_of: FastMap::with_capacity_and_hasher(est, Default::default()),
            index_at: FastMap::with_capacity_and_hasher(est, Default::default()),
            has_indirect_ref_id: false,
            element_flags: Vec::new(),
            class_map: root.and_then(|r| get_dict(doc, get_dict_entry(doc, r, b"ClassMap")?)),
            ordinals: OnceLock::new(),
            first_pages: OnceLock::new(),
        };
        let mut lists = FastSet::default();
        for (&number, &page) in pages {
            let annots = doc
                .get_object(page)
                .ok()
                .and_then(|o| get_dict(doc, o))
                .and_then(|d| get_dict_entry(doc, d, b"Annots"))
                .and_then(|a| get_array(doc, a))
                // Only the first page counts.
                .filter(|list| lists.insert(list.as_ptr()));
            for annot in annots.into_iter().flatten() {
                if let Object::Reference(id) = annot {
                    model.annotation_pages.entry(*id).or_insert(number);
                }
            }
        }
        if let Some(root) = root {
            let kids = kids(doc, root);
            model.kid_lists.reads(kids);
            for kid in kids {
                if let Some(index) = model.add(kid, None, None, None, 0) {
                    model.roots.push(index);
                }
            }
        }
        model.build_element_flags();
        model
    }

    pub fn kid_elements(&self, index: usize) -> impl Iterator<Item = usize> + '_ {
        self.elements[index].kids.iter().filter_map(|k| match *k {
            Kid::Element(c) => Some(c),
            Kid::Content(_) => None,
        })
    }

    pub fn kid_defects(&self) -> impl Iterator<Item = (usize, &'static str)> + '_ {
        self.kid_defects
            .iter()
            .enumerate()
            .filter_map(|(i, d)| Some((i, (*d)?)))
    }

    pub fn dict(&self, index: usize) -> Option<&'a Dictionary> {
        self.dicts.get(index).copied()
    }

    pub fn page_number(&self, page: ObjectId) -> Option<u32> {
        self.page_numbers.get(&page).copied()
    }

    /// Returns whether `object` is listed in `/Annots` of any page in the page tree or any
    /// orphan page dictionary referenced via `/Pg` in the structure tree.
    pub fn is_page_annotation(&self, object: ObjectId) -> bool {
        if self.annotation_pages.contains_key(&object) {
            return true;
        }
        let known = self.orphan_annotations.get_or_init(|| {
            let mut pages = FastSet::default();
            let mut note = |d: &Dictionary| {
                if let Ok(Object::Reference(id)) = d.get(b"Pg") {
                    if !self.page_numbers.contains_key(id) {
                        pages.insert(*id);
                    }
                }
            };
            for dict in &self.dicts {
                note(dict);
                let kids: Vec<&Object> = match dict.get_opt(b"K") {
                    Some(Object::Array(a)) => a.iter().collect(),
                    Some(o) => vec![o],
                    None => Vec::new(),
                };
                for kid in kids {
                    let kid = match kid {
                        Object::Reference(id) => match self.doc.get_object(*id) {
                            Ok(o) => o,
                            Err(_) => continue,
                        },
                        o => o,
                    };
                    if let Object::Dictionary(k) = kid {
                        if !k.has(b"S") {
                            note(k);
                        }
                    }
                }
            }
            let (mut set, mut lists) = (FastSet::default(), FastSet::default());
            for page in pages {
                let annots = self
                    .doc
                    .get_object(page)
                    .ok()
                    .and_then(|o| get_dict(self.doc, o))
                    .and_then(|d| get_dict_entry(self.doc, d, b"Annots"))
                    .and_then(|a| get_array(self.doc, a))
                    .filter(|list| lists.insert(list.as_ptr()));
                for annot in annots.into_iter().flatten() {
                    if let Object::Reference(id) = annot {
                        set.insert(*id);
                    }
                }
            }
            set
        });
        known.contains(&object)
    }

    /// The structure element `object`, which may be outside the tree.
    pub fn node(&self, object: &'a Object) -> Option<Node<'a>> {
        let id = object.as_reference().ok();
        Some(Node {
            index: id.and_then(|id| self.index_of.get(&id).copied()),
            dict: get_dict(self.doc, object)?,
        })
    }

    pub fn node_of(&self, index: usize) -> Node<'a> {
        Node {
            index: Some(index),
            dict: self.dicts[index],
        }
    }

    /// What `node` is a kid of. The tree decides this for the elements that it lists. A `/P` that
    /// says something else is a defect of its own (`struct-parent`), and must not make the
    /// content of the element look untagged as well.
    pub fn above(&self, node: Node<'a>) -> Above<'a> {
        if let Some(index) = node.index {
            return match self.elements[index].parent {
                Some(parent) => Above::Element(self.node_of(parent)),
                None => Above::Root,
            };
        }
        match node.dict.get_opt(b"P").and_then(|p| self.node(p)) {
            None => Above::Nothing,
            Some(parent) if is_tree_root(parent.dict) => Above::Root,
            Some(parent) => Above::Element(parent),
        }
    }

    /// `node` and the elements above it, without the root of the tree.
    pub fn chain(&self, node: Node<'a>) -> impl Iterator<Item = Node<'a>> + '_ {
        const MOST_LEVELS: usize = 256;
        let above = |node: &Node<'a>| match self.above(*node) {
            Above::Element(parent) => Some(parent),
            Above::Root | Above::Nothing => None,
        };
        std::iter::successors(Some(node), above).take(MOST_LEVELS)
    }

    /// Whether the element `id` belongs to the structure tree: the tree lists it, or its `/P`
    /// entries lead to the root or to an element that the tree lists.
    pub fn attached(&self, id: ObjectId) -> bool {
        const MOST_LEVELS: usize = 255;
        let Some(root) = self.root else {
            return false;
        };
        if self.index_of.contains_key(&id) {
            return true;
        }
        if let Some(&known) = self
            .attached_memo
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .get(&id)
        {
            return known;
        }
        let is_attached = |node: Node| {
            let parent = || get_dict(self.doc, node.dict.get_opt(b"P")?);
            node.index.is_some() || parent().is_some_and(|parent| std::ptr::eq(parent, root))
        };
        let known = self
            .node_at(id)
            .is_some_and(|node| self.chain(node).take(MOST_LEVELS).any(is_attached));
        self.attached_memo
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .insert(id, known);
        known
    }

    pub fn declared_parent(&self, index: usize) -> DeclaredParent {
        match self.dicts[index].get_opt(b"P") {
            None => DeclaredParent::Missing,
            Some(Object::Reference(id)) => {
                let known_dict = !self.has_indirect_ref_id
                    && (self.elements[index]
                        .parent
                        .and_then(|p| self.elements[p].id)
                        == Some(*id)
                        || self.index_of.contains_key(id));
                if known_dict
                    || matches!(
                        self.doc.get_object(*id),
                        Ok(Object::Dictionary(_) | Object::Stream(_))
                    )
                {
                    DeclaredParent::Object(*id)
                } else {
                    DeclaredParent::Unresolved
                }
            }
            Some(_) => DeclaredParent::Unresolved,
        }
    }

    fn page_ref_state(&self, dict: &Dictionary) -> PageRefState {
        let Ok(pg) = dict.get(b"Pg") else {
            return PageRefState::None;
        };
        if let Object::Reference(id) = pg {
            if self.page_numbers.contains_key(id) {
                return PageRefState::Page;
            }
        }
        let Some(page) = get_dict(self.doc, pg) else {
            return PageRefState::None;
        };
        match get_dict_entry(self.doc, page, b"Parent").and_then(|p| get_dict(self.doc, p)) {
            Some(parent) if parent.has(b"Kids") => PageRefState::Page,
            _ => PageRefState::Unindexed,
        }
    }

    fn page_of(&self, dict: &Dictionary) -> Option<u32> {
        match dict.get_opt(b"Pg")? {
            Object::Reference(id) => self.page_numbers.get(id).copied(),
            _ => None,
        }
    }

    fn page_of_both(&self, dict: &Dictionary) -> (Option<u32>, Option<ObjectId>) {
        match dict.get_opt(b"Pg") {
            Some(Object::Reference(id)) => (self.page_numbers.get(id).copied(), Some(*id)),
            _ => (None, None),
        }
    }

    fn add(
        &mut self,
        object: &'a Object,
        parent: Option<usize>,
        inherited_page: Option<u32>,
        inherited_page_obj: Option<ObjectId>,
        depth: usize,
    ) -> Option<usize> {
        if depth > MAX_STRUCTURE_DEPTH {
            if let Some(parent) = parent.filter(|p| self.too_deep.last() != Some(p)) {
                self.too_deep.push(parent);
            }
            return None;
        }
        let (id, dict) = match object {
            Object::Reference(id) => {
                let target = self.doc.get_object(*id).ok()?;
                let d = match target {
                    Object::Dictionary(d) => d,
                    Object::Stream(s) => &s.dict,
                    Object::Reference(_) => {
                        self.has_indirect_ref_id = true;
                        get_dict(self.doc, target)?
                    }
                    _ => return None,
                };
                (Some(*id), d)
            }
            Object::Dictionary(d) => (None, d),
            Object::Stream(s) => (None, &s.dict),
            _ => return None,
        };
        self.add_dict(
            id,
            dict,
            parent,
            inherited_page,
            inherited_page_obj,
            depth,
            true,
        )
    }

    #[allow(clippy::too_many_arguments)]
    fn add_dict(
        &mut self,
        id: Option<ObjectId>,
        dict: &'a Dictionary,
        parent: Option<usize>,
        inherited_page: Option<u32>,
        inherited_page_obj: Option<ObjectId>,
        depth: usize,
        check_type: bool,
    ) -> Option<usize> {
        if depth > MAX_STRUCTURE_DEPTH {
            if let Some(parent) = parent.filter(|p| self.too_deep.last() != Some(p)) {
                self.too_deep.push(parent);
            }
            return None;
        }
        // An element keeps its first place, so that the tree stays one: elements that share kids
        // would otherwise stand for exponentially many places. One without a number can be in a
        // list that several elements share.
        let address = std::ptr::from_ref(dict) as usize;
        if let Some(&element) = self.index_at.get(&address) {
            let above =
                std::iter::successors(parent, |&p| self.elements[p].parent).any(|p| p == element);
            self.repeated.push(Repeated { element, above });
            if parent == self.elements[element].parent {
                self.elements[element].listings += 1;
            }
            return None;
        }
        if check_type {
            let type_name = dict.get_opt(b"Type").and_then(|t| t.as_name().ok());
            if matches!(type_name, Some(b"MCR") | Some(b"OBJR")) {
                return None;
            }
        }
        let s_val = dict.get_opt(b"S")?;
        let role = resolve(self.doc, s_val)
            .and_then(structure_type)
            .unwrap_or_default();
        let (own_page, own_page_obj) = self.page_of_both(dict);
        let page = own_page.or(inherited_page);
        let page_obj = own_page_obj.or(inherited_page_obj);
        let index = self.elements.len();
        self.index_at.insert(address, index);
        if let Some(id) = id {
            self.index_of.insert(id, index);
        }
        let meaning = self.role_map.enter(self.doc, dict, &role);
        self.elements.push(Element {
            id,
            mapped: meaning.mapped.to_string(),
            standard: meaning.standard,
            heading_level: meaning.heading_level,
            role,
            parent,
            listings: 1,
            children: Vec::new(),
            content: Vec::new(),
            kids: Vec::new(),
            page,
            depth,
        });
        self.dicts.push(dict);
        self.kid_defects.push(None);
        let mut own_page_state: Option<PageRefState> = None;
        let Some(raw_k) = dict.get_opt(b"K") else {
            return Some(index);
        };
        let kid_slice: Option<&'a [Object]> = match raw_k {
            Object::Array(items) => Some(items),
            Object::Reference(k_id) => match self.doc.get_object(*k_id) {
                Err(_) => return Some(index),
                Ok(Object::Array(items)) => Some(items),
                Ok(target @ Object::Reference(_)) => match resolve(self.doc, target) {
                    None => return Some(index),
                    Some(Object::Array(items)) => Some(items),
                    Some(_) => {
                        self.elements[index].kids.reserve_exact(1);
                        self.add_kid(
                            index,
                            dict,
                            page,
                            page_obj,
                            depth,
                            &mut own_page_state,
                            Some(*k_id),
                            target,
                        );
                        return Some(index);
                    }
                },
                Ok(target) => {
                    self.elements[index].kids.reserve_exact(1);
                    self.add_kid(
                        index,
                        dict,
                        page,
                        page_obj,
                        depth,
                        &mut own_page_state,
                        Some(*k_id),
                        target,
                    );
                    return Some(index);
                }
            },
            other => {
                self.elements[index].kids.reserve_exact(1);
                self.add_kid(
                    index,
                    dict,
                    page,
                    page_obj,
                    depth,
                    &mut own_page_state,
                    None,
                    other,
                );
                return Some(index);
            }
        };
        let Some(kids) = kid_slice else {
            return Some(index);
        };
        if !self.kid_lists.reads(kids) {
            self.unread_kids.push(index);
            return Some(index);
        }
        if kids.len() == 1 {
            self.elements[index].kids.reserve_exact(1);
        }
        for kid in kids {
            let (kid_id, resolved) = match kid {
                Object::Reference(kid_id) => (
                    Some(*kid_id),
                    self.doc.get_object(*kid_id).unwrap_or(&Object::Null),
                ),
                other => (None, other),
            };
            self.add_kid(
                index,
                dict,
                page,
                page_obj,
                depth,
                &mut own_page_state,
                kid_id,
                resolved,
            );
        }
        Some(index)
    }

    #[allow(clippy::too_many_arguments)]
    fn add_kid(
        &mut self,
        index: usize,
        dict: &'a Dictionary,
        page: Option<u32>,
        page_obj: Option<ObjectId>,
        depth: usize,
        own_page_state: &mut Option<PageRefState>,
        kid_id: Option<ObjectId>,
        resolved: &'a Object,
    ) {
        let fail = |model: &mut Self, message: &'static str| {
            model.kid_defects[index].get_or_insert(message);
        };
        match resolved {
            Object::Integer(mcid) => {
                let state = *own_page_state.get_or_insert_with(|| self.page_ref_state(dict));
                if state != PageRefState::Page {
                    fail(self, PG_NOT_SET);
                }
                self.push_content(
                    index,
                    ContentRef::Mcid {
                        page,
                        page_obj,
                        stream: None,
                        mcid: *mcid,
                    },
                );
            }
            _ => {
                let kd = match resolved {
                    Object::Dictionary(d) => d,
                    Object::Stream(s) => &s.dict,
                    Object::Reference(_) => {
                        let Some(d) = get_dict(self.doc, resolved) else {
                            fail(self, INVALID_KID);
                            return;
                        };
                        self.has_indirect_ref_id = true;
                        d
                    }
                    _ => {
                        fail(self, INVALID_KID);
                        return;
                    }
                };
                let kind = kd.get_opt(b"Type").and_then(|t| t.as_name().ok());
                if !matches!(kind, None | Some(b"StructElem" | b"MCR" | b"OBJR")) {
                    fail(self, INVALID_KID);
                    return;
                }
                if kind == Some(b"MCR") || (kd.has(b"MCID") && !kd.has(b"S")) {
                    let Some(mcid) =
                        get_dict_entry(self.doc, kd, b"MCID").and_then(|m| m.as_i64().ok())
                    else {
                        return;
                    };
                    let state = *own_page_state.get_or_insert_with(|| self.page_ref_state(dict));
                    if state != PageRefState::Page && self.page_ref_state(kd) != PageRefState::Page
                    {
                        fail(self, MCR_PG_NULL);
                    }
                    let stream = match kd.get_opt(b"Stm") {
                        Some(Object::Reference(id)) => Some(*id),
                        _ => None,
                    };
                    let (kd_page, kd_page_obj) = self.page_of_both(kd);
                    self.push_content(
                        index,
                        ContentRef::Mcid {
                            page: kd_page.or(page),
                            page_obj: kd_page_obj.or(page_obj),
                            stream,
                            mcid,
                        },
                    );
                } else if kind == Some(b"OBJR") {
                    if let Ok(Object::Reference(object)) = kd.get(b"Obj") {
                        let object = *object;
                        let own_page = self.page_of(kd);
                        self.push_content(
                            index,
                            ContentRef::Objr {
                                page: own_page.or(page),
                                own_page,
                                object,
                                unindexed: self.page_ref_state(kd) == PageRefState::Unindexed,
                            },
                        );
                    }
                } else if let Some(child) =
                    self.add_dict(kid_id, kd, Some(index), page, page_obj, depth + 1, false)
                {
                    self.elements[index].children.push(child);
                    self.elements[index].kids.push(Kid::Element(child));
                }
            }
        }
    }

    fn push_content(&mut self, index: usize, content: ContentRef) {
        let e = &mut self.elements[index];
        e.kids.push(Kid::Content(e.content.len()));
        e.content.push(content);
    }

    pub(crate) fn locate(&mut self, pages: &[PageContent]) {
        let mut page_ids: Option<FastMap<u32, ObjectId>> = None;
        let mut own = vec![Places::Empty; self.elements.len()];
        let mut forms = FastMap::default();
        for (index, element) in self.elements.iter().enumerate() {
            crate::wasm_memory::grow_ahead();
            for content in &element.content {
                match content {
                    ContentRef::Mcid {
                        page: Some(page),
                        stream,
                        mcid,
                        ..
                    } => {
                        let Some(pc) = crate::rules::text::page_by_number(pages, *page) else {
                            continue;
                        };
                        let stream_key = if stream.is_some() {
                            let ids = page_ids.get_or_insert_with(|| {
                                self.page_numbers.iter().map(|(&id, &n)| (n, id)).collect()
                            });
                            self.struct_parents_stream(
                                &mut forms,
                                pc,
                                ids.get(page).copied(),
                                *stream,
                                *mcid,
                            )
                        } else {
                            None
                        };
                        let Some(leaves) = pc.sequence_leaves(stream_key, *mcid) else {
                            own[index].add(*page, None);
                            continue;
                        };
                        let leaves = leaves.iter().copied();
                        own[index].add(*page, pc.bounds_of(leaves));
                    }
                    ContentRef::Objr { page, object, .. } => {
                        // An annotation is where the page has it, whatever the reference says.
                        let page = self.annotation_pages.get(object).copied().or(*page);
                        if let Some(page) = page {
                            own[index].add(page, self.annotation_bounds(*object));
                        }
                    }
                    _ => {}
                }
            }
        }
        // An element comes after its parent.
        for index in (0..self.elements.len()).rev() {
            for &kid in &self.elements[index].children {
                let (before, from_kid) = own.split_at_mut(kid);
                before[index].add_all(&from_kid[0]);
            }
        }
        self.locations = own;
    }

    /// The stream on the page `pc` that has the sequence `mcid` of an element, which names the form
    /// `stream` for it. That is the one with the same `/StructParents`, or `None` for the content of
    /// the page. `forms` keeps what was found about each page.
    fn struct_parents_stream(
        &self,
        forms: &mut FastMap<u32, FormSequences>,
        pc: &PageContent,
        page: Option<ObjectId>,
        stream: Option<ObjectId>,
        mcid: i64,
    ) -> Option<ObjectId> {
        let stream = stream?;
        let struct_parents = |dict: &Dictionary| {
            get_dict_entry(self.doc, dict, b"StructParents").and_then(|v| v.as_i64().ok())
        };
        let form = |id| Some(&self.doc.get_object(id).ok()?.as_stream().ok()?.dict);
        let is_form = |dict: &&Dictionary| {
            get_dict_entry(self.doc, dict, b"Subtype").and_then(|t| t.as_name().ok())
                == Some(b"Form")
        };
        let target = form(stream).filter(is_form).and_then(struct_parents);
        let page_number = page
            .and_then(|p| self.doc.get_dictionary(p).ok())
            .and_then(struct_parents);
        if page_number == target {
            return None;
        }
        // The first form with the same number that has the sequence.
        let forms = forms.entry(pc.page_number).or_insert_with(|| {
            let mut sequences: FastMap<ObjectId, Vec<i64>> = FastMap::default();
            for (form_id, mcid) in pc.sequences.form_sequences() {
                sequences.entry(form_id).or_default().push(mcid);
            }
            let mut found = FormSequences::default();
            for leaf in pc.leaves.iter().filter(|l| l.kind == LeafKind::Form) {
                let Some(id) = leaf.raw["objectId"].as_str().and_then(parse_object_id) else {
                    continue;
                };
                // Each form only once.
                let Some(sequences) = sequences.remove(&id) else {
                    continue;
                };
                let Some(dict) = form(id) else {
                    continue;
                };
                for mcid in sequences {
                    let first = found.entry((struct_parents(dict), mcid));
                    first.or_insert(id);
                }
            }
            found
        });
        let found = forms.get(&(target, mcid)).copied();
        found.or(Some(stream))
    }

    pub fn pages(&self, index: usize) -> &Places {
        &self.locations[index]
    }

    /// The area of the annotation `object`, if a page has it.
    fn annotation_bounds(&self, object: ObjectId) -> Option<Bounds> {
        let is_shown = self.is_page_annotation(object);
        let object = self.doc.get_object(object).ok().filter(|_| is_shown)?;
        let rect = get_dict_entry(self.doc, get_dict(self.doc, object)?, b"Rect")?;
        let [left, bottom, right, top] = get_rect_resolved(self.doc, rect)?;
        Some(Bounds::new(left, bottom, right, top).in_order())
    }

    /// Where element `index` is on its first page. If it goes on, the report has the other pages
    /// too (see [`Self::element_place`]).
    pub fn location(&self, index: usize) -> Occurrence {
        let places = &self.locations[index];
        let page = self.first_page(index).or_else(|| places.first());
        let bounds = page.and_then(|page| places.bounds_on(page));
        Occurrence::at(page, bounds).in_element(index)
    }

    /// What a report says about element `index` in a finding on `page`: with at most `most` of its
    /// other pages.
    pub(crate) fn element_place(
        &self,
        index: usize,
        page: Option<u32>,
        most: usize,
    ) -> ElementPlace {
        let places = self.locations[index].as_slice();
        let others = places.iter().filter(|place| Some(place.0) != page);
        let other_pages = others.take(most).map(|&(page_number, bounds)| PagePlace {
            page_number,
            bounds: bounds.and_then(Bounds::for_report),
        });
        ElementPlace {
            path: self.path(index),
            object_number: self.elements[index].id.map(|(number, _)| number),
            page_count: (places.len() > 1).then_some(places.len() as u32),
            other_pages: other_pages.collect(),
        }
    }

    /// Where a finding about element `index` is: its page and bounds, or else its name.
    pub fn place(&self, index: usize) -> Occurrence {
        self.named(index, self.location(index))
    }

    /// Says that something is directly in element `index`, which the document may call otherwise.
    pub fn in_element(&self, index: usize) -> String {
        let element = &self.elements[index];
        if element.role == element.mapped {
            format!("In element {}", element.mapped)
        } else {
            format!("In element {} ({})", element.mapped, quoted(&element.role))
        }
    }

    /// Says which element a finding is about, if `occurrence` has no bounds that show it.
    pub fn named(&self, index: usize, mut occurrence: Occurrence) -> Occurrence {
        if occurrence.bounds.is_none() {
            let path = self.path(index);
            occurrence.context = Some(match occurrence.context {
                Some(context) => format!("{context} ({path})"),
                None => format!("Structure element {path}"),
            });
        }
        occurrence
    }

    /// The types from the structure tree root down to element `index`, each with its number
    /// among the kids of the same type if there is more than one: `Document/Table[2]/TR[5]`.
    fn path(&self, index: usize) -> String {
        const LEVELS: usize = 8;
        const TYPE_LENGTH: usize = 32;
        let ordinals = self.ordinals.get_or_init(|| {
            let mut ordinals = vec![0; self.elements.len()];
            let parents = self.elements.iter().map(|element| &element.children);
            for kids in parents.chain([&self.roots]) {
                let mut last: FastMap<&str, (usize, u32)> = FastMap::default();
                for &kid in kids {
                    let role = self.elements[kid].role.as_str();
                    match last.get_mut(role) {
                        None => {
                            last.insert(role, (kid, 1));
                        }
                        Some((before, _)) if *before == kid => {}
                        Some((before, count)) => {
                            ordinals[*before] = *count;
                            *count += 1;
                            ordinals[kid] = *count;
                            *before = kid;
                        }
                    }
                }
            }
            ordinals
        });
        let mut levels = Vec::new();
        let mut at = Some(index);
        while let Some(element) = at.filter(|_| levels.len() < LEVELS) {
            let role: String = self.elements[element]
                .role
                .chars()
                .take(TYPE_LENGTH)
                .collect();
            levels.push(match ordinals[element] {
                0 => role,
                number => format!("{role}[{number}]"),
            });
            at = self.elements[element].parent;
        }
        if at.is_some() {
            levels.push("...".to_string());
        }
        levels.reverse();
        levels.join("/")
    }

    /// Returns whether all content referenced by element `index` and its descendants lies
    /// on a single page.
    pub fn single_page(&self, index: usize) -> bool {
        fn is_on(model: &StructureModel, index: usize, page: Option<u32>) -> bool {
            let element = &model.elements[index];
            element.kids.iter().all(|kid| match *kid {
                Kid::Element(child) => is_on(model, child, page),
                Kid::Content(k) => match element.content.get(k) {
                    Some(
                        ContentRef::Mcid { page: own, .. } | ContentRef::Objr { page: own, .. },
                    ) => own.is_none() || *own == page,
                    None => true,
                },
            })
        }
        is_on(self, index, self.first_page(index))
    }

    /// The first page that an element or one of its kids names, in document order.
    pub fn first_page(&self, index: usize) -> Option<u32> {
        let pages = self.first_pages.get_or_init(|| {
            // Pre-order construction ensures every child has a larger index than its parent.
            let mut pages = vec![None; self.elements.len()];
            for i in (0..self.elements.len()).rev() {
                let element = &self.elements[i];
                pages[i] = element.kids.iter().find_map(|kid| match *kid {
                    Kid::Element(child) => pages.get(child).copied().flatten(),
                    Kid::Content(k) => match *element.content.get(k)? {
                        ContentRef::Mcid { page, .. } => page,
                        ContentRef::Objr { own_page, .. } => own_page,
                    },
                });
            }
            pages
        });
        pages.get(index).copied().flatten()
    }

    pub fn descendants(&self, index: usize) -> Vec<usize> {
        let mut out = Vec::new();
        let mut stack = self.elements[index].children.clone();
        while let Some(i) = stack.pop() {
            out.push(i);
            stack.extend(self.elements[i].children.iter().copied());
        }
        out
    }

    /// The annotations that element `index` itself refers to.
    pub fn annotations(&self, index: usize) -> impl Iterator<Item = &'a Dictionary> + Clone + '_ {
        let content = self.elements[index].content.iter();
        content.filter_map(|content| match content {
            ContentRef::Objr { object, .. } => {
                get_dict(self.doc, self.doc.get_object(*object).ok()?)
            }
            _ => None,
        })
    }

    pub fn ancestors(&self, index: usize) -> impl Iterator<Item = usize> + '_ {
        std::iter::successors(self.elements[index].parent, move |&i| {
            self.elements[i].parent
        })
    }

    #[inline]
    pub fn index_of(&self, id: &str) -> Option<usize> {
        let id = parse_id(id)?;
        self.index_of.get(&id).copied()
    }

    pub fn text_entry(&self, index: usize, key: &[u8]) -> Option<String> {
        let own_bit = match key {
            b"ActualText" => 1u16 << 4,
            b"Alt" => 1u16 << 6,
            b"E" => 1u16 << 7,
            _ => 0,
        };
        if own_bit != 0
            && self
                .element_flags
                .get(index)
                .is_none_or(|&f| f & own_bit == 0)
        {
            return None;
        }
        self.dict(index)
            .and_then(|d| get_dict_entry(self.doc, d, key))
            .and_then(get_str)
    }

    /// Whether element `index` has the text `key`. A `/Lang` only counts if it declares a
    /// language.
    #[inline]
    pub fn has_text_entry(&self, index: usize, key: &[u8]) -> bool {
        let own_bit = match key {
            b"ActualText" => 1u16 << 4,
            b"Lang" => 1u16 << 5,
            b"Alt" => 1u16 << 6,
            b"E" => 1u16 << 7,
            _ => 0,
        };
        if own_bit != 0 {
            return self
                .element_flags
                .get(index)
                .is_some_and(|&f| f & own_bit != 0);
        }
        let dict = self.dicts.get(index);
        dict.is_some_and(|dict| self.holds_text(dict, key))
    }

    fn holds_text(&self, dict: &Dictionary, key: &[u8]) -> bool {
        // Most elements do not have the entry, and most texts need not be decoded.
        get_dict_entry(self.doc, dict, key).is_some_and(|entry| match key {
            b"Lang" => get_str(entry).is_some_and(|tag| Tag::read(&tag).is_declaration()),
            _ => matches!(entry, Object::String(..)) || get_str(entry).is_some(),
        })
    }

    #[inline]
    fn holds_text_obj(&self, obj: &Object, is_lang: bool) -> bool {
        resolve(self.doc, obj).is_some_and(|entry| {
            if is_lang {
                get_str(entry).is_some_and(|tag| Tag::read(&tag).is_declaration())
            } else {
                matches!(entry, Object::String(..)) || get_str(entry).is_some()
            }
        })
    }

    /// Whether element `index` has the text `key`, and it is more than white space.
    pub fn has_visible_text(&self, index: usize, key: &[u8]) -> bool {
        self.has_text_entry(index, key)
            && self
                .text_entry(index, key)
                .is_some_and(|text| !text.chars().all(char::is_whitespace))
    }

    fn build_element_flags(&mut self) {
        let mut flags = vec![0u16; self.elements.len()];
        for (i, el) in self.elements.iter().enumerate() {
            let mut chain = el.parent.map_or(0u16, |p| flags[p] & 0x0F);
            let mut own = 0u16;
            for (k, v) in self.dicts[i].iter() {
                match k.as_slice() {
                    b"ActualText" => {
                        if self.holds_text_obj(v, false) {
                            own |= 1 << 4;
                            chain |= 1;
                        }
                    }
                    b"Lang" => {
                        if self.holds_text_obj(v, true) {
                            own |= 1 << 5;
                            chain |= 2;
                        }
                    }
                    b"Alt" => {
                        if self.holds_text_obj(v, false) {
                            own |= 1 << 6;
                            chain |= 4;
                        }
                    }
                    b"E" => {
                        if self.holds_text_obj(v, false) {
                            own |= 1 << 7;
                            chain |= 8;
                        }
                    }
                    b"C" => own |= 1 << 8,
                    b"A" => own |= 1 << 9,
                    _ => {}
                }
            }
            flags[i] = chain | own;
        }
        self.element_flags = flags;
    }

    pub fn owner_chain_has(&self, id: &str, key: &[u8]) -> bool {
        let Some(id) = parse_id(id).filter(|&id| self.attached(id)) else {
            return false;
        };
        let bit = match key {
            b"ActualText" => Some(1u8),
            b"Lang" => Some(2u8),
            b"Alt" => Some(4u8),
            b"E" => Some(8u8),
            _ => None,
        };
        if let Some(bit) = bit {
            if let Some(&index) = self.index_of.get(&id) {
                if self.elements[index].depth < MAX_STRUCTURE_DEPTH {
                    return self.element_flags[index] & u16::from(bit) != 0;
                }
            }
            if let Some(&known) = self
                .chain_memo
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .get(&(id, bit))
            {
                return known;
            }
            let answer = self.chain_walk(id, key);
            self.chain_memo
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .insert((id, bit), answer);
            answer
        } else {
            self.chain_walk(id, key)
        }
    }

    fn chain_walk(&self, id: ObjectId, key: &[u8]) -> bool {
        self.node_at(id)
            .is_some_and(|node| self.chain_has(node, key))
    }

    /// Whether `node` or an element above it has the text `key`, as in [`Self::has_text_entry`].
    pub fn chain_has(&self, node: Node<'a>, key: &[u8]) -> bool {
        self.chain(node).any(|node| self.holds_text(node.dict, key))
    }

    pub fn owner_chain_role(&self, id: &str, role: &str) -> bool {
        let owner = parse_id(id).and_then(|id| self.node_at(id));
        owner.is_some_and(|owner| {
            self.chain(owner)
                .any(|node| self.mapped_type(node.dict).as_deref() == Some(role))
        })
    }

    fn node_at(&self, id: ObjectId) -> Option<Node<'a>> {
        Some(Node {
            index: self.index_of.get(&id).copied(),
            dict: get_dict(self.doc, self.doc.get_object(id).ok()?)?,
        })
    }

    /// The namespace that element `index` names, if the file uses namespaces.
    pub fn namespace(&self, index: usize) -> Option<String> {
        let element = self.dicts[index];
        let namespace =
            get_dict_entry(self.doc, element, b"NS").filter(|_| self.role_map.has_namespaces())?;
        get_dict_entry(self.doc, get_dict(self.doc, namespace)?, b"NS").and_then(get_str)
    }

    /// The type that the structure element `element` stands for after its mappings.
    pub fn mapped_type(&self, element: &Dictionary) -> Option<String> {
        let role = get_dict_entry(self.doc, element, b"S").and_then(structure_type)?;
        Some(self.role_map.meaning(element, &role).mapped.to_string())
    }

    /// The standard type that the structure element `element` stands for.
    pub fn standard_type(&self, element: &Dictionary) -> Option<Standard> {
        let role = get_dict_entry(self.doc, element, b"S").and_then(structure_type)?;
        self.role_map.meaning(element, &role).standard
    }

    pub fn owner_attached(&self, id: &str) -> bool {
        parse_id(id).is_some_and(|id| self.attached(id))
    }

    /// The closest element above `index` that is no `NonStruct` wrapper, borrowing the
    /// precomputed mapped type without re-reading `/S` or `/RoleMap`.
    pub(crate) fn logical_parent_ref(&self, index: usize) -> LogicalParentRef<'_> {
        let mut cur = index;
        for _ in 0..256 {
            let Some(parent) = self.elements[cur].parent else {
                return LogicalParentRef::Root;
            };
            let el = &self.elements[parent];
            let role = (!el.role.is_empty()).then_some(el.mapped.as_str());
            if role != Some("NonStruct") {
                return LogicalParentRef::Element(role, parent);
            }
            cur = parent;
        }
        LogicalParentRef::Missing
    }

    /// The closest element above `index` that is no `NonStruct` wrapper.
    pub fn logical_parent(&self, index: usize) -> LogicalParent {
        match self.logical_parent_ref(index) {
            LogicalParentRef::Missing => LogicalParent::Missing,
            LogicalParentRef::Root => LogicalParent::Root,
            LogicalParentRef::Element(Some(role), parent) => {
                LogicalParent::Element(Some(role.to_string()), Some(parent))
            }
            LogicalParentRef::Element(None, parent) => {
                LogicalParent::Element(self.mapped_type(self.dicts[parent]), Some(parent))
            }
        }
    }

    /// Collects attribute dictionaries from `/C` (ClassMap) and `/A` in precedence order.
    pub fn attribute_sources(&self, index: usize) -> Vec<&'a Dictionary> {
        // An attribute object is a dictionary or a stream (ISO 32000-1, 14.7.5.1).
        let flatten = |object: &'a Object, out: &mut Vec<&'a Dictionary>| {
            if let Some(items) = get_array(self.doc, object) {
                let items = items.iter().take(MAX_ATTRIBUTE_OBJECTS);
                out.extend(items.filter_map(|item| get_dict(self.doc, item)));
            } else {
                out.extend(get_dict(self.doc, object));
            }
        };
        let mut sources = Vec::new();
        if let Some(class) = self.dicts[index].get_opt(b"C") {
            let class_map = self.class_map();
            let names: Vec<&[u8]> = match self.doc.dereference(class).map(|(_, o)| o) {
                Ok(Object::Name(name)) => vec![name.as_slice()],
                Ok(Object::Array(items)) => items
                    .iter()
                    .take(MAX_ATTRIBUTE_OBJECTS)
                    .filter_map(|i| match self.doc.dereference(i) {
                        Ok((_, Object::Name(n))) => Some(n.as_slice()),
                        _ => None,
                    })
                    .collect(),
                _ => Vec::new(),
            };
            for name in names {
                if sources.len() >= MAX_ATTRIBUTE_OBJECTS {
                    break;
                }
                if let Some(attributes) = class_map.and_then(|m| m.get(name).ok()) {
                    flatten(attributes, &mut sources);
                }
            }
        }
        if let Some(a) = self.dicts[index].get_opt(b"A") {
            flatten(a, &mut sources);
        }
        sources
    }

    pub fn placement(&self, index: usize) -> Option<Placement> {
        let flags = self.element_flags[index];
        if flags & ((1 << 8) | (1 << 9)) == 0 {
            return None;
        }
        let read_one = |dict: &'a Dictionary, result: &mut Option<Placement>| {
            let Some(value) = dict
                .get_opt(b"Placement")
                .and_then(|v| self.doc.dereference(v).ok())
                .and_then(|(_, v)| v.as_name().ok())
            else {
                return;
            };
            *result = Some(match value {
                b"Block" => Placement::Block,
                b"Inline" => Placement::Inline,
                b"Before" => Placement::Before,
                b"Start" => Placement::Start,
                b"End" => Placement::End,
                _ => return,
            });
        };
        let visit = |object: &'a Object, count: &mut usize, result: &mut Option<Placement>| {
            if let Some(items) = get_array(self.doc, object) {
                for item in items.iter().take(MAX_ATTRIBUTE_OBJECTS) {
                    if let Some(dict) = get_dict(self.doc, item) {
                        *count += 1;
                        read_one(dict, result);
                    }
                }
            } else if let Some(dict) = get_dict(self.doc, object) {
                *count += 1;
                read_one(dict, result);
            }
        };
        let mut result = None;
        if flags & (1 << 8) != 0 {
            if let Some(class) = self.dicts[index].get_opt(b"C") {
                if let Some(class_map) = self.class_map() {
                    let mut count = 0usize;
                    match self.doc.dereference(class).map(|(_, o)| o) {
                        Ok(Object::Name(name)) => {
                            if let Ok(attributes) = class_map.get(name.as_slice()) {
                                visit(attributes, &mut count, &mut result);
                            }
                        }
                        Ok(Object::Array(items)) => {
                            for item in items.iter().take(MAX_ATTRIBUTE_OBJECTS) {
                                if count >= MAX_ATTRIBUTE_OBJECTS {
                                    break;
                                }
                                if let Ok((_, Object::Name(name))) = self.doc.dereference(item) {
                                    if let Ok(attributes) = class_map.get(name.as_slice()) {
                                        visit(attributes, &mut count, &mut result);
                                    }
                                }
                            }
                        }
                        _ => {}
                    }
                }
            }
        }
        if flags & (1 << 9) != 0 {
            if let Some(a) = self.dicts[index].get_opt(b"A") {
                let mut count = 0usize;
                visit(a, &mut count, &mut result);
            }
        }
        result
    }

    /// Reports ISO 32000-1 dictionary/attribute defects on element `index` recovered during
    /// lenient parsing.
    pub fn structure_defects(&self, index: usize) -> Vec<(&'static str, String)> {
        let mut defects = Vec::new();
        let dict = self.dicts[index];
        let resolved = |key: &[u8]| {
            dict.get(key)
                .ok()
                .map(|o| self.doc.dereference(o).map(|(_, o)| o))
        };
        if let Some(Ok(Object::Name(t))) = resolved(b"Type") {
            if t != b"StructElem" {
                defects.push((
                    "file-syntax/structure-type",
                    format!(
                        "Structure element whose /Type is {} rather than StructElem (ISO 32000-1, Table 323)",
                        String::from_utf8_lossy(t)
                    ),
                ));
            }
        }
        let c_entry = resolved(b"C");
        if !matches!(c_entry, None | Some(Ok(Object::Name(_) | Object::Array(_)))) {
            defects.push((
                "file-syntax/attribute-value",
                "Structure element whose /C is no name or array (ISO 32000-1, Table 323)"
                    .to_string(),
            ));
        }
        let a_entry = resolved(b"A");
        if !matches!(
            a_entry,
            None | Some(Ok(Object::Dictionary(_)
                | Object::Stream(_)
                | Object::Array(_)))
        ) {
            defects.push((
                "file-syntax/attribute-value",
                "Structure element whose /A is no attribute object or array (ISO 32000-1, Table 323)"
                    .to_string(),
            ));
        }
        if c_entry.is_none() && a_entry.is_none() {
            return defects;
        }
        for source in self.attribute_sources(index) {
            let value = |key: &[u8]| {
                source
                    .get(key)
                    .ok()
                    .and_then(|v| self.doc.dereference(v).ok())
                    .map(|(_, v)| v)
            };
            if let Some(placement) = value(b"Placement").and_then(|v| v.as_name().ok()) {
                if !matches!(
                    placement,
                    b"Block" | b"Inline" | b"Before" | b"Start" | b"End"
                ) {
                    defects.push((
                        "file-syntax/attribute-value",
                        format!(
                            "Unknown /Placement value {} (ISO 32000-1, Table 343)",
                            String::from_utf8_lossy(placement)
                        ),
                    ));
                }
            }
            if value(b"O").and_then(|o| o.as_name().ok()) == Some(b"Table".as_slice()) {
                match value(b"Scope").map(|s| s.as_name()) {
                    None | Some(Ok(b"Row" | b"Column" | b"Both")) => {}
                    Some(Ok(other)) => defects.push((
                        "file-syntax/attribute-value",
                        format!(
                            "Unknown /Scope value {} (ISO 32000-1, 14.8.5.7)",
                            String::from_utf8_lossy(other)
                        ),
                    )),
                    Some(Err(_)) => defects.push((
                        "file-syntax/attribute-value",
                        "Table attribute /Scope that is no name (ISO 32000-1, 14.8.5.7)"
                            .to_string(),
                    )),
                }
            }
        }
        defects
    }

    /// The value of the attribute `key` of element `index`, whoever owns it.
    pub fn attribute(&self, index: usize, key: &'static [u8]) -> Option<&'a Object> {
        self.find_attribute(index, None, key)
    }

    /// The value of the attribute `key` of element `index` among those that `owner` has (`/O`).
    pub fn owned_attribute(
        &self,
        index: usize,
        owner: &'static str,
        key: &'static [u8],
    ) -> Option<&'a Object> {
        self.find_attribute(index, Some(owner), key)
    }

    /// The attributes of the element itself (`/A`) override those of its classes (`/C`).
    fn find_attribute(
        &self,
        index: usize,
        owner: Option<&'static str>,
        key: &'static [u8],
    ) -> Option<&'a Object> {
        let flags = self.element_flags[index];
        if flags & ((1 << 8) | (1 << 9)) == 0 {
            return None;
        }
        let entry = |key: &[u8]| get_dict_entry(self.doc, self.dicts[index], key);
        let own = (flags & (1 << 9) != 0)
            .then(|| entry(b"A").and_then(|a| self.listed_attribute(a, owner, key)))
            .flatten();
        own.or_else(|| {
            if flags & (1 << 8) == 0 {
                return None;
            }
            let (classes, class_map) = (entry(b"C")?, self.class_map()?);
            let of_class = |name: &'a Object| {
                let name = resolve(self.doc, name)?.as_name().ok()?;
                self.listed_attribute(class_map.get_opt(name)?, owner, key)
            };
            match get_array(self.doc, classes) {
                Some(names) => {
                    let names = names.iter().take(MAX_ATTRIBUTE_OBJECTS);
                    names.rev().find_map(of_class)
                }
                None => of_class(classes),
            }
        })
    }

    /// The value of `key` in `list`, which is an attribute object or an array of them. The last
    /// object that has a value counts, and null is no value.
    fn listed_attribute(
        &self,
        list: &'a Object,
        owner: Option<&'static str>,
        key: &'static [u8],
    ) -> Option<&'a Object> {
        const SHORT: usize = 8;
        let value = |attributes: &'a Dictionary| {
            let value = get_dict_entry(self.doc, attributes, key).filter(|v| !v.is_null())?;
            let is_owner = |owner: &str| {
                let name = get_dict_entry(self.doc, attributes, b"O");
                name.is_some_and(|name| name.as_name().is_ok_and(|name| name == owner.as_bytes()))
            };
            owner.is_none_or(is_owner).then_some(value)
        };
        let Some(items) = get_array(self.doc, list) else {
            return get_dict(self.doc, list).and_then(value);
        };
        let value_at = |at: usize| get_dict(self.doc, &items[at]).and_then(value);
        let mut places = (0..items.len().min(MAX_ATTRIBUTE_OBJECTS)).rev();
        if items.len() <= SHORT {
            return places.find_map(value_at);
        }
        // Many elements can share a long list, so it is searched once for each key.
        let id = (items.as_ptr() as usize, owner, key);
        if let Some(&place) = self
            .listed_attributes
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .get(&id)
        {
            return place.and_then(value_at);
        }
        let place = places.find(|&at| value_at(at).is_some());
        self.listed_attributes
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .insert(id, place);
        place.and_then(value_at)
    }

    #[inline]
    fn class_map(&self) -> Option<&'a Dictionary> {
        self.class_map
    }
}

pub fn kids<'a>(doc: &'a Document, dict: &'a Dictionary) -> &'a [Object] {
    let Some(raw) = dict.get_opt(b"K") else {
        return &[];
    };
    match resolve(doc, raw) {
        Some(Object::Array(items)) => items,
        Some(_) => std::slice::from_ref(raw),
        None => &[],
    }
}

#[cfg(test)]
mod tests {
    use super::StructureModel;

    #[test]
    fn structure_model_is_sync() {
        fn assert_sync<T: Sync>() {}
        assert_sync::<StructureModel<'_>>();
    }
}
