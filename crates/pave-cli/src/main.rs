// Copyright 2026 Matias Miranda Noriega (NullPtrError)
// SPDX-License-Identifier: MPL-2.0

#![forbid(unsafe_code)]

use pave_core::Scanner;
use std::env;
use std::fs;
use std::path::Path;
use std::process;

fn main() {
    let args: Vec<String> = env::args().collect();
    if args.len() < 2 {
        eprintln!("Usage: pave <input.pdf> [-o <output.json>] [--minify]");
        eprintln!(
            "       pave --batch [--minify]   (scans \"<input.pdf>\\t<output.json>\" lines from stdin)"
        );
        process::exit(1);
    }
    if args[1] == "--batch" {
        return batch(&args[2..]);
    }

    let pdf_path = &args[1];
    let mut output_path = None;
    let mut minify = false;

    let mut i = 2;
    while i < args.len() {
        match args[i].as_str() {
            "-o" if i + 1 < args.len() => {
                output_path = Some(&args[i + 1]);
                i += 2;
            }
            "--minify" => {
                minify = true;
                i += 1;
            }
            other => {
                eprintln!("Unknown argument: {other}");
                process::exit(1);
            }
        }
    }

    let bytes = match fs::read(pdf_path) {
        Ok(b) => b,
        Err(e) => {
            eprintln!("Failed to read {pdf_path}: {e}");
            process::exit(1);
        }
    };

    let file_name = Path::new(pdf_path)
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("document.pdf");

    let report = match Scanner::scan_bytes(&bytes, file_name, Some(pdf_path.clone())) {
        Ok(r) => r,
        Err(e) => {
            eprintln!("Scan error: {e}");
            process::exit(1);
        }
    };

    let written = match output_path {
        Some(out) => fs::File::create(out)
            .map_err(|e| e.to_string())
            .and_then(|file| {
                write_report(
                    &report,
                    std::io::BufWriter::with_capacity(1 << 20, file),
                    minify,
                )
            }),
        None => write_report(
            &report,
            std::io::BufWriter::with_capacity(1 << 20, std::io::stdout().lock()),
            minify,
        )
        .map(|()| println!()),
    };
    if let Err(e) = written {
        eprintln!("Failed to write the report: {e}");
        process::exit(1);
    }

    if let Some(out) = output_path {
        eprintln!("Saved report to: {out}");
        eprintln!(
            "Pages: {} | PDF/UA: {} (passed {}, warned {}, failed {}) | Issues: {}",
            report.document.pages,
            report.results.pdfua.status,
            report.results.pdfua.counts.passed,
            report.results.pdfua.counts.warned,
            report.results.pdfua.counts.failed,
            report.issues.len(),
        );
    }
}

/// Scans multiple PDFs in one long-lived process: reads `"<input.pdf>\t<output.json>"` lines
/// from stdin and writes `"ok\t<ms>"` or `"error\t<ms>\t<message>"` to stdout.
fn batch(flags: &[String]) {
    use std::io::{BufRead, Write};
    let mut minify = false;
    for flag in flags {
        match flag.as_str() {
            "--minify" => minify = true,
            other => {
                eprintln!("Unknown argument: {other}");
                process::exit(1);
            }
        }
    }
    let mut answers = std::io::stdout().lock();
    for line in std::io::stdin().lock().lines() {
        let Ok(line) = line else { break };
        let line = line.trim_end_matches('\r');
        if line.is_empty() {
            continue;
        }
        let started = std::time::Instant::now();
        let result = line
            .split_once('\t')
            .ok_or_else(|| format!("expected <input>\\t<output>: {line}"))
            .and_then(|(input, output)| {
                let bytes = fs::read(input).map_err(|e| format!("Failed to read {input}: {e}"))?;
                let file_name = Path::new(input)
                    .file_name()
                    .and_then(|n| n.to_str())
                    .unwrap_or("document.pdf");
                let report = Scanner::scan_bytes(&bytes, file_name, Some(input.to_string()))
                    .map_err(|e| format!("Scan error: {e}"))?;
                let file = fs::File::create(output)
                    .map_err(|e| format!("Failed to write the report: {e}"))?;
                write_report(
                    &report,
                    std::io::BufWriter::with_capacity(1 << 20, file),
                    minify,
                )
            });
        let ms = started.elapsed().as_millis();
        let answer = match result {
            Ok(()) => format!("ok\t{ms}"),
            Err(e) => format!("error\t{ms}\t{}", e.replace(['\t', '\n', '\r'], " ")),
        };
        if writeln!(answers, "{answer}")
            .and_then(|()| answers.flush())
            .is_err()
        {
            break;
        }
    }
}

fn write_report(
    report: &pave_core::ScanReport,
    mut out: impl std::io::Write,
    minify: bool,
) -> Result<(), String> {
    let serialized = if minify {
        serde_json::to_writer(&mut out, report)
    } else {
        serde_json::to_writer_pretty(&mut out, report)
    };
    serialized.map_err(|e| e.to_string())?;
    out.flush().map_err(|e| e.to_string())
}
