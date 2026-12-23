// Copyright 2026 Matias Miranda Noriega (NullPtrError)
// SPDX-License-Identifier: MPL-2.0

//! PAVE's issue vocabulary.
//!
//! Every finding id has the form `<rule>/<finding>`. A rule is one requirement, named in
//! plain words; a finding is one way a document can miss it. Each rule lists the clauses it
//! comes from, and reports carry those of the part of PDF/UA that they are about in
//! `issues[].references`.

/// Separates the rule from the finding in an issue id.
pub const SEPARATOR: char = '/';

/// Returns the rule part of an issue id (`heading-levels` for `heading-levels/skipped`).
pub fn rule_of(id: &str) -> &str {
    id.split(SEPARATOR).next().unwrap_or(id)
}

/// Returns the standards clauses behind an issue id or rule name, most specific first.
pub fn references(id: &str) -> &'static [&'static str] {
    let rule = rule_of(id);
    RULES
        .binary_search_by(|(name, _)| (*name).cmp(rule))
        .map_or(&[], |at| RULES[at].1)
}

/// What the clauses of a part of PDF/UA start with. The Matterhorn Protocol is about part 1, and
/// ISO/TS 32005 about the types of PDF 2.0.
const PART_1: &[&str] = &["ISO 14289-1:", "Matterhorn "];
const PART_2: &[&str] = &["ISO 14289-2:", "ISO/TS 32005:"];

/// Returns those clauses behind an issue id that are not about another part of PDF/UA than `part`,
/// first those of that part. A finding that only counts for PDF/UA does not name WCAG.
pub fn references_for(
    id: &str,
    part: u32,
    standards: &[String],
) -> impl Iterator<Item = &'static str> {
    let names_wcag = standards.iter().any(|standard| standard != "pdfua");
    let (own, others) = match part {
        2 => (PART_2, PART_1),
        _ => (PART_1, PART_2),
    };
    let is_of = |clause: &&str, part: &[&str]| part.iter().any(|start| clause.starts_with(start));
    let clauses = references(id).iter().copied();
    let clauses = clauses.filter(move |clause| names_wcag || !clause.starts_with("WCAG "));
    let first = clauses.clone().filter(move |clause| is_of(clause, own));
    let rest = clauses.filter(move |clause| !is_of(clause, own) && !is_of(clause, others));
    first.chain(rest)
}

/// Whether PDF/UA-2 has the requirement behind an issue id too.
pub fn is_in_part_2(id: &str) -> bool {
    let is_own = |clause: &&str| PART_2.iter().any(|start| clause.starts_with(start));
    references(id).iter().any(is_own)
}

/// Rules of PDF/UA-1 that PDF/UA-2 does not have, but that make a better document all the same.
pub const ADVICE: &[&str] = &["heading-levels", "heading-start"];

/// Every rule with its source clauses, sorted by name for binary search.
pub const RULES: &[(&str, &[&str])] = &[
    (
        "actual-text-language",
        &[
            "ISO 14289-1:2014, 7.2",
            "Matterhorn 11-002",
            "WCAG 2.2, 3.1.2",
            "ISO 14289-2:2024, 8.4.4",
        ],
    ),
    (
        "alt-language",
        &[
            "ISO 14289-1:2014, 7.2",
            "Matterhorn 11-002",
            "WCAG 2.2, 3.1.2",
            "ISO 14289-2:2024, 8.4.4",
        ],
    ),
    ("alt-quality", &["WCAG 2.2, 1.1.1"]),
    (
        "annotation-alt",
        &[
            "ISO 14289-1:2014, 7.18.1",
            "Matterhorn 28-004",
            "WCAG 2.2, 1.1.1",
            "ISO 14289-2:2024, 8.9.4.2",
        ],
    ),
    (
        "annotation-language",
        &[
            "ISO 14289-1:2014, 7.2",
            "Matterhorn 11-004",
            "WCAG 2.2, 3.1.2",
            "ISO 14289-2:2024, 8.4.4",
        ],
    ),
    (
        "annotation-tagging",
        &[
            "ISO 14289-1:2014, 7.18.1",
            "Matterhorn 28-002",
            "WCAG 2.2, 1.3.1",
            "ISO 14289-2:2024, 8.9.2.3",
        ],
    ),
    ("annotation-type", &["ISO 14289-2:2024, 8.9.2.4.11"]),
    (
        "artifact-nesting",
        &[
            "ISO 14289-1:2014, 7.1",
            "Matterhorn 01-003",
            "ISO 14289-2:2024, 8.2.2",
        ],
    ),
    ("artifact-text", &["Matterhorn 01-002", "WCAG 2.2, 1.3.1"]),
    ("blank-element", &["Matterhorn 01-006"]),
    (
        "bookmark-language",
        &[
            "ISO 14289-1:2014, 7.2",
            "Matterhorn 11-003",
            "WCAG 2.2, 3.1.2",
            "ISO 14289-2:2024, 8.4.4",
        ],
    ),
    ("bookmarks", &["WCAG 2.2, 2.4.5"]),
    (
        "cid-ordering",
        &[
            "ISO 14289-1:2014, 7.21.3.1",
            "Matterhorn 31-002",
            "ISO 14289-2:2024, 8.4.5.3.1",
        ],
    ),
    (
        "cid-registry",
        &[
            "ISO 14289-1:2014, 7.21.3.1",
            "Matterhorn 31-001",
            "ISO 14289-2:2024, 8.4.5.3.1",
        ],
    ),
    (
        "cid-supplement",
        &[
            "ISO 14289-1:2014, 7.21.3.1",
            "Matterhorn 31-003",
            "ISO 14289-2:2024, 8.4.5.3.1",
        ],
    ),
    (
        "cid-to-gid-map",
        &[
            "ISO 14289-1:2014, 7.21.3.2",
            "Matterhorn 31-004",
            "Matterhorn 31-005",
            "ISO 14289-2:2024, 8.4.5.3.2",
        ],
    ),
    (
        "cmap-embedding",
        &[
            "ISO 14289-1:2014, 7.21.3.3",
            "Matterhorn 31-006",
            "ISO 14289-2:2024, 8.4.5.4",
        ],
    ),
    (
        "cmap-parent",
        &[
            "ISO 14289-1:2014, 7.21.3.3",
            "Matterhorn 31-008",
            "ISO 14289-2:2024, 8.4.5.4",
        ],
    ),
    (
        "cmap-writing-mode",
        &[
            "ISO 14289-1:2014, 7.21.3.3",
            "Matterhorn 31-007",
            "ISO 14289-2:2024, 8.4.5.4",
        ],
    ),
    (
        "content-placement",
        &[
            "ISO 14289-1:2014, 7.1",
            "Matterhorn 09-002",
            "ISO 32000-1:2008, 14.8.4",
            "ISO/TS 32005:2023",
        ],
    ),
    (
        "content-tagging",
        &[
            "ISO 14289-1:2014, 7.1",
            "Matterhorn 01-005",
            "WCAG 2.2, 1.3.1",
            "ISO 14289-2:2024, 8.2.2",
        ],
    ),
    ("document-element", &["ISO 14289-2:2024, 8.2.5.2"]),
    (
        "document-language",
        &[
            "ISO 14289-1:2014, 7.2",
            "ISO 32000-1:2008, 14.9.2",
            "ISO 14289-2:2024, 8.4.4",
        ],
    ),
    (
        "document-title",
        &[
            "ISO 14289-1:2014, 7.1",
            "Matterhorn 06-003",
            "WCAG 2.2, 2.4.2",
            "ISO 14289-2:2024, 8.11.1",
        ],
    ),
    (
        "drawn-text",
        &["Matterhorn 13-001", "WCAG 2.2, 1.1.1", "WCAG 2.2, 1.4.5"],
    ),
    ("embedded-file-description", &["ISO 14289-2:2024, 8.14.1"]),
    (
        "embedded-file-name",
        &["ISO 14289-1:2014, 7.11", "Matterhorn 21-001"],
    ),
    (
        "encryption-access",
        &[
            "ISO 14289-1:2014, 7.16",
            "Matterhorn 26-002",
            "ISO 14289-2:2024",
            "WCAG 2.2, 1.3.1",
        ],
    ),
    (
        "expansion-language",
        &[
            "ISO 14289-1:2014, 7.2",
            "Matterhorn 11-002",
            "WCAG 2.2, 3.1.2",
            "ISO 14289-2:2024, 8.4.4",
        ],
    ),
    ("field-label", &["ISO 14289-2:2024, 8.10.2.3"]),
    (
        "field-name",
        &[
            "ISO 14289-1:2014, 7.18.1",
            "Matterhorn 28-005",
            "WCAG 2.2, 4.1.2",
        ],
    ),
    (
        "field-name-language",
        &[
            "ISO 14289-1:2014, 7.2",
            "Matterhorn 11-005",
            "WCAG 2.2, 3.1.2",
            "ISO 14289-2:2024, 8.4.4",
        ],
    ),
    (
        "figure-alt",
        &[
            "ISO 14289-1:2014, 7.3",
            "Matterhorn 13-004",
            "WCAG 2.2, 1.1.1",
            "ISO 14289-2:2024, 8.2.5.28.2",
        ],
    ),
    (
        "figure-bbox",
        &["ISO 14289-1:2014, 7.3", "ISO 32000-1:2008, 14.8.5.4.3"],
    ),
    ("file-relationship", &["ISO 14289-2:2024, 8.9.2.4.10"]),
    (
        "file-syntax",
        &[
            "ISO 14289-1:2014, 6.1",
            "ISO 32000-1:2008",
            "ISO 14289-2:2024, 6.1",
        ],
    ),
    (
        "font-embedding",
        &[
            "ISO 14289-1:2014, 7.21.4.1",
            "Matterhorn 31-009",
            "ISO 14289-2:2024, 8.4.5.5.1",
        ],
    ),
    (
        "font-glyphs",
        &[
            "ISO 14289-1:2014, 7.21.4.1",
            "ISO 14289-1:2014, 7.21.8",
            "ISO 14289-2:2024, 8.4.5.9",
        ],
    ),
    (
        "font-program",
        &[
            "ISO 14289-1:2014, 7.21.4.1",
            "ISO 32000-1:2008, 9.9",
            "ISO 14289-2:2024, 8.4.5.5.1",
        ],
    ),
    (
        "font-subset",
        &["ISO 14289-1:2014, 7.21.4.2", "ISO 32000-1:2008, 9.8"],
    ),
    (
        "font-widths",
        &["ISO 14289-1:2014, 7.21.5", "ISO 14289-2:2024, 8.4.5.6"],
    ),
    ("form-element", &["ISO 14289-2:2024, 8.10.1"]),
    (
        "formula-alt",
        &[
            "ISO 14289-1:2014, 7.7",
            "Matterhorn 17-002",
            "WCAG 2.2, 1.1.1",
        ],
    ),
    (
        "header-cells",
        &[
            "ISO 14289-1:2014, 7.5",
            "Matterhorn 15-003",
            "WCAG 2.2, 1.3.1",
            "ISO 14289-2:2024, 8.2.5.26",
        ],
    ),
    (
        "heading-levels",
        &[
            "ISO 14289-1:2014, 7.4.2",
            "Matterhorn 14-003",
            "WCAG 2.2, 1.3.1",
        ],
    ),
    (
        "heading-per-section",
        &["ISO 14289-1:2014, 7.4.4", "Matterhorn 14-006"],
    ),
    (
        "heading-start",
        &[
            "ISO 14289-1:2014, 7.4.2",
            "Matterhorn 14-002",
            "WCAG 2.2, 1.3.1",
        ],
    ),
    (
        "heading-style",
        &["ISO 14289-1:2014, 7.4.4", "Matterhorn 14-007"],
    ),
    (
        "heading-text",
        &["Matterhorn 01-006", "WCAG 2.2, 1.3.1", "WCAG 2.2, 2.4.6"],
    ),
    ("heading-type", &["ISO 14289-2:2024, 8.2.5.12"]),
    ("headings", &["Matterhorn 14-001", "WCAG 2.2, 2.4.6"]),
    ("hidden-annotation", &["ISO 14289-2:2024, 8.9.2.2"]),
    (
        "layer-auto-state",
        &[
            "ISO 14289-1:2014, 7.10",
            "Matterhorn 20-003",
            "ISO 14289-2:2024, 8.7",
        ],
    ),
    (
        "layer-name",
        &[
            "ISO 14289-1:2014, 7.10",
            "Matterhorn 20-001",
            "Matterhorn 20-002",
            "ISO 14289-2:2024, 8.7",
        ],
    ),
    (
        "link-description",
        &[
            "ISO 14289-1:2014, 7.18.5",
            "Matterhorn 28-012",
            "ISO 32000-1:2008, 14.9.3",
        ],
    ),
    ("link-name", &["WCAG 2.2, 4.1.2", "WCAG 2.2, 2.4.4"]),
    (
        "link-tagging",
        &[
            "ISO 14289-1:2014, 7.18.5",
            "Matterhorn 28-011",
            "WCAG 2.2, 1.3.1",
            "ISO 14289-2:2024, 8.2.5.20",
        ],
    ),
    ("link-target", &["ISO 14289-2:2024, 8.2.5.20"]),
    (
        "list-body",
        &["Matterhorn 09-005", "ISO 32000-1:2008, Table 336"],
    ),
    (
        "list-label",
        &[
            "Matterhorn 01-006",
            "ISO 32000-1:2008, Table 336",
            "WCAG 2.2, 1.3.1",
        ],
    ),
    (
        "list-numbering",
        &[
            "ISO 14289-1:2014, 7.6",
            "Matterhorn 16-001",
            "Matterhorn 16-002",
            "ISO 32000-1:2008, Table 347",
            "ISO 14289-2:2024, 8.2.5.25",
        ],
    ),
    (
        "list-tagging",
        &[
            "ISO 14289-1:2014, 7.6",
            "Matterhorn 16-003",
            "WCAG 2.2, 1.3.1",
            "ISO 14289-2:2024, 8.2.5.25",
        ],
    ),
    ("math-tagging", &["ISO 14289-2:2024, 8.2.5.29"]),
    (
        "media-clip-alt",
        &[
            "ISO 14289-1:2014, 7.18.6.2",
            "Matterhorn 28-015",
            "ISO 32000-1:2008, Table 274",
        ],
    ),
    (
        "media-clip-type",
        &[
            "ISO 14289-1:2014, 7.18.6.2",
            "Matterhorn 28-014",
            "ISO 32000-1:2008, Table 274",
        ],
    ),
    (
        "metadata-language",
        &[
            "ISO 14289-1:2014, 7.2",
            "Matterhorn 11-006",
            "ISO 14289-2:2024, 8.4.4",
        ],
    ),
    (
        "nesting-Annot",
        &[
            "Matterhorn 09-002",
            "ISO 32000-1:2008, 14.8.4",
            "ISO/TS 32005:2023",
            "WCAG 2.2, 1.3.1",
        ],
    ),
    (
        "nesting-Art",
        &[
            "Matterhorn 09-002",
            "ISO 32000-1:2008, 14.8.4",
            "ISO/TS 32005:2023",
            "WCAG 2.2, 1.3.1",
        ],
    ),
    (
        "nesting-BibEntry",
        &[
            "Matterhorn 09-002",
            "ISO 32000-1:2008, 14.8.4",
            "ISO/TS 32005:2023",
            "WCAG 2.2, 1.3.1",
        ],
    ),
    (
        "nesting-BlockQuote",
        &[
            "Matterhorn 09-002",
            "ISO 32000-1:2008, 14.8.4",
            "ISO/TS 32005:2023",
            "WCAG 2.2, 1.3.1",
        ],
    ),
    (
        "nesting-Caption",
        &[
            "Matterhorn 09-002",
            "ISO 32000-1:2008, 14.8.4",
            "ISO/TS 32005:2023",
            "WCAG 2.2, 1.3.1",
        ],
    ),
    (
        "nesting-Code",
        &[
            "Matterhorn 09-002",
            "ISO 32000-1:2008, 14.8.4",
            "ISO/TS 32005:2023",
            "WCAG 2.2, 1.3.1",
        ],
    ),
    (
        "nesting-Div",
        &[
            "Matterhorn 09-002",
            "ISO 32000-1:2008, 14.8.4",
            "ISO/TS 32005:2023",
            "WCAG 2.2, 1.3.1",
        ],
    ),
    (
        "nesting-Document",
        &[
            "Matterhorn 09-002",
            "ISO 32000-1:2008, 14.8.4",
            "ISO/TS 32005:2023",
            "WCAG 2.2, 1.3.1",
        ],
    ),
    (
        "nesting-Figure",
        &[
            "Matterhorn 09-002",
            "ISO 32000-1:2008, 14.8.4",
            "ISO/TS 32005:2023",
            "WCAG 2.2, 1.3.1",
        ],
    ),
    (
        "nesting-Form",
        &[
            "Matterhorn 09-002",
            "ISO 32000-1:2008, 14.8.4",
            "ISO/TS 32005:2023",
            "WCAG 2.2, 1.3.1",
        ],
    ),
    (
        "nesting-Formula",
        &[
            "Matterhorn 09-002",
            "ISO 32000-1:2008, 14.8.4",
            "ISO/TS 32005:2023",
            "WCAG 2.2, 1.3.1",
        ],
    ),
    (
        "nesting-H",
        &[
            "Matterhorn 09-002",
            "ISO 32000-1:2008, 14.8.4",
            "ISO/TS 32005:2023",
            "WCAG 2.2, 1.3.1",
        ],
    ),
    (
        "nesting-H1",
        &[
            "Matterhorn 09-002",
            "ISO 32000-1:2008, 14.8.4",
            "ISO/TS 32005:2023",
            "WCAG 2.2, 1.3.1",
        ],
    ),
    (
        "nesting-H2",
        &[
            "Matterhorn 09-002",
            "ISO 32000-1:2008, 14.8.4",
            "ISO/TS 32005:2023",
            "WCAG 2.2, 1.3.1",
        ],
    ),
    (
        "nesting-H3",
        &[
            "Matterhorn 09-002",
            "ISO 32000-1:2008, 14.8.4",
            "ISO/TS 32005:2023",
            "WCAG 2.2, 1.3.1",
        ],
    ),
    (
        "nesting-H4",
        &[
            "Matterhorn 09-002",
            "ISO 32000-1:2008, 14.8.4",
            "ISO/TS 32005:2023",
            "WCAG 2.2, 1.3.1",
        ],
    ),
    (
        "nesting-H5",
        &[
            "Matterhorn 09-002",
            "ISO 32000-1:2008, 14.8.4",
            "ISO/TS 32005:2023",
            "WCAG 2.2, 1.3.1",
        ],
    ),
    (
        "nesting-H6",
        &[
            "Matterhorn 09-002",
            "ISO 32000-1:2008, 14.8.4",
            "ISO/TS 32005:2023",
            "WCAG 2.2, 1.3.1",
        ],
    ),
    (
        "nesting-Index",
        &[
            "Matterhorn 09-002",
            "ISO 32000-1:2008, 14.8.4",
            "ISO/TS 32005:2023",
            "WCAG 2.2, 1.3.1",
        ],
    ),
    (
        "nesting-L",
        &[
            "Matterhorn 09-005",
            "ISO 32000-1:2008, 14.8.4",
            "ISO/TS 32005:2023",
            "WCAG 2.2, 1.3.1",
        ],
    ),
    (
        "nesting-LBody",
        &[
            "Matterhorn 09-005",
            "ISO 32000-1:2008, 14.8.4",
            "ISO/TS 32005:2023",
            "WCAG 2.2, 1.3.1",
        ],
    ),
    (
        "nesting-LI",
        &[
            "Matterhorn 09-005",
            "ISO 32000-1:2008, 14.8.4",
            "ISO/TS 32005:2023",
            "WCAG 2.2, 1.3.1",
        ],
    ),
    (
        "nesting-Lbl",
        &[
            "Matterhorn 09-005",
            "ISO 32000-1:2008, 14.8.4",
            "ISO/TS 32005:2023",
            "WCAG 2.2, 1.3.1",
        ],
    ),
    (
        "nesting-Link",
        &[
            "Matterhorn 09-002",
            "ISO 32000-1:2008, 14.8.4",
            "ISO/TS 32005:2023",
            "WCAG 2.2, 1.3.1",
        ],
    ),
    (
        "nesting-Note",
        &[
            "Matterhorn 09-002",
            "ISO 32000-1:2008, 14.8.4",
            "ISO/TS 32005:2023",
            "WCAG 2.2, 1.3.1",
        ],
    ),
    (
        "nesting-P",
        &[
            "Matterhorn 09-002",
            "ISO 32000-1:2008, 14.8.4",
            "ISO/TS 32005:2023",
            "WCAG 2.2, 1.3.1",
        ],
    ),
    (
        "nesting-Part",
        &[
            "Matterhorn 09-002",
            "ISO 32000-1:2008, 14.8.4",
            "ISO/TS 32005:2023",
            "WCAG 2.2, 1.3.1",
        ],
    ),
    (
        "nesting-Private",
        &[
            "Matterhorn 09-002",
            "ISO 32000-1:2008, 14.8.4",
            "ISO/TS 32005:2023",
            "WCAG 2.2, 1.3.1",
        ],
    ),
    (
        "nesting-Quote",
        &[
            "Matterhorn 09-002",
            "ISO 32000-1:2008, 14.8.4",
            "ISO/TS 32005:2023",
            "WCAG 2.2, 1.3.1",
        ],
    ),
    (
        "nesting-RB",
        &[
            "Matterhorn 09-007",
            "ISO 32000-1:2008, 14.8.4",
            "ISO/TS 32005:2023",
            "WCAG 2.2, 1.3.1",
        ],
    ),
    (
        "nesting-RP",
        &[
            "Matterhorn 09-007",
            "ISO 32000-1:2008, 14.8.4",
            "ISO/TS 32005:2023",
            "WCAG 2.2, 1.3.1",
        ],
    ),
    (
        "nesting-RT",
        &[
            "Matterhorn 09-007",
            "ISO 32000-1:2008, 14.8.4",
            "ISO/TS 32005:2023",
            "WCAG 2.2, 1.3.1",
        ],
    ),
    (
        "nesting-Reference",
        &[
            "Matterhorn 09-002",
            "ISO 32000-1:2008, 14.8.4",
            "ISO/TS 32005:2023",
            "WCAG 2.2, 1.3.1",
        ],
    ),
    (
        "nesting-Ruby",
        &[
            "Matterhorn 09-007",
            "ISO 32000-1:2008, 14.8.4",
            "ISO/TS 32005:2023",
            "WCAG 2.2, 1.3.1",
        ],
    ),
    (
        "nesting-Sect",
        &[
            "Matterhorn 09-002",
            "ISO 32000-1:2008, 14.8.4",
            "ISO/TS 32005:2023",
            "WCAG 2.2, 1.3.1",
        ],
    ),
    (
        "nesting-Span",
        &[
            "Matterhorn 09-002",
            "ISO 32000-1:2008, 14.8.4",
            "ISO/TS 32005:2023",
            "WCAG 2.2, 1.3.1",
        ],
    ),
    (
        "nesting-TBody",
        &[
            "Matterhorn 09-004",
            "ISO 32000-1:2008, 14.8.4",
            "ISO/TS 32005:2023",
            "WCAG 2.2, 1.3.1",
        ],
    ),
    (
        "nesting-TD",
        &[
            "Matterhorn 09-004",
            "ISO 32000-1:2008, 14.8.4",
            "ISO/TS 32005:2023",
            "WCAG 2.2, 1.3.1",
        ],
    ),
    (
        "nesting-TFoot",
        &[
            "Matterhorn 09-004",
            "ISO 32000-1:2008, 14.8.4",
            "ISO/TS 32005:2023",
            "WCAG 2.2, 1.3.1",
        ],
    ),
    (
        "nesting-TH",
        &[
            "Matterhorn 09-004",
            "ISO 32000-1:2008, 14.8.4",
            "ISO/TS 32005:2023",
            "WCAG 2.2, 1.3.1",
        ],
    ),
    (
        "nesting-THead",
        &[
            "Matterhorn 09-004",
            "ISO 32000-1:2008, 14.8.4",
            "ISO/TS 32005:2023",
            "WCAG 2.2, 1.3.1",
        ],
    ),
    (
        "nesting-TOC",
        &[
            "Matterhorn 09-006",
            "ISO 32000-1:2008, 14.8.4",
            "ISO/TS 32005:2023",
            "WCAG 2.2, 1.3.1",
        ],
    ),
    (
        "nesting-TOCI",
        &[
            "Matterhorn 09-006",
            "ISO 32000-1:2008, 14.8.4",
            "ISO/TS 32005:2023",
            "WCAG 2.2, 1.3.1",
        ],
    ),
    (
        "nesting-TR",
        &[
            "Matterhorn 09-004",
            "ISO 32000-1:2008, 14.8.4",
            "ISO/TS 32005:2023",
            "WCAG 2.2, 1.3.1",
        ],
    ),
    (
        "nesting-Table",
        &[
            "Matterhorn 09-004",
            "ISO 32000-1:2008, 14.8.4",
            "ISO/TS 32005:2023",
            "WCAG 2.2, 1.3.1",
        ],
    ),
    (
        "nesting-WP",
        &[
            "Matterhorn 09-008",
            "ISO 32000-1:2008, 14.8.4",
            "ISO/TS 32005:2023",
            "WCAG 2.2, 1.3.1",
        ],
    ),
    (
        "nesting-WT",
        &[
            "Matterhorn 09-008",
            "ISO 32000-1:2008, 14.8.4",
            "ISO/TS 32005:2023",
            "WCAG 2.2, 1.3.1",
        ],
    ),
    (
        "nesting-Warichu",
        &[
            "Matterhorn 09-008",
            "ISO 32000-1:2008, 14.8.4",
            "ISO/TS 32005:2023",
            "WCAG 2.2, 1.3.1",
        ],
    ),
    ("note-id", &["ISO 14289-1:2014, 7.9", "Matterhorn 19-003"]),
    (
        "note-id-unique",
        &["ISO 14289-1:2014, 7.9", "Matterhorn 19-004"],
    ),
    ("note-in-paragraph", &["Matterhorn 09-002"]),
    (
        "note-label",
        &["Matterhorn 19-001", "ISO 32000-1:2008, Table 338"],
    ),
    ("note-reference", &["Matterhorn 19-002", "WCAG 2.2, 2.4.4"]),
    ("note-type", &["ISO 14289-2:2024, 8.2.5.14"]),
    ("off-page-content", &["Matterhorn 01-001"]),
    (
        "page-content",
        &[
            "ISO 14289-1:2014, 6.1",
            "ISO 32000-1:2008, 7.8",
            "ISO 14289-2:2024, 6.1",
        ],
    ),
    ("page-language", &["WCAG 2.2, 3.1.1"]),
    (
        "page-tree",
        &[
            "ISO 14289-1:2014, 6.1",
            "ISO 32000-1:2008, 7.7.3",
            "ISO 14289-2:2024, 6.1",
        ],
    ),
    (
        "parent-tree",
        &[
            "ISO 14289-1:2014, 7.1",
            "ISO 32000-1:2008, 14.7.4.4",
            "ISO 14289-2:2024, 8.2.1",
        ],
    ),
    ("pdf-version", &["ISO 14289-2:2024, 6.1"]),
    (
        "pdfua-identifier",
        &[
            "ISO 14289-1:2014, 5",
            "Matterhorn 06-002",
            "ISO 14289-2:2024, 5",
        ],
    ),
    ("popup-tagging", &["ISO 14289-2:2024, 8.9.2.4.9"]),
    (
        "printer-mark",
        &[
            "ISO 14289-1:2014, 7.18.8",
            "Matterhorn 28-017",
            "ISO 14289-2:2024, 8.9.2.4.14",
        ],
    ),
    (
        "private-use",
        &["ISO 14289-2:2024, 8.4.3", "ISO 14289-2:2024, 8.6"],
    ),
    (
        "reference-xobject",
        &["ISO 14289-1:2014, 7.20", "Matterhorn 30-001"],
    ),
    (
        "reused-form",
        &[
            "ISO 14289-1:2014, 7.20",
            "Matterhorn 30-002",
            "ISO 32000-1:2008, 14.7.4.2",
            "ISO 14289-2:2024",
        ],
    ),
    (
        "rich-text",
        &["ISO 14289-2:2024, 8.9.2.3", "ISO 14289-2:2024, 8.10.3.3"],
    ),
    (
        "role-map-custom",
        &[
            "ISO 14289-1:2014, 7.1",
            "Matterhorn 02-001",
            "ISO 14289-2:2024, 8.2.4",
            "WCAG 2.2, 1.3.1",
        ],
    ),
    (
        "role-map-cycle",
        &[
            "ISO 14289-1:2014, 7.1",
            "Matterhorn 02-003",
            "ISO 14289-2:2024, 8.2.4",
            "WCAG 2.2, 1.3.1",
        ],
    ),
    ("role-map-namespace", &["ISO 14289-2:2024, 8.2.4"]),
    (
        "role-map-standard",
        &[
            "ISO 14289-1:2014, 7.1",
            "Matterhorn 02-004",
            "ISO 14289-2:2024, 8.2.4",
        ],
    ),
    (
        "scanned-page",
        &["Matterhorn 08-001", "WCAG 2.2, 1.1.1", "WCAG 2.2, 1.4.5"],
    ),
    (
        "struct-parent",
        &[
            "ISO 14289-1:2014, 7.1",
            "ISO 32000-1:2008, Table 323",
            "ISO 14289-2:2024, 8.2.1",
        ],
    ),
    ("structure-destination", &["ISO 14289-2:2024, 8.8"]),
    (
        "structure-tree",
        &[
            "ISO 14289-1:2014, 7.1",
            "ISO 32000-1:2008, 14.7.2",
            "WCAG 2.2, 1.3.1",
            "ISO 14289-2:2024, 8.2.1",
        ],
    ),
    (
        "symbolic-truetype",
        &[
            "ISO 14289-1:2014, 7.21.6",
            "Matterhorn 31-024",
            "ISO 14289-2:2024, 8.4.5.7",
        ],
    ),
    (
        "tab-order",
        &[
            "ISO 14289-1:2014, 7.18.3",
            "Matterhorn 28-008",
            "Matterhorn 28-009",
            "WCAG 2.2, 2.4.3",
            "ISO 14289-2:2024, 8.9.3.3",
        ],
    ),
    (
        "table-cells",
        &[
            "Matterhorn 15-001",
            "WCAG 2.2, 1.3.1",
            "ISO 14289-2:2024, 8.2.5.26",
        ],
    ),
    (
        "table-shape",
        &[
            "ISO 14289-1:2014, 7.5",
            "WCAG 2.2, 1.3.1",
            "ISO 14289-2:2024, 8.2.5.26",
        ],
    ),
    (
        "tag-suspects",
        &["ISO 14289-1:2014, 7.1", "Matterhorn 01-007"],
    ),
    (
        "tagged-flag",
        &[
            "ISO 14289-1:2014, 6.2",
            "WCAG 2.2, 1.3.1",
            "ISO 14289-2:2024, 6.2",
        ],
    ),
    ("tagged-image", &["Matterhorn 13-001", "WCAG 2.2, 1.1.1"]),
    (
        "tagged-nesting",
        &[
            "ISO 14289-1:2014, 7.1",
            "Matterhorn 01-004",
            "ISO 14289-2:2024, 8.2.2",
        ],
    ),
    ("text-alt", &["WCAG 2.2, 1.1.1"]),
    ("text-contrast", &["WCAG 2.2, 1.4.3", "WCAG 2.2, 1.4.6"]),
    (
        "text-language",
        &[
            "ISO 14289-1:2014, 7.2",
            "Matterhorn 11-001",
            "WCAG 2.2, 3.1.2",
            "ISO 14289-2:2024, 8.4.4",
        ],
    ),
    (
        "title-display",
        &[
            "ISO 14289-1:2014, 7.1",
            "Matterhorn 07-001",
            "Matterhorn 07-002",
            "WCAG 2.2, 2.4.2",
            "ISO 14289-2:2024, 8.11.2",
        ],
    ),
    ("title-quality", &["Matterhorn 06-004", "WCAG 2.2, 2.4.2"]),
    ("toc-link", &["WCAG 2.2, 2.4.5"]),
    ("toc-reference", &["ISO 14289-2:2024, 8.2.5.8"]),
    ("toc-target", &["WCAG 2.2, 2.4.4"]),
    (
        "trap-network",
        &[
            "ISO 14289-1:2014, 7.18.2",
            "Matterhorn 28-007",
            "ISO 14289-2:2024, 8.9.2.4.15",
        ],
    ),
    (
        "truetype-cmap",
        &[
            "ISO 14289-1:2014, 7.21.6",
            "ISO 32000-1:2008, 9.6.6.4",
            "ISO 14289-2:2024, 8.4.5.7",
        ],
    ),
    (
        "truetype-encoding",
        &[
            "ISO 14289-1:2014, 7.21.6",
            "Matterhorn 31-021",
            "ISO 14289-2:2024, 8.4.5.7",
        ],
    ),
    (
        "truetype-glyph-names",
        &[
            "ISO 14289-1:2014, 7.21.6",
            "Matterhorn 31-022",
            "ISO 14289-2:2024, 8.4.5.7",
        ],
    ),
    (
        "unicode-mapping",
        &[
            "ISO 14289-1:2014, 7.21.7",
            "Matterhorn 10-001",
            "Matterhorn 31-027",
            "ISO 14289-2:2024, 8.4.5.8",
            "WCAG 2.2, 1.1.1",
        ],
    ),
    ("url-text", &["WCAG 2.2, 2.4.4"]),
    ("widget-size", &["ISO 14289-2:2024, 8.9.2.4.13"]),
    (
        "widget-tagging",
        &[
            "ISO 14289-1:2014, 7.18.4",
            "Matterhorn 28-010",
            "WCAG 2.2, 1.3.1",
            "ISO 14289-2:2024, 8.10.1",
        ],
    ),
    (
        "xfa-form",
        &[
            "ISO 14289-1:2014, 7.15",
            "Matterhorn 25-001",
            "ISO 14289-2:2024, 8.10.1",
        ],
    ),
    (
        "xmp-metadata",
        &[
            "ISO 14289-1:2014, 7.1",
            "Matterhorn 06-001",
            "ISO 14289-2:2024, 8.11.1",
        ],
    ),
];

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rules_are_sorted_unique_and_sourced() {
        for pair in RULES.windows(2) {
            assert!(pair[0].0 < pair[1].0, "{} before {}", pair[0].0, pair[1].0);
        }
        for (rule, clauses) in RULES {
            assert!(!clauses.is_empty(), "{rule} names no clause");
            assert!(!rule.contains(SEPARATOR), "{rule} contains a separator");
        }
    }

    #[test]
    fn references_accept_ids_and_rule_names() {
        assert_eq!(rule_of("heading-levels/skipped"), "heading-levels");
        assert_eq!(
            references("heading-levels/skipped"),
            references("heading-levels")
        );
        assert!(references("heading-levels").contains(&"Matterhorn 14-003"));
        assert!(references("no-such-rule/x").is_empty());
    }

    #[test]
    fn each_part_of_pdfua_has_its_own_clauses() {
        let clauses_of = |id, part, standards: &[&str]| {
            let standards: Vec<String> = standards.iter().map(|s| s.to_string()).collect();
            references_for(id, part, &standards).collect::<Vec<_>>()
        };
        let clauses = |id, part| clauses_of(id, part, &["pdfua", "wcag"]);
        let of_part_1 = ["ISO 14289-1:2014, 7.4.2", "Matterhorn 14-003"];
        assert_eq!(clauses("heading-levels/skipped", 1)[..2], of_part_1);
        assert_eq!(clauses("heading-levels/skipped", 2), ["WCAG 2.2, 1.3.1"]);
        assert!(!is_in_part_2("heading-levels/skipped"));
        assert_eq!(
            clauses("figure-alt/missing", 2),
            ["ISO 14289-2:2024, 8.2.5.28.2", "WCAG 2.2, 1.1.1"]
        );
        assert!(is_in_part_2("figure-alt/missing"));
        assert_eq!(
            clauses_of("heading-levels/skipped", 1, &["pdfua"]),
            of_part_1
        );
        assert!(clauses("toc-reference/missing", 1).is_empty());
        for rule in ADVICE {
            assert!(
                !references(rule).is_empty() && !is_in_part_2(rule),
                "{rule}"
            );
        }
    }
}
