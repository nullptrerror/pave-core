// Copyright 2026 Matias Miranda Noriega (NullPtrError)
// SPDX-License-Identifier: MPL-2.0

use crate::collector::IssueCollector;
use crate::content_model;
use crate::context::ValidationContext;
use crate::hooks::{DefaultHooks, ScanHooks};
use crate::models::{DocumentInfo, ScanReport};
use crate::rules::{
    actions::check_actions,
    annotations::{check_annotations, check_form_fields_on_pages},
    artifacted::{check_artifacted_body_paragraphs, check_artifacts_in_tagged_content},
    blank_text::check_blank_text,
    catalog::{check_catalog_and_metadata, metadata_undecodable},
    contents::check_contents_tagging,
    decorative_text::check_decorative_text,
    document::{
        check_colour_operands, check_content_defects, check_damaged_objects, check_document,
        check_optional_content, check_stream_defects, check_stream_lengths, check_structure_kids,
    },
    extra::{
        check_contents_language, check_element_extras, check_encryption, check_file_specifications,
    },
    figure_background::check_figure_backgrounds,
    font_programs::check_other_letters,
    fonts::check_fonts,
    formulas::check_untagged_formulas,
    headings::check_heading_text,
    link_color::check_link_colors,
    lists::{check_list_numbering, check_list_tagging},
    media::check_media,
    notes::{check_combined_notes, check_notes, check_untagged_notes},
    other_script::{check_other_scripts_with, Languages},
    other_words::check_other_words_with,
    paragraphs::check_paragraphs,
    part_2::check_part_2,
    readable::{check_readable, Readable},
    reading_order::check_reading_order,
    running_headers::check_running_headers,
    scanned::check_scanned_pages,
    struck_text::check_struck_text,
    structure::{check_structure_tree, enumerate_structure},
    tags::{check_parent_tree, check_tags},
    text::{
        check_content_outside_page, check_languages, check_marked_content_position, check_text,
    },
    texts::texts,
    threads::check_threads,
    toci::check_toci_destinations,
    type_names::check_type_names,
    untagged::check_untagged_content,
    untagged_tables::check_table_tagging,
    web_addresses::check_web_addresses,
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

        #[cfg(not(target_arch = "wasm32"))]
        let (content, mut model, precomputed_doc) = {
            let cores = std::thread::available_parallelism().map_or(1, usize::from);
            let overlap_tree = cores >= 2
                && ctx.struct_tree_root.is_some()
                && (page_ids.len() >= 2 || doc.objects.len() >= 512);
            let overlap_doc = cores >= 2 && (page_ids.len() >= 2 || doc.objects.len() >= 512);
            if overlap_tree || overlap_doc {
                let real_parser = lopdf::real_parser();
                let wants_locations = hooks.wants_locations();
                std::thread::scope(|scope| {
                    let tree_handle = overlap_tree.then(|| {
                        scope.spawn(|| {
                            lopdf::set_real_parser(real_parser);
                            StructureModel::build_tree(
                                &doc,
                                ctx.struct_tree_root,
                                ctx.role_map.clone(),
                                &ctx.pages,
                                hooks,
                            )
                        })
                    });
                    let doc_handle = overlap_doc.then(|| {
                        scope.spawn(|| {
                            lopdf::set_real_parser(real_parser);
                            let bad_meta = metadata_undecodable(&doc);
                            let mut c = IssueCollector::with_locations(wants_locations);
                            check_stream_lengths(&doc, &mut c);
                            check_damaged_objects(&doc, &mut c);
                            check_catalog_and_metadata(&ctx, &mut c);
                            check_optional_content(&ctx, &mut c);
                            check_media(&ctx, &mut c);
                            check_encryption(&doc, &mut c);
                            check_file_specifications(&doc, ctx.catalog, &mut c);
                            (bad_meta, c)
                        })
                    });
                    let failing = content_model::lone_cr_streams(&doc, bytes);
                    phase("stream_scan");

                    let content = content_model::load_with_hooks(&doc, &page_ids, &failing, hooks);
                    phase("content_walk");

                    let model = match tree_handle {
                        Some(h) => h.join().expect("the structure tree build panicked"),
                        None => StructureModel::build_tree(
                            &doc,
                            ctx.struct_tree_root,
                            ctx.role_map.clone(),
                            &ctx.pages,
                            hooks,
                        ),
                    };
                    let precomputed_doc =
                        doc_handle.map(|h| h.join().expect("the doc-level checks panicked"));
                    (content, model, precomputed_doc)
                })
            } else {
                let failing = content_model::lone_cr_streams(&doc, bytes);
                phase("stream_scan");

                let content = content_model::load_with_hooks(&doc, &page_ids, &failing, hooks);
                phase("content_walk");

                let model = StructureModel::build_tree(
                    &doc,
                    ctx.struct_tree_root,
                    ctx.role_map.clone(),
                    &ctx.pages,
                    hooks,
                );
                (content, model, None)
            }
        };
        #[cfg(target_arch = "wasm32")]
        let (content, mut model, precomputed_doc): (
            Vec<content_model::PageContent>,
            StructureModel<'_>,
            Option<(bool, IssueCollector)>,
        ) = {
            let failing = content_model::lone_cr_streams(&doc, bytes);
            phase("stream_scan");

            let content = content_model::load_with_hooks(&doc, &page_ids, &failing, hooks);
            phase("content_walk");

            let model = StructureModel::build_tree(
                &doc,
                ctx.struct_tree_root,
                ctx.role_map.clone(),
                &ctx.pages,
                hooks,
            );
            (content, model, None)
        };
        model.locate(&content);
        phase("structure_model");

        let mut collector = Self::run_checks(&ctx, &model, &content, hooks, precomputed_doc);
        phase("run_checks");

        if collector.lists_locations() {
            collector.name_elements(&model);
        }
        phase("name_elements");

        drop(model);
        #[cfg(not(target_arch = "wasm32"))]
        drop_content_parallel(content);
        #[cfg(target_arch = "wasm32")]
        drop(content);
        phase("drop_content");
        if collector.lists_locations() && hooks.wants_image_previews() {
            collector.write_image_data(|image| crate::rules::untagged::jpeg(&doc, image));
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
        mut precomputed_doc: Option<(bool, IssueCollector)>,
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
        let list = hooks.wants_locations();
        let mut collector = IssueCollector::with_locations(list);
        let (bad_meta, mut precomputed_doc_col) = match precomputed_doc.take() {
            Some((bad_meta, col)) => (bad_meta, Some(col)),
            None => (metadata_undecodable(doc), None),
        };
        if bad_meta {
            collector.add_issue(
                "file-syntax/metadata-stream",
                "Metadata stream whose data is no FlateDecode (zlib) data, as its /Filter says (ISO 32000-1, 7.4.4)",
                "failed",
                &["pdfua"],
                crate::models::Occurrence::document(),
            );
        }
        let content_prefix = |c: &mut IssueCollector| {
            run!(c, check_colour_operands(content));
            run!(c, check_content_defects(content));
            run!(c, check_stream_defects(doc, content));
        };
        let doc_and_files = |c: &mut IssueCollector| {
            run!(c, check_stream_lengths(doc));
            run!(c, check_damaged_objects(doc));
            run!(c, check_catalog_and_metadata(ctx));
            run!(c, check_optional_content(ctx));
            run!(c, check_media(ctx));
            run!(c, check_encryption(doc));
            run!(c, check_file_specifications(doc, ctx.catalog));
        };

        let document_lang = crate::language::entry(doc, ctx.catalog);
        let document_has_lang = crate::language::is_declared(doc, ctx.catalog);
        let structure = |c: &mut IssueCollector| {
            run!(
                c,
                enumerate_structure(model, ctx.struct_tree_root_id, content)
            );
            run!(c, check_structure_tree(ctx, model, content));
            run!(c, check_annotations(ctx, model));
            run!(c, check_form_fields_on_pages(ctx, model, content));
            run!(c, check_actions(ctx));
            run!(c, check_untagged_content(model, content));
            run!(c, check_part_2(ctx, model));
        };
        let other_letters = std::sync::OnceLock::new();
        let fonts = |c: &mut IssueCollector| {
            run!(c, check_fonts(doc, content, ctx.part, &other_letters));
        };
        let elements_a_tags = |readable: &Readable, c: &mut IssueCollector| {
            run!(c, check_tags(model, content, readable, ctx.part));
            run!(c, check_figure_backgrounds(model, content));
            run!(c, check_list_numbering(model, content, ctx.part));
        };
        let elements_a_texts_lists =
            |readable: &Readable, texts: &crate::rules::texts::Texts, c: &mut IssueCollector| {
                run!(c, check_contents_tagging(texts));
                run!(c, check_table_tagging(model, content, texts));
                run!(c, check_list_tagging(model, content, readable, texts));
            };
        let elements_a_texts_headings =
            |texts: &crate::rules::texts::Texts, c: &mut IssueCollector| {
                run!(c, check_heading_text(ctx, model, content, texts));
            };
        let elements_a_texts =
            |readable: &Readable, texts: &crate::rules::texts::Texts, c: &mut IssueCollector| {
                elements_a_texts_lists(readable, texts, c);
                elements_a_texts_headings(texts, c);
            };
        let elements_a_rest = |readable: &Readable, c: &mut IssueCollector| {
            run!(c, check_type_names(model, content, ctx.part));
            run!(c, check_toci_destinations(model, ctx.catalog, content));
            run!(c, check_notes(ctx, model, readable));
            run!(c, check_combined_notes(model, content));
            run!(c, check_untagged_notes(model, content));
            run!(c, check_element_extras(model));
            run!(c, check_untagged_formulas(model, content));
            run!(c, check_contents_language(ctx, model));
        };
        let elements_a = |c: &mut IssueCollector, readable_c: &mut IssueCollector| {
            let readable = &Readable::new(model, content);
            elements_a_tags(readable, c);
            let texts = &texts(ctx, model, content);
            elements_a_texts(readable, texts, c);
            elements_a_rest(readable, c);
            run!(readable_c, check_readable(ctx, model, content, readable));
        };
        let elements_b_hdr = |c: &mut IssueCollector| {
            run!(c, check_artifacted_body_paragraphs(model, content));
            run!(c, check_running_headers(model, content, ctx.part));
        };
        let elements_b_order = |c: &mut IssueCollector| {
            run!(c, check_reading_order(ctx, model, content));
            run!(c, check_threads(ctx, model, content));
        };
        let elements_b_para = |c: &mut IssueCollector| {
            run!(c, check_paragraphs(ctx, model, content, ctx.part));
            run!(c, check_artifacts_in_tagged_content(model, content));
            run!(c, check_parent_tree(ctx, model, content));
        };
        let elements_b = |c: &mut IssueCollector| {
            elements_b_hdr(c);
            elements_b_order(c);
            elements_b_para(c);
        };
        let elements_text = |c: &mut IssueCollector| {
            run!(c, check_text(model, content, document_has_lang, ctx.part));
        };
        let elements_tail_a = |c: &mut IssueCollector| {
            run!(c, check_decorative_text(model, content));
            run!(c, check_struck_text(model, content));
            run!(c, check_blank_text(ctx, model, content));
            run!(c, check_web_addresses(ctx, model, content));
            run!(c, check_link_colors(ctx, model, content));
        };
        let elements_tail_b = |c: &mut IssueCollector| {
            run!(c, check_languages(model, content, document_has_lang));
            let mut languages = Languages::new(model, document_lang.as_deref());
            run!(c, check_other_scripts_with(content, &mut languages));
            run!(c, check_other_words_with(model, content, &mut languages));
        };
        let elements_tail = |c: &mut IssueCollector| {
            elements_tail_a(c);
            elements_tail_b(c);
        };
        let elements = |c: &mut IssueCollector| {
            let readable = &Readable::new(model, content);
            elements_a_tags(readable, c);
            let texts = &texts(ctx, model, content);
            elements_a_texts(readable, texts, c);
            elements_a_rest(readable, c);
            elements_b(c);
            elements_text(c);
            run!(c, check_readable(ctx, model, content, readable));
            elements_tail(c);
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
        let (parallel, split_model, split_text, split_heavy) = {
            let leaves: usize = content.iter().map(|p| p.leaves.len()).sum();
            let cores = std::thread::available_parallelism().map_or(1, usize::from);
            let parallel =
                (content.len() >= 2 || doc.objects.len() >= 1_024 || leaves >= 1_024) && cores >= 2;
            let split_model = parallel
                && cores >= 4
                && (content.len() >= 4 || model.elements.len() >= 512 || leaves >= 2_048);
            let split_text = split_model && cores >= 6;
            let split_heavy = split_text
                && cores >= 8
                && (content.len() >= 4 || model.elements.len() >= 768 || leaves >= 3_072);
            (parallel, split_model, split_text, split_heavy)
        };
        #[cfg(target_arch = "wasm32")]
        let (parallel, split_model, split_text, split_heavy) = (false, false, false, false);

        if split_heavy {
            let collected = |check: &dyn Fn(&mut IssueCollector)| {
                let mut collector = IssueCollector::with_locations(list);
                check(&mut collector);
                collector
            };
            let real_parser = lopdf::real_parser();
            let beside = |check: &dyn Fn(&mut IssueCollector)| {
                lopdf::set_real_parser(real_parser);
                collected(check)
            };
            let pre_doc = precomputed_doc_col.take();
            let sections = std::thread::scope(|scope| {
                let texts_handle = scope.spawn(|| {
                    lopdf::set_real_parser(real_parser);
                    texts(ctx, model, content)
                });
                let structure_and_io = scope.spawn(|| {
                    lopdf::set_real_parser(real_parser);
                    let col_content_prefix = collected(&content_prefix);
                    let col_doc = pre_doc.unwrap_or_else(|| collected(&doc_and_files));
                    (
                        col_content_prefix,
                        col_doc,
                        collected(&structure),
                        collected(&rest),
                    )
                });
                let fonts = scope.spawn(|| beside(&fonts));
                let contrast = scope.spawn(|| beside(&contrast));
                let elem_b_hdr = scope.spawn(|| beside(&elements_b_hdr));
                let elem_b_order = scope.spawn(|| beside(&elements_b_order));
                let elem_b_para = scope.spawn(|| beside(&elements_b_para));
                let elem_text = scope.spawn(|| beside(&elements_text));
                let elem_tail_a = scope.spawn(|| beside(&elements_tail_a));
                let elem_tail_b = scope.spawn(|| beside(&elements_tail_b));

                let readable = Readable::new(model, content);
                let (col_a_tags, col_a_texts, col_a_headings, col_a_rest, col_readable) =
                    std::thread::scope(|inner| {
                        let readable_ref = &readable;
                        let tags_handle = inner.spawn(|| {
                            lopdf::set_real_parser(real_parser);
                            let mut col_tags = IssueCollector::with_locations(list);
                            elements_a_tags(readable_ref, &mut col_tags);
                            col_tags
                        });
                        let rest_handle = inner.spawn(|| {
                            lopdf::set_real_parser(real_parser);
                            let mut col_rest = IssueCollector::with_locations(list);
                            let mut col_readable = IssueCollector::with_locations(list);
                            elements_a_rest(readable_ref, &mut col_rest);
                            run!(
                                &mut col_readable,
                                check_readable(ctx, model, content, readable_ref)
                            );
                            (col_rest, col_readable)
                        });
                        let texts = texts_handle.join().expect("the text blocks panicked");
                        let (col_texts, col_headings) = std::thread::scope(|tscope| {
                            let texts_ref = &texts;
                            let headings_handle = tscope.spawn(|| {
                                lopdf::set_real_parser(real_parser);
                                let mut col_headings = IssueCollector::with_locations(list);
                                elements_a_texts_headings(texts_ref, &mut col_headings);
                                col_headings
                            });
                            let mut col_texts = IssueCollector::with_locations(list);
                            elements_a_texts_lists(readable_ref, texts_ref, &mut col_texts);
                            let col_headings =
                                headings_handle.join().expect("the heading checks panicked");
                            (col_texts, col_headings)
                        });
                        let col_tags = tags_handle.join().expect("the tag checks panicked");
                        let (col_rest, col_readable) = rest_handle
                            .join()
                            .expect("the list/readable checks panicked");
                        (col_tags, col_texts, col_headings, col_rest, col_readable)
                    });

                let (col_content_prefix, col_doc, col_structure, col_rest) = structure_and_io
                    .join()
                    .expect("the structure checks panicked");
                let col_fonts = fonts.join().expect("the check of the fonts panicked");
                let col_b_hdr = elem_b_hdr
                    .join()
                    .expect("the running header checks panicked");
                let col_b_order = elem_b_order
                    .join()
                    .expect("the reading order checks panicked");
                let col_b_para = elem_b_para.join().expect("the paragraph checks panicked");
                let col_text = elem_text.join().expect("the text checks panicked");
                let col_tail_a = elem_tail_a.join().expect("the decorative checks panicked");
                let col_tail_b = elem_tail_b.join().expect("the language checks panicked");
                let col_contrast = contrast.join().expect("the check of the contrast panicked");
                [
                    col_content_prefix,
                    col_doc,
                    col_structure,
                    col_fonts,
                    col_a_tags,
                    col_a_texts,
                    col_a_headings,
                    col_a_rest,
                    col_b_hdr,
                    col_b_order,
                    col_b_para,
                    col_text,
                    col_readable,
                    col_tail_a,
                    col_tail_b,
                    col_contrast,
                    col_rest,
                ]
            });
            for section in sections {
                collector.merge_from(section);
            }
        } else if split_model {
            let collected = |check: &dyn Fn(&mut IssueCollector)| {
                let mut collector = IssueCollector::with_locations(list);
                check(&mut collector);
                collector
            };
            let real_parser = lopdf::real_parser();
            let beside = |check: &dyn Fn(&mut IssueCollector)| {
                lopdf::set_real_parser(real_parser);
                collected(check)
            };
            let pre_doc = precomputed_doc_col.take();
            let sections = std::thread::scope(|scope| {
                let structure_and_io = scope.spawn(|| {
                    lopdf::set_real_parser(real_parser);
                    let col_content_prefix = collected(&content_prefix);
                    let col_doc = pre_doc.unwrap_or_else(|| collected(&doc_and_files));
                    (
                        col_content_prefix,
                        col_doc,
                        collected(&structure),
                        collected(&rest),
                    )
                });
                let fonts = scope.spawn(|| beside(&fonts));
                let contrast = scope.spawn(|| beside(&contrast));
                let elem_b = scope.spawn(|| beside(&elements_b));
                let (elem_text_only, elem_tail_only, elem_c) = if split_text {
                    (
                        Some(scope.spawn(|| beside(&elements_text))),
                        Some(scope.spawn(|| beside(&elements_tail))),
                        None,
                    )
                } else {
                    (
                        None,
                        None,
                        Some(scope.spawn(|| {
                            lopdf::set_real_parser(real_parser);
                            (collected(&elements_text), collected(&elements_tail))
                        })),
                    )
                };
                let mut col_a = IssueCollector::with_locations(list);
                let mut col_readable = IssueCollector::with_locations(list);
                elements_a(&mut col_a, &mut col_readable);
                let (col_content_prefix, col_doc, col_structure, col_rest) = structure_and_io
                    .join()
                    .expect("the structure checks panicked");
                let col_fonts = fonts.join().expect("the check of the fonts panicked");
                let col_b = elem_b.join().expect("the layout checks panicked");
                let (col_text, col_tail) = match (elem_text_only, elem_tail_only, elem_c) {
                    (Some(t), Some(tail), _) => (
                        t.join().expect("the text checks panicked"),
                        tail.join().expect("the text tail checks panicked"),
                    ),
                    (_, _, Some(c)) => c.join().expect("the text checks panicked"),
                    _ => unreachable!(),
                };
                let col_contrast = contrast.join().expect("the check of the contrast panicked");
                [
                    col_content_prefix,
                    col_doc,
                    col_structure,
                    col_fonts,
                    col_a,
                    col_b,
                    col_text,
                    col_readable,
                    col_tail,
                    col_contrast,
                    col_rest,
                ]
            });
            for section in sections {
                collector.merge_from(section);
            }
        } else if parallel {
            let collected = |check: &dyn Fn(&mut IssueCollector)| {
                let mut collector = IssueCollector::with_locations(list);
                check(&mut collector);
                collector
            };
            let real_parser = lopdf::real_parser();
            let beside = |check: &dyn Fn(&mut IssueCollector)| {
                lopdf::set_real_parser(real_parser);
                collected(check)
            };
            let pre_doc = precomputed_doc_col.take();
            let sections = std::thread::scope(|scope| {
                let doc_handle = pre_doc
                    .is_none()
                    .then(|| scope.spawn(|| beside(&doc_and_files)));
                let fonts = scope.spawn(|| beside(&fonts));
                let contrast = scope.spawn(|| beside(&contrast));
                let (col_content_prefix, structure, elements, rest) = (
                    collected(&content_prefix),
                    collected(&structure),
                    collected(&elements),
                    collected(&rest),
                );
                let col_doc = match (pre_doc, doc_handle) {
                    (Some(c), _) => c,
                    (None, Some(h)) => h.join().expect("the doc-level checks panicked"),
                    (None, None) => unreachable!(),
                };
                [
                    col_content_prefix,
                    col_doc,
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
            content_prefix(&mut collector);
            if let Some(col_doc) = precomputed_doc_col.take() {
                collector.merge_from(col_doc);
            } else {
                doc_and_files(&mut collector);
            }
            structure(&mut collector);
            fonts(&mut collector);
            elements(&mut collector);
            contrast(&mut collector);
            rest(&mut collector);
        }
        let other_letters = other_letters.into_inner().unwrap_or_default();
        run!(
            &mut collector,
            check_other_letters(model, content, &other_letters)
        );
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
