// Copyright 2026 Matias Miranda Noriega (NullPtrError)
// SPDX-License-Identifier: MPL-2.0

//! `ContentIsTaggedOrArtifacted` (Matterhorn 01-005): every painted text string,
//! path, and image must belong to an attached tagged sequence (MCID) or an artifact.

use crate::collector::IssueCollector;
use crate::content_model::{LeafKind, PageContent};
use crate::fasthash::FastMap;
use crate::hooks::ScanHooks;
use crate::models::Occurrence;
use crate::structure_model::StructureModel;
use lopdf::{Document, Object};

const STANDARDS: &[&str] = &["pdfua", "wcag"];

pub fn check_untagged_content(
    model: &StructureModel,
    pages: &[PageContent],
    hooks: &dyn ScanHooks,
    collector: &mut IssueCollector,
) {
    let cutoff = collector.content_cutoff_for("ContentIsTaggedOrArtifacted");
    let mut attached: FastMap<&str, bool> = FastMap::default();
    let mut last_marks: Option<(usize, bool)> = None;
    for page in pages {
        let mut page_passes: usize = 0;
        let mut seen_untagged_page_path = false;
        let mut extra_untagged_page_paths: usize = 0;
        for (index, leaf) in page.leaves.iter().enumerate() {
            if cutoff.is_some_and(|cut| (page.page_number, index) >= cut) {
                collector.record_passes(STANDARDS, page_passes);
                collector.add_issue_n(
                    "ContentIsTaggedOrArtifacted-PathNotTagged",
                    "Path object not tagged",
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
                                "ContentIsTaggedOrArtifacted-TextNotTagged",
                                "Text object not tagged",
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
                    let image = leaf
                        .raw
                        .get_str("objectId")
                        .and_then(|id| id.split_once(':'))
                        .and_then(|(n, g)| Some((n.parse().ok()?, g.parse().ok()?)));
                    collector.add_image_issue(
                        "ContentIsTaggedOrArtifacted-ImageNotTagged",
                        "Image object not tagged",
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
                    // Paths inside Form XObjects carry placed user-space bounds; page-content
                    // paths are reported with page number alone. Emit the first page-level path
                    // immediately to preserve occurrence ordering, then batch subsequent ones.
                    if !leaf.in_form {
                        if seen_untagged_page_path {
                            extra_untagged_page_paths += 1;
                        } else {
                            seen_untagged_page_path = true;
                            collector.add_issue(
                                "ContentIsTaggedOrArtifacted-PathNotTagged",
                                "Path object not tagged",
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
                        let pad = leaf.raw.get_f64("userLineWidth").unwrap_or(0.0) / 2.0;
                        let ctm = leaf.raw.get_mat("ctm");
                        ctm.and_then(|m| {
                            let b = leaf.raw.get_rect("userBounds")?;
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
                        "ContentIsTaggedOrArtifacted-PathNotTagged",
                        "Path object not tagged",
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
            "ContentIsTaggedOrArtifacted-PathNotTagged",
            "Path object not tagged",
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

fn base64_after(prefix: &str, data: &[u8]) -> String {
    const CHARSET: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = vec![b'='; prefix.len() + data.len().div_ceil(3) * 4];
    out[..prefix.len()].copy_from_slice(prefix.as_bytes());
    let sextet = |triple: u32, k: u32| CHARSET[(triple >> (18 - 6 * k) & 0x3F) as usize];
    let (chunks, rest) = data.as_chunks::<3>();
    let (quads, _) = out[prefix.len()..].as_chunks_mut::<4>();
    for (chunk, quad) in chunks.iter().zip(quads.iter_mut()) {
        let triple = (chunk[0] as u32) << 16 | (chunk[1] as u32) << 8 | chunk[2] as u32;
        quad.copy_from_slice(&[
            sextet(triple, 0),
            sextet(triple, 1),
            sextet(triple, 2),
            sextet(triple, 3),
        ]);
    }
    if !rest.is_empty() {
        let triple = (rest[0] as u32) << 16 | (*rest.get(1).unwrap_or(&0) as u32) << 8;
        let end = out.len();
        for k in 0..=rest.len() {
            out[end - 4 + k] = sextet(triple, k as u32);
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
