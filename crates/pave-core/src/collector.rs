// Copyright 2026 Matias Miranda Noriega (NullPtrError)
// SPDX-License-Identifier: MPL-2.0

use crate::fasthash::{FastMap, FastSet};
use crate::hooks::CollectorExtensionData;
use crate::issues::{is_in_part_2, references_for, rule_of, ADVICE};
use crate::models::*;
use crate::rules::untagged::{jpeg_url, MOST_PATHS, UNTAGGED_PATH};
use crate::structure_model::StructureModel;
use crate::wcag::{self, Criteria};
use std::collections::BTreeMap;

const PROFILES: [&str; 3] = ["pdfua", "wcag", "quality"];

/// What tells the listed findings of a page apart: where they are and what they are about.
#[derive(PartialEq, Eq, Hash)]
struct Place<'a> {
    bounds: Option<[u64; 4]>,
    context: Option<&'a str>,
    element: Option<u32>,
}

#[inline]
fn place(occurrence: &Occurrence) -> Place<'_> {
    let bounds = occurrence.bounds;
    Place {
        bounds: bounds.map(|b| [b.left, b.bottom, b.right, b.top].map(f64::to_bits)),
        context: occurrence.context.as_deref(),
        element: occurrence.element_index,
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

/// How many occurrences with bounds the finding `id` lists for one page. The rest is counted only.
/// A map or a chart can have a hundred thousand lines, and nobody looks at the boxes of each.
fn most_boxes(id: &str) -> usize {
    match id {
        UNTAGGED_PATH => MOST_PATHS,
        _ => usize::MAX,
    }
}

/// How many other pages of its element an occurrence lists, and all occurrences together.
const MAX_OTHER_PAGES: usize = 100;
const MAX_ALL_OTHER_PAGES: usize = 100_000;

impl PageListed {
    #[inline]
    fn insert_if_new(
        &mut self,
        occurrences: &[Occurrence],
        occurrence: &Occurrence,
        most_boxes: usize,
    ) -> bool {
        let is_box = occurrence.bounds.is_some();
        if is_box && self.table.len() - self.without_bounds >= most_boxes {
            return false;
        }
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
        if !is_box {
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
    most_boxes: usize,
    hot_page: Option<Option<u32>>,
    hot: PageListed,
    pages: FastMap<Option<u32>, PageListed>,
}

impl GroupListed {
    fn of(id: &str) -> Self {
        Self {
            most_boxes: most_boxes(id),
            ..Self::default()
        }
    }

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
        let most_boxes = self.most_boxes;
        self.page_mut(occurrence.page_number)
            .insert_if_new(occurrences, occurrence, most_boxes)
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
    index: FastMap<(String, String, String), usize>,
    /// Index of the most recently updated group (findings frequently arrive in runs).
    last: Option<usize>,
    /// Per group, finding counts per page (serialized as string keys in `IssueGroup::pages`).
    page_counts: Vec<FastMap<u32, usize>>,
    /// Per group, cached `(page_number, pending_count)` avoiding `FastMap` probes on page runs.
    last_page: Vec<(u32, usize)>,
    /// Per profile (`PROFILES` order), passed, warned, and failed counts.
    counts: [SummaryCounts; 3],
    /// Per group, distinct locations already listed, partitioned by page number.
    listed: Vec<GroupListed>,
    /// Per group, whether its list was cut. Nothing is added to it then.
    cut: Vec<bool>,
    /// Occurrences in all lists.
    total_listed: usize,
    /// How many occurrences the report lists at most.
    most: usize,
    /// The criteria of WCAG that rules looked at, and the last of these rules.
    examined: (Criteria, String),
    /// What could not be checked, one message for each page and reason.
    unchecked: Vec<String>,
    /// The part of PDF/UA that the report is about.
    pub part: u32,
    /// What a `ScanHooks` implementation adds to the report.
    pub ext: CollectorExtensionData,
    /// Listed findings `(group, occurrence_idx)` awaiting deferred image XObject preview encoding.
    images: Vec<((usize, usize), lopdf::ObjectId)>,
}

/// The status of a finding that says that something could not be checked, and of a standard that has
/// such a finding and no failure.
pub const NOT_CHECKED: &str = "not-checked";

/// Occurrences that a report lists, for all issues together. A megabyte of PDF can hold hundreds of
/// thousands, and JavaScript cannot hold a report of more than 512 MB as one string.
const MAX_LISTED: usize = 1_000_000;

/// The size of all images that a report has as previews.
const MAX_PREVIEW_BYTES: usize = 12 << 20;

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

/// How many findings with `status` there are.
fn with_status<'c>(counts: &'c mut SummaryCounts, status: &str) -> &'c mut usize {
    match status {
        "failed" => &mut counts.failed,
        NOT_CHECKED => &mut counts.not_checked,
        _ => &mut counts.warned,
    }
}

/// Findings of one group can break different standards: a link without a text breaks one more than
/// a link without a description.
fn add_standards(group: &mut IssueGroup, standards: &[impl AsRef<str>]) {
    for standard in standards {
        if !group.standards.iter().any(|s| s == standard.as_ref()) {
            group.standards.push(standard.as_ref().to_string());
        }
    }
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

    pub(crate) fn with_locations(list: bool) -> Self {
        Self::listing(if list { MAX_LISTED } else { 0 })
    }

    pub(crate) fn lists_locations(&self) -> bool {
        self.most != 0
    }

    fn listing(most: usize) -> Self {
        Self {
            groups: Vec::new(),
            index: FastMap::default(),
            last: None,
            page_counts: Vec::new(),
            last_page: Vec::new(),
            counts: Default::default(),
            listed: Vec::new(),
            cut: Vec::new(),
            total_listed: 0,
            most,
            examined: Default::default(),
            unchecked: Vec::new(),
            part: 1,
            ext: CollectorExtensionData::default(),
            images: Vec::new(),
        }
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
            self.counts[i].not_checked += other.counts[i].not_checked;
        }
        for message in other.unchecked {
            self.add_unchecked_message(message);
        }
        self.examined.0.add(other.examined.0);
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
                add_standards(dst_group, &ogroup.standards);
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
                        if dst_listed.insert_if_new(&dst_group.occurrences, &occ) {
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

    /// Records a finding located at structure element `index`.
    #[inline(never)]
    pub fn add_element_issue(
        &mut self,
        model: &StructureModel,
        index: usize,
        id: &str,
        caption: &str,
        status: &str,
        standards: &[&str],
    ) {
        self.add_issue(id, caption, status, standards, model.place(index));
    }

    /// Records a finding located at structure element `index`, with more about it.
    #[inline(never)]
    #[allow(clippy::too_many_arguments)]
    pub fn add_element_issue_with(
        &mut self,
        model: &StructureModel,
        index: usize,
        id: &str,
        caption: &str,
        status: &str,
        standards: &[&str],
        context: String,
    ) {
        let place = Occurrence {
            context: Some(context),
            ..model.location(index)
        };
        self.add_issue(id, caption, status, standards, model.named(index, place));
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

    /// Records that something passed the check of `rule` for `standards`.
    #[cfg_attr(not(target_arch = "wasm32"), track_caller)]
    pub fn record_pass_of(&mut self, rule: &str, standards: &[&str]) {
        self.record_passes_of(rule, standards, 1);
    }

    /// Records that `count` things passed the check of `rule` for `standards`.
    #[cfg_attr(not(target_arch = "wasm32"), track_caller)]
    pub fn record_passes_of(&mut self, rule: &str, standards: &[&str], count: usize) {
        if count == 0 {
            return;
        }
        let (criteria, last) = &mut self.examined;
        if last != rule && standards.contains(&PROFILES[1]) {
            criteria.add(Criteria::of(rule));
            rule.clone_into(last);
        }
        self.count_passes(standards, count);
    }

    /// Records a passing check assertion. If it counts for WCAG, use [`Self::record_pass_of`], so
    /// that the report says which criteria were checked.
    #[cfg_attr(not(target_arch = "wasm32"), track_caller)]
    pub fn record_pass(&mut self, standards: &[&str]) {
        self.record_passes(standards, 1);
    }

    /// Records `count` passing check assertions in one step.
    #[cfg_attr(not(target_arch = "wasm32"), track_caller)]
    pub fn record_passes(&mut self, standards: &[&str], count: usize) {
        debug_assert!(!standards.contains(&PROFILES[1]), "use `record_pass_of`");
        self.count_passes(standards, count);
    }

    #[cfg(not(target_arch = "wasm32"))]
    #[cold]
    #[inline(never)]
    fn trace_passes(caller: &std::panic::Location<'_>, standards: &[&str], count: usize) {
        for _ in 0..count {
            eprintln!("PASS\t{caller}\t{}", standards.join(","));
        }
    }

    /// With `PAVE_PASS_TRACE` set, logs the location of the caller to stderr.
    #[cfg_attr(not(target_arch = "wasm32"), track_caller)]
    fn count_passes(&mut self, standards: &[&str], count: usize) {
        #[cfg(not(target_arch = "wasm32"))]
        {
            static TRACE: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
            if *TRACE.get_or_init(|| std::env::var_os("PAVE_PASS_TRACE").is_some()) {
                Self::trace_passes(std::panic::Location::caller(), standards, count);
            }
        }
        for std in standards {
            if let Some(c) = self.profile_counts(std) {
                c.passed += count;
            }
        }
    }

    /// Records that something could not be checked for `standards`, which cannot pass then.
    #[inline(never)]
    pub fn add_unchecked(
        &mut self,
        id: &str,
        caption: &str,
        standards: &[&str],
        occurrence: Occurrence,
    ) {
        self.add_issue(id, caption, NOT_CHECKED, standards, occurrence);
    }

    /// Adds a `message` to the errors of the scan. The same one follows itself.
    fn add_unchecked_message(&mut self, message: String) {
        if self.unchecked.last() != Some(&message) {
            self.unchecked.push(message);
        }
    }

    fn count(
        &mut self,
        caption: &str,
        status: &str,
        standards: &[&str],
        page: Option<u32>,
        n: usize,
    ) {
        for std in standards {
            if let Some(counts) = self.profile_counts(std) {
                *with_status(counts, status) += n;
            }
        }
        if status == NOT_CHECKED {
            self.add_unchecked_message(match page {
                Some(page) => format!("Page {page}: {caption}"),
                None => caption.to_string(),
            });
        }
    }

    #[inline(never)]
    pub fn add_issue(
        &mut self,
        id: &str,
        caption: &str,
        status: &str,
        standards: &[&str],
        occurrence: Occurrence,
    ) {
        self.add_place(id, caption, status, standards, occurrence);
    }

    /// Records a finding. Whether the report lists its place, which it does not for one that it has
    /// already.
    #[inline(never)]
    pub fn add_place(
        &mut self,
        id: &str,
        caption: &str,
        status: &str,
        standards: &[&str],
        occurrence: Occurrence,
    ) -> bool {
        self.add_issue_listed(id, caption, status, standards, occurrence)
            .is_some()
    }

    /// Records `count` more findings on `page` whose places the report does not list.
    #[inline(never)]
    pub fn count_more(
        &mut self,
        id: &str,
        caption: &str,
        status: &str,
        standards: &[&str],
        page: u32,
        count: usize,
    ) {
        if count == 0 {
            return;
        }
        self.count(caption, status, standards, Some(page), count);
        let index = self.group(id, caption, status, standards);
        self.last = Some(index);
        self.add_page_count(index, page, count);
        self.groups[index].occurrence_count += count;
    }

    /// Records a finding whose snippet will later carry base64 image data from XObject `image`.
    #[inline(never)]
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

    /// Gives the findings of `add_image_issue` their previews. `jpeg` has the data of an image, if it
    /// is a JPEG. Each image is only at the first of its places, so a picture on every page does not
    /// make a large report.
    pub fn write_image_data<'d>(&mut self, jpeg: impl Fn(lopdf::ObjectId) -> Option<&'d [u8]>) {
        // The report has no use for the images of occurrences that it does not list.
        self.cut_lists(self.most);
        let mut images = std::mem::take(&mut self.images);
        images.sort_unstable();
        let mut seen = FastSet::default();
        let mut room = MAX_PREVIEW_BYTES;
        for ((group, place), image) in images {
            if !seen.insert(image) {
                continue;
            }
            let Some(jpeg) = jpeg(image).filter(|jpeg| jpeg.len() <= room) else {
                continue;
            };
            room -= jpeg.len();
            if let Some(snippet) = self.groups[group].occurrences[place].snippet.as_mut() {
                snippet.image_data = Some(jpeg_url(jpeg));
            }
        }
    }

    /// Says for each listed finding about a structure element which one it is.
    pub fn name_elements(&mut self, model: &StructureModel) {
        // The report has no use for the elements of occurrences that it does not list.
        self.cut_lists(self.most);
        let mut room = MAX_ALL_OTHER_PAGES;
        let occurrences = self.groups.iter_mut().flat_map(|g| &mut g.occurrences);
        for occurrence in occurrences {
            let Some(index) = occurrence.element_index else {
                continue;
            };
            let most = room.min(MAX_OTHER_PAGES);
            let element = model.element_place(index as usize, occurrence.page_number, most);
            room -= element.other_pages.len();
            occurrence.element = Some(Box::new(element));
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
        self.count(caption, status, standards, occurrence.page_number, 1);
        self.push(id, caption, status, standards, occurrence)
    }

    fn push(
        &mut self,
        id: &str,
        caption: &str,
        status: &str,
        standards: &[&str],
        mut occurrence: Occurrence,
    ) -> Option<(usize, usize)> {
        let index = match self.last {
            Some(i)
                if self.groups[i].id == id
                    && self.groups[i].caption == caption
                    && self.groups[i].status == status
                    && self.groups[i].standards.len() >= standards.len() =>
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
        if self.most == 0 {
            return None;
        }
        occurrence.bounds = occurrence.bounds.and_then(Bounds::for_report);
        let new =
            !self.cut[index] && self.listed[index].insert_if_new(&group.occurrences, &occurrence);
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
                references: Vec::new(),
                occurrence_count: 0,
                pages: BTreeMap::new(),
                document_occurrences: 0,
                occurrences: Vec::new(),
            });
            self.groups.len() - 1
        });
        add_standards(&mut self.groups[index], standards);
        if self.listed.len() < self.groups.len() {
            self.listed.push(GroupListed::of(id));
            self.page_counts
                .resize_with(self.groups.len(), FastMap::default);
            self.last_page.resize(self.groups.len(), (u32::MAX, 0));
            self.cut.resize(self.groups.len(), false);
        }
        index
    }

    /// Takes requirements that only PDF/UA-1 has out of a report about PDF/UA-2.
    fn leave_out_part_1(&mut self) {
        let [pdfua, _, quality] = &mut self.counts;
        for group in &mut self.groups {
            if group.status == NOT_CHECKED {
                continue;
            }
            let at = group.standards.iter().position(|s| s == PROFILES[0]);
            let Some(at) = at.filter(|_| !is_in_part_2(&group.id)) else {
                continue;
            };
            group.standards.remove(at);
            let found = group.occurrence_count;
            let counted = with_status(pdfua, &group.status);
            *counted = counted.saturating_sub(found);
            if group.standards.is_empty() && ADVICE.contains(&rule_of(&group.id)) {
                group.standards.push(PROFILES[2].to_string());
                group.status = "warning".to_string();
                quality.warned += found;
            }
        }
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
        if self.part == 2 {
            self.leave_out_part_1();
        }
        for group in &mut self.groups {
            let clauses = references_for(&group.id, self.part, &group.standards);
            group.references = clauses.map(str::to_string).collect();
        }
        let summary = |profile: &str| {
            let c = &self.counts[PROFILES
                .iter()
                .position(|p| *p == profile)
                .expect("a profile")];
            let status = if c.failed > 0 {
                "failed"
            } else if c.not_checked > 0 {
                NOT_CHECKED
            } else if c.warned > 0 {
                "warning"
            } else {
                "passed"
            };
            StandardSummary {
                status: status.to_string(),
                version: None,
                level: None,
                counts: c.clone(),
                coverage: None,
            }
        };
        let mut wcag = summary("wcag");
        let mut examined = self.examined.0;
        for group in &self.groups {
            if group.status != NOT_CHECKED && group.standards.iter().any(|s| s == "wcag") {
                examined.add(Criteria::of(&group.id));
            }
        }
        wcag.version = Some(wcag::VERSION.to_string());
        wcag.level = Some(wcag::LEVEL.to_string());
        wcag.coverage = Some(examined.coverage(wcag.counts.not_checked == 0));
        let results = StandardResults {
            pdfua_part: self.part,
            pdfua: summary("pdfua"),
            wcag,
            quality: Some(summary("quality")),
        };
        limit_listed(&mut self.groups, self.most);
        let ext = self.ext;
        let report = ScanReport {
            schema_version: "2.1".to_string(),
            detail: if self.most == 0 { "counts" } else { "compact" }.to_string(),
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
                // Nothing is left of a finding that only breaks the other part of PDF/UA.
                .filter(|(group, _)| self.part == 1 || !group.standards.is_empty())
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
    use std::collections::HashSet;

    #[test]
    fn lists_the_first_finding_at_each_location() {
        let mut seed = 0x2545_F491_4F6C_DD1Du64;
        let mut next = move || {
            seed ^= seed << 13;
            seed ^= seed >> 7;
            seed ^= seed << 17;
            seed
        };
        let values = [
            0.0,
            -0.0,
            1.5,
            f64::NAN,
            2.0,
            -3.25,
            1e-300,
            7.0,
            f64::INFINITY,
        ];
        let ids = ["a/one", "a/two", "b/one"];
        type ExpectedGroup = (
            Vec<String>,
            HashSet<(Option<u32>, Option<[u64; 4]>, String)>,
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
            let kept = bounds.and_then(Bounds::for_report);
            let context = (n % 7).to_string();
            let occurrence = Occurrence {
                context: Some(context.clone()),
                ..Occurrence::at(page, bounds)
            };
            let (listed, seen) = &mut expected[group];
            let bits = kept.map(|b| [b.left, b.bottom, b.right, b.top].map(f64::to_bits));
            if seen.insert((page, bits, context.clone())) {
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
                        // The next group must not have the preview if the first one is cut.
                        let image = Some((at as u32, group as u16));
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
                let images: Vec<_> = (0..=u8::MAX).collect();
                all.write_image_data(|id| images.get(id.0 as usize..=id.0 as usize));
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
    fn previews_have_a_size_limit() {
        let mut collector = IssueCollector::new();
        let sizes = [5 << 20, 6 << 20, 2 << 20, 1 << 20];
        for (index, _) in sizes.iter().enumerate() {
            let (page, image) = (Occurrence::page(index as u32), (index as u32, 0));
            collector.add_image_issue("a/b", "", "failed", &["pdfua"], page, Some(image));
        }
        let data = vec![0; 6 << 20];
        collector.write_image_data(|image| Some(&data[..sizes[image.0 as usize]]));
        let snippets = (collector.groups[0].occurrences.iter()).map(|o| o.snippet.as_ref());
        let has_preview: Vec<_> = snippets.map(|s| s.unwrap().image_data.is_some()).collect();
        assert_eq!(has_preview, [true, true, false, true]);
    }

    #[test]
    fn merge_from_matches_sequential_order_and_dedup() {
        let mut seq = IssueCollector::new();
        let mut a = IssueCollector::new();
        let mut b = IssueCollector::new();
        let mut c = IssueCollector::new();

        for col in [&mut seq, &mut a] {
            col.record_passes_of("text-alt", &["pdfua", "wcag"], 3);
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
            col.record_passes_of("text-contrast", &["wcag"], 2);
            let page = Occurrence::page(2);
            col.add_unchecked("G4-D/not-checked", "cap4", &["wcag"], page.clone());
            col.add_unchecked("G4-D/not-checked", "cap4", &["wcag"], page);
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

        let fake_img = |id: lopdf::ObjectId| Some([b"five" as &[u8], b"six"][id.0 as usize % 2]);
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

        let fake_img = |id: lopdf::ObjectId| Some([b"five" as &[u8], b"six"][id.0 as usize % 2]);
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
