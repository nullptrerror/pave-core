// Copyright 2026 Matias Miranda Noriega (NullPtrError)
// SPDX-License-Identifier: MPL-2.0

use crate::fasthash::FastMap;
use crate::hooks::CollectorExtensionData;
use crate::issues::{references, rule_of, INCOMPLETE};
use crate::models::*;
use crate::structure_model::StructureModel;
use std::collections::{BTreeMap, HashMap, HashSet};

const PROFILES: [&str; 3] = ["pdfua", "wcag", "quality"];

/// What tells the listed occurrences of a page apart: their bounds (`+0.0` folds `-0.0`), or
/// their context where there are none.
#[derive(PartialEq, Eq, Hash)]
enum Place<'a> {
    Bounds([u64; 4]),
    Context(Option<&'a str>),
}

#[inline]
fn place(occurrence: &Occurrence) -> Place<'_> {
    match occurrence.bounds {
        Some(b) => Place::Bounds([b.left, b.bottom, b.right, b.top].map(|v| (v + 0.0).to_bits())),
        None => Place::Context(occurrence.context.as_deref()),
    }
}

#[inline]
fn place_hash(key: &Place) -> u32 {
    use std::hash::BuildHasher;
    std::hash::BuildHasherDefault::<crate::fasthash::FastHasher>::default().hash_one(key) as u32
}

/// Mixes a 32-bit location hash across 64 bits for `hashbrown::HashTable`.
#[inline]
fn table_hash(hash: u32) -> u64 {
    (hash as u64).wrapping_mul(0x9E37_79B9_7F4A_7C15)
}

/// Per-page deduplication table storing `(occ_idx - base, hash)`.
/// Partitioning by page keeps active probes in L1 cache and lets disjoint-page merges
/// shift `base` in O(1) without rehashing or visiting individual occurrences.
#[derive(Default)]
struct PageListed {
    base: u32,
    table: hashbrown::HashTable<(u32, u32)>,
    /// How many of them have no bounds.
    without_bounds: usize,
}

/// How many occurrences without bounds a finding lists for one page or for the document. The rest
/// is counted only.
const MAX_WITHOUT_BOUNDS: usize = 10_000;

impl PageListed {
    #[inline]
    fn insert_if_new(&mut self, occurrences: &[Occurrence], occurrence: &Occurrence) -> bool {
        let key = place(occurrence);
        let hash = place_hash(&key);
        let h64 = table_hash(hash);
        let base = self.base;
        if self
            .table
            .find(h64, |&(rel, h)| {
                h == hash && place(&occurrences[(base + rel) as usize]) == key
            })
            .is_some()
        {
            return false;
        }
        if occurrence.bounds.is_none() {
            if self.without_bounds >= MAX_WITHOUT_BOUNDS {
                return false;
            }
            self.without_bounds += 1;
        }
        let at = u32::try_from(occurrences.len()).expect("fewer than 2^32 locations in a group");
        if self.table.is_empty() {
            self.base = at;
        }
        debug_assert!(at >= self.base);
        self.table
            .insert_unique(h64, (at - self.base, hash), |&(_, h)| table_hash(h));
        true
    }
}

/// Per-group location index partitioned by `Occurrence::page_number`, caching the active
/// page slot so consecutive same-page findings avoid outer map lookups.
#[derive(Default)]
struct GroupListed {
    hot_page: Option<Option<u32>>,
    hot: PageListed,
    pages: FastMap<Option<u32>, PageListed>,
}

impl GroupListed {
    #[inline]
    fn page_mut(&mut self, page: Option<u32>) -> &mut PageListed {
        if self.hot_page == Some(page) {
            return &mut self.hot;
        }
        if let Some(prev) = self.hot_page {
            self.pages.insert(prev, std::mem::take(&mut self.hot));
        }
        self.hot = self.pages.remove(&page).unwrap_or_default();
        self.hot_page = Some(page);
        &mut self.hot
    }

    #[inline]
    fn insert_if_new(&mut self, occurrences: &[Occurrence], occurrence: &Occurrence) -> bool {
        self.page_mut(occurrence.page_number)
            .insert_if_new(occurrences, occurrence)
    }

    fn flush_hot(&mut self) {
        if let Some(prev) = self.hot_page.take() {
            self.pages.insert(prev, std::mem::take(&mut self.hot));
        }
    }

    fn merge_disjoint(&mut self, mut other: GroupListed, base_offset: u32) {
        other.flush_hot();
        self.flush_hot();
        self.pages.reserve(other.pages.len());
        for (pg, mut pl) in other.pages {
            pl.base += base_offset;
            self.pages.insert(pg, pl);
        }
    }
}

/// Accumulates validation findings in PAVE's compact report shape: issues are grouped by
/// id, caption, and status; every finding is counted (`occurrenceCount`, `pages`,
/// `documentOccurrences`) while `occurrences` lists each distinct location once. Findings without
/// bounds are told apart by their context.
pub struct IssueCollector {
    groups: Vec<IssueGroup>,
    index: HashMap<(String, String, String), usize>,
    /// Index of the most recently updated group (findings frequently arrive in runs).
    last: Option<usize>,
    /// Per group, finding counts per page (serialized as string keys in `IssueGroup::pages`).
    page_counts: Vec<FastMap<u32, usize>>,
    /// Per group, cached `(page_number, pending_count)` avoiding `FastMap` probes on page runs.
    last_page: Vec<(u32, usize)>,
    /// Per profile (`PROFILES` order), passed, warned, and failed counts.
    counts: [SummaryCounts; 3],
    /// Checks terminated by an unrecoverable structure error, mapped to the cutoff element index.
    terminated: HashMap<String, usize>,
    terminated_profiles: Vec<String>,
    /// Checks terminated during page-content traversal, mapped to their `(page, leaf)` cutoff.
    content_cutoff: HashMap<String, (u32, usize)>,
    /// `(check, element_index)` callbacks aborted by an unparsable content stream.
    aborted: HashSet<(String, usize)>,
    /// Per group, distinct locations already listed, partitioned by page number.
    listed: Vec<GroupListed>,
    /// Per group, whether its list was cut. Nothing is added to it then.
    cut: Vec<bool>,
    /// Occurrences in all lists.
    total_listed: usize,
    /// How many occurrences the report lists at most.
    most: usize,
    /// Messages of unparsable content streams that terminate checks rather than emitting
    /// `file-syntax/unlocatable`.
    pub escaping: HashSet<String>,
    /// Why pages were left out of the analysis, one message per page.
    pub unchecked: Vec<String>,
    /// Extension metadata populated by strict policies or `ScanHooks` implementations.
    pub ext: CollectorExtensionData,
    /// Listed findings `(group, occurrence_idx)` awaiting deferred image XObject preview encoding.
    images: Vec<((usize, usize), lopdf::ObjectId)>,
}

/// Occurrences that a report lists, for all issues together. A megabyte of PDF can hold hundreds of
/// thousands, and JavaScript cannot hold a report of more than 512 MB as one string.
const MAX_LISTED: usize = 1_000_000;

/// Cuts the longest lists to one length, so that at most `most` occurrences are left. The counts
/// stay as they are. Returns the length if there was too much.
fn limit_listed(groups: &mut [IssueGroup], most: usize) -> Option<usize> {
    let mut lengths: Vec<usize> = groups.iter().map(|g| g.occurrences.len()).collect();
    lengths.sort_unstable();
    let (mut left, mut lists) = (most, lengths.len());
    for length in lengths {
        let share = left / lists;
        if length > share {
            for group in groups {
                group.occurrences.truncate(share);
            }
            return Some(share);
        }
        left -= length;
        lists -= 1;
    }
    None
}

impl Default for IssueCollector {
    fn default() -> Self {
        Self::new()
    }
}

impl IssueCollector {
    pub fn new() -> Self {
        Self::listing(MAX_LISTED)
    }

    fn listing(most: usize) -> Self {
        Self {
            groups: Vec::new(),
            index: HashMap::new(),
            last: None,
            page_counts: Vec::new(),
            last_page: Vec::new(),
            counts: Default::default(),
            terminated: HashMap::new(),
            terminated_profiles: Vec::new(),
            content_cutoff: HashMap::new(),
            aborted: HashSet::new(),
            listed: Vec::new(),
            cut: Vec::new(),
            total_listed: 0,
            most,
            escaping: HashSet::new(),
            unchecked: Vec::new(),
            ext: CollectorExtensionData::default(),
            images: Vec::new(),
        }
    }

    /// Returns whether any check has terminated, installed a content cutoff, or recorded
    /// escaping stream errors.
    #[inline]
    pub fn has_terminations(&self) -> bool {
        !self.terminated.is_empty() || !self.content_cutoff.is_empty() || !self.escaping.is_empty()
    }

    #[inline]
    fn add_page_count(&mut self, index: usize, page: u32, delta: usize) {
        let lp = &mut self.last_page[index];
        if lp.0 == page {
            lp.1 += delta;
        } else {
            if lp.1 != 0 {
                *self.page_counts[index].entry(lp.0).or_insert(0) += lp.1;
            }
            *lp = (page, delta);
        }
    }

    fn flush_page_counts(&mut self) {
        for (index, lp) in self.last_page.iter_mut().enumerate() {
            if lp.1 != 0 {
                *self.page_counts[index].entry(lp.0).or_insert(0) += lp.1;
                lp.1 = 0;
            }
        }
    }

    /// Cuts the lists once they are much longer than the report can use. More findings can only
    /// lower the length that the report cuts them to. It is a little less than the length here, so
    /// that the report is the same as if the lists had been cut only once.
    fn cut_long_lists(&mut self) {
        if self.total_listed > self.most + self.most / 2 {
            self.cut_lists(self.most + self.most / 4);
        }
    }

    fn cut_lists(&mut self, most: usize) {
        let before: Vec<usize> = self.groups.iter().map(|g| g.occurrences.len()).collect();
        let Some(length) = limit_listed(&mut self.groups, most) else {
            return;
        };
        for (index, group) in self.groups.iter_mut().enumerate() {
            if before[index] > length {
                group.occurrences.shrink_to_fit();
                self.cut[index] = true;
                self.listed[index] = GroupListed::default();
            }
        }
        let groups = &self.groups;
        self.images
            .retain(|&((group, place), _)| place < groups[group].occurrences.len());
        self.total_listed = groups.iter().map(|g| g.occurrences.len()).sum();
    }

    /// Merges `other` into `self` in exact sequential order, preserving first-seen group order,
    /// location deduplication, deferred image preview slots, and all summary counts.
    pub fn merge_from(&mut self, mut other: IssueCollector) {
        self.flush_page_counts();
        other.flush_page_counts();

        for i in 0..3 {
            self.counts[i].passed += other.counts[i].passed;
            self.counts[i].warned += other.counts[i].warned;
            self.counts[i].failed += other.counts[i].failed;
        }
        for (k, v) in other.terminated {
            self.terminated.entry(k).or_insert(v);
        }
        for p in other.terminated_profiles {
            if !self.terminated_profiles.contains(&p) {
                self.terminated_profiles.push(p);
            }
        }
        for (k, v) in other.content_cutoff {
            self.content_cutoff.entry(k).or_insert(v);
        }
        self.aborted.extend(other.aborted);
        self.escaping.extend(other.escaping);
        self.unchecked.extend(other.unchecked);
        if self.ext.structure_failure.is_none() {
            self.ext.structure_failure = other.ext.structure_failure;
        }
        self.ext.extra.extend(other.ext.extra);

        // Index any deferred image preview slots from `other` so remapping is O(1).
        let mut other_images: FastMap<(usize, usize), lopdf::ObjectId> = Default::default();
        for ((g, p), id) in other.images {
            other_images.insert((g, p), id);
        }

        for (og_idx, (((ogroup, opages), olisted), ocut)) in other
            .groups
            .into_iter()
            .zip(other.page_counts)
            .zip(other.listed)
            .zip(other.cut)
            .enumerate()
        {
            let key = (
                ogroup.id.clone(),
                ogroup.caption.clone(),
                ogroup.status.clone(),
            );
            if let Some(&dst_idx) = self.index.get(&key) {
                let dst_group = &mut self.groups[dst_idx];
                dst_group.occurrence_count += ogroup.occurrence_count;
                dst_group.document_occurrences += ogroup.document_occurrences;
                let dst_pages = &mut self.page_counts[dst_idx];
                let disjoint_pages = ogroup.document_occurrences == 0
                    && opages.keys().all(|pg| !dst_pages.contains_key(pg));
                for (pg, cnt) in opages {
                    *dst_pages.entry(pg).or_insert(0) += cnt;
                }
                if self.cut[dst_idx] {
                    continue;
                }
                let dst_listed = &mut self.listed[dst_idx];
                dst_group.occurrences.reserve(ogroup.occurrences.len());
                if disjoint_pages {
                    let base = dst_group.occurrences.len();
                    let base_u32 =
                        u32::try_from(base).expect("fewer than 2^32 locations in a group");
                    let occ_len = ogroup.occurrences.len();
                    dst_group.occurrences.extend(ogroup.occurrences);
                    dst_listed.merge_disjoint(olisted, base_u32);
                    if !other_images.is_empty() {
                        for o_place in 0..occ_len {
                            if let Some(img_id) = other_images.remove(&(og_idx, o_place)) {
                                self.images.push(((dst_idx, base + o_place), img_id));
                            }
                        }
                    }
                } else {
                    for (o_place, occ) in ogroup.occurrences.into_iter().enumerate() {
                        let nan = occ.bounds.is_some_and(|b| {
                            [b.left, b.bottom, b.right, b.top]
                                .iter()
                                .any(|v| v.is_nan())
                        });
                        let is_new = nan || dst_listed.insert_if_new(&dst_group.occurrences, &occ);
                        if is_new {
                            let new_place = dst_group.occurrences.len();
                            dst_group.occurrences.push(occ);
                            if let Some(img_id) = other_images.remove(&(og_idx, o_place)) {
                                self.images.push(((dst_idx, new_place), img_id));
                            }
                        }
                    }
                }
                if ocut {
                    self.cut[dst_idx] = true;
                    self.listed[dst_idx] = GroupListed::default();
                }
            } else {
                let new_idx = self.groups.len();
                let occ_len = ogroup.occurrences.len();
                self.index.insert(key, new_idx);
                self.groups.push(ogroup);
                self.page_counts.push(opages);
                self.last_page.push((u32::MAX, 0));
                self.listed.push(olisted);
                self.cut.push(ocut);
                if !other_images.is_empty() {
                    for o_place in 0..occ_len {
                        if let Some(img_id) = other_images.remove(&(og_idx, o_place)) {
                            self.images.push(((new_idx, o_place), img_id));
                        }
                    }
                }
            }
        }
        self.last = None;
        self.total_listed = self.groups.iter().map(|g| g.occurrences.len()).sum();
        self.cut_long_lists();
    }

    /// Returns whether `check` (the rule part of an issue id) has been terminated.
    pub fn is_terminated(&self, check: &str) -> bool {
        !self.terminated.is_empty() && self.terminated.contains_key(check)
    }

    /// Returns whether `check` still runs at structure element `index` (pre-order).
    pub fn reaches(&self, check: &str, index: usize) -> bool {
        self.terminated.is_empty()
            || self
                .terminated
                .get(check)
                .is_none_or(|&from| from != usize::MAX && index < from)
    }

    /// Terminates a check, keeping findings collected so far, emitting one `<rule>/incomplete`
    /// terminated entry, and marking its standards profiles as terminated.
    pub fn terminate(
        &mut self,
        check: &str,
        message: &str,
        standards: &[&str],
        occurrence: Occurrence,
        from: usize,
    ) {
        const GENERIC: &[&str] = &["text-alt", "embedded-file-name"];
        self.terminate_as(
            check,
            message,
            GENERIC.contains(&check),
            standards,
            occurrence,
            from,
        );
    }

    fn terminate_as(
        &mut self,
        check: &str,
        message: &str,
        generic: bool,
        standards: &[&str],
        occurrence: Occurrence,
        from: usize,
    ) {
        if self.terminated.contains_key(check) {
            return;
        }
        let message = if generic {
            "The file is damaged in a way that stopped this check early"
        } else {
            message
        };
        self.terminated.insert(check.to_string(), from);
        for std in standards {
            if !self.terminated_profiles.iter().any(|p| p == std) {
                self.terminated_profiles.push(std.to_string());
            }
        }
        let _ = self.push(
            &format!("{check}/{INCOMPLETE}"),
            message,
            "terminated",
            standards,
            occurrence,
        );
    }

    /// Terminates a check during content traversal at `(page, leaf)`.
    pub fn terminate_in_content(
        &mut self,
        check: &str,
        message: &str,
        standards: &[&str],
        at: (u32, usize),
    ) {
        if self.terminated.contains_key(check) {
            return;
        }
        self.terminate_as(check, message, true, standards, Occurrence::document(), 0);
        self.content_cutoff.insert(check.to_string(), at);
    }

    /// Returns whether `check` still inspects content at `(page, leaf)`.
    pub fn content_reaches(&self, check: &str, page: u32, leaf: usize) -> bool {
        self.content_cutoff
            .get(check)
            .is_none_or(|&cut| (page, leaf) < cut)
    }

    pub fn content_cutoff_for(&self, check: &str) -> Option<(u32, usize)> {
        self.content_cutoff.get(check).copied()
    }

    /// Terminates a check while visiting structure element `from`, locating the termination
    /// at that element when its subtree can be walked without further error.
    pub fn terminate_at_element(
        &mut self,
        model: &StructureModel,
        check: &str,
        message: &str,
        standards: &[&str],
        from: usize,
    ) {
        model.at(from, check);
        match model.checked_location(from) {
            Err(_) => self.terminate_as(
                check,
                message,
                true,
                standards,
                Occurrence::document(),
                from,
            ),
            Ok(_) if model.page_walk_throws(from) || model.bounds_walk_throws(from) => self
                .terminate_as(
                    check,
                    message,
                    true,
                    standards,
                    Occurrence::document(),
                    from,
                ),
            Ok(_) => {
                let occurrence = model.field_location(from);
                self.terminate_as(check, message, false, standards, occurrence, from);
            }
        }
    }

    /// Terminates a check at document level with the generic error caption.
    pub fn terminate_generic(&mut self, check: &str, message: &str, standards: &[&str]) {
        self.terminate_as(check, message, true, standards, Occurrence::document(), 0);
    }

    /// Terminates a check at structure element `index` with the generic caption.
    pub fn terminate_uncaught(
        &mut self,
        model: &StructureModel,
        check: &str,
        message: &str,
        standards: &[&str],
        index: usize,
    ) {
        let _ = model.checked_location(index);
        self.terminate_as(
            check,
            message,
            true,
            standards,
            Occurrence::document(),
            index,
        );
    }

    /// Materializes an element's subtree kid lists when strict kid-list mode is active.
    pub fn visit_subtree(
        &mut self,
        model: &StructureModel,
        index: usize,
        check: &str,
        standards: &[&str],
    ) -> bool {
        if !self.reaches(check, index) {
            return false;
        }
        if self.terminated.contains_key(check) {
            return true;
        }
        model.at(index, check);
        match model.checked_location(index) {
            Ok(_) => true,
            Err(message) => {
                self.terminate_at_element(model, check, message, standards, index);
                false
            }
        }
    }

    /// Records a finding located at structure element `index`.
    pub fn add_element_issue(
        &mut self,
        model: &StructureModel,
        index: usize,
        id: &str,
        caption: &str,
        status: &str,
        standards: &[&str],
    ) {
        self.try_element_issue(model, index, id, caption, status, standards);
    }

    /// Records a finding at structure element `index`, returning `false` when locating it
    /// failed due to an unparsable content stream.
    pub fn try_element_issue(
        &mut self,
        model: &StructureModel,
        index: usize,
        id: &str,
        caption: &str,
        status: &str,
        standards: &[&str],
    ) -> bool {
        self.try_issue_visiting(model, index, index, id, caption, status, standards)
    }

    /// Records a finding at element `index` emitted while visiting ancestor `visited`.
    #[allow(clippy::too_many_arguments)]
    pub fn try_issue_visiting(
        &mut self,
        model: &StructureModel,
        visited: usize,
        index: usize,
        id: &str,
        caption: &str,
        status: &str,
        standards: &[&str],
    ) -> bool {
        let check = rule_of(id);
        if !self.reaches(check, visited) {
            return true;
        }
        if !self.locatable(model, index, id, standards) {
            return false;
        }
        let visits = model.visits(visited);
        if self.terminated.contains_key(check) {
            let occurrence = model.place(index);
            for _ in 0..visits {
                self.add_issue(id, caption, status, standards, occurrence.clone());
            }
            return true;
        }
        model.at(visited, check);
        if model.page_walk_throws(index) {
            self.terminate_at_element(
                model,
                check,
                crate::structure_model::NULL_REFERENCE,
                standards,
                visited,
            );
            return true;
        }
        match model.checked_location(index) {
            Ok(occurrence) => {
                let occurrence = model.named(index, occurrence);
                for _ in 0..visits {
                    self.add_issue(id, caption, status, standards, occurrence.clone());
                }
            }
            Err(message) => self.terminate_at_element(model, check, message, standards, visited),
        }
        true
    }

    /// Records a finding at `occurrence` after verifying element `index` is locatable.
    #[allow(clippy::too_many_arguments)]
    pub fn add_located(
        &mut self,
        model: &StructureModel,
        index: usize,
        id: &str,
        caption: &str,
        status: &str,
        standards: &[&str],
        occurrence: Occurrence,
    ) -> bool {
        if !self.locatable(model, index, id, standards) {
            return false;
        }
        let occurrence = model.named(index, occurrence);
        self.add_issue(id, caption, status, standards, occurrence);
        true
    }

    fn locatable(
        &mut self,
        model: &StructureModel,
        index: usize,
        id: &str,
        standards: &[&str],
    ) -> bool {
        let check = rule_of(id);
        if self.aborted.contains(&(check.to_string(), index)) {
            return false;
        }
        let Some(message) = model.unparsable_content(index) else {
            return true;
        };
        let message = message.to_string();
        self.aborted.insert((check.to_string(), index));
        self.content_stream_invalid(id, &message, standards);
        false
    }

    /// Records an invalid content stream encountered while locating a finding, or terminates
    /// the check if the message is marked escaping.
    pub fn content_stream_invalid(&mut self, origin: &str, message: &str, standards: &[&str]) {
        if self.escaping.contains(message) {
            let check = rule_of(origin);
            return self.terminate_as(check, message, true, standards, Occurrence::document(), 0);
        }
        static TRACE: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
        if *TRACE.get_or_init(|| std::env::var_os("PAVE_CSI_TRACE").is_some()) {
            eprintln!("CSI\t{origin}");
        }
        self.add_issue(
            "file-syntax/unlocatable",
            message,
            "failed",
            &["pdfua", "wcag"],
            Occurrence::document(),
        );
    }

    #[inline]
    fn profile_counts(&mut self, std: &str) -> Option<&mut SummaryCounts> {
        match std {
            "pdfua" => Some(&mut self.counts[0]),
            "wcag" => Some(&mut self.counts[1]),
            "quality" => Some(&mut self.counts[2]),
            _ => None,
        }
    }

    /// Records a passing check assertion. With `PAVE_PASS_TRACE` set, logs caller location to stderr.
    #[track_caller]
    pub fn record_pass(&mut self, standards: &[&str]) {
        static TRACE: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
        if *TRACE.get_or_init(|| std::env::var_os("PAVE_PASS_TRACE").is_some()) {
            eprintln!(
                "PASS\t{}\t{}",
                std::panic::Location::caller(),
                standards.join(",")
            );
        }
        for std in standards {
            if let Some(c) = self.profile_counts(std) {
                c.passed += 1;
            }
        }
    }

    /// Records `count` passing check assertions in one step.
    #[track_caller]
    pub fn record_passes(&mut self, standards: &[&str], count: usize) {
        if count == 0 {
            return;
        }
        static TRACE: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
        if *TRACE.get_or_init(|| std::env::var_os("PAVE_PASS_TRACE").is_some()) {
            for _ in 0..count {
                self.record_pass(standards);
            }
            return;
        }
        for std in standards {
            if let Some(c) = self.profile_counts(std) {
                c.passed += count;
            }
        }
    }

    /// Increments failed/warned counts for a finding whose reporting call aborted.
    pub fn count_lost(&mut self, status: &str, standards: &[&str]) {
        for std in standards {
            if let Some(c) = self.profile_counts(std) {
                if status == "failed" {
                    c.failed += 1
                } else {
                    c.warned += 1
                }
            }
        }
    }

    pub fn add_issue(
        &mut self,
        id: &str,
        caption: &str,
        status: &str,
        standards: &[&str],
        occurrence: Occurrence,
    ) {
        self.add_issue_listed(id, caption, status, standards, occurrence);
    }

    /// Records `count` identical findings sharing one `occurrence` location in a single lookup.
    pub fn add_issue_n(
        &mut self,
        id: &str,
        caption: &str,
        status: &str,
        standards: &[&str],
        occurrence: Occurrence,
        count: usize,
    ) {
        if count == 0 {
            return;
        }
        if !self.terminated.is_empty() && self.terminated.get(rule_of(id)) == Some(&usize::MAX) {
            return;
        }
        for std in standards {
            if let Some(c) = self.profile_counts(std) {
                if status == "failed" {
                    c.failed += count;
                } else {
                    c.warned += count;
                }
            }
        }
        let index = match self.last {
            Some(i)
                if self.groups[i].id == id
                    && self.groups[i].caption == caption
                    && self.groups[i].status == status =>
            {
                i
            }
            _ => self.group(id, caption, status, standards),
        };
        self.last = Some(index);
        if let Some(page) = occurrence.page_number {
            self.add_page_count(index, page, count);
        }
        let group = &mut self.groups[index];
        group.occurrence_count += count;
        if occurrence.page_number.is_none() {
            group.document_occurrences += count;
        }
        let nan = occurrence.bounds.is_some_and(|b| {
            [b.left, b.bottom, b.right, b.top]
                .iter()
                .any(|v| v.is_nan())
        });
        let new = !self.cut[index]
            && (nan || self.listed[index].insert_if_new(&group.occurrences, &occurrence));
        if new {
            group.occurrences.push(occurrence);
            self.total_listed += 1;
            self.cut_long_lists();
        }
    }

    /// Records a finding whose snippet will later carry base64 image data from XObject `image`.
    pub fn add_image_issue(
        &mut self,
        id: &str,
        caption: &str,
        status: &str,
        standards: &[&str],
        occurrence: Occurrence,
        image: Option<lopdf::ObjectId>,
    ) {
        let listed = self.add_issue_listed(id, caption, status, standards, occurrence);
        if let Some(at @ (group, place)) = listed {
            if self.groups[group].occurrences[place].snippet.is_none() {
                self.groups[group].occurrences[place].snippet = Some(Box::new(ElementSnippet {
                    kind: "image".to_string(),
                    svg: None,
                    image_data: None,
                    text: None,
                }));
            }
            if let Some(image) = image {
                self.images.push((at, image));
            }
        }
    }

    /// Whether any untagged image occurrences await `write_image_data`.
    #[inline]
    pub fn has_pending_images(&self) -> bool {
        !self.images.is_empty()
    }

    /// Populates deferred image preview data into snippets listed via `add_image_issue`,
    /// deduplicating repeated image XObject IDs and encoding unique images in parallel.
    pub fn write_image_data(&mut self, data: impl Fn(lopdf::ObjectId) -> Option<String> + Sync) {
        // The report has no use for the images of occurrences that it does not list.
        self.cut_lists(self.most);
        let pending = std::mem::take(&mut self.images);
        if pending.is_empty() {
            return;
        }
        let mut id_to_idx: FastMap<lopdf::ObjectId, usize> = FastMap::default();
        let mut unique: Vec<lopdf::ObjectId> = Vec::new();
        let mut refs: Vec<((usize, usize), usize)> = Vec::with_capacity(pending.len());
        for (pos, image) in pending {
            let idx = *id_to_idx.entry(image).or_insert_with(|| {
                let i = unique.len();
                unique.push(image);
                i
            });
            refs.push((pos, idx));
        }
        #[cfg(not(target_arch = "wasm32"))]
        let threads = if unique.len() >= 4 {
            std::thread::available_parallelism()
                .map_or(1, usize::from)
                .min(16)
                .min(unique.len())
        } else {
            1
        };
        #[cfg(target_arch = "wasm32")]
        let threads = 1usize;
        let weights = vec![1usize; unique.len()];
        let mut encoded = crate::content_model::each_parallel(
            unique.len(),
            threads,
            &weights,
            threads.max(1),
            &|i| data(unique[i]),
        );
        // Count uses per unique image so single-use strings are moved rather than cloned.
        let mut uses = vec![0usize; unique.len()];
        for &(_, idx) in &refs {
            uses[idx] += 1;
        }
        for ((group, place), idx) in refs {
            uses[idx] -= 1;
            if let Some(snippet) = self.groups[group].occurrences[place].snippet.as_mut() {
                snippet.image_data = if uses[idx] == 0 {
                    encoded[idx].take()
                } else {
                    encoded[idx].clone()
                };
            }
        }
    }

    fn add_issue_listed(
        &mut self,
        id: &str,
        caption: &str,
        status: &str,
        standards: &[&str],
        occurrence: Occurrence,
    ) -> Option<(usize, usize)> {
        if !self.terminated.is_empty() && self.terminated.get(rule_of(id)) == Some(&usize::MAX) {
            return None;
        }
        for std in standards {
            if let Some(c) = self.profile_counts(std) {
                if status == "failed" {
                    c.failed += 1
                } else {
                    c.warned += 1
                }
            }
        }
        self.push(id, caption, status, standards, occurrence)
    }

    fn push(
        &mut self,
        id: &str,
        caption: &str,
        status: &str,
        standards: &[&str],
        occurrence: Occurrence,
    ) -> Option<(usize, usize)> {
        let index = match self.last {
            Some(i)
                if self.groups[i].id == id
                    && self.groups[i].caption == caption
                    && self.groups[i].status == status =>
            {
                i
            }
            _ => self.group(id, caption, status, standards),
        };
        self.last = Some(index);
        if let Some(page) = occurrence.page_number {
            self.add_page_count(index, page, 1);
        }
        let group = &mut self.groups[index];
        group.occurrence_count += 1;
        if occurrence.page_number.is_none() {
            group.document_occurrences += 1;
        }
        let nan = occurrence.bounds.is_some_and(|b| {
            [b.left, b.bottom, b.right, b.top]
                .iter()
                .any(|v| v.is_nan())
        });
        let new = !self.cut[index]
            && (nan || self.listed[index].insert_if_new(&group.occurrences, &occurrence));
        if !new {
            return None;
        }
        group.occurrences.push(occurrence);
        let place = group.occurrences.len() - 1;
        self.total_listed += 1;
        self.cut_long_lists();
        (place < self.groups[index].occurrences.len()).then_some((index, place))
    }

    fn group(&mut self, id: &str, caption: &str, status: &str, standards: &[&str]) -> usize {
        let key = (id.to_string(), caption.to_string(), status.to_string());
        let index = *self.index.entry(key).or_insert_with(|| {
            self.groups.push(IssueGroup {
                id: id.to_string(),
                caption: caption.to_string(),
                status: status.to_string(),
                standards: standards.iter().map(|s| s.to_string()).collect(),
                references: references(id).iter().map(|s| s.to_string()).collect(),
                occurrence_count: 0,
                pages: BTreeMap::new(),
                document_occurrences: 0,
                occurrences: Vec::new(),
            });
            self.groups.len() - 1
        });
        if self.listed.len() < self.groups.len() {
            self.listed
                .resize_with(self.groups.len(), GroupListed::default);
            self.page_counts
                .resize_with(self.groups.len(), FastMap::default);
            self.last_page.resize(self.groups.len(), (u32::MAX, 0));
            self.cut.resize(self.groups.len(), false);
        }
        index
    }

    pub fn into_report(self, doc_info: DocumentInfo, duration_seconds: f64) -> ScanReport {
        self.into_report_with_ext(doc_info, duration_seconds).0
    }

    pub fn into_report_with_ext(
        mut self,
        doc_info: DocumentInfo,
        duration_seconds: f64,
    ) -> (ScanReport, CollectorExtensionData) {
        self.flush_page_counts();
        let summary = |profile: &str| {
            let c = &self.counts[PROFILES
                .iter()
                .position(|p| *p == profile)
                .expect("a profile")];
            let status = if self.terminated_profiles.iter().any(|p| p == profile) {
                "terminated"
            } else if c.failed > 0 {
                "failed"
            } else if c.warned > 0 {
                "warning"
            } else {
                "passed"
            };
            StandardSummary {
                status: status.to_string(),
                counts: c.clone(),
            }
        };
        let results = StandardResults {
            pdfua: summary("pdfua"),
            wcag: summary("wcag"),
            quality: Some(summary("quality")),
        };
        limit_listed(&mut self.groups, self.most);
        let ext = self.ext;
        let report = ScanReport {
            schema_version: "2.0".to_string(),
            detail: "compact".to_string(),
            document: doc_info,
            scan: ScanInfo {
                status: "completed".to_string(),
                engine_completed: self.unchecked.is_empty(),
                duration_seconds,
                errors: self.unchecked,
                extensions: ext.extra.clone(),
            },
            results,
            issues: self
                .groups
                .into_iter()
                .zip(self.page_counts)
                .map(|(mut group, pages)| {
                    group.pages = pages
                        .into_iter()
                        .map(|(page, n)| (page.to_string(), n))
                        .collect();
                    group
                })
                .collect(),
        };
        (report, ext)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lists_the_first_finding_at_each_location() {
        let mut seed = 0x2545_F491_4F6C_DD1Du64;
        let mut next = move || {
            seed ^= seed << 13;
            seed ^= seed >> 7;
            seed ^= seed << 17;
            seed
        };
        let values = [0.0, -0.0, 1.5, f64::NAN, 2.0, -3.25, 1e-300, 7.0];
        let ids = ["a/one", "a/two", "b/one"];
        type ExpectedGroup = (
            Vec<String>,
            HashSet<(Option<u32>, Option<[u64; 4]>, Option<String>)>,
        );
        let mut collector = IssueCollector::new();
        let mut expected: Vec<ExpectedGroup> = ids.iter().map(|_| Default::default()).collect();
        for n in 0..300_000 {
            let group = (next() % 3) as usize;
            let page = (next() % 6 != 0).then(|| (next() % 5) as u32);
            let [left, bottom, right, top] =
                [0; 4].map(|_| values[(next() % values.len() as u64) as usize]);
            let bounds = (next() % 5 != 0).then_some(Bounds {
                left,
                bottom,
                right,
                top,
            });
            // Without bounds, the context tells findings apart.
            let context = bounds.map_or(n % 50, |_| n).to_string();
            let occurrence = Occurrence {
                context: Some(context.clone()),
                ..Occurrence::at(page, bounds)
            };
            let nan = bounds.is_some_and(|b| {
                [b.left, b.bottom, b.right, b.top]
                    .iter()
                    .any(|v| v.is_nan())
            });
            let (listed, seen) = &mut expected[group];
            let bits =
                bounds.map(|b| [b.left, b.bottom, b.right, b.top].map(|v| (v + 0.0).to_bits()));
            let told_apart_by = bounds.is_none().then(|| context.clone());
            if nan || seen.insert((page, bits, told_apart_by)) {
                listed.push(context);
            }
            collector.add_issue(ids[group], "caption", "failed", &["pdfua"], occurrence);
        }
        let report = collector.into_report(
            DocumentInfo {
                path: None,
                file_name: String::new(),
                pages: 0,
                size_bytes: None,
            },
            0.0,
        );
        for (id, (listed, _)) in ids.iter().zip(&expected) {
            let group = report.issues.iter().find(|g| g.id == *id).expect("a group");
            let got: Vec<String> = group
                .occurrences
                .iter()
                .map(|o| o.context.clone().unwrap_or_default())
                .collect();
            assert!(
                listed.len() > 1000 && listed.len() < 90_000,
                "{id}: {}",
                listed.len()
            );
            assert_eq!(&got, listed, "{id}");
        }
    }

    #[test]
    fn findings_without_bounds_are_told_apart_by_their_context() {
        let mut collector = IssueCollector::new();
        let mut add = |page, context: Option<String>| {
            let occurrence = Occurrence {
                context,
                ..Occurrence::at(page, None)
            };
            collector.add_issue("layer-name/missing", "c", "failed", &["pdfua"], occurrence);
        };
        for page in [None, Some(1)] {
            for context in [None, Some("a"), Some("b"), None, Some("a")] {
                add(page, context.map(str::to_string));
            }
        }
        for n in 0..MAX_WITHOUT_BOUNDS + 5 {
            add(Some(2), Some(n.to_string()));
        }
        let listed = |page| {
            let of_page = |o: &&Occurrence| o.page_number == page;
            let listed = collector.groups[0].occurrences.iter().filter(of_page);
            listed.map(|o| o.context.as_deref()).collect::<Vec<_>>()
        };
        assert_eq!(listed(None), [None, Some("a"), Some("b")]);
        assert_eq!(listed(Some(1)), [None, Some("a"), Some("b")]);
        // The rest is counted only.
        assert_eq!(listed(Some(2)).len(), MAX_WITHOUT_BOUNDS);
        assert_eq!(
            collector.groups[0].occurrence_count,
            MAX_WITHOUT_BOUNDS + 15
        );
    }

    #[test]
    fn long_lists_are_cut_and_short_ones_kept() {
        let listed = |lengths: &[u32], most: usize| -> Vec<(usize, usize)> {
            let mut collector = IssueCollector::new();
            for (i, &length) in lengths.iter().enumerate() {
                for page in 1..=length {
                    let id = format!("a/{i}");
                    collector.add_issue(&id, "", "failed", &["pdfua"], Occurrence::page(page));
                }
            }
            limit_listed(&mut collector.groups, most);
            let groups = collector.groups.iter();
            groups
                .map(|g| (g.occurrences.len(), g.occurrence_count))
                .collect()
        };
        assert_eq!(listed(&[], 0), []);
        assert_eq!(listed(&[3, 4], 7), [(3, 3), (4, 4)]);
        let cut = [(2, 2), (4, 50), (1, 1), (4, 9)];
        assert_eq!(listed(&[2, 50, 1, 9], 11), cut);
        assert_eq!(listed(&[2, 50, 1, 9], 12), cut);
        assert_eq!(listed(&[5, 5], 0), [(0, 5), (0, 5)]);
    }

    /// Lists that are cut while they grow, on any number of threads, give the report of lists that
    /// are cut at the end.
    #[test]
    fn lists_that_are_cut_early_give_the_same_report() {
        // Short lists, because rounding matters most for them.
        const MOST: usize = 100;
        let mut seed = 7u64;
        let mut next = move |n: u64| {
            seed = seed.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1);
            (seed >> 33) % n
        };
        for round in 0..300 {
            let (groups, pages) = (next(9) + 1, next(8) as u32 + 1);
            let findings: Vec<(u32, u64, f64)> = (0..next(900))
                .map(|n| {
                    (
                        n as u32 * pages / 900,
                        next(groups * groups),
                        next(300) as f64,
                    )
                })
                .collect();
            let report = |most: usize, parts: u32| {
                let mut collectors: Vec<_> =
                    (0..parts).map(|_| IssueCollector::listing(most)).collect();
                for &(page, group, at) in &findings {
                    // The first groups get the most findings.
                    let id = format!("a/{}", (group as f64).sqrt() as u64);
                    let place = Occurrence::at(Some(page), Some(Bounds::new(at, 0., at, 1.)));
                    let of_page = &mut collectors[(page * parts / pages) as usize];
                    if group % 2 == 0 {
                        of_page.add_issue(&id, "", "failed", &["pdfua"], place);
                    } else {
                        let image = Some((at as u32, 0));
                        of_page.add_image_issue(&id, "", "failed", &["pdfua"], place, image);
                    }
                }
                let longest = |c: &IssueCollector| {
                    c.groups.iter().map(|g| g.occurrences.len()).sum::<usize>()
                };
                assert!(collectors.iter().all(|c| longest(c) <= most / 2 * 3));
                let mut all = collectors.remove(0);
                for part in collectors {
                    all.merge_from(part);
                    assert!(longest(&all) <= most / 2 * 3);
                }
                all.write_image_data(|id| Some(id.0.to_string()));
                limit_listed(&mut all.groups, MOST);
                let info = DocumentInfo {
                    path: None,
                    file_name: String::new(),
                    pages: 0,
                    size_bytes: None,
                };
                serde_json::to_string(&all.into_report(info, 0.)).unwrap()
            };
            let expected = report(1_000_000, 1);
            for parts in 1..=pages {
                assert!(
                    report(MOST, parts) == expected,
                    "round {round}, {parts} parts"
                );
            }
        }
    }

    #[test]
    fn merge_from_matches_sequential_order_and_dedup() {
        let mut seq = IssueCollector::new();
        let mut a = IssueCollector::new();
        let mut b = IssueCollector::new();
        let mut c = IssueCollector::new();

        for col in [&mut seq, &mut a] {
            col.record_passes(&["pdfua", "wcag"], 3);
            col.add_issue("G1-A", "cap1", "failed", &["pdfua"], Occurrence::page(1));
            col.add_issue("G1-A", "cap1", "failed", &["pdfua"], Occurrence::page(1));
            col.add_image_issue(
                "IMG-1",
                "img",
                "failed",
                &["pdfua", "wcag"],
                Occurrence::at(Some(1), Some(Bounds::new(0.0, 0.0, 10.0, 10.0))),
                Some((5, 0)),
            );
        }
        for col in [&mut seq, &mut b] {
            col.record_passes(&["wcag"], 2);
            col.unchecked.push("page 2".to_string());
            col.add_issue("G2-B", "cap2", "warning", &["quality"], Occurrence::page(2));
            col.add_issue("G1-A", "cap1", "failed", &["pdfua"], Occurrence::page(1));
            col.add_issue("G1-A", "cap1", "failed", &["pdfua"], Occurrence::page(2));
        }
        for col in [&mut seq, &mut c] {
            col.add_image_issue(
                "IMG-1",
                "img",
                "failed",
                &["pdfua", "wcag"],
                Occurrence::at(Some(2), Some(Bounds::new(1.0, 1.0, 5.0, 5.0))),
                Some((6, 0)),
            );
            col.add_issue("G3-C", "cap3", "failed", &["wcag"], Occurrence::document());
        }

        a.merge_from(b);
        a.merge_from(c);

        let fake_img = |id: lopdf::ObjectId| Some(format!("img-{}:{}", id.0, id.1));
        seq.write_image_data(fake_img);
        a.write_image_data(fake_img);

        let info = DocumentInfo {
            path: None,
            file_name: "t.pdf".to_string(),
            pages: 2,
            size_bytes: None,
        };
        let r_seq = serde_json::to_string(&seq.into_report(info.clone(), 0.0)).unwrap();
        let r_merged = serde_json::to_string(&a.into_report(info, 0.0)).unwrap();
        assert_eq!(r_merged, r_seq);
    }

    #[test]
    fn merge_from_disjoint_pages_preserves_listed_dedup_and_images() {
        let mut seq = IssueCollector::new();
        let mut p1 = IssueCollector::new();
        let mut p2 = IssueCollector::new();
        let b1 = Bounds::new(0.0, 0.0, 10.0, 10.0);
        let b2 = Bounds::new(5.0, 5.0, 20.0, 20.0);

        for col in [&mut seq, &mut p1] {
            col.add_issue(
                "G-1",
                "cap",
                "failed",
                &["pdfua"],
                Occurrence::at(Some(1), Some(b1)),
            );
            col.add_image_issue(
                "IMG-1",
                "img",
                "failed",
                &["pdfua"],
                Occurrence::at(Some(1), Some(b1)),
                Some((10, 0)),
            );
        }
        for col in [&mut seq, &mut p2] {
            col.add_issue(
                "G-1",
                "cap",
                "failed",
                &["pdfua"],
                Occurrence::at(Some(2), Some(b2)),
            );
            col.add_issue(
                "G-1",
                "cap",
                "failed",
                &["pdfua"],
                Occurrence::at(Some(2), Some(b2)),
            );
            col.add_image_issue(
                "IMG-1",
                "img",
                "failed",
                &["pdfua"],
                Occurrence::at(Some(2), Some(b2)),
                Some((20, 0)),
            );
        }
        p1.merge_from(p2);
        // Subsequent overlapping occurrence on page 2 must deduplicate via remapped `listed`.
        for col in [&mut seq, &mut p1] {
            col.add_issue(
                "G-1",
                "cap",
                "failed",
                &["pdfua"],
                Occurrence::at(Some(2), Some(b2)),
            );
        }

        let fake_img = |id: lopdf::ObjectId| Some(format!("img-{}:{}", id.0, id.1));
        seq.write_image_data(fake_img);
        p1.write_image_data(fake_img);

        let info = DocumentInfo {
            path: None,
            file_name: "d.pdf".to_string(),
            pages: 2,
            size_bytes: None,
        };
        assert_eq!(
            serde_json::to_string(&p1.into_report(info.clone(), 0.0)).unwrap(),
            serde_json::to_string(&seq.into_report(info, 0.0)).unwrap()
        );
    }
}
