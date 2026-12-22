// Copyright 2026 Matias Miranda Noriega (NullPtrError)
// SPDX-License-Identifier: MPL-2.0

//! Clean extension traits and policy structs for customizing PDF walking,
//! colour conversion, text decoding, and validation checks without coupling
//! `pave-core` to external validation harnesses or custom renderers.

use crate::collector::IssueCollector;
use crate::color::Space;
use crate::content_model::{Leaf, PageContent};
use crate::context::ValidationContext;
use crate::models::{Bounds, DocumentInfo, ScanReport};
use crate::structure_model::StructureModel;
use lopdf::{Dictionary, Document, Object, ObjectId, Stream};
use std::collections::{BTreeMap, HashMap};
use std::sync::Arc;

/// Expected PDF operand type in content-stream operator validation.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OperandKind {
    Number,
    Integer,
    Name,
    String,
    Array,
}

/// A colour transform evaluating 8-bit colour channel inputs into 8-bit sRGB.
pub trait ColorTransform: Send + Sync + std::fmt::Debug {
    fn eval8(&self, input: &[u8]) -> [u8; 3];
}

/// Custom composite-font CMap code splitter and CID mapper.
pub trait CustomCMap: Send + Sync {
    /// Splits `bytes` into `(code, byte_len)` pairs.
    fn split_codes(&self, bytes: &[u8]) -> Vec<(u32, usize)>;
    /// Maps a character code to its CID.
    fn cid(&self, code: u32, byte_len: usize) -> Option<u32>;
}

/// Content-stream walker behaviour knobs (all default to ISO 32000-1 standards).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct WalkerPolicy {
    /// Hide `sh` shadings inside optional content layers that are OFF (ISO 32000-1, 8.11).
    pub hide_shadings_in_off_oc: bool,
    /// Apply ExtGState line width, cap, join, miter limit, and dash entries (Table 58).
    pub apply_extgstate_line_state: bool,
    /// Apply active ExtGState soft mask even when an image has its own mask (11.6.5.2).
    pub apply_soft_mask_to_masked_images: bool,
    /// Use vertical writing metrics (`/W2`, `/DW2`) for WMode 1 fonts (9.7.4.3).
    pub vertical_writing: bool,
    /// Check inline-image bytes for trailing `EI` markers as a state violation.
    pub check_inline_ei_state: bool,
    /// Fail page walks on missing/non-stream XObjects or unreadable ExtGState streams/functions.
    pub strict_xobject_and_extgstate_errors: bool,
    /// Use strict ParentTree lookup via `ScanHooks::walker_parent_tree` instead of lenient reading.
    pub strict_parent_tree: bool,
    /// Quantize Separation/DeviceN tint inputs to 8-bit half-to-even before evaluation.
    pub quantize_tint_inputs: bool,
    /// Ignore `/FirstChar` and `/MissingWidth` on Standard-14 Type1 fonts (or fonts lacking
    /// `/FontDescriptor`) that explicitly supply `/Widths`. False follows ISO 32000-1 Table 111.
    pub legacy_standard14_widths: bool,
    /// Namespace key separating cached font/ParentTree readings across different policies.
    pub cache_namespace: u8,
}

impl Default for WalkerPolicy {
    fn default() -> Self {
        Self {
            hide_shadings_in_off_oc: true,
            apply_extgstate_line_state: true,
            apply_soft_mask_to_masked_images: true,
            vertical_writing: true,
            check_inline_ei_state: false,
            strict_xobject_and_extgstate_errors: false,
            strict_parent_tree: false,
            quantize_tint_inputs: false,
            legacy_standard14_widths: false,
            cache_namespace: 0,
        }
    }
}

/// Structure, metadata, and rule behaviour knobs (all default to ISO 14289-1 / ISO 32000-1).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RulePolicy {
    /// Use strict ParentTree lookups via `ScanHooks::parent_tree_lookup` rather than full enumeration.
    pub strict_parent_tree: bool,
    /// Stop reading a page's `/Annots` array on the first unparsable indirect object.
    pub stop_annotations_on_unparsable: bool,
    /// Truncate structure kid lists and settle check terminations when kid lists fail.
    pub abort_on_kid_list_errors: bool,
    /// Treat `Private` structure elements as opaque (do not visit descendants).
    pub opaque_private_elements: bool,
    /// Abort page/bounds walks on unindexed or unbounded object references.
    pub strict_objr_placement: bool,
    /// Abort checks when a structure parent has an unexpected `/Type` entry.
    pub strict_structure_types: bool,
    /// Abort checks on malformed `/C`, `/A`, or `/Placement` attributes.
    pub strict_attributes: bool,
    /// Abort marked-content checks when an owner ancestor has an invalid `/Type`.
    pub strict_ancestor_type_in_content: bool,
    /// Descend into stream dictionaries (e.g., Form XObjects) when checking file specs.
    pub walk_stream_dicts_for_fs: bool,
    /// Abort table header association checks on unknown `/Scope` values.
    pub strict_th_scope_abort: bool,
    /// Abort tag-use checks on out-of-bounds kid index lookups (`n == len`).
    pub strict_tag_use_index_bounds: bool,
    /// Require `/BBox` on `Figure` elements to be a 4-number rectangle (Table 343).
    pub require_four_number_bbox: bool,
    /// Validate direct `/Encoding` names on non-symbolic TrueType fonts (ISO 14289-1, 7.21.6).
    pub check_nonsymbolic_tt_encoding_name: bool,
    /// Test text/artifact/link geometry in stream-local space instead of placed page space.
    pub stream_local_geometry: bool,
    /// Require explicit numeric top coordinates in TOCI destinations.
    pub strict_toci_top: bool,
    /// Report composite strings that split into zero codes without `/ToUnicode` as unmappable.
    pub fail_empty_composite_without_tounicode: bool,
    /// Treat structure elements with no resolved page as blank in whitespace checks.
    pub blank_when_no_page: bool,
    /// Report leniently recovered PDF syntax/structure defects as explicit findings.
    pub report_extra_defects: bool,
    /// Report a wrong parent under two ids, and a wrong modification date twice.
    pub repeat_findings: bool,
    /// Find what a structure element belongs to by its `/P` entry, even if the tree lists the
    /// element somewhere else.
    pub follow_parent_entries: bool,
    /// Record structure-traversal fatal errors in collector extension data.
    pub record_structure_traversal_failure: bool,
    /// Terminate document-parsability and title checks when catalog `/Metadata` is undecodable.
    pub abort_on_undecodable_metadata: bool,
    /// Drop unparsable pages from rule analysis instead of analysing what was read.
    pub drop_unparsable_pages: bool,
    /// Skip predefined Adobe CJK CMap decoding when no `/ToUnicode` stream is present.
    pub disable_cjk_collection_fallback: bool,
}

impl Default for RulePolicy {
    fn default() -> Self {
        Self {
            strict_parent_tree: false,
            stop_annotations_on_unparsable: false,
            abort_on_kid_list_errors: false,
            opaque_private_elements: false,
            strict_objr_placement: false,
            strict_structure_types: false,
            strict_attributes: false,
            strict_ancestor_type_in_content: false,
            walk_stream_dicts_for_fs: true,
            strict_th_scope_abort: false,
            strict_tag_use_index_bounds: false,
            require_four_number_bbox: true,
            check_nonsymbolic_tt_encoding_name: true,
            stream_local_geometry: false,
            strict_toci_top: false,
            fail_empty_composite_without_tounicode: false,
            blank_when_no_page: false,
            report_extra_defects: true,
            repeat_findings: false,
            follow_parent_entries: false,
            record_structure_traversal_failure: false,
            abort_on_undecodable_metadata: false,
            drop_unparsable_pages: false,
            disable_cjk_collection_fallback: false,
        }
    }
}

/// Optional parser findings produced before content walking.
#[derive(Default)]
pub struct PreScanData {
    /// Indirect objects rejected by an external parser, mapped to their diagnostic message.
    pub unparsable_objects: HashMap<ObjectId, String>,
    /// Content/Form streams rejected by an external parser, mapped to their diagnostic message.
    pub failing_streams: HashMap<ObjectId, String>,
}

/// Optional document-level results produced after content walking.
#[derive(Default)]
pub struct PostWalkData {
    /// Pages whose subsequent content re-parse fails with a static diagnostic message.
    pub reparse_failures: Vec<(u32, &'static str)>,
    /// Extra JSON fields merged into `ScanInfo::extensions`.
    pub scan_extensions: BTreeMap<String, serde_json::Value>,
}

/// Extension metadata captured on `IssueCollector` for `ScanHooks::post_report`.
#[derive(Default)]
pub struct CollectorExtensionData {
    pub structure_failure: Option<&'static str>,
    pub extra: BTreeMap<String, serde_json::Value>,
}

/// Extensibility trait for customizing `Scanner` without adding non-standard logic to `pave-core`.
pub trait ScanHooks: Send + Sync {
    fn walker_policy(&self) -> WalkerPolicy {
        WalkerPolicy::default()
    }

    fn rule_policy(&self) -> RulePolicy {
        RulePolicy::default()
    }

    /// Clears any per-thread caches maintained by this hook implementation at scan start.
    fn clear_caches(&self) {}

    /// Called when `lopdf::Document::load_mem` fails; return `Some(report)` to emit a structured
    /// diagnostic report instead of an `Err`.
    fn on_load_error(
        &self,
        _bytes: &[u8],
        _error: &str,
        _doc_info: DocumentInfo,
    ) -> Option<ScanReport> {
        None
    }

    /// Runs before content walking to supply optional per-object or per-stream parser rejections.
    fn pre_scan(&self, _bytes: &[u8], _doc: &Document, _pages: &[ObjectId]) -> PreScanData {
        PreScanData::default()
    }

    /// Runs after content walking and before structure-model construction.
    fn post_walk(
        &self,
        _bytes: &[u8],
        _doc: &Document,
        _ctx: &ValidationContext,
        _content: &[PageContent],
        _failing: &HashMap<ObjectId, String>,
    ) -> PostWalkData {
        PostWalkData::default()
    }

    /// Optional ICC profile transform builder for ICCBased colour spaces.
    fn build_icc_transform(
        &self,
        _doc: &Document,
        _stream: &Stream,
        _components: i64,
    ) -> Option<Arc<dyn ColorTransform>> {
        None
    }

    /// Optional CalRGB colour transform builder.
    fn build_cal_rgb_transform(
        &self,
        _white: [f64; 3],
        _gamma: [f64; 3],
        _matrix: [f64; 9],
    ) -> Option<Arc<dyn ColorTransform>> {
        None
    }

    /// Optional Lab colour transform builder.
    fn lab_transform(&self) -> Option<Arc<dyn ColorTransform>> {
        None
    }

    /// Optional DeviceCMYK to sRGB override.
    fn convert_cmyk(&self, _c: f64, _m: f64, _y: f64, _k: f64) -> Option<[f64; 3]> {
        None
    }

    /// Optional alternate colour evaluation recorded on leaves (`fillColorAlt`/`strokeColorAlt`).
    fn convert_alt_color(
        &self,
        _doc: &Document,
        _space: &Space,
        _components: &[f64],
    ) -> Option<[f64; 3]> {
        None
    }

    /// Optional opaque alpha-quantization tag for a colour space named by `cs`/`CS`.
    fn color_alpha_tag_resource(
        &self,
        _doc: &Document,
        _resources: &Dictionary,
        _name: &[u8],
    ) -> u8 {
        0
    }

    /// Optional opaque alpha-quantization tag for a named device colour space.
    fn color_alpha_tag_device(&self, _name: &[u8]) -> u8 {
        0
    }

    /// Optional quantized alpha byte for a colour space tag and constant alpha (`0.0..=1.0`).
    fn encode_alpha_byte(&self, _tag: u8, _alpha: f64) -> Option<u8> {
        None
    }

    /// Optional custom type label formatted in operator operand-type violation messages.
    fn operand_type_name(&self, _kind: OperandKind) -> Option<&'static str> {
        None
    }

    /// Optional custom predefined CMap splitter for composite fonts.
    fn custom_cmap(&self, _encoding_name: &str) -> Option<&'static dyn CustomCMap> {
        None
    }

    /// Optional custom standard-14 AFM width table builder.
    fn custom_standard_widths(
        &self,
        _doc: &Document,
        _font: &Dictionary,
        _std_index: usize,
    ) -> Option<Result<Vec<f64>, String>> {
        None
    }

    /// Optional inline-image early-end detector (`Some((byte_end, stops_stream))`).
    fn custom_inline_image_end(&self, _data: &[u8]) -> Option<(usize, bool)> {
        None
    }

    /// Optional ExtGState function-entry validator (returns failing key name, e.g. `"BG"`).
    fn check_extgstate_function(&self, _doc: &Document, _gs: &Dictionary) -> Option<&'static str> {
        None
    }

    /// Optional ParentTree fallback reader for the content walker when `strict_parent_tree` is set.
    fn walker_parent_tree(
        &self,
        _doc: &Document,
        _parent_tree: &Object,
    ) -> Option<HashMap<i64, Object>> {
        None
    }

    /// Optional strict ParentTree lookup for `ValidationContext::parent_tree_get` when
    /// `RulePolicy::strict_parent_tree` is enabled.
    fn parent_tree_lookup<'a>(
        &self,
        _doc: &'a Document,
        _root: &'a Dictionary,
        _key: i64,
    ) -> Result<Option<&'a Object>, String> {
        Ok(None)
    }

    /// Optional 256-entry simple-font Unicode encoding table override.
    fn simple_encoding_table(&self, _name: &str) -> Option<&'static [Option<&'static str>; 256]> {
        None
    }

    /// Optional `/Differences` glyph-name Unicode resolver override.
    fn decode_glyph_name(&self, _name: &str, _dingbats: bool) -> Option<Option<String>> {
        None
    }

    /// Optional error message when decoding a font's text throws under a stricter reader.
    fn text_decoding_throws(&self, _doc: &Document, _font_ref: &str) -> Option<&'static str> {
        None
    }

    /// Optional font-embedded override (`Some(Ok(bool))` or `Some(Err(()))` to skip).
    fn check_font_embedded(&self, _doc: &Document, _font: &Dictionary) -> Option<Result<bool, ()>> {
        None
    }

    /// Optional catalog `/Metadata` stream readability override (`Some(true)` means undecodable).
    fn is_metadata_undecodable(&self, _doc: &Document) -> Option<bool> {
        None
    }

    /// Optional bounds override for untagged paths inside Form XObjects.
    fn untagged_path_bounds(&self, _leaf: &Leaf) -> Option<Bounds> {
        None
    }

    /// Pluggable contrast check (defaults to PAVE's clean-room WCAG 2.1/2.2 contrast rule).
    fn check_contrast(
        &self,
        doc: &Document,
        pages: &[PageContent],
        collector: &mut IssueCollector,
    ) {
        crate::rules::contrast::check_contrast(doc, pages, collector);
    }

    /// Additional custom validation checks run at the end of a scan.
    fn extra_checks(
        &self,
        _ctx: &ValidationContext,
        _model: &StructureModel,
        _pages: &[PageContent],
        _collector: &mut IssueCollector,
    ) {
    }

    /// Whether the content walker should retain user-space path operator lists
    /// (`rasterPath`), unflattened stroke curves (`strokeCurves`), and user-space fill
    /// polygons (`fillShape`) on path leaves for custom external renderers.
    /// Defaults to `true` for external hooks; `DefaultHooks` returns `false` because
    /// `pave-core`'s built-in WCAG contrast renderer operates directly on flattened
    /// `subpaths` and `strokeSubpaths`.
    fn retain_path_details(&self) -> bool {
        true
    }

    /// Called after report assembly to attach extension fields to `report.scan.extensions`.
    fn post_report(&self, _report: &mut ScanReport, _ext: &CollectorExtensionData) {}
}

/// Default standards-compliant hooks (`PDF/UA-1`, `WCAG 2.x`, `ISO 32000-1`).
#[derive(Debug, Default, Clone, Copy)]
pub struct DefaultHooks;

impl ScanHooks for DefaultHooks {
    fn retain_path_details(&self) -> bool {
        false
    }
}
