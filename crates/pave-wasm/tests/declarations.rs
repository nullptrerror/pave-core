// Copyright 2026 Matias Miranda Noriega (NullPtrError)
// SPDX-License-Identifier: MPL-2.0

//! The TypeScript declarations in `src/report.d.ts` say what the results really hold.

use pave_core::leaf_export::{PageLeaf, PageLeaves, PageLeavesDocument};
use pave_core::models::*;
use pave_core::wcag::Coverage;
use pave_core::Scanner;
use serde_json::{json, Value};
use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

const DECLARATIONS: &str = include_str!("../src/report.d.ts");

struct Field {
    is_optional: bool,
    kind: String,
}

/// The fields of each interface, by its name. This reads no more of TypeScript than the
/// declarations use: a field with its type on each line.
fn interfaces() -> BTreeMap<String, BTreeMap<String, Field>> {
    let mut all: BTreeMap<String, BTreeMap<String, Field>> = BTreeMap::new();
    let mut current = None;
    let mut is_comment = false;
    for line in DECLARATIONS.lines().map(str::trim) {
        is_comment |= line.starts_with("/**");
        if is_comment || line.is_empty() {
            is_comment &= !line.ends_with("*/");
        } else if let Some(head) = line.strip_prefix("export interface ") {
            let words: Vec<&str> = head.split(' ').collect();
            let fields = match words[..] {
                [_, "{"] => BTreeMap::new(),
                [_, "extends", base, "{"] => {
                    let fields = all[base].iter().map(|(name, field)| {
                        let kind = field.kind.clone();
                        let is_optional = field.is_optional;
                        (name.clone(), Field { is_optional, kind })
                    });
                    fields.collect()
                }
                _ => panic!("cannot read {line}"),
            };
            all.insert(words[0].to_string(), fields);
            current = Some(words[0].to_string());
        } else if line == "}" {
            current = None;
        } else {
            let field = line
                .strip_suffix(';')
                .and_then(|line| line.split_once(": "));
            let (name, kind) = field.unwrap_or_else(|| panic!("cannot read {line}"));
            let field = Field {
                is_optional: name.ends_with('?'),
                kind: kind.to_string(),
            };
            let interface = current.as_ref().and_then(|name| all.get_mut(name));
            let fields = interface.expect("a field is in an interface");
            fields.insert(name.trim_end_matches('?').to_string(), field);
        }
    }
    all
}

/// Splits `text` at each `sign` that is not in brackets.
fn split(text: &str, sign: char) -> Vec<&str> {
    let mut depth = 0;
    let parts = text.split(move |c: char| {
        match c {
            '(' | '[' | '<' => depth += 1,
            ')' | ']' | '>' => depth -= 1,
            _ => {}
        }
        depth == 0 && c == sign
    });
    parts.map(str::trim).collect()
}

/// Where values do not have the declared type.
struct Check {
    interfaces: BTreeMap<String, BTreeMap<String, Field>>,
    /// The optional fields that a value had, as `Interface.field`.
    seen: BTreeSet<String>,
    problems: BTreeSet<String>,
}

impl Check {
    fn new() -> Self {
        Self {
            interfaces: interfaces(),
            seen: BTreeSet::new(),
            problems: BTreeSet::new(),
        }
    }

    /// Whether `value` has the type `kind`. Fields that are wrong are listed as problems.
    fn is_a(&mut self, kind: &str, value: &Value) -> bool {
        let kinds = split(kind, '|');
        if kinds.len() > 1 {
            return kinds.iter().any(|kind| self.is_a(kind, value));
        }
        if let Some(item) = kind.strip_suffix("[]") {
            let item = item.trim_start_matches('(').trim_end_matches(')');
            let items = value.as_array();
            return items.is_some_and(|all| all.iter().all(|value| self.is_a(item, value)));
        }
        if let Some(items) = kind.strip_prefix('[').and_then(|k| k.strip_suffix(']')) {
            let (kinds, values) = (split(items, ','), value.as_array());
            return values.is_some_and(|values| {
                let mut pairs = kinds.iter().zip(values);
                kinds.len() == values.len() && pairs.all(|(kind, value)| self.is_a(kind, value))
            });
        }
        let record = kind.strip_prefix("Record<string, ");
        if let Some(item) = record.and_then(|kind| kind.strip_suffix('>')) {
            let entries = value.as_object();
            return entries.is_some_and(|all| all.values().all(|value| self.is_a(item, value)));
        }
        match kind {
            "string" => value.is_string(),
            "number" => value.is_number(),
            "boolean" => value.is_boolean(),
            _ if kind.starts_with('\'') => value.as_str() == Some(kind.trim_matches('\'')),
            _ if kind.starts_with(|c: char| c.is_ascii_digit()) => {
                value.as_f64() == kind.parse().ok()
            }
            _ => self.has_fields(kind, value),
        }
    }

    fn has_fields(&mut self, name: &str, value: &Value) -> bool {
        let Some(object) = value.as_object() else {
            return false;
        };
        let fields = self.interfaces.get(name);
        let fields = fields.unwrap_or_else(|| panic!("{name} is not declared"));
        let fields = fields
            .iter()
            .map(|(name, f)| (name.clone(), f.is_optional, f.kind.clone()));
        let fields: Vec<_> = fields.collect();
        for key in object.keys() {
            if !fields.iter().any(|(field, ..)| field == key) {
                self.problems
                    .insert(format!("{name}.{key} is not declared"));
            }
        }
        for (field, is_optional, kind) in fields {
            match object.get(&field) {
                Some(value) => {
                    if !self.is_a(&kind, value) {
                        self.problems
                            .insert(format!("{name}.{field} is {value}, not {kind}"));
                    }
                    if is_optional {
                        self.seen.insert(format!("{name}.{field}"));
                    }
                }
                None if is_optional => {}
                None => {
                    self.problems.insert(format!("{name}.{field} is missing"));
                }
            }
        }
        true
    }

    fn optional_fields(&self) -> BTreeSet<String> {
        let all = self.interfaces.iter().flat_map(|(name, fields)| {
            let optional = fields.iter().filter(|(_, field)| field.is_optional);
            optional.map(move |(field, _)| format!("{name}.{field}"))
        });
        all.collect()
    }
}

/// A report with every field that the model has. No field may be left to a default here, so that
/// this does not compile without a new one.
fn full_report() -> ScanReport {
    let counts = SummaryCounts {
        passed: 1,
        warned: 1,
        failed: 1,
        not_checked: 1,
    };
    let summary = |is_wcag: bool| StandardSummary {
        status: "failed".to_string(),
        version: is_wcag.then(|| "2.2".to_string()),
        level: is_wcag.then(|| "AA".to_string()),
        counts: counts.clone(),
        coverage: is_wcag.then(|| Coverage {
            partly_checked: vec!["1.1.1".to_string()],
            nothing_to_check: vec!["1.3.1".to_string()],
            not_checked: vec!["1.4.1".to_string()],
        }),
    };
    let snippet = ElementSnippet {
        kind: "image".to_string(),
        svg: Some(String::new()),
        image_data: Some(String::new()),
        text: Some(String::new()),
    };
    let bounds = Some(Bounds::new(0.0, 0.0, 1.0, 1.0));
    let mut occurrence = Occurrence::at(Some(1), bounds).about(String::new());
    occurrence.snippet = Some(Box::new(snippet));
    occurrence.element = Some(Box::new(ElementPlace {
        path: String::new(),
        object_number: Some(1),
        page_count: Some(2),
        other_pages: vec![PagePlace {
            page_number: 2,
            bounds,
        }],
    }));
    ScanReport {
        schema_version: "2.1".to_string(),
        detail: "compact".to_string(),
        document: DocumentInfo {
            path: Some(String::new()),
            file_name: String::new(),
            pages: 1,
            size_bytes: Some(1),
        },
        scan: ScanInfo {
            status: "completed".to_string(),
            engine_completed: false,
            duration_seconds: 0.5,
            errors: vec![String::new()],
            // The package has no hooks, so nothing adds any.
            extensions: BTreeMap::new(),
        },
        results: StandardResults {
            pdfua_part: 2,
            pdfua: summary(false),
            wcag: summary(true),
            quality: Some(summary(false)),
        },
        issues: vec![IssueGroup {
            id: "a/b".to_string(),
            caption: String::new(),
            status: "not-checked".to_string(),
            standards: vec!["pdfua".to_string()],
            references: vec![String::new()],
            occurrence_count: 2,
            pages: BTreeMap::from([("1".to_string(), 1)]),
            document_occurrences: 1,
            occurrences: vec![occurrence],
        }],
    }
}

/// The same for an export.
fn full_export() -> PageLeavesDocument {
    let leaf = PageLeaf {
        k: 0,
        b: [0.0; 4],
        ar: 1,
        c: [0.0; 3],
        a: Some(1.0),
        fs: Some(9.0),
        bd: Some(0),
        len: Some(1),
        up: Some(0),
        dg: Some(1),
        bl: Some(0),
        st: Some(1),
        fl: Some(1),
    };
    let page = PageLeaves {
        page: 0,
        media_box: [0.0; 4],
        crop_box: [0.0; 4],
        rotation: 90,
        leaf_count: 1,
        leaves_left_out: 1,
        leaves: vec![leaf],
        errors: vec![String::new()],
    };
    PageLeavesDocument {
        page_count: 1,
        pages: vec![page],
    }
}

#[test]
fn every_field_is_declared() {
    let mut check = Check::new();
    let report = serde_json::to_value(full_report()).unwrap();
    let export = serde_json::to_value(full_export()).unwrap();
    assert!(check.is_a("ScanReport", &report) && check.is_a("PageLeavesDocument", &export));
    assert_eq!(check.problems, BTreeSet::new());
    assert_eq!(check.seen, check.optional_fields());
}

#[test]
fn reports_have_the_declared_types() {
    let fixtures = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fixtures");
    let mut check = Check::new();
    let mut count = 0;
    for golden in std::fs::read_dir(fixtures.join("golden")).unwrap() {
        let text = std::fs::read_to_string(golden.unwrap().path()).unwrap();
        let report = serde_json::from_str(&text).unwrap();
        assert!(check.is_a("ScanReport", &report));
        count += 1;
    }
    assert!(count > 400);
    for name in ["clean.pdf", "contrast-axial-gradient.pdf"] {
        let file = std::fs::read(fixtures.join("pdfs").join(name)).unwrap();
        let export = pave_core::leaf_export::extract_page_leaves(&file, None, None).unwrap();
        assert!(!export.pages[0].leaves.is_empty());
        let export = serde_json::to_value(export).unwrap();
        assert!(check.is_a("PageLeavesDocument", &export));
        let report = Scanner::scan_bytes(&file, name, None).unwrap();
        assert!(check.is_a("ScanReport", &serde_json::to_value(report).unwrap()));
    }
    assert_eq!(check.problems, BTreeSet::new());
}

#[test]
fn wrong_values_are_found() {
    let mut check = Check::new();
    let mut report = serde_json::to_value(full_report()).unwrap();
    report["added"] = json!(1);
    report["issues"][0]["status"] = json!("passed");
    report["scan"]["engineCompleted"] = json!("yes");
    report["document"].as_object_mut().unwrap().remove("pages");
    assert!(check.is_a("ScanReport", &report));
    let problems: Vec<_> = check.problems.iter().map(String::as_str).collect();
    let expected = [
        "DocumentInfo.pages is missing",
        "Issue.status is \"passed\", not 'failed' | 'warning' | 'not-checked'",
        "ScanInfo.engineCompleted is \"yes\", not boolean",
        "ScanReport.added is not declared",
    ];
    assert_eq!(problems, expected);
}
