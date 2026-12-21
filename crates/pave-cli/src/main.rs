// Copyright 2026 Matias Miranda Noriega (NullPtrError)
// SPDX-License-Identifier: MPL-2.0

#![forbid(unsafe_code)]

#[global_allocator]
static GLOBAL: mimalloc::MiMalloc = mimalloc::MiMalloc;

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
                report.write_json(std::io::BufWriter::with_capacity(4 << 20, file), minify)
            }),
        None => report
            .write_json(
                std::io::BufWriter::with_capacity(4 << 20, std::io::stdout().lock()),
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
    // Single-file process exits immediately; let the OS reclaim large buffers at once.
    std::mem::forget(report);
    std::mem::forget(bytes);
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
                let write_res =
                    report.write_json(std::io::BufWriter::with_capacity(4 << 20, file), minify);
                drop_report_fast(report);
                write_res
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

/// Drops very large report occurrence vectors (including large image-preview snippet groups)
/// in parallel across worker threads in `--batch` mode.
fn drop_report_fast(mut report: pave_core::ScanReport) {
    let has_large_group = report.issues.iter().any(|g| {
        g.occurrences.len() >= 16_384
            || (g.occurrences.len() >= 32
                && g.occurrences.iter().take(8).any(|o| {
                    o.snippet
                        .as_ref()
                        .is_some_and(|s| s.image_data.is_some() || s.svg.is_some())
                }))
    });
    if !has_large_group {
        return;
    }
    let threads = std::thread::available_parallelism()
        .map_or(1, usize::from)
        .min(8);
    if threads < 2 {
        return;
    }
    let mut buckets: Vec<Vec<Vec<pave_core::Occurrence>>> =
        (0..threads).map(|_| Vec::new()).collect();
    let mut next_bucket = 0usize;
    for group in &mut report.issues {
        let is_large = group.occurrences.len() >= 16_384
            || (group.occurrences.len() >= 32
                && group.occurrences.iter().take(8).any(|o| {
                    o.snippet
                        .as_ref()
                        .is_some_and(|s| s.image_data.is_some() || s.svg.is_some())
                }));
        if is_large {
            let mut occs = std::mem::take(&mut group.occurrences);
            let chunk = occs.len().div_ceil(threads);
            while !occs.is_empty() {
                let split = occs.len().saturating_sub(chunk);
                buckets[next_bucket % threads].push(occs.split_off(split));
                next_bucket += 1;
            }
        }
    }
    let non_empty: Vec<_> = buckets.into_iter().filter(|b| !b.is_empty()).collect();
    if non_empty.len() >= 2 {
        std::thread::scope(|scope| {
            for b in non_empty {
                scope.spawn(move || drop(b));
            }
        });
    }
}
