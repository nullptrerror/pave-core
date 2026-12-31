// Copyright 2026 Matias Miranda Noriega (NullPtrError)
// SPDX-License-Identifier: MPL-2.0

use crate::fasthash::{FastMap, FastSet};
use crate::hooks::{DefaultHooks, ScanHooks};
use crate::pdf_utils::*;
use crate::role_map::{structure_type, type_name, RoleMap};
use lopdf::{Dictionary, Document, Object, ObjectId};
use std::collections::BTreeMap;

static DEFAULT_HOOKS: DefaultHooks = DefaultHooks;

pub struct ValidationContext<'a> {
    pub doc: &'a Document,
    pub catalog: &'a Dictionary,
    pub pages: BTreeMap<u32, ObjectId>,
    /// The pages whose annotations are not read, by the address of their dictionaries.
    unread_annotations: FastSet<usize>,
    pub role_map: RoleMap,
    /// The part of PDF/UA that the file is checked against: 2 if its metadata names it, else 1.
    pub part: u32,
    pub struct_tree_root_id: Option<ObjectId>,
    pub struct_tree_root: Option<&'a Dictionary>,
    /// ParentTree entries read regardless of `/Limits` and key order (`number_tree_entries`).
    parent_entries: FastMap<i64, &'a Object>,
    /// Reason the ParentTree is not a valid number tree (ISO 32000-1, 7.9.7), if defective.
    pub parent_tree_defect: Option<String>,
    /// Active scan hooks supplying optional overrides.
    pub hooks: &'a dyn ScanHooks,
}

/// Every `/Nums` pair of a number tree, keeping the first entry for each integer key
/// regardless of `/Limits` and key ordering (ISO 32000-1, 7.9.7).
fn number_tree_entries<'a>(
    doc: &'a Document,
    node: &'a Dictionary,
    out: &mut FastMap<i64, &'a Object>,
    visited: &mut FastSet<usize>,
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
    visited: &mut FastSet<usize>,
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

fn listed_annotations<'a>(doc: &'a Document, page: &'a Dictionary) -> &'a [Object] {
    page.get_opt(b"Annots")
        .and_then(|annots| get_array(doc, annots))
        .map_or(&[], Vec::as_slice)
}

/// The document catalog, or why there is none to read.
pub(crate) fn catalog_of(doc: &Document) -> Result<&Dictionary, String> {
    doc.catalog().map_err(|e| {
        // Decryption removes `/Encrypt`, so it is still there if the password is not known.
        if doc.is_encrypted() {
            "The file is protected with a password, so it cannot be checked".to_string()
        } else {
            format!("The file has no document catalog: {e}")
        }
    })
}

impl<'a> ValidationContext<'a> {
    pub fn new(doc: &'a Document) -> Result<Self, String> {
        Self::new_with_hooks(doc, &DEFAULT_HOOKS)
    }

    pub fn new_with_hooks(doc: &'a Document, hooks: &'a dyn ScanHooks) -> Result<Self, String> {
        let catalog = catalog_of(doc)?;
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

        let mut role_map: std::collections::HashMap<String, String> =
            std::collections::HashMap::new();
        if let Some(st_dict) = struct_tree_root {
            if let Some(rm_obj) = get_dict_entry(doc, st_dict, b"RoleMap") {
                if let Some(rm_dict) = get_dict(doc, rm_obj) {
                    for (custom, standard) in rm_dict.iter() {
                        let resolved = match standard {
                            lopdf::Object::Reference(id) => doc.get_object(*id).ok(),
                            other => Some(other),
                        };
                        if let Some(target) = resolved.and_then(structure_type) {
                            role_map.insert(type_name(custom), target);
                        }
                    }
                }
            }
        }

        // PDF/UA-1 is about PDF 1.7, which knows no namespaces.
        let mut role_map = RoleMap::new(role_map);
        let declared = crate::rules::catalog::declared_part(doc, catalog);
        if declared != Some(1) {
            role_map = role_map.with_namespaces();
        }

        let tree = struct_tree_root
            .and_then(|r| get_dict_entry(doc, r, b"ParentTree"))
            .and_then(|t| get_dict(doc, t));
        let mut parent_entries = FastMap::default();
        let mut parent_tree_defect = None;
        if let Some(tree) = tree {
            number_tree_entries(doc, tree, &mut parent_entries, &mut FastSet::default(), 0);
            let checked =
                number_tree_defect(doc, tree, true, &mut None, &mut FastSet::default(), 0);
            parent_tree_defect = checked.err().map(str::to_string);
        }

        let mut lists = SharedLists::default();
        let dictionaries = pages.values().filter_map(|&page| doc.get_object(page).ok());
        let unread_annotations = dictionaries
            .filter_map(|page| get_dict(doc, page))
            .filter(|page| !lists.reads(listed_annotations(doc, page)))
            .map(|page| std::ptr::from_ref(page) as usize)
            .collect();

        Ok(Self {
            doc,
            catalog,
            unread_annotations,
            pages,
            role_map,
            part: declared.filter(|&part| part == 2).unwrap_or(1),
            struct_tree_root_id,
            struct_tree_root,
            parent_entries,
            parent_tree_defect,
            hooks,
        })
    }

    /// The entries of the `/Annots` array of `page`, or none if they are not read.
    pub fn page_annotations(&self, page: &'a Dictionary) -> &'a [Object] {
        if self.reads_annotations(page) {
            listed_annotations(self.doc, page)
        } else {
            &[]
        }
    }

    /// Whether the annotations of `page` are read. They are, unless many pages share a list.
    pub fn reads_annotations(&self, page: &Dictionary) -> bool {
        let page = std::ptr::from_ref(page) as usize;
        !self.unread_annotations.contains(&page)
    }

    /// Looks up `key` in the document's ParentTree.
    pub fn parent_tree_get(&self, key: i64) -> Option<&'a Object> {
        self.parent_entries.get(&key).copied()
    }
}
