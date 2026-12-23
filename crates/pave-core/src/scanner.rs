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
    artifacted::{check_artifacted_body_paragraphs, check_artifacts_in_tagged_content},
    catalog::{check_catalog_and_metadata, metadata_undecodable},
    document::{
        check_colour_operands, check_content_defects, check_damaged_objects, check_document,
        check_optional_content, check_stream_defects, check_stream_lengths, check_structure_kids,
    },
    extra::{
        check_contents_language, check_element_extras, check_encryption, check_file_specifications,
    },
    fonts::check_fonts,
    headings::check_heading_text,
    lists::{check_list_numbering, check_list_tagging},
    media::check_media_clips,
    notes::check_notes,
    part_2::check_part_2,
    readable::{check_readable, Readable},
    scanned::check_scanned_pages,
    structure::{check_structure_tree, enumerate_structure},
    tags::{check_parent_tree, check_tags},
    text::{
        check_content_outside_page, check_languages, check_link_text,
        check_marked_content_position, check_text,
    },
    toci::check_toci_destinations,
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

    /// Scans a PDF document in memory with the extensions of `hooks`.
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
                return Err(format!("The file cannot be read as a PDF: {e}"));
            }
        };

        let ctx = ValidationContext::new_with_hooks(&doc, hooks)?;
        let page_count = ctx.pages.len();
        let page_ids: Vec<_> = ctx.pages.values().copied().collect();
        phase("load");

        let failing = content_model::lone_cr_streams(&doc, bytes);
        phase("stream_scan");

        let content = content_model::load_with_hooks(&doc, &page_ids, &failing, hooks);
        phase("content_walk");

        let model = StructureModel::new_with_hooks(
            &doc,
            ctx.struct_tree_root,
            ctx.role_map.clone(),
            &ctx.pages,
            &content,
            hooks,
        );
        phase("structure_model");

        let mut collector = Self::run_checks(&ctx, &model, &content, hooks);
        phase("run_checks");

        #[cfg(not(target_arch = "wasm32"))]
        {
            let overlap_drop = collector.has_pending_images()
                && (content.len() >= 2
                    || content.iter().map(|p| p.leaves.len()).sum::<usize>() >= 2_048)
                && std::thread::available_parallelism().map_or(1, usize::from) >= 2;
            if overlap_drop {
                std::thread::scope(|scope| {
                    let drop_handle = scope.spawn(move || {
                        drop(model);
                        drop_content_parallel(content);
                    });
                    collector
                        .write_image_data(|image| crate::rules::untagged::image_data(&doc, image));
                    phase("write_image_data");
                    let _ = drop_handle.join();
                });
                phase("drop_content");
            } else {
                drop(model);
                drop_content_parallel(content);
                phase("drop_content");
                collector.write_image_data(|image| crate::rules::untagged::image_data(&doc, image));
                phase("write_image_data");
            }
        }
        #[cfg(target_arch = "wasm32")]
        {
            drop(model);
            drop(content);
            phase("drop_content");
            collector.write_image_data(|image| crate::rules::untagged::image_data(&doc, image));
            phase("write_image_data");
        }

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

        collector.part = ctx.part;
        drop_document(doc);
        phase("drop_doc");
        let (mut report, ext) = collector.into_report_with_ext(doc_info, duration);
        hooks.post_report(&mut report, &ext);
        Ok(report)
    }

    /// Runs the checks. The report lists findings in the order of the checks here, whichever
    /// thread a check runs on.
    fn run_checks(
        ctx: &ValidationContext,
        model: &StructureModel,
        content: &[content_model::PageContent],
        hooks: &dyn ScanHooks,
    ) -> IssueCollector {
        #[cfg(not(target_arch = "wasm32"))]
        macro_rules! run {
            ($collector:expr, $check:ident($($argument:expr),*)) => {{
                static TIMING: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
                let started = std::time::Instant::now();
                $check($($argument,)* $collector);
                if *TIMING.get_or_init(|| std::env::var_os("PAVE_TIMING").is_some()) {
                    let seconds = started.elapsed().as_secs_f64();
                    eprintln!("timing {} {seconds:.2}s", stringify!($check));
                }
            }};
        }
        #[cfg(target_arch = "wasm32")]
        macro_rules! run {
            ($collector:expr, $check:ident($($argument:expr),*)) => {
                $check($($argument,)* $collector)
            };
        }

        let doc = ctx.doc;
        let mut collector = IssueCollector::new();
        if metadata_undecodable(doc) {
            collector.add_issue(
                "file-syntax/metadata-stream",
                "Metadata stream whose data is no FlateDecode (zlib) data, as its /Filter says (ISO 32000-1, 7.4.4)",
                "failed",
                &["pdfua"],
                crate::models::Occurrence::document(),
            );
        }
        run!(&mut collector, check_colour_operands(content));
        run!(&mut collector, check_content_defects(content));
        run!(&mut collector, check_stream_defects(doc, content));
        run!(&mut collector, check_stream_lengths(doc));
        run!(&mut collector, check_damaged_objects(doc));
        run!(&mut collector, check_catalog_and_metadata(ctx));
        run!(&mut collector, check_optional_content(ctx));
        run!(&mut collector, check_media_clips(ctx));
        run!(&mut collector, check_encryption(doc));

        let document_lang = get_dict_entry(doc, ctx.catalog, b"Lang").and_then(get_str);
        let files = |c: &mut IssueCollector| {
            run!(c, check_file_specifications(doc, ctx.catalog));
        };
        let structure = |c: &mut IssueCollector| {
            run!(
                c,
                enumerate_structure(model, ctx.struct_tree_root_id, content)
            );
            run!(c, check_structure_tree(ctx, model));
            run!(c, check_annotations(ctx, model));
            run!(c, check_form_fields(ctx, model));
            run!(c, check_untagged_content(model, content));
            run!(c, check_part_2(ctx, model));
        };
        let fonts = |c: &mut IssueCollector| {
            run!(c, check_fonts(doc, content, ctx.part));
        };
        let elements = |c: &mut IssueCollector| {
            let readable = &Readable::new(model, content);
            run!(c, check_tags(model, readable, ctx.part));
            run!(c, check_list_numbering(model, content, ctx.part));
            run!(c, check_list_tagging(model, content));
            run!(c, check_heading_text(model, content));
            run!(c, check_toci_destinations(model, ctx.catalog, content));
            run!(c, check_notes(model, ctx.catalog));
            run!(c, check_element_extras(model));
            run!(c, check_contents_language(ctx, model));
            run!(c, check_artifacted_body_paragraphs(model, content));
            run!(c, check_artifacts_in_tagged_content(model, content));
            run!(c, check_parent_tree(ctx, model, content));
            run!(c, check_text(model, content, document_lang.as_deref()));
            run!(c, check_readable(ctx, model, content, readable));
            run!(c, check_link_text(model, content));
            run!(c, check_languages(model, content, document_lang.is_some()));
        };
        let check_contrast = |doc, content, c: &mut IssueCollector| {
            hooks.check_contrast(doc, content, c);
        };
        let contrast = |c: &mut IssueCollector| {
            run!(c, check_contrast(doc, content));
        };
        let rest = |c: &mut IssueCollector| {
            run!(c, check_marked_content_position(model, content));
            run!(c, check_content_outside_page(content));
            run!(c, check_scanned_pages(doc, content));
            run!(c, check_document(ctx, model));
            run!(c, check_structure_kids(model, content));
        };

        #[cfg(not(target_arch = "wasm32"))]
        let parallel = (content.len() >= 2
            || doc.objects.len() >= 1_024
            || content.iter().map(|p| p.leaves.len()).sum::<usize>() >= 1_024)
            && std::thread::available_parallelism().map_or(1, usize::from) >= 2;
        #[cfg(target_arch = "wasm32")]
        let parallel = false;

        if parallel {
            // The structure model keeps what it looked up and belongs to this thread. The checks
            // that do not need it run beside the others.
            fn collected(check: impl FnOnce(&mut IssueCollector)) -> IssueCollector {
                let mut collector = IssueCollector::new();
                check(&mut collector);
                collector
            }
            let real_parser = lopdf::real_parser();
            let beside = |check: &dyn Fn(&mut IssueCollector)| {
                lopdf::set_real_parser(real_parser);
                collected(check)
            };
            let sections = std::thread::scope(|scope| {
                let files = scope.spawn(|| beside(&files));
                let fonts = scope.spawn(|| beside(&fonts));
                let contrast = scope.spawn(|| beside(&contrast));
                let (structure, elements, rest) =
                    (collected(structure), collected(elements), collected(rest));
                [
                    files.join().expect("the check of the files panicked"),
                    structure,
                    fonts.join().expect("the check of the fonts panicked"),
                    elements,
                    contrast.join().expect("the check of the contrast panicked"),
                    rest,
                ]
            });
            for section in sections {
                collector.merge_from(section);
            }
        } else {
            files(&mut collector);
            structure(&mut collector);
            fonts(&mut collector);
            elements(&mut collector);
            contrast(&mut collector);
            rest(&mut collector);
        }
        hooks.extra_checks(ctx, model, content, &mut collector);
        collector
    }
}

/// Releases parsed multi-page content in parallel across a bounded worker pool.
/// Single-page documents are dropped on the calling thread to avoid cross-core atomic
/// contention on shared `Arc` page pools and font/mark tables.
#[cfg(not(target_arch = "wasm32"))]
fn drop_content_parallel(mut content: Vec<content_model::PageContent>) {
    if content.len() < 4 {
        drop(content);
        return;
    }
    let total_leaves: usize = content.iter().map(|p| p.leaves.len()).sum();
    if total_leaves < 16_384 {
        drop(content);
        return;
    }
    let threads = std::thread::available_parallelism()
        .map_or(1, usize::from)
        .min(4)
        .min(content.len());
    if threads < 2 {
        drop(content);
        return;
    }
    let chunk = content.len().div_ceil(threads);
    std::thread::scope(|scope| {
        while !content.is_empty() {
            let split = content.len().saturating_sub(chunk);
            let tail = content.split_off(split);
            scope.spawn(move || drop(tail));
        }
    });
}

/// Releases a parsed `lopdf::Document`, splitting large object tables across a bounded
/// worker pool on native targets while limiting allocator lock contention.
fn drop_document(#[allow(unused_mut)] mut doc: Document) {
    #[cfg(not(target_arch = "wasm32"))]
    {
        if doc.objects.len() >= 8_192 {
            let threads = std::thread::available_parallelism()
                .map_or(1, usize::from)
                .min(4);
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
