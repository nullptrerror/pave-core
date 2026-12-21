// Copyright 2026 Matias Miranda Noriega (NullPtrError)
// SPDX-License-Identifier: MPL-2.0

use crate::collector::IssueCollector;
use crate::content_model;
use crate::context::ValidationContext;
use crate::hooks::{DefaultHooks, ScanHooks};
use crate::models::{DocumentInfo, ScanReport};
use crate::pdf_utils::{get_dict_entry, get_str};
use crate::rules::{
    annotations::{check_annotations, check_form_fields},
    catalog::check_catalog_and_metadata,
    fonts::check_fonts,
    structure::check_structure_tree,
    tags::check_tags,
    text::{
        check_content_outside_page, check_languages, check_link_text,
        check_marked_content_position, check_text, check_whitespace_tags,
    },
    untagged::check_untagged_content,
};
use crate::structure_model::StructureModel;
use lopdf::Document;

pub struct Scanner;

impl Scanner {
    /// Scans a PDF document in memory using PAVE's default ISO 14289-1 / WCAG 2.x rules.
    pub fn scan_bytes(
        bytes: &[u8],
        file_name: &str,
        path: Option<String>,
    ) -> Result<ScanReport, String> {
        Self::scan_bytes_with_hooks(bytes, file_name, path, &DefaultHooks)
    }

    /// Scans a PDF document in memory with custom `ScanHooks` policies and extensions.
    pub fn scan_bytes_with_hooks(
        bytes: &[u8],
        file_name: &str,
        path: Option<String>,
        hooks: &dyn ScanHooks,
    ) -> Result<ScanReport, String> {
        #[cfg(not(target_arch = "wasm32"))]
        let start = std::time::Instant::now();
        #[cfg(target_arch = "wasm32")]
        let start_ms = js_sys::Date::now();

        #[cfg(not(target_arch = "wasm32"))]
        let phase = {
            let timing = std::env::var_os("PAVE_TIMING").is_some();
            let mut last = std::time::Instant::now();
            move |name: &str| {
                if timing {
                    eprintln!("timing {name} {:.2}s", last.elapsed().as_secs_f64());
                    last = std::time::Instant::now();
                }
            }
        };
        #[cfg(target_arch = "wasm32")]
        let phase = |_: &str| {};
        #[allow(unused_mut)]
        let mut phase = phase;

        // Isolate consecutive scans executed on the same thread (e.g., browser / batch mode).
        crate::color::clear_caches();
        hooks.clear_caches();

        let doc = match crate::pdf_utils::load_document_bounded(bytes) {
            Ok(doc) => doc,
            Err(e) => {
                let error_text = format!("{:?}", e);
                let doc_info = DocumentInfo {
                    path,
                    file_name: file_name.to_string(),
                    pages: 0,
                    size_bytes: Some(bytes.len() as u64),
                };
                if let Some(report) = hooks.on_load_error(bytes, &error_text, doc_info) {
                    return Ok(report);
                }
                return Err(format!("Failed to parse PDF document: {error_text}"));
            }
        };

        let page_count = doc.get_pages().len();
        let mut ctx = ValidationContext::new_with_hooks(&doc, hooks)?;
        let page_ids: Vec<_> = ctx.pages.values().copied().collect();
        let pre = hooks.pre_scan(bytes, &doc, &page_ids);
        ctx.unparsable = pre.unparsable_objects;
        phase("load");

        let mut failing = content_model::lone_cr_streams(&doc, bytes);
        for (id, message) in pre.failing_streams {
            failing.entry(id).or_insert(message);
        }
        phase("stream_scan");

        let content = content_model::load_with_hooks(&doc, &page_ids, &failing, hooks);
        phase("content_walk");

        let post_walk = hooks.post_walk(bytes, &doc, &ctx, &content, &failing);
        let mut model = StructureModel::new_with_hooks(
            &doc,
            ctx.struct_tree_root,
            ctx.role_map.clone(),
            &ctx.pages,
            &content,
            &ctx.unparsable,
            hooks,
        );
        for &(page, message) in &post_walk.reparse_failures {
            model.reparse_fails(page, message);
        }
        phase("structure_model");

        // When strict kid-list error settlement is active, re-run participating checks until
        // first-touch kid-list termination events converge.
        if model.has_failing_kid_lists() {
            for _ in 0..16 {
                Self::run_checks(&ctx, &doc, &model, &content, hooks, false);
                if !model.settle() {
                    break;
                }
            }
        }
        let mut collector = Self::run_checks(&ctx, &doc, &model, &content, hooks, true);
        phase("run_checks");

        // Release page content before encoding untagged image previews.
        drop(model);
        #[cfg(not(target_arch = "wasm32"))]
        {
            let total_leaves: usize = content.iter().map(|p| p.leaves.len()).sum();
            if content.len() >= 2 && total_leaves >= 16_384 {
                let threads = std::thread::available_parallelism()
                    .map_or(1, usize::from)
                    .min(8)
                    .min(content.len());
                if threads >= 2 {
                    let mut pages = content;
                    let chunk = pages.len().div_ceil(threads);
                    std::thread::scope(|scope| {
                        while !pages.is_empty() {
                            let split = pages.len().saturating_sub(chunk);
                            let tail = pages.split_off(split);
                            scope.spawn(move || drop(tail));
                        }
                    });
                } else {
                    drop(content);
                }
            } else {
                drop(content);
            }
        }
        #[cfg(target_arch = "wasm32")]
        drop(content);
        phase("drop_content");
        collector.write_image_data(|image| crate::rules::untagged::image_data(&doc, image));
        phase("write_image_data");
        drop_document(doc);
        phase("drop_doc");

        #[cfg(not(target_arch = "wasm32"))]
        let duration = start.elapsed().as_secs_f64();
        #[cfg(target_arch = "wasm32")]
        let duration = (js_sys::Date::now() - start_ms) / 1000.0;

        let doc_info = DocumentInfo {
            path,
            file_name: file_name.to_string(),
            pages: page_count,
            size_bytes: Some(bytes.len() as u64),
        };

        let (mut report, ext) = collector.into_report_with_ext(doc_info, duration);
        phase("into_report");
        hooks.post_report(&mut report, &ext);
        for (k, v) in post_walk.scan_extensions {
            report.scan.extensions.insert(k, v);
        }
        Ok(report)
    }

    /// Runs one pass of the validation rules; `last` indicates the final reporting pass.
    fn run_checks(
        ctx: &ValidationContext,
        doc: &Document,
        model: &StructureModel,
        content: &[content_model::PageContent],
        hooks: &dyn ScanHooks,
        last: bool,
    ) -> IssueCollector {
        #[cfg(not(target_arch = "wasm32"))]
        macro_rules! timed {
            ($name:expr, $e:expr) => {{
                static TIMING: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
                let started = std::time::Instant::now();
                let result = $e;
                if *TIMING.get_or_init(|| std::env::var_os("PAVE_TIMING").is_some()) {
                    eprintln!("timing {} {:.2}s", $name, started.elapsed().as_secs_f64());
                }
                result
            }};
        }
        #[cfg(target_arch = "wasm32")]
        macro_rules! timed {
            ($name:expr, $e:expr) => {
                $e
            };
        }
        macro_rules! last_only {
            ($name:expr, $e:expr) => {
                if last {
                    let touches = model.touches();
                    timed!($name, $e);
                    debug_assert_eq!(
                        model.touches(),
                        touches,
                        "{} takes part in settling kid-list events",
                        $name
                    );
                }
            };
        }

        if crate::structure_model::kid_list_trace() {
            eprintln!("KIDLIST\tpass");
        }
        let mut collector = IssueCollector::new();
        collector.escaping = content
            .iter()
            .filter(|p| p.unparsable_escapes)
            .filter_map(|p| p.unparsable.clone())
            .collect();
        if let Some(message) = model.reparse_failure {
            collector.escaping.insert(message.into());
        }

        let policy = hooks.rule_policy();
        let meta_bad = hooks
            .is_metadata_undecodable(doc)
            .unwrap_or_else(|| crate::rules::catalog::metadata_undecodable(doc));
        if meta_bad {
            if policy.abort_on_undecodable_metadata {
                collector.terminate_generic(
                    "PDFParsable",
                    crate::structure_model::NULL_REFERENCE,
                    &["pdfua", "wcag"],
                );
            } else {
                collector.add_issue(
                    "PDFParsable-InvalidMetadataStream",
                    "Metadata stream whose data is no FlateDecode (zlib) data, as its /Filter says (ISO 32000-1, 7.4.4)",
                    "failed",
                    &["pdfua", "wcag"],
                    crate::models::Occurrence::document(),
                );
            }
        }

        timed!(
            "check_parsable",
            crate::rules::document::check_parsable(content, &mut collector)
        );
        timed!(
            "check_annotations_parsable",
            crate::rules::document::check_annotations_parsable(ctx, &mut collector)
        );
        if policy.report_extra_defects {
            timed!(
                "check_colour_operands",
                crate::rules::document::check_colour_operands(content, &mut collector)
            );
            timed!(
                "check_content_defects",
                crate::rules::document::check_content_defects(content, &mut collector)
            );
            timed!(
                "check_stream_defects",
                crate::rules::document::check_stream_defects(doc, content, &mut collector)
            );
        }
        timed!(
            "check_catalog_and_metadata",
            check_catalog_and_metadata(ctx, &mut collector)
        );
        timed!(
            "check_optional_content",
            crate::rules::document::check_optional_content(ctx, &mut collector)
        );
        timed!(
            "check_encryption",
            crate::rules::extra::check_encryption(doc, &mut collector)
        );
        last_only!(
            "check_file_specifications",
            crate::rules::extra::check_file_specifications(
                doc,
                ctx.catalog,
                &ctx.unparsable,
                policy,
                &mut collector
            )
        );
        timed!(
            "enumerate_structure",
            crate::rules::structure::enumerate_structure(
                model,
                ctx.struct_tree_root_id,
                content,
                &mut collector
            )
        );
        timed!(
            "check_structure_tree",
            check_structure_tree(ctx, model, &mut collector)
        );
        timed!("check_annotations", check_annotations(ctx, &mut collector));
        timed!(
            "check_form_fields",
            check_form_fields(ctx, model, &mut collector)
        );
        timed!(
            "check_parent_lookups",
            crate::rules::document::check_parent_lookups(ctx, content, &mut collector)
        );
        last_only!(
            "check_untagged_content",
            check_untagged_content(model, content, hooks, &mut collector)
        );
        last_only!(
            "check_fonts",
            check_fonts(doc, content, hooks, &mut collector)
        );
        timed!("check_tags", check_tags(model, &mut collector));
        timed!(
            "check_toci_destinations",
            crate::rules::toci::check_toci_destinations(
                model,
                ctx.catalog,
                content,
                &mut collector
            )
        );
        timed!(
            "check_notes",
            crate::rules::notes::check_notes(model, ctx.catalog, &mut collector)
        );
        timed!(
            "check_element_extras",
            crate::rules::extra::check_element_extras(model, &mut collector)
        );
        timed!(
            "check_contents_language",
            crate::rules::extra::check_contents_language(ctx, &mut collector)
        );
        timed!(
            "check_artifacted_body_paragraphs",
            crate::rules::artifacted::check_artifacted_body_paragraphs(
                model,
                content,
                &mut collector
            )
        );
        timed!(
            "check_artifacts_in_tagged_content",
            crate::rules::artifacted::check_artifacts_in_tagged_content(
                model,
                content,
                &mut collector
            )
        );
        timed!(
            "check_parent_tree",
            crate::rules::tags::check_parent_tree(ctx, model, content, &mut collector)
        );
        let document_lang = get_dict_entry(doc, ctx.catalog, b"Lang").and_then(get_str);
        timed!(
            "check_unicode_decoding",
            crate::rules::text::check_unicode_decoding(model, content, &mut collector)
        );
        last_only!(
            "check_text",
            check_text(model, content, document_lang.as_deref(), &mut collector)
        );
        timed!(
            "check_whitespace_tags",
            check_whitespace_tags(model, content, &mut collector)
        );
        timed!(
            "check_link_text",
            check_link_text(model, content, &mut collector)
        );
        timed!(
            "check_languages",
            check_languages(model, content, document_lang.is_some(), &mut collector)
        );
        last_only!(
            "check_contrast",
            hooks.check_contrast(doc, content, &mut collector)
        );
        timed!(
            "check_marked_content_position",
            check_marked_content_position(model, content, &mut collector)
        );
        timed!(
            "check_content_outside_page",
            check_content_outside_page(model, content, &mut collector)
        );
        timed!(
            "check_document",
            crate::rules::document::check_document(ctx, model, &mut collector)
        );
        timed!(
            "check_structure_parsable",
            crate::rules::document::check_structure_parsable(model, &mut collector)
        );
        timed!(
            "check_structure_kids",
            crate::rules::document::check_structure_kids(model, content, &mut collector)
        );
        if last {
            hooks.extra_checks(ctx, model, content, &mut collector);
        }
        collector
    }
}

/// Releases a parsed `lopdf::Document`, splitting large object tables across worker threads
/// on native targets so nested dictionaries, arrays, and streams deallocate in parallel.
fn drop_document(#[allow(unused_mut)] mut doc: Document) {
    #[cfg(not(target_arch = "wasm32"))]
    {
        if doc.objects.len() >= 8_192 {
            let threads = std::thread::available_parallelism()
                .map_or(1, usize::from)
                .min(8);
            if threads >= 2 {
                let mut objs: Vec<lopdf::Object> =
                    std::mem::take(&mut doc.objects).into_values().collect();
                let chunk = objs.len().div_ceil(threads);
                std::thread::scope(|scope| {
                    while !objs.is_empty() {
                        let split = objs.len().saturating_sub(chunk);
                        let tail = objs.split_off(split);
                        scope.spawn(move || drop(tail));
                    }
                    drop(doc);
                });
                return;
            }
        }
    }
    drop(doc);
}
