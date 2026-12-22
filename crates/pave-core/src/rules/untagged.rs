// Copyright 2026 Matias Miranda Noriega (NullPtrError)
// SPDX-License-Identifier: MPL-2.0

//! `content-tagging` (Matterhorn 01-005): every painted text string,
//! path, and image must belong to an attached tagged sequence (MCID) or an artifact.

use crate::collector::IssueCollector;
use crate::content_model::{Leaf, LeafKind, PageContent};
use crate::fasthash::FastMap;
use crate::hooks::ScanHooks;
use crate::models::Occurrence;
use crate::packed::PageKeySlots;
use crate::structure_model::StructureModel;
use lopdf::{Document, Object};

const STANDARDS: &[&str] = &["pdfua", "wcag"];

fn check_untagged_slice(
    page_number: u32,
    leaves: &[Leaf],
    attached: &FastMap<&str, bool>,
    hooks: &dyn ScanHooks,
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
            LeafKind::Shading => {}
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
                let bounds = if let Some(b) = hooks.untagged_path_bounds(leaf) {
                    Some(b)
                } else {
                    let pad = slots.get_f64(&leaf.raw, USER_LW).unwrap_or(0.0) / 2.0;
                    let ctm = slots.get_mat(&leaf.raw, CTM);
                    ctm.and_then(|m| {
                        let b = slots.get_rect(&leaf.raw, USER_BOUNDS)?;
                        crate::content_model::user_box_oriented_raw(
                            crate::models::Bounds::new(
                                b[0] - pad,
                                b[1] - pad,
                                b[2] + pad,
                                b[3] + pad,
                            ),
                            m,
                            leaf.placement,
                        )
                    })
                    .or_else(|| {
                        leaf.rects[0]
                            .map(|r| ctm.map_or(r, |m| crate::content_model::oriented_raw(r, m)))
                    })
                };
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
    collector.record_passes(STANDARDS, page_passes);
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
    hooks: &dyn ScanHooks,
    collector: &mut IssueCollector,
) {
    let cutoff = collector.content_cutoff_for("content-tagging");
    let has_root = model.has_root();
    #[cfg(not(target_arch = "wasm32"))]
    if cutoff.is_none() {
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
                                                        hooks,
                                                        &mut c,
                                                    );
                                                }
                                            }
                                            Work::Chunk(page_number, leaves) => {
                                                check_untagged_slice(
                                                    page_number,
                                                    leaves,
                                                    attached_ref,
                                                    hooks,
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
    let mut last_marks: Option<(usize, bool)> = None;
    let mut slots = PageKeySlots::new(["objectId", "userLineWidth", "ctm", "userBounds"]);
    for page in pages {
        if cutoff.is_none() {
            // Fast path: populate `attached` lazily for this page and use `PageKeySlots`.
            if has_root {
                for leaf in &page.leaves {
                    if leaf.artifact || leaf.marks.is_empty() {
                        continue;
                    }
                    let ptr = std::sync::Arc::as_ptr(&leaf.marks) as *const () as usize;
                    if last_marks.is_some_and(|(p, _)| p == ptr) {
                        continue;
                    }
                    last_marks = Some((ptr, false));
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
            check_untagged_slice(page.page_number, &page.leaves, &attached, hooks, collector);
            continue;
        }
        let mut page_passes: usize = 0;
        let mut seen_untagged_page_path = false;
        let mut extra_untagged_page_paths: usize = 0;
        for (index, leaf) in page.leaves.iter().enumerate() {
            if cutoff.is_some_and(|cut| (page.page_number, index) >= cut) {
                collector.record_passes(STANDARDS, page_passes);
                collector.add_issue_n(
                    "content-tagging/untagged-path",
                    "Line art is neither tagged nor marked as an artifact",
                    "failed",
                    STANDARDS,
                    Occurrence::at(Some(page.page_number), None),
                    extra_untagged_page_paths,
                );
                return;
            }
            let tagged = if leaf.artifact {
                true
            } else {
                let ptr = std::sync::Arc::as_ptr(&leaf.marks) as *const () as usize;
                match last_marks {
                    Some((cached_ptr, cached_tagged)) if cached_ptr == ptr => cached_tagged,
                    _ => {
                        let is_tagged = leaf.marks.iter().any(|m| {
                            m.mcid.is_some()
                                && m.owner.as_deref().is_some_and(|owner| {
                                    *attached
                                        .entry(owner)
                                        .or_insert_with(|| model.owner_attached(owner))
                                })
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
                                Occurrence::at(Some(page.page_number), leaf.reported(i)),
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
                        .get_str(&leaf.raw, 0)
                        .and_then(|id| id.split_once(':'))
                        .and_then(|(n, g)| Some((n.parse().ok()?, g.parse().ok()?)));
                    collector.add_image_issue(
                        "content-tagging/untagged-image",
                        "Image is neither tagged nor marked as an artifact",
                        "failed",
                        STANDARDS,
                        Occurrence::at(Some(page.page_number), leaf.reported(0)),
                        image,
                    );
                }
                LeafKind::Shading => {}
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
                                Occurrence::at(Some(page.page_number), None),
                            );
                        }
                        continue;
                    }
                    let bounds = if let Some(b) = hooks.untagged_path_bounds(leaf) {
                        Some(b)
                    } else {
                        let pad = slots.get_f64(&leaf.raw, 1).unwrap_or(0.0) / 2.0;
                        let ctm = slots.get_mat(&leaf.raw, 2);
                        ctm.and_then(|m| {
                            let b = slots.get_rect(&leaf.raw, 3)?;
                            crate::content_model::user_box_oriented_raw(
                                crate::models::Bounds::new(
                                    b[0] - pad,
                                    b[1] - pad,
                                    b[2] + pad,
                                    b[3] + pad,
                                ),
                                m,
                                leaf.placement,
                            )
                        })
                        .or_else(|| {
                            leaf.rects[0].map(|r| {
                                ctm.map_or(r, |m| crate::content_model::oriented_raw(r, m))
                            })
                        })
                    };
                    collector.add_issue(
                        "content-tagging/untagged-path",
                        "Line art is neither tagged nor marked as an artifact",
                        "failed",
                        STANDARDS,
                        Occurrence::at(Some(page.page_number), bounds),
                    );
                }
                LeafKind::Form => {}
            }
        }
        collector.record_passes(STANDARDS, page_passes);
        collector.add_issue_n(
            "content-tagging/untagged-path",
            "Line art is neither tagged nor marked as an artifact",
            "failed",
            STANDARDS,
            Occurrence::at(Some(page.page_number), None),
            extra_untagged_page_paths,
        );
    }
}

/// Preview of a JPEG (`DCTDecode`) image XObject encoded as a `data:` URL.
pub fn image_data(doc: &Document, image: lopdf::ObjectId) -> Option<String> {
    let Ok(Object::Stream(stream)) = doc.get_object(image) else {
        return None;
    };
    (stream.dict.get_opt(b"Filter")?.as_name().ok()? == b"DCTDecode")
        .then(|| base64_after("data:image/jpeg;base64,", &stream.content))
}

fn base64_pair_lut() -> &'static [[u8; 2]; 4096] {
    static LUT: std::sync::OnceLock<Box<[[u8; 2]; 4096]>> = std::sync::OnceLock::new();
    LUT.get_or_init(|| {
        const CHARSET: &[u8; 64] =
            b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
        let mut table = Box::new([[0u8; 2]; 4096]);
        for (i, pair) in table.iter_mut().enumerate() {
            pair[0] = CHARSET[i >> 6];
            pair[1] = CHARSET[i & 0x3F];
        }
        table
    })
}

fn base64_after(prefix: &str, data: &[u8]) -> String {
    const CHARSET: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let lut = base64_pair_lut();
    // Demand-zeroed allocation avoids an eager `memset(..., '=', len)` pass over multi-MB JPEGs.
    let mut out = vec![0u8; prefix.len() + data.len().div_ceil(3) * 4];
    out[..prefix.len()].copy_from_slice(prefix.as_bytes());
    let (chunks, rest) = data.as_chunks::<3>();
    let (quads, _) = out[prefix.len()..].as_chunks_mut::<4>();
    for (chunk, quad) in chunks.iter().zip(quads.iter_mut()) {
        let hi = ((chunk[0] as usize) << 4) | ((chunk[1] as usize) >> 4);
        let lo = (((chunk[1] as usize) & 0x0F) << 8) | (chunk[2] as usize);
        let a = lut[hi];
        let b = lut[lo];
        *quad = [a[0], a[1], b[0], b[1]];
    }
    if !rest.is_empty() {
        let end = out.len();
        if rest.len() == 1 {
            let b0 = rest[0] as usize;
            out[end - 4] = CHARSET[b0 >> 2];
            out[end - 3] = CHARSET[(b0 & 0x03) << 4];
            out[end - 2] = b'=';
            out[end - 1] = b'=';
        } else {
            let hi = ((rest[0] as usize) << 4) | ((rest[1] as usize) >> 4);
            let a = lut[hi];
            out[end - 4] = a[0];
            out[end - 3] = a[1];
            out[end - 2] = CHARSET[((rest[1] as usize) & 0x0F) << 2];
            out[end - 1] = b'=';
        }
    }
    String::from_utf8(out).expect("base64 is ASCII")
}

#[cfg(test)]
mod tests {
    fn base64_encode(data: &[u8]) -> String {
        const CHARSET: &[u8; 64] =
            b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
        let mut out = String::with_capacity(data.len().div_ceil(3) * 4);
        for chunk in data.chunks(3) {
            let triple = (chunk[0] as u32) << 16
                | (*chunk.get(1).unwrap_or(&0) as u32) << 8
                | *chunk.get(2).unwrap_or(&0) as u32;
            for i in 0..4 {
                out.push(if i <= chunk.len() {
                    CHARSET[(triple >> (18 - 6 * i) & 0x3F) as usize] as char
                } else {
                    '='
                });
            }
        }
        out
    }

    #[test]
    fn encodes_as_before() {
        let mut seed = 0x9E37_79B9_7F4A_7C15u64;
        let mut next = move || {
            seed ^= seed << 13;
            seed ^= seed >> 7;
            seed ^= seed << 17;
            seed
        };
        assert_eq!(super::base64_after("p:", b"Man"), "p:TWFu");
        assert_eq!(super::base64_after("", b"Ma"), "TWE=");
        assert_eq!(super::base64_after("", b"M"), "TQ==");
        for n in 0..3000 {
            let len = if n % 100 == 0 {
                (next() % 100_000) as usize
            } else {
                n % 64
            };
            let data: Vec<u8> = (0..len).map(|_| next() as u8).collect();
            assert_eq!(
                super::base64_after("data:image/jpeg;base64,", &data),
                format!("data:image/jpeg;base64,{}", base64_encode(&data)),
                "length {len}"
            );
        }
    }
}
