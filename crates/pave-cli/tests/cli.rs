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
fn counts_only_preserves_everything_except_locations() {
    for name in [
        "doc-untagged",
        "ua2-annotations",
        "list-labels-in-body",
        "page-tree-missing-page",
        "notice-running-headers",
    ] {
        let file = fixture(name);
        let full = pave(&["--check", "wcag", &file]);
        let counts = pave(&["--counts", "--check", "wcag", "--minify", &file]);
        assert_eq!(
            counts.status.code(),
            full.status.code(),
            "{name}: {}",
            stderr(&counts)
        );
        let parse = |output: &Output| {
            let mut report: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
            report["scan"]["durationSeconds"] = 0.into();
            report
        };
        let mut expected = parse(&full);
        expected["detail"] = "counts".into();
        for issue in expected["issues"].as_array_mut().unwrap() {
            issue["occurrences"] = serde_json::json!([]);
        }
        assert_eq!(parse(&counts), expected, "{name}");
    }
}

#[test]
fn batch_counts_writes_groups_and_empty_places() {
    let path = temporary("counts.json");
    let mut child = Command::new(env!("CARGO_BIN_EXE_pave"))
        .args(["--batch", "--counts", "--minify"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .expect("runs");
    let mut input = child.stdin.take().expect("pipe");
    writeln!(
        input,
        "{}\t{}",
        fixture("list-labels-in-body"),
        path.display()
    )
    .unwrap();
    drop(input);
    let out = child.wait_with_output().unwrap();
    assert!(out.status.success());
    assert!(stdout(&out).starts_with("ok\t"));
    let report: serde_json::Value = serde_json::from_slice(&std::fs::read(path).unwrap()).unwrap();
    assert_eq!(report["detail"], "counts");
    assert_eq!(report["issues"][0]["occurrenceCount"], 2);
    assert_eq!(report["issues"][0]["occurrences"], serde_json::json!([]));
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

fn batch_rows(rows: &[u8]) -> String {
    let mut child = Command::new(env!("CARGO_BIN_EXE_pave"))
        .args(["--batch", "--counts", "--minify"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    child.stdin.take().unwrap().write_all(rows).unwrap();
    let output = child.wait_with_output().unwrap();
    assert!(output.status.success());
    stdout(&output)
}

#[cfg(windows)]
#[test]
fn windows_null_device_accepts_reports() {
    let out = pave(&[&fixture("doc-untagged"), "-o", "NUL"]);
    assert!(out.status.success(), "{}", stderr(&out));
}

#[test]
fn output_must_not_replace_the_input() {
    let input = temporary("original.pdf");
    let bytes = std::fs::read(fixture("doc-untagged")).unwrap();
    std::fs::write(&input, &bytes).unwrap();
    let path = input.to_str().unwrap();
    for mode in ["--text", "--counts", "--minify"] {
        let output = pave(&[path, "-o", path, mode]);
        assert_eq!(output.status.code(), Some(1));
        assert!(stderr(&output).contains("same file"));
        assert_eq!(std::fs::read(&input).unwrap(), bytes);
    }
}

#[test]
fn batch_rejects_input_aliases_then_replaces_an_old_report() {
    let input = temporary("batch-source.pdf");
    let alias = temporary("batch-link.json");
    let saved = temporary("batch-saved.json");
    let bytes = std::fs::read(fixture("doc-untagged")).unwrap();
    std::fs::write(&input, &bytes).unwrap();
    if alias.exists() {
        std::fs::remove_file(&alias).unwrap();
    }
    std::fs::hard_link(&input, &alias).unwrap();
    std::fs::write(&saved, vec![b'x'; 32_768]).unwrap();
    let rows = format!(
        "{}\t{}\r\n{}\t{}",
        input.display(),
        alias.display(),
        input.display(),
        saved.display()
    );
    let out = batch_rows(rows.as_bytes());
    let mut lines = out.lines();
    let first = lines.next().unwrap();
    assert!(
        first.starts_with("error\t") && first.contains("same file"),
        "{first}"
    );
    assert!(lines.next().unwrap().starts_with("ok\t"));
    assert!(lines.next().is_none());
    assert_eq!(std::fs::read(&input).unwrap(), bytes);
    let report: serde_json::Value = serde_json::from_slice(&std::fs::read(saved).unwrap()).unwrap();
    assert_eq!(report["detail"], "counts");
}

#[test]
fn malformed_batch_rows_get_one_error_each_and_do_not_end_the_stream() {
    let saved = temporary("after-malformed.json");
    let mut rows = b"\r\nbad\xff\tbad.json\r\n".to_vec();
    rows.extend(std::iter::repeat_n(b'x', 300_000));
    writeln!(rows).unwrap();
    writeln!(rows, "{}\t{}", fixture("annot-square-ok"), saved.display()).unwrap();
    let out = batch_rows(&rows);
    let lines: Vec<_> = out.lines().collect();
    assert_eq!(lines.len(), 3);
    for line in &lines[..2] {
        assert!(line.starts_with("error\t"));
        assert_eq!(line.split('\t').count(), 3);
        assert!(line.len() < 256);
    }
    assert!(lines[0].contains("UTF-8"));
    assert!(lines[1].contains("too long"));
    assert!(lines[2].starts_with("ok\t"));
}

#[test]
fn batch_fails_if_the_reader_closes_the_pipe() {
    for args in [&["--batch"][..], &["--batch", "--jsonl"]] {
        let mut child = Command::new(env!("CARGO_BIN_EXE_pave"))
            .args(args)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();
        drop(child.stdout.take());
        writeln!(child.stdin.take().unwrap(), "{}", fixture("doc-untagged")).unwrap();
        let output = child.wait_with_output().unwrap();
        assert_eq!(output.status.code(), Some(1));
        assert!(stderr(&output).contains("Batch I/O error"));
    }
}

#[test]
fn jsonl_reports_and_recovers_without_creating_files() {
    for counts in [false, true] {
        let input = fixture("page-tree-missing-page");
        let ignored = temporary("jsonl-not-a-destination.json");
        let mut args = vec!["--batch", "--jsonl"];
        let mut single = vec![input.as_str(), "--minify"];
        if counts {
            args.push("--counts");
            single.push("--counts");
        }
        let mut child = Command::new(env!("CARGO_BIN_EXE_pave"))
            .args(args)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        let mut request = child.stdin.take().unwrap();
        write!(
            request,
            "{input}\r\nmissing-\"quote.pdf\n\n{input}\t{}\n",
            ignored.display()
        )
        .unwrap();
        request.write_all(b"bad\xff\n").unwrap();
        write!(request, "{input}").unwrap();
        drop(request);
        let output = child.wait_with_output().unwrap();
        assert!(output.status.success());
        let lines: Vec<serde_json::Value> = stdout(&output)
            .lines()
            .map(|line| serde_json::from_str(line).unwrap())
            .collect();
        assert_eq!(lines.len(), 6);
        assert!(!ignored.exists());
        let mut expected: serde_json::Value =
            serde_json::from_slice(&pave(&single).stdout).unwrap();
        expected["scan"]["durationSeconds"] = 0.into();
        for i in [0, 5] {
            let mut row = lines[i].clone();
            row["report"]["scan"]["durationSeconds"] = 0.into();
            assert_eq!(row, serde_json::json!({"ok":true, "report":expected}));
        }
        for row in &lines[1..5] {
            assert_eq!(row["ok"], false);
            assert!(!row["error"].as_str().unwrap().is_empty());
            assert_eq!(row.as_object().unwrap().len(), 2);
        }
        assert!(lines[1]["error"]
            .as_str()
            .unwrap()
            .contains("missing-\"quote.pdf"));
        assert!(lines[3]["error"].as_str().unwrap().contains("tab"));
        assert!(lines[4]["error"].as_str().unwrap().contains("UTF-8"));
    }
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
