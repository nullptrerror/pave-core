// Copyright 2026 Matias Miranda Noriega (NullPtrError)
// SPDX-License-Identifier: MPL-2.0

//! A short summary of a report for people (`--text`).

use pave_core::{collector::NOT_CHECKED, IssueGroup, ScanReport};
use std::io::{self, Write};

/// How many runs of pages to list for a finding.
const PAGE_RUNS: usize = 8;
/// How much of an example to show.
const EXAMPLE: usize = 120;

/// `text` in one line without control characters. It can come from the file, and a terminal
/// would obey them.
fn printable(text: &str, most: usize) -> String {
    let is_control = |c: char| {
        c.is_control()
            || matches!(c, '\u{200e}' | '\u{200f}' | '\u{2028}'..='\u{202e}' | '\u{2066}'..='\u{2069}')
    };
    let mut line: String = text
        .chars()
        .take(most)
        .map(|c| if is_control(c) { '\u{fffd}' } else { c })
        .collect();
    if text.chars().nth(most).is_some() {
        line.push('…');
    }
    line
}

fn counted(n: usize, one: &str, many: &str) -> String {
    format!("{n} {}", if n == 1 { one } else { many })
}

/// The pages of a finding, such as "pages 1, 3-5".
fn pages(issue: &IssueGroup) -> Option<String> {
    let mut pages: Vec<u32> = issue.pages.keys().filter_map(|p| p.parse().ok()).collect();
    pages.sort_unstable();
    let runs: Vec<&[u32]> = pages.chunk_by(|a, b| a + 1 == *b).collect();
    let mut listed: Vec<String> = runs
        .iter()
        .take(PAGE_RUNS)
        .map(|run| match run {
            [page] => page.to_string(),
            _ => format!("{}-{}", run[0], run[run.len() - 1]),
        })
        .collect();
    let more: usize = runs.iter().skip(PAGE_RUNS).map(|run| run.len()).sum();
    if more > 0 {
        listed.push(format!("{more} more"));
    }
    let name = if pages.len() == 1 { "page" } else { "pages" };
    (!pages.is_empty()).then(|| format!("{name} {}", listed.join(", ")))
}

fn write_issue(out: &mut impl Write, issue: &IssueGroup) -> io::Result<()> {
    let standards: Vec<&str> = issue
        .standards
        .iter()
        .map(|s| match s.as_str() {
            "pdfua" => "PDF/UA",
            "wcag" => "WCAG",
            other => other,
        })
        .collect();
    writeln!(out, "  {}", printable(&issue.caption, usize::MAX))?;
    write!(out, "    {} ({})", issue.id, standards.join(", "))?;
    if let Some(pages) = pages(issue) {
        let places = counted(issue.occurrence_count, "place", "places");
        write!(out, ": {places}, {pages}")?;
    }
    writeln!(out)?;
    let example = issue.occurrences.iter().find_map(|o| o.context.as_deref());
    if let Some(example) = example {
        let name = if issue.occurrence_count > 1 {
            "For example: "
        } else {
            ""
        };
        writeln!(out, "    {name}{}", printable(example, EXAMPLE))?;
    }
    Ok(())
}

pub fn write(out: &mut impl Write, report: &ScanReport) -> io::Result<()> {
    let document = &report.document;
    let name = printable(&document.file_name, usize::MAX);
    writeln!(
        out,
        "{name}, {}\n",
        counted(document.pages, "page", "pages")
    )?;

    let results = &report.results;
    let pdfua = format!("PDF/UA-{}", results.pdfua_part);
    let target = [&results.wcag.version, &results.wcag.level];
    let target = target.into_iter().flatten().map(|part| format!(" {part}"));
    let wcag = format!("WCAG{}", target.collect::<String>());
    for (name, id, result) in [
        (pdfua.as_str(), "pdfua", Some(&results.pdfua)),
        (wcag.as_str(), "wcag", Some(&results.wcag)),
        ("Quality", "quality", results.quality.as_ref()),
    ] {
        let Some(result) = result else { continue };
        let count = |status: &str| {
            let of_standard = |i: &&IssueGroup| i.standards.iter().any(|s| s == id);
            let issues = report.issues.iter().filter(of_standard);
            issues.filter(|i| i.status == status).count()
        };
        let found: Vec<String> = [
            (count("failed"), "error", "errors"),
            (count("warning"), "warning", "warnings"),
            (count(NOT_CHECKED), "unfinished check", "unfinished checks"),
        ]
        .into_iter()
        .filter(|&(n, ..)| n > 0)
        .map(|(n, one, many)| counted(n, one, many))
        .collect();
        let verdict = match result.status.as_str() {
            NOT_CHECKED => "not fully checked",
            "passed" | "warning" => "no errors found",
            other => other,
        };
        write!(out, "{name:<13}{verdict}")?;
        if !found.is_empty() {
            write!(out, " ({})", found.join(", "))?;
        }
        writeln!(out)?;
    }

    for (title, status) in [
        ("Not checked", NOT_CHECKED),
        ("Errors", "failed"),
        ("Warnings", "warning"),
    ] {
        let mut issues = report.issues.iter().filter(|i| i.status == status);
        if let Some(first) = issues.next() {
            writeln!(out, "\n{title}")?;
            write_issue(out, first)?;
            issues.try_for_each(|issue| write_issue(out, issue))?;
        }
    }
    writeln!(out)?;
    if let Some(coverage) = &results.wcag.coverage {
        let checked = coverage.partly_checked.len();
        let all = checked + coverage.nothing_to_check.len() + coverage.not_checked.len();
        writeln!(
            out,
            "This checked parts of {checked} of the {all} criteria of {wcag}."
        )?;
    }
    writeln!(
        out,
        "A person still has to check what no program can, such as the reading order, the \
         alternative\ntexts, and the contrast of icons and charts."
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn issue_on(pages: &[u32]) -> IssueGroup {
        IssueGroup {
            id: "a/b".to_string(),
            caption: "Caption".to_string(),
            status: "failed".to_string(),
            standards: vec!["pdfua".to_string()],
            references: Vec::new(),
            occurrence_count: pages.len(),
            pages: pages.iter().map(|p| (p.to_string(), 1)).collect(),
            document_occurrences: 0,
            occurrences: Vec::new(),
        }
    }

    #[test]
    fn pages_are_listed_in_order_and_in_runs() {
        let listed = |of: &[u32]| pages(&issue_on(of));
        assert_eq!(listed(&[]), None);
        assert_eq!(listed(&[7]).as_deref(), Some("page 7"));
        assert_eq!(
            listed(&[10, 2, 1, 3, 9, 20]).as_deref(),
            Some("pages 1-3, 9-10, 20")
        );
        let odd: Vec<u32> = (0..20).map(|n| 2 * n + 1).collect();
        assert_eq!(
            listed(&odd).as_deref(),
            Some("pages 1, 3, 5, 7, 9, 11, 13, 15, 12 more")
        );
    }

    #[test]
    fn text_from_the_file_cannot_control_the_terminal() {
        assert_eq!(
            printable("a\u{1b}[31m\r\n\u{202e}b", 99),
            "a\u{fffd}[31m\u{fffd}\u{fffd}\u{fffd}b"
        );
        assert_eq!(printable("äöü", 2), "äö…");
        assert_eq!(printable("äöü", 3), "äöü");
    }
}
