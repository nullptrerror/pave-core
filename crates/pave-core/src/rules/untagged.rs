// Copyright 2026 Matias Miranda Noriega (NullPtrError)
// SPDX-License-Identifier: MPL-2.0

//! `content-tagging` (Matterhorn 01-005): every painted text string,
//! path, image, and shading must belong to an attached tagged sequence (MCID) or an artifact.

use crate::collector::IssueCollector;
use crate::content_model::{Leaf, LeafKind, PageContent};
use crate::fasthash::FastMap;
use crate::models::{Bounds, Occurrence};
use crate::packed::PageKeySlots;
use crate::structure_model::StructureModel;
use lopdf::Document;

const STANDARDS: &[&str] = &["pdfua", "wcag"];

fn check_untagged_slice(
    page_number: u32,
    leaves: &[Leaf],
    attached: &FastMap<&str, bool>,
    collector: &mut IssueCollector,
) {
    const OBJ_ID: usize = 0;
    const USER_LW: usize = 1;
    const CTM: usize = 2;
    const USER_BOUNDS: usize = 3;
    let mut slots = PageKeySlots::new(["objectId", "userLineWidth", "ctm", "userBounds"]);
    let mut last_marks: Option<(usize, bool)> = None;
    let mut page_passes: usize = 0;
    let mut seen_untagged_page_path = false;
    let mut extra_untagged_page_paths: usize = 0;

    for leaf in leaves {
        let tagged = if leaf.artifact {
            true
        } else if attached.is_empty() || leaf.marks.is_empty() {
            false
        } else {
            let ptr = std::sync::Arc::as_ptr(&leaf.marks) as *const () as usize;
            match last_marks {
                Some((cached_ptr, cached_tagged)) if cached_ptr == ptr => cached_tagged,
                _ => {
                    let is_tagged = leaf.marks.iter().any(|m| {
                        m.mcid.is_some()
                            && m.owner
                                .as_deref()
                                .is_some_and(|owner| attached.get(owner).copied().unwrap_or(false))
                    });
                    last_marks = Some((ptr, is_tagged));
                    is_tagged
                }
            }
        };
        match leaf.kind {
            LeafKind::Text => {
                if tagged {
                    page_passes += leaf.rects.len();
                } else {
                    for i in 0..leaf.rects.len() {
                        collector.add_issue(
                            "content-tagging/untagged-text",
                            "Text is neither tagged nor marked as an artifact",
                            "failed",
                            STANDARDS,
                            Occurrence::at(Some(page_number), leaf.reported(i)),
                        );
                    }
                }
            }
            LeafKind::Image => {
                if tagged {
                    page_passes += 1;
                    continue;
                }
                let image = slots
                    .get_str(&leaf.raw, OBJ_ID)
                    .and_then(|id| id.split_once(':'))
                    .and_then(|(n, g)| Some((n.parse().ok()?, g.parse().ok()?)));
                collector.add_image_issue(
                    "content-tagging/untagged-image",
                    "Image is neither tagged nor marked as an artifact",
                    "failed",
                    STANDARDS,
                    Occurrence::at(Some(page_number), leaf.reported(0)),
                    image,
                );
            }
            LeafKind::Shading => {
                // Nothing is painted without a shading, or through an empty clip.
                let exists = !leaf.raw.is_null("shadingId") || !leaf.raw.is_null("shadingResource");
                let place = leaf.reported(0);
                let is_flat = |b: Bounds| b.left == b.right || b.bottom == b.top;
                if !exists || leaf.raw.is_true("clipNull") || place.is_some_and(is_flat) {
                    continue;
                }
                if tagged {
                    page_passes += 1;
                    continue;
                }
                collector.add_issue(
                    "content-tagging/untagged-shading",
                    "Colour gradient is neither tagged nor marked as an artifact",
                    "failed",
                    STANDARDS,
                    Occurrence::at(Some(page_number), place),
                );
            }
            LeafKind::Path => {
                if tagged {
                    page_passes += 1;
                    continue;
                }
                if !leaf.in_form {
                    if seen_untagged_page_path {
                        extra_untagged_page_paths += 1;
                    } else {
                        seen_untagged_page_path = true;
                        collector.add_issue(
                            "content-tagging/untagged-path",
                            "Line art is neither tagged nor marked as an artifact",
                            "failed",
                            STANDARDS,
                            Occurrence::at(Some(page_number), None),
                        );
                    }
                    continue;
                }
                let pad = slots.get_f64(&leaf.raw, USER_LW).unwrap_or(0.0) / 2.0;
                let ctm = slots.get_mat(&leaf.raw, CTM);
                let bounds = ctm
                    .and_then(|m| {
                        let b = slots.get_rect(&leaf.raw, USER_BOUNDS)?;
                        crate::content_model::user_box_oriented_raw(
                            Bounds::new(b[0] - pad, b[1] - pad, b[2] + pad, b[3] + pad),
                            m,
                            leaf.placement,
                        )
                    })
                    .or_else(|| {
                        leaf.rects[0]
                            .map(|r| ctm.map_or(r, |m| crate::content_model::oriented_raw(r, m)))
                    });
                collector.add_issue(
                    "content-tagging/untagged-path",
                    "Line art is neither tagged nor marked as an artifact",
                    "failed",
                    STANDARDS,
                    Occurrence::at(Some(page_number), bounds),
                );
            }
            LeafKind::Form => {}
        }
    }
    collector.record_passes_of("content-tagging", STANDARDS, page_passes);
    collector.add_issue_n(
        "content-tagging/untagged-path",
        "Line art is neither tagged nor marked as an artifact",
        "failed",
        STANDARDS,
        Occurrence::at(Some(page_number), None),
        extra_untagged_page_paths,
    );
}

pub fn check_untagged_content(
    model: &StructureModel,
    pages: &[PageContent],
    collector: &mut IssueCollector,
) {
    let has_root = model.has_root();
    #[cfg(not(target_arch = "wasm32"))]
    {
        let total_leaves: usize = pages.iter().map(|p| p.leaves.len()).sum();
        let workers = std::thread::available_parallelism()
            .map_or(1, usize::from)
            .min(16);
        if workers >= 2 && total_leaves >= 4_096 {
            // Precompute `owner_attached` once per unique owner so page/leaf workers are read-only.
            let mut attached: FastMap<&str, bool> = FastMap::default();
            if has_root {
                let mut last_ptr: Option<usize> = None;
                for page in pages {
                    for leaf in &page.leaves {
                        if leaf.artifact || leaf.marks.is_empty() {
                            continue;
                        }
                        let ptr = std::sync::Arc::as_ptr(&leaf.marks) as *const () as usize;
                        if last_ptr == Some(ptr) {
                            continue;
                        }
                        last_ptr = Some(ptr);
                        for m in leaf.marks.iter() {
                            if m.mcid.is_some() {
                                if let Some(owner) = m.owner.as_deref() {
                                    attached
                                        .entry(owner)
                                        .or_insert_with(|| model.owner_attached(owner));
                                }
                            }
                        }
                    }
                }
            }
            let attached_ref = &attached;
            // Build ordered work units: split any giant single page (>= 32,768 leaves) into
            // leaf chunks so single-page monsters inside multi-page PDFs also parallelize, and
            // group smaller consecutive pages into balanced slices.
            enum Work<'a> {
                Pages(&'a [PageContent]),
                Chunk(u32, &'a [Leaf]),
            }
            let total_weight: usize = pages.iter().map(|p| p.leaves.len() + 64).sum();
            let target = total_weight.div_ceil(workers);
            let mut work: Vec<Work<'_>> = Vec::with_capacity(workers * 2);
            let mut run_start = 0usize;
            let mut acc = 0usize;
            for (i, p) in pages.iter().enumerate() {
                if p.leaves.len() >= 32_768 {
                    if run_start < i {
                        work.push(Work::Pages(&pages[run_start..i]));
                    }
                    let n_chunks = ((p.leaves.len() / 32_768).max(2)).min(workers);
                    let chunk = p.leaves.len().div_ceil(n_chunks);
                    for slice in p.leaves.chunks(chunk) {
                        work.push(Work::Chunk(p.page_number, slice));
                    }
                    run_start = i + 1;
                    acc = 0;
                    continue;
                }
                acc += p.leaves.len() + 64;
                if acc >= target && i + 1 < pages.len() {
                    work.push(Work::Pages(&pages[run_start..=i]));
                    run_start = i + 1;
                    acc = 0;
                }
            }
            if run_start < pages.len() {
                work.push(Work::Pages(&pages[run_start..]));
            }
            if work.len() >= 2 {
                let n_tasks = work.len();
                let active_workers = workers.min(n_tasks);
                let next_task = std::sync::atomic::AtomicUsize::new(0);
                let work_ref = &work;
                let next_ref = &next_task;
                let mut results: Vec<Option<IssueCollector>> = (0..n_tasks).map(|_| None).collect();
                let partial_lists: Vec<Vec<(usize, IssueCollector)>> =
                    std::thread::scope(|scope| {
                        let handles: Vec<_> = (0..active_workers)
                            .map(|_| {
                                scope.spawn(move || {
                                    let mut mine = Vec::new();
                                    loop {
                                        let idx = next_ref
                                            .fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                                        if idx >= n_tasks {
                                            break;
                                        }
                                        let mut c = IssueCollector::new();
                                        match work_ref[idx] {
                                            Work::Pages(slice) => {
                                                for page in slice {
                                                    check_untagged_slice(
                                                        page.page_number,
                                                        &page.leaves,
                                                        attached_ref,
                                                        &mut c,
                                                    );
                                                }
                                            }
                                            Work::Chunk(page_number, leaves) => {
                                                check_untagged_slice(
                                                    page_number,
                                                    leaves,
                                                    attached_ref,
                                                    &mut c,
                                                );
                                            }
                                        }
                                        mine.push((idx, c));
                                    }
                                    mine
                                })
                            })
                            .collect();
                        handles
                            .into_iter()
                            .map(|h| h.join().unwrap_or_else(|p| std::panic::resume_unwind(p)))
                            .collect()
                    });
                for list in partial_lists {
                    for (idx, c) in list {
                        results[idx] = Some(c);
                    }
                }
                for partial in results.into_iter().flatten() {
                    collector.merge_from(partial);
                }
                return;
            }
        }
    }

    let mut attached: FastMap<&str, bool> = FastMap::default();
    let mut last_marks: Option<usize> = None;
    for page in pages {
        if has_root {
            for leaf in &page.leaves {
                if leaf.artifact || leaf.marks.is_empty() {
                    continue;
                }
                let ptr = std::sync::Arc::as_ptr(&leaf.marks) as *const () as usize;
                if last_marks.replace(ptr) == Some(ptr) {
                    continue;
                }
                for m in leaf.marks.iter().filter(|m| m.mcid.is_some()) {
                    if let Some(owner) = m.owner.as_deref() {
                        attached
                            .entry(owner)
                            .or_insert_with(|| model.owner_attached(owner));
                    }
                }
            }
        }
        check_untagged_slice(page.page_number, &page.leaves, &attached, collector);
    }
}

/// The file in a JPEG (`DCTDecode`) image XObject.
pub fn jpeg(doc: &Document, image: lopdf::ObjectId) -> Option<&[u8]> {
    let stream = doc.get_object(image).ok()?.as_stream().ok()?;
    let filter = stream.dict.get_opt(b"Filter")?.as_name().ok()?;
    (filter == b"DCTDecode").then_some(&stream.content)
}

/// A JPEG as a `data:` URL.
pub fn jpeg_url(jpeg: &[u8]) -> String {
    const DIGITS: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    const PREFIX: &str = "data:image/jpeg;base64,";
    let mut url = String::with_capacity(PREFIX.len() + jpeg.len().div_ceil(3) * 4);
    url.push_str(PREFIX);
    for bytes in jpeg.chunks(3) {
        let byte = |at: usize| u32::from(bytes.get(at).copied().unwrap_or(0));
        let bits = byte(0) << 16 | byte(1) << 8 | byte(2);
        for digit in 0..4 {
            url.push(if digit <= bytes.len() {
                char::from(DIGITS[(bits >> (18 - 6 * digit)) as usize & 63])
            } else {
                '='
            });
        }
    }
    url
}

#[cfg(test)]
mod tests {
    #[test]
    fn images_are_data_urls() {
        for (jpeg, digits) in [
            (&b""[..], ""),
            (b"M", "TQ=="),
            (b"Ma", "TWE="),
            (b"Man", "TWFu"),
            (&[0xff, 0xd8, 0xff, 0xfb, 0xf0], "/9j/+/A="),
        ] {
            let expected = format!("data:image/jpeg;base64,{digits}");
            assert_eq!(super::jpeg_url(jpeg), expected);
        }
    }
}
