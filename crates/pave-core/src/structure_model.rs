// Copyright 2026 Matias Miranda Noriega (NullPtrError)
// SPDX-License-Identifier: MPL-2.0

//! Logical structure model: flat element tree with pre-order indices, RoleMap resolution,
//! ParentTree attachment checks, and page/bounding-box location helpers.

use crate::content_model::{union, union_all, LeafKind, PageContent};
use crate::hooks::{DefaultHooks, ScanHooks};
use crate::models::{Bounds, Occurrence};
use crate::pdf_utils::*;
use crate::role_map::{structure_type, RoleMap};
use lopdf::{Dictionary, Document, Object, ObjectId};
use std::cell::{Cell, RefCell};
use std::collections::{BTreeMap, HashMap, HashSet};

static DEFAULT_HOOKS: DefaultHooks = DefaultHooks;

/// Diagnostic raised when an integer MCID kid has no page (`/Pg`) on its owning element.
pub const PG_NOT_SET: &str = "Structure element has marked content but no page (/Pg)";
/// Diagnostic raised when a marked-content reference (`MCR`) and its parent element both lack `/Pg`.
pub const MCR_PG_NULL: &str =
    "Marked-content reference has no page (/Pg), and neither has its structure element";
/// Diagnostic raised for a `/K` entry that is neither an integer MCID nor a valid kid dictionary.
pub const INVALID_KID: &str = "Structure element has a kid (/K) of an unusable type";
/// Diagnostic message used under strict null-reference termination policies.
pub const NULL_REFERENCE: &str = "Missing required PDF object reference.";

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
    /// Object reference (`OBJR`): resolved page, own `/Pg`, referenced object, and page-index flags.
    Objr {
        page: Option<u32>,
        own_page: Option<u32>,
        object: ObjectId,
        unindexed: bool,
        unbounded: bool,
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
    /// Standard structure type after following `/RoleMap`.
    pub mapped: String,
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

#[derive(Debug, Clone, Copy)]
pub enum Kid {
    Element(usize),
    Content(usize),
}

/// The pages that an element lies on and its bounds on each, by page. Nearly every element lies on
/// one page, so this is a sorted list and no tree.
#[derive(Debug, Clone, Default)]
pub struct Places(Vec<(u32, Option<Bounds>)>);

impl Places {
    pub fn len(&self) -> usize {
        self.0.len()
    }

    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    /// The bounds on `page`, if the element lies on it and draws something there.
    pub fn bounds_on(&self, page: u32) -> Option<Bounds> {
        let at = self.0.binary_search_by_key(&page, |p| p.0).ok()?;
        self.0[at].1
    }

    /// Adds `page`, and `bounds` to those on it.
    fn add(&mut self, page: u32, bounds: Option<Bounds>) {
        let at = self.0.binary_search_by_key(&page, |p| p.0);
        let at = at.unwrap_or_else(|at| {
            if self.0.is_empty() {
                self.0.reserve_exact(1);
            }
            self.0.insert(at, (page, None));
            at
        });
        if let Some(b) = bounds {
            self.0[at].1 = union(self.0[at].1, b);
        }
    }

    fn add_all(&mut self, other: &Places) {
        for &(page, bounds) in &other.0 {
            self.add(page, bounds);
        }
    }

    /// The bounds on all pages together.
    fn total(&self) -> Option<Bounds> {
        union_all(self.0.iter().filter_map(|p| p.1))
    }
}

pub struct StructureModel<'a> {
    pub doc: &'a Document,
    pub elements: Vec<Element>,
    /// Elements directly under `StructTreeRoot`.
    pub roots: Vec<usize>,
    pub role_map: RoleMap,
    pub hooks: &'a dyn ScanHooks,
    page_numbers: HashMap<ObjectId, u32>,
    /// Per element: page -> bounds (text, images, and Form XObject paths).
    locations: Vec<Places>,
    /// Each element's dictionary (including direct dictionaries without an `ObjectId`).
    dicts: Vec<&'a Dictionary>,
    root: Option<&'a Dictionary>,
    /// Page of each annotation from page `/Annots` arrays.
    annotation_pages: HashMap<ObjectId, u32>,
    /// Annotations listed by orphan page dictionaries referenced via `/Pg`.
    orphan_annotations: RefCell<Option<HashSet<ObjectId>>>,
    /// Per element: page -> bounds of its own content (descendants excluded).
    own_locations: Vec<Places>,
    /// Per element: active strict kid-list failure message (populated only when
    /// `RulePolicy::abort_on_kid_list_errors` is true).
    kid_error: Vec<Option<&'static str>>,
    /// Per failing element: prefix length of valid kids before the failing kid.
    kid_error_prefix: Vec<usize>,
    /// Per element: leniently recovered kid-list defect (populated when
    /// `RulePolicy::abort_on_kid_list_errors` is false).
    kid_defects: Vec<Option<&'static str>>,
    /// Per element: whether its kid list has been materialized in this settlement pass.
    materialized: RefCell<Vec<bool>>,
    any_pg_missing: bool,
    event: Cell<u32>,
    touches: Cell<u64>,
    earliest: RefCell<Vec<u32>>,
    attached_memo: RefCell<crate::fasthash::FastMap<ObjectId, u16>>,
    chain_memo: RefCell<crate::fasthash::FastMap<(ObjectId, u8), bool>>,
    claims: Vec<u32>,
    /// Pages marked unparsable, with their diagnostic messages.
    unparsable: HashMap<u32, String>,
    /// Static message for pages failing subsequent content re-parse.
    pub reparse_failure: Option<&'static str>,
    /// References to an element that already has its place in the tree, in document order.
    pub repeated: Vec<Repeated>,
    /// Elements whose kids lie below the depth limit and were not read.
    pub too_deep: Vec<usize>,
    roleless: Vec<(usize, Option<usize>, usize)>,
    visit_count: Vec<u64>,
    index_of: crate::fasthash::FastMap<ObjectId, usize>,
    topological: Vec<usize>,
    failing_below: std::cell::OnceCell<Vec<bool>>,
    /// Per element: its number among the kids of its parent with the same type, or 0 if it is
    /// the only one.
    ordinals: std::cell::OnceCell<Vec<u32>>,
    bounds_throws: RefCell<Vec<Option<bool>>>,
    walk_pages: RefCell<Vec<Option<Option<u32>>>>,
    first_kid_pages: RefCell<Vec<FirstKidPage>>,
    failures_reachable: RefCell<Vec<Option<bool>>>,
    unparsable_firsts: RefCell<Vec<Option<Option<u32>>>>,
    rejected: HashMap<ObjectId, &'static str>,
}

type FirstKidPage = Option<Result<Option<u32>, &'static str>>;

fn intern(message: &str) -> &'static str {
    static KEPT: std::sync::Mutex<Option<HashSet<&'static str>>> = std::sync::Mutex::new(None);
    let mut kept = KEPT.lock().unwrap_or_else(|e| e.into_inner());
    let kept = kept.get_or_insert_with(HashSet::new);
    if let Some(&m) = kept.get(message) {
        return m;
    }
    let m: &'static str = Box::leak(message.to_owned().into_boxed_str());
    kept.insert(m);
    m
}

fn remember<T>(memo: &RefCell<Vec<Option<T>>>, n: usize, index: usize, value: T) {
    let mut memo = memo.borrow_mut();
    if memo.len() < n {
        memo.resize_with(n, || None);
    }
    memo[index] = Some(value);
}

/// Sentinel visitor name for the structure traversal itself (runs after element visitors).
pub const TRAVERSAL: &str = "";

/// Deterministic check registration order used for strict kid-list first-touch settlement.
const VISITOR_ORDER: [&str; 128] = [
    "file-syntax",
    "struct-parent",
    "struct-integrity",
    "parent-tree",
    "cid-registry",
    "cid-ordering",
    "cid-supplement",
    "cid-to-gid-map",
    "cmap-embedding",
    "cmap-writing-mode",
    "cmap-parent",
    "font-embedding",
    "truetype-encoding",
    "symbolic-truetype",
    "truetype-glyph-names",
    "content-tagging",
    "artifact-nesting",
    "tagged-nesting",
    "unicode-mapping",
    "reference-xobject",
    "layer-name",
    "layer-auto-state",
    "embedded-file-name",
    "document-language",
    "text-language",
    "alt-language",
    "actual-text-language",
    "expansion-language",
    "bookmark-language",
    "annotation-language",
    "field-name-language",
    "heading-style",
    "heading-start",
    "heading-levels",
    "heading-per-section",
    "note-id",
    "note-id-unique",
    "trap-network",
    "widget-tagging",
    "link-tagging",
    "annotation-tagging",
    "printer-mark",
    "figure-bbox",
    "table-shape",
    "header-cells",
    "nesting-Document",
    "nesting-Part",
    "nesting-Art",
    "nesting-Sect",
    "nesting-Div",
    "nesting-BlockQuote",
    "nesting-Caption",
    "nesting-TOC",
    "nesting-TOCI",
    "nesting-Index",
    "nesting-Private",
    "nesting-H",
    "nesting-H1",
    "nesting-H2",
    "nesting-H3",
    "nesting-H4",
    "nesting-H5",
    "nesting-H6",
    "nesting-P",
    "nesting-L",
    "nesting-LI",
    "nesting-Lbl",
    "nesting-LBody",
    "nesting-Table",
    "nesting-TR",
    "nesting-TH",
    "nesting-TD",
    "nesting-THead",
    "nesting-TBody",
    "nesting-TFoot",
    "nesting-Span",
    "nesting-Quote",
    "nesting-Note",
    "nesting-Reference",
    "nesting-BibEntry",
    "nesting-Code",
    "nesting-Link",
    "nesting-Annot",
    "nesting-Ruby",
    "nesting-RB",
    "nesting-RT",
    "nesting-RP",
    "nesting-Warichu",
    "nesting-WP",
    "nesting-WT",
    "nesting-Figure",
    "nesting-Formula",
    "nesting-Form",
    "content-placement",
    "role-map-standard",
    "role-map-custom",
    "role-map-cycle",
    "figure-alt",
    "formula-alt",
    "field-name",
    "annotation-alt",
    "xmp-metadata",
    "pdfua-identifier",
    "document-title",
    "title-display",
    "tag-suspects",
    "tagged-flag",
    "xfa-form",
    "encryption-access",
    "tab-order",
    "text-contrast",
    "page-language",
    "title-quality",
    "artifact-text",
    "blank-element",
    "off-page-content",
    "headings",
    "bookmarks",
    "toc-link",
    "toc-target",
    "alt-quality",
    "text-alt",
    "url-text",
    "list-body",
    "table-cells",
    "note-reference",
    "note-label",
    "note-in-paragraph",
];

/// Returns true when `PAVE_KIDLIST_TRACE` is set to trace kid-list materialization events.
pub fn kid_list_trace() -> bool {
    static TRACE: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *TRACE.get_or_init(|| std::env::var_os("PAVE_KIDLIST_TRACE").is_some())
}

fn visitor_rank(check: &str) -> u32 {
    if check == TRAVERSAL {
        return 255;
    }
    match VISITOR_ORDER.iter().position(|c| *c == check) {
        Some(rank) => rank as u32,
        None => {
            debug_assert!(false, "unknown check {check}");
            254
        }
    }
}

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

fn parse_id(id: &str) -> Option<ObjectId> {
    let (n, g) = id.split_once(':')?;
    Some((n.parse().ok()?, g.parse().ok()?))
}

/// Logical parent of a structure element along `/P`, skipping `NonStruct` wrappers.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LogicalParent {
    /// No `/P` (or `/P` does not resolve to a dictionary).
    Missing,
    /// `/P` is `/Type /StructTreeRoot`.
    Root,
    /// A structure element with mapped role (if `/S` is present) and model index (if reached).
    Element(Option<String>, Option<usize>),
    /// Error encountered under `RulePolicy::strict_structure_types`.
    Error(&'static str),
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
        Self::new_with_hooks(
            doc,
            root,
            role_map,
            pages,
            content,
            &HashMap::new(),
            &DEFAULT_HOOKS,
        )
    }

    pub fn new_with(
        doc: &'a Document,
        root: Option<&'a Dictionary>,
        role_map: RoleMap,
        pages: &BTreeMap<u32, ObjectId>,
        content: &[PageContent],
        unparsable: &HashMap<ObjectId, String>,
    ) -> Self {
        Self::new_with_hooks(
            doc,
            root,
            role_map,
            pages,
            content,
            unparsable,
            &DEFAULT_HOOKS,
        )
    }

    pub fn new_with_hooks(
        doc: &'a Document,
        root: Option<&'a Dictionary>,
        role_map: RoleMap,
        pages: &BTreeMap<u32, ObjectId>,
        content: &[PageContent],
        unparsable: &HashMap<ObjectId, String>,
        hooks: &'a dyn ScanHooks,
    ) -> Self {
        let page_numbers = pages.iter().map(|(n, id)| (*id, *n)).collect();
        let mut model = Self {
            doc,
            elements: Vec::new(),
            roots: Vec::new(),
            role_map,
            hooks,
            page_numbers,
            locations: Vec::new(),
            dicts: Vec::new(),
            root,
            annotation_pages: HashMap::new(),
            orphan_annotations: RefCell::new(None),
            own_locations: Vec::new(),
            kid_error: Vec::new(),
            kid_error_prefix: Vec::new(),
            kid_defects: Vec::new(),
            materialized: RefCell::new(Vec::new()),
            any_pg_missing: false,
            event: Cell::new(0),
            touches: Cell::new(0),
            earliest: RefCell::new(Vec::new()),
            claims: Vec::new(),
            attached_memo: RefCell::new(crate::fasthash::FastMap::default()),
            chain_memo: RefCell::new(crate::fasthash::FastMap::default()),
            unparsable: content
                .iter()
                .filter_map(|p| Some((p.page_number, p.unparsable.clone()?)))
                .collect(),
            reparse_failure: None,
            repeated: Vec::new(),
            too_deep: Vec::new(),
            roleless: Vec::new(),
            visit_count: Vec::new(),
            index_of: crate::fasthash::FastMap::default(),
            topological: Vec::new(),
            failing_below: std::cell::OnceCell::new(),
            ordinals: std::cell::OnceCell::new(),
            bounds_throws: RefCell::new(Vec::new()),
            walk_pages: RefCell::new(Vec::new()),
            first_kid_pages: RefCell::new(Vec::new()),
            failures_reachable: RefCell::new(Vec::new()),
            unparsable_firsts: RefCell::new(Vec::new()),
            rejected: unparsable.iter().map(|(&id, m)| (id, intern(m))).collect(),
        };
        for (&number, &page) in pages {
            let annots = doc
                .get_object(page)
                .ok()
                .and_then(|o| get_dict(doc, o))
                .and_then(|d| get_dict_entry(doc, d, b"Annots"))
                .and_then(|a| get_array(doc, a));
            for annot in annots.into_iter().flatten() {
                if let Object::Reference(id) = annot {
                    model.annotation_pages.entry(*id).or_insert(number);
                }
            }
        }
        if let Some(root) = root {
            let mut visited = HashSet::new();
            for kid in kids(doc, root) {
                if let Some(index) = model.add(kid, None, None, None, 0, &mut visited) {
                    model.roots.push(index);
                }
            }
        }
        if !hooks.rule_policy().abort_on_kid_list_errors {
            let none = vec![None; model.kid_error.len()];
            model.kid_defects = std::mem::replace(&mut model.kid_error, none);
        }
        model.count_visits();
        model.locate(content);
        model.materialized = RefCell::new(vec![false; model.elements.len()]);
        model.any_pg_missing = model.kid_error.iter().any(Option::is_some);
        model.earliest = RefCell::new(vec![u32::MAX; model.elements.len()]);
        model.claims = vec![u32::MAX; model.elements.len()];
        model
    }

    /// Computes reach counts for each element over the structure tree (capped at 100,000)
    /// and a topological ordering used for bottom-up location aggregation.
    fn count_visits(&mut self) {
        const CAP: u64 = 100_000;
        let n = self.elements.len();
        let private_opaque = self.hooks.rule_policy().opaque_private_elements;
        let mut indegree = vec![0usize; n];
        for e in &self.elements {
            for kid in &e.kids {
                if let Kid::Element(c) = *kid {
                    indegree[c] += 1;
                }
            }
        }
        let mut visits = vec![0u64; n];
        for &r in &self.roots {
            visits[r] = (visits[r] + 1).min(CAP);
        }
        let mut queue: std::collections::VecDeque<usize> =
            (0..n).filter(|&i| indegree[i] == 0).collect();
        let mut order = Vec::with_capacity(n);
        while let Some(p) = queue.pop_front() {
            order.push(p);
            let e = &self.elements[p];
            let cut = if private_opaque && e.mapped == "Private" {
                0
            } else if self.kid_error[p].is_some() {
                self.kid_error_prefix[p].min(e.kids.len())
            } else {
                e.kids.len()
            };
            let vp = visits[p];
            for kid in &e.kids[..cut] {
                if let Kid::Element(c) = *kid {
                    visits[c] = (visits[c] + vp).min(CAP);
                }
            }
            for kid in &e.kids {
                if let Kid::Element(c) = *kid {
                    indegree[c] -= 1;
                    if indegree[c] == 0 {
                        queue.push_back(c);
                    }
                }
            }
        }
        if order.len() < n {
            let mut seen = vec![false; n];
            for &i in &order {
                seen[i] = true;
            }
            order.extend((0..n).filter(|&i| !seen[i]));
        }
        self.visit_count = visits;
        self.topological = order;
    }

    pub fn visits(&self, index: usize) -> u64 {
        self.visit_count.get(index).copied().unwrap_or(1)
    }

    pub fn kid_elements(&self, index: usize) -> impl Iterator<Item = usize> + '_ {
        self.elements[index].kids.iter().filter_map(|k| match *k {
            Kid::Element(c) => Some(c),
            Kid::Content(_) => None,
        })
    }

    /// Materializes an element's kid list under strict kid-list error settlement.
    pub fn materialize(&self, index: usize) -> Result<(), &'static str> {
        self.touches.set(self.touches.get() + 1);
        let Some(message) = self.kid_error[index] else {
            return Ok(());
        };
        let event = self.event.get();
        let earliest = &mut self.earliest.borrow_mut()[index];
        *earliest = (*earliest).min(event);
        let mut done = self.materialized.borrow_mut();
        if done[index] || event > self.claims[index] {
            return Ok(());
        }
        done[index] = true;
        if kid_list_trace() {
            let rank = (event % 256) as usize;
            eprintln!(
                "KIDLIST\t{}\t{:?}\t{}",
                event / 256,
                self.elements[index].id,
                if rank == 255 {
                    "traversal"
                } else {
                    VISITOR_ORDER.get(rank).copied().unwrap_or("?")
                }
            );
        }
        Err(message)
    }

    pub fn at(&self, index: usize, check: &str) {
        self.touches.set(self.touches.get() + 1);
        self.event
            .set((index as u32 + 1) * 256 + visitor_rank(check));
    }

    pub fn before_traversal(&self, check: &str) {
        self.touches.set(self.touches.get() + 1);
        self.event.set(visitor_rank(check));
    }

    pub fn touches(&self) -> u64 {
        self.touches.get()
    }

    pub fn settle(&mut self) -> bool {
        let earliest =
            std::mem::replace(self.earliest.get_mut(), vec![u32::MAX; self.elements.len()]);
        self.materialized
            .get_mut()
            .iter_mut()
            .for_each(|d| *d = false);
        let changed = earliest != self.claims;
        self.claims = earliest;
        changed
    }

    pub fn has_failing_kid_lists(&self) -> bool {
        self.any_pg_missing
    }

    pub fn checked_location(&self, index: usize) -> Result<Occurrence, &'static str> {
        if !self.any_pg_missing {
            return Ok(self.location(index));
        }
        let failing = self.failing_below();
        let mut stack = vec![index];
        while let Some(i) = stack.pop() {
            if !failing[i] {
                continue;
            }
            self.materialize(i)?;
            stack.extend(self.elements[i].children.iter().rev());
        }
        Ok(self.location(index))
    }

    fn failing_below(&self) -> &[bool] {
        self.failing_below.get_or_init(|| {
            let n = self.elements.len();
            let mut below: Vec<bool> = (0..n)
                .map(|i| self.kid_error.get(i).is_some_and(Option::is_some))
                .collect();
            let mut done = vec![false; n];
            for start in 0..n {
                let mut stack = vec![(start, false)];
                while let Some((i, expanded)) = stack.pop() {
                    if expanded {
                        below[i] = below[i] || self.elements[i].children.iter().any(|&c| below[c]);
                        continue;
                    }
                    if done[i] {
                        continue;
                    }
                    done[i] = true;
                    stack.push((i, true));
                    stack.extend(
                        self.elements[i]
                            .children
                            .iter()
                            .filter(|&&c| !done[c])
                            .map(|&c| (c, false)),
                    );
                }
            }
            below
        })
    }

    pub fn kid_error(&self, index: usize) -> Option<&'static str> {
        self.kid_error[index]
    }

    pub fn kid_defects(&self) -> impl Iterator<Item = (usize, &'static str)> + '_ {
        self.kid_defects
            .iter()
            .enumerate()
            .filter_map(|(i, d)| Some((i, (*d)?)))
    }

    pub fn built_kids(&self, index: usize) -> &[Kid] {
        let kids = &self.elements[index].kids;
        if self.kid_error[index].is_some() {
            &kids[..self.kid_error_prefix[index].min(kids.len())]
        } else {
            kids
        }
    }

    pub fn unbuilt_pg_failures(&self) -> Vec<usize> {
        let done = self.materialized.borrow();
        (0..self.elements.len())
            .filter(|&i| self.kid_error[i].is_some() && !done[i])
            .collect()
    }

    /// Walks structure elements in pre-order to collect kid-list traversal failures and
    /// detect fatal traversal errors (invalid kid or roleless structure element).
    pub fn traversal(&self) -> (Vec<&'static str>, Option<&'static str>) {
        let n = self.elements.len();
        let mut walked = vec![false; n];
        let mut failures = Vec::new();
        let mut roleless = self.roleless.iter().peekable();
        for i in 0..=n {
            while let Some(&(_, parent, at)) = roleless.next_if(|r| r.0 <= i) {
                let reached = match parent {
                    None => true,
                    Some(p) => {
                        walked[p] && (self.kid_error[p].is_none() || at < self.kid_error_prefix[p])
                    }
                };
                if reached {
                    return (failures, Some(NULL_REFERENCE));
                }
            }
            if i == n || self.visits(i) == 0 {
                continue;
            }
            let private = std::iter::successors(Some(i), |&a| self.elements[a].parent)
                .any(|a| self.elements[a].mapped == "Private");
            self.at(i, TRAVERSAL);
            match self.materialize(i) {
                Err(message) if message == INVALID_KID && !private => {
                    return (failures, Some(message))
                }
                Err(message) => failures.push(message),
                Ok(()) => walked[i] = !private,
            }
        }
        (failures, None)
    }

    pub fn class_error(&self, index: usize) -> Option<&'static str> {
        let class = self.dicts[index].get_opt(b"C")?;
        let class = match class {
            Object::Reference(id) => self.doc.get_object(*id).ok()?,
            other => other,
        };
        match class {
            Object::Name(_) | Object::Array(_) => None,
            _ => Some("Structure attribute (/A or /C) has an unusable type"),
        }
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
        let mut known = self.orphan_annotations.borrow_mut();
        let known = known.get_or_insert_with(|| {
            let mut pages = HashSet::new();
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
            let mut set = HashSet::new();
            for page in pages {
                let annots = self
                    .doc
                    .get_object(page)
                    .ok()
                    .and_then(|o| get_dict(self.doc, o))
                    .and_then(|d| get_dict_entry(self.doc, d, b"Annots"))
                    .and_then(|a| get_array(self.doc, a));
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

    pub fn element_at(&self, page: u32, y: f64) -> Option<usize> {
        const SLACK: f64 = 1.0;
        let located: Vec<(usize, Bounds)> = (0..self.elements.len())
            .filter_map(|i| {
                let loc = self.own_location(i);
                (loc.page_number == Some(page)).then_some(())?;
                Some((i, loc.bounds?))
            })
            .collect();
        let area = |b: &Bounds| (b.right - b.left).abs() * (b.top - b.bottom).abs();
        located
            .iter()
            .filter(|(_, b)| b.bottom - SLACK <= y && y <= b.top + SLACK)
            .min_by(|a, b| area(&a.1).total_cmp(&area(&b.1)))
            .map(|(i, _)| *i)
            .or_else(|| {
                located
                    .iter()
                    .filter(|(_, b)| b.top <= y)
                    .max_by(|a, b| a.1.top.total_cmp(&b.1.top))
                    .map(|(i, _)| *i)
            })
    }

    /// Returns whether `id` reaches the catalog's `StructTreeRoot` along `/P`.
    pub fn attached(&self, id: ObjectId) -> bool {
        let Some(root) = self.root else {
            return false;
        };
        const UNREACHABLE: u16 = u16::MAX;
        const DEPTH_LIMIT: u16 = 256;
        if let Some(&d) = self.attached_memo.borrow().get(&id) {
            return d < DEPTH_LIMIT;
        }
        let mut path: Vec<ObjectId> = Vec::with_capacity(16);
        let mut current = id;
        let mut memo = self.attached_memo.borrow_mut();
        for step in 0..256usize {
            if let Some(&d) = memo.get(&current) {
                if d < DEPTH_LIMIT {
                    let reach = step + d as usize;
                    let ok = reach < 256;
                    for (j, &node) in path.iter().enumerate() {
                        let dist = (step - j) + d as usize;
                        if dist < 256 {
                            memo.insert(node, dist as u16);
                        }
                    }
                    if !ok {
                        memo.insert(id, DEPTH_LIMIT);
                    }
                    return ok;
                }
                if d == UNREACHABLE {
                    for &node in &path {
                        memo.insert(node, UNREACHABLE);
                    }
                    return false;
                }
            }
            path.push(current);
            let Some(dict) = self
                .doc
                .get_object(current)
                .ok()
                .and_then(|o| get_dict(self.doc, o))
            else {
                for &node in &path {
                    memo.insert(node, UNREACHABLE);
                }
                return false;
            };
            if std::ptr::eq(root, dict) {
                let last = path.len() - 1;
                for (j, &node) in path.iter().enumerate() {
                    memo.insert(node, (last - j) as u16);
                }
                return true;
            }
            match dict.get(b"P") {
                Ok(Object::Reference(parent)) => current = *parent,
                _ => {
                    for &node in &path {
                        memo.insert(node, UNREACHABLE);
                    }
                    return false;
                }
            }
        }
        memo.insert(id, DEPTH_LIMIT);
        false
    }

    pub fn declared_parent_role(&self, index: usize) -> Option<String> {
        let DeclaredParent::Object(id) = self.declared_parent(index) else {
            return None;
        };
        let dict = self
            .doc
            .get_object(id)
            .ok()
            .and_then(|o| get_dict(self.doc, o))?;
        get_dict_entry(self.doc, dict, b"S")
            .and_then(structure_type)
            .map(|s| self.role_map.mapped(&s).to_string())
    }

    pub fn declared_parent(&self, index: usize) -> DeclaredParent {
        match self.dicts[index].get_opt(b"P") {
            None => DeclaredParent::Missing,
            Some(Object::Reference(id))
                if matches!(
                    self.doc.get_object(*id),
                    Ok(Object::Dictionary(_) | Object::Stream(_))
                ) =>
            {
                DeclaredParent::Object(*id)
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

    fn annotations_rejected(&self, dict: &Dictionary) -> Option<&'static str> {
        if self.rejected.is_empty() {
            return None;
        }
        let rejected = |o: &Object| {
            o.as_reference()
                .ok()
                .and_then(|id| self.rejected.get(&id).copied())
        };
        let page = get_dict(self.doc, dict.get_opt(b"Pg")?)?;
        let annots = page.get_opt(b"Annots")?;
        rejected(annots).or_else(|| get_array(self.doc, annots)?.iter().find_map(rejected))
    }

    fn page_of(&self, dict: &Dictionary) -> Option<u32> {
        match dict.get_opt(b"Pg")? {
            Object::Reference(id) => self.page_numbers.get(id).copied(),
            _ => None,
        }
    }

    fn page_object_of(dict: &Dictionary) -> Option<ObjectId> {
        match dict.get_opt(b"Pg")? {
            Object::Reference(id) => Some(*id),
            _ => None,
        }
    }

    fn add(
        &mut self,
        object: &'a Object,
        parent: Option<usize>,
        inherited_page: Option<u32>,
        inherited_page_obj: Option<ObjectId>,
        depth: usize,
        visited: &mut HashSet<ObjectId>,
    ) -> Option<usize> {
        if depth > MAX_STRUCTURE_DEPTH {
            if let Some(parent) = parent.filter(|p| self.too_deep.last() != Some(p)) {
                self.too_deep.push(parent);
            }
            return None;
        }
        let id = match object {
            Object::Reference(id) => Some(*id),
            _ => None,
        };
        if let Some(id) = id {
            if !visited.insert(id) {
                // An element keeps its first place, so that the tree stays one: elements that
                // share kids would otherwise stand for exponentially many places.
                if let Some(&element) = self.index_of.get(&id) {
                    let above = std::iter::successors(parent, |&p| self.elements[p].parent)
                        .any(|p| p == element);
                    self.repeated.push(Repeated { element, above });
                    if parent == self.elements[element].parent {
                        self.elements[element].listings += 1;
                    }
                }
                return None;
            }
        }
        let dict: &'a Dictionary = get_dict(self.doc, object)?;
        let type_name = dict.get_opt(b"Type").and_then(|t| t.as_name().ok());
        if matches!(type_name, Some(b"MCR") | Some(b"OBJR")) {
            return None;
        }
        if !dict.has(b"S") {
            if matches!(type_name, None | Some(b"StructElem")) {
                let at = parent.map_or(0, |p| self.elements[p].kids.len());
                self.roleless.push((self.elements.len(), parent, at));
            }
            return None;
        }
        let role = get_dict_entry(self.doc, dict, b"S")
            .and_then(structure_type)
            .unwrap_or_default();
        let page = self.page_of(dict).or(inherited_page);
        let page_obj = Self::page_object_of(dict).or(inherited_page_obj);
        let index = self.elements.len();
        if let Some(id) = id {
            self.index_of.insert(id, index);
        }
        self.elements.push(Element {
            id,
            mapped: self.role_map.mapped(&role).to_string(),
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
        self.kid_error.push(None);
        self.kid_error_prefix.push(0);
        let own_page_state = self.page_ref_state(dict);
        let fail = |model: &mut Self, message: &'static str| {
            if model.kid_error[index].is_none() {
                model.kid_error[index] = Some(message);
                model.kid_error_prefix[index] = model.elements[index].kids.len();
            }
        };
        for kid in kids(self.doc, dict) {
            let resolved = match kid {
                Object::Reference(id) => self.doc.get_object(*id).unwrap_or(&Object::Null),
                other => other,
            };
            match resolved {
                Object::Integer(mcid) => {
                    if own_page_state != PageRefState::Page {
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
                    )
                }
                _ => {
                    let Some(kd) = get_dict(self.doc, kid) else {
                        fail(self, INVALID_KID);
                        continue;
                    };
                    let kind = kd.get_opt(b"Type").and_then(|t| t.as_name().ok());
                    if !matches!(kind, None | Some(b"StructElem" | b"MCR" | b"OBJR")) {
                        fail(self, INVALID_KID);
                        continue;
                    }
                    if kind == Some(b"MCR") || (kd.has(b"MCID") && !kd.has(b"S")) {
                        if kind != Some(b"MCR") {
                            self.roleless.push((
                                self.elements.len(),
                                Some(index),
                                self.elements[index].kids.len(),
                            ));
                        }
                        let Some(mcid) =
                            get_dict_entry(self.doc, kd, b"MCID").and_then(|m| m.as_i64().ok())
                        else {
                            continue;
                        };
                        if own_page_state != PageRefState::Page
                            && self.page_ref_state(kd) != PageRefState::Page
                        {
                            fail(self, MCR_PG_NULL);
                        }
                        let stream = match kd.get_opt(b"Stm") {
                            Some(Object::Reference(id)) => Some(*id),
                            _ => None,
                        };
                        self.push_content(
                            index,
                            ContentRef::Mcid {
                                page: self.page_of(kd).or(page),
                                page_obj: Self::page_object_of(kd).or(page_obj),
                                stream,
                                mcid,
                            },
                        );
                    } else if kind == Some(b"OBJR") {
                        if let Some(message) = self
                            .annotations_rejected(kd)
                            .or_else(|| self.annotations_rejected(dict))
                        {
                            fail(self, message);
                        }
                        if let Ok(Object::Reference(object)) = kd.get(b"Obj") {
                            let object = *object;
                            let own = self.page_ref_state(kd);
                            let unbounded = match own {
                                PageRefState::Page => false,
                                PageRefState::Unindexed => true,
                                PageRefState::None => {
                                    self.page_ref_state(dict) != PageRefState::Page
                                }
                            };
                            self.push_content(
                                index,
                                ContentRef::Objr {
                                    page: self.page_of(kd).or(page),
                                    own_page: self.page_of(kd),
                                    object,
                                    unindexed: own == PageRefState::Unindexed,
                                    unbounded,
                                },
                            );
                        }
                    } else if let Some(child) =
                        self.add(kid, Some(index), page, page_obj, depth + 1, visited)
                    {
                        self.elements[index].children.push(child);
                        self.elements[index].kids.push(Kid::Element(child));
                    }
                }
            }
        }
        Some(index)
    }

    fn push_content(&mut self, index: usize, content: ContentRef) {
        let e = &mut self.elements[index];
        e.kids.push(Kid::Content(e.content.len()));
        e.content.push(content);
    }

    fn locate(&mut self, pages: &[PageContent]) {
        let by_page: HashMap<u32, &PageContent> =
            pages.iter().map(|p| (p.page_number, p)).collect();
        let page_ids: HashMap<u32, ObjectId> =
            self.page_numbers.iter().map(|(&id, &n)| (n, id)).collect();
        let mut own = vec![Places::default(); self.elements.len()];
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
                        let Some(pc) = by_page.get(page) else {
                            continue;
                        };
                        let key = (
                            self.struct_parents_stream(
                                pc,
                                page_ids.get(page).copied(),
                                *stream,
                                *mcid,
                            ),
                            *mcid,
                        );
                        let Some(leaves) = pc.sequences.get(&key) else {
                            own[index].add(*page, None);
                            continue;
                        };
                        let placement = leaves
                            .iter()
                            .find_map(|&l| {
                                pc.leaves[l]
                                    .marks
                                    .iter()
                                    .rev()
                                    .find(|m| m.mcid == Some(*mcid) && m.stream == key.0)
                            })
                            .and_then(|m| m.placement);
                        let bounds = node_bounds(pc, leaves, key.0.as_deref(), placement);
                        let placed = |b| match placement {
                            Some(p) => crate::content_model::place(p, b),
                            None => b,
                        };
                        own[index].add(*page, bounds.map(placed));
                    }
                    ContentRef::Objr { page, object, .. } => {
                        if let Some(page) =
                            page.or_else(|| self.annotation_pages.get(object).copied())
                        {
                            own[index].add(page, None);
                        }
                    }
                    _ => {}
                }
            }
        }
        self.own_locations = own.clone();
        for &index in self.topological.iter().rev() {
            for kid in &self.elements[index].kids {
                let Kid::Element(child) = *kid else { continue };
                if child == index {
                    continue;
                }
                let (parent, child) = if index < child {
                    let (left, right) = own.split_at_mut(child);
                    (&mut left[index], &right[0])
                } else {
                    let (left, right) = own.split_at_mut(index);
                    (&mut right[0], &left[child])
                };
                parent.add_all(child);
            }
        }
        self.locations = own;
    }

    /// Resolves the drawn stream matching an MCR's `/Stm` `/StructParents` key on `pc`.
    fn struct_parents_stream(
        &self,
        pc: &PageContent,
        page: Option<ObjectId>,
        stream: Option<ObjectId>,
        mcid: i64,
    ) -> Option<String> {
        let direct = stream.map(|(n, g)| format!("{n}:{g}"));
        let Some(stm) = stream else { return direct };
        let struct_parents = |dict: &Dictionary| {
            get_dict_entry(self.doc, dict, b"StructParents").and_then(|v| v.as_i64().ok())
        };
        let form = self
            .doc
            .get_object(stm)
            .ok()
            .and_then(|o| o.as_stream().ok())
            .map(|s| &s.dict)
            .filter(|d| {
                get_dict_entry(self.doc, d, b"Subtype").and_then(|t| t.as_name().ok())
                    == Some(b"Form")
            });
        let target = form.and_then(struct_parents);
        let page_number = page
            .and_then(|p| self.doc.get_dictionary(p).ok())
            .and_then(struct_parents);
        if page_number == target {
            return None;
        }
        for leaf in pc.leaves.iter().filter(|l| l.kind == LeafKind::Form) {
            let Some(id) = leaf.raw["objectId"].as_str() else {
                continue;
            };
            let Some((n, g)) = id
                .split_once(':')
                .and_then(|(n, g)| Some((n.parse::<u32>().ok()?, g.parse::<u16>().ok()?)))
            else {
                continue;
            };
            let Some(dict) = self
                .doc
                .get_object((n, g))
                .ok()
                .and_then(|o| o.as_stream().ok())
                .map(|s| &s.dict)
            else {
                continue;
            };
            if struct_parents(dict) == target
                && pc.sequences.contains_key(&(Some(id.to_string()), mcid))
            {
                return Some(id.to_string());
            }
        }
        direct
    }

    pub fn unparsable_content(&self, index: usize) -> Option<&str> {
        if self.unparsable.is_empty() {
            return None;
        }
        self.first_unparsable(index)
            .and_then(|page| self.unparsable.get(&page))
            .map(String::as_str)
    }

    fn first_unparsable(&self, index: usize) -> Option<u32> {
        if let Some(&Some(known)) = self.unparsable_firsts.borrow().get(index) {
            return known;
        }
        let own = self.elements[index]
            .content
            .iter()
            .filter_map(|c| match c {
                ContentRef::Mcid { page: Some(p), .. } if self.unparsable.contains_key(p) => {
                    Some(*p)
                }
                _ => None,
            })
            .min();
        let first = self
            .kid_elements(index)
            .filter_map(|c| self.first_unparsable(c))
            .chain(own)
            .min();
        remember(&self.unparsable_firsts, self.elements.len(), index, first);
        first
    }

    pub fn unparsable_page(&self, page: u32) -> Option<&str> {
        self.unparsable.get(&page).map(String::as_str)
    }

    /// Marks `page` as failing subsequent content re-parsing with `message`.
    pub fn reparse_fails(&mut self, page: u32, message: &'static str) {
        self.unparsable
            .entry(page)
            .or_insert_with(|| message.to_string());
        self.reparse_failure = Some(message);
        self.unparsable_firsts.get_mut().clear();
    }

    pub fn pages(&self, index: usize) -> &Places {
        &self.locations[index]
    }

    pub fn location(&self, index: usize) -> Occurrence {
        match self.walk_page(index) {
            Some(page) => Occurrence::at(Some(page), self.locations[index].total()),
            None => Occurrence::document(),
        }
    }

    /// Where a finding about element `index` is: its page and bounds, or else its name.
    pub fn place(&self, index: usize) -> Occurrence {
        self.named(index, self.location(index))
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
                let mut last: HashMap<&str, (usize, u32)> = HashMap::new();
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
    pub fn single_page(&self, index: usize) -> Result<bool, &'static str> {
        const PG: &str = "Structure element has marked content but no page (/Pg)";
        fn first(model: &StructureModel, index: usize) -> Result<Option<u32>, &'static str> {
            model.materialize(index)?;
            let strict_objr = model.hooks.rule_policy().strict_objr_placement;
            let element = &model.elements[index];
            for kid in model.built_kids(index) {
                match *kid {
                    Kid::Element(child) => {
                        if let Some(page) = first(model, child)? {
                            return Ok(Some(page));
                        }
                    }
                    Kid::Content(k) => match element.content.get(k) {
                        Some(
                            ContentRef::Mcid {
                                page: Some(page), ..
                            }
                            | ContentRef::Objr {
                                own_page: Some(page),
                                ..
                            },
                        ) => return Ok(Some(*page)),
                        Some(ContentRef::Objr {
                            unindexed: true, ..
                        }) if strict_objr => return Err(NULL_REFERENCE),
                        _ => {}
                    },
                }
            }
            Ok(None)
        }
        fn same(
            model: &StructureModel,
            index: usize,
            page: Option<u32>,
        ) -> Result<bool, &'static str> {
            model.materialize(index)?;
            let strict_objr = model.hooks.rule_policy().strict_objr_placement;
            let element = &model.elements[index];
            for kid in model.built_kids(index) {
                let here = match *kid {
                    Kid::Element(child) => {
                        if same(model, child, page)? {
                            continue;
                        } else {
                            return Ok(false);
                        }
                    }
                    Kid::Content(k) => match element.content.get(k) {
                        Some(ContentRef::Objr {
                            unindexed: true, ..
                        }) if strict_objr => return Err(NULL_REFERENCE),
                        Some(
                            ContentRef::Mcid { page: None, .. }
                            | ContentRef::Objr { page: None, .. },
                        ) if !strict_objr => continue,
                        Some(
                            ContentRef::Mcid { page: p, .. } | ContentRef::Objr { page: p, .. },
                        ) => p.ok_or(PG)?,
                        None => continue,
                    },
                };
                if Some(here) != page {
                    return Ok(false);
                }
            }
            Ok(true)
        }
        let page = first(self, index)?;
        same(self, index, page)
    }

    pub fn walk_page(&self, index: usize) -> Option<u32> {
        if let Some(&Some(known)) = self.walk_pages.borrow().get(index) {
            return known;
        }
        let element = &self.elements[index];
        let page = self.built_kids(index).iter().find_map(|kid| match *kid {
            Kid::Element(child) => self.walk_page(child),
            Kid::Content(k) => match element.content.get(k) {
                Some(
                    ContentRef::Mcid {
                        page: Some(page), ..
                    }
                    | ContentRef::Objr {
                        own_page: Some(page),
                        ..
                    },
                ) => Some(*page),
                _ => None,
            },
        });
        remember(&self.walk_pages, self.elements.len(), index, page);
        page
    }

    pub fn first_kid_page(&self, index: usize) -> Result<Option<u32>, &'static str> {
        if let Some(Some(known)) = self.first_kid_pages.borrow().get(index) {
            return *known;
        }
        let strict_objr = self.hooks.rule_policy().strict_objr_placement;
        let element = &self.elements[index];
        let mut found = Ok(None);
        for kid in self.built_kids(index) {
            match *kid {
                Kid::Element(child) => match self.first_kid_page(child) {
                    Ok(None) => continue,
                    other => {
                        found = other;
                        break;
                    }
                },
                Kid::Content(k) => match element.content.get(k) {
                    Some(
                        ContentRef::Mcid {
                            page: Some(page), ..
                        }
                        | ContentRef::Objr {
                            own_page: Some(page),
                            ..
                        },
                    ) => {
                        found = Ok(Some(*page));
                        break;
                    }
                    Some(ContentRef::Objr {
                        unindexed: true, ..
                    }) if strict_objr => {
                        found = Err(NULL_REFERENCE);
                        break;
                    }
                    _ => {}
                },
            }
        }
        remember(&self.first_kid_pages, self.elements.len(), index, found);
        found
    }

    pub fn failure_reachable(&self, index: usize) -> bool {
        if let Some(&Some(known)) = self.failures_reachable.borrow().get(index) {
            return known;
        }
        let reachable = self.kid_error[index].is_some()
            || self
                .built_kids(index)
                .iter()
                .any(|kid| matches!(*kid, Kid::Element(child) if self.failure_reachable(child)));
        remember(
            &self.failures_reachable,
            self.elements.len(),
            index,
            reachable,
        );
        reachable
    }

    pub fn page_walk_throws(&self, index: usize) -> bool {
        if !self.hooks.rule_policy().strict_objr_placement {
            return false;
        }
        self.first_kid_page(index).is_err()
    }

    pub fn bounds_walk_throws(&self, index: usize) -> bool {
        if !self.hooks.rule_policy().strict_objr_placement {
            return false;
        }
        if let Some(&Some(known)) = self.bounds_throws.borrow().get(index) {
            return known;
        }
        let element = &self.elements[index];
        let throws = element.content.iter().any(|c| {
            matches!(
                c,
                ContentRef::Objr {
                    unbounded: true,
                    ..
                }
            )
        }) || self.kid_elements(index).any(|c| self.bounds_walk_throws(c));
        remember(&self.bounds_throws, self.elements.len(), index, throws);
        throws
    }

    /// Locates a finding on an element's first page, including `/Rect` bounds of referenced
    /// page annotations.
    pub fn field_location(&self, index: usize) -> Occurrence {
        fn bounds(model: &StructureModel, index: usize, page: u32) -> Option<Bounds> {
            let element = &model.elements[index];
            let mut b = None;
            let mut own = false;
            for kid in model.built_kids(index) {
                let part = match *kid {
                    Kid::Element(child) => bounds(model, child, page),
                    Kid::Content(k) => match element.content.get(k) {
                        Some(ContentRef::Mcid { page: Some(p), .. }) if *p == page && !own => {
                            own = true;
                            model.own_locations[index].bounds_on(page)
                        }
                        Some(ContentRef::Objr {
                            page: p, object, ..
                        }) if p.or_else(|| model.annotation_pages.get(object).copied())
                            == Some(page)
                            && model.is_page_annotation(*object) =>
                        {
                            model
                                .doc
                                .get_object(*object)
                                .ok()
                                .and_then(|o| get_dict(model.doc, o))
                                .and_then(|d| get_dict_entry(model.doc, d, b"Rect"))
                                .and_then(|r| get_rect_resolved(model.doc, r))
                                .map(|r| Bounds::new(r[0], r[1], r[2], r[3]))
                        }
                        _ => None,
                    },
                };
                if let Some(part) = part {
                    b = union(b, part);
                }
            }
            b
        }
        match self.walk_page(index) {
            Some(page) => Occurrence::at(Some(page), bounds(self, index, page)),
            None => Occurrence::document(),
        }
    }

    pub fn failure_location(&self, index: usize) -> Occurrence {
        let element = &self.elements[index];
        let mut places = Places::default();
        for kid in &element.kids[..self.kid_error_prefix[index].min(element.kids.len())] {
            match *kid {
                Kid::Element(child) => {
                    if self.checked_location(child).is_err() {
                        return Occurrence::document();
                    }
                    places.add_all(&self.locations[child]);
                }
                Kid::Content(_) => places.add_all(&self.own_locations[index]),
            }
        }
        Self::occurrence(&places)
    }

    pub fn own_location(&self, index: usize) -> Occurrence {
        Self::occurrence(&self.own_locations[index])
    }

    fn occurrence(places: &Places) -> Occurrence {
        match places.0.first() {
            Some(&(page, _)) => Occurrence::at(Some(page), places.total()),
            None => Occurrence::document(),
        }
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

    pub fn ancestors(&self, index: usize) -> impl Iterator<Item = usize> + '_ {
        std::iter::successors(self.elements[index].parent, move |&i| {
            self.elements[i].parent
        })
    }

    pub fn parent_element(&self, index: usize) -> Option<usize> {
        let id = self.dicts.get(index)?.get_opt(b"P")?.as_reference().ok()?;
        let parent = self
            .doc
            .get_object(id)
            .ok()
            .and_then(|o| get_dict(self.doc, o))?;
        if parent.get_opt(b"Type").and_then(|t| t.as_name().ok()) == Some(b"StructTreeRoot") {
            return None;
        }
        self.index_of.get(&id).copied()
    }

    pub fn climb_detached(&self, from: usize) -> (bool, Option<u32>) {
        let mut climbed = false;
        let mut seen = HashSet::new();
        let mut next = self
            .dicts
            .get(from)
            .and_then(|d| d.get_opt(b"P"))
            .and_then(|p| p.as_reference().ok());
        while let Some(id) = next {
            if !seen.insert(id) || seen.len() > 256 {
                break;
            }
            let Some(dict) = self
                .doc
                .get_object(id)
                .ok()
                .and_then(|o| get_dict(self.doc, o))
            else {
                break;
            };
            if dict.get_opt(b"Type").and_then(|t| t.as_name().ok()) == Some(b"StructTreeRoot") {
                break;
            }
            climbed = true;
            let page = match self.index_of.get(&id) {
                Some(&index) => crate::rules::text::first_page(self, index, false)
                    .ok()
                    .flatten(),
                None => self.raw_first_page(dict, 0),
            };
            if page.is_some() {
                return (climbed, page);
            }
            next = dict.get_opt(b"P").and_then(|p| p.as_reference().ok());
        }
        (climbed, None)
    }

    fn raw_first_page(&self, dict: &lopdf::Dictionary, depth: usize) -> Option<u32> {
        if depth > 64 {
            return None;
        }
        let page = |d: &lopdf::Dictionary| {
            d.get_opt(b"Pg")
                .and_then(|p| p.as_reference().ok())
                .and_then(|id| self.page_number(id))
        };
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
            let found = match kid {
                Object::Integer(_) => page(dict),
                Object::Dictionary(d) => match d.get_opt(b"Type").and_then(|t| t.as_name().ok()) {
                    Some(b"MCR") => page(d).or_else(|| page(dict)),
                    Some(b"OBJR") => page(d),
                    _ => self.raw_first_page(d, depth + 1),
                },
                _ => None,
            };
            if found.is_some() {
                return found;
            }
        }
        None
    }

    pub fn index_of(&self, id: &str) -> Option<usize> {
        let (n, g) = id.split_once(':')?;
        let id: ObjectId = (n.parse().ok()?, g.parse().ok()?);
        self.index_of.get(&id).copied()
    }

    pub fn inherited_lang(&self, index: usize) -> Option<String> {
        std::iter::once(index)
            .chain(self.ancestors(index))
            .find_map(|i| {
                self.text_entry(i, b"Lang")
                    .filter(|l| crate::rules::text::is_language(l))
            })
    }

    pub fn text_entry(&self, index: usize, key: &[u8]) -> Option<String> {
        self.dict(index)
            .and_then(|d| get_dict_entry(self.doc, d, key))
            .and_then(get_str)
    }

    /// Fast check for whether `index`'s dictionary holds a string text entry for `key`,
    /// avoiding UTF-8/UTF-16 decoding when the key is absent (the overwhelmingly common case).
    #[inline]
    pub fn has_text_entry(&self, index: usize, key: &[u8]) -> bool {
        let Some(dict) = self.dicts.get(index) else {
            return false;
        };
        let Some(entry) = get_dict_entry(self.doc, dict, key) else {
            return false;
        };
        matches!(entry, Object::String(..)) || get_str(entry).is_some()
    }

    pub fn owner_chain_has(&self, id: &str, key: &[u8]) -> bool {
        let Some(id) = parse_id(id).filter(|&id| self.attached(id)) else {
            return false;
        };
        let tag = match key {
            b"ActualText" => Some(1u8),
            b"Lang" => Some(2u8),
            b"Alt" => Some(3u8),
            b"E" => Some(4u8),
            _ => None,
        };
        if let Some(tag) = tag {
            if let Some(&known) = self.chain_memo.borrow().get(&(id, tag)) {
                return known;
            }
            let answer = self.chain_walk(id, key);
            self.chain_memo.borrow_mut().insert((id, tag), answer);
            answer
        } else {
            self.chain_walk(id, key)
        }
    }

    fn chain_walk(&self, id: ObjectId, key: &[u8]) -> bool {
        let mut current = self
            .doc
            .get_object(id)
            .ok()
            .and_then(|o| get_dict(self.doc, o));
        for _ in 0..256 {
            let Some(dict) = current else { return false };
            if dict.get_opt(b"Type").and_then(|t| t.as_name().ok()) == Some(b"StructTreeRoot") {
                return false;
            }
            if let Some(entry) = get_dict_entry(self.doc, dict, key) {
                if matches!(entry, Object::String(..)) || get_str(entry).is_some() {
                    return true;
                }
            }
            current = dict.get_opt(b"P").and_then(|p| get_dict(self.doc, p));
        }
        false
    }

    pub fn owner_chain_role(&self, id: &str, role: &str) -> bool {
        let mut current = parse_id(id)
            .and_then(|id| self.doc.get_object(id).ok())
            .and_then(|o| get_dict(self.doc, o));
        for _ in 0..256 {
            let Some(dict) = current else { return false };
            if dict.get_opt(b"Type").and_then(|t| t.as_name().ok()) == Some(b"StructTreeRoot") {
                return false;
            }
            if get_dict_entry(self.doc, dict, b"S")
                .and_then(structure_type)
                .is_some_and(|s| self.role_map.mapped(&s) == role)
            {
                return true;
            }
            current = dict.get_opt(b"P").and_then(|p| get_dict(self.doc, p));
        }
        false
    }

    pub fn owner_attached(&self, id: &str) -> bool {
        parse_id(id).is_some_and(|id| self.attached(id))
    }

    /// Resolves the logical parent of `index` along `/P`, skipping `NonStruct` wrappers.
    pub fn logical_parent(&self, index: usize) -> LogicalParent {
        let strict_types = self.hooks.rule_policy().strict_structure_types;
        let mut dict = self.dicts[index];
        for _ in 0..256 {
            let Some(parent) = dict.get_opt(b"P").and_then(|p| get_dict(self.doc, p)) else {
                return LogicalParent::Missing;
            };
            match parent.get_opt(b"Type").and_then(|t| t.as_name().ok()) {
                None | Some(b"StructElem") => {}
                Some(b"StructTreeRoot") => return LogicalParent::Root,
                Some(_) if strict_types => {
                    return LogicalParent::Error(
                        "Structure element ancestor has an unexpected /Type",
                    )
                }
                Some(_) => {}
            }
            let role = get_dict_entry(self.doc, parent, b"S")
                .and_then(structure_type)
                .map(|s| self.role_map.mapped(&s).to_string());
            if role.as_deref() != Some("NonStruct") {
                let index = match dict.get(b"P") {
                    Ok(Object::Reference(id)) => self.index_of.get(id).copied(),
                    _ => None,
                };
                return LogicalParent::Element(role, index);
            }
            dict = parent;
        }
        LogicalParent::Missing
    }

    /// Collects attribute dictionaries from `/C` (ClassMap) and `/A` in precedence order.
    pub fn attribute_sources(&self, index: usize) -> Result<Vec<&'a Dictionary>, &'static str> {
        let flatten = |object: &'a Object, out: &mut Vec<&'a Dictionary>| match self
            .doc
            .dereference(object)
            .map(|(_, o)| o)
        {
            Ok(Object::Dictionary(d)) => out.push(d),
            Ok(Object::Array(items)) => {
                let items = items.iter().take(MAX_ATTRIBUTE_OBJECTS);
                out.extend(items.filter_map(|i| match self.doc.dereference(i) {
                    Ok((_, Object::Dictionary(d))) => Some(d),
                    _ => None,
                }))
            }
            _ => {}
        };
        let mut sources = Vec::new();
        let strict_attrs = self.hooks.rule_policy().strict_attributes;
        if let Some(class) = self.dicts[index].get_opt(b"C") {
            let class_map = self
                .root
                .and_then(|r| get_dict_entry(self.doc, r, b"ClassMap"))
                .and_then(|m| get_dict(self.doc, m));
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
                _ if strict_attrs => {
                    return Err("Structure attribute (/A or /C) has an unusable type")
                }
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
            match self.doc.dereference(a).map(|(_, o)| o) {
                Ok(Object::Stream(_)) if strict_attrs => {
                    return Err("Structure attribute (/A) is a stream")
                }
                Ok(Object::Stream(stream)) => sources.push(&stream.dict),
                Ok(Object::Dictionary(_) | Object::Array(_)) => flatten(a, &mut sources),
                _ if strict_attrs => {
                    return Err("Structure attribute (/A or /C) has an unusable type")
                }
                _ => {}
            }
        }
        Ok(sources)
    }

    pub fn placement(&self, index: usize) -> Result<Option<Placement>, String> {
        let strict_attrs = self.hooks.rule_policy().strict_attributes;
        let mut result = None;
        for dict in self.attribute_sources(index).map_err(str::to_string)? {
            let Some(value) = dict
                .get_opt(b"Placement")
                .and_then(|v| self.doc.dereference(v).ok())
                .and_then(|(_, v)| v.as_name().ok())
            else {
                continue;
            };
            result = Some(match value {
                b"Block" => Placement::Block,
                b"Inline" => Placement::Inline,
                b"Before" => Placement::Before,
                b"Start" => Placement::Start,
                b"End" => Placement::End,
                other if strict_attrs => {
                    return Err(format!(
                        "Unrecognised /Placement value {}",
                        String::from_utf8_lossy(other)
                    ))
                }
                _ => continue,
            });
        }
        Ok(result)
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
        if !matches!(
            resolved(b"C"),
            None | Some(Ok(Object::Name(_) | Object::Array(_)))
        ) {
            defects.push((
                "file-syntax/attribute-value",
                "Structure element whose /C is no name or array (ISO 32000-1, Table 323)"
                    .to_string(),
            ));
        }
        if !matches!(
            resolved(b"A"),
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
        for source in self.attribute_sources(index).unwrap_or_default() {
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

    pub fn attribute(&self, index: usize, key: &[u8]) -> Option<&'a Object> {
        let a = self
            .dict(index)
            .and_then(|d| get_dict_entry(self.doc, d, b"A"))?;
        let dicts: Vec<&Dictionary> = match a {
            Object::Array(items) => {
                let items = items.iter().take(MAX_ATTRIBUTE_OBJECTS);
                items.filter_map(|i| get_dict(self.doc, i)).collect()
            }
            other => get_dict(self.doc, other).into_iter().collect(),
        };
        dicts
            .into_iter()
            .find_map(|d| get_dict_entry(self.doc, d, key))
    }

    pub fn owned_attribute(&self, index: usize, owner: &str, key: &[u8]) -> Option<&'a Object> {
        let a = self
            .dict(index)
            .and_then(|d| get_dict_entry(self.doc, d, b"A"))?;
        let dicts: Vec<&Dictionary> = match a {
            Object::Array(items) => {
                let items = items.iter().take(MAX_ATTRIBUTE_OBJECTS);
                items.filter_map(|i| get_dict(self.doc, i)).collect()
            }
            other => get_dict(self.doc, other).into_iter().collect(),
        };
        let first = dicts.into_iter().find(|d| {
            get_dict_entry(self.doc, d, b"O")
                .and_then(get_name_string)
                .as_deref()
                == Some(owner)
        })?;
        get_dict_entry(self.doc, first, key)
    }
}

/// Computes bounds of `leaves` in the coordinate space of `stream` (`None` = page space).
pub(crate) fn node_bounds(
    pc: &PageContent,
    leaves: &[usize],
    stream: Option<&str>,
    placement: Option<[f64; 6]>,
) -> Option<Bounds> {
    let stream_of = |l: usize| pc.leaves[l].raw["streamObjectId"].as_str();
    let mut bounds = None;
    let mut k = 0;
    while k < leaves.len() {
        let leaf = &pc.leaves[leaves[k]];
        if stream_of(leaves[k]) != stream {
            for i in 0..leaf.rects.len() {
                let b = match placement {
                    Some(p) => leaf.in_stream_box(i, p),
                    None => leaf.placed(i),
                };
                if let Some(b) = b {
                    bounds = union(bounds, b);
                }
            }
            k += 1;
            continue;
        }
        if leaf.kind == LeafKind::Form {
            let end = (k + 1..leaves.len())
                .find(|&j| stream_of(leaves[j]) == stream)
                .unwrap_or(leaves.len());
            let child = leaf.raw["objectId"].as_str();
            let child_placement = leaves[k + 1..end]
                .iter()
                .map(|&j| &pc.leaves[j])
                .find(|l| l.raw["streamObjectId"].as_str() == child)
                .map(|l| l.placement.unwrap_or(crate::content_model::IDENTITY));
            if let (Some(_), Some(cp)) = (child, child_placement) {
                if let Some(inner) = node_bounds(pc, &leaves[k + 1..end], child, Some(cp)) {
                    let relative = match placement {
                        Some(p) => crate::content_model::invert(p)
                            .map(|i| crate::content_model::then(cp, i)),
                        None => Some(cp),
                    };
                    if let Some(relative) = relative {
                        bounds = union(bounds, crate::content_model::map_box(relative, inner));
                    }
                }
            }
            k = end;
            continue;
        }
        if !(leaf.kind == LeafKind::Path && stream.is_none()) {
            for i in 0..leaf.rects.len() {
                let b = if stream.is_none() {
                    leaf.rects[i]
                } else {
                    leaf.own_box(i)
                };
                if let Some(b) = b {
                    bounds = union(bounds, b);
                }
            }
        }
        k += 1;
    }
    bounds
}

pub fn kids<'a>(doc: &'a Document, dict: &'a Dictionary) -> Vec<&'a Object> {
    match get_dict_entry(doc, dict, b"K") {
        Some(Object::Array(items)) => items.iter().collect(),
        Some(_) => dict.get_opt(b"K").into_iter().collect(),
        None => Vec::new(),
    }
}
