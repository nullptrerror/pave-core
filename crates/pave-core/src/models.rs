// Copyright 2026 Matias Miranda Noriega (NullPtrError)
// SPDX-License-Identifier: MPL-2.0

use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ScanReport {
    pub schema_version: String,
    pub detail: String,
    pub document: DocumentInfo,
    pub scan: ScanInfo,
    pub results: StandardResults,
    pub issues: Vec<IssueGroup>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DocumentInfo {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub path: Option<String>,
    pub file_name: String,
    pub pages: usize,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub size_bytes: Option<u64>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ScanInfo {
    pub status: String,
    pub engine_completed: bool,
    pub duration_seconds: f64,
    #[serde(skip_serializing_if = "Vec::is_empty", default)]
    pub errors: Vec<String>,
    /// Optional extension diagnostics populated by `ScanHooks::post_report`.
    #[serde(flatten, default, skip_serializing_if = "BTreeMap::is_empty")]
    pub extensions: BTreeMap<String, serde_json::Value>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct StandardResults {
    pub pdfua: StandardSummary,
    pub wcag: StandardSummary,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub quality: Option<StandardSummary>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct StandardSummary {
    pub status: String, // "passed", "failed", "warning"
    pub counts: SummaryCounts,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SummaryCounts {
    pub passed: usize,
    pub warned: usize,
    pub failed: usize,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct IssueGroup {
    pub id: String,
    pub caption: String,
    pub status: String, // "failed", "warning"
    pub standards: Vec<String>,
    pub occurrence_count: usize,
    #[serde(skip_serializing_if = "BTreeMap::is_empty", default)]
    pub pages: BTreeMap<String, usize>,
    /// Findings without a page (document-level occurrences).
    #[serde(skip_serializing_if = "is_zero", default)]
    pub document_occurrences: usize,
    pub occurrences: Vec<Occurrence>,
}

fn is_zero(value: &usize) -> bool {
    *value == 0
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Occurrence {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub page_number: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub bounds: Option<Bounds>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub context: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub snippet: Option<Box<ElementSnippet>>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ElementSnippet {
    pub kind: String, // "path" | "image" | "text"
    #[serde(skip_serializing_if = "Option::is_none")]
    pub svg: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub image_data: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub text: Option<String>,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Bounds {
    pub left: f64,
    pub bottom: f64,
    pub right: f64,
    pub top: f64,
}

impl Occurrence {
    pub fn document() -> Self {
        Self {
            page_number: None,
            bounds: None,
            context: None,
            snippet: None,
        }
    }
    pub fn page(page_number: u32) -> Self {
        Self {
            page_number: Some(page_number),
            bounds: None,
            context: None,
            snippet: None,
        }
    }
    pub fn at(page_number: Option<u32>, bounds: Option<Bounds>) -> Self {
        Self {
            page_number,
            bounds,
            context: None,
            snippet: None,
        }
    }
}

impl Bounds {
    pub fn new(left: f64, bottom: f64, right: f64, top: f64) -> Self {
        Self {
            left,
            bottom,
            right,
            top,
        }
    }

    pub fn width(&self) -> f64 {
        (self.right - self.left).abs()
    }

    pub fn height(&self) -> f64 {
        (self.top - self.bottom).abs()
    }
}

#[cfg(not(target_arch = "wasm32"))]
#[inline]
fn write_f64_json(buf: &mut Vec<u8>, value: f64, zmij_buf: &mut zmij::Buffer) {
    if value.is_finite() {
        buf.extend_from_slice(zmij_buf.format_finite(value).as_bytes());
    } else {
        buf.extend_from_slice(b"null");
    }
}

#[cfg(not(target_arch = "wasm32"))]
#[inline]
fn write_occurrence_minified(
    buf: &mut Vec<u8>,
    occ: &Occurrence,
    itoa_buf: &mut itoa::Buffer,
    zmij_buf: &mut zmij::Buffer,
) -> Result<(), serde_json::Error> {
    if occ.context.is_none() && occ.snippet.is_none() {
        buf.push(b'{');
        let mut need_comma = false;
        if let Some(pg) = occ.page_number {
            buf.extend_from_slice(b"\"pageNumber\":");
            buf.extend_from_slice(itoa_buf.format(pg).as_bytes());
            need_comma = true;
        }
        if let Some(b) = occ.bounds {
            if need_comma {
                buf.push(b',');
            }
            buf.extend_from_slice(b"\"bounds\":{\"left\":");
            write_f64_json(buf, b.left, zmij_buf);
            buf.extend_from_slice(b",\"bottom\":");
            write_f64_json(buf, b.bottom, zmij_buf);
            buf.extend_from_slice(b",\"right\":");
            write_f64_json(buf, b.right, zmij_buf);
            buf.extend_from_slice(b",\"top\":");
            write_f64_json(buf, b.top, zmij_buf);
            buf.push(b'}');
        }
        buf.push(b'}');
        return Ok(());
    }
    serde_json::to_writer(&mut *buf, occ)
}

impl ScanReport {
    /// Serializes this report as JSON to `out`, matching `serde_json::to_writer` /
    /// `serde_json::to_writer_pretty` byte-for-byte. For large minified reports on native
    /// targets, formats chunks of `IssueGroup::occurrences` in parallel across CPU threads.
    pub fn write_json<W: std::io::Write>(&self, mut out: W, minify: bool) -> Result<(), String> {
        #[cfg(not(target_arch = "wasm32"))]
        if minify {
            const PAR_THRESHOLD: usize = 8_192;
            if self
                .issues
                .iter()
                .any(|g| g.occurrences.len() >= PAR_THRESHOLD)
            {
                let threads = std::thread::available_parallelism()
                    .map_or(1, usize::from)
                    .min(16);
                if threads >= 2 {
                    self.write_minified_parallel(&mut out, threads, PAR_THRESHOLD)
                        .map_err(|e| e.to_string())?;
                    return out.flush().map_err(|e| e.to_string());
                }
            }
        }
        let serialized = if minify {
            serde_json::to_writer(&mut out, self)
        } else {
            serde_json::to_writer_pretty(&mut out, self)
        };
        serialized.map_err(|e| e.to_string())?;
        out.flush().map_err(|e| e.to_string())
    }

    #[cfg(not(target_arch = "wasm32"))]
    fn write_minified_parallel<W: std::io::Write>(
        &self,
        out: &mut W,
        threads: usize,
        par_threshold: usize,
    ) -> std::io::Result<()> {
        use std::sync::atomic::{AtomicUsize, Ordering};
        use std::sync::{mpsc, Mutex};

        const CHUNK_OCCS: usize = 8_192;
        let map_json = |e: serde_json::Error| std::io::Error::other(e.to_string());

        out.write_all(b"{\"schemaVersion\":")?;
        serde_json::to_writer(&mut *out, &self.schema_version).map_err(map_json)?;
        out.write_all(b",\"detail\":")?;
        serde_json::to_writer(&mut *out, &self.detail).map_err(map_json)?;
        out.write_all(b",\"document\":")?;
        serde_json::to_writer(&mut *out, &self.document).map_err(map_json)?;
        out.write_all(b",\"scan\":")?;
        serde_json::to_writer(&mut *out, &self.scan).map_err(map_json)?;
        out.write_all(b",\"results\":")?;
        serde_json::to_writer(&mut *out, &self.results).map_err(map_json)?;
        out.write_all(b",\"issues\":[")?;

        for (gi, group) in self.issues.iter().enumerate() {
            if gi > 0 {
                out.write_all(b",")?;
            }
            if group.occurrences.len() < par_threshold {
                serde_json::to_writer(&mut *out, group).map_err(map_json)?;
                continue;
            }
            out.write_all(b"{\"id\":")?;
            serde_json::to_writer(&mut *out, &group.id).map_err(map_json)?;
            out.write_all(b",\"caption\":")?;
            serde_json::to_writer(&mut *out, &group.caption).map_err(map_json)?;
            out.write_all(b",\"status\":")?;
            serde_json::to_writer(&mut *out, &group.status).map_err(map_json)?;
            out.write_all(b",\"standards\":")?;
            serde_json::to_writer(&mut *out, &group.standards).map_err(map_json)?;
            out.write_all(b",\"occurrenceCount\":")?;
            serde_json::to_writer(&mut *out, &group.occurrence_count).map_err(map_json)?;
            if !group.pages.is_empty() {
                out.write_all(b",\"pages\":")?;
                serde_json::to_writer(&mut *out, &group.pages).map_err(map_json)?;
            }
            if group.document_occurrences != 0 {
                out.write_all(b",\"documentOccurrences\":")?;
                serde_json::to_writer(&mut *out, &group.document_occurrences).map_err(map_json)?;
            }
            out.write_all(b",\"occurrences\":[")?;

            // Persistent worker pool overlapped with in-order sequential writes to `out`,
            // recycling chunk buffers so multi-hundred-megabyte reports avoid wave barriers
            // and repeated allocation churn.
            let occs = group.occurrences.as_slice();
            let total_chunks = occs.len().div_ceil(CHUNK_OCCS);
            let workers = threads.min(total_chunks);
            let next_chunk = AtomicUsize::new(0);
            let (done_tx, done_rx) =
                mpsc::sync_channel::<(usize, Result<Vec<u8>, serde_json::Error>)>(workers * 2);
            let (recycle_tx, recycle_rx) = mpsc::sync_channel::<Vec<u8>>(workers * 2);
            let recycle_rx = Mutex::new(recycle_rx);

            let write_res: std::io::Result<()> = std::thread::scope(|scope| {
                for _ in 0..workers {
                    let tx = done_tx.clone();
                    let next_chunk = &next_chunk;
                    let recycle_rx = &recycle_rx;
                    scope.spawn(move || {
                        let mut itoa_buf = itoa::Buffer::new();
                        let mut zmij_buf = zmij::Buffer::new();
                        loop {
                            let ci = next_chunk.fetch_add(1, Ordering::Relaxed);
                            if ci >= total_chunks {
                                break;
                            }
                            let start = ci * CHUNK_OCCS;
                            let end = (start + CHUNK_OCCS).min(occs.len());
                            let slice = &occs[start..end];
                            let mut buf = recycle_rx
                                .lock()
                                .ok()
                                .and_then(|rx| rx.try_recv().ok())
                                .unwrap_or_else(|| Vec::with_capacity(slice.len() * 128));
                            buf.clear();
                            let mut err = None;
                            for (idx, occ) in slice.iter().enumerate() {
                                if idx > 0 {
                                    buf.push(b',');
                                }
                                if let Err(e) = write_occurrence_minified(
                                    &mut buf,
                                    occ,
                                    &mut itoa_buf,
                                    &mut zmij_buf,
                                ) {
                                    err = Some(e);
                                    break;
                                }
                            }
                            let payload = match err {
                                Some(e) => Err(e),
                                None => Ok(buf),
                            };
                            if tx.send((ci, payload)).is_err() {
                                break;
                            }
                        }
                    });
                }
                drop(done_tx);

                let mut pending: BTreeMap<usize, Vec<u8>> = BTreeMap::new();
                let mut next_write = 0usize;
                for (ci, res) in done_rx {
                    let buf = res.map_err(map_json)?;
                    pending.insert(ci, buf);
                    while let Some(chunk_buf) = pending.remove(&next_write) {
                        if next_write > 0 {
                            out.write_all(b",")?;
                        }
                        out.write_all(&chunk_buf)?;
                        let _ = recycle_tx.try_send(chunk_buf);
                        next_write += 1;
                    }
                }
                Ok(())
            });
            write_res?;
            out.write_all(b"]}")?;
        }
        out.write_all(b"]}")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn write_json_matches_serde_json_byte_for_byte() {
        let mut extensions = BTreeMap::new();
        extensions.insert("note".to_string(), serde_json::json!("ext"));
        let mut pages = BTreeMap::new();
        pages.insert("1".to_string(), 10_000);
        pages.insert("2".to_string(), 7_000);

        let mut occurrences: Vec<Occurrence> = (0..17_000)
            .map(|i| Occurrence {
                page_number: Some((i / 10_000 + 1) as u32),
                bounds: Some(Bounds::new(
                    i as f64 * 0.25,
                    12.5,
                    i as f64 * 0.25 + 10.0,
                    24.75,
                )),
                context: (i % 3 == 0).then(|| format!("ctx \"{}\"", i)),
                snippet: (i % 5 == 0).then(|| {
                    Box::new(ElementSnippet {
                        kind: "text".to_string(),
                        svg: None,
                        image_data: None,
                        text: Some(format!("line\n{i}")),
                    })
                }),
            })
            .collect();
        // Cover special float and optional-field cases through the fast occurrence writer.
        occurrences.extend([
            Occurrence {
                page_number: Some(1),
                bounds: Some(Bounds::new(-0.0, 0.0, f64::NAN, f64::INFINITY)),
                context: None,
                snippet: None,
            },
            Occurrence {
                page_number: Some(2),
                bounds: Some(Bounds::new(f64::NEG_INFINITY, 1e-12, 1e20, -123456.789)),
                context: None,
                snippet: None,
            },
            Occurrence {
                page_number: Some(2),
                bounds: None,
                context: None,
                snippet: None,
            },
            Occurrence {
                page_number: None,
                bounds: Some(Bounds::new(1.0, 2.0, 3.0, 4.0)),
                context: None,
                snippet: None,
            },
            Occurrence {
                page_number: Some(1),
                bounds: Some(Bounds::new(0.0, 0.0, 100.0, 100.0)),
                context: Some("plain-ascii/utf8-\u{00e9}-\u{4e2d}".to_string()),
                snippet: Some(Box::new(ElementSnippet {
                    kind: "image".to_string(),
                    svg: Some("<svg viewBox=\"0 0 1 1\"/>".to_string()),
                    image_data: Some("data:image/jpeg;base64,AAAA/9j/4AAQSkZJRgABAQ==".repeat(200)),
                    text: Some("tab\tctrl\x07slash\\quote\"".to_string()),
                })),
            },
            Occurrence::document(),
        ]);

        let report = ScanReport {
            schema_version: "2.0".to_string(),
            detail: "compact".to_string(),
            document: DocumentInfo {
                path: Some("C:\\docs\\sample.pdf".to_string()),
                file_name: "sample.pdf".to_string(),
                pages: 2,
                size_bytes: Some(12345),
            },
            scan: ScanInfo {
                status: "completed".to_string(),
                engine_completed: true,
                duration_seconds: 0.125,
                errors: vec!["minor".to_string()],
                extensions,
            },
            results: StandardResults {
                pdfua: StandardSummary {
                    status: "failed".to_string(),
                    counts: SummaryCounts {
                        passed: 10,
                        warned: 1,
                        failed: 17_001,
                    },
                },
                wcag: StandardSummary {
                    status: "failed".to_string(),
                    counts: SummaryCounts {
                        passed: 10,
                        warned: 1,
                        failed: 17_001,
                    },
                },
                quality: Some(StandardSummary {
                    status: "passed".to_string(),
                    counts: SummaryCounts {
                        passed: 4,
                        warned: 0,
                        failed: 0,
                    },
                }),
            },
            issues: vec![
                IssueGroup {
                    id: "SmallIssue-One".to_string(),
                    caption: "Small \"issue\"".to_string(),
                    status: "failed".to_string(),
                    standards: vec!["pdfua".to_string()],
                    occurrence_count: 1,
                    pages: BTreeMap::new(),
                    document_occurrences: 1,
                    occurrences: vec![Occurrence::document()],
                },
                IssueGroup {
                    id: "LargeIssue-Many".to_string(),
                    caption: "Large issue".to_string(),
                    status: "failed".to_string(),
                    standards: vec!["pdfua".to_string(), "wcag".to_string()],
                    occurrence_count: 17_000,
                    pages,
                    document_occurrences: 0,
                    occurrences,
                },
            ],
        };

        let expected = serde_json::to_vec(&report).unwrap();
        let mut actual = Vec::new();
        report.write_json(&mut actual, true).unwrap();
        assert_eq!(actual, expected);

        let expected_pretty = serde_json::to_vec_pretty(&report).unwrap();
        let mut actual_pretty = Vec::new();
        report.write_json(&mut actual_pretty, false).unwrap();
        assert_eq!(actual_pretty, expected_pretty);
    }
}
