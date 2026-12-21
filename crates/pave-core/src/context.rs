// Copyright 2026 Matias Miranda Noriega (NullPtrError)
// SPDX-License-Identifier: MPL-2.0

use crate::hooks::{DefaultHooks, ScanHooks};
use crate::pdf_utils::*;
use lopdf::{Dictionary, Document, Object, ObjectId};
use std::collections::{BTreeMap, HashMap, HashSet};

static DEFAULT_HOOKS: DefaultHooks = DefaultHooks;

pub struct ValidationContext<'a> {
    pub doc: &'a Document,
    pub catalog: &'a Dictionary,
    pub pages: BTreeMap<u32, ObjectId>,
    pub role_map: HashMap<String, String>,
    pub struct_tree_root_id: Option<ObjectId>,
    pub struct_tree_root: Option<&'a Dictionary>,
    pub parent_tree: HashMap<i64, Vec<Option<ObjectId>>>,
    /// ParentTree entries that are a single structure element: the parent of an
    /// annotation or XObject with that `/StructParent` key (ISO 32000-1, 14.7.4.4).
    pub object_parents: HashMap<i64, ObjectId>,
    pub stream_struct_parents: HashMap<(u32, Option<ObjectId>), i64>,
    /// Full ParentTree entries read regardless of `/Limits` and key order (`number_tree_entries`),
    /// used when `RulePolicy::strict_parent_tree` is false.
    parent_entries: Option<HashMap<i64, &'a Object>>,
    /// Reason the ParentTree is not a valid number tree (ISO 32000-1, 7.9.7), if defective.
    pub parent_tree_defect: Option<String>,
    /// Indirect objects rejected by an optional pre-scan parser, with diagnostic messages.
    pub unparsable: HashMap<ObjectId, String>,
    /// Active scan hooks supplying rule policy and optional overrides.
    pub hooks: &'a dyn ScanHooks,
}

/// Every `/Nums` pair of a number tree, keeping the first entry for each integer key
/// regardless of `/Limits` and key ordering (ISO 32000-1, 7.9.7).
fn number_tree_entries<'a>(
    doc: &'a Document,
    node: &'a Dictionary,
    out: &mut HashMap<i64, &'a Object>,
    visited: &mut HashSet<usize>,
    depth: usize,
) {
    if depth > 32 || !visited.insert(node as *const Dictionary as usize) {
        return;
    }
    if let Some(nums) = get_dict_entry(doc, node, b"Nums").and_then(|n| get_array(doc, n)) {
        for pair in nums.as_chunks::<2>().0 {
            if let Some(Object::Integer(key)) = resolve(doc, &pair[0]) {
                out.entry(*key).or_insert(&pair[1]);
            }
        }
    }
    for kid in get_dict_entry(doc, node, b"Kids")
        .and_then(|k| get_array(doc, k))
        .into_iter()
        .flatten()
    {
        if let Some(kid) = get_dict(doc, kid) {
            number_tree_entries(doc, kid, out, visited, depth + 1);
        }
    }
}

/// Validates a PDF number tree per ISO 32000-1, 7.9.7: non-root `/Limits` of two integers,
/// even `/Nums` length, integer keys in strictly ascending order, `/Limits` spanning keys,
/// and dictionary kids. Returns `Ok(span)` when valid.
fn number_tree_defect(
    doc: &Document,
    node: &Dictionary,
    root: bool,
    last: &mut Option<i64>,
    visited: &mut HashSet<usize>,
    depth: usize,
) -> Result<Option<(i64, i64)>, &'static str> {
    if depth > 32 {
        return Err("it is nested too deeply");
    }
    if !visited.insert(node as *const Dictionary as usize) {
        return Err("a node references a shared or cyclic descendant");
    }
    let integer = |o: &Object| match resolve(doc, o) {
        Some(Object::Integer(i)) => Some(*i),
        _ => None,
    };
    let limits = if root {
        None
    } else {
        let limits = get_dict_entry(doc, node, b"Limits")
            .and_then(|l| get_array(doc, l))
            .filter(|l| l.len() == 2)
            .and_then(|l| Some((integer(&l[0])?, integer(&l[1])?)));
        Some(limits.ok_or("a node below the root has no /Limits of two integers")?)
    };
    let mut span: Option<(i64, i64)> = None;
    let widen = |span: &mut Option<(i64, i64)>, (lo, hi): (i64, i64)| {
        *span = Some(span.map_or((lo, hi), |(a, b)| (a.min(lo), b.max(hi))))
    };
    if let Some(nums) = get_dict_entry(doc, node, b"Nums").and_then(|n| get_array(doc, n)) {
        if nums.len() % 2 != 0 {
            return Err("a /Nums array has an odd number of elements");
        }
        for pair in nums.as_chunks::<2>().0 {
            let key = integer(&pair[0]).ok_or("a key is no integer")?;
            if last.is_some_and(|l| key <= l) {
                return Err("its keys are not in ascending order");
            }
            *last = Some(key);
            widen(&mut span, (key, key));
        }
    }
    for kid in get_dict_entry(doc, node, b"Kids")
        .and_then(|k| get_array(doc, k))
        .into_iter()
        .flatten()
    {
        let kid = get_dict(doc, kid).ok_or("a kid is no dictionary")?;
        if let Some(kid_span) = number_tree_defect(doc, kid, false, last, visited, depth + 1)? {
            widen(&mut span, kid_span);
        }
    }
    if let (Some((lo, hi)), Some((a, b))) = (limits, span) {
        if a < lo || b > hi {
            return Err("a node's /Limits do not span its keys");
        }
    }
    Ok(span)
}

fn parse_number_tree(
    doc: &Document,
    dict: &Dictionary,
    out: &mut HashMap<i64, Vec<Option<ObjectId>>>,
    objects: &mut HashMap<i64, ObjectId>,
    visited: &mut HashSet<usize>,
    depth: usize,
) {
    if depth > 32 || !visited.insert(dict as *const Dictionary as usize) {
        return;
    }
    if let Some(nums) = get_dict_entry(doc, dict, b"Nums") {
        if let Some(arr) = get_array(doc, nums) {
            for chunk in arr.chunks(2) {
                if chunk.len() == 2 {
                    if let Ok(k) = chunk[0].as_i64() {
                        if let Ok((_, val_obj)) = doc.dereference(&chunk[1]) {
                            match val_obj {
                                Object::Array(arr) => {
                                    let refs: Vec<Option<ObjectId>> = arr
                                        .iter()
                                        .map(|item| match item {
                                            Object::Reference(id) => Some(*id),
                                            _ => None,
                                        })
                                        .collect();
                                    out.insert(k, refs);
                                }
                                Object::Reference(id) => {
                                    out.insert(k, vec![Some(*id)]);
                                }
                                Object::Dictionary(_) => {
                                    if let Object::Reference(id) = &chunk[1] {
                                        objects.insert(k, *id);
                                    }
                                }
                                _ => {}
                            }
                        }
                    }
                }
            }
        }
    }
    if let Some(kids) = get_dict_entry(doc, dict, b"Kids") {
        if let Some(kids_arr) = get_array(doc, kids) {
            for kid_ref in kids_arr {
                if let Some(kid_dict) = get_dict(doc, kid_ref) {
                    parse_number_tree(doc, kid_dict, out, objects, visited, depth + 1);
                }
            }
        }
    }
}

fn collect_xobject_struct_parents(
    doc: &Document,
    p_num: u32,
    res_dict: &Dictionary,
    out: &mut HashMap<(u32, Option<ObjectId>), i64>,
    seen_res: &mut HashSet<usize>,
    seen_xobjs: &mut HashSet<ObjectId>,
    depth: usize,
) {
    if depth > 8 || !seen_res.insert(res_dict as *const Dictionary as usize) {
        return;
    }
    if let Some(xobjs) = res_dict.get_opt(b"XObject").and_then(|x| get_dict(doc, x)) {
        for (_xname, xval) in xobjs.iter() {
            if let Ok((xid, Object::Stream(xs))) = doc.dereference(xval) {
                if let Some(id) = xid {
                    if !seen_xobjs.insert(id) {
                        continue;
                    }
                }
                if let Ok(sp) = xs.dict.get(b"StructParents").and_then(|v| v.as_i64()) {
                    out.insert((p_num, xid), sp);
                }
                if let Some(sub_res) = xs.dict.get_opt(b"Resources").and_then(|r| get_dict(doc, r))
                {
                    collect_xobject_struct_parents(
                        doc,
                        p_num,
                        sub_res,
                        out,
                        seen_res,
                        seen_xobjs,
                        depth + 1,
                    );
                }
            }
        }
    }
}

impl<'a> ValidationContext<'a> {
    pub fn new(doc: &'a Document) -> Result<Self, String> {
        Self::new_with_hooks(doc, &DEFAULT_HOOKS)
    }

    pub fn new_with_hooks(doc: &'a Document, hooks: &'a dyn ScanHooks) -> Result<Self, String> {
        let catalog = doc
            .catalog()
            .map_err(|e| format!("Missing document catalog: {:?}", e))?;
        let pages = doc.get_pages();

        let mut struct_tree_root_id = None;
        let mut struct_tree_root = None;

        if let Ok(st_obj) = catalog.get(b"StructTreeRoot") {
            if let Object::Reference(id) = st_obj {
                struct_tree_root_id = Some(*id);
            }
            if let Some(st_dict) = get_dict(doc, st_obj) {
                struct_tree_root = Some(st_dict);
            }
        }

        let mut role_map = HashMap::new();
        if let Some(st_dict) = struct_tree_root {
            if let Some(rm_obj) = get_dict_entry(doc, st_dict, b"RoleMap") {
                if let Some(rm_dict) = get_dict(doc, rm_obj) {
                    for (custom, standard) in rm_dict.iter() {
                        let resolved = match standard {
                            lopdf::Object::Reference(id) => doc.get_object(*id).ok(),
                            other => Some(other),
                        };
                        if let Some(lopdf::Object::Name(target)) = resolved {
                            role_map.insert(
                                String::from_utf8_lossy(custom).into_owned(),
                                String::from_utf8_lossy(target).into_owned(),
                            );
                        }
                    }
                }
            }
        }

        let mut parent_tree = HashMap::new();
        let mut object_parents = HashMap::new();
        if let Some(st_dict) = struct_tree_root {
            if let Ok(pt_obj) = st_dict.get(b"ParentTree") {
                if let Some(pt_dict) = get_dict(doc, pt_obj) {
                    parse_number_tree(
                        doc,
                        pt_dict,
                        &mut parent_tree,
                        &mut object_parents,
                        &mut HashSet::new(),
                        0,
                    );
                }
            }
        }

        let mut stream_struct_parents = HashMap::new();
        for (&p_num, &p_id) in &pages {
            if let Ok(p_dict) = doc.get_object(p_id).and_then(|o| o.as_dict()) {
                if let Ok(sp) = p_dict.get(b"StructParents").and_then(|v| v.as_i64()) {
                    stream_struct_parents.insert((p_num, None), sp);
                }
                if let Some(res) = p_dict.get_opt(b"Resources").and_then(|r| get_dict(doc, r)) {
                    let mut seen_res = HashSet::new();
                    let mut seen_xobjs = HashSet::new();
                    collect_xobject_struct_parents(
                        doc,
                        p_num,
                        res,
                        &mut stream_struct_parents,
                        &mut seen_res,
                        &mut seen_xobjs,
                        0,
                    );
                }
            }
        }

        let tree = struct_tree_root
            .and_then(|r| get_dict_entry(doc, r, b"ParentTree"))
            .and_then(|t| get_dict(doc, t));
        let strict_parent_tree = hooks.rule_policy().strict_parent_tree;
        let (parent_entries, parent_tree_defect) = match tree {
            Some(tree) if !strict_parent_tree => {
                let mut entries = HashMap::new();
                number_tree_entries(doc, tree, &mut entries, &mut HashSet::new(), 0);
                (
                    Some(entries),
                    number_tree_defect(doc, tree, true, &mut None, &mut HashSet::new(), 0)
                        .err()
                        .map(str::to_string),
                )
            }
            _ => (None, None),
        };

        Ok(Self {
            doc,
            catalog,
            pages,
            role_map,
            struct_tree_root_id,
            struct_tree_root,
            parent_tree,
            object_parents,
            stream_struct_parents,
            parent_entries,
            parent_tree_defect,
            unparsable: HashMap::new(),
            hooks,
        })
    }

    /// Returns the readable `/Annots` entries of `page` together with the first unparsable
    /// object diagnostic, if any. Under `RulePolicy::stop_annotations_on_unparsable`, reading
    /// stops at the first rejected indirect object; otherwise rejected entries are skipped.
    pub fn page_annotations(&self, page: &'a Dictionary) -> (Vec<&'a Object>, Option<&str>) {
        let rejected = |o: &Object| {
            o.as_reference()
                .ok()
                .and_then(|id| self.unparsable.get(&id))
                .map(String::as_str)
        };
        let Some(annots) = page.get_opt(b"Annots") else {
            return (Vec::new(), None);
        };
        if let Some(error) = rejected(annots) {
            return (Vec::new(), Some(error));
        }
        let Some(annots) = get_array(self.doc, annots) else {
            return (Vec::new(), None);
        };
        let stop = self.hooks.rule_policy().stop_annotations_on_unparsable;
        let mut error = None;
        let mut visible = Vec::with_capacity(annots.len());
        for item in annots {
            match rejected(item) {
                None => visible.push(item),
                Some(e) => {
                    error = error.or(Some(e));
                    if stop {
                        break;
                    }
                }
            }
        }
        (visible, error)
    }

    /// Looks up `key` in the document's ParentTree.
    pub fn parent_tree_get(&self, key: i64) -> Result<Option<&'a Object>, String> {
        if let Some(entries) = &self.parent_entries {
            return Ok(entries.get(&key).copied());
        }
        let Some(root) = self
            .struct_tree_root
            .and_then(|r| get_dict_entry(self.doc, r, b"ParentTree"))
            .and_then(|t| get_dict(self.doc, t))
        else {
            return Ok(None);
        };
        self.hooks.parent_tree_lookup(self.doc, root, key)
    }

    /// Resolves custom tags through the RoleMap to their standard PDF/UA tag name.
    pub fn resolve_tag<'s>(&'s self, tag: &'s str) -> &'s str {
        let mut current = tag;
        let mut depth = 0;
        while let Some(mapped) = self.role_map.get(current) {
            current = mapped.as_str();
            depth += 1;
            if depth > 16 {
                break;
            }
        }
        current
    }
}
