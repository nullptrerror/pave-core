// Copyright 2026 Matias Miranda Noriega (NullPtrError)
// SPDX-License-Identifier: MPL-2.0

#![forbid(unsafe_code)]

#[global_allocator]
static GLOBAL: mimalloc::MiMalloc = mimalloc::MiMalloc;

mod args;
mod summary;

use args::{Command, Format, Scan};
use pave_core::hooks::{DefaultHooks, ScanHooks};
use pave_core::{ScanReport, Scanner};
use std::env;
use std::fs;
use std::io::{BufWriter, Write};
use std::path::Path;
use std::process;

/// The exit code for a file that fails a standard given with `--check`.
const NOT_MET: i32 = 2;

fn main() {
    let command = args::parse(env::args_os().skip(1)).unwrap_or_else(|e| {
        eprintln!("{e}\nTry 'pave --help' for the options.");
        process::exit(1);
    });
    match command {
        Command::Help => print!("{}", args::HELP),
        Command::Version => println!("pave {}", env!("CARGO_PKG_VERSION")),
        Command::Batch { minify } => batch(minify),
        Command::Scan(options) => process::exit(scan(&options).unwrap_or_else(|e| {
            eprintln!("{e}");
            1
        })),
    }
}

/// A summary shows no pictures.
struct ForSummary;

impl ScanHooks for ForSummary {
    fn wants_image_previews(&self) -> bool {
        false
    }
}

fn scan_file(input: &Path, hooks: &dyn ScanHooks) -> Result<ScanReport, String> {
    let path = input.display().to_string();
    let bytes = fs::read(input).map_err(|e| format!("Failed to read {path}: {e}"))?;
    let file_name = input
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("document.pdf");
    let report = Scanner::scan_bytes_with_hooks(&bytes, file_name, Some(path.clone()), hooks);
    // The process ends soon, and then the system takes back large buffers at once.
    std::mem::forget(bytes);
    report.map_err(|e| format!("Scan error: {e}"))
}

/// Scans one file, writes its report, and returns the exit code.
fn scan(options: &Scan) -> Result<i32, String> {
    let report = match options.format {
        Format::Text => scan_file(&options.input, &ForSummary)?,
        Format::Json { .. } => scan_file(&options.input, &DefaultHooks)?,
    };
    let failed = |e: String| format!("Failed to write the report: {e}");
    let output: Box<dyn Write> = match &options.output {
        Some(path) => Box::new(fs::File::create(path).map_err(|e| failed(e.to_string()))?),
        None => Box::new(std::io::stdout().lock()),
    };
    let mut output = BufWriter::with_capacity(4 << 20, output);
    match options.format {
        Format::Text => summary::write(&mut output, &report).map_err(|e| e.to_string()),
        Format::Json { minify } => report.write_json(&mut output, minify).and_then(|()| {
            let end = if options.output.is_none() { "\n" } else { "" };
            output.write_all(end.as_bytes()).map_err(|e| e.to_string())
        }),
    }
    .and_then(|()| output.flush().map_err(|e| e.to_string()))
    .map_err(failed)?;

    if let Some(path) = &options.output {
        eprintln!("Saved report to: {}", path.display());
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
    let is_met = options.checks.iter().all(|c| c.is_met(&report));
    std::mem::forget(report);
    Ok(if is_met { 0 } else { NOT_MET })
}

/// Scans multiple PDFs in one long-lived process: reads `"<input.pdf>\t<output.json>"` lines
/// from stdin and writes `"ok\t<ms>"` or `"error\t<ms>\t<message>"` to stdout.
fn batch(minify: bool) {
    use std::io::BufRead;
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
fn drop_report_fast(mut report: ScanReport) {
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
