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

/// Returns the standards clauses behind an issue id or rule name, most specific first. A finding
/// that is about other clauses than the rest of its rule has its own entry.
pub fn references(id: &str) -> &'static [&'static str] {
    let find = |id: &str| RULES.binary_search_by(|(name, _)| (*name).cmp(id));
    find(id)
        .or_else(|_| find(rule_of(id)))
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
    ("actual-text", &["WCAG 2.2, 1.3.1 (A)"]),
    (
        "actual-text-language",
        &[
            "ISO 14289-1:2014, 7.2",
            "Matterhorn 11-002",
            "WCAG 2.2, 3.1.2 (AA)",
            "ISO 14289-2:2024, 8.4.4",
        ],
    ),
    ("actual-text/encoding", &["WCAG 2.2, 1.1.1 (A)"]),
    ("actual-text/private-use", &["WCAG 2.2, 1.1.1 (A)"]),
    ("actual-text/replacement", &["WCAG 2.2, 1.1.1 (A)"]),
    (
        "alt-language",
        &[
            "ISO 14289-1:2014, 7.2",
            "Matterhorn 11-002",
            "WCAG 2.2, 3.1.2 (AA)",
            "ISO 14289-2:2024, 8.4.4",
        ],
    ),
    ("alt-quality", &["WCAG 2.2, 1.1.1 (A)"]),
    (
        "annotation-alt",
        &[
            "ISO 14289-1:2014, 7.18.1",
            "Matterhorn 28-004",
            "WCAG 2.2, 1.1.1 (A)",
            "ISO 14289-2:2024, 8.9.4.2",
        ],
    ),
    (
        "annotation-language",
        &[
            "ISO 14289-1:2014, 7.2",
            "Matterhorn 11-004",
            "WCAG 2.2, 3.1.2 (AA)",
            "ISO 14289-2:2024, 8.4.4",
        ],
    ),
    (
        "annotation-tagging",
        &[
            "ISO 14289-1:2014, 7.18.1",
            "Matterhorn 28-002",
            "WCAG 2.2, 1.3.1 (A)",
            "ISO 14289-2:2024, 8.9.2.3",
        ],
    ),
    ("annotation-type", &["ISO 14289-2:2024, 8.9.2.4.11"]),
    (
        "annotation-type/missing",
        &[
            "ISO 14289-1:2014, 6.1",
            "ISO 32000-1:2008, 12.5.2",
            "ISO 14289-2:2024, 6.1",
        ],
    ),
    (
        "annotations",
        &[
            "ISO 14289-1:2014, 7.18.1",
            "ISO 32000-1:2008, 12.5.2",
            "ISO 14289-2:2024, 8.9.2.3",
        ],
    ),
    (
        "article-thread",
        &["ISO 14289-1:2014, 7.12", "Matterhorn 22-001"],
    ),
    (
        "artifact-nesting",
        &[
            "ISO 14289-1:2014, 7.1",
            "Matterhorn 01-003",
            "ISO 14289-2:2024, 8.2.2",
        ],
    ),
    (
        "artifact-text",
        &["Matterhorn 01-002", "WCAG 2.2, 1.3.1 (A)"],
    ),
    ("blank-element", &["Matterhorn 01-006"]),
    (
        "bookmark-destination",
        &["ISO 32000-1:2008, 12.3.2", "ISO 32000-1:2008, 12.3.3"],
    ),
    (
        "bookmark-language",
        &[
            "ISO 14289-1:2014, 7.2",
            "Matterhorn 11-003",
            "WCAG 2.2, 3.1.2 (AA)",
            "ISO 14289-2:2024, 8.4.4",
        ],
    ),
    ("bookmarks", &["WCAG 2.2, 2.4.5 (AA)"]),
    ("change-on-focus", &["WCAG 2.2, 3.2.1 (A)"]),
    ("change-on-input", &["WCAG 2.2, 3.2.2 (A)"]),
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
            "WCAG 2.2, 1.3.1 (A)",
            "ISO 14289-2:2024, 8.2.2",
        ],
    ),
    (
        "decorative-text",
        &["Matterhorn 01-006", "WCAG 2.2, 1.1.1 (A)"],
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
            "WCAG 2.2, 2.4.2 (A)",
            "ISO 14289-2:2024, 8.11.1",
        ],
    ),
    (
        "drawn-checkbox",
        &["Matterhorn 13-001", "WCAG 2.2, 1.1.1 (A)"],
    ),
    ("drawn-icon", &["Matterhorn 13-001", "WCAG 2.2, 1.1.1 (A)"]),
    (
        "drawn-text",
        &[
            "Matterhorn 13-001",
            "WCAG 2.2, 1.1.1 (A)",
            "WCAG 2.2, 1.4.5 (AA)",
        ],
    ),
    (
        "drawn-text/inline-figure",
        &["Matterhorn 13-008", "WCAG 2.2, 1.4.5 (AA)"],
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
            "WCAG 2.2, 1.3.1 (A)",
        ],
    ),
    (
        "expansion-language",
        &[
            "ISO 14289-1:2014, 7.2",
            "Matterhorn 11-002",
            "WCAG 2.2, 3.1.2 (AA)",
            "ISO 14289-2:2024, 8.4.4",
        ],
    ),
    ("field-label", &["ISO 14289-2:2024, 8.10.2.3"]),
    (
        "field-name",
        &[
            "ISO 14289-1:2014, 7.18.1",
            "Matterhorn 28-005",
            "WCAG 2.2, 4.1.2 (A)",
        ],
    ),
    (
        "field-name-language",
        &[
            "ISO 14289-1:2014, 7.2",
            "Matterhorn 11-005",
            "WCAG 2.2, 3.1.2 (AA)",
            "ISO 14289-2:2024, 8.4.4",
        ],
    ),
    ("field-name-quality", &["WCAG 2.2, 4.1.2 (A)"]),
    ("field-outline", &["WCAG 2.2, 1.4.11 (AA)"]),
    (
        "figure-alt",
        &[
            "ISO 14289-1:2014, 7.3",
            "Matterhorn 13-004",
            "WCAG 2.2, 1.1.1 (A)",
            "ISO 14289-2:2024, 8.2.5.28.2",
        ],
    ),
    ("figure-background", &["WCAG 2.2, 1.1.1 (A)"]),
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
        "font-glyphs/missing",
        &[
            "ISO 14289-1:2014, 7.21.4.1",
            "Matterhorn 31-011",
            "ISO 14289-2:2024, 8.4.5.9",
        ],
    ),
    (
        "font-glyphs/notdef",
        &[
            "ISO 14289-1:2014, 7.21.8",
            "Matterhorn 31-030",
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
        "font-subset/charset-extra",
        &[
            "ISO 14289-1:2014, 7.21.4.2",
            "Matterhorn 31-013",
            "ISO 32000-1:2008, 9.8",
        ],
    ),
    (
        "font-subset/charset-incomplete",
        &[
            "ISO 14289-1:2014, 7.21.4.2",
            "Matterhorn 31-012",
            "ISO 32000-1:2008, 9.8",
        ],
    ),
    (
        "font-subset/cidset-extra",
        &[
            "ISO 14289-1:2014, 7.21.4.2",
            "Matterhorn 31-015",
            "ISO 32000-1:2008, 9.8",
        ],
    ),
    (
        "font-subset/cidset-incomplete",
        &[
            "ISO 14289-1:2014, 7.21.4.2",
            "Matterhorn 31-014",
            "ISO 32000-1:2008, 9.8",
        ],
    ),
    (
        "font-widths",
        &[
            "ISO 14289-1:2014, 7.21.5",
            "Matterhorn 31-016",
            "ISO 14289-2:2024, 8.4.5.6",
        ],
    ),
    (
        "form-element",
        &["ISO 14289-1:2014, 7.18.4", "ISO 32000-1:2008, 14.8.4.5"],
    ),
    (
        "form-element/no-field",
        &[
            "ISO 14289-1:2014, 7.18.4",
            "Matterhorn 24-001",
            "ISO 32000-1:2008, 14.8.4.5",
        ],
    ),
    (
        "form-element/several-widgets",
        &["ISO 14289-1:2014, 7.18.4", "ISO 14289-2:2024, 8.10.1"],
    ),
    (
        "formula-alt",
        &[
            "ISO 14289-1:2014, 7.7",
            "Matterhorn 17-002",
            "WCAG 2.2, 1.1.1 (A)",
        ],
    ),
    (
        "header-cells",
        &[
            "ISO 14289-1:2014, 7.5",
            "Matterhorn 15-003",
            "WCAG 2.2, 1.3.1 (A)",
            "ISO 14289-2:2024, 8.2.5.26",
        ],
    ),
    (
        "header-cells/contradictory-scope",
        &[
            "ISO 14289-1:2014, 7.5",
            "Matterhorn 15-005",
            "WCAG 2.2, 1.3.1 (A)",
            "ISO 14289-2:2024, 8.2.5.26",
        ],
    ),
    (
        "heading-levels",
        &[
            "ISO 14289-1:2014, 7.4.2",
            "Matterhorn 14-003",
            "WCAG 2.2, 1.3.1 (A)",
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
            "WCAG 2.2, 1.3.1 (A)",
        ],
    ),
    (
        "heading-style",
        &["ISO 14289-1:2014, 7.4.4", "Matterhorn 14-007"],
    ),
    (
        "heading-text",
        &[
            "Matterhorn 01-006",
            "WCAG 2.2, 1.3.1 (A)",
            "WCAG 2.2, 2.4.6 (AA)",
        ],
    ),
    ("heading-type", &["ISO 14289-2:2024, 8.2.5.12"]),
    ("headings", &["Matterhorn 14-001", "WCAG 2.2, 2.4.6 (AA)"]),
    ("hidden-annotation", &["ISO 14289-2:2024, 8.9.2.2"]),
    (
        "language-script",
        &[
            "Matterhorn 11-007",
            "WCAG 2.2, 3.1.1 (A)",
            "WCAG 2.2, 3.1.2 (AA)",
        ],
    ),
    (
        "language-words",
        &[
            "Matterhorn 11-007",
            "WCAG 2.2, 3.1.1 (A)",
            "WCAG 2.2, 3.1.2 (AA)",
        ],
    ),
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
    ("link-area", &["Matterhorn 01-006", "WCAG 2.2, 2.4.4 (A)"]),
    ("link-color", &["WCAG 2.2, 1.4.1 (A)"]),
    (
        "link-description",
        &[
            "ISO 14289-1:2014, 7.18.5",
            "Matterhorn 28-012",
            "ISO 32000-1:2008, 14.9.3",
        ],
    ),
    (
        "link-destination",
        &["ISO 32000-1:2008, 12.3.2", "ISO 32000-1:2008, 12.6.4.2"],
    ),
    (
        "link-map",
        &["ISO 14289-1:2014, 7.18.5", "Matterhorn 28-013"],
    ),
    ("link-name", &["WCAG 2.2, 4.1.2 (A)", "WCAG 2.2, 2.4.4 (A)"]),
    (
        "link-tagging",
        &[
            "ISO 14289-1:2014, 7.18.5",
            "Matterhorn 28-011",
            "WCAG 2.2, 1.3.1 (A)",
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
            "WCAG 2.2, 1.3.1 (A)",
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
            "WCAG 2.2, 1.3.1 (A)",
            "ISO 14289-2:2024, 8.2.5.25",
        ],
    ),
    ("math-tagging", &["ISO 14289-2:2024, 8.2.5.29"]),
    (
        "math-tagging/plain-text",
        &[
            "ISO 14289-1:2014, 7.7",
            "ISO 14289-2:2024, 8.2.5.29",
            "WCAG 2.2, 1.3.1 (A)",
        ],
    ),
    (
        "media",
        &[
            "ISO 14289-1:2014, 7.1",
            "Matterhorn 03-002",
            "Matterhorn 05-001",
            "WCAG 2.2, 1.2.1 (A)",
            "WCAG 2.2, 1.2.2 (A)",
            "WCAG 2.2, 1.2.3 (A)",
            "WCAG 2.2, 1.2.5 (AA)",
            "WCAG 2.2, 2.3.1 (A)",
        ],
    ),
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
        "media/beep",
        &["ISO 14289-1:2014, 7.1", "Matterhorn 05-003"],
    ),
    (
        "media/sound",
        &[
            "ISO 14289-1:2014, 7.1",
            "Matterhorn 05-002",
            "WCAG 2.2, 1.2.1 (A)",
        ],
    ),
    (
        "media/starts-by-itself",
        &["WCAG 2.2, 1.4.2 (A)", "WCAG 2.2, 2.2.2 (A)"],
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
            "ISO 14289-1:2014, 7.2",
            "Matterhorn 09-002",
            "ISO 32000-1:2008, 14.8.4",
            "ISO/TS 32005:2023",
            "WCAG 2.2, 1.3.1 (A)",
        ],
    ),
    (
        "nesting-Art",
        &[
            "ISO 14289-1:2014, 7.2",
            "Matterhorn 09-002",
            "ISO 32000-1:2008, 14.8.4",
            "ISO/TS 32005:2023",
            "WCAG 2.2, 1.3.1 (A)",
        ],
    ),
    (
        "nesting-BibEntry",
        &[
            "ISO 14289-1:2014, 7.2",
            "Matterhorn 09-002",
            "ISO 32000-1:2008, 14.8.4",
            "ISO/TS 32005:2023",
            "WCAG 2.2, 1.3.1 (A)",
        ],
    ),
    (
        "nesting-BlockQuote",
        &[
            "ISO 14289-1:2014, 7.2",
            "Matterhorn 09-002",
            "ISO 32000-1:2008, 14.8.4",
            "ISO/TS 32005:2023",
            "WCAG 2.2, 1.3.1 (A)",
        ],
    ),
    (
        "nesting-Caption",
        &[
            "ISO 14289-1:2014, 7.2",
            "Matterhorn 09-002",
            "ISO 32000-1:2008, 14.8.4",
            "ISO/TS 32005:2023",
            "WCAG 2.2, 1.3.1 (A)",
        ],
    ),
    (
        "nesting-Code",
        &[
            "ISO 14289-1:2014, 7.2",
            "Matterhorn 09-002",
            "ISO 32000-1:2008, 14.8.4",
            "ISO/TS 32005:2023",
            "WCAG 2.2, 1.3.1 (A)",
        ],
    ),
    (
        "nesting-Div",
        &[
            "ISO 14289-1:2014, 7.2",
            "Matterhorn 09-002",
            "ISO 32000-1:2008, 14.8.4",
            "ISO/TS 32005:2023",
            "WCAG 2.2, 1.3.1 (A)",
        ],
    ),
    (
        "nesting-Document",
        &[
            "ISO 14289-1:2014, 7.2",
            "Matterhorn 09-002",
            "ISO 32000-1:2008, 14.8.4",
            "ISO/TS 32005:2023",
            "WCAG 2.2, 1.3.1 (A)",
        ],
    ),
    (
        "nesting-Figure",
        &[
            "ISO 14289-1:2014, 7.2",
            "Matterhorn 09-002",
            "ISO 32000-1:2008, 14.8.4",
            "ISO/TS 32005:2023",
            "WCAG 2.2, 1.3.1 (A)",
        ],
    ),
    (
        "nesting-Form",
        &[
            "ISO 14289-1:2014, 7.2",
            "Matterhorn 09-002",
            "ISO 32000-1:2008, 14.8.4",
            "ISO/TS 32005:2023",
            "WCAG 2.2, 1.3.1 (A)",
        ],
    ),
    (
        "nesting-Formula",
        &[
            "ISO 14289-1:2014, 7.2",
            "Matterhorn 09-002",
            "ISO 32000-1:2008, 14.8.4",
            "ISO/TS 32005:2023",
            "WCAG 2.2, 1.3.1 (A)",
        ],
    ),
    (
        "nesting-H",
        &[
            "ISO 14289-1:2014, 7.2",
            "Matterhorn 09-002",
            "ISO 32000-1:2008, 14.8.4",
            "ISO/TS 32005:2023",
            "WCAG 2.2, 1.3.1 (A)",
        ],
    ),
    (
        "nesting-H1",
        &[
            "ISO 14289-1:2014, 7.2",
            "Matterhorn 09-002",
            "ISO 32000-1:2008, 14.8.4",
            "ISO/TS 32005:2023",
            "WCAG 2.2, 1.3.1 (A)",
        ],
    ),
    (
        "nesting-H2",
        &[
            "ISO 14289-1:2014, 7.2",
            "Matterhorn 09-002",
            "ISO 32000-1:2008, 14.8.4",
            "ISO/TS 32005:2023",
            "WCAG 2.2, 1.3.1 (A)",
        ],
    ),
    (
        "nesting-H3",
        &[
            "ISO 14289-1:2014, 7.2",
            "Matterhorn 09-002",
            "ISO 32000-1:2008, 14.8.4",
            "ISO/TS 32005:2023",
            "WCAG 2.2, 1.3.1 (A)",
        ],
    ),
    (
        "nesting-H4",
        &[
            "ISO 14289-1:2014, 7.2",
            "Matterhorn 09-002",
            "ISO 32000-1:2008, 14.8.4",
            "ISO/TS 32005:2023",
            "WCAG 2.2, 1.3.1 (A)",
        ],
    ),
    (
        "nesting-H5",
        &[
            "ISO 14289-1:2014, 7.2",
            "Matterhorn 09-002",
            "ISO 32000-1:2008, 14.8.4",
            "ISO/TS 32005:2023",
            "WCAG 2.2, 1.3.1 (A)",
        ],
    ),
    (
        "nesting-H6",
        &[
            "ISO 14289-1:2014, 7.2",
            "Matterhorn 09-002",
            "ISO 32000-1:2008, 14.8.4",
            "ISO/TS 32005:2023",
            "WCAG 2.2, 1.3.1 (A)",
        ],
    ),
    (
        "nesting-Index",
        &[
            "ISO 14289-1:2014, 7.2",
            "Matterhorn 09-002",
            "ISO 32000-1:2008, 14.8.4",
            "ISO/TS 32005:2023",
            "WCAG 2.2, 1.3.1 (A)",
        ],
    ),
    (
        "nesting-L",
        &[
            "ISO 14289-1:2014, 7.2",
            "Matterhorn 09-005",
            "ISO 32000-1:2008, 14.8.4",
            "ISO/TS 32005:2023",
            "WCAG 2.2, 1.3.1 (A)",
        ],
    ),
    (
        "nesting-LBody",
        &[
            "ISO 14289-1:2014, 7.2",
            "Matterhorn 09-005",
            "ISO 32000-1:2008, 14.8.4",
            "ISO/TS 32005:2023",
            "WCAG 2.2, 1.3.1 (A)",
        ],
    ),
    (
        "nesting-LI",
        &[
            "ISO 14289-1:2014, 7.2",
            "Matterhorn 09-005",
            "ISO 32000-1:2008, 14.8.4",
            "ISO/TS 32005:2023",
            "WCAG 2.2, 1.3.1 (A)",
        ],
    ),
    (
        "nesting-Lbl",
        &[
            "ISO 14289-1:2014, 7.2",
            "Matterhorn 09-005",
            "ISO 32000-1:2008, 14.8.4",
            "ISO/TS 32005:2023",
            "WCAG 2.2, 1.3.1 (A)",
        ],
    ),
    (
        "nesting-Link",
        &[
            "ISO 14289-1:2014, 7.2",
            "Matterhorn 09-002",
            "ISO 32000-1:2008, 14.8.4",
            "ISO/TS 32005:2023",
            "WCAG 2.2, 1.3.1 (A)",
        ],
    ),
    (
        "nesting-Note",
        &[
            "ISO 14289-1:2014, 7.2",
            "Matterhorn 09-002",
            "ISO 32000-1:2008, 14.8.4",
            "ISO/TS 32005:2023",
            "WCAG 2.2, 1.3.1 (A)",
        ],
    ),
    (
        "nesting-P",
        &[
            "ISO 14289-1:2014, 7.2",
            "Matterhorn 09-002",
            "ISO 32000-1:2008, 14.8.4",
            "ISO/TS 32005:2023",
            "WCAG 2.2, 1.3.1 (A)",
        ],
    ),
    (
        "nesting-Part",
        &[
            "ISO 14289-1:2014, 7.2",
            "Matterhorn 09-002",
            "ISO 32000-1:2008, 14.8.4",
            "ISO/TS 32005:2023",
            "WCAG 2.2, 1.3.1 (A)",
        ],
    ),
    (
        "nesting-Private",
        &[
            "ISO 14289-1:2014, 7.2",
            "Matterhorn 09-002",
            "ISO 32000-1:2008, 14.8.4",
            "ISO/TS 32005:2023",
            "WCAG 2.2, 1.3.1 (A)",
        ],
    ),
    (
        "nesting-Quote",
        &[
            "ISO 14289-1:2014, 7.2",
            "Matterhorn 09-002",
            "ISO 32000-1:2008, 14.8.4",
            "ISO/TS 32005:2023",
            "WCAG 2.2, 1.3.1 (A)",
        ],
    ),
    (
        "nesting-RB",
        &[
            "ISO 14289-1:2014, 7.2",
            "Matterhorn 09-007",
            "ISO 32000-1:2008, 14.8.4",
            "ISO/TS 32005:2023",
            "WCAG 2.2, 1.3.1 (A)",
        ],
    ),
    (
        "nesting-RP",
        &[
            "ISO 14289-1:2014, 7.2",
            "Matterhorn 09-007",
            "ISO 32000-1:2008, 14.8.4",
            "ISO/TS 32005:2023",
            "WCAG 2.2, 1.3.1 (A)",
        ],
    ),
    (
        "nesting-RT",
        &[
            "ISO 14289-1:2014, 7.2",
            "Matterhorn 09-007",
            "ISO 32000-1:2008, 14.8.4",
            "ISO/TS 32005:2023",
            "WCAG 2.2, 1.3.1 (A)",
        ],
    ),
    (
        "nesting-Reference",
        &[
            "ISO 14289-1:2014, 7.2",
            "Matterhorn 09-002",
            "ISO 32000-1:2008, 14.8.4",
            "ISO/TS 32005:2023",
            "WCAG 2.2, 1.3.1 (A)",
        ],
    ),
    (
        "nesting-Ruby",
        &[
            "ISO 14289-1:2014, 7.2",
            "Matterhorn 09-007",
            "ISO 32000-1:2008, 14.8.4",
            "ISO/TS 32005:2023",
            "WCAG 2.2, 1.3.1 (A)",
        ],
    ),
    (
        "nesting-Sect",
        &[
            "ISO 14289-1:2014, 7.2",
            "Matterhorn 09-002",
            "ISO 32000-1:2008, 14.8.4",
            "ISO/TS 32005:2023",
            "WCAG 2.2, 1.3.1 (A)",
        ],
    ),
    (
        "nesting-Span",
        &[
            "ISO 14289-1:2014, 7.2",
            "Matterhorn 09-002",
            "ISO 32000-1:2008, 14.8.4",
            "ISO/TS 32005:2023",
            "WCAG 2.2, 1.3.1 (A)",
        ],
    ),
    (
        "nesting-TBody",
        &[
            "ISO 14289-1:2014, 7.2",
            "Matterhorn 09-004",
            "ISO 32000-1:2008, 14.8.4",
            "ISO/TS 32005:2023",
            "WCAG 2.2, 1.3.1 (A)",
        ],
    ),
    (
        "nesting-TD",
        &[
            "ISO 14289-1:2014, 7.2",
            "Matterhorn 09-004",
            "ISO 32000-1:2008, 14.8.4",
            "ISO/TS 32005:2023",
            "WCAG 2.2, 1.3.1 (A)",
        ],
    ),
    (
        "nesting-TFoot",
        &[
            "ISO 14289-1:2014, 7.2",
            "Matterhorn 09-004",
            "ISO 32000-1:2008, 14.8.4",
            "ISO/TS 32005:2023",
            "WCAG 2.2, 1.3.1 (A)",
        ],
    ),
    (
        "nesting-TH",
        &[
            "ISO 14289-1:2014, 7.2",
            "Matterhorn 09-004",
            "ISO 32000-1:2008, 14.8.4",
            "ISO/TS 32005:2023",
            "WCAG 2.2, 1.3.1 (A)",
        ],
    ),
    (
        "nesting-THead",
        &[
            "ISO 14289-1:2014, 7.2",
            "Matterhorn 09-004",
            "ISO 32000-1:2008, 14.8.4",
            "ISO/TS 32005:2023",
            "WCAG 2.2, 1.3.1 (A)",
        ],
    ),
    (
        "nesting-TOC",
        &[
            "ISO 14289-1:2014, 7.2",
            "Matterhorn 09-006",
            "ISO 32000-1:2008, 14.8.4",
            "ISO/TS 32005:2023",
            "WCAG 2.2, 1.3.1 (A)",
        ],
    ),
    (
        "nesting-TOCI",
        &[
            "ISO 14289-1:2014, 7.2",
            "Matterhorn 09-006",
            "ISO 32000-1:2008, 14.8.4",
            "ISO/TS 32005:2023",
            "WCAG 2.2, 1.3.1 (A)",
        ],
    ),
    (
        "nesting-TR",
        &[
            "ISO 14289-1:2014, 7.2",
            "Matterhorn 09-004",
            "ISO 32000-1:2008, 14.8.4",
            "ISO/TS 32005:2023",
            "WCAG 2.2, 1.3.1 (A)",
        ],
    ),
    (
        "nesting-Table",
        &[
            "ISO 14289-1:2014, 7.2",
            "Matterhorn 09-004",
            "ISO 32000-1:2008, 14.8.4",
            "ISO/TS 32005:2023",
            "WCAG 2.2, 1.3.1 (A)",
        ],
    ),
    (
        "nesting-WP",
        &[
            "ISO 14289-1:2014, 7.2",
            "Matterhorn 09-008",
            "ISO 32000-1:2008, 14.8.4",
            "ISO/TS 32005:2023",
            "WCAG 2.2, 1.3.1 (A)",
        ],
    ),
    (
        "nesting-WT",
        &[
            "ISO 14289-1:2014, 7.2",
            "Matterhorn 09-008",
            "ISO 32000-1:2008, 14.8.4",
            "ISO/TS 32005:2023",
            "WCAG 2.2, 1.3.1 (A)",
        ],
    ),
    (
        "nesting-Warichu",
        &[
            "ISO 14289-1:2014, 7.2",
            "Matterhorn 09-008",
            "ISO 32000-1:2008, 14.8.4",
            "ISO/TS 32005:2023",
            "WCAG 2.2, 1.3.1 (A)",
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
    (
        "note-reference",
        &["Matterhorn 19-002", "WCAG 2.2, 2.4.4 (A)"],
    ),
    (
        "note-tagging",
        &[
            "ISO 32000-1:2008, Table 338",
            "ISO 32000-2:2020, 14.8.4.7.2",
            "WCAG 2.2, 1.3.1 (A)",
        ],
    ),
    (
        "note-text",
        &[
            "ISO 32000-1:2008, Table 338",
            "ISO 32000-2:2020, 14.8.4.7.2",
            "WCAG 2.2, 1.3.1 (A)",
        ],
    ),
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
    ("page-language", &["WCAG 2.2, 3.1.1 (A)"]),
    (
        "page-tree",
        &[
            "ISO 14289-1:2014, 6.1",
            "ISO 32000-1:2008, 7.7.3",
            "ISO 14289-2:2024, 6.1",
        ],
    ),
    (
        "pagination-subtype",
        &["ISO 14289-1:2014, 7.8", "Matterhorn 18-002"],
    ),
    (
        "paragraph-text",
        &["Matterhorn 01-006", "WCAG 2.2, 1.3.1 (A)"],
    ),
    (
        "parent-tree",
        &[
            "ISO 14289-1:2014, 7.1",
            "ISO 32000-1:2008, 14.7.4.4",
            "ISO 14289-2:2024, 8.2.1",
        ],
    ),
    (
        "part-language",
        &[
            "ISO 14289-1:2014, 7.2",
            "ISO 32000-1:2008, 14.9.2",
            "WCAG 2.2, 3.1.2 (AA)",
            "ISO 14289-2:2024, 8.4.4",
        ],
    ),
    (
        "pdf-version",
        &["ISO 14289-1:2014, 6.1", "ISO 14289-2:2024, 6.1"],
    ),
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
        "printer-mark/content",
        &["ISO 14289-1:2014, 7.18.8", "Matterhorn 28-018"],
    ),
    (
        "printer-mark/not-checked",
        &["ISO 14289-1:2014, 7.18.8", "Matterhorn 28-018"],
    ),
    (
        "private-use",
        &["ISO 14289-2:2024, 8.4.3", "ISO 14289-2:2024, 8.6"],
    ),
    ("private-use/in-content", &["ISO 14289-2:2024, 8.4.3"]),
    (
        "reading-order",
        &[
            "ISO 14289-1:2014, 7.2",
            "Matterhorn 09-001",
            "WCAG 2.2, 1.3.2 (A)",
        ],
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
            "WCAG 2.2, 1.3.1 (A)",
        ],
    ),
    (
        "role-map-cycle",
        &[
            "ISO 14289-1:2014, 7.1",
            "Matterhorn 02-003",
            "ISO 14289-2:2024, 8.2.4",
            "WCAG 2.2, 1.3.1 (A)",
        ],
    ),
    (
        "role-map-meaning",
        &[
            "ISO 14289-1:2014, 7.1",
            "Matterhorn 02-002",
            "WCAG 2.2, 1.3.1 (A)",
        ],
    ),
    (
        "role-map-meaning/caption",
        &[
            "ISO 14289-1:2014, 7.3",
            "Matterhorn 02-002",
            "Matterhorn 13-003",
            "WCAG 2.2, 1.3.1 (A)",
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
        "running-header",
        &["ISO 14289-1:2014, 7.8", "Matterhorn 18-001"],
    ),
    (
        "scanned-page",
        &[
            "Matterhorn 08-001",
            "WCAG 2.2, 1.1.1 (A)",
            "WCAG 2.2, 1.4.5 (AA)",
        ],
    ),
    (
        "spaced-text",
        &["ISO 32000-1:2008, 14.9.4", "WCAG 2.2, 1.3.2 (A)"],
    ),
    (
        "struck-text",
        &["ISO 32000-1:2008, 14.9.4", "WCAG 2.2, 1.3.1 (A)"],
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
            "WCAG 2.2, 1.3.1 (A)",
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
            "WCAG 2.2, 2.4.3 (A)",
            "ISO 14289-2:2024, 8.9.3.3",
        ],
    ),
    (
        "table-cells",
        &[
            "Matterhorn 15-001",
            "WCAG 2.2, 1.3.1 (A)",
            "ISO 14289-2:2024, 8.2.5.26",
        ],
    ),
    (
        "table-cells/one-line",
        &["Matterhorn 15-004", "WCAG 2.2, 1.3.1 (A)"],
    ),
    (
        "table-shape",
        &[
            "ISO 14289-1:2014, 7.5",
            "WCAG 2.2, 1.3.1 (A)",
            "ISO 14289-2:2024, 8.2.5.26",
        ],
    ),
    (
        "table-tagging",
        &[
            "ISO 14289-1:2014, 7.5",
            "Matterhorn 01-006",
            "WCAG 2.2, 1.3.1 (A)",
        ],
    ),
    (
        "tag-suspects",
        &["ISO 14289-1:2014, 7.1", "Matterhorn 01-007"],
    ),
    (
        "tagged-drawing",
        &["Matterhorn 01-001", "WCAG 2.2, 1.1.1 (A)"],
    ),
    (
        "tagged-flag",
        &[
            "ISO 14289-1:2014, 6.2",
            "WCAG 2.2, 1.3.1 (A)",
            "ISO 14289-2:2024, 6.2",
        ],
    ),
    (
        "tagged-image",
        &["Matterhorn 13-001", "WCAG 2.2, 1.1.1 (A)"],
    ),
    (
        "tagged-nesting",
        &[
            "ISO 14289-1:2014, 7.1",
            "Matterhorn 01-004",
            "ISO 14289-2:2024, 8.2.2",
        ],
    ),
    ("text-alt", &["WCAG 2.2, 1.1.1 (A)"]),
    ("text-contrast", &["WCAG 2.2, 1.4.3 (AA)"]),
    ("text-contrast/below-aaa", &["WCAG 2.2, 1.4.6 (AAA)"]),
    (
        "text-language",
        &[
            "ISO 14289-1:2014, 7.2",
            "Matterhorn 11-001",
            "WCAG 2.2, 3.1.2 (AA)",
            "ISO 14289-2:2024, 8.4.4",
        ],
    ),
    ("time-limit", &["WCAG 2.2, 2.2.1 (A)"]),
    (
        "time-limit/script",
        &[
            "Matterhorn 03-003",
            "Matterhorn 29-001",
            "WCAG 2.2, 2.2.1 (A)",
        ],
    ),
    (
        "title-display",
        &[
            "ISO 14289-1:2014, 7.1",
            "Matterhorn 07-001",
            "Matterhorn 07-002",
            "WCAG 2.2, 2.4.2 (A)",
            "ISO 14289-2:2024, 8.11.2",
        ],
    ),
    (
        "title-quality",
        &["Matterhorn 06-004", "WCAG 2.2, 2.4.2 (A)"],
    ),
    ("toc-link", &["WCAG 2.2, 2.4.5 (AA)"]),
    ("toc-reference", &["ISO 14289-2:2024, 8.2.5.8"]),
    (
        "toc-tagging",
        &[
            "ISO 14289-1:2014, 7.1",
            "Matterhorn 01-006",
            "WCAG 2.2, 1.3.1 (A)",
        ],
    ),
    ("toc-target", &["WCAG 2.2, 2.4.4 (A)"]),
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
        "truetype-cmap/ambiguous",
        &[
            "ISO 14289-1:2014, 7.21.6",
            "Matterhorn 31-026",
            "ISO 32000-1:2008, 9.6.6.4",
            "ISO 14289-2:2024, 8.4.5.7",
        ],
    ),
    (
        "truetype-cmap/no-unicode",
        &[
            "ISO 14289-1:2014, 7.21.6",
            "Matterhorn 31-023",
            "ISO 32000-1:2008, 9.6.6.4",
            "ISO 14289-2:2024, 8.4.5.7",
        ],
    ),
    (
        "truetype-cmap/none",
        &[
            "ISO 14289-1:2014, 7.21.6",
            "Matterhorn 31-017",
            "Matterhorn 31-025",
            "ISO 32000-1:2008, 9.6.6.4",
            "ISO 14289-2:2024, 8.4.5.7",
        ],
    ),
    (
        "truetype-encoding",
        &[
            "ISO 14289-1:2014, 7.21.6",
            "Matterhorn 31-019",
            "Matterhorn 31-020",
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
            "WCAG 2.2, 1.1.1 (A)",
        ],
    ),
    (
        "unicode-mapping/dingbats",
        &[
            "ISO 14289-1:2014, 7.21.7",
            "Matterhorn 31-027",
            "ISO 32000-1:2008, 9.10.2",
            "ISO 14289-2:2024, 8.4.5.8",
        ],
    ),
    (
        "unicode-mapping/invalid",
        &[
            "ISO 14289-1:2014, 7.21.7",
            "Matterhorn 31-028",
            "Matterhorn 31-029",
            "ISO 14289-2:2024, 8.4.5.8",
            "WCAG 2.2, 1.1.1 (A)",
        ],
    ),
    ("unicode-mapping/other-character", &["WCAG 2.2, 1.1.1 (A)"]),
    ("unicode-mapping/other-letters", &["WCAG 2.2, 1.1.1 (A)"]),
    ("unicode-mapping/private-use", &["WCAG 2.2, 1.1.1 (A)"]),
    ("unicode-mapping/replacement", &["WCAG 2.2, 1.1.1 (A)"]),
    ("url-text", &["WCAG 2.2, 2.4.4 (A)"]),
    ("widget-size", &["ISO 14289-2:2024, 8.9.2.4.13"]),
    (
        "widget-tagging",
        &[
            "ISO 14289-1:2014, 7.18.4",
            "Matterhorn 28-010",
            "WCAG 2.2, 1.3.1 (A)",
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
            // A finding with clauses of its own is listed next to its rule.
            if rule.contains(SEPARATOR) {
                let has_rule = RULES.iter().any(|(id, _)| *id == rule_of(rule));
                assert!(has_rule, "{rule} belongs to no rule");
            }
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
        assert_eq!(
            clauses("heading-levels/skipped", 2),
            ["WCAG 2.2, 1.3.1 (A)"]
        );
        assert!(!is_in_part_2("heading-levels/skipped"));
        assert_eq!(
            clauses("figure-alt/missing", 2),
            ["ISO 14289-2:2024, 8.2.5.28.2", "WCAG 2.2, 1.1.1 (A)"]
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
