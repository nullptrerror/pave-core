// Copyright 2026 Matias Miranda Noriega (NullPtrError)
// SPDX-License-Identifier: MPL-2.0

//! The command line of `pave`.

use pave_core::ScanReport;
use std::ffi::OsString;
use std::path::PathBuf;

pub const HELP: &str = "\
Checks a PDF file against PDF/UA and WCAG 2.2 AA.

A file whose metadata says that it is PDF/UA-2 is checked against PDF/UA-2, and
any other file against PDF/UA-1.

Usage: pave [OPTIONS] <input.pdf>
       pave --check <STANDARD> <input.pdf or folder>...
       pave --check <STANDARD> --baseline <FILE> <input.pdf or folder>...
       pave --batch [--minify] [--counts]
       pave --batch --jsonl [--counts]

Options:
  -o, --output <FILE>     Write the report to a file
      --text              Write a short summary for people instead of JSON
      --minify            Write JSON without line breaks
      --counts            Keep issue groups and counts by page in JSON
                          and leave out individual locations and examples
      --check <STANDARD>  Exit with code 2 if the file fails this standard or
                          could not be fully checked for it: pdfua, wcag or
                          quality. Can be given more than once. With several
                          files or a folder, which stands for all PDFs in it
                          and below, write a line for each file instead of a
                          report: its result (passed, failed, not-checked or
                          error), its path, and what is wrong, with tabs
                          between them
      --write-baseline <FILE>
                          With --check, save what is wrong with the files now
                          and exit with code 0
      --baseline <FILE>   With --check, only fail for what is not in this file.
                          The result of a file is then also known, if nothing
                          is new, and a last field of its line has what is new
      --batch             Scan the \"<input.pdf><tab><output.json>\" lines from
                          standard input
      --jsonl             With --batch, read one PDF path per line and print
                          a JSON report or error per line without output files
  -h, --help              Show this help
  -V, --version           Show the version

Exit codes:
  0  Scanned and passed any standards given with --check, or nothing is new
     with --baseline, or batch finished
  1  Invalid arguments, scan error outside batch mode, or stream I/O error
  2  A file fails a standard given with --check, or could not be fully checked
     for it

Batch exits with 0 even when individual requests fail. Read each response.
An ok response means a report was produced. Check its results for failures.
";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Standard {
    PdfUa,
    Wcag,
    Quality,
}

impl Standard {
    fn parse(name: &str) -> Option<Self> {
        match name {
            "pdfua" => Some(Self::PdfUa),
            "wcag" => Some(Self::Wcag),
            "quality" => Some(Self::Quality),
            _ => None,
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Self::PdfUa => "pdfua",
            Self::Wcag => "wcag",
            Self::Quality => "quality",
        }
    }

    /// Whether `report` has no failure for this standard. If something was not checked for it, it
    /// has not passed.
    pub fn is_met(self, report: &ScanReport) -> bool {
        matches!(self.status(report), "passed" | "warning")
    }

    /// The result of `report` for this standard.
    pub fn status(self, report: &ScanReport) -> &str {
        let results = &report.results;
        let result = match self {
            Self::PdfUa => Some(&results.pdfua),
            Self::Wcag => Some(&results.wcag),
            Self::Quality => results.quality.as_ref(),
        };
        result.map_or("not-checked", |result| &result.status)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Format {
    Json { minify: bool, counts: bool },
    Text,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Scan {
    pub input: PathBuf,
    pub output: Option<PathBuf>,
    pub format: Format,
    pub checks: Vec<Standard>,
}

#[derive(Debug, PartialEq, Eq)]
pub enum BatchOutput {
    Files { minify: bool },
    JsonLines,
}

#[derive(Debug, PartialEq, Eq)]
pub enum Command {
    Help,
    Version,
    Batch {
        output: BatchOutput,
        counts: bool,
    },
    Scan(Scan),
    /// Checks several files against standards.
    Check {
        inputs: Vec<PathBuf>,
        checks: Vec<Standard>,
        known: Known,
    },
}

/// What to do with findings that a project knows about already.
#[derive(Debug, PartialEq, Eq)]
pub enum Known {
    /// They fail like all others.
    Fail,
    /// Those in this baseline do not fail.
    Allow(PathBuf),
    /// All of now are written to this baseline.
    Save(PathBuf),
}

/// Reads the arguments that follow the name of the program.
pub fn parse(args: impl IntoIterator<Item = OsString>) -> Result<Command, String> {
    let mut args = args.into_iter();
    let (mut inputs, mut output) = (Vec::new(), None);
    let (mut minify, mut text, mut batch, mut only_files) = (false, false, false, false);
    let mut counts = false;
    let mut jsonl = false;
    let mut checks = Vec::new();
    let mut known = Known::Fail;
    while let Some(arg) = args.next() {
        let option = arg.to_str().filter(|a| !only_files && a.starts_with('-'));
        match option {
            Some("-h" | "--help") => return Ok(Command::Help),
            Some("-V" | "--version") => return Ok(Command::Version),
            Some("--") => only_files = true,
            Some("--batch") => batch = true,
            Some("--jsonl") => jsonl = true,
            Some("--minify") => minify = true,
            Some("--counts") => counts = true,
            Some("--text") => text = true,
            Some(name @ ("-o" | "--output")) => {
                let file = args.next().ok_or(format!("{name} needs a file name"))?;
                output = Some(PathBuf::from(file));
            }
            Some("--check") => {
                let name = args.next().ok_or("--check needs a standard")?;
                let name = name.to_string_lossy();
                let standard = Standard::parse(&name).ok_or(format!(
                    "Unknown standard: {name} (use pdfua, wcag or quality)"
                ))?;
                checks.push(standard);
            }
            Some(name @ ("--baseline" | "--write-baseline")) => {
                let file = args.next().ok_or(format!("{name} needs a file name"))?;
                if known != Known::Fail {
                    return Err("Only one baseline can be given".to_string());
                }
                known = match name {
                    "--baseline" => Known::Allow(file.into()),
                    _ => Known::Save(file.into()),
                };
            }
            Some(other) => return Err(format!("Unknown argument: {other}")),
            None => inputs.push(PathBuf::from(arg)),
        }
    }
    if jsonl && !batch {
        return Err("--jsonl needs --batch".to_string());
    }
    if batch {
        let other = output.is_some() || text || !checks.is_empty() || known != Known::Fail;
        if !inputs.is_empty() || other {
            return Err(
                "--batch can only be combined with --minify, --counts and --jsonl".to_string(),
            );
        }
        let output = if jsonl {
            BatchOutput::JsonLines
        } else {
            BatchOutput::Files { minify }
        };
        return Ok(Command::Batch { output, counts });
    }
    if text && counts {
        return Err("--text and --counts cannot be combined".to_string());
    }
    if text && minify {
        return Err("--text and --minify cannot be combined".to_string());
    }
    if known != Known::Fail {
        if checks.is_empty() {
            return Err("A baseline can only be given with --check".to_string());
        }
        if text || minify || counts || output.is_some() {
            return Err(
                "--text, --minify, --counts and --output cannot be used with a baseline"
                    .to_string(),
            );
        }
        if inputs.is_empty() {
            return Err("No file to scan was given".to_string());
        }
    } else if inputs.len() > 1 {
        if checks.is_empty() {
            return Err("Several files can only be given with --check".to_string());
        }
        if counts {
            return Err("--counts needs a single file or --batch".to_string());
        }
        if text || minify || output.is_some() {
            return Err("--text, --minify and --output need a single file".to_string());
        }
    }
    if inputs.len() > 1 || known != Known::Fail {
        return Ok(Command::Check {
            inputs,
            checks,
            known,
        });
    }
    Ok(Command::Scan(Scan {
        input: inputs.pop().ok_or("No file to scan was given")?,
        output,
        format: if text {
            Format::Text
        } else {
            Format::Json { minify, counts }
        },
        checks,
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn read(line: &str) -> Result<Command, String> {
        parse(line.split_whitespace().map(OsString::from))
    }

    fn scan(input: &str) -> Scan {
        Scan {
            input: input.into(),
            output: None,
            format: Format::Json {
                minify: false,
                counts: false,
            },
            checks: Vec::new(),
        }
    }

    #[test]
    fn options_can_stand_before_and_after_the_file() {
        let minified = Scan {
            output: Some("b.json".into()),
            format: Format::Json {
                minify: true,
                counts: false,
            },
            ..scan("a.pdf")
        };
        for line in [
            "a.pdf -o b.json --minify",
            "--minify a.pdf --output b.json",
            "--minify -o b.json -- a.pdf",
        ] {
            assert_eq!(read(line), Ok(Command::Scan(minified.clone())), "{line}");
        }
        assert_eq!(read("-- --text"), Ok(Command::Scan(scan("--text"))));
        assert_eq!(
            read("--batch"),
            Ok(Command::Batch {
                output: BatchOutput::Files { minify: false },
                counts: false
            })
        );
        assert_eq!(
            read("--batch --minify"),
            Ok(Command::Batch {
                output: BatchOutput::Files { minify: true },
                counts: false
            })
        );
        let checked = Scan {
            format: Format::Text,
            checks: vec![Standard::PdfUa, Standard::Wcag],
            ..scan("a.pdf")
        };
        assert_eq!(
            read("--check pdfua a.pdf --text --check wcag"),
            Ok(Command::Scan(checked))
        );
        let several = Command::Check {
            inputs: vec!["a.pdf".into(), "b.pdf".into()],
            checks: vec![Standard::PdfUa],
            known: Known::Fail,
        };
        assert_eq!(read("a.pdf --check pdfua b.pdf"), Ok(several));
        // With a baseline, one file gives a line as well.
        for (option, known) in [
            ("--baseline", Known::Allow("b.json".into())),
            ("--write-baseline", Known::Save("b.json".into())),
        ] {
            let one = Command::Check {
                inputs: vec!["a.pdf".into()],
                checks: vec![Standard::Wcag],
                known,
            };
            assert_eq!(
                read(&format!("a.pdf {option} b.json --check wcag")),
                Ok(one)
            );
        }
    }

    #[test]
    fn wrong_arguments_are_named() {
        for (line, message) in [
            ("", "No file to scan was given"),
            (
                "a.pdf --text --counts",
                "--text and --counts cannot be combined",
            ),
            (
                "a.pdf b.pdf --check wcag --counts",
                "--counts needs a single file or --batch",
            ),
            ("--jsonl a.pdf", "--jsonl needs --batch"),
            (
                "a.pdf --baseline b.json",
                "A baseline can only be given with --check",
            ),
            ("a.pdf --baseline", "--baseline needs a file name"),
            (
                "--check wcag --baseline b.json",
                "No file to scan was given",
            ),
            (
                "a.pdf --check wcag --baseline b.json --write-baseline b.json",
                "Only one baseline can be given",
            ),
            (
                "a.pdf --check wcag --baseline b.json --text",
                "--text, --minify, --counts and --output cannot be used with a baseline",
            ),
            (
                "--batch --baseline b.json",
                "--batch can only be combined with --minify, --counts and --jsonl",
            ),
            ("a.pdf --mini", "Unknown argument: --mini"),
            ("a.pdf -o", "-o needs a file name"),
            (
                "a.pdf b.pdf",
                "Several files can only be given with --check",
            ),
            (
                "a.pdf b.pdf --check wcag -o c.json",
                "--text, --minify and --output need a single file",
            ),
            (
                "a.pdf --check pdfa",
                "Unknown standard: pdfa (use pdfua, wcag or quality)",
            ),
            (
                "--batch --text",
                "--batch can only be combined with --minify, --counts and --jsonl",
            ),
            (
                "a.pdf --text --minify",
                "--text and --minify cannot be combined",
            ),
        ] {
            assert_eq!(read(line), Err(message.to_string()), "{line}");
        }
    }
}
