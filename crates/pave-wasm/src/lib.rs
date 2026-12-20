// Copyright 2026 Matias Miranda Noriega (NullPtrError)
// SPDX-License-Identifier: MPL-2.0

#![forbid(unsafe_code)]

use pave_core::leaf_export;
use pave_core::Scanner;
use wasm_bindgen::prelude::*;

#[wasm_bindgen(start)]
pub fn init() {
    console_error_panic_hook::set_once();
}

/// Scans raw PDF bytes and returns the accessibility report as pretty-printed JSON.
#[wasm_bindgen]
pub fn scan_pdf_json(pdf_bytes: &[u8], file_name: Option<String>) -> Result<String, JsValue> {
    let name = file_name.unwrap_or_else(|| "document.pdf".to_string());
    let report =
        Scanner::scan_bytes(pdf_bytes, &name, None).map_err(|err| JsValue::from_str(&err))?;

    serde_json::to_string_pretty(&report)
        .map_err(|err| JsValue::from_str(&format!("Serialization error: {err}")))
}

/// Scans raw PDF bytes and returns the accessibility report as a plain JavaScript object.
#[wasm_bindgen]
pub fn scan_pdf(pdf_bytes: &[u8], file_name: Option<String>) -> Result<JsValue, JsValue> {
    use serde::Serialize;
    let name = file_name.unwrap_or_else(|| "document.pdf".to_string());
    let report =
        Scanner::scan_bytes(pdf_bytes, &name, None).map_err(|err| JsValue::from_str(&err))?;

    report
        .serialize(&serde_wasm_bindgen::Serializer::json_compatible())
        .map_err(|err| JsValue::from_str(&format!("Wasm serialization error: {err}")))
}

/// Extracts compact geometric/typographic page leaves as JSON.
/// Pass `page_index` (0-indexed) to inspect one page, or `max_pages` to cap stratified pages.
#[wasm_bindgen]
pub fn extract_page_leaves_json(
    pdf_bytes: &[u8],
    page_index: Option<u32>,
    max_pages: Option<u32>,
) -> Result<String, JsValue> {
    let single = page_index.map(|p| [p as usize]);
    let doc = leaf_export::extract_page_leaves(
        pdf_bytes,
        max_pages.map(|m| m as usize),
        single.as_ref().map(|s| s.as_slice()),
    )
    .map_err(|err| JsValue::from_str(&err))?;

    serde_json::to_string(&doc)
        .map_err(|err| JsValue::from_str(&format!("Serialization error: {err}")))
}

/// Extracts compact geometric/typographic page leaves as a plain JavaScript object.
/// Pass `page_index` (0-indexed) to inspect one page, or `max_pages` to cap stratified pages.
#[wasm_bindgen]
pub fn extract_page_leaves(
    pdf_bytes: &[u8],
    page_index: Option<u32>,
    max_pages: Option<u32>,
) -> Result<JsValue, JsValue> {
    use serde::Serialize;
    let single = page_index.map(|p| [p as usize]);
    let doc = leaf_export::extract_page_leaves(
        pdf_bytes,
        max_pages.map(|m| m as usize),
        single.as_ref().map(|s| s.as_slice()),
    )
    .map_err(|err| JsValue::from_str(&err))?;

    doc.serialize(&serde_wasm_bindgen::Serializer::json_compatible())
        .map_err(|err| JsValue::from_str(&format!("Wasm serialization error: {err}")))
}
