// Copyright 2026 Matias Miranda Noriega (NullPtrError)
// SPDX-License-Identifier: MPL-2.0

#![forbid(unsafe_code)]

#[global_allocator]
static GLOBAL: mimalloc::MiMalloc = mimalloc::MiMalloc;

mod args;
mod baseline;
mod summary;

use args::{BatchOutput, Command, Format, Known, Scan, Standard};
use baseline::Baseline;
use pave_core::hooks::{DefaultHooks, ScanHooks};
use pave_core::{ScanReport, Scanner};
use std::env;
use std::fs;
use std::io::{self, BufRead, BufWriter, Read, Write};
use std::path::{Path, PathBuf};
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
        Command::Batch { output, counts } => batch(output, counts).unwrap_or_else(|e| {
            eprintln!("Batch I/O error: {e}");
            process::exit(1);
        }),
        Command::Check {
            inputs,
            checks,
            known,
        } => process::exit(check(&inputs, &checks, &known).unwrap_or_else(|e| {
            eprintln!("{e}");
            1
        })),
        Command::Scan(options) if options.input.is_dir() => {
            let only_checks = options.output.is_none()
                && options.format
                    == Format::Json {
                        minify: false,
                        counts: false,
                    };
            let result = if options.checks.is_empty() || !only_checks {
                let folder = options.input.display();
                Err(format!(
                    "{folder} is a folder, which needs --check, and cannot have --text, --minify, \
                     --counts or --output"
                ))
            } else {
                check(&[options.input], &options.checks, &Known::Fail)
            };
            process::exit(result.unwrap_or_else(|e| {
                eprintln!("{e}");
                1
            }))
        }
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

struct Counts;

impl ScanHooks for Counts {
    fn wants_locations(&self) -> bool {
        false
    }
}

fn json_hooks(counts: bool) -> &'static dyn ScanHooks {
    if counts {
        &Counts
    } else {
        &DefaultHooks
    }
}

fn scan_file(input: &Path, hooks: &dyn ScanHooks) -> Result<(ScanReport, fs::File), String> {
    let path = input.display().to_string();
    let failed = |e: io::Error| {
        // Not every shell fills in the names: PowerShell and cmd do not.
        let hint = if path.contains('*') {
            " (give the folder instead, if your shell does not fill in patterns)"
        } else {
            ""
        };
        format!("Failed to read {path}: {e}{hint}")
    };
    let mut source = fs::File::open(input).map_err(failed)?;
    let cap = source
        .metadata()
        .ok()
        .and_then(|m| usize::try_from(m.len()).ok())
        .unwrap_or(0);
    let mut bytes = Vec::with_capacity(cap.saturating_add(1));
    source.read_to_end(&mut bytes).map_err(failed)?;
    let file_name = input
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("document.pdf");
    let report = Scanner::scan_bytes_with_hooks(&bytes, file_name, Some(path), hooks)
        .map_err(|e| format!("Scan error: {e}"))?;
    Ok((report, source))
}

/// Compare open file handles before truncating, including aliases through hard links.
fn report_file(source: fs::File, path: &Path) -> io::Result<fs::File> {
    use same_file::Handle;
    let file = fs::File::options()
        .write(true)
        .create(true)
        .truncate(false)
        .open(path)?;
    // The Windows null device accepts writes but has no regular file metadata.
    #[cfg(windows)]
    if path
        .as_os_str()
        .eq_ignore_ascii_case(std::ffi::OsStr::new("NUL"))
    {
        return Ok(file);
    }
    let meta = file.metadata()?;
    if meta.is_file() && meta.len() != 0 {
        if Handle::from_file(source)? == Handle::from_file(file.try_clone()?)? {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "the input PDF and report refer to the same file",
            ));
        }
        file.set_len(0)?;
    }
    Ok(file)
}

/// `inputs` with the PDFs of each folder in its place, in the same order on every system.
fn with_folders(inputs: &[PathBuf]) -> Result<Vec<PathBuf>, String> {
    let mut files = Vec::new();
    for input in inputs {
        if !input.is_dir() {
            files.push(input.clone());
            continue;
        }
        let mut found = Vec::new();
        let mut folders = vec![input.clone()];
        while let Some(folder) = folders.pop() {
            let failed = |e: io::Error| format!("Failed to read {}: {e}", folder.display());
            for entry in fs::read_dir(&folder).map_err(failed)? {
                let entry = entry.map_err(failed)?;
                let path = entry.path();
                let is_pdf = path
                    .extension()
                    .is_some_and(|e| e.eq_ignore_ascii_case("pdf"));
                // This does not follow a link, which could lead back to a folder above.
                if entry.file_type().map_err(failed)?.is_dir() {
                    folders.push(path);
                } else if is_pdf && !path.is_dir() {
                    found.push(path);
                }
            }
        }
        if found.is_empty() {
            return Err(format!("There is no PDF in {}", input.display()));
        }
        found.sort();
        files.append(&mut found);
    }
    Ok(files)
}

/// `text` without tabs and line breaks, which separate the results.
fn in_one_field(text: &str) -> String {
    text.replace(['\t', '\n', '\r'], " ")
}

/// Checks files against standards, writes a line about each, and returns the exit code.
fn check(inputs: &[PathBuf], checks: &[Standard], known: &Known) -> Result<i32, String> {
    // Before the scans, so that a wrong file shows at once.
    let allowed = match known {
        Known::Allow(path) => Some(Baseline::read(path, checks)?),
        Known::Fail | Known::Save(_) => None,
    };
    let replaced = match known {
        Known::Save(path) => Baseline::to_replace(path)?,
        Known::Fail | Known::Allow(_) => None,
    };
    let inputs = &with_folders(inputs)?;
    let mut saved = Baseline::new(checks);
    let mut lines = std::io::stdout().lock();
    let (mut unread, mut not_met, mut only_known, mut better) = (0, 0, 0, 0);
    for input in inputs {
        let path = in_one_field(&input.display().to_string());
        let line = match scan_file(input, &Counts) {
            Err(e) => {
                unread += 1;
                format!("error\t{path}\t{}", in_one_field(&e))
            }
            Ok((report, _)) => {
                let wrong = checks.iter().filter(|check| !check.is_met(&report));
                let wrong: Vec<(&str, String)> = wrong
                    .map(|check| (check.name(), check.status(&report).to_string()))
                    .collect();
                let findings = baseline::findings(&report, checks);
                drop_report_fast(report);
                let has_failed = wrong.iter().any(|(_, status)| status == "failed");
                let worst = if has_failed { "failed" } else { "not-checked" };
                let added = allowed.as_ref().map(|b| b.added(input, &findings));
                if allowed
                    .as_ref()
                    .is_some_and(|b| b.allows_more(input, &findings))
                {
                    better += 1;
                }
                let is_known = match known {
                    Known::Fail => false,
                    // Without a finding, nothing says what is known.
                    Known::Allow(_) => {
                        !findings.is_empty() && added.as_ref().is_some_and(Vec::is_empty)
                    }
                    Known::Save(_) => true,
                };
                saved.add(input, findings);
                let wrong: Vec<String> = wrong
                    .iter()
                    .map(|(name, status)| format!("{name}: {status}"))
                    .collect();
                let wrong = wrong.join(", ");
                if wrong.is_empty() {
                    format!("passed\t{path}")
                } else if is_known {
                    only_known += 1;
                    format!("known\t{path}\t{wrong}")
                } else {
                    not_met += 1;
                    let added = added.map_or(String::new(), |a| format!("\t{}", a.join(", ")));
                    format!("{worst}\t{path}\t{wrong}{added}")
                }
            }
        };
        writeln!(lines, "{line}")
            .and_then(|()| lines.flush())
            .map_err(|e| format!("Failed to write the results: {e}"))?;
    }
    let count = inputs.len();
    let passed = count - unread - not_met - only_known;
    match known {
        Known::Fail => eprintln!(
            "{passed} of {count} files passed, {not_met} did not, {unread} could not be scanned"
        ),
        Known::Allow(_) => eprintln!(
            "{passed} of {count} files passed, {only_known} only have known findings, \
             {not_met} have new ones, {unread} could not be scanned"
        ),
        Known::Save(path) => {
            if unread > 0 {
                return Err(format!(
                    "The baseline was not written, because {unread} of {count} files could not \
                     be scanned"
                ));
            }
            saved.write(path)?;
            let files = saved.len();
            eprintln!(
                "Saved the findings of {files} of {count} files to {}",
                path.display()
            );
            let lost = replaced.map_or(0, |old| old.not_in(&saved));
            if lost > 0 {
                eprintln!("Files of the old baseline that are not in the new one: {lost}");
            }
        }
    }
    if better > 0 {
        eprintln!(
            "Files with fewer findings than the baseline allows: {better}. Write it again with \
             --write-baseline, so that they stay away."
        );
    }
    let version = allowed.as_ref().and_then(Baseline::other_version);
    if let Some(version) = version.filter(|_| not_met > 0) {
        eprintln!(
            "The baseline is from PAVE {version}, and this is {}, which can find more in the \
             same file.",
            env!("CARGO_PKG_VERSION")
        );
    }
    Ok(match (unread, not_met) {
        (0, 0) => 0,
        (0, _) => NOT_MET,
        _ => 1,
    })
}

/// Scans one file, writes its report, and returns the exit code.
fn scan(options: &Scan) -> Result<i32, String> {
    let (report, source) = match options.format {
        Format::Text => scan_file(&options.input, &ForSummary)?,
        Format::Json { counts, .. } => scan_file(&options.input, json_hooks(counts))?,
    };
    let failed = |e: String| format!("Failed to write the report: {e}");
    let output: Box<dyn Write> = match &options.output {
        Some(path) => Box::new(report_file(source, path).map_err(|e| failed(e.to_string()))?),
        None => Box::new(std::io::stdout().lock()),
    };
    let mut output = BufWriter::with_capacity(4 << 20, output);
    match options.format {
        Format::Text => summary::write(&mut output, &report).map_err(|e| e.to_string()),
        Format::Json { minify, .. } => report.write_json(&mut output, minify).and_then(|()| {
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

/// Flush each answer before waiting for the next request, including after a bad row.
fn batch(output: BatchOutput, counts: bool) -> io::Result<()> {
    // Enough for two long Windows paths encoded as UTF-8, plus a tab.
    const LIMIT: usize = 256 * 1024;
    let mut input = io::stdin().lock();
    let mut answers = BufWriter::new(io::stdout().lock());
    let mut row = Vec::new();
    loop {
        row.clear();
        // Allow the optional CR and LF in addition to the row.
        if input
            .by_ref()
            .take((LIMIT + 2) as u64)
            .read_until(b'\n', &mut row)?
            == 0
        {
            return Ok(());
        }
        let line = row.strip_suffix(b"\n").unwrap_or(&row);
        let line = line.strip_suffix(b"\r").unwrap_or(line);
        if line.is_empty() && matches!(output, BatchOutput::Files { .. }) {
            continue;
        }
        let started = std::time::Instant::now();
        let result = if line.len() > LIMIT {
            if !row.ends_with(b"\n") {
                input.skip_until(b'\n')?;
            }
            Err("batch row too long (maximum 256 KiB)".to_string())
        } else {
            std::str::from_utf8(line).map_err(|_| "batch row must be UTF-8".to_string())
        };
        match output {
            BatchOutput::Files { minify } => {
                let response = result.and_then(|line| batch_request(line, minify, counts));
                let ms = started.elapsed().as_millis();
                match response {
                    Ok(()) => writeln!(answers, "ok\t{ms}")?,
                    Err(e) => writeln!(answers, "error\t{ms}\t{}", in_one_field(&e))?,
                }
            }
            BatchOutput::JsonLines => {
                let response = result.and_then(|line| {
                    if line.is_empty() || line.contains('\t') {
                        return Err("expected one PDF path without tabs".to_string());
                    }
                    scan_file(Path::new(line), json_hooks(counts)).map(|(report, _)| report)
                });
                write_json_line(&mut answers, response)?;
            }
        }
        answers.flush()?;
    }
}

/// Stream the report directly. An I/O failure mid-row is fatal to the stream.
fn write_json_line(out: &mut impl Write, response: Result<ScanReport, String>) -> io::Result<()> {
    match response {
        Ok(report) => {
            out.write_all(b"{\"ok\":true,\"report\":")?;
            serde_json::to_writer(&mut *out, &report)?;
            drop_report_fast(report);
        }
        Err(error) => {
            out.write_all(b"{\"ok\":false,\"error\":")?;
            serde_json::to_writer(&mut *out, &error)?;
        }
    }
    out.write_all(b"}\n")
}

fn batch_request(line: &str, minify: bool, counts: bool) -> Result<(), String> {
    let (input, output) = line.split_once('\t').ok_or("expected <input>\t<output>")?;
    let (report, source) = scan_file(Path::new(input), json_hooks(counts))?;
    let file = report_file(source, Path::new(output))
        .map_err(|e| format!("Failed to write the report: {e}"))?;
    let result = report.write_json(BufWriter::with_capacity(64 << 10, file), minify);
    drop_report_fast(report);
    result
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
