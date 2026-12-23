// Copyright 2026 Matias Miranda Noriega (NullPtrError)
// SPDX-License-Identifier: MPL-2.0

//! PAVE's issue vocabulary.
//!
//! Every finding id has the form `<rule>/<finding>`. A rule is one requirement, named in
//! plain words; a finding is one way a document can miss it. `<rule>/incomplete` means the
//! rule stopped early because the file is damaged. Each rule lists the clauses it comes from,
//! and reports carry them in `issues[].references`.

/// Separates the rule from the finding in an issue id.
pub const SEPARATOR: char = '/';

/// Finding suffix for a rule that could not run to the end.
pub const INCOMPLETE: &str = "incomplete";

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

/// Every rule with its source clauses, sorted by name for binary search.
pub const RULES: &[(&str, &[&str])] = &[
    (
        "actual-text-language",
        &[
            "ISO 14289-1:2014, 7.2",
            "Matterhorn 11-002",
            "WCAG 2.2, 3.1.2",
        ],
    ),
    (
        "alt-language",
        &[
            "ISO 14289-1:2014, 7.2",
            "Matterhorn 11-002",
            "WCAG 2.2, 3.1.2",
        ],
    ),
    ("alt-quality", &["WCAG 2.2, 1.1.1"]),
    (
        "annotation-alt",
        &[
            "ISO 14289-1:2014, 7.18.1",
            "Matterhorn 28-004",
            "WCAG 2.2, 1.1.1",
        ],
    ),
    (
        "annotation-language",
        &[
            "ISO 14289-1:2014, 7.2",
            "Matterhorn 11-004",
            "WCAG 2.2, 3.1.2",
        ],
    ),
    (
        "annotation-tagging",
        &[
            "ISO 14289-1:2014, 7.18.1",
            "Matterhorn 28-002",
            "WCAG 2.2, 1.3.1",
        ],
    ),
    (
        "artifact-nesting",
        &["ISO 14289-1:2014, 7.1", "Matterhorn 01-003"],
    ),
    ("artifact-text", &["Matterhorn 01-002", "WCAG 2.2, 1.3.1"]),
    ("blank-element", &["Matterhorn 01-006"]),
    (
        "bookmark-language",
        &[
            "ISO 14289-1:2014, 7.2",
            "Matterhorn 11-003",
            "WCAG 2.2, 3.1.2",
        ],
    ),
    ("bookmarks", &["WCAG 2.2, 2.4.5"]),
    (
        "cid-ordering",
        &["ISO 14289-1:2014, 7.21.3.1", "Matterhorn 31-002"],
    ),
    (
        "cid-registry",
        &["ISO 14289-1:2014, 7.21.3.1", "Matterhorn 31-001"],
    ),
    (
        "cid-supplement",
        &["ISO 14289-1:2014, 7.21.3.1", "Matterhorn 31-003"],
    ),
    (
        "cid-to-gid-map",
        &[
            "ISO 14289-1:2014, 7.21.3.2",
            "Matterhorn 31-004",
            "Matterhorn 31-005",
        ],
    ),
    (
        "cmap-embedding",
        &["ISO 14289-1:2014, 7.21.3.3", "Matterhorn 31-006"],
    ),
    (
        "cmap-parent",
        &["ISO 14289-1:2014, 7.21.3.3", "Matterhorn 31-008"],
    ),
    (
        "cmap-writing-mode",
        &["ISO 14289-1:2014, 7.21.3.3", "Matterhorn 31-007"],
    ),
    (
        "content-placement",
        &[
            "ISO 14289-1:2014, 7.1",
            "Matterhorn 09-002",
            "ISO 32000-1:2008, 14.8.4",
        ],
    ),
    (
        "content-tagging",
        &[
            "ISO 14289-1:2014, 7.1",
            "Matterhorn 01-005",
            "WCAG 2.2, 1.3.1",
        ],
    ),
    (
        "document-language",
        &["ISO 14289-1:2014, 7.2", "ISO 32000-1:2008, 14.9.2"],
    ),
    (
        "document-title",
        &[
            "ISO 14289-1:2014, 7.1",
            "Matterhorn 06-003",
            "WCAG 2.2, 2.4.2",
        ],
    ),
    (
        "embedded-file-name",
        &["ISO 14289-1:2014, 7.11", "Matterhorn 21-001"],
    ),
    (
        "encryption-access",
        &["ISO 14289-1:2014, 7.16", "Matterhorn 26-002"],
    ),
    (
        "expansion-language",
        &[
            "ISO 14289-1:2014, 7.2",
            "Matterhorn 11-002",
            "WCAG 2.2, 3.1.2",
        ],
    ),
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
        ],
    ),
    (
        "figure-alt",
        &[
            "ISO 14289-1:2014, 7.3",
            "Matterhorn 13-004",
            "WCAG 2.2, 1.1.1",
        ],
    ),
    (
        "figure-bbox",
        &["ISO 14289-1:2014, 7.3", "ISO 32000-1:2008, 14.8.5.4.3"],
    ),
    (
        "file-syntax",
        &["ISO 14289-1:2014, 6.1", "ISO 32000-1:2008"],
    ),
    (
        "font-embedding",
        &["ISO 14289-1:2014, 7.21.4.1", "Matterhorn 31-009"],
    ),
    (
        "font-glyphs",
        &["ISO 14289-1:2014, 7.21.4.1", "ISO 14289-1:2014, 7.21.8"],
    ),
    (
        "font-program",
        &["ISO 14289-1:2014, 7.21.4.1", "ISO 32000-1:2008, 9.9"],
    ),
    (
        "font-subset",
        &["ISO 14289-1:2014, 7.21.4.2", "ISO 32000-1:2008, 9.8"],
    ),
    ("font-widths", &["ISO 14289-1:2014, 7.21.5"]),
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
    ("headings", &["Matterhorn 14-001", "WCAG 2.2, 2.4.6"]),
    (
        "layer-auto-state",
        &["ISO 14289-1:2014, 7.10", "Matterhorn 20-003"],
    ),
    (
        "layer-name",
        &[
            "ISO 14289-1:2014, 7.10",
            "Matterhorn 20-001",
            "Matterhorn 20-002",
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
    (
        "link-tagging",
        &[
            "ISO 14289-1:2014, 7.18.5",
            "Matterhorn 28-011",
            "WCAG 2.2, 1.3.1",
        ],
    ),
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
        ],
    ),
    (
        "list-tagging",
        &[
            "ISO 14289-1:2014, 7.6",
            "Matterhorn 16-003",
            "WCAG 2.2, 1.3.1",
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
        "metadata-language",
        &["ISO 14289-1:2014, 7.2", "Matterhorn 11-006"],
    ),
    (
        "nesting-Annot",
        &["Matterhorn 09-002", "ISO 32000-1:2008, 14.8.4"],
    ),
    (
        "nesting-Art",
        &["Matterhorn 09-002", "ISO 32000-1:2008, 14.8.4"],
    ),
    (
        "nesting-BibEntry",
        &["Matterhorn 09-002", "ISO 32000-1:2008, 14.8.4"],
    ),
    (
        "nesting-BlockQuote",
        &["Matterhorn 09-002", "ISO 32000-1:2008, 14.8.4"],
    ),
    (
        "nesting-Caption",
        &["Matterhorn 09-002", "ISO 32000-1:2008, 14.8.4"],
    ),
    (
        "nesting-Code",
        &["Matterhorn 09-002", "ISO 32000-1:2008, 14.8.4"],
    ),
    (
        "nesting-Div",
        &["Matterhorn 09-002", "ISO 32000-1:2008, 14.8.4"],
    ),
    (
        "nesting-Document",
        &["Matterhorn 09-002", "ISO 32000-1:2008, 14.8.4"],
    ),
    (
        "nesting-Figure",
        &["Matterhorn 09-002", "ISO 32000-1:2008, 14.8.4"],
    ),
    (
        "nesting-Form",
        &["Matterhorn 09-002", "ISO 32000-1:2008, 14.8.4"],
    ),
    (
        "nesting-Formula",
        &["Matterhorn 09-002", "ISO 32000-1:2008, 14.8.4"],
    ),
    (
        "nesting-H",
        &["Matterhorn 09-002", "ISO 32000-1:2008, 14.8.4"],
    ),
    (
        "nesting-H1",
        &["Matterhorn 09-002", "ISO 32000-1:2008, 14.8.4"],
    ),
    (
        "nesting-H2",
        &["Matterhorn 09-002", "ISO 32000-1:2008, 14.8.4"],
    ),
    (
        "nesting-H3",
        &["Matterhorn 09-002", "ISO 32000-1:2008, 14.8.4"],
    ),
    (
        "nesting-H4",
        &["Matterhorn 09-002", "ISO 32000-1:2008, 14.8.4"],
    ),
    (
        "nesting-H5",
        &["Matterhorn 09-002", "ISO 32000-1:2008, 14.8.4"],
    ),
    (
        "nesting-H6",
        &["Matterhorn 09-002", "ISO 32000-1:2008, 14.8.4"],
    ),
    (
        "nesting-Index",
        &["Matterhorn 09-002", "ISO 32000-1:2008, 14.8.4"],
    ),
    (
        "nesting-L",
        &["Matterhorn 09-005", "ISO 32000-1:2008, 14.8.4"],
    ),
    (
        "nesting-LBody",
        &["Matterhorn 09-005", "ISO 32000-1:2008, 14.8.4"],
    ),
    (
        "nesting-LI",
        &["Matterhorn 09-005", "ISO 32000-1:2008, 14.8.4"],
    ),
    (
        "nesting-Lbl",
        &["Matterhorn 09-005", "ISO 32000-1:2008, 14.8.4"],
    ),
    (
        "nesting-Link",
        &["Matterhorn 09-002", "ISO 32000-1:2008, 14.8.4"],
    ),
    (
        "nesting-Note",
        &["Matterhorn 09-002", "ISO 32000-1:2008, 14.8.4"],
    ),
    (
        "nesting-P",
        &["Matterhorn 09-002", "ISO 32000-1:2008, 14.8.4"],
    ),
    (
        "nesting-Part",
        &["Matterhorn 09-002", "ISO 32000-1:2008, 14.8.4"],
    ),
    (
        "nesting-Private",
        &["Matterhorn 09-002", "ISO 32000-1:2008, 14.8.4"],
    ),
    (
        "nesting-Quote",
        &["Matterhorn 09-002", "ISO 32000-1:2008, 14.8.4"],
    ),
    (
        "nesting-RB",
        &["Matterhorn 09-007", "ISO 32000-1:2008, 14.8.4"],
    ),
    (
        "nesting-RP",
        &["Matterhorn 09-007", "ISO 32000-1:2008, 14.8.4"],
    ),
    (
        "nesting-RT",
        &["Matterhorn 09-007", "ISO 32000-1:2008, 14.8.4"],
    ),
    (
        "nesting-Reference",
        &["Matterhorn 09-002", "ISO 32000-1:2008, 14.8.4"],
    ),
    (
        "nesting-Ruby",
        &["Matterhorn 09-007", "ISO 32000-1:2008, 14.8.4"],
    ),
    (
        "nesting-Sect",
        &["Matterhorn 09-002", "ISO 32000-1:2008, 14.8.4"],
    ),
    (
        "nesting-Span",
        &["Matterhorn 09-002", "ISO 32000-1:2008, 14.8.4"],
    ),
    (
        "nesting-TBody",
        &["Matterhorn 09-004", "ISO 32000-1:2008, 14.8.4"],
    ),
    (
        "nesting-TD",
        &["Matterhorn 09-004", "ISO 32000-1:2008, 14.8.4"],
    ),
    (
        "nesting-TFoot",
        &["Matterhorn 09-004", "ISO 32000-1:2008, 14.8.4"],
    ),
    (
        "nesting-TH",
        &["Matterhorn 09-004", "ISO 32000-1:2008, 14.8.4"],
    ),
    (
        "nesting-THead",
        &["Matterhorn 09-004", "ISO 32000-1:2008, 14.8.4"],
    ),
    (
        "nesting-TOC",
        &["Matterhorn 09-006", "ISO 32000-1:2008, 14.8.4"],
    ),
    (
        "nesting-TOCI",
        &["Matterhorn 09-006", "ISO 32000-1:2008, 14.8.4"],
    ),
    (
        "nesting-TR",
        &["Matterhorn 09-004", "ISO 32000-1:2008, 14.8.4"],
    ),
    (
        "nesting-Table",
        &["Matterhorn 09-004", "ISO 32000-1:2008, 14.8.4"],
    ),
    (
        "nesting-WP",
        &["Matterhorn 09-008", "ISO 32000-1:2008, 14.8.4"],
    ),
    (
        "nesting-WT",
        &["Matterhorn 09-008", "ISO 32000-1:2008, 14.8.4"],
    ),
    (
        "nesting-Warichu",
        &["Matterhorn 09-008", "ISO 32000-1:2008, 14.8.4"],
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
    ("off-page-content", &["Matterhorn 01-001"]),
    (
        "page-content",
        &["ISO 14289-1:2014, 6.1", "ISO 32000-1:2008, 7.8"],
    ),
    ("page-language", &["WCAG 2.2, 3.1.1"]),
    (
        "page-tree",
        &["ISO 14289-1:2014, 6.1", "ISO 32000-1:2008, 7.7.3"],
    ),
    (
        "parent-tree",
        &["ISO 14289-1:2014, 7.1", "ISO 32000-1:2008, 14.7.4.4"],
    ),
    (
        "pdfua-identifier",
        &["ISO 14289-1:2014, 5", "Matterhorn 06-002"],
    ),
    (
        "printer-mark",
        &["ISO 14289-1:2014, 7.18.8", "Matterhorn 28-017"],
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
        ],
    ),
    (
        "role-map-custom",
        &["ISO 14289-1:2014, 7.1", "Matterhorn 02-001"],
    ),
    (
        "role-map-cycle",
        &["ISO 14289-1:2014, 7.1", "Matterhorn 02-003"],
    ),
    (
        "role-map-standard",
        &["ISO 14289-1:2014, 7.1", "Matterhorn 02-004"],
    ),
    (
        "struct-integrity",
        &["ISO 14289-1:2014, 7.1", "ISO 32000-1:2008, 14.7.2"],
    ),
    (
        "struct-parent",
        &["ISO 14289-1:2014, 7.1", "ISO 32000-1:2008, Table 323"],
    ),
    (
        "structure-tree",
        &[
            "ISO 14289-1:2014, 7.1",
            "ISO 32000-1:2008, 14.7.2",
            "WCAG 2.2, 1.3.1",
        ],
    ),
    (
        "symbolic-truetype",
        &["ISO 14289-1:2014, 7.21.6", "Matterhorn 31-024"],
    ),
    (
        "tab-order",
        &[
            "ISO 14289-1:2014, 7.18.3",
            "Matterhorn 28-008",
            "Matterhorn 28-009",
            "WCAG 2.2, 2.4.3",
        ],
    ),
    ("table-cells", &["Matterhorn 15-001", "WCAG 2.2, 1.3.1"]),
    ("table-shape", &["ISO 14289-1:2014, 7.5", "WCAG 2.2, 1.3.1"]),
    (
        "tag-suspects",
        &["ISO 14289-1:2014, 7.1", "Matterhorn 01-007"],
    ),
    ("tagged-flag", &["ISO 14289-1:2014, 6.2", "WCAG 2.2, 1.3.1"]),
    (
        "tagged-nesting",
        &["ISO 14289-1:2014, 7.1", "Matterhorn 01-004"],
    ),
    ("text-alt", &["WCAG 2.2, 1.1.1"]),
    ("text-contrast", &["WCAG 2.2, 1.4.3", "WCAG 2.2, 1.4.6"]),
    (
        "text-language",
        &[
            "ISO 14289-1:2014, 7.2",
            "Matterhorn 11-001",
            "WCAG 2.2, 3.1.2",
        ],
    ),
    (
        "title-display",
        &[
            "ISO 14289-1:2014, 7.1",
            "Matterhorn 07-001",
            "Matterhorn 07-002",
            "WCAG 2.2, 2.4.2",
        ],
    ),
    ("title-quality", &["Matterhorn 06-004", "WCAG 2.2, 2.4.2"]),
    ("toc-link", &["WCAG 2.2, 2.4.5"]),
    ("toc-target", &["WCAG 2.2, 2.4.4"]),
    (
        "trap-network",
        &["ISO 14289-1:2014, 7.18.2", "Matterhorn 28-007"],
    ),
    (
        "truetype-cmap",
        &["ISO 14289-1:2014, 7.21.6", "ISO 32000-1:2008, 9.6.6.4"],
    ),
    (
        "truetype-encoding",
        &["ISO 14289-1:2014, 7.21.6", "Matterhorn 31-021"],
    ),
    (
        "truetype-glyph-names",
        &["ISO 14289-1:2014, 7.21.6", "Matterhorn 31-022"],
    ),
    (
        "unicode-mapping",
        &[
            "ISO 14289-1:2014, 7.21.7",
            "Matterhorn 10-001",
            "Matterhorn 31-027",
        ],
    ),
    ("url-text", &["WCAG 2.2, 2.4.4"]),
    (
        "widget-tagging",
        &[
            "ISO 14289-1:2014, 7.18.4",
            "Matterhorn 28-010",
            "WCAG 2.2, 1.3.1",
        ],
    ),
    ("xfa-form", &["ISO 14289-1:2014, 7.15", "Matterhorn 25-001"]),
    (
        "xmp-metadata",
        &["ISO 14289-1:2014, 7.1", "Matterhorn 06-001"],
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
}
