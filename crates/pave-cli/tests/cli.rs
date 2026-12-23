// Copyright 2026 Matias Miranda Noriega (NullPtrError)
// SPDX-License-Identifier: MPL-2.0

//! Runs the `pave` program on fixtures.

use std::io::Write;
use std::path::PathBuf;
use std::process::{Command, Output, Stdio};

fn fixture(name: &str) -> String {
    let root = env!("CARGO_MANIFEST_DIR");
    format!("{root}/../../fixtures/pdfs/{name}.pdf")
}

fn pave(args: &[&str]) -> Output {
    let program = env!("CARGO_BIN_EXE_pave");
    Command::new(program).args(args).output().expect("runs")
}

fn stdout(output: &Output) -> String {
    String::from_utf8(output.stdout.clone()).expect("UTF-8")
}

fn stderr(output: &Output) -> String {
    String::from_utf8(output.stderr.clone()).expect("UTF-8")
}

fn temporary(name: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(name)
}

#[test]
fn help_and_version_are_shown() {
    for option in ["--help", "-h"] {
        let help = pave(&[option]);
        assert_eq!(help.status.code(), Some(0));
        assert!(stdout(&help).contains("Usage: pave [OPTIONS] <input.pdf>"));
    }
    for option in ["--version", "-V"] {
        let version = stdout(&pave(&[option]));
        assert_eq!(version, format!("pave {}\n", env!("CARGO_PKG_VERSION")));
    }
    for args in [&[][..], &["--minify"], &["a.pdf", "--wrong"]] {
        let wrong = pave(args);
        assert_eq!(wrong.status.code(), Some(1), "{args:?}");
        assert_eq!(stdout(&wrong), "");
        assert!(stderr(&wrong).ends_with("\nTry 'pave --help' for the options.\n"));
    }
}

#[test]
fn a_report_is_written_as_json() {
    let file = fixture("list-labels-in-body");
    let output = pave(&["--minify", &file]);
    assert_eq!(output.status.code(), Some(0));
    let written = stdout(&output);
    assert_eq!(written.lines().count(), 1);
    let report: serde_json::Value = serde_json::from_str(&written).expect("JSON");
    assert_eq!(report["issues"][0]["id"], "list-label/in-body");
    assert_eq!(report["document"]["path"], *file);

    let saved = temporary("report.json");
    let output = pave(&[&file, "-o", saved.to_str().expect("a path")]);
    assert_eq!(output.status.code(), Some(0));
    assert_eq!(stdout(&output), "");
    let report: serde_json::Value =
        serde_json::from_slice(&std::fs::read(saved).expect("a report")).expect("JSON");
    assert_eq!(report["issues"][0]["id"], "list-label/in-body");

    let missing = pave(&["no-such-file.pdf"]);
    assert_eq!(missing.status.code(), Some(1));
    assert!(stderr(&missing).starts_with("Failed to read no-such-file.pdf: "));
}

#[test]
fn a_report_can_be_read_as_text() {
    let summary = |name: &str| stdout(&pave(&["--text", &fixture(name)]));
    let note = "A person still has to check what no program can, such as the reading order, the \
                alternative\ntexts, and the contrast of icons and charts.\n";
    let expected = "list-labels-in-body.pdf, 1 page

PDF/UA-1     no errors found
WCAG 2.2 AA  no errors found
Quality      no errors found (1 warning)

Warnings
  Labels of the list items are not tagged as Lbl
    list-label/in-body (quality): 2 places, page 1
    For example: The items start with 1. and 2.

This checked parts of 6 of the 55 criteria of WCAG 2.2 AA.
";
    assert_eq!(summary("list-labels-in-body"), format!("{expected}{note}"));
    let expected = "page-tree-missing-page.pdf, 1 page

PDF/UA-1     failed (1 error, 1 unfinished check)
WCAG 2.2 AA  not fully checked (1 unfinished check)
Quality      not fully checked (1 unfinished check)

Not checked
  Pages that cannot be found were not checked
    page-tree/not-checked (PDF/UA, WCAG, quality)

Errors
  Page cannot be found
    page-tree/missing-page (PDF/UA)
    Page tree entry 9999 0 R leads to no dictionary

This checked parts of 6 of the 55 criteria of WCAG 2.2 AA.
";
    assert_eq!(
        summary("page-tree-missing-page"),
        format!("{expected}{note}")
    );
}

#[test]
fn a_standard_that_is_not_met_gives_an_exit_code() {
    let code = |name: &str, checks: &[&str]| {
        let file = fixture(name);
        let mut args = vec!["--text", &file];
        args.extend(checks.iter().flat_map(|c| ["--check", c]));
        pave(&args).status.code()
    };
    // Low contrast is no failure of PDF/UA.
    assert_eq!(code("contrast-aa-fail-white", &[]), Some(0));
    assert_eq!(code("contrast-aa-fail-white", &["pdfua"]), Some(0));
    assert_eq!(code("contrast-aa-fail-white", &["wcag"]), Some(2));
    assert_eq!(code("contrast-aa-fail-white", &["pdfua", "wcag"]), Some(2));
    // Warnings are no failures, but what was not checked has not passed.
    assert_eq!(code("list-labels-in-body", &["quality"]), Some(0));
    assert_eq!(code("page-tree-missing-page", &["quality"]), Some(2));
    assert_eq!(code("font-program-damaged", &["pdfua"]), Some(2));
    // That only matters for the standard that the check belongs to.
    assert_eq!(code("font-program-damaged", &["wcag"]), Some(0));
    assert_eq!(code("contrast-image-lost", &["pdfua"]), Some(0));
    assert_eq!(code("contrast-image-lost", &["wcag"]), Some(2));
}

/// Several files give a line for each, and one exit code.
#[test]
fn several_files_are_checked_at_once() {
    let (good, bad) = (
        fixture("annot-square-ok"),
        fixture("contrast-aa-fail-white"),
    );
    let unfinished = fixture("page-tree-missing-page");
    let check = |files: &[&str]| {
        let output = pave(&[files, &["--check", "wcag", "--check", "quality"]].concat());
        (output.status.code(), stdout(&output), stderr(&output))
    };
    let (code, lines, summary) = check(&[&good, &good]);
    assert_eq!(code, Some(0));
    assert_eq!(lines, format!("passed\t{good}\npassed\t{good}\n"));
    let expected = "2 of 2 files passed, 0 did not, 0 could not be scanned\n";
    assert_eq!(summary, expected);

    let (code, lines, _) = check(&[&good, &bad, &unfinished]);
    assert_eq!(code, Some(2));
    let expected = format!(
        "passed\t{good}\nfailed\t{bad}\twcag: failed\n\
         not-checked\t{unfinished}\twcag: not-checked, quality: not-checked\n"
    );
    assert_eq!(lines, expected);

    // A file that cannot be read does not stop the others.
    let (code, lines, summary) = check(&["no-such-file.pdf", &bad, &good]);
    assert_eq!(code, Some(1));
    let lines: Vec<&str> = lines.lines().collect();
    let error = "error\tno-such-file.pdf\tFailed to read no-such-file.pdf: ";
    assert!(lines[0].starts_with(error), "{lines:?}");
    assert_eq!(lines[1], format!("failed\t{bad}\twcag: failed"));
    assert_eq!(lines[2], format!("passed\t{good}"));
    let expected = "1 of 3 files passed, 1 did not, 1 could not be scanned\n";
    assert_eq!(summary, expected);
}

#[test]
fn many_files_are_scanned_in_one_process() {
    let saved = temporary("batch.json");
    let lines = format!(
        "{}\t{}\nno-such-file.pdf\tb.json\n",
        fixture("annot-square-ok"),
        saved.display()
    );
    let mut child = Command::new(env!("CARGO_BIN_EXE_pave"))
        .args(["--batch", "--minify"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .expect("runs");
    let mut input = child.stdin.take().expect("a pipe");
    input.write_all(lines.as_bytes()).expect("reads");
    drop(input);
    let answers = stdout(&child.wait_with_output().expect("ends"));
    let answers: Vec<&str> = answers.lines().collect();
    assert_eq!(answers.len(), 2);
    assert!(answers[0].starts_with("ok\t"));
    assert!(answers[1].starts_with("error\t"));
    assert!(saved.exists());
}
