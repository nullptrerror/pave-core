// Copyright 2026 Matias Miranda Noriega (NullPtrError)
// SPDX-License-Identifier: MPL-2.0

#![doc = include_str!("../README.md")]
#![forbid(unsafe_code)]

pub mod cjk;
pub mod cmap;
mod code_ranges;
pub mod collector;
pub mod color;
pub mod content_model;
pub mod context;
pub mod encodings;
pub mod fasthash;
pub mod font_program;
pub mod font_values;
pub mod function;
mod function_words;
pub mod hooks;
pub mod icc;
pub mod issues;
pub mod language;
mod language_codes;
pub mod leaf_export;
pub mod leafcode;
mod letters;
pub mod models;
pub mod ordered;
pub mod packed;
pub mod page_budget;
pub mod pdf_utils;
pub mod render;
pub mod role_map;
pub mod rules;
pub mod scanner;
pub mod script;
pub mod standard_fonts;
mod standard_tables;
pub mod structure_model;
pub mod text;
pub mod walker;
pub mod wasm_memory;
pub mod wcag;

pub use hooks::{DefaultHooks, ScanHooks};
pub use models::*;
pub use scanner::Scanner;
