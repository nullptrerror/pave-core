// Copyright 2026 Matias Miranda Noriega (NullPtrError)
// SPDX-License-Identifier: MPL-2.0

//! `ContentIsTaggedOrArtifacted` (Matterhorn 01-005): every painted text string,
//! path, and image must belong to an attached tagged sequence (MCID) or an artifact.

use crate::collector::IssueCollector;
use crate::content_model::{LeafKind, PageContent};
use crate::fasthash::FastMap;
use crate::hooks::ScanHooks;
use crate::models::{ElementSnippet, Occurrence};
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
    for page in pages {
        for (index, leaf) in page.leaves.iter().enumerate() {
            if cutoff.is_some_and(|cut| (page.page_number, index) >= cut) {
                return;
            }
            let tagged = leaf.artifact
                || leaf.marks.iter().any(|m| {
                    m.mcid.is_some()
                        && m.owner.as_deref().is_some_and(|owner| {
                            *attached
                                .entry(owner)
                                .or_insert_with(|| model.owner_attached(owner))
                        })
                });
            match leaf.kind {
                LeafKind::Text => {
                    for i in 0..leaf.rects.len() {
                        if tagged {
                            collector.record_pass(STANDARDS);
                            continue;
                        }
                        collector.add_issue(
                            "ContentIsTaggedOrArtifacted-TextNotTagged",
                            "Text object not tagged",
                            "failed",
                            STANDARDS,
                            Occurrence::at(Some(page.page_number), leaf.reported(i)),
                        );
                    }
                }
                LeafKind::Image => {
                    if tagged {
                        collector.record_pass(STANDARDS);
                        continue;
                    }
                    let snippet = Some(Box::new(ElementSnippet {
                        kind: "image".to_string(),
                        svg: None,
                        image_data: None,
                        text: None,
                    }));
                    let image = leaf.raw["objectId"]
                        .as_str()
                        .and_then(|id| id.split_once(':'))
                        .and_then(|(n, g)| Some((n.parse().ok()?, g.parse().ok()?)));
                    collector.add_image_issue(
                        "ContentIsTaggedOrArtifacted-ImageNotTagged",
                        "Image object not tagged",
                        "failed",
                        STANDARDS,
                        Occurrence {
                            snippet,
                            ..Occurrence::at(Some(page.page_number), leaf.reported(0))
                        },
                        image,
                    );
                }
                LeafKind::Shading => {}
                LeafKind::Path => {
                    if tagged {
                        collector.record_pass(STANDARDS);
                        continue;
                    }
                    // Paths inside Form XObjects carry placed user-space bounds; page-content
                    // paths are reported with page number alone.
                    let bounds = if !leaf.in_form {
                        None
                    } else if let Some(b) = hooks.untagged_path_bounds(leaf) {
                        Some(b)
                    } else {
                        let pad = leaf.raw["userLineWidth"].as_f64().unwrap_or(0.0) / 2.0;
                        let user = leaf.raw["userBounds"]
                            .as_array()
                            .filter(|b| b.len() == 4)
                            .and_then(|b| {
                                let b: Vec<f64> =
                                    b.iter().filter_map(serde_json::Value::as_f64).collect();
                                (b.len() == 4).then(|| {
                                    serde_json::json!([
                                        b[0] - pad,
                                        b[1] - pad,
                                        b[2] + pad,
                                        b[3] + pad
                                    ])
                                })
                            })
                            .unwrap_or(serde_json::Value::Null);
                        crate::content_model::user_box_oriented(
                            &user,
                            &leaf.raw["ctm"],
                            leaf.placement,
                        )
                        .or_else(|| {
                            leaf.rects[0]
                                .map(|r| crate::content_model::oriented(r, &leaf.raw["ctm"]))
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
