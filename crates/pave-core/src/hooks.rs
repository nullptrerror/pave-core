// Copyright 2026 Matias Miranda Noriega (NullPtrError)
// SPDX-License-Identifier: MPL-2.0

//! Extension points for programs that embed the scanner: colour conversion, another contrast
//! check, additional checks, and additions to the report.

use crate::collector::IssueCollector;
use crate::content_model::PageContent;
use crate::context::ValidationContext;
use crate::models::{DocumentInfo, ScanReport};
use crate::structure_model::StructureModel;
use lopdf::{Document, Stream};
use std::collections::BTreeMap;
use std::sync::Arc;

/// A colour transform to sRGB.
pub trait ColorTransform: Send + Sync + std::fmt::Debug {
    /// The colour of 8-bit components, with 8 bits.
    fn eval8(&self, input: &[u8]) -> [u8; 3];

    /// The colour of components from 0 to 1. Rounds to 8 bits unless a transform can do better.
    fn eval(&self, input: &[f64]) -> [f64; 3] {
        let bytes: Vec<u8> = (input.iter())
            .map(|v| (*v as f32 * 255. + 0.5) as u8)
            .collect();
        self.eval8(&bytes).map(|v| f64::from(v) / 255.)
    }

    /// The work that one colour takes. A simple formula counts 1.
    fn cost(&self) -> u64 {
        1
    }
}

/// Colour transforms instead of the ones of `pave-core`, for [`ScanHooks::colors`].
pub trait ColorHooks: Send + Sync {
    /// The transform of an ICC profile that belongs to a space with 1, 3 or 4 components, instead
    /// of [`crate::icc`]. It is built once for each profile.
    fn icc_transform(
        &self,
        _doc: &Document,
        _profile: &Stream,
        _components: usize,
    ) -> Option<Arc<dyn ColorTransform>> {
        None
    }

    /// The transform of DeviceCMYK, also where it stands for another space.
    fn cmyk_transform(&self) -> Option<Arc<dyn ColorTransform>> {
        None
    }
}

/// Extension metadata captured on `IssueCollector` for `ScanHooks::post_report`.
#[derive(Default)]
pub struct CollectorExtensionData {
    pub extra: BTreeMap<String, serde_json::Value>,
}

/// Extensibility trait for customizing `Scanner` without adding non-standard logic to `pave-core`.
pub trait ScanHooks: Send + Sync {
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

    /// Own colour transforms. They apply to every colour that the contrast check compares: texts,
    /// paths, images, shadings, the cells of patterns, and soft masks. A program with an own
    /// [`Self::check_contrast`] finds them in the colours of the leaves, and has to apply them to
    /// everything else that it reads.
    fn colors(&self) -> Option<Arc<dyn ColorHooks>> {
        None
    }

    /// The contrast check (WCAG 2.2, 1.4.3 and 1.4.6).
    fn check_contrast(
        &self,
        doc: &Document,
        pages: &[PageContent],
        collector: &mut IssueCollector,
    ) {
        crate::rules::contrast::check_contrast(doc, pages, self.colors(), collector);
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

    /// Whether to list individual findings' locations and examples. Return false for a
    /// counts report, keeping the checks, groups, per-page totals and document totals.
    /// Counts reports have no image previews, regardless of `wants_image_previews`.
    fn wants_locations(&self) -> bool {
        true
    }

    /// Whether findings about pictures have the pictures as previews (`imageData`).
    fn wants_image_previews(&self) -> bool {
        true
    }

    /// Called after report assembly to attach extension fields to `report.scan.extensions`.
    fn post_report(&self, _report: &mut ScanReport, _ext: &CollectorExtensionData) {}
}

/// Default standards-compliant hooks (`PDF/UA-1`, `WCAG 2.x`, `ISO 32000-1`).
#[derive(Debug, Default, Clone, Copy)]
pub struct DefaultHooks;

impl ScanHooks for DefaultHooks {}
