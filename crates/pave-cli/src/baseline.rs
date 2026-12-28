// Copyright 2026 Matias Miranda Noriega (NullPtrError)
// SPDX-License-Identifier: MPL-2.0

//! The findings that a project knows about already, so that a check only fails for new ones.

use crate::args::Standard;
use pave_core::ScanReport;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::{Component, Path, PathBuf};
use std::{env, fs, io};

/// The version of the format.
const FORMAT: u32 = 1;

/// How many places each finding has, by its id.
pub type Findings = BTreeMap<String, usize>;

#[derive(Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Baseline {
    pave_baseline: u32,
    /// The program that wrote it. Another version can find more in the same file.
    pave_version: String,
    standards: Vec<String>,
    /// Only files with findings, so a file that is not here has to pass.
    files: BTreeMap<String, Findings>,
}

impl Baseline {
    pub fn new(checks: &[Standard]) -> Self {
        Self {
            pave_baseline: FORMAT,
            pave_version: env!("CARGO_PKG_VERSION").to_string(),
            standards: names(checks),
            files: BTreeMap::new(),
        }
    }

    /// Reads the baseline for a check of `checks`.
    pub fn read(path: &Path, checks: &[Standard]) -> Result<Self, String> {
        let shown = path.display();
        let bytes = fs::read(path).map_err(|e| {
            format!("Failed to read the baseline {shown}: {e}\nWrite it with --write-baseline.")
        })?;
        let baseline = Self::parse(&bytes).map_err(|e| format!("{shown} {e}"))?;
        let (known, asked) = (baseline.standards.join(", "), names(checks).join(", "));
        if known != asked {
            return Err(format!(
                "{shown} is for {known}, and this check is for {asked}. \
                 Write it again with --write-baseline."
            ));
        }
        Ok(baseline)
    }

    fn parse(bytes: &[u8]) -> Result<Self, String> {
        let baseline: Self =
            serde_json::from_slice(bytes).map_err(|e| format!("is not a baseline of PAVE: {e}"))?;
        if baseline.pave_baseline != FORMAT {
            let version = &baseline.pave_version;
            return Err(format!("needs another version of PAVE, such as {version}"));
        }
        Ok(baseline)
    }

    /// The baseline that `path` has now, if any. An error if it is another file: in
    /// `--write-baseline docs/*.pdf`, the shell puts the first PDF here.
    pub fn to_replace(path: &Path) -> Result<Option<Self>, String> {
        match fs::read(path) {
            Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(None),
            Err(e) => Err(format!("Failed to read {}: {e}", path.display())),
            Ok(bytes) => Self::parse(&bytes)
                .map(Some)
                .map_err(|e| format!("{} was not replaced, because it {e}", path.display())),
        }
    }

    pub fn write(&self, path: &Path) -> Result<(), String> {
        let failed = |e: String| format!("Failed to write the baseline {}: {e}", path.display());
        let mut json = serde_json::to_string_pretty(self).map_err(|e| failed(e.to_string()))?;
        json.push('\n');
        fs::write(path, json).map_err(|e| failed(e.to_string()))
    }

    pub fn add(&mut self, file: &Path, findings: Findings) {
        if !findings.is_empty() {
            self.files.insert(name_of(file), findings);
        }
    }

    /// What `findings` has that is not known for this file, each as `id: 4 (3 known)`.
    pub fn added(&self, file: &Path, findings: &Findings) -> Vec<String> {
        let known = self.files.get(&name_of(file));
        let known = |id: &str| known.and_then(|k| k.get(id)).copied().unwrap_or(0);
        findings
            .iter()
            .filter(|(id, count)| **count > known(id))
            .map(|(id, count)| match known(id) {
                0 => format!("{id}: {count}"),
                before => format!("{id}: {count} ({before} known)"),
            })
            .collect()
    }

    /// Whether the file has fewer places of a finding than the baseline allows.
    pub fn allows_more(&self, file: &Path, findings: &Findings) -> bool {
        self.files.get(&name_of(file)).is_some_and(|known| {
            known
                .iter()
                .any(|(id, count)| findings.get(id).copied().unwrap_or(0) < *count)
        })
    }

    pub fn len(&self) -> usize {
        self.files.len()
    }

    /// How many files of `self` have no entry in `other`.
    pub fn not_in(&self, other: &Self) -> usize {
        let files = self.files.keys();
        files.filter(|f| !other.files.contains_key(*f)).count()
    }

    /// The version that wrote it, if that is not this one.
    pub fn other_version(&self) -> Option<&str> {
        Some(self.pave_version.as_str()).filter(|v| *v != env!("CARGO_PKG_VERSION"))
    }
}

/// The names of the standards, in one order and each once.
fn names(checks: &[Standard]) -> Vec<String> {
    let all = [Standard::PdfUa, Standard::Wcag, Standard::Quality];
    let used = all.iter().filter(|standard| checks.contains(standard));
    used.map(|standard| standard.name().to_string()).collect()
}

/// The findings that keep a file from passing `checks`.
pub fn findings(report: &ScanReport, checks: &[Standard]) -> Findings {
    let mut findings = Findings::new();
    for issue in &report.issues {
        let counts = checks
            .iter()
            .any(|check| issue.standards.iter().any(|name| name == check.name()));
        if counts && matches!(issue.status.as_str(), "failed" | "not-checked") {
            *findings.entry(issue.id.clone()).or_default() += issue.occurrence_count.max(1);
        }
    }
    findings
}

/// The name of a file in a baseline. It is the same on every system: from the current folder on,
/// with `/`, and without `./` at the start.
fn name_of(file: &Path) -> String {
    let here = env::current_dir().unwrap_or_default();
    let file = file.strip_prefix(&here).unwrap_or(file);
    let parts = file.components().filter(|part| *part != Component::CurDir);
    let name = parts.collect::<PathBuf>().to_string_lossy().into_owned();
    if cfg!(windows) {
        name.replace('\\', "/")
    } else {
        name
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn findings(of: &[(&str, usize)]) -> Findings {
        of.iter().map(|(id, n)| (id.to_string(), *n)).collect()
    }

    #[test]
    fn only_more_places_or_other_findings_are_new() {
        let file = Path::new("docs/a.pdf");
        let mut known = Baseline::new(&[Standard::PdfUa]);
        known.add(file, findings(&[("a/b", 2), ("c/d", 1)]));
        known.add(Path::new("docs/right.pdf"), Findings::new());
        assert_eq!(known.len(), 1);

        let same = findings(&[("a/b", 2), ("c/d", 1)]);
        assert!(known.added(file, &same).is_empty());
        assert!(!known.allows_more(file, &same));

        let fewer = findings(&[("a/b", 1)]);
        assert!(known.added(file, &fewer).is_empty());
        assert!(known.allows_more(file, &fewer));

        // One finding less does not make up for another one.
        let other = findings(&[("a/b", 3), ("e/f", 4)]);
        assert_eq!(known.added(file, &other), ["a/b: 3 (2 known)", "e/f: 4"]);
        assert!(known.allows_more(file, &other));

        // What is known for one file is new in another.
        assert_eq!(known.added(Path::new("a.pdf"), &fewer), ["a/b: 1"]);
    }

    #[test]
    fn a_file_has_the_same_name_however_it_is_given() {
        let here = env::current_dir().unwrap();
        for given in [
            "docs/a b.pdf",
            "./docs/a b.pdf",
            "docs/./a b.pdf",
            "docs//a b.pdf",
        ] {
            assert_eq!(name_of(Path::new(given)), "docs/a b.pdf", "{given}");
            assert_eq!(name_of(&here.join(given)), "docs/a b.pdf", "{given}");
        }
        #[cfg(windows)]
        assert_eq!(name_of(Path::new(r".\docs\a b.pdf")), "docs/a b.pdf");
        // Elsewhere, a backslash is a part of the name.
        #[cfg(not(windows))]
        assert_eq!(name_of(Path::new(r"docs\a.pdf")), r"docs\a.pdf");
        assert_eq!(name_of(Path::new("../a.pdf")), "../a.pdf");
    }

    #[test]
    fn standards_have_one_order() {
        let checks = [Standard::Quality, Standard::PdfUa, Standard::Quality];
        assert_eq!(names(&checks), ["pdfua", "quality"]);
    }
}
