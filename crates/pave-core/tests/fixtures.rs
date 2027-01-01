// Copyright 2026 Matias Miranda Noriega (NullPtrError)
// SPDX-License-Identifier: MPL-2.0

//! Integration tests verifying synthetic fixture provenance, deterministic generation,
//! and byte-identical `pave-core` golden reports.

mod fixture_suite;

use pave_core::icc::Profile;
use pave_core::models::{IssueGroup, Occurrence};
use pave_core::Scanner;
use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

fn repo_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .and_then(Path::parent)
        .expect("crates/pave-core has two parent directories")
        .to_path_buf()
}

fn normalized_golden_json(bytes: &[u8], file_name: &str) -> String {
    let mut report = Scanner::scan_bytes(bytes, file_name, None)
        .unwrap_or_else(|err| panic!("failed to scan fixture {file_name}: {err}"));
    report.scan.duration_seconds = 0.0;
    report.document.path = None;
    let mut json = serde_json::to_string_pretty(&report)
        .unwrap_or_else(|err| panic!("failed to serialize golden for {file_name}: {err}"));
    json.push('\n');
    json
}

#[test]
fn every_fixture_pdf_is_deterministic_and_matches_generator() {
    let pdfs_dir = repo_root().join("fixtures").join("pdfs");
    let all = fixture_suite::all();
    assert!(!all.is_empty(), "fixture suite must not be empty");

    let mut expected_files = BTreeSet::new();
    for fixture in &all {
        let file_name = format!("{}.pdf", fixture.name);
        assert!(
            expected_files.insert(file_name.clone()),
            "duplicate fixture name: {}",
            fixture.name
        );
        let on_disk = std::fs::read(pdfs_dir.join(&file_name))
            .unwrap_or_else(|err| panic!("missing fixture PDF {file_name}: {err}"));
        let generated = (fixture.build)();
        assert_eq!(
            on_disk, generated,
            "fixture PDF {file_name} drifted from deterministic generator (re-run fixture_gen)"
        );
    }

    let on_disk_files: BTreeSet<String> = std::fs::read_dir(&pdfs_dir)
        .expect("fixtures/pdfs directory exists")
        .map(|e| e.unwrap().file_name().into_string().unwrap())
        .collect();
    assert_eq!(
        on_disk_files, expected_files,
        "fixtures/pdfs contains unexpected or missing files"
    );
}

#[test]
fn every_fixture_has_provenance_entry() {
    let fixtures_dir = repo_root().join("fixtures");
    let provenance = std::fs::read_to_string(fixtures_dir.join("PROVENANCE.md"))
        .expect("fixtures/PROVENANCE.md exists");
    let pdfs_dir = fixtures_dir.join("pdfs");

    let mut count = 0usize;
    for entry in std::fs::read_dir(&pdfs_dir).expect("fixtures/pdfs exists") {
        let file_name = entry.unwrap().file_name().into_string().unwrap();
        assert!(
            file_name.ends_with(".pdf"),
            "unexpected non-PDF file in fixtures/pdfs: {file_name}"
        );
        let needle = format!("| `pdfs/{file_name}` |");
        let line = provenance
            .lines()
            .find(|l| l.starts_with(&needle))
            .unwrap_or_else(|| panic!("missing provenance row for {file_name}"));
        assert!(
            line.contains("MPL-2.0") && line.contains("Matias Miranda Noriega (NullPtrError)"),
            "incomplete licence/maker metadata in provenance row: {line}"
        );
        count += 1;
    }
    assert_eq!(count, fixture_suite::all().len());
}

#[test]
fn every_fixture_matches_golden_report() {
    let fixtures_dir = repo_root().join("fixtures");
    let pdfs_dir = fixtures_dir.join("pdfs");
    let golden_dir = fixtures_dir.join("golden");

    let mut expected_goldens = BTreeSet::new();
    for fixture in fixture_suite::all() {
        let pdf_name = format!("{}.pdf", fixture.name);
        let json_name = format!("{}.json", fixture.name);
        expected_goldens.insert(json_name.clone());

        let pdf_bytes = std::fs::read(pdfs_dir.join(&pdf_name))
            .unwrap_or_else(|err| panic!("missing {pdf_name}: {err}"));
        let expected = std::fs::read_to_string(golden_dir.join(&json_name))
            .unwrap_or_else(|err| panic!("missing golden {json_name}: {err}"));
        let actual = normalized_golden_json(&pdf_bytes, &pdf_name);
        assert_eq!(
            actual, expected,
            "golden report mismatch for {pdf_name} (re-run fixture_gen if intentional)"
        );
    }

    let on_disk_goldens: BTreeSet<String> = std::fs::read_dir(&golden_dir)
        .expect("fixtures/golden exists")
        .map(|e| e.unwrap().file_name().into_string().unwrap())
        .collect();
    assert_eq!(
        on_disk_goldens, expected_goldens,
        "fixtures/golden contains unexpected or missing files"
    );
}

/// PDFs that people sent, with what a scan should say about each. `fixtures/submitted/README.md`
/// explains the entries.
#[test]
fn submitted_files_have_the_expected_findings() {
    #[derive(serde::Deserialize)]
    #[serde(deny_unknown_fields, rename_all = "camelCase")]
    struct Entry {
        file: String,
        about: String,
        source: String,
        maker: String,
        licence: String,
        #[serde(rename = "issue")]
        _issue: Option<u32>,
        expected: Vec<String>,
        not_expected: Vec<String>,
        solved: bool,
    }
    const LICENCES: [&str; 6] = [
        "CC0-1.0",
        "CC-BY-4.0",
        "MPL-2.0",
        "MIT",
        "Apache-2.0",
        "public-domain",
    ];

    let folder = repo_root().join("fixtures").join("submitted");
    let list = std::fs::read_to_string(folder.join("files.json")).expect("files.json");
    let entries: Vec<Entry> = serde_json::from_str(&list).expect("files.json has the right fields");
    let known = std::fs::read_to_string(repo_root().join("docs/findings.md")).expect("findings.md");

    let mut problems = Vec::new();
    let mut listed = BTreeSet::from(["README.md".to_owned(), "files.json".to_owned()]);
    for entry in &entries {
        let file = &entry.file;
        if !listed.insert(file.clone()) {
            problems.push(format!("{file} is listed twice"));
        }
        for (name, text) in [
            ("about", &entry.about),
            ("source", &entry.source),
            ("maker", &entry.maker),
        ] {
            if text.trim().is_empty() {
                problems.push(format!("{file}: `{name}` is empty"));
            }
        }
        if !LICENCES.contains(&entry.licence.as_str()) {
            problems.push(format!("{file}: `licence` is not one of {LICENCES:?}"));
        }
        if entry.expected.is_empty() && entry.not_expected.is_empty() {
            problems.push(format!(
                "{file}: neither expects a finding nor excludes one"
            ));
        }
        // A finding with a wrong name would never be reported, which looks like a success.
        for id in &entry.not_expected {
            if !known.contains(&format!("- `{id}` ")) {
                problems.push(format!("{file}: docs/findings.md has no `{id}`"));
            }
        }
        let Ok(bytes) = std::fs::read(folder.join(file)) else {
            problems.push(format!("{file} is in files.json, but not in the folder"));
            continue;
        };
        if bytes.len() > 1024 * 1024 {
            problems.push(format!("{file} is larger than 1 MB"));
        }
        let wrong: Vec<String> = match Scanner::scan_bytes(&bytes, file, None) {
            Ok(report) => {
                let found: BTreeSet<&str> = report.issues.iter().map(|i| i.id.as_str()).collect();
                let missing = entry
                    .expected
                    .iter()
                    .filter(|id| !found.contains(id.as_str()));
                let extra = entry
                    .not_expected
                    .iter()
                    .filter(|id| found.contains(id.as_str()));
                missing
                    .map(|id| format!("`{id}` is missing"))
                    .chain(extra.map(|id| format!("`{id}` is reported")))
                    .collect()
            }
            Err(err) => vec![format!("cannot be scanned: {err}")],
        };
        if entry.solved && !wrong.is_empty() {
            problems.push(format!("{file}: {}", wrong.join(", ")));
        }
        if !entry.solved && wrong.is_empty() {
            problems.push(format!("{file} is right now: change `solved` to true"));
        }
    }
    for found in std::fs::read_dir(&folder).expect("fixtures/submitted") {
        let name = found.unwrap().file_name().into_string().unwrap();
        if !listed.contains(&name) {
            problems.push(format!("{name} is in the folder, but not in files.json"));
        }
    }
    assert!(problems.is_empty(), "{}", problems.join("\n"));
}

#[test]
fn inline_flate_nul_ei_fixture_has_no_syntax_defect() {
    let pdf_path = repo_root()
        .join("fixtures")
        .join("pdfs")
        .join("content-inline-flate-nul-ei.pdf");
    let bytes = std::fs::read(&pdf_path).expect("content-inline-flate-nul-ei.pdf exists");
    let report = Scanner::scan_bytes(&bytes, "content-inline-flate-nul-ei.pdf", None)
        .expect("scan succeeds");
    assert!(
        !report
            .issues
            .iter()
            .any(|i| i.id == "file-syntax/content-stream"),
        "FlateDecode inline image containing NUL-EI-NUL must not emit file-syntax/content-stream: {:?}",
        report.issues
    );
    assert_eq!(report.results.pdfua.status, "passed");
    assert_eq!(report.results.wcag.status, "passed");
}

#[test]
fn contrast_fixtures_enforce_wcag_aa_and_aaa() {
    let scan = |name: &str| {
        let file = format!("{name}.pdf");
        let path = repo_root().join("fixtures").join("pdfs").join(&file);
        let bytes = std::fs::read(&path).unwrap_or_else(|e| panic!("missing {file}: {e}"));
        Scanner::scan_bytes(&bytes, &file, None).unwrap_or_else(|e| panic!("scan {file}: {e}"))
    };
    let count = |report: &pave_core::ScanReport, id: &str| -> usize {
        report
            .issues
            .iter()
            .filter(|g| g.id == id)
            .map(|g| g.occurrence_count)
            .sum()
    };
    const AA: &str = "text-contrast/below-aa";
    const AAA: &str = "text-contrast/below-aaa";

    // Low-contrast normal text on white fails AA.
    let r = scan("contrast-aa-fail-white");
    assert_eq!(count(&r, AA), 1);
    assert_eq!(r.results.wcag.status, "failed");

    // #666666 on white (~5.74:1) passes AA and warns AAA, which is no part of the WCAG result.
    let r = scan("contrast-aaa-warning");
    assert_eq!(count(&r, AA), 0);
    assert_eq!(count(&r, AAA), 1);
    assert_eq!(r.results.wcag.status, "passed");
    assert_eq!(r.results.quality.unwrap().status, "warning");

    // 18 pt and 14 pt bold (~3.54:1) pass AA (3.0:1 large threshold) and warn AAA (< 4.5:1).
    for large_fixture in ["contrast-large-18pt-pass", "contrast-large-14pt-bold"] {
        let r = scan(large_fixture);
        assert_eq!(count(&r, AA), 0, "{large_fixture} must pass AA");
        assert_eq!(count(&r, AAA), 1, "{large_fixture} must warn AAA");
        assert_eq!(r.results.wcag.status, "passed");
        assert_eq!(r.results.quality.unwrap().status, "warning");
    }

    // White on dark navy passes both AA and AAA.
    let r = scan("contrast-white-on-dark-fill");
    assert_eq!(count(&r, AA), 0);
    assert_eq!(count(&r, AAA), 0);
    assert_eq!(r.results.wcag.status, "passed");

    // Dark gray on dark gray fails AA.
    let r = scan("contrast-low-on-fill");
    assert_eq!(count(&r, AA), 1);
    assert_eq!(r.results.wcag.status, "failed");

    // Translucent 0.25 alpha black text on white fails AA.
    let r = scan("contrast-alpha-text");
    assert_eq!(count(&r, AA), 1);
    assert_eq!(r.results.wcag.status, "failed");

    // Image backdrop: 1 pass (dark image), 1 AA fail (light image).
    let r = scan("contrast-image-backdrop");
    assert_eq!(count(&r, AA), 1);
    assert_eq!(count(&r, AAA), 0);

    // Axial shading white->black fails AA under dark region.
    let r = scan("contrast-axial-gradient");
    assert_eq!(count(&r, AA), 1);

    // Invisible 3 Tr and 0 ca text are skipped.
    let r = scan("contrast-invisible-tr3-exempt");
    assert_eq!(count(&r, AA), 0);
    assert_eq!(count(&r, AAA), 0);
    assert_eq!(r.results.wcag.status, "passed");

    // Direct inline /Resources /Shading (Form indirect /Resources + Page direct /Resources):
    // 1 pass (white on dark inline shading), 1 AA fail (white on light inline shading).
    let r = scan("contrast-direct-shading-resource");
    assert_eq!(count(&r, AA), 1);
    assert_eq!(count(&r, AAA), 0);
    assert_eq!(r.results.wcag.status, "failed");

    // Direct inline Type 2 shading /Pattern passes WCAG AA and AAA.
    let r = scan("contrast-direct-shading-pattern");
    assert_eq!(count(&r, AA), 0);
    assert_eq!(count(&r, AAA), 0);
    assert_eq!(r.results.wcag.status, "passed");

    // CalRGB /Gamma + /Matrix + Bradford /WhitePoint conversion: linear mid-gray fails AA,
    // while high-gamma dark passes AA and AAA.
    let r = scan("contrast-calrgb-gamma");
    assert_eq!(count(&r, AA), 1);
    assert_eq!(count(&r, AAA), 0);
    assert_eq!(r.results.wcag.status, "failed");
}

/// The contrast ratios of the texts of a fixture that are below the minimum, from the top.
fn low_ratios(name: &str) -> Vec<f64> {
    ratios_of("text-contrast/below-aa", name)
}

/// The contrast ratios in the finding `id` of a fixture, from the top.
fn ratios_of(id: &str, name: &str) -> Vec<f64> {
    let report = Scanner::scan_bytes(&build(name), name, None).expect("scan");
    let mut issues = report.issues.iter();
    let Some(issue) = issues.find(|issue| issue.id == id) else {
        return Vec::new();
    };
    let mut found: Vec<_> = (issue.occurrences.iter())
        .map(|place| {
            let context = place.context.as_deref().expect("context");
            let ratio = context.strip_prefix("Contrast ratio ").expect("ratio");
            let ratio = ratio.split(':').next().unwrap().parse::<f64>().unwrap();
            (-place.bounds.as_ref().expect("bounds").bottom, ratio)
        })
        .collect();
    found.sort_by(|a, b| a.0.total_cmp(&b.0));
    found.into_iter().map(|(_, ratio)| ratio).collect()
}

/// Every kind of table leads to the same colours, and at the points of its grid to those in it.
#[test]
fn tables_of_icc_profiles_are_read() {
    use fixture_suite::icc::{cmyk, ink_table_16, ink_table_8, ink_table_curves};
    let [bytes, words, curves] = [ink_table_8(), ink_table_16(), ink_table_curves()]
        .map(|table| Profile::read(&cmyk(table), 4).expect("profile"));
    let is_close =
        |a: [f64; 3], b: [f64; 3], most: f64| a.iter().zip(b).all(|(a, b)| (a - b).abs() < most);
    let steps = [0., 0.3, 1.];
    for i in 0..81 {
        let color = [i / 27, i / 9 % 3, i / 3 % 3, i % 3].map(|step| steps[step]);
        let expected = words.to_rgb(&color);
        assert!(
            is_close(curves.to_rgb(&color), expected, 0.001),
            "{color:?}"
        );
        assert!(is_close(bytes.to_rgb(&color), expected, 0.02), "{color:?}");
    }
    // Paper, and full cyan with CIELAB 58, -38, -50.
    assert!(is_close(words.to_rgb(&[0.; 4]), [1.; 3], 0.001));
    let cyan = words.to_rgb(&[1., 0., 0., 0.]);
    assert!(is_close(cyan, [0., 0.626, 0.888], 0.001), "{cyan:?}");
}

#[test]
fn formulas_of_icc_profiles_are_read() {
    use fixture_suite::icc::{curve, formula, gray, power, profile};
    let value =
        |tag: Vec<u8>, x: f64| Profile::read(&gray(tag), 1).expect("profile").to_rgb(&[x])[0];
    // The light of a curve, as sRGB writes it.
    let written = |light: f64| {
        if light <= 0.0031308 {
            12.92 * light
        } else {
            1.055 * light.powf(1. / 2.4) - 0.055
        }
    };
    for (tag, x, light) in [
        (power(2.), 0.5, 0.25),
        (curve(&[]), 0.5, 0.5),
        (curve(&[0, 16384, 65535]), 0.25, 0.125),
        (formula(0, &[2.]), 0.5, 0.25),
        (formula(1, &[2., 2., -0.5]), 0.5, 0.25),
        (formula(1, &[2., 2., -0.5]), 0.2, 0.),
        (formula(2, &[2., 2., -0.5, 0.1]), 0.5, 0.35),
        (formula(2, &[2., 2., -0.5, 0.1]), 0.2, 0.1),
        (formula(3, &[2., 1., 0., 0.5, 0.4]), 0.5, 0.25),
        (formula(3, &[2., 1., 0., 0.5, 0.4]), 0.3, 0.15),
        (formula(4, &[2., 1., 0., 0.5, 0.4, 0.2, 0.1]), 0.5, 0.45),
        (formula(4, &[2., 1., 0., 0.5, 0.4, 0.2, 0.1]), 0.3, 0.25),
    ] {
        let found = value(tag, x);
        assert!(
            (found - written(light)).abs() < 0.001,
            "{found} for {light}"
        );
    }
    // The curve of a profile that leads to CIELAB gives the lightness.
    let lightness = profile(b"GRAY", b"Lab ", &[(b"kTRC", power(1.))]);
    let found = Profile::read(&lightness, 1)
        .expect("profile")
        .to_rgb(&[0.5]);
    assert!((found[0] - 0.466).abs() < 0.001, "{found:?}");
}

/// A damaged profile is not used or gives some colour, but never stops the scan.
#[test]
fn damaged_icc_profiles_are_bounded() {
    use fixture_suite::icc::{cmyk, curve, formula, gray, ink_table_16, ink_table_8};
    use fixture_suite::icc::{ink_table_curves, rgb, WIDE_GAMUT};
    let profiles = [
        (1, gray(curve(&[0, 9, 65535]))),
        (
            3,
            rgb(formula(4, &[2., 1., 0., 0.5, 0.4, 0.2, 0.1]), WIDE_GAMUT),
        ),
        (4, cmyk(ink_table_16())),
        (4, cmyk(ink_table_curves())),
        (4, cmyk(ink_table_8())),
    ];
    let try_it = |bytes: &[u8], components: usize| {
        let Some(profile) = Profile::read(bytes, components) else {
            return;
        };
        for color in [[0.; 4], [0.4; 4], [1.; 4], [f64::NAN; 4], [1e300; 4]] {
            let rgb = profile.to_rgb(&color[..components]);
            assert!(rgb.iter().all(|v| (0. ..=1.).contains(v)), "{rgb:?}");
        }
    };
    for (components, bytes) in profiles {
        assert!(Profile::read(&bytes, components).is_some());
        for other in (0..6).filter(|&n| n != components) {
            assert!(Profile::read(&bytes, other).is_none());
        }
        for at in 0..bytes.len() {
            try_it(&bytes[..at], components);
            for value in [0, 1, 2, 0x7F, 0x80, 0xFF] {
                let mut damaged = bytes.clone();
                damaged[at] = value;
                try_it(&damaged, components);
            }
        }
    }
}

/// Expected ratios follow from the formulas of ISO 32000-1 and ICC.1.
#[test]
fn colours_are_converted_as_their_spaces_say() {
    for (name, expected) in [
        ("contrast-calgray", &[2.10, 2.10, 3.65] as &[f64]),
        ("contrast-icc-gray", &[2.10, 3.65]),
        ("contrast-icc-damaged", &[2.85, 2.85, 2.10]),
        ("contrast-icc-image", &[2.10]),
    ] {
        assert_ratios(name, &low_ratios(name), expected);
    }
}

fn assert_ratios(name: &str, found: &[f64], expected: &[f64]) {
    let is_close = |(a, b): (&f64, &f64)| (a - b).abs() < 0.02;
    assert!(
        found.len() == expected.len() && found.iter().zip(expected).all(is_close),
        "{name}: {found:?} instead of {expected:?}"
    );
}

/// A JPEG in CMYK has the colour that its samples have in the colour space of the image.
#[test]
fn cmyk_jpegs_have_the_colours_of_their_space() {
    let name = "contrast-cmyk-jpeg";
    let ratios = low_ratios(name);
    let (device, own) = (ratios[0], ratios[8]);
    assert!((device - own).abs() > 0.05, "{device} and {own}");
    assert_ratios(name, &ratios, &[[device; 8], [own; 8]].concat());
}

/// Own colour transforms count for everything that the contrast check looks at.
#[test]
fn own_colour_transforms_apply_everywhere() {
    use pave_core::hooks::{ColorHooks, ColorTransform, ScanHooks};
    use std::sync::Arc;

    #[derive(Debug)]
    struct Black;
    impl ColorTransform for Black {
        fn eval8(&self, _: &[u8]) -> [u8; 3] {
            [0; 3]
        }
    }
    impl ColorHooks for Black {
        fn icc_transform(
            &self,
            _: &lopdf::Document,
            _: &lopdf::Stream,
            components: usize,
        ) -> Option<Arc<dyn ColorTransform>> {
            assert_eq!(components, 1);
            Some(Arc::new(Black))
        }
        fn cmyk_transform(&self) -> Option<Arc<dyn ColorTransform>> {
            Some(Arc::new(Black))
        }
    }
    impl ScanHooks for Black {
        fn colors(&self) -> Option<Arc<dyn ColorHooks>> {
            Some(Arc::new(Black))
        }
    }

    let name = "contrast-white-on-white";
    // White on white in all lines but the last one, where a mask of white shows a black box.
    assert_ratios(name, &low_ratios(name), &[1.; 10]);
    // White on black in all of them, and a mask of black.
    let report = Scanner::scan_bytes_with_hooks(&build(name), name, None, &Black).expect("scan");
    let mut issues = report.issues.iter();
    let found = issues.find(|issue| issue.id == "text-contrast/below-aa");
    let places = &found.expect("the last line").occurrences;
    let heights: Vec<_> = places.iter().map(|p| p.bounds.unwrap().bottom).collect();
    assert!(
        matches!(heights[..], [bottom] if bottom < 210.),
        "{heights:?}"
    );
}

/// What a text shows depends on its render mode, and how much contrast it needs on its weight.
#[test]
fn texts_are_measured_as_they_are_painted() {
    for (name, expected) in [
        ("contrast-text-clip", &[2.85, 1.29] as &[f64]),
        ("contrast-text-outlined", &[1.61, 1.61, 1.61]),
        ("contrast-text-clip-beside", &[]),
        ("contrast-bold-stroke", &[3.55, 3.55]),
        ("contrast-bold-font", &[3.55; 4]),
        ("contrast-invisible-tr3-exempt", &[]),
        ("contrast-artifact", &[]),
        ("contrast-covered-under-rect-clip", &[1.41]),
        ("contrast-stencil", &[1.61]),
        ("contrast-mesh", &[1.31, 1.31, 1.31, 1.31, 1.31, 1.31, 1.66]),
        ("contrast-mask-backdrop", &[1.66]),
    ] {
        assert_ratios(name, &low_ratios(name), expected);
        assert!(findings_of("text-contrast", name)
            .iter()
            .all(|(finding, _)| finding != "not-checked"));
    }
}

/// A background is not ignored if its colour is unknown.
/// A line is one place, however many strings paint it.
#[test]
fn light_text_is_listed_by_lines() {
    let name = "contrast-lines";
    let report = Scanner::scan_bytes(&build(name), name, None).expect("scan");
    let contexts = |id: &str| -> Vec<_> {
        let issue = report.issues.iter().find(|issue| issue.id == id).unwrap();
        let places = issue.occurrences.iter();
        places.map(|place| place.context.clone().unwrap()).collect()
    };
    let low = |ratio: &str, text: &str| {
        format!("Contrast ratio {ratio}:1 (minimum 4.5:1 for normal text, 10.0 pt): \"{text}\"")
    };
    assert_eq!(
        contexts("text-contrast/below-aa"),
        [
            low("2.11", "Pale line"),
            low("2.11", "One"),
            low("1.25", "two"),
            low("2.11", "Left"),
            low("2.11", "right"),
            low("2.11", "Column"),
            low("2.11", "Column"),
        ]
    );
    let grey =
        "Contrast ratio 5.74:1 (enhanced 7.0:1 recommended for normal text, 10.0 pt): \"Grey line\"";
    assert_eq!(contexts("text-contrast/below-aaa"), [grey]);
}

#[test]
fn unknown_backgrounds_are_pointed_out() {
    let name = "contrast-background-lost";
    let mut found = places("text-contrast/not-checked", name);
    found.sort_by_key(|place| -place.2);
    let lines: Vec<_> = found.iter().map(|place| (598 - place.2) / 40).collect();
    assert_eq!(lines, [0, 1, 2, 3, 4, 5, 6]);
    assert_eq!(findings_of("text-contrast", name).len(), 1);
}

/// The text of form fields and free text is on the page like any other.
#[test]
fn texts_of_annotations_are_measured() {
    let id = "text-contrast/below-aa";
    let on_dark = 1.66;
    let expected = [1.41, 1.41, 1.41, on_dark];
    assert_ratios(id, &low_ratios("contrast-appearance"), &expected);
    // Each is inside of the place of its annotation.
    let lines: Vec<_> = (places(id, "contrast-appearance").into_iter())
        .map(|(page, left, bottom)| {
            assert!(page == 1 && (72..80).contains(&left), "{left}");
            (630 - bottom) / 30
        })
        .collect();
    assert_eq!(lines, [0, 4, 5, 6]);

    assert_eq!(
        findings_of("text-contrast", "contrast-appearance-not-shown"),
        []
    );
    let damaged = "contrast-appearance-damaged";
    let found = findings_of("text-contrast", damaged);
    assert!(matches!(&found[..], [(finding, _)] if finding == "not-checked"));
    assert_eq!(findings_of("page-content", damaged), []);
}

/// Text in an artifact is not part of the content, but people see it.
#[test]
fn light_text_in_artifacts_is_pointed_out() {
    let id = "text-contrast/artifact";
    assert_ratios(id, &ratios_of(id, "contrast-artifact"), &[1.41, 1.41, 1.25]);
    assert_ratios(
        id,
        &ratios_of(id, "contrast-covered-under-rect-clip"),
        &[1.41],
    );
    assert_eq!(failures("contrast-artifact", "wcag"), [""; 0]);
}

#[test]
fn iso14289_public_parity_fixtures_enforce_spec_rules() {
    let scan = |name: &str| {
        let file = format!("{name}.pdf");
        let path = repo_root().join("fixtures").join("pdfs").join(&file);
        let bytes = std::fs::read(&path).unwrap_or_else(|e| panic!("missing {file}: {e}"));
        Scanner::scan_bytes(&bytes, &file, None).expect("scan succeeds")
    };
    let has_issue = |name: &str, id: &str| -> bool {
        let report = scan(name);
        report.issues.iter().any(|i| i.id == id)
    };

    assert!(has_issue(
        "meta-pdfua-wrong-prefix",
        "pdfua-identifier/missing"
    ));
    assert!(has_issue(
        "struct-circular-rolemap",
        "role-map-cycle/circular"
    ));
    assert!(has_issue(
        "struct-note-duplicate-id",
        "note-id-unique/duplicate"
    ));
    assert!(has_issue(
        "doc-oc-configs-missing-name",
        "layer-name/missing"
    ));
    assert!(has_issue(
        "xobject-reference-ref",
        "reference-xobject/present"
    ));
    assert!(has_issue(
        "text-bdc-expansion-no-lang",
        "expansion-language/undetermined"
    ));
    assert!(has_issue(
        "text-type0-cmap-mismatch",
        "cmap-writing-mode/mismatch"
    ));
    assert!(has_issue(
        "text-type0-cmap-mismatch",
        "cid-registry/mismatch"
    ));
    assert!(has_issue(
        "text-type0-cmap-mismatch",
        "cid-ordering/mismatch"
    ));
    assert!(has_issue(
        "text-type0-cmap-mismatch",
        "cid-supplement/too-low"
    ));
    assert!(has_issue(
        "doc-dynamic-xfa-needs-rendering",
        "xfa-form/dynamic"
    ));
    assert!(has_issue(
        "font-nonsymbolic-tt-non-agl",
        "truetype-glyph-names/unlisted"
    ));
    assert!(has_issue(
        "annot-missing-rect-preserves-page-text",
        "content-tagging/untagged-text"
    ));
    assert!(has_issue(
        "annot-missing-rect-preserves-page-text",
        "text-language/undetermined"
    ));
    assert!(has_issue(
        "font-type0-unembedded-non-table118-cmap",
        "cmap-embedding/not-embedded"
    ));
    assert!(has_issue(
        "struct-standard-remapped-to-unmapped",
        "role-map-standard/remapped"
    ));
    assert!(has_issue(
        "struct-standard-remapped-to-unmapped",
        "role-map-custom/unmapped"
    ));
    assert!(has_issue(
        "font-type0-usecmap-custom-stream",
        "cmap-parent/not-predefined"
    ));
    assert!(!has_issue(
        "font-type0-usecmap-predefined-valid",
        "cmap-parent/not-predefined"
    ));
    assert!(!has_issue(
        "struct-circular-rolemap",
        "role-map-custom/unmapped"
    ));
    assert!(has_issue(
        "struct-rolemap-chain-unmapped",
        "role-map-custom/unmapped"
    ));
    assert!(has_issue(
        "meta-pdfuaid-dual-prefix-wrong",
        "pdfua-identifier/missing"
    ));
    assert!(!has_issue(
        "text-type0-truncated-trailing-byte",
        "unicode-mapping/unmapped"
    ));
    assert!(has_issue("doc-outlines-cycle", "file-syntax/unreadable"));

    // ISO 14289-1 7.20: Reference XObject drawn on page 1 must report pageNumber: 1.
    let ref_report = scan("xobject-reference-ref");
    let ref_issue = ref_report
        .issues
        .iter()
        .find(|i| i.id == "reference-xobject/present")
        .expect("xobject-reference-ref finding");
    assert_eq!(ref_issue.occurrences[0].page_number, Some(1));

    // ISO 32000-1 Table 111: "(A B)" at 20pt with A=667, MissingWidth=278, B=667 -> width = 32.24pt.
    let pdf20_report = scan("text-pdf20-standard14-firstchar-widths");
    let f2_issue = pdf20_report
        .issues
        .iter()
        .find(|i| i.id == "font-embedding/not-embedded")
        .expect("unembedded Helvetica finding");
    let bounds = f2_issue.occurrences[0]
        .bounds
        .expect("Helvetica text run bounds");
    assert!(
        ((bounds.right - bounds.left) - 32.24).abs() < 0.05,
        "expected ISO FirstChar+MissingWidth advance ~32.24pt, got {}",
        bounds.right - bounds.left
    );

    // ISO 32000-1 9.7.6.2: truncated trailing byte in composite Type 0 CMap has zero advance width.
    let trunc_bytes = std::fs::read(
        repo_root()
            .join("fixtures")
            .join("pdfs")
            .join("text-type0-truncated-trailing-byte.pdf"),
    )
    .expect("read text-type0-truncated-trailing-byte.pdf");
    let trunc_doc = lopdf::Document::load_mem(&trunc_bytes).expect("load truncated byte fixture");
    let trunc_pages: Vec<_> = trunc_doc.get_pages().values().copied().collect();
    let trunc_content = pave_core::content_model::load(&trunc_doc, &trunc_pages);
    let text_leaves: Vec<_> = trunc_content[0]
        .leaves
        .iter()
        .filter(|l| l.kind == pave_core::content_model::LeafKind::Text)
        .collect();
    assert!(text_leaves.len() >= 2);
    let last_rect = text_leaves.last().unwrap().rects[0]
        .expect("truncated trailing byte text run keeps zero-width cell");
    assert!(
        (last_rect.right - last_rect.left).abs() < 1e-6,
        "expected zero advance width on truncated composite byte, got {}",
        last_rect.right - last_rect.left
    );

    // ISO 14289-1 7.2 / BCP 47: unassigned two-letter primary language subtag (JP).
    assert!(has_issue(
        "meta-lang-unknown-primary-2letter",
        "document-language/unknown"
    ));
    assert!(has_issue(
        "meta-lang-unknown-primary-2letter",
        "page-language/unknown"
    ));

    // ISO 32000-1 7.3.5 / ISO 14289-1 7.1: invalid UTF-8 RoleMap target preserved & reported.
    let rm_report = scan("struct-rolemap-invalid-utf8");
    let rm_issue = rm_report
        .issues
        .iter()
        .find(|i| i.id == "role-map-custom/unmapped")
        .expect("invalid UTF-8 RoleMap finding");
    assert_eq!(rm_issue.occurrence_count, 2);

    // ISO 32000-1 7.3.9: /StructTreeRoot null treated as omitted; page content still walked.
    assert!(has_issue(
        "doc-struct-tree-root-null",
        "content-tagging/untagged-text"
    ));
    assert!(has_issue(
        "doc-struct-tree-root-null",
        "content-tagging/untagged-path"
    ));

    // ISO 32000-1 7.3.8.1: horizontal space before endstream recovered in lenient mode.
    assert!(has_issue(
        "parse-stream-space-before-endstream",
        "content-tagging/untagged-path"
    ));

    // ISO 32000-1 7.5.4: mis-numbered object header does not clobber /Catalog.
    let xref_report = scan("parse-xref-misnumbered-header");
    assert_eq!(xref_report.document.pages, 1);
    assert!(xref_report
        .issues
        .iter()
        .any(|i| i.id == "content-tagging/untagged-path"));

    // ISO 32000-1 7.3.10: empty indirect object (n g obj endobj) loads as null.
    let empty_bytes = std::fs::read(
        repo_root()
            .join("fixtures")
            .join("pdfs")
            .join("parse-empty-indirect-object.pdf"),
    )
    .expect("read parse-empty-indirect-object.pdf");
    let empty_doc = lopdf::Document::load_mem(&empty_bytes).expect("load empty-object fixture");
    assert_eq!(empty_doc.get_object((5, 0)).unwrap(), &lopdf::Object::Null);
    assert!(has_issue(
        "parse-empty-indirect-object",
        "content-tagging/untagged-path"
    ));

    // ISO 32000-1 7.5.4: stray out-of-xref object header resolves under its xref entry.
    let stray_report = scan("parse-xref-stray-misnumbered-header");
    assert_eq!(stray_report.document.pages, 1);
    assert!(stray_report
        .issues
        .iter()
        .any(|i| i.id == "content-tagging/untagged-path"));

    // ISO 32000-1 7.5.4: shifted xref table preserves declared header IDs.
    let shifted_report = scan("parse-xref-shifted-by-one");
    assert_eq!(shifted_report.document.pages, 1);
    assert!(shifted_report
        .issues
        .iter()
        .any(|i| i.id == "content-tagging/untagged-path"));

    // ISO 32000-1 Table 30: non-stream entry in page /Contents array reports InvalidContentStream.
    assert!(has_issue(
        "parse-page-contents-non-stream",
        "file-syntax/content-stream"
    ));

    // ISO 32000-1 7.3.10 & Table 5: indirect /Filter stream resolves cleanly for decompression.
    assert!(has_issue(
        "parse-stream-indirect-filter",
        "content-tagging/untagged-path"
    ));

    // ISO 32000-1 Table 58: ExtGState /Font [font_ref size] updates active font size.
    let gs_font_report = scan("text-extgstate-font");
    let gs_occ = gs_font_report
        .issues
        .iter()
        .find(|i| i.id == "content-tagging/untagged-text")
        .and_then(|i| i.occurrences.first())
        .and_then(|o| o.bounds)
        .expect("text-extgstate-font reports untagged text bounds");
    // 0.01 CTM * 2000 pt font size = 20 pt effective height (would be ~0.12 pt if /Font were ignored).
    assert!(
        (gs_occ.top - gs_occ.bottom) > 15.0,
        "expected ~20 pt text height from ExtGState /Font, got {}",
        gs_occ.top - gs_occ.bottom
    );

    // ISO 32000-1 Table 322: missing /ParentTree when structure elements hold MCIDs.
    assert!(has_issue(
        "struct-missing-parent-tree",
        "parent-tree/absent"
    ));

    // ISO 32000-1 Table 109: invalid TJ element reports InvalidContentStream while keeping valid text.
    assert!(has_issue(
        "content-tj-invalid-element",
        "file-syntax/content-stream"
    ));
    assert!(has_issue(
        "content-tj-invalid-element",
        "content-tagging/untagged-text"
    ));

    // ISO 32000-1 8.10: shared /Resources dictionary across Form XObjects terminates in O(N).
    assert!(has_issue(
        "xobject-shared-resources-dag",
        "content-tagging/untagged-text"
    ));

    // ISO 32000-1 7.3.10 & 7.6.1: indirect /O inside /Encrypt decrypts and scans cleanly.
    assert!(has_issue(
        "parse-encrypt-indirect-o",
        "content-tagging/untagged-path"
    ));

    // ISO 32000-1 7.2.3 & 7.5.7: PDF comments in ObjStm header and before objects parse cleanly.
    let objstm_report = scan("parse-objstm-comments");
    assert_eq!(objstm_report.document.pages, 1);
    assert!(objstm_report
        .issues
        .iter()
        .any(|i| i.id == "content-tagging/untagged-path"));

    // ISO 32000-1 7.3.5: non-UTF-8 Name /Box#c2 mapped to /Figure in /RoleMap resolves cleanly.
    assert!(has_issue(
        "struct-non-utf8-rolemap-name",
        "figure-alt/missing"
    ));
    assert!(!has_issue(
        "struct-non-utf8-rolemap-name",
        "role-map-custom/unmapped"
    ));

    // ISO 32000-1 14.7.4.2 & 14.7.4.4: orphaned /Page dictionary with /Parent -> /Kids does not
    // report StructurePageMissing, and is still checked for /StructParents in ParentTree.
    assert!(!has_issue(
        "struct-orphan-page-pg",
        "file-syntax/structure-page-missing"
    ));
    assert!(has_issue(
        "struct-orphan-page-pg",
        "parent-tree/page-key-missing"
    ));

    // ISO 32000-1 7.9.5: inverted annotation /Rect [150 250 50 200] intersects page CropBox.
    assert!(has_issue(
        "annot-inverted-rect",
        "annotation-tagging/untagged"
    ));
    assert!(has_issue("annot-inverted-rect", "annotation-alt/missing"));

    // ISO 32000-1 Table 122 / 9.4.4: zero-height descriptor preserves horizontal /Widths bounds.
    let zh_report = scan("font-zero-ascent-descent");
    let zh_bounds = zh_report
        .issues
        .iter()
        .find(|i| i.id == "content-tagging/untagged-text")
        .and_then(|i| i.occurrences.first())
        .and_then(|o| o.bounds)
        .expect("font-zero-ascent-descent preserves horizontal baseline bounds");
    assert!((zh_bounds.left - 72.0).abs() < 0.05);
    assert!((zh_bounds.right - 90.0).abs() < 0.05);
    assert!((zh_bounds.bottom - 700.0).abs() < 0.05);
    assert!((zh_bounds.top - 700.0).abs() < 0.05);

    // ISO 32000-1 9.7.6.2: rectangular per-byte codespace rejects <8220> under <8140><9FFC>
    // (partial-matches 2 bytes as .notdef CID 0, width DW 500 -> 25 pt total + unmapped Unicode).
    let rect_cmap = scan("cmap-rectangular-codespace");
    let rect_bounds = rect_cmap
        .issues
        .iter()
        .find(|i| i.id == "content-tagging/untagged-text")
        .and_then(|i| i.occurrences.first())
        .and_then(|o| o.bounds)
        .expect("cmap-rectangular-codespace reports untagged text bounds");
    assert!(
        ((rect_bounds.right - rect_bounds.left) - 25.0).abs() < 0.05,
        "expected 25 pt advance (10 + 5 + 10), got {}",
        rect_bounds.right - rect_bounds.left
    );
    assert!(rect_cmap
        .issues
        .iter()
        .any(|i| i.id == "unicode-mapping/unmapped"));

    // ISO 32000-1 9.7.5.3: /Identity-V usecmap inherits 2-byte codespace and identity mapping
    // while child cidchar overrides <0001> -> CID 5 (4 pt + 10 pt = 14 pt total).
    let uc_report = scan("cmap-usecmap-identity-v");
    let uc_bounds = uc_report
        .issues
        .iter()
        .find(|i| i.id == "content-tagging/untagged-text")
        .and_then(|i| i.occurrences.first())
        .and_then(|o| o.bounds)
        .expect("cmap-usecmap-identity-v reports untagged text bounds");
    assert!(
        ((uc_bounds.right - uc_bounds.left) - 14.0).abs() < 0.05,
        "expected 14 pt advance (4 + 10), got {}",
        uc_bounds.right - uc_bounds.left
    );

    // ISO 32000-1 7.5.7: self-referential ObjStm /Length terminates cleanly without stack overflow.
    let cycle_report = scan("parse-objstm-length-cycle");
    assert_eq!(cycle_report.document.pages, 1);
    assert!(cycle_report
        .issues
        .iter()
        .any(|i| i.id == "content-tagging/untagged-path"));

    // ISO 32000-1 7.5.7 & 7.5.8.2: Type 2 xref container with non-standard /Type loads leniently.
    let nonstd_report = scan("parse-objstm-nonstandard-type");
    assert_eq!(nonstd_report.document.pages, 1);
    assert!(nonstd_report
        .issues
        .iter()
        .any(|i| i.id == "content-tagging/untagged-path"));

    // ISO 32000-1 8.11.2.2 & 8.11.3.3: Form XObjects hidden via /OC (indirect OCMD and /VE)
    // do not pollute the visible contrast backdrop behind black text on white paper.
    let oc_report = scan("contrast-xobject-oc-hidden");
    assert_eq!(oc_report.results.pdfua.status, "passed");
    assert_eq!(oc_report.results.wcag.status, "passed");
    assert!(
        !oc_report
            .issues
            .iter()
            .any(|i| i.id.starts_with("text-contrast")),
        "hidden Form XObject /OC layers must not cause contrast failures: {:?}",
        oc_report.issues
    );

    // ISO 32000-1 11.6.5.2: Luminosity /SMask Form XObjects painting text modulate masked
    // text opacity (white mask text passes 21:1; 0.2 gray mask text fails AA with 1 occurrence).
    let smask_report = scan("contrast-smask-text");
    assert_eq!(smask_report.results.pdfua.status, "passed");
    let smask_fail = smask_report
        .issues
        .iter()
        .find(|i| i.id == "text-contrast/below-aa")
        .expect("0.2 luminosity /SMask text must fail AA contrast");
    assert_eq!(
        smask_fail.occurrence_count, 1,
        "only the 0.2 gray masked run should fail; white masked run must pass"
    );

    // ISO 32000-1 8.7.3: Colored PatternType 1 tiling patterns painting text render in both
    // backdrop rectangles and pattern-filled text (only the yellow pattern text fails AA).
    let pat_report = scan("contrast-tiling-pattern-text");
    assert_eq!(pat_report.results.pdfua.status, "passed");
    let pat_fail = pat_report
        .issues
        .iter()
        .find(|i| i.id == "text-contrast/below-aa")
        .expect("yellow text-filled tiling pattern must fail AA contrast");
    assert_eq!(
        pat_fail.occurrence_count, 1,
        "white-on-blue-tiled-text and blue-tiled-text must pass; only yellow-tiled-text fails"
    );

    // ISO 32000-1 8.7.3 & 11.3.4: Pattern alpha is preserved when compositing pattern-filled text.
    let pat_alpha_report = scan("contrast-tiling-pattern-alpha");
    assert_eq!(pat_alpha_report.results.pdfua.status, "passed");
    let pat_alpha_fail = pat_alpha_report
        .issues
        .iter()
        .find(|i| i.id == "text-contrast/below-aa")
        .expect("0.15-alpha black tiling pattern on white must fail AA contrast");
    assert_eq!(pat_alpha_fail.occurrence_count, 1);

    // ISO 14289-1 7.21.3.1 & ISO 32000-1 Table 118: Predefined CJK CMap names validate
    // CIDSystemInfo compatibility (Supplement >= CMap supplement, matching Registry & Ordering).
    let cmap_csi_report = scan("font-type0-predefined-cmap-csi");
    let sup_issue = cmap_csi_report
        .issues
        .iter()
        .find(|i| i.id == "cid-supplement/too-low")
        .expect("UniJIS-UCS2-H with CIDFont Supplement 2 < 4 must fail");
    assert_eq!(sup_issue.occurrence_count, 1);
    let ord_issue = cmap_csi_report
        .issues
        .iter()
        .find(|i| i.id == "cid-ordering/mismatch")
        .expect("GBK-EUC-H (GB1) with CIDFont Ordering Japan1 must fail");
    assert_eq!(ord_issue.occurrence_count, 1);

    // ISO 32000-1 8.7.4 & 11.6.5.2: PatternType 2 shading patterns inside a depth-2
    // Luminosity /SMask within a PatternType 1 tiling pattern evaluate accurately.
    let smask_sh_report = scan("contrast-tiling-pattern-smask-shading");
    assert_eq!(smask_sh_report.results.pdfua.status, "passed");
    let smask_sh_fail = smask_sh_report
        .issues
        .iter()
        .find(|i| i.id == "text-contrast/below-aa")
        .expect("0.25-gray shaded SMask inside tiling pattern must fail AA contrast");
    assert_eq!(smask_sh_fail.occurrence_count, 1);

    // ISO 32000-1 14.7.4.4: Orphaned /Page dictionaries linked to /Pages still validate
    // their /ParentTree entries for inconsistent and missing MCIDs.
    let orphan_pt = scan("parent-tree-orphan-pg");
    let inc = orphan_pt
        .issues
        .iter()
        .find(|i| i.id == "parent-tree/entry-mismatch")
        .expect("orphan page MCID 0 pointing to wrong owner must fail");
    assert_eq!(inc.occurrence_count, 1);
    let mis = orphan_pt
        .issues
        .iter()
        .find(|i| i.id == "parent-tree/mcid-missing")
        .expect("orphan page MCID 1 past ParentTree array must fail");
    assert_eq!(mis.occurrence_count, 1);

    // ISO 32000-1 7.7.3.3: /Contents array splitting a literal string across streams must not
    // inject a synthetic LF byte into the string payload.
    let split_str = scan("split-contents-literal-string");
    assert_eq!(split_str.results.pdfua.status, "passed");
    assert!(
        !split_str
            .issues
            .iter()
            .any(|i| i.id == "unicode-mapping/unmapped"),
        "split literal string across /Contents streams must not inject unmapped LF"
    );

    // ISO 32000-1 7.7.3.2: Cyclic /Pages tree nodes must terminate without duplicating pages.
    let cycle = scan("pages-tree-cycle");
    assert_eq!(cycle.document.pages, 1);
    assert_eq!(cycle.results.pdfua.status, "passed");

    // ISO 14289-1 7.15: Dynamic XFA check requires /AcroForm /XFA plus either
    // /NeedsRendering true or config/dynamicRender = required.
    let xfa_nr = scan("doc-dynamic-xfa-needs-rendering");
    assert!(
        xfa_nr.issues.iter().any(|i| i.id == "xfa-form/dynamic"),
        "/AcroForm /XFA with /NeedsRendering true must fail xfa-form"
    );
    let no_xfa_nr = scan("doc-needs-rendering-without-xfa");
    assert_eq!(no_xfa_nr.results.pdfua.status, "passed");
    assert!(
        !no_xfa_nr.issues.iter().any(|i| i.id == "xfa-form/dynamic"),
        "/NeedsRendering true without /AcroForm /XFA must not report dynamic XFA"
    );
    let xfa_cfg_req = scan("doc-dynamic-xfa-config-required");
    assert!(
        xfa_cfg_req
            .issues
            .iter()
            .any(|i| i.id == "xfa-form/dynamic"),
        "/AcroForm /XFA with <dynamicRender>required</dynamicRender> must fail xfa-form"
    );
    let xfa_static = scan("doc-static-xfa-ok");
    assert_eq!(xfa_static.results.pdfua.status, "passed");
    assert!(
        !xfa_static.issues.iter().any(|i| i.id == "xfa-form/dynamic"),
        "static XFA (<dynamicRender>forbidden</dynamicRender>) must pass xfa-form"
    );

    // ISO 32000-1 7.5.8.2: Incremental XRef stream with /W [0 2 0] loads cleanly.
    let xref2 = scan("xref-stream-two-byte-records");
    assert_eq!(xref2.results.pdfua.status, "passed");

    // ISO 32000-1, Table 100: /OCProperties has to have a /D. ISO 14289-1, 7.10 asks for a name in
    // the one that is there.
    assert_eq!(
        failures("doc-oc-configs-missing-default", "pdfua"),
        ["file-syntax/layer-settings-missing"]
    );

    // ISO 32000-1 8.5.2.1 Table 59: Consecutive `m` overrides the previous `m` with zero vestige.
    let moveto = scan("path-consecutive-moveto-override");
    let path_issue = moveto
        .issues
        .iter()
        .find(|i| i.id == "content-tagging/untagged-path")
        .expect("untagged Form path must fail PathNotTagged");
    let b = path_issue
        .occurrences
        .first()
        .and_then(|o| o.bounds)
        .expect("Form path occurrence must carry bounds");
    assert!(
        (b.left - 10.0).abs() < 1e-3
            && (b.bottom - 10.0).abs() < 1e-3
            && (b.right - 30.0).abs() < 1e-3
            && (b.top - 30.0).abs() < 1e-3,
        "overridden initial moveto (200, 200) must not inflate path bounds: {b:?}"
    );

    // ISO 32000-1 Table 30: Page omitting /MediaBox while providing /CropBox must still walk
    // content and report untagged text and contrast failures rather than silently dropping the page.
    let no_mb = scan("page-missing-mediabox-cropbox-fallback");
    assert!(
        no_mb
            .issues
            .iter()
            .any(|i| i.id == "content-tagging/untagged-text"),
        "page omitting /MediaBox with /CropBox must still report untagged text"
    );
    assert!(
        no_mb
            .issues
            .iter()
            .any(|i| i.id == "text-contrast/below-aa"),
        "page omitting /MediaBox with /CropBox must still evaluate WCAG contrast"
    );

    // ISO 32000-1 §7.4.8 & §8.9.7: DCTDecode inline image whose JPEG EOI (0xFF 0xD9) is
    // followed directly by EI without intervening white space must parse cleanly without
    // emitting file-syntax/content-stream and must report the untagged image.
    let dct_ei = scan("content-inline-dct-eoi-ei");
    assert!(
        !dct_ei
            .issues
            .iter()
            .any(|i| i.id == "file-syntax/content-stream"),
        "DCTDecode inline image ending with 0xFF 0xD9 EI must not emit InvalidContentStream"
    );
    assert!(
        dct_ei
            .issues
            .iter()
            .any(|i| i.id == "content-tagging/untagged-image"),
        "untagged DCTDecode inline image ending with 0xFF 0xD9 EI must report ImageNotTagged"
    );

    // ISO 32000-1 §7.5.4: Valid xref table with shifted object byte offsets must recover
    // the catalog in lenient mode and validate cleanly.
    let shifted = scan("parse-xref-shifted-object-offsets");
    assert!(
        shifted.issues.is_empty(),
        "shifted-xref PDF should recover cleanly in lenient mode, got: {:?}",
        shifted.issues.iter().map(|i| &i.id).collect::<Vec<_>>()
    );

    // ISO 32000-1 §7.9.5 & Table 30: Malformed 3-number /MediaBox must report a defect
    // rather than silently passing the page.
    let bad_mb = scan("page-invalid-mediabox-array");
    assert!(
        bad_mb
            .issues
            .iter()
            .any(|i| { i.id == "file-syntax/content-stream" && i.caption.contains("/MediaBox") }),
        "malformed 3-number /MediaBox must report file-syntax/content-stream: {:?}",
        bad_mb.issues
    );
}

/// The bytes of the named fixture.
fn build(name: &str) -> Vec<u8> {
    let fixture = fixture_suite::all()
        .into_iter()
        .find(|f| f.name == name)
        .unwrap_or_else(|| panic!("no fixture {name}"));
    (fixture.build)()
}

/// The ids of the findings that fail `standard` in the named fixture.
fn failures(name: &str, standard: &str) -> Vec<String> {
    let report = Scanner::scan_bytes(&build(name), name, None).expect("scan");
    report
        .issues
        .iter()
        .filter(|i| i.status == "failed" && i.standards.iter().any(|s| s == standard))
        .map(|i| i.id.clone())
        .collect()
}

/// A finding only counts for WCAG if it breaks one of its criteria, and it says which one.
#[test]
fn every_wcag_failure_names_its_criterion() {
    let goldens = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/golden");
    let mut counted = 0;
    for golden in std::fs::read_dir(goldens).unwrap() {
        let path = golden.unwrap().path();
        let report: serde_json::Value =
            serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
        let mut failed = 0;
        for issue in report["issues"].as_array().unwrap() {
            let has = |list: &str, start: &str| {
                let mut list = issue[list].as_array().unwrap().iter();
                list.any(|item| item.as_str().unwrap().starts_with(start))
            };
            if issue["status"] != "failed" || !has("standards", "wcag") {
                continue;
            }
            failed += issue["occurrenceCount"].as_u64().unwrap();
            let named = has("references", "WCAG 2.2, ");
            assert!(named, "{} in {}", issue["id"], path.display());
        }
        counted += usize::from(failed > 0);
    }
    assert!(counted > 50, "only {counted} reports fail WCAG");
}

/// The report says which criteria the WCAG result is about, and what it leaves open.
/// Someone who reads the report has to be able to look up what the standard asks for.
#[test]
fn every_pdfua_finding_names_its_clause() {
    let goldens = repo_root().join("fixtures/golden");
    let mut without = BTreeSet::new();
    for golden in std::fs::read_dir(goldens).unwrap() {
        let text = std::fs::read_to_string(golden.unwrap().path()).unwrap();
        let report: serde_json::Value = serde_json::from_str(&text).unwrap();
        for issue in report["issues"].as_array().unwrap() {
            let has = |list: &str, start: &str| {
                let list = issue[list].as_array().unwrap();
                list.iter().any(|v| v.as_str().unwrap().starts_with(start))
            };
            let names_clause =
                has("references", "ISO 14289-") || has("references", "ISO/TS 32005:");
            if has("standards", "pdfua") && !names_clause {
                without.insert(issue["id"].as_str().unwrap().to_string());
            }
        }
    }
    assert!(without.is_empty(), "{without:?}");
}

#[test]
fn the_wcag_result_says_what_it_covers() {
    use std::collections::BTreeSet;
    let coverage = |name: &str| {
        let report = Scanner::scan_bytes(&build(name), name, None).expect("scan");
        let wcag = report.results.wcag;
        let target = (wcag.version.as_deref(), wcag.level.as_deref());
        assert_eq!(target, (Some("2.2"), Some("AA")));
        wcag.coverage.expect("coverage")
    };
    let has = |list: &[String], number: &str| list.iter().any(|n| n == number);
    // Only a person can look for captions, and only if there is a film.
    let media = coverage("annot-media-clip-ok");
    assert!(has(&media.partly_checked, "1.2.2") && has(&media.not_checked, "1.2.4"));
    // The basic document has text, but no field and no figure.
    let basic = coverage("clean");
    assert!(has(&basic.partly_checked, "1.4.3") && has(&basic.partly_checked, "3.1.2"));
    assert!(has(&basic.nothing_to_check, "4.1.2") && has(&basic.nothing_to_check, "1.1.1"));
    assert!(has(&basic.nothing_to_check, "1.2.2") && has(&basic.not_checked, "2.3.1"));
    // Nobody knows what is on a page that cannot be found.
    let lost = coverage("page-tree-missing-page");
    assert!(lost.nothing_to_check.is_empty() && has(&lost.not_checked, "4.1.2"));

    // Some document has something for every criterion that there are rules for.
    let (mut checked, mut open) = (BTreeSet::new(), BTreeSet::new());
    for fixture in fixture_suite::all() {
        let coverage = coverage(fixture.name);
        checked.extend(coverage.partly_checked);
        open.extend(coverage.nothing_to_check);
    }
    assert!(open.is_subset(&checked), "{open:?} and {checked:?}");
    assert!(checked.len() >= 9, "{checked:?}");
    // The rules for these only look at links, fields and films, but the document may have more.
    let for_one_thing = ["1.4.1", "1.4.11", "2.2.2", "2.3.1"];
    let without_rules = basic.not_checked.iter();
    let mut without_rules = without_rules.filter(|n| !for_one_thing.contains(&n.as_str()));
    assert!(without_rules.all(|number| !checked.contains(number)));
}

/// A form field has to be recognisable by something with a contrast of 3:1 (WCAG 2.2, 1.4.11). It
/// only counts if people can change it and if nothing else shows where it is.
#[test]
fn fields_need_an_outline_that_can_be_seen() {
    let found = |name| -> Vec<(i64, String)> {
        let places = listed("field-outline/low-contrast", name).into_iter();
        let places = places.map(|place| {
            let context = place["context"].as_str().expect("a ratio").to_string();
            (whole(&place)[2], context)
        });
        places.collect()
    };
    let ratio = |line: i64, ratio: &str| {
        let context = format!("Contrast ratio {ratio}:1 (minimum 3.0:1)");
        (610 - 30 * line, context)
    };
    assert_eq!(
        found("field-outline-faint"),
        [
            ratio(0, "1.17"),
            ratio(1, "1.25"),
            ratio(2, "2.11"),
            ratio(3, "1.17"),
            ratio(4, "2.85"),
        ]
    );
    let failed = failures("field-outline-faint", "wcag");
    assert_eq!(failed, ["field-outline/low-contrast"]);
    assert!(found("field-outline-other").is_empty());
}

/// What cannot be read at one field says nothing about the next one, and a field whose own look
/// cannot be read is not one without a look.
#[test]
fn only_a_field_with_a_look_that_cannot_be_read_is_not_checked() {
    let lines = |id: &str| {
        let places = listed(id, "field-outline-lost").into_iter();
        let lines = places.map(|place| (610 - whole(&place)[2]) / 30);
        lines.collect::<Vec<_>>()
    };
    assert_eq!(lines("field-outline/low-contrast"), [2]);
    assert_eq!(lines("field-outline/not-checked"), [4]);
}

/// Contrast below the enhanced minimum is advice and leaves the result for level AA alone.
#[test]
fn enhanced_contrast_is_advice() {
    let name = "contrast-aaa-warning";
    let report = Scanner::scan_bytes(&build(name), name, None).expect("scan");
    assert_eq!(report.results.wcag.status, "passed");
    let mut issues = report.issues.iter();
    let issue = issues.find(|i| i.id == "text-contrast/below-aaa");
    let issue = issue.expect("advice");
    assert_eq!(issue.status, "warning");
    assert_eq!(issue.standards, ["quality"]);
    assert_eq!(issue.references, ["WCAG 2.2, 1.4.6 (AAA)"]);
}

/// What PDF/UA asks for and WCAG does not is no WCAG failure.
#[test]
fn wcag_is_judged_apart_from_pdfua() {
    for (name, finding, fails_wcag) in [
        ("figure-no-bbox", "figure-bbox/missing", false),
        ("font-not-embedded", "font-embedding/not-embedded", false),
        ("doc-no-metadata", "xmp-metadata/missing", false),
        // A title in the document information does for WCAG 2.4.2 (technique PDF18).
        ("doc-title-info-only", "document-title/missing", false),
        ("doc-no-title", "document-title/missing", true),
        // One link alone has no order (WCAG 2.4.3).
        ("doc-no-tabs", "tab-order/not-structure", false),
        ("doc-no-tabs-two-links", "tab-order/not-structure", true),
        // The caption of a push button is its name (WCAG 4.1.2, technique PDF12).
        ("annot-button-caption", "field-name/missing", false),
        ("annot-button-no-name", "field-name/missing", true),
        ("annot-field-no-tu", "field-name/missing", true),
    ] {
        let fails = |standard| failures(name, standard).contains(&finding.to_string());
        assert!(fails("pdfua"), "{name}");
        assert_eq!(fails("wcag"), fails_wcag, "{name}");
    }
    for name in ["figure-no-bbox", "font-not-embedded", "doc-no-tabs"] {
        assert_eq!(failures(name, "wcag"), [""; 0], "{name}");
    }
}

/// Appearances of annotations are content streams too (ISO 14289-1, 7.21.4.1).
#[test]
fn fonts_that_only_annotations_use_are_checked() {
    let scan = |name| Scanner::scan_bytes(&build(name), name, None).expect("scan");
    let report = scan("font-in-appearance");
    let places = |id: &str| -> Vec<String> {
        let issues = report.issues.iter().filter(|issue| issue.id == id);
        let places = issues.flat_map(|issue| &issue.occurrences);
        places.filter_map(|place| place.context.clone()).collect()
    };
    // The mark of a check box that is off comes after all that is shown.
    let fonts = ["Font Helvetica", "Font Courier", "Font ZapfDingbats"];
    assert_eq!(places("font-embedding/not-embedded"), fonts);
    let is_about_fonts = |id: &str| id.starts_with("font-") || id.starts_with("unicode-");
    let ids = scan("font-in-appearance-not-shown").issues.into_iter();
    let found: Vec<String> = ids.map(|i| i.id).filter(|id| is_about_fonts(id)).collect();
    assert_eq!(found, [""; 0]);
}

/// ISO 32000-1, 9.10.2 takes the characters of a font without `/ToUnicode` from their names, but only
/// if these are in the Adobe Glyph List or among those of Symbol. ZapfDingbats has a list of its own.
#[test]
fn symbols_of_zapf_dingbats_need_a_unicode_value_for_pdfua() {
    let report = Scanner::scan_bytes(&build("font-dingbats"), "", None).expect("scan");
    let about_values = |issue: &&IssueGroup| issue.id.starts_with("unicode-mapping/");
    let found: Vec<_> = report.issues.iter().filter(about_values).collect();
    let [issue] = found.as_slice() else {
        panic!("{found:?}");
    };
    assert_eq!(issue.id, "unicode-mapping/dingbats");
    assert_eq!(
        (issue.status.as_str(), &*issue.standards),
        ("failed", &["pdfua".to_string()][..])
    );
    let places = issue
        .occurrences
        .iter()
        .map(|place| place.context.as_deref());
    let mark = |code| Some(format!("Font ZapfDingbats: character code {code}"));
    let expected = [mark(52), mark(65), mark(52)];
    assert!(
        places.eq(expected.iter().map(|text| text.as_deref())),
        "{issue:?}"
    );
}

/// ISO 32000-1, Table 340: a `Form` element without a `Role` attribute has one child, its field.
#[test]
fn form_elements_hold_one_field_or_say_what_they_show() {
    let scan = |name| Scanner::scan_bytes(&build(name), name, None).expect("scan");
    let report = scan("tree-form-children");
    let about_forms = |issue: &&IssueGroup| issue.id.starts_with("form-element/");
    let found = report.issues.iter().filter(about_forms);
    let found: Vec<_> = found
        .map(|i| (i.id.as_str(), i.occurrences.len()))
        .collect();
    let expected = [
        ("form-element/no-field", 3),
        ("form-element/other-content", 1),
        ("form-element/several-widgets", 1),
    ];
    assert_eq!(found, expected);
    let ids = scan("tree-form-role").issues.into_iter().map(|i| i.id);
    let found: Vec<String> = ids.filter(|id| id.contains("orm")).collect();
    assert_eq!(found, [""; 0]);
}

/// A blank replacement text says nothing about a figure or formula, so WCAG 1.1.1 is not met.
/// PDF/UA does not ask for more than an `/ActualText`, as the public veraPDF files have it.
#[test]
fn a_blank_replacement_text_is_no_alternative_for_wcag() {
    let blank = failures("struct-replacement-blank", "wcag");
    assert_eq!(
        blank,
        [
            "figure-alt/blank-replacement",
            "formula-alt/blank-replacement"
        ]
    );
    assert_eq!(
        failures("struct-replacement-blank", "pdfua"),
        ["figure-bbox/missing"]
    );
    for standard in ["pdfua", "wcag"] {
        assert_eq!(failures("struct-replacement-text", standard), [""; 0]);
    }
}

#[test]
fn plain_text_mathematical_formulas_are_warnings() {
    let name = "math-tagging-plain-text";
    let found = listed("math-tagging/plain-text", name);
    assert_eq!(found.len(), 2, "{found:?}");
    assert_eq!(found[0]["pageNumber"].as_i64(), Some(1));
    assert_eq!(found[0]["element"]["path"], "Document/P[2]");
    assert_eq!(found[1]["pageNumber"].as_i64(), Some(1));
    assert_eq!(found[1]["element"]["path"], "Document/P[3]");

    let report = Scanner::scan_bytes(&build(name), name, None).expect("scan");
    let issue = report
        .issues
        .iter()
        .find(|i| i.id == "math-tagging/plain-text")
        .expect("math-tagging/plain-text issue");
    assert_eq!(issue.status, "warning");
    assert_eq!(issue.standards, ["quality"]);

    let controls = "math-tagging-plain-text-controls";
    assert!(findings_of("math-tagging", controls).is_empty());
    let control_report = Scanner::scan_bytes(&build(controls), controls, None).expect("scan");
    assert_eq!(
        control_report.results.pdfua.status, "passed",
        "unexpected control issues: {:?}",
        control_report.issues
    );
    assert_eq!(
        control_report.results.wcag.status, "passed",
        "unexpected control issues: {:?}",
        control_report.issues
    );
}

/// Where the findings of `id` in fixture `name` are: the page, the left and the bottom.
fn places(id: &str, name: &str) -> Vec<(u32, i64, i64)> {
    let report = Scanner::scan_bytes(&build(name), name, None).expect("scan");
    let issues = report.issues.iter().filter(|issue| issue.id == id);
    issues
        .flat_map(|issue| &issue.occurrences)
        .map(|found| {
            let bounds = found.bounds.expect("bounds");
            let round = |value: f64| value.round() as i64;
            (
                found.page_number.unwrap(),
                round(bounds.left),
                round(bounds.bottom),
            )
        })
        .collect()
}

/// WCAG 4.1.2 and 2.4.4: a link needs a name, from its text, a text alternative, or its description.
#[test]
fn links_without_a_name_fail_wcag() {
    let id = "link-name/missing";
    let found = places(id, "struct-link-no-name");
    assert_eq!(found, [(1, 72, 598), (1, 72, 558), (1, 72, 518)]);
    assert_eq!(failures("struct-link-no-name", "wcag"), [id]);
    for name in [
        "struct-link-named",
        "link-no-contents",
        "annot-link-alt-only",
    ] {
        assert_eq!(failures(name, "wcag"), [""; 0], "{name}");
    }
}

#[test]
fn drawn_word_in_a_sentence_points_to_the_figure_for_review() {
    let id = "drawn-text/inline-figure";
    let name = "content-inline-word";
    let places = listed(id, name);
    assert_eq!(places.len(), 1);
    assert_eq!(whole(&places[0]), [1, 110, 600, 158, 608]);
    assert!(places[0]["element"]["path"]
        .as_str()
        .unwrap()
        .contains("Figure"));
    let report = Scanner::scan_bytes(&build(name), name, None).unwrap();
    let finding = report.issues.iter().find(|issue| issue.id == id).unwrap();
    assert_eq!(finding.status, "warning");
    assert_eq!(finding.standards, ["quality"]);
    assert!(finding.references.iter().any(|r| r == "Matterhorn 13-008"));
    assert!(!finding.references.iter().any(|r| r == "Matterhorn 13-001"));
    assert!(listed(id, "content-inline-word-ok").is_empty());
}

#[test]
fn a_word_can_precede_the_text_but_must_share_its_line_and_have_a_matching_alternative() {
    use fixture_suite::cases::{basic, inline_word};
    for (x, y, alt, reversed, expected) in [
        (110.0, 600.0, "oooooo", true, true),
        (110.0, 570.0, "oooooo", false, false),
        (215.0, 600.0, "oooooo", false, false),
        (80.0, 600.0, "oooooo", false, false),
        (110.0, 600.0, "words.", false, true),
        (110.0, 600.0, "Company emblem", false, false),
        (110.0, 600.0, "******", false, false),
    ] {
        let mut d = basic();
        inline_word(&mut d, 600.0, x, y, alt, reversed);
        let report = Scanner::scan_bytes(&d.finish(), "inline.pdf", None).unwrap();
        assert_eq!(
            report
                .issues
                .iter()
                .any(|f| f.id == "drawn-text/inline-figure"),
            expected,
            "{x} {y} {alt} {reversed}"
        );
    }
}

#[test]
fn drawn_words_are_listed_in_reading_order_and_only_on_the_page() {
    use fixture_suite::cases::{basic, inline_word};
    let mut d = basic();
    for y in [600.0, 550.0, -50.0] {
        inline_word(&mut d, y, 110.0, y, "oooooo", false);
    }
    let report = Scanner::scan_bytes(&d.finish(), "two.pdf", None).unwrap();
    let finding = report
        .issues
        .iter()
        .find(|f| f.id == "drawn-text/inline-figure")
        .unwrap();
    let positions: Vec<_> = finding
        .occurrences
        .iter()
        .map(|p| p.bounds.unwrap().bottom.round() as i64)
        .collect();
    assert_eq!(positions, [600, 550]);
}

/// An image or drawn text that nothing can read asks for a look, but it is no failure.
#[test]
fn images_and_outlines_in_the_text_ask_for_a_review() {
    for (id, name, found) in [
        (
            "tagged-image/no-alternative",
            "content-image-in-text",
            [(1, 72, 420), (1, 140, 385)],
        ),
        (
            "tagged-image/no-alternative",
            "content-image-multipage",
            [(1, 72, 520), (2, 72, 700)],
        ),
        (
            "drawn-text/no-alternative",
            "content-drawn-text",
            [(1, 73, 701), (1, 73, 661)],
        ),
    ] {
        assert_eq!(places(id, name), found, "{name}");
        assert_eq!(places(id, &format!("{name}-ok")), [], "{name}");
        assert_eq!(failures(name, "wcag"), [""; 0], "{name}");
    }
}

/// Lines and areas are a decoration or need a text. Those of a page are one place, so that a table
/// has not one for each cell.
#[test]
fn drawings_are_a_figure_or_an_artifact() {
    let name = "content-drawings-in-text";
    let places_of = listed("tagged-drawing/no-figure", name);
    let found = places_of
        .iter()
        .map(|place| (whole(place), place["context"].as_str().unwrap()));
    // The first is a sign, a box and a table cell, the second a line. The outlines are a text.
    let expected = [
        ([1, 72, 440, 401, 589], "In 3 elements"),
        ([2, 72, 600, 272, 601], "In element P"),
    ];
    assert_eq!(found.collect::<Vec<_>>(), expected);
    assert_eq!(places("drawn-text/no-alternative", name).len(), 1);
    assert_eq!(findings_of("tagged-drawing", &format!("{name}-ok")), []);

    // An unreadable XObject inside one MCID only marks that sequence unread, not valid sibling
    // sequences on the same page; an unreadable XObject outside any MCID stays page-wide.
    let scoped = "tagged-drawing-unread-sibling";
    let scoped_drawings = listed("tagged-drawing/no-figure", scoped);
    assert_eq!(scoped_drawings.len(), 1, "{scoped_drawings:?}");
    assert_eq!(whole(&scoped_drawings[0]), [1, 72, 400, 272, 500]);
    assert_eq!(scoped_drawings[0]["element"]["path"], "Document/Span[1]");
    assert!(listed("blank-element/whitespace", scoped).is_empty());
    let not_checked = listed("page-content/not-checked", scoped);
    assert_eq!(
        not_checked
            .iter()
            .map(|p| p["pageNumber"].as_i64().unwrap())
            .collect::<Vec<_>>(),
        [1, 2]
    );
}

/// A page that shows nothing but an image may be a scan, with recognised text or without.
#[test]
fn pages_that_are_an_image_ask_for_a_review() {
    let of_pages = |name: &str| {
        let report = Scanner::scan_bytes(&build(name), name, None).expect("scan");
        let issues = report.issues.into_iter();
        let issues = issues.filter(|issue| issue.id.starts_with("scanned-page/"));
        let found = issues.map(|issue| {
            assert_eq!(
                (issue.status.as_str(), &issue.standards[..]),
                ("warning", &["quality".to_string()][..])
            );
            let pages = issue.occurrences.iter().map(|at| at.page_number.unwrap());
            (issue.id, pages.collect::<Vec<_>>())
        });
        found.collect::<Vec<_>>()
    };
    let no_text = [("scanned-page/no-text".to_string(), vec![1])];
    assert_eq!(of_pages("content-scan-no-text"), no_text);
    assert_eq!(of_pages("content-scan-figure"), no_text);
    assert_eq!(of_pages("content-scan-blank-white"), []);
    let hidden = [("scanned-page/hidden-text".to_string(), vec![1, 2])];
    assert_eq!(of_pages("content-scan-hidden-text"), hidden);
    assert_eq!(of_pages("content-image-behind-page"), []);
}

/// A slide can have a short title marked as a footer over a shared background.
#[test]
fn repeated_backgrounds_do_not_make_slide_titles_scans() {
    let name = "right-slide-background";
    let pages = |id| {
        places(id, name)
            .into_iter()
            .map(|(page, ..)| page)
            .collect::<Vec<_>>()
    };
    assert_eq!(pages("scanned-page/no-text"), [3, 5, 6, 7, 8]);
    assert_eq!(pages("scanned-page/hidden-text"), [4]);
    // A screen reader would still skip the titles.
    let skipped = pages("artifact-text/in-body");
    assert!(skipped.contains(&1) && skipped.contains(&2), "{skipped:?}");
}

/// A published crate only has the files of its own folder.
#[test]
fn the_crates_have_the_licence_of_the_repository() {
    let licence = include_str!("../../../LICENSE");
    assert_eq!(include_str!("../LICENSE"), licence);
    assert_eq!(include_str!("../../pave-cli/LICENSE"), licence);
}

/// crates.io and npm look for the target of a relative link in the folder of the package, where the
/// documents of the repository are not.
#[test]
fn the_readmes_of_the_packages_have_full_links() {
    for readme in [
        include_str!("../README.md"),
        include_str!("../../pave-cli/README.md"),
        include_str!("../../pave-wasm/README.md"),
    ] {
        for link in readme.split("](").skip(1) {
            let target = link.split(')').next().unwrap();
            assert!(target.starts_with("https://"), "{target}");
        }
    }
}

/// The report that the documentation explains is one that the scanner writes.
#[test]
fn the_documentation_shows_a_real_report() {
    let page = include_str!("../../../docs/report.md");
    let example = page.split("```json").nth(1).unwrap();
    let example: serde_json::Value =
        serde_json::from_str(example.split("```").next().unwrap()).unwrap();
    let name = "headings-skip-level";
    let report = Scanner::scan_bytes(&build(name), name, None).expect("scan");
    let report = serde_json::to_value(&report).unwrap();
    let issues = report["issues"].as_array().unwrap();
    let issue = issues.iter().find(|i| i["id"] == example["id"]).unwrap();
    assert_eq!(*issue, example);
}

/// ISO 14289-1, 7.2 asks that the language of each piece of text can be determined, not that the
/// catalog declares one. WCAG 2.x, 3.1.1 asks for a default language for the document.
#[test]
fn language_is_judged_where_it_is_needed() {
    assert_eq!(failures("doc-lang-on-elements", "pdfua"), [""; 0]);
    assert_eq!(
        failures("doc-lang-on-elements", "wcag"),
        ["page-language/missing"]
    );
    assert_eq!(
        failures("doc-lang-on-elements-title-default", "pdfua"),
        ["metadata-language/undetermined"]
    );
    for name in ["doc-no-lang", "doc-lang-empty"] {
        let pdfua = failures(name, "pdfua");
        assert!(
            pdfua.contains(&"metadata-language/undetermined".to_string()),
            "{name}: {pdfua:?}"
        );
        assert!(
            !pdfua.iter().any(|id| id.starts_with("document-language/")),
            "{name}: {pdfua:?}"
        );
        assert!(
            failures(name, "wcag").contains(&"page-language/missing".to_string()),
            "{name}"
        );
    }
    assert!(
        failures("doc-lang-invalid", "pdfua").contains(&"document-language/malformed".to_string())
    );
    assert!(failures("doc-lang-invalid", "wcag").contains(&"page-language/malformed".to_string()));
}

/// ISO 14289-1, 7.18.1 and 7.18.5: which entries describe an annotation, and to whom that applies.
#[test]
fn annotations_need_a_description_that_says_something() {
    for (name, expected) in [
        ("annot-field-ok", None),
        ("annot-field-alt-only", None),
        ("annot-field-hidden", None),
        ("annot-field-no-tu", Some("field-name/missing")),
        ("annot-field-tu-blank", Some("field-name/missing")),
        ("annot-square-ok", None),
        ("annot-square-no-contents", Some("annotation-alt/missing")),
        ("annot-square-blank", Some("annotation-alt/blank")),
        ("link-ok", None),
        ("link-no-contents", Some("link-description/missing")),
        ("annot-link-alt-only", Some("link-description/missing")),
        ("annot-link-contents-space", Some("link-description/blank")),
    ] {
        let found = failures(name, "pdfua");
        assert_eq!(found, Vec::from_iter(expected), "{name}");
    }
    // The text inside a link names it for WCAG 2.x, 2.4.4.
    assert_eq!(failures("link-no-contents", "wcag"), [""; 0]);
}

/// One kind of mistake is one entry in the report. Each occurrence says where and which.
#[test]
fn findings_of_one_kind_are_one_entry() {
    let cases: [(&str, &str, &[&str]); 5] = [
        (
            "annot-fields-no-tu",
            "field-name/missing",
            &["Field person.first", "Field person.last"],
        ),
        ("annot-field-no-tu", "field-name/missing", &["Field name"]),
        (
            "text-mcid-missing",
            "file-syntax/marked-content-missing",
            &["Identifier 9 is not in the content of page 1 (Document/P[2])"],
        ),
        (
            "doc-embedded-file-type-string",
            "file-syntax/type-entry",
            &["Object 11 0"],
        ),
        ("struct-standard-to-itself", "role-map-", &[]),
    ];
    for (name, id, contexts) in cases {
        let report = Scanner::scan_bytes(&build(name), name, None).expect("scan");
        let entries: Vec<_> = report
            .issues
            .iter()
            .filter(|i| i.id.starts_with(id))
            .collect();
        assert_eq!(entries.len(), 1, "{name}: {entries:#?}");
        let found = entries[0].occurrences.iter();
        let found: Vec<&str> = found.filter_map(|o| o.context.as_deref()).collect();
        assert_eq!(found, contexts, "{name}");
    }
}

/// ISO 14289-1, 5, 7.1, 7.10, 7.11, and 7.18.6.2: entries that a conforming document must have.
#[test]
fn required_document_entries_are_checked() {
    for (name, expected) in [
        ("clean", vec![]),
        ("doc-pdfua-part-3", vec!["pdfua-identifier/other-part"]),
        (
            "doc-pdfua-amd-prefix",
            vec!["pdfua-identifier/wrong-prefix"],
        ),
        ("doc-oc-config-no-name", vec!["layer-name/missing"]),
        (
            "doc-embedded-file-no-uf",
            vec!["embedded-file-name/missing"],
        ),
        (
            "doc-embedded-file-names-empty",
            vec!["embedded-file-name/blank"],
        ),
        ("annot-media-clip-ok", vec![]),
        (
            "annot-media-clip-bare",
            vec!["media-clip-type/missing", "media-clip-alt/missing"],
        ),
        ("annot-media-clip-type-empty", vec![]),
        ("doc-version-2", vec!["pdf-version/not-1"]),
        (
            "doc-version-2-undeclared",
            vec!["pdf-version/not-1", "pdfua-identifier/missing"],
        ),
        ("annot-media-clip-alt-empty", vec!["media-clip-alt/blank"]),
    ] {
        assert_eq!(failures(name, "pdfua"), expected, "{name}");
    }
    assert!(failures("doc-structure-tree-missing", "pdfua")
        .contains(&"structure-tree/missing".to_string()));
}

/// ISO 14289-2 is checked in the files that say they follow it, and only there.
#[test]
fn files_for_part_2_are_checked_against_part_2() {
    for (name, expected) in [
        ("ua2-ok", vec![]),
        ("ua2-title", vec![]),
        ("ua2-no-edition", vec!["pdfua-identifier/edition"]),
        ("ua2-edition-unknown", vec!["pdfua-identifier/edition"]),
        (
            "ua2-pdf-1-7",
            vec!["document-element/namespace", "pdf-version/not-2"],
        ),
        ("ua2-two-top-elements", vec!["document-element/missing"]),
        (
            "ua2-types",
            vec![
                "heading-type/unnumbered",
                "math-tagging/outside",
                "note-type/old",
                "note-type/unknown",
                "role-map-namespace/same",
                "toc-reference/missing",
            ],
        ),
        (
            "ua2-table-and-list",
            vec!["list-numbering/not-stated", "table-shape/irregular-row"],
        ),
        ("ua2-only-part-1", vec![]),
        (
            "ua2-destinations",
            vec![
                "link-target/mixed",
                "structure-destination/at-opening",
                "structure-destination/of-bookmark",
                "structure-destination/of-link",
            ],
        ),
        (
            "ua2-annotations",
            vec![
                "annotation-alt/different",
                "annotation-type/forbidden",
                "hidden-annotation/tagged",
                "popup-tagging/tagged",
                "rich-text/different",
                "tab-order/not-stated",
            ],
        ),
        (
            "ua2-files",
            vec![
                "embedded-file-description/missing",
                "file-relationship/missing",
                "xfa-form/present",
            ],
        ),
        (
            "ua2-fields",
            vec![
                "field-label/actions",
                "field-label/missing",
                "form-element/several-widgets",
                "widget-size/zero",
            ],
        ),
        ("ua2-private-use", vec!["private-use/in-text"]),
    ] {
        let mut found = failures(name, "pdfua");
        found.sort();
        assert_eq!(found, expected, "{name}");
        let report = Scanner::scan_bytes(&build(name), name, None).expect("scan");
        assert_eq!(report.results.pdfua_part, 2, "{name}");
        // The clauses are those of the part that the file is checked against.
        let clauses = report.issues.iter().flat_map(|issue| &issue.references);
        let of_part_1: Vec<&String> = clauses.filter(|c| c.contains("14289-1")).collect();
        assert_eq!(of_part_1, [""; 0], "{name}");
    }
    // PDF/UA-1 asks for the opposite of a supplement.
    let detail = "Font PaveBoxCID: 6 in the font and 4 in the CMap".to_string();
    assert_eq!(
        findings_of("cid-supplement", "ua2-supplements"),
        [("too-high".to_string(), detail)]
    );
    // The icon of a stamp has a name, and a highlight needs no text of its own for PDF/UA-2.
    let texts = Scanner::scan_bytes(&build("ua2-annotation-texts"), "", None).expect("scan");
    let missing = texts
        .issues
        .iter()
        .filter(|i| i.id == "annotation-alt/missing");
    let missing: Vec<_> = missing
        .map(|i| (i.occurrence_count, &i.standards))
        .collect();
    let (ua, wcag) = ("pdfua".to_string(), "wcag".to_string());
    assert_eq!(missing, [(2, &vec![ua, wcag])]);
    assert_eq!(texts.results.pdfua.counts.failed, 1);
    // Good advice for headings is left of what PDF/UA-1 asks for.
    let advice = Scanner::scan_bytes(&build("ua2-only-part-1"), "", None).expect("scan");
    let skipped = |issue: &&pave_core::models::IssueGroup| issue.id == "heading-levels/skipped";
    let mut skipped = advice.issues.iter().filter(skipped);
    let found = skipped.next().map(|i| (i.status.as_str(), &i.standards));
    assert_eq!(found, Some(("warning", &vec!["quality".to_string()])));
    assert_eq!(advice.results.pdfua.status, "passed");
}

/// ISO 32000-1, Table 336: a list item holds only labels and bodies (Matterhorn 09-005).
#[test]
fn list_items_hold_only_labels_and_bodies() {
    assert_eq!(failures("struct-list-ok", "pdfua"), Vec::<String>::new());
    let mut found = failures("struct-li-other-kids", "pdfua");
    found.sort();
    assert_eq!(
        found,
        [
            "nesting-Caption/not-allowed",
            "nesting-L/not-allowed",
            "nesting-P/not-allowed",
            "nesting-Span/not-allowed",
        ]
    );
}

/// ISO 14289-1, 7.5: header cells need a `/Scope` only when `/Headers` and `/ID` do not already
/// say which headers belong to each data cell.
#[test]
fn header_cells_need_a_scope_only_without_headers_and_ids() {
    for (name, expected) in [
        ("struct-table-headers-ids", vec![]),
        (
            "struct-table-headers-ids-partial",
            vec!["header-cells/no-scope"],
        ),
        (
            "struct-table-headers-unknown",
            vec!["header-cells/unknown", "header-cells/no-scope"],
        ),
    ] {
        assert_eq!(failures(name, "pdfua"), expected, "{name}");
    }
}

/// A heading element holds one heading: neither a whole paragraph nor only one of its lines.
#[test]
fn a_heading_element_holds_one_heading() {
    for (name, id, context) in [
        (
            "heading-text-long",
            "paragraph",
            "The heading has more than 200 characters",
        ),
        (
            "heading-text-split",
            "split",
            "The next heading goes on with in the next line",
        ),
    ] {
        let found = findings_of("heading-text", name);
        assert_eq!(found, [(id.to_string(), context.to_string())], "{name}");
    }
    assert_eq!(findings_of("heading-text", "heading-text-ok"), []);
    let split_more: Vec<_> = contexts("heading-text/split", "heading-text-split-more")
        .into_iter()
        .map(|(_, ctx)| ctx)
        .collect();
    assert_eq!(
        split_more,
        [
            "The prefix \"A.\" before this heading is in a separate paragraph",
            "The prefix \"1.2\" before this heading is in a separate paragraph",
            "The next heading goes on with 1040",
            "The line above starts this heading with \"Municipal Parks and Recreation\"",
        ]
    );
    assert_eq!(
        contexts("heading-text/split", "heading-text-split-controls"),
        []
    );
    assert_eq!(
        contexts("heading-text/split", "heading-text-split-columns"),
        [(
            1,
            "The next heading goes on with Social Security No. of Insured".to_string()
        )]
    );
    let split_part: Vec<_> = contexts("heading-text/split", "heading-text-split-part-prefix")
        .into_iter()
        .map(|(_, ctx)| ctx)
        .collect();
    assert_eq!(
        split_part,
        [
            "The next heading goes on with Annual Reporting Requirements",
            "The next heading goes on with Overview",
            "The next heading goes on with Child Tax Credit and Other Dependents",
        ]
    );
    assert_eq!(
        contexts("heading-text/split", "heading-text-split-part-controls"),
        []
    );
    for name in [
        "heading-text-split-part-prefix",
        "heading-text-split-part-controls",
    ] {
        for standard in ["pdfua", "wcag"] {
            assert_eq!(failures(name, standard), Vec::<String>::new(), "{name}");
        }
    }
}

/// If the title is larger than all other headings of level 1, those are parts of what it names.
#[test]
fn a_title_has_a_level_of_its_own() {
    let context = "\"ADA fixture\" is larger than the 3 other H1 headings";
    let expected = [("title-level".to_string(), context.to_string())];
    assert_eq!(findings_of("heading-text", "heading-text-title"), expected);
    assert_eq!(findings_of("heading-text", "heading-text-no-title"), []);
    // When an empty whitespace heading precedes the first visible non-H1 heading,
    // `heading-start/not-h1` points at the visible title rather than the blank element.
    let after_empty = listed("heading-start/not-h1", "heading-start-after-empty");
    assert_eq!(after_empty.len(), 1);
    assert_eq!(after_empty[0]["context"], "First heading found is H3");
    assert_eq!(after_empty[0]["element"]["path"], "Document/H3[2]");
    // When an empty non-H1 heading precedes a visible H1, the failure stays on the empty H2.
    let before_h1 = listed("heading-start/not-h1", "heading-start-empty-before-h1");
    assert_eq!(before_h1.len(), 1);
    assert_eq!(before_h1[0]["context"], "First heading found is H2");
    assert_eq!(before_h1[0]["element"]["path"], "Document/H2");
    // When every heading in the document is blank, heading-start/empty warns on the first one.
    let empty_only = listed("heading-start/empty", "heading-start-empty-only");
    assert_eq!(empty_only.len(), 1);
    assert_eq!(empty_only[0]["element"]["path"], "Document/H1");
    assert!(listed("heading-start/empty", "heading-start-empty-controls").is_empty());
    assert!(listed("heading-start/empty", "heading-start-figure-heading").is_empty());
    assert!(listed("heading-start/empty", "heading-start-after-empty").is_empty());
    assert!(listed("heading-start/empty", "heading-start-empty-before-h1").is_empty());
}

/// A paragraph that looks like the headings of a document, or that starts a part in larger or bold
/// letters, is a heading without its tag.
#[test]
fn a_title_is_tagged_as_a_heading() {
    for (name, expected) in [
        (
            "heading-text-in-paragraph",
            vec![
                "\"Second part\" looks like an H2 heading",
                "\"Another title\" looks like an H1 heading",
            ],
        ),
        (
            "heading-text-link-covered",
            vec![
                "\"Public Notice and Guidance\" looks like an H2 heading",
                "\"Regional Water Outlook\" looks like an H2 heading",
            ],
        ),
        ("heading-text-not-in-paragraph", vec![]),
        (
            "heading-text-title-in-paragraph",
            vec!["\"The trees of our town\" is larger than all headings"],
        ),
        ("heading-text-title-ok", vec![]),
        (
            "heading-text-bold-in-paragraph",
            vec!["\"2 When to water it\" looks like an H2 heading"],
        ),
        (
            "heading-text-bold-unlike-others",
            vec![
                "\"How to plant a tree\" is bold",
                "\"2.1 When to water it\" is bold",
            ],
        ),
        (
            "heading-text-blank-heading",
            vec!["\"How to plant a tree\" is bold"],
        ),
        (
            "heading-text-above-table",
            vec![
                "\"Regional Breakdown\" is larger than most of the text, and bold",
                "\"Quarterly Figures\" is larger than most of the text",
            ],
        ),
        ("heading-text-above-table-controls", vec![]),
        (
            "heading-text-chapter-banner",
            vec!["\"Planning for scalable operations\" is larger than most of the text, and bold"],
        ),
        ("heading-text-chapter-banner-controls", vec![]),
        (
            "heading-text-out-of-order",
            vec!["\"MOTION TO DISMISS APPLICATION\" is bold"],
        ),
        ("heading-text-out-of-order-controls", vec![]),
        (
            "heading-text-underlined",
            vec!["\"Trade Agreements\" is underlined"],
        ),
        ("heading-text-underlined-controls", vec![]),
        (
            "heading-text-shaded-banner",
            vec!["\"ORDER OF THE COURT (for court use only)\" is bold"],
        ),
        ("heading-text-shaded-banner-controls", vec![]),
        (
            "heading-text-step-period",
            vec!["\"Step 4 (optional).\" is bold"],
        ),
        ("heading-text-step-period-controls", vec![]),
        (
            "heading-text-colored",
            vec![
                "\"Regional Data Center Projects\" is in a distinct colour",
                "\"4.3.7 Security and privacy\" is in a distinct colour",
            ],
        ),
        ("heading-text-colored-controls", vec![]),
        (
            "heading-text-side-sections",
            vec![
                "\"Section 1\" is bold",
                "\"Section 2\" is bold",
                "\"Section 3\" is bold",
            ],
        ),
        ("heading-text-side-sections-controls", vec![]),
        (
            "heading-text-font-weight",
            vec![
                "\"Things You Need to Know\" is bold",
                "\"Additional Eligibility Rules\" is bold",
                "\"Key Points\" is bold",
            ],
        ),
        ("heading-text-font-weight-controls", vec![]),
        (
            "heading-text-layout-table",
            vec![
                "\"Annual Payroll Summary Report\" is larger than most of the text, and bold",
                "\"Description of findings:\" is bold",
                "\"Recommended follow-up actions\" is bold",
            ],
        ),
        ("heading-text-layout-table-controls", vec![]),
        (
            "heading-text-layout-table-labelled",
            vec![
                "\"Applicant Information (at time of filing)\" is bold",
                "\"A. Records held at the primary office:\" is bold",
            ],
        ),
        ("heading-text-layout-table-labelled-controls", vec![]),
        (
            "heading-text-period-link-title",
            vec![
                "\"Multiple files are bound together in this package.\" is larger than most of the text, and bold",
                "\"Need the latest viewer software?\" is larger than most of the text, and bold",
            ],
        ),
        ("heading-text-period-link-controls", vec![]),
        (
            "heading-text-section-series",
            vec![
                "\"Amendment 1\" is bold",
                "\"Amendment 2\" is bold",
                "\"Amendment 3\" is bold",
            ],
        ),
        ("heading-text-section-series-controls", vec![]),
        (
            "heading-text-reordered-line",
            vec!["\"Park ClassRoom App\" is larger than most of the text, and bold"],
        ),
        ("heading-text-reordered-line-controls", vec![]),
    ] {
        let report = Scanner::scan_bytes(&build(name), name, None).expect("scan");
        let mut issues = report.issues.iter();
        let found = issues.find(|issue| issue.id == "heading-text/in-paragraph");
        let places = found.map_or(&[][..], |issue| &issue.occurrences);
        let contexts: Vec<_> = places.iter().filter_map(|o| o.context.as_deref()).collect();
        assert_eq!(contexts, expected, "{name}");
    }
    assert_eq!(
        contexts("heading-text/in-text", "heading-text-masthead-title"),
        [(
            1,
            "\"2026 Form 1040-V\" is larger than most of the text, and bold".to_string()
        )]
    );
    assert_eq!(
        contexts("heading-text/in-text", "heading-text-masthead-controls"),
        Vec::<(i64, String)>::new()
    );
    assert_eq!(
        contexts("heading-text/in-text", "heading-text-untagged-body"),
        [(
            1,
            "\"How To Complete Section 2\" is larger than most of the text, and bold".to_string()
        )]
    );
    assert_eq!(
        contexts(
            "heading-text/in-text",
            "heading-text-untagged-body-controls"
        ),
        Vec::<(i64, String)>::new()
    );
}

/// Without any heading, large or bold lines with text below them are likely to be some.
#[test]
fn a_document_without_headings_shows_its_untagged_ones() {
    let name = "heading-text-untagged";
    assert_eq!(
        contexts("heading-text/in-paragraph", name),
        [
            "\"The trees of our town\" is larger than most of the text",
            "\"How to plant a tree\" is bold",
            "\"Who can help\" is bold",
            "\"Water for each month\" is larger than most of the text",
        ]
        .map(|context| (1, context.to_string()))
    );
    assert_eq!(
        contexts("heading-text/in-list", name),
        [(1, "\"2. When to water it\" is bold".to_string())]
    );
    assert_eq!(
        contexts("heading-text/in-paragraph", "heading-text-list-unheaded"),
        [(
            1,
            "\"Procurement guide\" is larger than most of the text".to_string()
        )]
    );
    assert_eq!(
        contexts("heading-text/in-list", "heading-text-list-unheaded"),
        [
            (1, "\"F. Use of Competition\" is bold".to_string()),
            (
                1,
                "\"5.3 Irreversible Commitment of Resources\" is bold".to_string()
            ),
        ]
    );
    assert_eq!(
        contexts("heading-text/in-list", "heading-text-list-headed"),
        [
            (
                1,
                "\"4. What activities will these funds support?\" is bold".to_string()
            ),
            (1, "\"I. Overview\" is bold".to_string()),
        ]
    );
    assert_eq!(
        findings_of("heading-text", "heading-text-list-controls"),
        []
    );
    assert_eq!(
        contexts("heading-text/in-list", "heading-text-list-sections"),
        [
            (1, "\"1.0 Purpose\" is bold".to_string()),
            (1, "\"2.0 Procedure\" is bold".to_string()),
            (1, "\"2.1 Running the Assay\" is bold".to_string()),
            (1, "\"3. References\" is bold".to_string()),
        ]
    );
    assert_eq!(
        findings_of("heading-text", "heading-text-list-sections-controls"),
        []
    );
    assert_eq!(
        contexts("heading-text/in-list", "heading-text-sibling-sublist"),
        [(1, "\"2. DEFINITIONS AND TERMS.\" is bold".to_string())]
    );
    let other = "heading-text-untagged-other";
    assert_eq!(contexts("heading-text/in-paragraph", other), []);
    assert_eq!(contexts("heading-text/in-list", other), []);
    // On forms, headings are often in small capital letters.
    let small = [
        "\"WHO CAN HELP\" is bold",
        "\"The list of all trees\" is bold",
    ];
    assert_eq!(
        contexts("heading-text/in-paragraph", "heading-text-small-capitals"),
        small.map(|context| (1, context.to_string()))
    );
    assert_eq!(
        findings_of("heading-text", "heading-text-headers-beside"),
        []
    );
    assert_eq!(
        contexts("heading-text/in-paragraph", "heading-text-table-title"),
        [(
            1,
            "\"Summary Report for Annual Tree Inspection\" is larger than most of the text, and bold"
                .to_string()
        )]
    );
}

/// Somebody who goes from heading to heading does not find one that is in a paragraph, or in a
/// section without other tags, together with its text.
#[test]
fn a_heading_has_an_element_of_its_own() {
    let id = "heading-text/in-text";
    let found = [
        "\"How to plant a tree\" is bold",
        "\"The park\" is larger than most of the text, and bold",
        "\"Its trees\" is bold",
        "\"Its paths\" is bold",
        "\"4 Its opening hours\" is bold",
    ];
    assert_eq!(
        contexts(id, "heading-text-in-text"),
        found.map(|context| (1, context.to_string()))
    );
    assert_eq!(
        contexts(id, "heading-text-colored-in-text"),
        [
            (
                1,
                "\"3 Transitional Period\" is in a distinct colour".to_string()
            ),
            (
                1,
                "\"4 Later Developments\" is in a distinct colour".to_string()
            ),
        ]
    );
    assert_eq!(findings_of("heading-text", "heading-text-not-in-text"), []);
    assert_eq!(
        findings_of("heading-text", "heading-text-faq-checkbox-controls"),
        []
    );
    assert_eq!(
        contexts(
            "heading-text/paragraph",
            "heading-text-faq-checkbox-positive"
        )
        .len(),
        1
    );
    assert_eq!(
        contexts("heading-text/paragraph", "heading-text-legend-closing"),
        [
            (
                1,
                "\"* = required\" is a symbol legend rather than a heading".to_string()
            ),
            (
                1,
                "\"You will be contacted within a week.\" is a plain body-sized sentence with no section content below it"
                    .to_string()
            ),
        ]
    );
    assert!(contexts(
        "heading-text/paragraph",
        "heading-text-legend-closing-controls"
    )
    .is_empty());
    assert_eq!(
        contexts("heading-text/paragraph", "heading-text-closing-paragraph"),
        [(
            1,
            "\"This document summarizes the schedule.\" is a plain body-sized sentence with no section content below it"
                .to_string()
        )]
    );
    assert!(contexts("heading-text/paragraph", "heading-text-closing-controls").is_empty());
    assert_eq!(
        contexts("heading-text/in-paragraph", "heading-text-centered-caps"),
        [
            (
                1,
                "\"WATERSHED MONITORING STATION REPORT\" is centred in capital letters".to_string()
            ),
            (
                1,
                "\"WATER-DISCHARGE RECORDS\" is centred in capital letters".to_string()
            ),
        ]
    );
    assert!(contexts(
        "heading-text/in-paragraph",
        "heading-text-centered-caps-controls"
    )
    .is_empty());
    assert_eq!(
        contexts("heading-text/in-text", "heading-text-faq-checkbox-positive"),
        [(1, "\"Eligibility requirements\" is bold".to_string())]
    );
    let title = "\"Request for a tree\" is larger than most of the text, and bold";
    assert_eq!(
        contexts(id, "heading-text-title-above-labels"),
        [(1, title.to_string())]
    );
    assert_eq!(
        contexts(id, "heading-text-banner-in-part"),
        [
            (
                1,
                "\"How to submit forms\" is larger than most of the text, and bold".to_string()
            ),
            (1, "\"Where to mail your packet\" is bold".to_string()),
        ]
    );
    assert_eq!(
        findings_of("heading-text", "heading-text-layout-controls"),
        []
    );
    assert_eq!(
        contexts(id, "heading-text-bold-over-labels"),
        [(
            1,
            "\"LIST OF ATTORNEYS AND GUARDIANS\" is larger than most of the text, and bold"
                .to_string()
        )]
    );
    assert_eq!(
        findings_of("heading-text", "heading-text-bold-over-labels-controls"),
        []
    );
}

/// Side-by-side column headings tagged before their columns and a heading with a short
/// parenthetical side badge on the same line still look like headings, while key-value rows,
/// one-line table columns, and full-width footers below two columns stay quiet.
#[test]
fn side_column_and_badged_untagged_headings_are_found() {
    assert_eq!(
        contexts("heading-text/in-paragraph", "heading-text-side-columns"),
        [
            (1, "\"Guiding principles\" is bold".to_string()),
            (1, "\"Outputs\" is bold".to_string()),
            (
                1,
                "\"Guidance\" is larger than most of the text, and bold".to_string()
            ),
        ]
    );
    assert_eq!(
        findings_of("heading-text", "heading-text-side-controls"),
        []
    );
}

/// A table of contents is one only with its tags. If its entries are paragraphs, they are neither a
/// list nor headings.
#[test]
fn a_table_of_contents_has_its_tags() {
    let found = [
        (
            1,
            "6 lines end with a page number, the first is \"1. How to plant a tree\"",
        ),
        (2, "5 lines end with a page number, the first is \"An oak\""),
        (
            2,
            "5 lines end with a page number, the first is \"Streets\"",
        ),
    ];
    let name = "toc-tagging-paragraphs";
    assert_eq!(
        contexts("toc-tagging/paragraphs", name),
        found.map(|(page, context)| (page, context.to_string()))
    );
    assert_eq!(findings_of("list-tagging", name), []);
    assert_eq!(findings_of("toc-tagging", "toc-tagging-others"), []);
}

/// Numbers that are below and beside each other are a table, whatever holds them: a paragraph for
/// each row, for each cell, or for all of it.
#[test]
fn a_table_has_its_tags() {
    let first = "\"Street 2024 2025 2026\"";
    let context = format!("5 rows have 3 columns of numbers, the first row is {first}");
    let found = contexts("table-tagging/paragraphs", "table-tagging-paragraphs");
    assert_eq!(found, vec![(1, context); 3]);
    assert_eq!(findings_of("table-tagging", "table-tagging-others"), []);
    // What is beside a table is no part of it.
    let found = contexts("table-tagging/paragraphs", "table-tagging-beside");
    let found: Vec<&str> = found.iter().map(|(_, context)| context.as_str()).collect();
    let second = "4 rows have 3 columns of numbers, the first row is \"2005 310 9\"";
    let first = format!("10 rows have 3 columns of numbers, the first row is {first}");
    assert_eq!(found, [first.as_str(), second]);
    let in_fig = contexts("table-tagging/in-figure", "table-tagging-in-figure");
    assert_eq!(
        in_fig,
        [
            (
                1,
                "4 rows and 4 columns inside a Figure, the first row is \"Service Source Target Protocol\""
                    .to_string(),
            ),
            (
                2,
                "5 rows have 3 columns of numbers inside a Figure, the first row is \"Street 2024 2025 2026\""
                    .to_string(),
            ),
        ]
    );
    assert_eq!(
        findings_of("table-tagging", "table-tagging-in-figure-controls"),
        []
    );
    let form_grids = contexts("table-tagging/paragraphs", "table-tagging-form-grid");
    assert_eq!(
        form_grids,
        [
            (
                1,
                "3 rows and 3 columns of form fields, the first row is \"Child(ren) Address(es) Prior Address\""
                    .to_string(),
            ),
            (
                2,
                "3 rows and 3 columns of form fields, the first row is \"Full Name Relationship Birth Date\""
                    .to_string(),
            ),
        ]
    );
    assert_eq!(
        findings_of("table-tagging", "table-tagging-form-grid-controls"),
        []
    );
}

/// ISO 14289-1, 7.21.7: a character maps to a real Unicode value, not to 0, U+FEFF, or U+FFFE
/// (Matterhorn 31-028 and 31-029). `/ActualText` replaces the text for readers, but does not
/// change the font.
#[test]
fn unicode_values_stand_for_characters() {
    for name in [
        "text-tounicode-nul",
        "text-tounicode-byte-order-mark",
        "text-tounicode-noncharacter",
    ] {
        for standard in ["pdfua", "wcag"] {
            assert_eq!(
                failures(name, standard),
                ["unicode-mapping/invalid"],
                "{name}"
            );
        }
    }
    let replaced = "text-tounicode-nul-replaced";
    assert_eq!(failures(replaced, "pdfua"), ["unicode-mapping/invalid"]);
    assert_eq!(failures(replaced, "wcag"), Vec::<String>::new());
}

/// A ligature stands for all of its letters, and a Greek letter not for the Latin one that has its
/// place in the encoding of the Symbol font. Text that an `/ActualText` stands for is not read.
#[test]
fn glyphs_stand_for_their_own_letters() {
    const ID: &str = "unicode-mapping/other-letters";
    let name = "text-tounicode-other-letters";
    let found = listed(ID, name);
    let place =
        |at: &serde_json::Value| (at["context"].as_str().unwrap().to_string(), whole(at)[2]);
    let letters = r#""fi" is given as "i", "Th" as "h", "θ" as "q""#;
    let expected = (format!("Font PAVEAA+PaveLetters: {letters}"), 560);
    assert_eq!(found.iter().map(place).collect::<Vec<_>>(), [expected]);
    assert_eq!(failures(name, "wcag"), [ID]);
    assert_eq!(failures(name, "pdfua"), Vec::<String>::new());
    let replaced = format!("{name}-replaced");
    assert_eq!(listed(ID, &replaced).len(), 0);
}

/// If the embedded font has another character for a glyph than `/ToUnicode`, a person has to look
/// which one is right. Characters that look the same are no difference.
#[test]
fn glyphs_have_the_characters_of_their_font() {
    let name = "text-tounicode-other-characters";
    let found = listed("unicode-mapping/other-character", name);
    let [place] = &found[..] else {
        panic!("one font: {found:?}");
    };
    let context = place["context"].as_str().unwrap();
    assert_eq!(
        context,
        r#"Font PaveBoxCID: ">" is given as "A", "1" as U+0018"#
    );
    assert_eq!(whole(place)[2], 594);
    assert_eq!(failures(name, "wcag"), Vec::<String>::new());
    assert_eq!(failures(name, "pdfua"), Vec::<String>::new());
}

/// Readers cannot make sense of U+FFFD and of the characters of private use areas. Bullets and
/// other labels need no text, and neither does what another text stands for.
#[test]
fn symbols_need_a_text() {
    let places = |id: &str, name: &str| -> Vec<(String, i64)> {
        let found = listed(id, name).into_iter();
        let found = found.map(|place| {
            let context = place["context"].as_str().unwrap();
            let value = context.strip_prefix("Font PaveBoxCID: ").expect(context);
            (value.to_string(), whole(&place)[2])
        });
        found.collect()
    };
    let place = |value: &str, bottom| (value.to_string(), bottom);
    for name in ["text-symbols", "ua2-symbols"] {
        assert_eq!(
            places("unicode-mapping/private-use", name),
            [place("U+E001", 618), place("U+F0001", 594)],
            "{name}"
        );
        assert_eq!(
            places("unicode-mapping/replacement", name),
            [place("U+FFFD", 570)],
            "{name}"
        );
        assert_eq!(failures(name, "wcag"), ["unicode-mapping/replacement"]);
    }
    assert_eq!(failures("text-symbols", "pdfua"), Vec::<String>::new());
    assert_eq!(failures("ua2-symbols", "pdfua"), ["private-use/in-content"]);
    assert_eq!(
        places("private-use/in-content", "ua2-symbols"),
        [
            place("U+E001", 618),
            place("U+F0001", 594),
            place("U+F0B7", 546),
            place("U+E001", 498)
        ]
    );
    assert_eq!(
        contexts("actual-text/private-use", "text-symbols-list-markers"),
        [
            (1, "In /ActualText: U+F0B7".to_string()),
            (1, "In /ActualText: U+E739".to_string()),
            (1, "In /ActualText: U+F0A7".to_string()),
        ]
    );
    assert_eq!(
        contexts("actual-text/replacement", "text-symbols-list-markers"),
        [(1, "In /ActualText: U+FFFD".to_string())]
    );
    assert_eq!(
        contexts("unicode-mapping/private-use", "text-symbols-list-markers"),
        [
            (1, "Font PaveBoxCID: U+F0B7".to_string()),
            (1, "Font PaveBoxCID: U+F0A8".to_string()),
            (1, "Font PaveBoxCID: U+F06C".to_string()),
        ]
    );
    assert_eq!(
        failures("text-symbols-list-markers", "wcag"),
        ["actual-text/replacement"]
    );
    assert_eq!(
        contexts("actual-text/private-use", "text-symbols-list-controls"),
        []
    );
    assert_eq!(
        contexts("actual-text/replacement", "text-symbols-list-controls"),
        []
    );
    assert_eq!(
        contexts("unicode-mapping/private-use", "text-symbols-list-controls"),
        []
    );
    assert_eq!(
        contexts("unicode-mapping/replacement", "text-symbols-list-controls"),
        []
    );
    assert_eq!(
        contexts("unicode-mapping/private-use", "text-pua-outlined-f020"),
        [(1, "Font PaveBoxCID: U+F020".to_string())]
    );
}

#[test]
fn pagination_subtype_review_has_one_location_per_page_and_edge() {
    let id = "pagination-subtype/missing";
    let scan = |named| {
        Scanner::scan_bytes(&fixture_suite::notices::pagination(named), "news.pdf", None).unwrap()
    };
    let named = scan(true);
    let missing = scan(false);
    assert_eq!(missing.results.pdfua.status, named.results.pdfua.status);
    assert_eq!(missing.results.wcag.status, named.results.wcag.status);
    assert!(!named.issues.iter().any(|issue| issue.id == id));
    let review = missing.issues.iter().find(|issue| issue.id == id).unwrap();
    assert_eq!(review.status, "warning");
    assert_eq!(review.standards, ["quality"]);
    assert_eq!(
        review.references,
        ["ISO 14289-1:2014, 7.8", "Matterhorn 18-002"]
    );
    assert_eq!(review.occurrence_count, 6);
    // Positioning alone can separate two words. Preserve that space in the report.
    assert_eq!(
        review
            .occurrences
            .iter()
            .filter(|p| {
                p.context
                    .as_deref()
                    .is_some_and(|text| text.contains("Town news"))
            })
            .count(),
        3
    );
    for page in 1..=3 {
        let places = review
            .occurrences
            .iter()
            .filter(|p| p.page_number == Some(page));
        let bounds: Vec<_> = places.map(|p| p.bounds.unwrap()).collect();
        assert_eq!(bounds.len(), 2);
        assert!(bounds.iter().any(|b| b.bottom > 700.0));
        assert!(bounds.iter().any(|b| b.top < 60.0));
    }
}

#[test]
fn page_numbers_keep_separate_punctuation_and_ignore_blank_lines() {
    let mut d = fixture_suite::cases::basic();
    for page in 0..3 {
        if page > 0 {
            d.add_page();
        }
        d.para(None, page, 500.0, &format!("News from office {page}."));
        // A blank string below the number must not turn it into a multiline block.
        d.draw(
            page,
            &format!(
                "/Artifact <</Type /Pagination>> BDC BT /F1 10 Tf 532 30 Td ({}) Tj (/) Tj (3) Tj
             -460 -14 Td ( ) Tj ET EMC",
                page + 1
            ),
        );
    }
    let report = Scanner::scan_bytes(&d.finish(), "pages.pdf", None).unwrap();
    let review = report
        .issues
        .iter()
        .find(|i| i.id == "pagination-subtype/missing")
        .unwrap();
    assert_eq!(review.occurrence_count, 3);
    for (index, occurrence) in review.occurrences.iter().enumerate() {
        assert!(occurrence.bounds.unwrap().left >= 532.0);
        let label = format!("{}/3", index + 1);
        assert!(
            occurrence.context.as_ref().unwrap().contains(&label),
            "{occurrence:?}"
        );
    }
}

#[test]
fn pagination_uses_the_turned_page_but_reports_original_bounds() {
    for (angle, x, y, expected) in [
        (90, 542, 688, Some("Bottom")),
        (90, 542, 370, Some("Bottom")),
        (270, 542, 370, Some("Top")),
        (180, 306, 722, Some("Bottom")),
        // At the side after turning, so it is neither a header nor a footer.
        (90, 306, 722, None),
    ] {
        let mut d = fixture_suite::cases::basic();
        for page in 0..3 {
            if page > 0 {
                d.add_page();
            }
            let id = d.pages[page];
            d.patches.push(Box::new(move |doc| {
                let dict = doc.get_dictionary_mut(id).unwrap();
                dict.set("Rotate", angle);
                dict.set(
                    "CropBox",
                    fixture_suite::builder::rect([37.0, 37.0, 575.0, 755.0]),
                );
            }));
            d.para(None, page, 500.0, &format!("News from office {page}."));
            let matrix = match angle {
                90 => "0 1 -1 0",
                270 => "0 -1 1 0",
                _ => "-1 0 0 -1",
            };
            d.draw(page, &format!(
                "/Artifact <</Type /Pagination>> BDC BT /F1 10 Tf {matrix} {x} {y} Tm ({}) Tj ET EMC",
                page + 1
            ));
        }
        let report = Scanner::scan_bytes(&d.finish(), "turned.pdf", None).unwrap();
        let review = report
            .issues
            .iter()
            .find(|i| i.id == "pagination-subtype/missing");
        let Some(edge) = expected else {
            assert!(review.is_none());
            continue;
        };
        let review = review.unwrap();
        assert_eq!(review.occurrence_count, 3);
        for place in &review.occurrences {
            let bounds = place.bounds.unwrap();
            assert!(bounds.left <= x as f64 && bounds.right >= x as f64);
            assert!(bounds.bottom <= y as f64 && bounds.top >= y as f64);
            assert!(
                place.context.as_ref().unwrap().starts_with(edge),
                "{place:?}"
            );
        }
    }
}

#[test]
fn pagination_needs_a_usable_page_box() {
    for missing in [true, false] {
        let mut d = fixture_suite::cases::basic();
        for page in 0..3 {
            if page > 0 {
                d.add_page();
            }
            let id = d.pages[page];
            d.patches.push(Box::new(move |doc| {
                let dict = doc.get_dictionary_mut(id).unwrap();
                if missing {
                    dict.remove(b"MediaBox");
                } else {
                    dict.set(
                        "CropBox",
                        fixture_suite::builder::rect([0.0, 0.0, 0.0, 792.0]),
                    );
                }
            }));
            d.para(None, page, 500.0, &format!("News from office {page}."));
            d.artifact_text(page, 72.0, 30.0, &(page + 1).to_string());
        }
        let report = Scanner::scan_bytes(&d.finish(), "box.pdf", None).unwrap();
        assert!(!report
            .issues
            .iter()
            .any(|i| i.id == "pagination-subtype/missing"));
    }
}

#[test]
fn a_pagination_mark_alone_does_not_make_a_header() {
    let cases = [
        (
            "/Type /Pagination /Subtype /Watermark",
            "72 760 Td (For review)",
            1,
        ),
        ("/Type /Layout", "72 760 Td (Town news)", 1),
        ("/Type /Pagination", "72 450 Td (Town news)", 1),
        ("/Type /Pagination", "72 920 Td (Town news)", 1),
        ("/Type /Pagination", "3 Tr 72 760 Td (Town news)", 1),
        ("/Type /Pagination", "72 760 Td (DRAFT)", 1),
        ("/Type /Pagination", "72 30 Td (42)", 1),
        ("/Type /Pagination", "72 760 Td (Town news)", 2),
    ];
    for (mark, line, part) in cases {
        let mut d = if part == 2 {
            fixture_suite::part_2::basic_2().0
        } else {
            fixture_suite::cases::basic()
        };
        for page in 0..3 {
            if page != 0 {
                d.add_page();
            }
            d.para(None, page, 500.0, &format!("News from office {page}."));
            d.draw(
                page,
                &format!("/Artifact <<{mark}>> BDC BT /F1 10 Tf {line} Tj ET EMC"),
            );
            // A one-off footer and a repeated drawing are not running text.
            if page == 0 {
                d.artifact_text(page, 72.0, 50.0, "An isolated note");
            }
            d.draw(
                page,
                "/Artifact <</Type /Pagination>> BDC 72 18 300 2 re f EMC",
            );
        }
        let report = Scanner::scan_bytes(&d.finish(), "control.pdf", None).unwrap();
        assert!(
            !report
                .issues
                .iter()
                .any(|i| i.id == "pagination-subtype/missing"),
            "part {part}, {mark}, {line}"
        );
    }
}

/// What only a person can judge gives a warning, which fails nothing (Matterhorn 15-005, 18-001
/// and 28-013).
#[test]
fn what_only_a_person_can_judge_is_a_warning() {
    let notices = [
        ("notice-running-headers", "running-header/tagged"),
        (
            "notice-scope-contradictory",
            "header-cells/contradictory-scope",
        ),
        ("notice-server-map", "link-map/on-server"),
    ];
    let about = |(name, id): (&str, &str)| -> Vec<(i64, String)> {
        let report = Scanner::scan_bytes(&build(name), name, None).expect("scan");
        assert_eq!(report.results.pdfua.status, "warning", "{name}");
        assert_ne!(report.results.wcag.status, "failed", "{name}");
        let found = listed(id, name).into_iter();
        let found = found.map(|place| {
            let context = place["context"].as_str().expect("a context");
            (place["pageNumber"].as_i64().unwrap(), context.to_string())
        });
        found.collect()
    };
    let [headers, scopes, maps] = notices.map(about);
    let expected: Vec<(i64, String)> = (1..=11)
        .flat_map(|page| {
            let number = format!("On 11 pages: \"Page {} of 13\"", page + 2);
            [
                (page, "On 11 pages: \"Quarterly report\"".to_string()),
                (page, number),
            ]
        })
        .collect();
    assert_eq!(headers, expected);
    let (row, column) = (
        "/Scope is Row, but the data cells are in its column",
        "/Scope is Column, but the data cells are in its row",
    );
    let scopes: Vec<&str> = scopes.iter().map(|(_, about)| about.as_str()).collect();
    assert_eq!(scopes, [row, row, column]);
    assert_eq!(
        maps,
        [(1, "Link to \"https://example.com/map\"".to_string())]
    );
    for name in [
        "notice-first-lines",
        "notice-form-copies",
        "notice-page-number-controls",
        "notice-page-number-above-footer-controls",
        "notice-running-headers-controls",
        "notice-line-numbers-controls",
        "notice-slide-title-continuation-controls",
    ] {
        assert!(findings_of("running-header", name).is_empty(), "{name}");
    }
    let slide_headers = contexts("running-header/tagged", "notice-slide-running-header");
    assert_eq!(slide_headers.len(), 8, "{slide_headers:?}");
    let shifted = contexts("running-header/tagged", "notice-running-headers-shifted");
    assert_eq!(
        shifted,
        [
            (
                1,
                "On 3 pages: \"May 2026 Monthly Newsletter Page 1.\"".to_string()
            ),
            (
                2,
                "On 3 pages: \"Page 2. Monthly Newsletter May 2026\"".to_string()
            ),
            (
                3,
                "On 3 pages: \"May 2026 Monthly Newsletter Page 3.\"".to_string()
            ),
            (
                4,
                "On 3 pages: \"Page 4. Monthly Newsletter May 2026\"".to_string()
            ),
            (
                5,
                "On 3 pages: \"May 2026 Monthly Newsletter Page 5.\"".to_string()
            ),
            (
                6,
                "On 3 pages: \"Page 6. Monthly Newsletter May 2026\"".to_string()
            ),
        ]
    );
    assert_eq!(
        contexts("running-header/page-number", "notice-page-number-single"),
        [(1, "\"Page 1 of 1\"".to_string())]
    );
    assert_eq!(
        contexts("running-header/page-number", "notice-page-number-bare"),
        [(1, "\"1\"".to_string())]
    );
    assert_eq!(
        contexts(
            "running-header/page-number",
            "notice-page-number-above-footer"
        ),
        [(1, "\"1\"".to_string())]
    );
    assert_eq!(
        contexts("running-header/line-numbers", "notice-line-numbers"),
        [(
            1,
            "Line numbers 1\u{2013}8 (8 tagged in the margin)".to_string()
        )]
    );
    assert_eq!(
        contexts("running-header/tagged", "notice-two-page-running-header"),
        [
            (1, "On 2 pages: \"SANTEE RIVER BASIN\"".to_string()),
            (2, "On 2 pages: \"SANTEE RIVER BASIN\"".to_string()),
        ]
    );
    assert!(contexts(
        "running-header/tagged",
        "notice-two-page-running-header-controls"
    )
    .is_empty());
}

#[test]
fn margin_text_interrupting_later_paragraphs_needs_review() {
    let id = "reading-order/sidebar";
    let places = listed(id, "reading-order-sidebar");
    let pages: Vec<_> = places
        .iter()
        .map(|place| place["pageNumber"].as_u64().unwrap())
        .collect();
    assert_eq!(pages, [1, 2]);
    assert_eq!(places[0]["bounds"]["left"], 40.0);
    assert_eq!(places[1]["bounds"]["left"], 390.0);
    assert!(listed(id, "reading-order-other").is_empty());
    let box_places = listed(id, "reading-order-sidebar-box");
    assert_eq!(box_places.len(), 1);
    assert_eq!(box_places[0]["pageNumber"], 1);
    assert_eq!(box_places[0]["bounds"]["left"], 380.0);
    assert!(listed(id, "reading-order-sidebar-box-controls").is_empty());
}

/// Tags that lead up the page give a notice for the page (Matterhorn 09-001).
#[test]
fn a_reversed_reading_order_is_a_warning() {
    let name = "reading-order-upwards";
    let places = listed("reading-order/upwards", name);
    let about = |place: &serde_json::Value| {
        let context = place["context"].as_str().expect("a context");
        (place["pageNumber"].as_i64().unwrap(), context.to_string())
    };
    let found: Vec<(i64, String)> = places.iter().map(about).collect();
    let up = |page: i64, steps: usize, from: &str, to: &str| {
        let steps = format!("{steps} of {steps} steps lead up the page");
        (
            page,
            format!("{steps}, the first from \"{from}\" to \"{to}\""),
        )
    };
    assert_eq!(
        found,
        [
            up(1, 5, "Step 4: Water the tree", "Step 3: Fill the hole"),
            up(2, 6, "4.", "3."),
            up(3, 2, "Third line", "Second line"),
        ]
    );
    let report = Scanner::scan_bytes(&build(name), name, None).expect("scan");
    assert_eq!(report.results.wcag.status, "warning");
    assert_eq!(report.results.pdfua.status, "warning");
    assert!(findings_of("reading-order", "reading-order-other").is_empty());
    let prose_up = contexts("reading-order/upwards", "reading-order-upwards-prose");
    assert_eq!(prose_up.len(), 1, "got {prose_up:?}");
    assert!(prose_up[0].1.contains("5 consecutive lines"));
    assert!(findings_of("reading-order", "reading-order-upwards-prose-controls").is_empty());
    assert!(findings_of("reading-order", "reading-order-upwards-diagram-controls").is_empty());
    let img_up = contexts("reading-order/upwards", "reading-order-upwards-image-paras");
    assert_eq!(img_up.len(), 1, "got {img_up:?}");
    assert!(img_up[0].1.contains("4 of 4 stacked image-text paragraphs"));
    assert!(findings_of(
        "reading-order",
        "reading-order-upwards-image-paras-controls"
    )
    .is_empty());
}

/// Form fields tagged before their labels or stacked bottom-to-top are warnings pointing to the
/// first affected Form element (ISO 14289-1, 7.2; WCAG 2.2, 1.3.2).
#[test]
fn form_fields_out_of_order_are_a_warning() {
    let name = "reading-order-form-fields";
    let before = listed("reading-order/fields-before-labels", name);
    assert_eq!(
        before
            .iter()
            .map(|p| (
                p["pageNumber"].as_i64().unwrap(),
                p["context"].as_str().unwrap().to_string(),
                p["element"]["path"].as_str().unwrap().to_string(),
            ))
            .collect::<Vec<_>>(),
        [
            (
                1,
                "3 fields are read before their labels, starting with \"First name\" before \"*First name:\"".to_string(),
                "Document/P[1]/Form".to_string(),
            ),
            (
                2,
                "3 fields are read before their labels, starting with \"Street\" before \"STREET ADDRESS\"".to_string(),
                "Document/P[5]/Form".to_string(),
            ),
        ]
    );
    assert_eq!(whole(&before[0])[0..2], [1, 72]);

    let upwards = listed("reading-order/fields-upwards", name);
    assert_eq!(
        upwards
            .iter()
            .map(|p| (
                p["pageNumber"].as_i64().unwrap(),
                p["context"].as_str().unwrap().to_string(),
                p["element"]["path"].as_str().unwrap().to_string(),
            ))
            .collect::<Vec<_>>(),
        [
            (
                3,
                "4 fields in a column are read from the bottom to the top, starting from \"Room 4\" to \"Room 3\"".to_string(),
                "Document/P[11]/Form".to_string(),
            ),
            (
                4,
                "3 fields in a column are read from the bottom to the top, starting from \"Slot 3\" to \"Slot 2\"".to_string(),
                "Document/P[15]/Form".to_string(),
            ),
        ]
    );
    assert_eq!(whole(&upwards[0]), [3, 180, 560, 300, 668]);

    let report = Scanner::scan_bytes(&build(name), name, None).expect("scan");
    assert_eq!(report.results.wcag.status, "warning");
    assert_eq!(report.results.pdfua.status, "warning");

    // Valid look-alike controls emit zero reading-order findings and pass PDF/UA and WCAG.
    let controls = "reading-order-form-controls";
    assert!(findings_of("reading-order", controls).is_empty());
    let control_report = Scanner::scan_bytes(&build(controls), controls, None).expect("scan");
    assert_eq!(control_report.results.pdfua.status, "passed");
    assert_eq!(control_report.results.wcag.status, "passed");
}

/// Table rows whose cells jump backwards from right to left in tag order are warnings pointing to
/// the first jumped-back cell in each affected row (ISO 14289-1, 7.2; WCAG 2.2, 1.3.2).
#[test]
fn table_cells_out_of_order_are_a_warning() {
    let name = "reading-order-table-cells";
    let found = listed("reading-order/table-cells", name);
    assert_eq!(
        found
            .iter()
            .map(|p| (
                p["pageNumber"].as_i64().unwrap(),
                p["context"].as_str().unwrap().to_string(),
                p["element"]["path"].as_str().unwrap().to_string(),
            ))
            .collect::<Vec<_>>(),
        [
            (
                1,
                "\"Item\" is read after \"Notes\", which is to its right".to_string(),
                "Document/Table[1]/TR[1]/TH[2]".to_string(),
            ),
            (
                1,
                "\"85\" is read after \"Cold store\", which is to its right".to_string(),
                "Document/Table[1]/TR[3]/TD[3]".to_string(),
            ),
            (
                1,
                "\"60\" is read after \"Local\", which is to its right".to_string(),
                "Document/Table[1]/TR[4]/TD[3]".to_string(),
            ),
            (
                2,
                "\"42\" is read after \"Open\", which is to its right".to_string(),
                "Document/Table[2]/TR[2]/TD[3]".to_string(),
            ),
        ]
    );
    assert_eq!(whole(&found[0])[0..2], [1, 72]);

    let report = Scanner::scan_bytes(&build(name), name, None).expect("scan");
    assert_eq!(report.results.wcag.status, "warning");
    assert_eq!(report.results.pdfua.status, "warning");

    // Valid look-alike controls emit zero reading-order findings and pass PDF/UA and WCAG.
    let controls = "reading-order-table-controls";
    assert!(findings_of("reading-order", controls).is_empty());
    let control_report = Scanner::scan_bytes(&build(controls), controls, None).expect("scan");
    assert_eq!(control_report.results.pdfua.status, "passed");
    assert_eq!(control_report.results.wcag.status, "passed");
}

#[test]
fn list_items_out_of_order_are_a_warning() {
    let name = "reading-order-list-items";
    let found = listed("reading-order/list-items", name);
    assert_eq!(
        found
            .iter()
            .map(|p| (
                p["pageNumber"].as_i64().unwrap(),
                p["context"].as_str().unwrap().to_string(),
                p["element"]["path"].as_str().unwrap().to_string(),
            ))
            .collect::<Vec<_>>(),
        [
            (
                1,
                "\"a) Exempt taxes on:\" is read after \"1. Value Added Tax Act\", which extends below it"
                    .to_string(),
                "Document/L[1]/LI[2]".to_string(),
            ),
            (
                2,
                "\"2. Place the sapling upright\" is read after \"3. Backfill around roots\", which is below it"
                    .to_string(),
                "Document/L[2]/LI[3]".to_string(),
            ),
            (
                3,
                "\"2. Second rotated item\" is read after \"3. Third rotated item\", which is below it"
                    .to_string(),
                "Document/L[3]/LI[3]".to_string(),
            ),
        ]
    );

    let report = Scanner::scan_bytes(&build(name), name, None).expect("scan");
    let issue = report
        .issues
        .iter()
        .find(|i| i.id == "reading-order/list-items")
        .expect("reading-order/list-items issue");
    assert_eq!(issue.status, "warning");
    assert_eq!(issue.standards, ["pdfua", "wcag"]);

    // Valid look-alike controls emit zero reading-order findings and pass PDF/UA and WCAG.
    let controls = "reading-order-list-controls";
    assert!(findings_of("reading-order", controls).is_empty());
    let control_report = Scanner::scan_bytes(&build(controls), controls, None).expect("scan");
    assert_eq!(control_report.results.pdfua.status, "passed");
    assert_eq!(control_report.results.wcag.status, "passed");
}

#[test]
fn row_blocks_out_of_order_are_a_warning() {
    let name = "reading-order-row-blocks";
    let found = listed("reading-order/row-blocks", name);
    assert_eq!(
        found
            .iter()
            .map(|p| (
                p["pageNumber"].as_i64().unwrap(),
                p["context"].as_str().unwrap().to_string(),
                p["element"]["path"].as_str().unwrap().to_string(),
            ))
            .collect::<Vec<_>>(),
        [
            (
                1,
                "\"Per purchase$0\" is read after \"Cash reload$3.99\", which is to its right"
                    .to_string(),
                "Document/Sect[3]/P".to_string(),
            ),
            (
                1,
                "\"Individual Income Tax Return\" is read after \"2026\", which is to its right"
                    .to_string(),
                "Document/Div[3]/P".to_string(),
            ),
            (
                2,
                "\"1. Plan\" is read after \"3. Deploy\", which is to its right".to_string(),
                "Document/P[2]".to_string(),
            ),
        ]
    );

    let report = Scanner::scan_bytes(&build(name), name, None).expect("scan");
    let issue = report
        .issues
        .iter()
        .find(|i| i.id == "reading-order/row-blocks")
        .expect("reading-order/row-blocks issue");
    assert_eq!(issue.status, "warning");
    assert_eq!(issue.standards, ["pdfua", "wcag"]);

    let controls = "reading-order-row-blocks-controls";
    assert!(findings_of("reading-order", controls).is_empty());
    let control_report = Scanner::scan_bytes(&build(controls), controls, None).expect("scan");
    assert_eq!(control_report.results.pdfua.status, "passed");
    assert_eq!(control_report.results.wcag.status, "passed");
}

#[test]
fn paired_columns_labels_after_items_are_a_warning() {
    let name = "reading-order-paired-columns";
    let found = listed("reading-order/paired-columns", name);
    assert_eq!(
        found
            .iter()
            .map(|p| (
                p["pageNumber"].as_i64().unwrap(),
                p["context"].as_str().unwrap().to_string(),
                p["element"]["path"].as_str().unwrap().to_string(),
            ))
            .collect::<Vec<_>>(),
        [
            (
                1,
                "4 labels on the left (starting with \"Step\") are read after the column to their right (starting with \"Plan the delivery of each workstream\")"
                    .to_string(),
                "Document/P[5]".to_string(),
            ),
            (
                2,
                "3 labels on the left (starting with \"1.\") are read after the column to their right (starting with \"Verify input sources and version numbers\")"
                    .to_string(),
                "Document/P[16]".to_string(),
            ),
        ]
    );

    let report = Scanner::scan_bytes(&build(name), name, None).expect("scan");
    let issue = report
        .issues
        .iter()
        .find(|i| i.id == "reading-order/paired-columns")
        .expect("reading-order/paired-columns issue");
    assert_eq!(issue.status, "warning");
    assert_eq!(issue.standards, ["pdfua", "wcag"]);

    let controls = "reading-order-paired-columns-controls";
    assert!(findings_of("reading-order", controls).is_empty());
    let control_report = Scanner::scan_bytes(&build(controls), controls, None).expect("scan");
    assert_eq!(control_report.results.pdfua.status, "passed");
    assert_eq!(control_report.results.wcag.status, "passed");
}

#[test]
fn line_interrupted_by_side_box_is_a_warning() {
    let name = "reading-order-line-interrupted";
    let found = listed("reading-order/line-interrupted", name);
    assert_eq!(
        found
            .iter()
            .map(|p| (
                p["pageNumber"].as_i64().unwrap(),
                p["context"].as_str().unwrap().to_string(),
                p["element"]["path"].as_str().unwrap().to_string(),
            ))
            .collect::<Vec<_>>(),
        [
            (
                1,
                "Side box interrupts a single line between \"Standard deduction or itemized deduction\" and \"Line 9\""
                    .to_string(),
                "Document/P[2]".to_string(),
            ),
            (
                2,
                "Side box interrupts a single line between \"Earned income credit subtotal\" and \"Line 18\""
                    .to_string(),
                "Document/P[9]".to_string(),
            ),
        ]
    );

    let report = Scanner::scan_bytes(&build(name), name, None).expect("scan");
    let issue = report
        .issues
        .iter()
        .find(|i| i.id == "reading-order/line-interrupted")
        .expect("reading-order/line-interrupted issue");
    assert_eq!(issue.status, "warning");
    assert_eq!(issue.standards, ["pdfua", "wcag"]);

    let controls = "reading-order-line-interrupted-controls";
    assert!(findings_of("reading-order", controls).is_empty());
    let control_report = Scanner::scan_bytes(&build(controls), controls, None).expect("scan");
    assert_eq!(control_report.results.pdfua.status, "passed");
    assert_eq!(control_report.results.wcag.status, "passed");
}

#[test]
fn figure_between_headings_read_after_next_section_is_a_warning() {
    let name = "reading-order-figure-section";
    let found = listed("reading-order/figure-section", name);
    assert_eq!(
        found
            .iter()
            .map(|p| (
                p["pageNumber"].as_i64().unwrap(),
                p["context"].as_str().unwrap().to_string(),
                p["element"]["path"].as_str().unwrap().to_string(),
            ))
            .collect::<Vec<_>>(),
        [(
            1,
            "Figure sits visually between headings \"Open Network Ports\" and \"Configuring Repository\" but is read after \"Configuring Repository\""
                .to_string(),
            "Document/Figure".to_string(),
        )]
    );

    let report = Scanner::scan_bytes(&build(name), name, None).expect("scan");
    let issue = report
        .issues
        .iter()
        .find(|i| i.id == "reading-order/figure-section")
        .expect("reading-order/figure-section issue");
    assert_eq!(issue.status, "warning");
    assert_eq!(issue.standards, ["pdfua", "wcag"]);

    let controls = "reading-order-figure-section-controls";
    assert!(findings_of("reading-order", controls).is_empty());
    let control_report = Scanner::scan_bytes(&build(controls), controls, None).expect("scan");
    assert_eq!(control_report.results.pdfua.status, "passed");
    assert_eq!(control_report.results.wcag.status, "passed");
}

#[test]
fn stacked_field_labels_read_before_values_are_a_warning() {
    let name = "reading-order-labels-before-values";
    let found = listed("reading-order/labels-before-values", name);
    assert_eq!(
        found
            .iter()
            .map(|p| (
                p["pageNumber"].as_i64().unwrap(),
                p["context"].as_str().unwrap().to_string(),
                p["element"]["path"].as_str().unwrap().to_string(),
            ))
            .collect::<Vec<_>>(),
        [(
            1,
            "6 field labels (starting with \"CLIENT\") are all read before their values (starting with \"North Plaza Trust\")"
                .to_string(),
            "Document/Part".to_string(),
        )]
    );

    let report = Scanner::scan_bytes(&build(name), name, None).expect("scan");
    let issue = report
        .issues
        .iter()
        .find(|i| i.id == "reading-order/labels-before-values")
        .expect("reading-order/labels-before-values issue");
    assert_eq!(issue.status, "warning");
    assert_eq!(issue.standards, ["pdfua", "wcag"]);

    let controls = "reading-order-labels-before-values-controls";
    assert!(findings_of("reading-order", controls).is_empty());
    let control_report = Scanner::scan_bytes(&build(controls), controls, None).expect("scan");
    assert_eq!(failures(controls, "pdfua"), Vec::<String>::new());
    assert_eq!(
        control_report.results.wcag.status, "passed",
        "unexpected control issues: {:?}",
        control_report.issues
    );
}

#[test]
fn combined_notes_in_one_element_are_a_warning() {
    let name = "note-text-several";
    let found = listed("note-text/several", name);
    assert_eq!(
        found
            .iter()
            .map(|p| (
                p["pageNumber"].as_i64().unwrap(),
                p["context"].as_str().unwrap().to_string(),
                p["element"]["path"].as_str().unwrap().to_string(),
            ))
            .collect::<Vec<_>>(),
        [
            (
                1,
                "Holds 3 notes (1 to 3)".to_string(),
                "Document/Endnote[1]".to_string(),
            ),
            (
                2,
                "Holds 2 notes on this page (1 to 2), 4 in the Note".to_string(),
                "Document/Endnote[2]".to_string(),
            ),
            (
                3,
                "Holds 2 notes on this page (3 to 4), 4 in the Note".to_string(),
                "Document/Endnote[2]".to_string(),
            ),
            (
                4,
                "Holds 2 notes (1 to 2)".to_string(),
                "Document/Note".to_string(),
            ),
        ]
    );

    let report = Scanner::scan_bytes(&build(name), name, None).expect("scan");
    let issue = report
        .issues
        .iter()
        .find(|i| i.id == "note-text/several")
        .expect("note-text/several issue");
    assert_eq!(issue.status, "warning");
    assert_eq!(issue.standards, ["quality"]);
    assert_eq!(report.results.pdfua.status, "passed");
    assert_eq!(report.results.wcag.status, "passed");

    let controls = "note-text-controls";
    assert!(
        listed("note-text/several", controls).is_empty(),
        "valid single-note look-alikes must not emit note-text/several"
    );
    let control_report = Scanner::scan_bytes(&build(controls), controls, None).expect("scan");
    assert_eq!(control_report.results.pdfua.status, "passed");
    assert_eq!(control_report.results.wcag.status, "passed");
}

#[test]
fn untagged_footnotes_are_a_warning() {
    let p_found = listed("note-tagging/untagged", "note-tagging-untagged");
    assert_eq!(
        p_found
            .iter()
            .map(|p| (
                p["pageNumber"].as_i64().unwrap(),
                p["context"].as_str().unwrap().to_string(),
            ))
            .collect::<Vec<_>>(),
        [
            (
                1,
                "Note 1 (\"1 : Economie Sociale et Solidaire\") is tagged as P".to_string(),
            ),
            (
                2,
                "Note 1 (\"1 All references were accessed on 23 April 2026.\") is tagged as P"
                    .to_string(),
            ),
        ]
    );

    let t_found = listed("note-tagging/untagged", "note-tagging-table");
    assert_eq!(
        t_found
            .iter()
            .map(|p| (
                p["pageNumber"].as_i64().unwrap(),
                p["context"].as_str().unwrap().to_string(),
                p["element"]["path"].as_str().unwrap().to_string(),
            ))
            .collect::<Vec<_>>(),
        [(
            1,
            "2 footnotes (1 to 2) are tagged as table rows".to_string(),
            "Document/Table".to_string(),
        )]
    );

    assert!(
        listed("note-tagging/untagged", "note-tagging-controls").is_empty(),
        "valid footnote look-alikes must not emit note-tagging/untagged"
    );
}

/// The page and the context of each place with a finding.
fn contexts(id: &str, name: &str) -> Vec<(i64, String)> {
    let about = |place: &serde_json::Value| {
        let context = place["context"].as_str().expect("a context");
        (place["pageNumber"].as_i64().unwrap(), context.to_string())
    };
    listed(id, name).iter().map(about).collect()
}

/// The parts of a paragraph are in the order in which a person reads them (ISO 14289-1, 7.2).
#[test]
fn a_wrong_order_in_a_paragraph_is_a_warning() {
    let (rule, name) = ("reading-order", "reading-order-in-paragraph");
    let (second, third) = ("Use a full can each time.", "Do not water it at noon.");
    let after = |text: &str, before: &str| format!("\"{text}\" is read after \"{before}\"");
    assert_eq!(
        contexts("reading-order/in-paragraph", name),
        [
            (1, after(second, third)),
            (2, after(second, third)),
            (3, after("Water the young trees", "each week.")),
            (3, after("young trees", "twice a week.")),
        ]
    );
    assert_eq!(findings_of(rule, name).len(), 1);
    let report = Scanner::scan_bytes(&build(name), name, None).expect("scan");
    assert_eq!(report.results.wcag.status, "warning");
    assert_eq!(report.results.pdfua.status, "warning");
    assert_eq!(findings_of(rule, "reading-order-in-paragraph-other"), []);
}

/// Columns are read one after the other, and not row by row (ISO 14289-1, 7.2; Matterhorn 09-001).
#[test]
fn columns_that_are_read_across_are_a_warning() {
    let (id, name) = ("reading-order/across-columns", "reading-order-across");
    let about = "4 lines go on after a gap, the first from \"The oldest tree of the town\" to \"its leaves in the autumn, and\"";
    assert_eq!(
        contexts(id, name),
        [(1, about.to_string()), (2, about.to_string())]
    );
    let report = Scanner::scan_bytes(&build(name), name, None).expect("scan");
    assert_eq!(report.results.wcag.status, "warning");
    assert_eq!(contexts(id, "reading-order-across-other"), []);
    assert_eq!(
        contexts(id, "reading-order-across-three"),
        [(
            1,
            "4 lines go on after a gap, the first from \"Alice Rivera\" to \"Brian Patel\""
                .to_string()
        )]
    );
    assert_eq!(contexts(id, "reading-order-across-three-controls"), []);
    for name in ["reading-order-other", "reading-order-in-paragraph-other"] {
        assert_eq!(contexts(id, name), [], "{name}");
    }
}

/// A paragraph element holds a whole paragraph (Matterhorn 01-006).
#[test]
fn a_sentence_that_goes_on_in_the_next_paragraph_is_a_warning() {
    let goes_on = |text: &str| format!("The next paragraph goes on with \"{text}\"");
    let lines = [
        "permission, which the town gives for free. The form asks for the",
        "kind of the tree.",
    ];
    let expected: Vec<(i64, String)> = [
        (1, "the trees have held the bank since then."),
        (2, "counts the limes at the market."),
        (3, lines[0]),
        (3, lines[1]),
        (3, lines[0]),
        (3, lines[1]),
        (4, "smells of honey. Oaks need more"),
        (4, "and in the year before."),
        (
            4,
            "volunteers to water the new trees in the summer after they are planted",
        ),
    ]
    .map(|(page, text)| (page, goes_on(text)))
    .into();
    let name = "paragraph-text-split";
    assert_eq!(contexts("paragraph-text/split", name), expected);
    let report = Scanner::scan_bytes(&build(name), name, None).expect("scan");
    assert_eq!(report.results.pdfua.status, "passed");
    assert_eq!(findings_of("paragraph-text", "paragraph-text-other"), []);
    assert_eq!(
        contexts("paragraph-text/split", "paragraph-text-split-comma"),
        [(
            1,
            "The next paragraph goes on with \"click a file in this archive to view it.\""
                .to_string(),
        )]
    );
    assert_eq!(
        findings_of("paragraph-text", "paragraph-text-split-comma-controls"),
        []
    );
}

/// A paragraph element holds one paragraph (Matterhorn 01-006).
#[test]
fn several_paragraphs_in_one_element_are_a_warning() {
    let starts = |text: &str| (1, format!("Another paragraph starts with \"{text}\""));
    let expected = [
        starts("In spring, volunteers count the trees. They walk through every"),
        starts("The oldest trees of the town stand along the river, where the soil"),
        starts("Every child knows it."),
    ];
    let name = "paragraph-text-several";
    assert_eq!(contexts("paragraph-text/several", name), expected);
    assert_eq!(findings_of("paragraph-text", "paragraph-text-one"), []);
    assert_eq!(
        contexts("paragraph-text/several", "paragraph-text-bare-item"),
        [(1, "Another paragraph starts with \"1.\"".to_string())]
    );
    assert_eq!(
        contexts("paragraph-text/several", "paragraph-text-hanging-indent"),
        [(
            1,
            "Another paragraph starts with \"Miller, R. T. and Chen, L. (2021). Community transit access\""
                .to_string()
        )]
    );
}

/// Split sentences and merged paragraphs inside table data cells (`TD`) are warnings, isolated per
/// cell so adjacent rows and `TH` headers do not trigger false positives.
#[test]
fn paragraphs_inside_table_cells_are_checked() {
    let name = "paragraph-text-in-table";
    assert_eq!(
        contexts("paragraph-text/split", name),
        [
            (
                1,
                "The next paragraph goes on with \"consider whether the role carries inherent authority beyond the job\""
                    .to_string(),
            ),
            (
                1,
                "The next paragraph goes on with \"title in everyday work.\"".to_string(),
            ),
        ]
    );
    assert_eq!(
        contexts("paragraph-text/several", name),
        [
            (
                1,
                "Another paragraph starts with \"Document authentication checks security features such as\""
                    .to_string(),
            ),
            (
                1,
                "Another paragraph starts with \"Evidence falls into foundational and supporting records\""
                    .to_string(),
            ),
        ]
    );

    let controls = "paragraph-text-in-table-controls";
    assert_eq!(findings_of("paragraph-text", controls), []);
    assert_eq!(findings_of("reading-order", controls), []);
    let report = Scanner::scan_bytes(&build(controls), controls, None).expect("scan");
    assert_eq!(report.results.pdfua.status, "passed");
    assert_eq!(report.results.wcag.status, "passed");
}

/// The same in other elements than P: each page of an element has one place at most.
#[test]
fn several_paragraphs_in_a_part_are_a_warning() {
    let starts =
        |page: i64, text: &str| (page, format!("Another paragraph starts with \"{text}\""));
    let expected = [
        starts(1, "A lime has small leaves."),
        starts(1, "An oak has large leaves."),
        starts(2, "A birch has a white bark."),
        starts(1, "A pine has needles."),
        starts(
            1,
            "\u{3055}\u{3054}\u{3053}\u{3052}\u{3051}\u{3050}\u{304f}\u{304e}\u{3002}",
        ),
    ];
    let name = "paragraph-text-several-in-parts";
    assert_eq!(contexts("paragraph-text/several", name), expected);
    assert_eq!(
        contexts("paragraph-text/several", "paragraph-text-question-list"),
        [
            (
                1,
                "Another paragraph starts with \"Did you check the emergency shutoff valves today? yes no\""
                    .to_string(),
            ),
            (
                1,
                "Another paragraph starts with \"Have all travel vouchers been submitted on time?\""
                    .to_string(),
            ),
        ]
    );
    assert_eq!(
        findings_of("paragraph-text", "paragraph-text-question-list-controls"),
        []
    );
    assert_eq!(
        contexts("paragraph-text/several", "paragraph-text-checkbox-break"),
        [(
            1,
            "Another paragraph starts with \"Screen reader user\"".to_string(),
        )]
    );
    assert_eq!(
        findings_of("paragraph-text", "paragraph-text-checkbox-controls"),
        []
    );
}

/// Words with a blank as their /ActualText are silent.
#[test]
fn words_with_a_blank_replacement_are_a_warning() {
    let expected = ["Use the long code.", "Only for trees", "Oaks"];
    let expected = expected.map(|text| (1, format!("\"{text}\"")));
    assert_eq!(contexts("actual-text/blank", "actual-text-blank"), expected);
    assert_eq!(findings_of("actual-text", "actual-text-blank-ok"), []);
}

/// PDFDocEncoding /Alt or /ActualText strings holding Windows-1252 bytes decode to wrong characters.
#[test]
fn win1252_in_pdfdoc_actual_text_is_a_warning() {
    let expected = [
        (
            1,
            "In /Alt: byte 0x92 decodes as '™' (U+2122) instead of '’' (U+2019)".to_string(),
        ),
        (
            1,
            "In /ActualText: byte 0x95 decodes as 'Ł' (U+0141) instead of '•' (U+2022)".to_string(),
        ),
        (
            1,
            "In /ActualText: byte 0x96 decodes as 'Œ' (U+0152) instead of '–' (U+2013)".to_string(),
        ),
    ];
    assert_eq!(
        contexts("actual-text/encoding", "actual-text-encoding"),
        expected
    );
    assert_eq!(
        failures("actual-text-encoding", "pdfua"),
        Vec::<String>::new()
    );
    assert_eq!(
        failures("actual-text-encoding", "wcag"),
        Vec::<String>::new()
    );
    assert_eq!(findings_of("actual-text", "actual-text-encoding-ok"), []);
    assert_eq!(
        failures("actual-text-encoding-ok", "pdfua"),
        Vec::<String>::new()
    );
    assert_eq!(
        failures("actual-text-encoding-ok", "wcag"),
        Vec::<String>::new()
    );
}

/// Each of these files has right content that an older version took for a mistake.
#[test]
fn look_alikes_are_no_mistakes() {
    let ids = |name: &str| {
        let report = Scanner::scan_bytes(&build(name), name, None).expect("scan");
        report.issues.into_iter().map(|issue| issue.id)
    };
    assert_eq!(ids("right-page-corners").collect::<Vec<_>>(), [""; 0]);

    let images = "tagged-image/no-alternative";
    assert_eq!(places(images, "right-shadow-of-blank"), [(1, 140, 490)]);

    let artifacts = places("artifact-text/in-body", "right-table-header-again");
    assert_eq!(artifacts, [(2, 300, 448), (2, 72, 398)]);

    let signs = "right-digits-on-signs";
    assert_eq!(places("text-contrast/not-checked", signs), [(1, 78, 606)]);
    // The light sign itself, the digit on it, and the digit on the same one in black.
    let light = [(1, 72, 544), (1, 78, 556), (1, 72, 498)];
    assert_eq!(places("text-contrast/below-aa", signs), light);

    let (addresses, name) = ("url-text/no-link", "right-addresses");
    let found = [
        "http://www.example.org/council",
        "trees@old-town.example.org",
    ];
    let found = found.map(|address| (1, format!("\"{address}\"")));
    assert_eq!(contexts(addresses, name), found);
    // Each place is that of the address and not of the paragraph.
    assert_eq!(places(addresses, name), [(1, 72, 564), (1, 132, 550)]);
    assert_eq!(
        contexts(addresses, "annot-url-text-namespace"),
        [(1, "\"https://example.org/docs\"".to_string())]
    );
}

/// Something that nobody can see or hear is no mistake. What people do see next to it still is one.
#[test]
fn what_nobody_can_see_is_no_mistake() {
    let name = "right-nothing-to-see";
    assert_eq!(places("off-page-content/tagged", name), [(1, 72, 848)]);
    assert_eq!(places("note-label/missing", name), [(1, 72, 578)]);
    assert_eq!(places("note-reference/none", name), [(1, 72, 578)]);
    let images = "tagged-image/no-alternative";
    assert_eq!(places(images, name), [(1, 172, 500)]);
    assert_eq!(places("text-contrast/below-aa", name), [(1, 72, 428)]);
    let artifacts = places("text-contrast/artifact", name);
    assert_eq!(artifacts, [(1, 272, 428), (1, 500, 378)]);

    let name = "right-symbol-in-figure";
    assert_eq!(places("drawn-text/no-alternative", name), [(1, 74, 502)]);
    assert_eq!(findings_of("tagged-drawing", name), []);
    assert_eq!(places("figure-alt/missing", name).len(), 1);

    let slide = "right-slide-on-picture";
    assert_eq!(places("scanned-page/no-text", slide), [(2, 0, 0)]);
}

/// The title of a slide is no running header, and the values of a chart have no order from the top
/// to the bottom.
#[test]
fn slides_have_titles_and_charts() {
    let name = "right-slides";
    let footers = (1..=4).map(|page| (page, "On 4 pages: \"Town council\"".to_string()));
    let found = contexts("running-header/tagged", name);
    assert_eq!(found, footers.collect::<Vec<_>>());
    assert_eq!(findings_of("reading-order", name), []);
}

/// A question and the names of two parts are headings, and the name of the first column of a table
/// is over it, also if another header cell is tagged as data.
#[test]
fn headings_of_forms_are_right() {
    let name = "right-headings-of-forms";
    assert_eq!(findings_of("heading-text", name), []);
    assert_eq!(findings_of("header-cells", name), []);
}

/// What a contents entry leads to is what the page shows there, and not a heading elsewhere on the
/// page with nearly the same words.
#[test]
fn a_contents_entry_leads_to_the_text_at_its_target() {
    let name = "right-contents-of-captions";
    let untagged = [(1, 72, 598), (1, 72, 618)];
    let mut found = places("toc-target/not-a-heading", name);
    found.sort();
    assert_eq!(found, untagged);
    assert_eq!(places("toc-target/wrong-heading", name), [(1, 72, 578)]);
}

/// The text, the widths and the glyph lists of a font have to agree with its font program
/// (ISO 14289-1, 7.21.4 to 7.21.8).
#[test]
fn fonts_agree_with_their_programs() {
    let cases: [(&str, &[&str]); 24] = [
        ("font-type1", &[]),
        ("font-cff", &[]),
        ("font-cid-cff", &[]),
        ("font-notdef", &["font-glyphs/notdef"]),
        ("font-notdef-invisible", &["font-glyphs/notdef"]),
        ("font-notdef-by-name", &["font-glyphs/notdef"]),
        ("font-glyph-missing", &["font-glyphs/missing"]),
        ("font-glyph-missing-by-name", &["font-glyphs/missing"]),
        ("font-glyph-missing-by-cid", &["font-glyphs/missing"]),
        ("font-glyph-missing-invisible", &[]),
        ("font-widths-differ", &["font-widths/mismatch"]),
        ("font-widths-rounded", &[]),
        ("font-widths-default", &["font-widths/mismatch"]),
        (
            "font-charset-incomplete",
            &["font-subset/charset-incomplete"],
        ),
        ("font-charset-extra", &["font-subset/charset-extra"]),
        ("font-cidset-incomplete", &["font-subset/cidset-incomplete"]),
        (
            "font-cidset-incomplete-truetype",
            &["font-subset/cidset-incomplete"],
        ),
        ("font-cidset-extra", &[]),
        ("font-glyph-lists-full-font", &[]),
        ("font-cmap-symbol", &[]),
        ("font-cmap-symbolic-none", &["truetype-cmap/none"]),
        ("font-cmap-symbolic-several", &["truetype-cmap/ambiguous"]),
        ("font-cmap-only-symbol", &["truetype-cmap/none"]),
        (
            "font-cmap-differences-no-unicode",
            &["truetype-cmap/no-unicode"],
        ),
    ];
    let failed = |name, standard| -> Vec<String> {
        let mut ids = failures(name, standard);
        ids.retain(|id| id.starts_with("font-") || id.starts_with("truetype-cmap/"));
        ids
    };
    for (name, expected) in cases {
        assert_eq!(failed(name, "pdfua"), expected, "{name}");
        assert_eq!(failed(name, "wcag"), Vec::<String>::new(), "{name}");
    }
}

/// The ids and contexts of the findings of `rule`, each with its first place.
fn findings_of(rule: &str, name: &str) -> Vec<(String, String)> {
    let report = Scanner::scan_bytes(&build(name), name, None).expect("scan");
    let found = report.issues.iter().filter_map(|issue| {
        let finding = issue.id.strip_prefix(rule)?.strip_prefix('/')?;
        let context = issue.occurrences[0].context.clone();
        Some((finding.to_string(), context.unwrap_or_default()))
    });
    found.collect()
}

/// Attributes can come from classes, which the attributes of the element itself override, and can
/// be spread over several attribute objects of one owner (ISO 32000-1, 14.7.5).
#[test]
fn attributes_are_read_from_classes_and_all_attribute_objects() {
    for rule in ["header-cells", "table-shape", "figure-bbox"] {
        assert_eq!(findings_of(rule, "struct-attribute-classes"), [], "{rule}");
    }
}

/// Which types are out of place directly in which others (ISO 32000-1, 14.8.4). Where that
/// standard only gives a general guideline, what ISO/TS 32005 allows for the same types is fine.
#[test]
fn only_elements_that_are_out_of_place_are_reported() {
    let cases: [(&str, &[&str]); 9] = [
        ("tags-part-as-only-root", &[]),
        ("tags-text-in-caption-and-div", &[]),
        ("tags-blocks-in-note", &["H2/inline-context"]),
        ("struct-figure-under-document", &[]),
        ("struct-figure-inline", &[]),
        ("struct-link-under-document", &[]),
        ("struct-sect-as-root", &["Sect/at-root"]),
        (
            "tags-inline-in-grouping",
            &[
                "BibEntry/block-context",
                "Quote/block-context",
                "Reference/block-context",
                "Span/block-context",
            ],
        ),
        (
            "tags-block-in-paragraph",
            &[
                "Art/block-context",
                "BlockQuote/block-context",
                "H1/block-context",
                "H3/block-context",
                "H4/block-context",
                "H5/block-context",
                "Index/block-context",
                "P/unusual",
                "Part/block-context",
                "Sect/block-context",
                "TOC/unusual",
            ],
        ),
    ];
    for (name, expected) in cases {
        let report = Scanner::scan_bytes(&build(name), name, None).expect("scan");
        let ids = report.issues.iter().map(|issue| issue.id.as_str());
        let mut found: Vec<_> = ids.filter_map(|id| id.strip_prefix("nesting-")).collect();
        found.sort_unstable();
        found.dedup();
        assert_eq!(found, expected, "{name}");
    }
}

/// A wrong date or parent is one finding, under one id.
#[test]
fn a_wrong_date_or_parent_is_reported_once() {
    for (name, family, id) in [
        ("doc-moddate-no-prefix", "file-syntax/", "file-syntax/date"),
        (
            "doc-xmp-modifydate-invalid",
            "file-syntax/",
            "file-syntax/xmp-date",
        ),
        ("struct-no-parent", "struct-", "struct-parent/missing"),
        ("struct-wrong-parent", "struct-", "struct-parent/mismatch"),
    ] {
        let report = Scanner::scan_bytes(&build(name), name, None).expect("scan");
        let found = report.issues.iter().filter(|i| i.id.starts_with(family));
        let found: Vec<_> = found.map(|i| (i.id.as_str(), i.occurrence_count)).collect();
        assert_eq!(found, [(id, 1)], "{name}");
    }
}

/// The form of a date breaks the file format, but keeps nobody from reading the document.
#[test]
fn a_wrong_date_is_only_a_warning() {
    let name = "doc-dates-wrong";
    let report = Scanner::scan_bytes(&build(name), name, None).expect("scan");
    let found = report.issues.iter().map(|i| {
        let context = i.occurrences[0].context.as_deref();
        (i.id.as_str(), i.status.as_str(), context.unwrap_or(""))
    });
    let found: Vec<_> = found.collect();
    let expected = [
        (
            "file-syntax/date",
            "warning",
            "ModDate is 20250115022357+01'00'",
        ),
        (
            "file-syntax/xmp-date",
            "warning",
            "xmp:ModifyDate is 2025-01-15T02:23:57+0100",
        ),
    ];
    assert_eq!(found, expected);
    for issue in &report.issues {
        assert_eq!(issue.standards, ["pdfua"], "{}", issue.id);
    }
}

/// A wrong `/P` is a defect, but the tree still says where the element belongs: its content is
/// tagged, inherits from the elements that contain it, and is nested as the tree says.
#[test]
fn a_wrong_parent_entry_causes_no_other_findings() {
    for (name, id) in [
        ("struct-no-parent", "struct-parent/missing"),
        ("struct-no-parent-link", "struct-parent/missing"),
        ("struct-wrong-parent", "struct-parent/mismatch"),
    ] {
        let report = Scanner::scan_bytes(&build(name), name, None).expect("scan");
        let ids: Vec<&str> = report.issues.iter().map(|i| i.id.as_str()).collect();
        assert_eq!(ids, [id], "{name}");
    }
    // Only the paragraph that `/P` names has no language.
    let name = "struct-wrong-parent-lang";
    let report = Scanner::scan_bytes(&build(name), name, None).expect("scan");
    let id = "text-language/undetermined";
    let issue = report.issues.iter().find(|i| i.id == id).expect(id);
    let bounds = issue.occurrences[0].bounds.as_ref().expect("bounds");
    assert_eq!(issue.occurrence_count, 1);
    assert!(bounds.bottom > 640.0);
}

/// ISO 14289-1, 7.6: an ordered list has a `ListNumbering` attribute. Labels that count upwards
/// show that a list is ordered; bullets, years, and single items do not.
#[test]
fn ordered_lists_say_how_they_are_numbered() {
    for (name, id, context) in [
        (
            "list-numbering-missing",
            "missing",
            "The labels start with 1. and 2.",
        ),
        (
            "list-numbering-missing-untagged-labels",
            "missing",
            "The labels start with (a) and (b)",
        ),
        (
            "list-numbering-disc",
            "unnumbered",
            "ListNumbering is Disc, but the labels start with 1. and 2.",
        ),
        (
            "list-numbering-other-style",
            "other-style",
            "ListNumbering is Decimal, but the labels start with i. and ii.",
        ),
    ] {
        let expected = [(id.to_string(), context.to_string())];
        assert_eq!(findings_of("list-numbering", name), expected, "{name}");
    }
    for name in ["struct-list-ok", "list-numbering-ok"] {
        assert_eq!(findings_of("list-numbering", name), [], "{name}");
    }
}

/// ISO 32000-1, Tables 336 and 347: the label of a list item is in an `Lbl` element, and
/// `ListNumbering` names the kind of label.
#[test]
fn labels_of_list_items_are_tagged_and_named() {
    let name = "list-labels-in-body";
    let report = Scanner::scan_bytes(&build(name), name, None).expect("scan");
    let issue = report.issues.iter().find(|i| i.id == "list-label/in-body");
    let places = &issue.expect(name).occurrences;
    let contexts: Vec<_> = places.iter().map(|o| o.context.as_deref()).collect();
    assert_eq!(
        contexts,
        [
            Some("The items start with 1. and 2."),
            Some("The items start with a bullet")
        ]
    );

    let more = Scanner::scan_bytes(
        &build("list-labels-in-body-more"),
        "list-labels-in-body-more",
        None,
    )
    .expect("scan");
    let more_places = more
        .issues
        .iter()
        .find(|i| i.id == "list-label/in-body")
        .map_or(&[][..], |i| &i.occurrences);
    let more_contexts: Vec<_> = more_places
        .iter()
        .filter_map(|o| o.context.as_deref())
        .collect();
    assert_eq!(
        more_contexts,
        [
            "The items start with a bullet",
            "The items start with 1. and 2.",
            "The items start with a bullet",
            "The items start with 8.1 and 8.2",
            "The items start with 8.0 and 9.0",
            "The items start with a bullet",
        ]
    );

    let name = "list-numbering-other-bullet";
    let report = Scanner::scan_bytes(&build(name), name, None).expect("scan");
    let issue = report
        .issues
        .iter()
        .find(|i| i.id == "list-numbering/other-bullet");
    let places = &issue.expect(name).occurrences;
    let contexts: Vec<_> = places.iter().map(|o| o.context.as_deref()).collect();
    assert_eq!(
        contexts,
        [
            Some("ListNumbering is Decimal, but the labels are bullets"),
            Some("ListNumbering is Square, but the labels are of the kind Disc"),
        ]
    );

    let name = "list-numbering-o-bullet";
    let report = Scanner::scan_bytes(&build(name), name, None).expect("scan");
    let issue = report
        .issues
        .iter()
        .find(|i| i.id == "list-numbering/other-bullet");
    let contexts: Vec<_> = issue
        .expect(name)
        .occurrences
        .iter()
        .map(|o| o.context.as_deref())
        .collect();
    assert_eq!(
        contexts,
        [
            Some("ListNumbering is LowerAlpha, but the labels are bullets"),
            Some("ListNumbering is Disc, but the labels are of the kind Circle"),
        ]
    );

    for name in [
        "list-labels-ok",
        "list-labels-controls",
        "list-labels-single-controls",
        "list-numbering-o-bullet-controls",
        "list-numbering-ok",
        "struct-list-ok",
    ] {
        assert_eq!(findings_of("list-label", name), [], "{name}");
        assert_eq!(findings_of("list-numbering", name), [], "{name}");
    }
}

#[test]
fn single_item_lists_with_explicit_numbering_check_body_labels() {
    let name = "list-labels-single";
    let report = Scanner::scan_bytes(&build(name), name, None).expect("scan");
    let issue = report
        .issues
        .iter()
        .find(|i| i.id == "list-label/in-body")
        .expect("list-label/in-body");
    let contexts: Vec<_> = issue
        .occurrences
        .iter()
        .filter_map(|o| o.context.as_deref())
        .collect();
    assert_eq!(
        contexts,
        [
            "The item starts with 11.",
            "The item starts with IV.",
            "The item starts with b)",
            "The item starts with a bullet",
        ]
    );
    assert_eq!(report.results.pdfua.status, "passed");
    assert_eq!(report.results.wcag.status, "passed");

    let controls = "list-labels-single-controls";
    assert_eq!(findings_of("list-label", controls), []);
    let ctrl_report = Scanner::scan_bytes(&build(controls), controls, None).expect("scan");
    assert_eq!(ctrl_report.results.pdfua.status, "passed");
    assert_eq!(ctrl_report.results.wcag.status, "passed");
}

/// Matterhorn 16-003: a list is tagged as one list. Bullets and numbers that count upwards show
/// that paragraphs are a list, and that a list goes on in the next one.
#[test]
fn lists_that_are_not_tagged_as_one_are_found() {
    for (name, id, context) in [
        (
            "list-tagging-numbers",
            "paragraphs",
            "The first of 3 paragraphs start with 1. and 2.",
        ),
        (
            "list-tagging-bullets",
            "paragraphs",
            "2 paragraphs start with a bullet",
        ),
        (
            "list-tagging-in-paragraph",
            "in-paragraph",
            "3 lines start with a bullet",
        ),
        (
            "list-tagging-split",
            "split",
            "The second of 2 lists in a row goes on with 3.",
        ),
        (
            "list-tagging-split-bullets",
            "split",
            "2 lists in a row have the same bullet",
        ),
    ] {
        let expected = [(id.to_string(), context.to_string())];
        assert_eq!(findings_of("list-tagging", name), expected, "{name}");
    }
    // Empty paragraphs between the items are only space.
    let name = "list-tagging-blanks";
    let expected = [
        (
            "paragraphs",
            "The first of 3 paragraphs start with 1. and 2.",
        ),
        ("split", "The second of 3 lists in a row goes on with 3."),
    ];
    let expected = expected.map(|(id, context)| (id.to_string(), context.to_string()));
    assert_eq!(findings_of("list-tagging", name), expected);
    let nested_report = Scanner::scan_bytes(
        &build("list-tagging-nested-list"),
        "list-tagging-nested-list",
        None,
    )
    .expect("scan");
    let nested_contexts: Vec<&str> = nested_report
        .issues
        .iter()
        .find(|i| i.id == "list-tagging/nested-list")
        .expect("nested-list issue")
        .occurrences
        .iter()
        .filter_map(|o| o.context.as_deref())
        .collect();
    assert_eq!(
        nested_contexts,
        vec![
            "List is wrapped directly inside an L element that has no list items",
            "Nested list appears directly inside L before any LI element",
        ]
    );
    let flat_report = Scanner::scan_bytes(
        &build("list-tagging-flattened-sublist"),
        "list-tagging-flattened-sublist",
        None,
    )
    .expect("scan");
    let flat_contexts: Vec<&str> = flat_report
        .issues
        .iter()
        .find(|i| i.id == "list-tagging/flattened-sublist")
        .expect("flattened-sublist issue")
        .occurrences
        .iter()
        .filter_map(|o| o.context.as_deref())
        .collect();
    assert_eq!(
        flat_contexts,
        vec![
            "2 indented LowerRoman sub-items are direct siblings inside the outer list",
            "2 indented Decimal sub-items are direct siblings inside the outer list",
        ]
    );
    let table_split_report = Scanner::scan_bytes(
        &build("list-tagging-table-split"),
        "list-tagging-table-split",
        None,
    )
    .expect("scan");
    let table_split_contexts: Vec<&str> = table_split_report
        .issues
        .iter()
        .find(|i| i.id == "list-tagging/table-split")
        .expect("table-split issue")
        .occurrences
        .iter()
        .filter_map(|o| o.context.as_deref())
        .collect();
    assert_eq!(
        table_split_contexts,
        vec!["4 consecutive rows in one column each wrap a single-item list (starting with 1. and 2.)"]
    );
    assert_eq!(
        contexts("list-tagging/paragraphs", "list-tagging-div-numbered"),
        vec![(
            1,
            "The first of 4 paragraphs start with 1. and 2.".to_string()
        )]
    );
    assert_eq!(
        contexts("list-tagging/paragraphs", "list-tagging-detached-numbered"),
        vec![
            (
                1,
                "The first of 4 paragraphs start with 1. and 2.".to_string()
            ),
            (
                2,
                "The first of 4 items start with Step 1 and Step 2".to_string()
            ),
        ]
    );
    for name in [
        "struct-list-ok",
        "list-numbering-ok",
        "list-tagging-ok",
        "list-tagging-other-bullets",
        "list-tagging-in-paragraph-controls",
        "list-tagging-nested-list-controls",
        "list-tagging-flattened-sublist-controls",
        "list-tagging-table-split-controls",
        "list-tagging-div-numbered-controls",
        "list-tagging-detached-controls",
    ] {
        assert_eq!(findings_of("list-tagging", name), [], "{name}");
    }
}

#[test]
fn figure_background_points_to_the_shape_and_only_requests_review() {
    let name = "figure-background";
    let report = Scanner::scan_bytes(&build(name), name, None).unwrap();
    let group = report
        .issues
        .iter()
        .find(|i| i.id == "figure-background/paragraph")
        .expect(name);
    assert_eq!(group.status, "warning");
    assert_eq!(group.standards, ["quality"]);
    assert_eq!(group.occurrence_count, 1);
    let place = &group.occurrences[0];
    assert_eq!(place.page_number, Some(1));
    let bounds = place.bounds.unwrap();
    assert_eq!(
        [bounds.left, bounds.bottom, bounds.right, bounds.top],
        [60.0, 472.0, 450.0, 548.0]
    );
    assert!(place.element.as_ref().unwrap().path.ends_with("/Figure"));
    assert!(failures(name, "pdfua").is_empty());
    assert!(failures(name, "wcag").is_empty());
    assert!(findings_of("figure-background", "figure-chart-labels-ok").is_empty());
}

#[test]
fn figure_background_needs_a_separate_paragraph_and_clear_paint_order() {
    for (case, want) in [
        ("other description", true),
        ("missing description", true),
        ("split strings", true),
        ("photo", false),
        ("partial", false),
        ("outside", false),
        ("outline", false),
        ("triangle", false),
        ("clipped", false),
        ("bars", false),
        ("labels", false),
        ("short labels", false),
        ("single line", false),
        ("painted last", false),
        ("invisible", false),
        ("same colour", false),
        ("text clipped", false),
        ("white", false),
        ("overlay", false),
        ("other text", false),
    ] {
        let bytes = fixture_suite::cases::panel(case);
        let report = Scanner::scan_bytes(&bytes, case, None).unwrap();
        let found = |id| report.issues.iter().any(|i| i.id == id);
        assert_eq!(found("figure-background/paragraph"), want, "{case}");
        if case == "missing description" {
            assert!(found("figure-alt/missing"));
        }
    }
}

#[test]
fn list_continuations_point_to_the_paragraphs_outside_the_items() {
    let name = "list-tagging-continuation";
    let report = Scanner::scan_bytes(&build(name), name, None).unwrap();
    let issue = report
        .issues
        .iter()
        .find(|i| i.id == "list-tagging/continuation")
        .expect(name);
    assert_eq!(issue.status, "warning");
    assert_eq!(issue.standards, ["quality"]);
    assert_eq!(issue.occurrence_count, 2);
    assert_eq!(issue.occurrences.len(), 2);
    for (index, at) in issue.occurrences.iter().enumerate() {
        assert_eq!(at.page_number, Some(1));
        let bounds = at.bounds.unwrap();
        assert!((bounds.left - 110.5).abs() < 1.0);
        let baseline = 602.0 - 48.0 * index as f64;
        assert!(bounds.bottom <= baseline && bounds.top >= baseline);
        assert!(at
            .element
            .as_ref()
            .unwrap()
            .path
            .ends_with(&format!("/P[{}]", index + 2)));
        assert!(at
            .context
            .as_ref()
            .unwrap()
            .contains(&format!("item {}.", index + 1)));
    }
    assert_eq!(
        findings_of("list-tagging", "list-tagging-interruption-ok"),
        []
    );
}

#[test]
fn bullet_list_continuations_flag_indented_notes_between_same_bullet_lists() {
    let found = contexts(
        "list-tagging/continuation",
        "list-tagging-bullet-continuation",
    );
    assert_eq!(found.len(), 2, "got {found:?}");
    assert!(found
        .iter()
        .all(|(p, ctx)| *p == 1 && ctx.contains("same bullet")));
    assert_eq!(
        findings_of("list-tagging", "list-tagging-bullet-continuation-controls"),
        []
    );
}

#[test]
fn list_continuations_need_both_numbering_and_placement() {
    use lopdf::dictionary;
    for (case, expected) in [
        ("aligned", true),
        ("right-to-left", true),
        ("wrong edge", false),
        ("restart", false),
        ("skip", false),
        ("heading", false),
        ("next page", false),
        ("far below", false),
        ("margin", false),
        ("numbered paragraph", false),
        ("different indent", false),
        ("two paragraphs", false),
    ] {
        let mut d = fixture_suite::cases::basic();
        let rtl = matches!(case, "right-to-left" | "wrong edge");
        let mut page = 0;
        for first in [true, false] {
            let y = if first { 620.0 } else { 570.0 };
            let text = match (first, case) {
                (true, _) | (_, "restart") => "1.",
                (_, "skip") => "3.",
                _ => "2.",
            };
            let list = d.elem(None, "L");
            let item = d.elem(Some(list), "LI");
            let label = d.elem(Some(item), "Lbl");
            let body = d.elem(Some(item), "LBody");
            d.text(label, page, if rtl { 250.0 } else { 72.0 }, y, 12.0, text);
            let x = if !first && case == "different indent" {
                140.0
            } else {
                110.0
            };
            // The test font advances 7.2 points per character. Align the right edges in RTL.
            let x = if rtl { x + 5.0 * 7.2 } else { x };
            d.text(
                body,
                page,
                x,
                y,
                12.0,
                if rtl { "Item" } else { "Item text" },
            );
            if first {
                if case == "next page" {
                    page = d.add_page();
                }
                let p = d.elem(None, if case == "heading" { "H2" } else { "P" });
                if rtl {
                    d.set(
                        p,
                        "A",
                        dictionary! { "O" => "Layout", "WritingMode" => "RlTb" },
                    );
                }
                let x = match case {
                    "margin" => 72.0,
                    "wrong edge" => 146.0,
                    _ => 110.0,
                };
                let y = if case == "far below" { 585.0 } else { 602.0 };
                let text = if case == "numbered paragraph" {
                    "2. A step"
                } else {
                    "More text"
                };
                d.text(p, page, x, y, 12.0, text);
                if case == "two paragraphs" {
                    d.para(None, page, 585.0, "Another paragraph.");
                }
            }
        }
        let report = Scanner::scan_bytes(&d.finish(), case, None).unwrap();
        assert_eq!(
            report
                .issues
                .iter()
                .any(|i| i.id == "list-tagging/continuation"),
            expected,
            "{case}"
        );
    }
}

/// The row that differs is the one that is unlike most others, not every row unlike the first.
#[test]
fn irregular_rows_are_told_by_the_width_that_most_rows_have() {
    for (name, expected) in [
        ("struct-table-title-row", "Spans 1 column instead of 3"),
        ("struct-table-irregular", "Spans 1 column instead of 2"),
    ] {
        let report = Scanner::scan_bytes(&build(name), name, None).expect("scan");
        let issue = |i: &&pave_core::models::IssueGroup| i.id == "table-shape/irregular-row";
        let issue = report.issues.iter().find(issue).expect(name);
        assert_eq!(issue.occurrence_count, 1, "{name}");
        let found = issue.occurrences[0].context.as_deref();
        assert_eq!(found, Some(expected), "{name}");
    }
    assert_eq!(
        contexts(
            "table-shape/missing-row-span",
            "struct-table-missing-row-span"
        ),
        [(
            1,
            "Cell visually covers 2 rows above empty placeholder cell(s) without /RowSpan"
                .to_string()
        )]
    );
    assert_eq!(
        findings_of("table-shape", "struct-table-missing-row-span-controls"),
        []
    );
    assert_eq!(
        contexts("table-shape/split-rows", "struct-table-split-rows"),
        [(
            1,
            "3 rows continue mid-sentence text from the row above as separate table rows"
                .to_string()
        )]
    );
    assert_eq!(
        findings_of("table-shape", "struct-table-split-rows-controls"),
        []
    );
    assert_eq!(
        contexts("header-cells/outside-table", "struct-table-headers-outside"),
        [(
            1,
            "3 paragraphs directly above the table align over blank TH cells as column headers"
                .to_string()
        )]
    );
    assert_eq!(
        findings_of("header-cells", "struct-table-headers-outside-controls"),
        []
    );
    assert_eq!(
        contexts("header-cells/group-row", "struct-table-group-row-td"),
        [
            (
                1,
                "Bold cell \"Standard\" spans all 4 columns above regular data rows".to_string()
            ),
            (
                1,
                "Bold cell \"Package\" spans all 4 columns above regular data rows".to_string()
            ),
        ]
    );
    assert_eq!(
        findings_of(
            "header-cells/group-row",
            "struct-table-group-row-td-controls"
        ),
        []
    );
    assert_eq!(
        contexts("header-cells/row-column", "struct-table-row-header-column"),
        [(
            1,
            "4 bold label cells in column 1 (starting with \"Organization Name:\") are tagged as TD instead of TH"
                .to_string()
        )]
    );
    assert_eq!(
        findings_of(
            "header-cells/row-column",
            "struct-table-row-header-column-controls"
        ),
        []
    );
}

/// The parts of tables, rubies and warichus are judged by ISO 32000-1, Tables 337 and 338. A part
/// that is in its place is not reported because of another one that is not.
#[test]
fn parts_of_tables_and_rubies_have_their_places() {
    let cases: [(&str, &[(&str, usize)]); 9] = [
        ("tags-ruby-warichu", &[]),
        ("tags-tbody-first", &[]),
        ("tags-table-in-nonstruct", &[]),
        ("tags-table-direct-text", &[("content-placement", 1)]),
        ("tags-in-table", &[("nesting-L", 1), ("nesting-P", 1)]),
        (
            "tags-tbody-after-tr",
            &[("nesting-TBody", 1), ("nesting-TR", 1)],
        ),
        (
            "tags-ruby-warichu-wrong",
            &[
                ("nesting-RB", 2),
                ("nesting-RP", 1),
                ("nesting-RT", 2),
                ("nesting-WT", 1),
            ],
        ),
        (
            "tags-thead-twice",
            &[
                ("nesting-TBody", 1),
                ("nesting-TFoot", 1),
                ("nesting-THead", 2),
            ],
        ),
        (
            "tags-table-parts-outside",
            &[
                ("nesting-TBody", 1),
                ("nesting-TFoot", 1),
                ("nesting-TH", 1),
                ("nesting-THead", 1),
                ("nesting-TOCI", 1),
                ("nesting-TR", 1),
            ],
        ),
    ];
    for (name, expected) in cases {
        let report = Scanner::scan_bytes(&build(name), name, None).expect("scan");
        let mut found: Vec<(String, usize)> = report
            .issues
            .iter()
            .filter_map(|i| {
                Some((
                    i.id.strip_suffix("/not-allowed")?.to_string(),
                    i.occurrence_count,
                ))
            })
            .collect();
        found.sort();
        let expected: Vec<_> = expected
            .iter()
            .map(|(id, n)| (id.to_string(), *n))
            .collect();
        assert_eq!(found, expected, "{name}");
    }
}

/// A program may only be of the format that its key and `/Subtype` say (ISO 32000-1, Table 126).
#[test]
fn a_font_program_is_of_the_format_that_the_file_says() {
    let failed = failures("font-program-other-format", "pdfua");
    assert_eq!(failed, ["font-program/other-format"]);
}

/// An entry too many in `/CIDSet` is only a warning, because the standard does not forbid it. A font
/// program that cannot be read was not checked.
#[test]
fn doubtful_font_programs_do_not_fail() {
    for (name, id, status) in [
        ("font-cidset-extra", "font-subset/cidset-extra", "warning"),
        (
            "font-program-damaged",
            "font-program/not-checked",
            "not-checked",
        ),
    ] {
        let report = Scanner::scan_bytes(&build(name), name, None).expect("scan");
        let issue = report.issues.iter().find(|i| i.id == id);
        assert_eq!(issue.expect(name).status, status, "{name}");
        assert_eq!(report.results.pdfua.status, status, "{name}");
        assert_eq!(failures(name, "pdfua"), Vec::<String>::new(), "{name}");
    }
}

/// A finding names the font and the character codes.
#[test]
fn font_findings_say_what_is_wrong() {
    for (name, id, context) in [
        (
            "font-widths-differ",
            "font-widths/mismatch",
            "Font PAVEAA+PaveLetters: character code 65 is 550 wide in the font dictionary and 500 in the font program",
        ),
        (
            "font-widths-default",
            "font-widths/mismatch",
            "Font PAVEAA+PaveLetters: character code 34 is 600 wide in the font dictionary and 500 in the font program, and 1 more differ",
        ),
        (
            "font-glyph-missing",
            "font-glyphs/missing",
            "Font PAVEAA+PaveLetters: character code 300",
        ),
        (
            "font-cidset-incomplete",
            "font-subset/cidset-incomplete",
            "Font PAVEAA+PaveLetters: CID 35",
        ),
    ] {
        let report = Scanner::scan_bytes(&build(name), name, None).expect("scan");
        let issue = report.issues.iter().find(|i| i.id == id).expect(name);
        let found = issue.occurrences[0].context.as_deref();
        assert_eq!(found, Some(context), "{name}");
    }
}

/// A span is a number from the file, so the cost of a table must not depend on its size.
#[test]
fn table_spans_do_not_drive_memory_or_time() {
    for name in ["struct-table-rowspan-huge", "struct-table-spans-overflow"] {
        let report = Scanner::scan_bytes(&build(name), name, None).expect("scan");
        let shape: Vec<&str> = report
            .issues
            .iter()
            .filter(|i| i.id.starts_with("table-shape/"))
            .map(|i| i.status.as_str())
            .collect();
        assert_eq!(shape, ["warning"], "{name}");
    }
}

/// A few objects that list the next one twice give a number of paths that nobody can follow.
#[test]
fn doubled_references_do_not_cause_a_hang() {
    for name in [
        "doubled-parent-tree",
        "doubled-detached-elements",
        "doubled-type3-fonts",
    ] {
        let (done, wait) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            let report = Scanner::scan_bytes(&build(name), name, None).expect("scan");
            let _ = done.send(report.scan.engine_completed);
        });
        let completed = wait.recv_timeout(std::time::Duration::from_secs(30));
        assert_eq!(completed, Ok(true), "{name}");
    }
}

/// No number in a file may cause a panic or a hang. Debug builds also check for overflow. The
/// `hostile_numbers` example runs many more cases, each under a memory limit.
#[test]
fn extreme_numbers_never_cause_a_panic_or_a_hang() {
    let mut count = 0;
    let mut problems = Vec::new();
    fixture_suite::hostile::cases(false, &mut |name, build| {
        count += 1;
        let bytes = build();
        let began = std::time::Instant::now();
        let result = std::panic::catch_unwind(|| Scanner::scan_bytes(&bytes, "case.pdf", None));
        if result.is_err() || began.elapsed().as_secs() >= 10 {
            problems.push(name);
        }
    });
    assert!(count > 3000, "only {count} cases");
    assert!(problems.is_empty(), "{problems:#?}");
}

/// A long chain in `/RoleMap` costs one walk, not one for each of its names.
#[test]
fn long_role_maps_do_not_drive_time() {
    let mut d = fixture_suite::builder::Doc::new();
    for i in 0..40_000 {
        let (from, to) = (format!("A{i}"), format!("A{}", (i + 1) % 40_000));
        d.role_map.set(from, fixture_suite::builder::name(&to));
    }
    let p = d.elem(None, "A0");
    d.text(p, 0, 72.0, 700.0, 12.0, "Text");
    let began = std::time::Instant::now();
    let report = Scanner::scan_bytes(&d.finish(), "roles.pdf", None).expect("scan");
    assert!(began.elapsed().as_secs() < 10, "{:?}", began.elapsed());
    let circular = report
        .issues
        .iter()
        .find(|i| i.id == "role-map-cycle/circular");
    assert!(circular.is_some());
}

/// Adds a chain of `count` forms, each drawing the next, and draws the first on page 0. The last
/// one draws the form at `back_to`, if given.
fn draw_form_chain(d: &mut fixture_suite::builder::Doc, count: usize, back_to: Option<usize>) {
    draw_forms(d, count, back_to, b"/Fm0 Do")
}

/// Like the chain, but each form draws the next one twice: `2^count` drawings.
fn draw_form_tree(d: &mut fixture_suite::builder::Doc, count: usize) {
    draw_forms(d, count, None, b"/Fm0 Do /Fm0 Do")
}

fn draw_forms(
    d: &mut fixture_suite::builder::Doc,
    count: usize,
    back_to: Option<usize>,
    draw_next: &[u8],
) {
    use lopdf::{dictionary, Object};
    let forms: Vec<_> = (0..count).map(|_| d.d.new_object_id()).collect();
    for (i, id) in forms.iter().enumerate() {
        let next = forms.get(i + 1).or(back_to.map(|b| &forms[b]));
        let mut dict = dictionary! {
            "Type" => "XObject",
            "Subtype" => "Form",
            "BBox" => vec![0.into(), 0.into(), 300.into(), 300.into()],
        };
        let body: &[u8] = match next {
            Some(next) => {
                let forms = dictionary! { "Fm0" => Object::Reference(*next) };
                dict.set("Resources", dictionary! { "XObject" => forms });
                draw_next
            }
            None => b"0 0 10 10 re f",
        };
        d.d.objects
            .insert(*id, lopdf::Stream::new(dict, body.to_vec()).into());
    }
    d.resources[0].set(
        "XObject",
        dictionary! { "Fm0" => Object::Reference(forms[0]) },
    );
    d.contents[0].extend_from_slice(b"\n/Artifact BMC q /Fm0 Do Q EMC");
}

/// A page whose analysis stops early was not checked, so it must not count as conforming.
#[test]
fn a_page_that_cannot_be_checked_does_not_pass() {
    type Change = fn(&mut fixture_suite::builder::Doc);
    let cases: [(&str, &str, Change); 9] = [
        ("deep forms", "Form nesting limit", |d| {
            draw_form_chain(d, 80, None)
        }),
        ("cyclic form", "cyclic Form XObject", |d| {
            draw_form_chain(d, 2, Some(0))
        }),
        ("deep q", "graphics state nesting limit", |d| {
            d.contents[0].extend_from_slice(&b"\nq".repeat(5_000))
        }),
        ("deep BMC", "marked content nesting limit", |d| {
            d.contents[0].extend_from_slice(&b"\n/Artifact BMC".repeat(5_000))
        }),
        ("forms drawn twice each", "page content limit", |d| {
            draw_form_tree(d, 40)
        }),
        ("many marks", "page record limit", |d| {
            d.contents[0].extend_from_slice(&b"\n/Artifact BMC EMC".repeat(300_000));
        }),
        ("a string of 5 MB", "page content limit", |d| {
            d.contents[0].extend_from_slice(b"\nBT /F0 9 Tf (");
            d.contents[0].extend_from_slice(&b"a".repeat(5_000_000));
            d.contents[0].extend_from_slice(b") Tj ET");
        }),
        ("many strings", "page content limit", |d| {
            d.contents[0].extend_from_slice(b"\nBT /F0 9 Tf [");
            d.contents[0].extend_from_slice(&b"(a)".repeat(900_000));
            d.contents[0].extend_from_slice(b"] TJ ET");
        }),
        ("a path of many curves", "page content limit", |d| {
            d.contents[0].extend_from_slice(b"\n0 0 m");
            d.contents[0].extend_from_slice(&b"\n1 2 3 4 5 6 c".repeat(500_000));
            d.contents[0].extend_from_slice(b"\nS");
        }),
    ];
    let mut silent = Vec::new();
    for (name, reason, change) in cases {
        let mut d = fixture_suite::builder::Doc::new();
        d.para(None, 0, 700.0, "Text");
        change(&mut d);
        // Without optimisation, 64 nested forms need more than the 2 MB of a test thread.
        let bytes = d.finish();
        let report = std::thread::Builder::new()
            .stack_size(16 << 20)
            .spawn(move || Scanner::scan_bytes(&bytes, "page.pdf", None).expect("scan"))
            .expect("thread")
            .join()
            .expect("no panic");
        let results = &report.results;
        let quality = results.quality.as_ref().expect("quality");
        let unknown = [&results.pdfua, &results.wcag, quality]
            .iter()
            .all(|r| r.status == "not-checked" && r.counts.not_checked == 1);
        let caption = format!("Page content could not be fully checked: {reason}");
        let named = report.scan.errors == [format!("Page 1: {caption}")];
        if !unknown || report.scan.engine_completed || !named {
            silent.push((name, report.scan, report.issues));
        }
    }
    assert!(silent.is_empty(), "{silent:#?}");
}

/// Content that was not read is unknown, not absent: apart from saying so, the report of a file
/// with unreadable pages holds no finding that the readable file lacks.
#[test]
fn an_unchecked_page_adds_no_other_finding() {
    let mut extra = Vec::new();
    // Past a limit, a syntax error, and an operator that fails: what surrounds them, up to all of
    // the page, is unknown. (The string would end at an unbalanced `)`, so no fixture has one.)
    let faults: [(&str, Vec<u8>); 3] = [
        ("limit", b"\nq".repeat(5_000)),
        ("syntax", b"\n(open".to_vec()),
        ("operator", b"\n/NoSuchObject Do\n".to_vec()),
    ];
    let all: Vec<_> = fixture_suite::all()
        .into_iter()
        .map(|f| (f.name, (f.build)()))
        .collect();
    for ((fault, content), first) in faults.iter().flat_map(|f| [(f, false), (f, true)]) {
        for (name, bytes) in &all {
            let Some(broken) = with_content(bytes, content, first) else {
                continue;
            };
            let scan = |bytes: &[u8]| Scanner::scan_bytes(bytes, "f.pdf", None);
            let (Ok(before), Ok(after)) = (scan(bytes), scan(&broken)) else {
                continue;
            };
            for issue in &after.issues {
                let known = before.issues.iter().any(|i| i.id == issue.id);
                let own = ["page-content/not-checked", "file-syntax/content-stream"];
                if !known && !own.contains(&issue.id.as_str()) {
                    let place = if first { "first" } else { "last" };
                    extra.push(format!(
                        "{fault} {place}, {name}: {} ({})",
                        issue.id, issue.caption
                    ));
                }
            }
        }
    }
    assert!(extra.is_empty(), "{}", extra.join("\n"));
}

/// `pdf` with one more content stream on every page, before or after the others.
fn with_content(pdf: &[u8], content: &[u8], first: bool) -> Option<Vec<u8>> {
    let mut doc = lopdf::Document::load_mem(pdf).ok()?;
    let stream = lopdf::Stream::new(lopdf::Dictionary::new(), content.to_vec());
    let id = doc.add_object(stream);
    for page in doc.get_pages().into_values() {
        let page = doc.get_dictionary_mut(page).ok()?;
        let mut contents = match page.get(b"Contents") {
            Ok(lopdf::Object::Array(items)) => items.clone(),
            Ok(one) => vec![one.clone()],
            Err(_) => Vec::new(),
        };
        contents.insert(if first { 0 } else { contents.len() }, id.into());
        page.set("Contents", contents);
    }
    let mut out = Vec::new();
    doc.save_to(&mut out).ok()?;
    Some(out)
}

/// Compressed data of which the second half is missing is reported where it matters: a page is not
/// fully checked, and a font program is not compared with its font.
#[test]
fn data_that_ends_early_is_reported() {
    use lopdf::Object;
    let cut = |pdf: &[u8], is_wanted: fn(&lopdf::Document, lopdf::ObjectId) -> bool| {
        let mut doc = lopdf::Document::load_mem(pdf).expect("fixture");
        let mut ids: Vec<_> = doc.objects.keys().copied().collect();
        ids.retain(|&id| is_wanted(&doc, id));
        assert!(!ids.is_empty());
        for id in ids {
            if let Some(Object::Stream(stream)) = doc.objects.get_mut(&id) {
                let data = stream.get_plain_content().expect("fixture");
                let mut data = fixture_suite::cases::deflate(&data);
                data.truncate(data.len() / 2);
                stream.dict.set("Filter", "FlateDecode");
                stream.set_content(data);
            }
        }
        let mut out = Vec::new();
        doc.save_to(&mut out).expect("memory");
        let report = Scanner::scan_bytes(&out, "cut.pdf", None).expect("scan");
        (report.scan.engine_completed, report.issues)
    };
    let sound = fixture_suite::cases::basic().finish();
    let (complete, issues) = cut(&sound, |doc, id| {
        let page = doc.get_pages()[&1];
        doc.get_page_contents(page).contains(&id)
    });
    assert!(!complete);
    assert!(issues.iter().any(|i| i.id == "page-content/not-checked"));
    let (_, issues) = cut(&sound, |doc, id| {
        let dict = doc.get_object(id).and_then(Object::as_stream);
        dict.is_ok_and(|stream| stream.dict.get(b"Length1").is_ok())
    });
    let ids: Vec<_> = issues.iter().map(|i| i.id.as_str()).collect();
    let about_fonts = ids.iter().filter(|id| id.starts_with("font-"));
    assert_eq!(
        about_fonts.collect::<Vec<_>>(),
        [&"font-program/not-checked"]
    );
}

/// Content that cannot be decoded is named as such. Its raw bytes are not content, so they cause no
/// findings of their own.
#[test]
fn content_that_cannot_be_decoded_is_reported_and_not_guessed() {
    use lopdf::{dictionary, Object};
    let text = b"BT /F1 12 Tf 72 500 Td (Untagged text) Tj ET 72 300 m 200 400 l S";
    let wide = dictionary! { "Predictor" => 12, "Columns" => 99999 };
    let packed = fixture_suite::cases::deflate(text);
    let flate = || Object::from("FlateDecode");
    let cases: [(&str, Object, Vec<u8>, &str); 7] = [
        (
            "unknown filter",
            "NoSuchDecode".into(),
            packed.clone(),
            "NoSuchDecode",
        ),
        (
            "image filter",
            "JBIG2Decode".into(),
            packed.clone(),
            "JBIG2Decode",
        ),
        (
            "no hexadecimal digits",
            "ASCIIHexDecode".into(),
            b"zz qq>".to_vec(),
            "hexadecimal",
        ),
        (
            "no base-85 digits",
            "ASCII85Decode".into(),
            b"zz{}|~>".to_vec(),
            "damaged",
        ),
        ("no compressed data", flate(), text.repeat(4), "damaged"),
        ("wrong predictor", flate(), packed.clone(), "predictor"),
        (
            "run that is cut",
            "RunLengthDecode".into(),
            b"\x7fBT ET".to_vec(),
            "damaged",
        ),
    ];
    for (name, filter, data, reason) in cases {
        for in_form in [false, true] {
            let mut d = fixture_suite::cases::basic();
            let mut entries = dictionary! { "Filter" => filter.clone() };
            if name == "wrong predictor" {
                entries.set("DecodeParms", wide.clone());
            }
            let data = data.clone();
            if in_form {
                fixture_suite::cases::draw_form(&mut d, entries, data);
            } else {
                d.patches.push(Box::new(move |doc| {
                    let page = doc.get_pages()[&1];
                    let id = doc.get_page_contents(page)[0];
                    *doc.get_object_mut(id).unwrap() = lopdf::Stream::new(entries, data).into();
                }));
            }
            let report = Scanner::scan_bytes(&d.finish(), "case.pdf", None).expect("scan");
            let name = format!("{name}, in a form: {in_form}");
            assert!(!report.scan.engine_completed, "{name}");
            let errors = report.scan.errors.join("; ");
            assert!(errors.contains(reason), "{name}: {errors}");
            for issue in &report.issues {
                assert!(
                    !issue.id.starts_with("content-tagging/"),
                    "{name}: {}",
                    issue.id
                );
                assert!(
                    !issue.caption.contains("syntax error"),
                    "{name}: {}",
                    issue.caption
                );
            }
        }
    }
}

/// A stream is read to its end even if its length is wrong, and the report says that it is.
#[test]
fn a_wrong_stream_length_is_reported() {
    let name = "stream-length-wrong";
    let report = Scanner::scan_bytes(&build(name), name, None).expect("scan");
    assert!(report.scan.engine_completed);
    let found = |id: &str| report.issues.iter().find(|i| i.id == id).expect(id);
    assert_eq!(found("content-tagging/untagged-text").occurrence_count, 1);
    let issue = found("file-syntax/stream-length");
    let context = issue.occurrences[0].context.as_deref();
    assert_eq!((issue.occurrence_count, context), (1, Some("Object 10 0")));

    // Blank lines after the data that the length counts are no fault.
    let mut d = fixture_suite::cases::basic();
    d.draw(0, "BT /F1 12 Tf 72 560 Td (Untagged) Tj ET\n\n\n");
    let pdf = fixture_suite::builder::with_shorter_length(d.finish(), "Untagged", 2);
    let report = Scanner::scan_bytes(&pdf, name, None).expect("scan");
    let ids: Vec<_> = report.issues.iter().map(|i| i.id.as_str()).collect();
    assert_eq!(ids, ["content-tagging/untagged-text"]);
}

#[test]
fn sparse_artifact_warns_only_for_the_sentence_below_the_title() {
    use fixture_suite::cases::sparse_notice;

    for case in ["notice", "instructions", "long title"] {
        let report = Scanner::scan_bytes(&sparse_notice(case), case, None).unwrap();
        let group = report
            .issues
            .iter()
            .find(|issue| issue.id == "artifact-text/only-sentence")
            .expect(case);
        assert_eq!(group.standards, ["quality"]);
        assert_eq!(group.status, "warning");
        assert_eq!(group.occurrence_count, 1);
        let place = &group.occurrences[0];
        assert_eq!(place.page_number, Some(1));
        let left = if case == "long title" { 124.0 } else { 84.0 };
        assert!(place
            .bounds
            .is_some_and(|b| b.left == left && b.bottom > 690.0));
        assert!(!report
            .issues
            .iter()
            .any(|issue| issue.id == "artifact-text/in-body"));
    }

    let mut alerts = Vec::new();
    for case in [
        "watermark",
        "background",
        "header",
        "decoration",
        "stamp",
        "slide",
        "hidden",
        "offset",
        "prose",
        "repeated",
        "replacement",
        "clipped",
        "white",
        "echo",
        "empty span",
        "described figure",
        "truncated",
        "blend",
    ] {
        let report = Scanner::scan_bytes(&sparse_notice(case), case, None).unwrap();
        if report
            .issues
            .iter()
            .any(|issue| issue.id.starts_with("artifact-text/"))
        {
            alerts.push(case);
        }
    }
    assert!(alerts.is_empty(), "unexpected warnings for {alerts:?}");
}

#[test]
fn top_margin_artifact_warns_only_for_sole_hidden_title() {
    use fixture_suite::cases::header_title_case;

    let report = Scanner::scan_bytes(&header_title_case("title"), "title", None).unwrap();
    let group = report
        .issues
        .iter()
        .find(|issue| issue.id == "artifact-text/header-title")
        .expect("title");
    assert_eq!(group.standards, ["quality"]);
    assert_eq!(group.status, "warning");
    assert_eq!(group.occurrence_count, 1);
    assert_eq!(group.occurrences[0].page_number, Some(1));
    assert_eq!(
        group.occurrences[0].context.as_deref(),
        Some("\"Annual Leadership Competency Model\"")
    );

    let mut alerts = Vec::new();
    for case in [
        "with-h1",
        "with-larger-p-title",
        "repeated-in-body",
        "watermark",
        "same-size",
    ] {
        let report = Scanner::scan_bytes(&header_title_case(case), case, None).unwrap();
        if report
            .issues
            .iter()
            .any(|issue| issue.id == "artifact-text/header-title")
        {
            alerts.push(case);
        }
    }
    assert!(alerts.is_empty(), "unexpected warnings for {alerts:?}");
}

/// Text in the margins and text that pages repeat belongs to the design of the pages.
#[test]
fn body_text_as_an_artifact_is_told_from_page_design() {
    for (name, expected) in [
        ("content-artifact-page-design", 0),
        ("content-artifact-text-each-page", 3),
        ("content-artifact-text-body", 1),
        ("content-artifact-logo-glyphs", 1),
    ] {
        let report = Scanner::scan_bytes(&build(name), name, None).expect("scan");
        let found = report.issues.iter();
        let found = found.filter(|i| i.id == "artifact-text/in-body");
        let count: usize = found.map(|i| i.occurrence_count).sum();
        assert_eq!(count, expected, "{name}");
    }
}

/// Programs paint a word in several strings, down to one for each letter. The places of a finding are
/// the lines of the text, also on a page with so much content that others would share the work.
#[test]
fn text_on_one_line_is_one_place() {
    let found = |id: &str, content: &str| {
        let mut d = fixture_suite::builder::Doc::new();
        d.meta.lang = None;
        let element = d.elem(None, "Span");
        d.set(element, "Lang", fixture_suite::builder::text_string("en"));
        let mcid = d.mcid(element, 0);
        d.draw(
            0,
            &content.replace("NAMED", &format!("/Span <</MCID {mcid}>> BDC")),
        );
        let report = Scanner::scan_bytes(&d.finish(), "lines.pdf", None).expect("scan");
        let issue = report.issues.into_iter().find(|issue| issue.id == id);
        let issue = issue.expect(id);
        assert_eq!(issue.occurrence_count, issue.occurrences.len());
        let texts = issue.occurrences.into_iter().map(|place| place.context);
        texts.map(Option::unwrap_or_default).collect::<Vec<_>>()
    };
    // The letters of the font are 6 wide in this size.
    let letters = |text: &str, x: i64, y: i64| -> String {
        let letters = text.chars().zip(0..);
        let letters = letters.filter(|(c, _)| *c != ' ');
        let shown =
            letters.map(|(c, i)| format!("BT /F1 12 Tf {} {y} Td ({c}) Tj ET\n", x + 6 * i));
        shown.collect()
    };
    let lines = |y: i64| {
        let first = letters("First line", 72, y + 20);
        // The third one is in a column beside the second one.
        first + &letters("second", 72, y) + &letters("Third", 300, y)
    };
    let expected = ["\"First line\"", "\"second\"", "\"Third\""];
    // What is painted between two pieces and has no fault keeps them apart.
    let one = letters("one", 72, 540);
    let around = [
        &*one,
        "NAMED\n",
        &letters("i", 90, 540),
        "EMC\n",
        &letters("two", 96, 540),
    ];
    let content = lines(580) + &around.concat();
    for id in [
        "content-tagging/untagged-text",
        "text-language/undetermined",
    ] {
        let expected = [&expected[..], &["\"one\"", "\"two\""]].concat();
        assert_eq!(found(id, &content), expected);
    }
    let artifact = format!("/Artifact BMC\n{}EMC", lines(580));
    assert_eq!(found("artifact-text/in-body", &artifact), expected);

    let many = "0 0 1 1 re f ".repeat(40_000);
    let content = [&many, &*lines(580), &many, &*lines(480), &many].concat();
    let texts = found("content-tagging/untagged-text", &content);
    assert_eq!(texts, [expected, expected].concat());
}

/// One fault on a page must not hide what follows it.
#[test]
fn content_after_a_fault_is_still_checked() {
    use lopdf::{dictionary, Object};
    type Change = fn(&mut fixture_suite::builder::Doc);
    let cases: [(&str, Change); 6] = [
        ("no such XObject", |d| {
            d.contents[0].extend_from_slice(b"\n/NoSuchObject Do")
        }),
        ("XObject that is missing", |d| {
            let missing = d.d.new_object_id();
            d.resources[0].set(
                "XObject",
                dictionary! { "Fm0" => Object::Reference(missing) },
            );
            d.contents[0].extend_from_slice(b"\n/Fm0 Do")
        }),
        ("form with a syntax error", |d| {
            let form = d.d.add_object(lopdf::Stream::new(
                dictionary! {
                    "Type" => "XObject",
                    "Subtype" => "Form",
                    "BBox" => vec![0.into(), 0.into(), 9.into(), 9.into()],
                },
                b"0 0 9 9 re (open".to_vec(),
            ));
            d.resources[0].set("XObject", dictionary! { "Fm0" => Object::Reference(form) });
            d.contents[0].extend_from_slice(b"\n/Artifact BMC /Fm0 Do EMC")
        }),
        ("font that is missing", |d| {
            let missing = d.d.new_object_id();
            d.add_font(0, "F9", missing);
            d.contents[0].extend_from_slice(b"\n/Artifact BMC BT /F9 12 Tf (x) Tj ET EMC")
        }),
        ("cyclic form", |d| draw_form_chain(d, 2, Some(0))),
        ("tag that is no name", |d| {
            d.contents[0].extend_from_slice(b"\n(Artifact) BMC EMC")
        }),
    ];
    let mut hidden = Vec::new();
    for (name, change) in cases {
        let mut d = fixture_suite::builder::Doc::new();
        d.para(None, 0, 700.0, "Text");
        change(&mut d);
        d.contents[0].extend_from_slice(b"\nBT /F1 12 Tf 72 500 Td (Untagged) Tj ET");
        let report = Scanner::scan_bytes(&d.finish(), "page.pdf", None).expect("scan");
        let found = |id: &str| report.issues.iter().any(|i| i.id == id);
        let named = found("page-content/not-checked") || found("file-syntax/content-stream");
        if !found("content-tagging/untagged-text") || !named {
            let ids: Vec<_> = report.issues.iter().map(|i| (&i.id, &i.caption)).collect();
            hidden.push(format!("{name}: {:?} {ids:?}", report.scan.errors));
        }
    }
    assert!(hidden.is_empty(), "{}", hidden.join("\n"));
}

/// An element is blank if nothing in it can be read, on any page. Empty table cells are
/// ordinary, and what is in a blank element is not reported again.
#[test]
fn blank_elements_are_told_from_empty_cells_and_continued_text() {
    for (name, expected) in [
        ("struct-blank-start", vec![]),
        ("struct-blank-cells", vec![None]),
        (
            "struct-blank-quote",
            vec![None, Some("Structure element Document/BlockQuote[2]/P[2]")],
        ),
        ("struct-empty-p", vec![None]),
        ("struct-blank-white-fill", vec![None]),
        ("struct-blank-white-fill-controls", vec![]),
    ] {
        let report = Scanner::scan_bytes(&build(name), name, None).expect("scan");
        let found = report.issues.iter();
        let found = found.filter(|i| i.id.starts_with("blank-element/"));
        let found: Vec<_> = found.flat_map(|i| &i.occurrences).collect();
        let contexts: Vec<_> = found.iter().map(|o| o.context.as_deref()).collect();
        assert_eq!(contexts, expected, "{name}");
    }
}

/// ISO 32000-1, Table 323: `/P` is the one immediate parent of a structure element.
#[test]
fn an_element_has_one_place_in_the_structure_tree() {
    let captions = |change: fn(&mut fixture_suite::builder::Doc)| -> Vec<(String, usize)> {
        let mut d = fixture_suite::builder::Doc::new();
        d.para(None, 0, 700.0, "Text");
        change(&mut d);
        let report = Scanner::scan_bytes(&d.finish(), "tree.pdf", None).expect("scan");
        let own = |i: &&pave_core::models::IssueGroup| i.id.starts_with("file-syntax/structure-");
        report
            .issues
            .iter()
            .filter(own)
            .map(|i| (i.id.clone(), i.occurrence_count))
            .collect()
    };
    assert_eq!(captions(|_| ()), []);
    let twice = captions(|d| {
        let (one, two) = (d.elem(None, "Sect"), d.elem(None, "Sect"));
        let shared = d.para(Some(one), 0, 600.0, "Shared");
        d.kids.entry(two).or_default().push(shared.into());
    });
    assert_eq!(twice, [("file-syntax/structure-parents".to_string(), 1)]);
    let itself = captions(|d| {
        let outer = d.elem(None, "Sect");
        let inner = d.elem(Some(outer), "Sect");
        d.para(Some(inner), 0, 600.0, "Inner");
        d.kids.entry(inner).or_default().push(outer.into());
    });
    assert_eq!(itself, [("file-syntax/structure-loop".to_string(), 1)]);
}

/// Elements that each list the next one twice describe `2^40` places in 40 objects.
#[test]
fn shared_elements_do_not_drive_time() {
    let mut d = fixture_suite::builder::Doc::new();
    let mut last = d.elem(None, "Div");
    for _ in 0..40 {
        let next = d.elem(Some(last), "Div");
        d.kids.entry(last).or_default().push(next.into());
        last = next;
    }
    d.para(Some(last), 0, 700.0, "Text");
    let began = std::time::Instant::now();
    let report = Scanner::scan_bytes(&d.finish(), "shared.pdf", None).expect("scan");
    assert!(began.elapsed().as_secs() < 5, "{:?}", began.elapsed());
    let shared = report
        .issues
        .iter()
        .find(|i| i.id == "file-syntax/structure-parents");
    assert_eq!(shared.map(|i| i.occurrence_count), Some(40));
}

/// Some producers list a merged cell once for each column it covers. That is one defect, not a
/// table of uneven rows.
#[test]
fn a_cell_listed_twice_covers_two_columns() {
    let mut d = fixture_suite::builder::Doc::new();
    let table = d.elem(None, "Table");
    for (y, texts) in [(700.0, &["a", "b"][..]), (680.0, &["merged"][..])] {
        let row = d.elem(Some(table), "TR");
        for (text, x) in texts.iter().zip([72.0, 200.0]) {
            let cell = d.elem(Some(row), "TD");
            d.text(cell, 0, x, y, 12.0, text);
            if texts.len() == 1 {
                d.kids.entry(row).or_default().push(cell.into());
            }
        }
    }
    let report = Scanner::scan_bytes(&d.finish(), "merged.pdf", None).expect("scan");
    let ids: Vec<&str> = report.issues.iter().map(|i| i.id.as_str()).collect();
    assert!(ids.contains(&"file-syntax/structure-parents"), "{ids:?}");
    assert!(!ids.contains(&"table-shape/irregular-row"), "{ids:?}");
}

/// The marks around content cost no more than each of them read once.
#[test]
fn marks_around_content_do_not_drive_time() {
    let inside = |mark: &str, content: &str| {
        let mut d = fixture_suite::builder::Doc::new();
        d.para(None, 0, 700.0, "Text");
        let (open, close) = (format!("{mark} ").repeat(4_000), "EMC ".repeat(4_000));
        d.draw(0, &format!("{open}{}{close}", content.repeat(100_000)));
        d.finish()
    };
    let cases = [
        ("marks", inside("/Artifact BMC", "/Artifact BMC EMC ")),
        ("shapes", inside("/Artifact BMC", "0 0 9 9 re f ")),
        ("texts", inside("/Artifact <</Alt (x)>> BDC", "")),
    ];
    let slow = slow_scans(cases.into_iter(), &[]);
    assert!(slow.is_empty(), "{slow:?}");
}

/// Many elements that share one long value, or one parent, cost no more than each of them read
/// once: the work must not grow with the product of the two.
#[test]
fn shared_values_do_not_drive_time() {
    use fixture_suite::builder::{text_string, Doc};
    use lopdf::{dictionary, Object};
    const ELEMENTS: usize = 10_000;
    fn many(d: &mut Doc, parent: lopdf::ObjectId, tag: &str, key: &str, value: &Object) {
        for i in 0..ELEMENTS {
            let e = d.elem(Some(parent), tag);
            d.set(e, "ID", text_string(&format!("id{i}")));
            d.set(e, key, value.clone());
        }
    }
    let long = || text_string(&"a".repeat(2_000_000));
    let layout = || Object::from(dictionary! { "O" => "Layout", "Placement" => "Block" });
    type Change = Box<dyn Fn(&mut Doc)>;
    let shared = |tag: &'static str, key: &'static str, value: Object| -> Change {
        Box::new(move |d| {
            let id = d.d.add_object(value.clone());
            let parent = d.elem(None, "Sect");
            many(d, parent, tag, key, &id.into());
        })
    };
    let cases: Vec<(&str, Change)> = vec![
        ("Alt", shared("Figure", "Alt", long())),
        ("ID", shared("Note", "ID", long())),
        ("A", shared("Span", "A", vec![layout(); ELEMENTS].into())),
        (
            "Headers",
            Box::new(|d| {
                let ids: Vec<Object> = (0..ELEMENTS)
                    .map(|i| text_string(&format!("id{i}")))
                    .collect();
                let ids = d.d.add_object(ids);
                let table = d.elem(None, "Table");
                let row = d.elem(Some(table), "TR");
                let attributes = dictionary! { "O" => "Table", "Headers" => ids };
                many(d, row, "TH", "A", &attributes.clone().into());
                many(d, row, "TD", "A", &attributes.into());
            }),
        ),
        (
            "C",
            Box::new(|d| {
                let span = dictionary! { "O" => "Table", "ColSpan" => 1 };
                let span = Object::from(d.d.add_object(span));
                d.class_map.set("wide", vec![span; ELEMENTS]);
                let table = d.elem(None, "Table");
                let row = d.elem(Some(table), "TR");
                many(d, row, "TD", "C", &"wide".into());
            }),
        ),
        (
            "THead",
            Box::new(|d| {
                let table = d.elem(None, "Table");
                many(d, table, "THead", "T", &text_string("head"));
            }),
        ),
        (
            "Resources",
            Box::new(|d| {
                for _ in 0..ELEMENTS / 2 {
                    d.add_page();
                }
                d.patches.push(Box::new(|doc| {
                    let mut forms = lopdf::Dictionary::new();
                    for i in 0..ELEMENTS {
                        let form = dictionary! { "Type" => "XObject", "Subtype" => "Form",
                        "BBox" => vec![0.into(), 0.into(), 1.into(), 1.into()],
                        "StructParents" => 100_000 + i as i64, "Ref" => dictionary! {} };
                        let form = doc.add_object(lopdf::Stream::new(form, vec![]));
                        forms.set(format!("F{i}"), form);
                    }
                    let shared = doc.add_object(dictionary! { "XObject" => forms });
                    for page in doc.get_pages().into_values() {
                        doc.get_dictionary_mut(page)
                            .unwrap()
                            .set("Resources", shared);
                    }
                }));
            }),
        ),
        (
            "role map",
            Box::new(|d| {
                let sect = d.elem(None, "Sect");
                for i in 0..4 * ELEMENTS {
                    d.role_map
                        .set(format!("A{i}"), format!("A{}", i + 1).as_str());
                    d.elem(Some(sect), &format!("A{i}"));
                }
            }),
        ),
    ];
    let cases = cases.into_iter().map(|(name, change)| {
        let mut d = Doc::new();
        change(&mut d);
        (name, d.finish())
    });
    let slow = slow_scans(cases, &[]);
    assert!(slow.is_empty(), "{slow:?}");
}

/// The names of the documents that take too long, or that are read completely if and only if they
/// are in `beyond_limits`.
fn slow_scans<'a>(
    cases: impl Iterator<Item = (&'a str, Vec<u8>)>,
    beyond_limits: &[&str],
) -> Vec<&'a str> {
    let mut slow = Vec::new();
    for (name, pdf) in cases {
        let (tell, told) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            let report = Scanner::scan_bytes(&pdf, "shared.pdf", None).expect("scan");
            let _ = tell.send(report.scan.engine_completed);
        });
        let complete = !beyond_limits.contains(&name);
        if told.recv_timeout(std::time::Duration::from_secs(40)) != Ok(complete) {
            slow.push(name);
        }
    }
    slow
}

/// Fonts that share one long value cost no more than each of them read once, and a range of codes
/// no more than its few bytes.
#[test]
fn values_of_fonts_do_not_drive_time() {
    use fixture_suite::builder::{name, Doc};
    use lopdf::{dictionary, Dictionary, Object, ObjectId, Stream};
    const FONTS: usize = 3000;
    const ENTRIES: usize = 300_000;
    let cmap = |start: &str, entry: &str, end: &str| {
        let codespace = "1 begincodespacerange <0000><FFFF> endcodespacerange";
        let program = format!(
            "begincmap {codespace} 100 {start} {} {end}",
            entry.repeat(ENTRIES)
        );
        Object::from(Stream::new(
            dictionary! { "Type" => "CMap" },
            program.into_bytes(),
        ))
    };
    let number = |n: i64| Object::Integer(n);
    let shows = |d: &mut Doc, fonts: &[ObjectId], text: &str| {
        let p = d.elem(None, "P");
        let mcid = d.mcid(p, 0);
        let mut ops = format!("/P <</MCID {mcid}>> BDC BT 72 600 Td ");
        for (i, font) in fonts.iter().enumerate() {
            d.add_font(0, &format!("S{i}"), *font);
            ops += &format!("/S{i} 1 Tf {text} Tj ");
        }
        d.draw(0, &(ops + "ET EMC"));
    };
    // `count` copies of a font in which one entry is `value`, of its own or shared.
    let copies = |composite: bool, key: &str, value: Object, count: usize, own: bool| {
        let mut d = Doc::new();
        let base = if composite {
            d.type0_font(Some(name("Identity")))
        } else {
            d.font
        };
        let base = d.d.get_dictionary(base).unwrap().clone();
        let descendant = composite.then(|| {
            let fonts = base.get(b"DescendantFonts").unwrap().as_array().unwrap();
            let id = fonts[0].as_reference().unwrap();
            d.d.get_dictionary(id).unwrap().clone()
        });
        let value = if own {
            value
        } else {
            d.d.add_object(value).into()
        };
        let set = |font: &Dictionary| {
            let mut font = font.clone();
            font.set(key, value.clone());
            font
        };
        let fonts: Vec<ObjectId> = (0..count)
            .map(|_| match &descendant {
                Some(descendant) if key == "W" || key == "W2" => {
                    let id = d.d.add_object(set(descendant));
                    let mut font = base.clone();
                    font.set("DescendantFonts", vec![id.into()]);
                    if key == "W2" {
                        font.set("Encoding", "Identity-V");
                    }
                    d.d.add_object(font)
                }
                _ => d.d.add_object(set(&base)),
            })
            .collect();
        shows(&mut d, &fonts, if composite { "<0003>" } else { "(A)" });
        d.finish()
    };
    let list = |value: i64| Object::from(vec![number(3), vec![number(value); ENTRIES].into()]);
    let range = |values: &[i64]| {
        let all = [0, 65_535].iter().chain(values);
        Object::from(all.map(|&n| number(n)).collect::<Vec<_>>())
    };
    let mut names = vec![number(65)];
    names.resize(ENTRIES, name("A"));
    let names = dictionary! { "Type" => "Encoding", "Differences" => names };
    let to_unicode = cmap("beginbfchar", "<41><0041> ", "endbfchar");
    let cases = [
        (
            "Encoding",
            true,
            cmap("begincidchar", "<0003> 3 ", "endcidchar"),
            FONTS,
            false,
        ),
        ("ToUnicode", false, to_unicode, FONTS, false),
        ("W", true, list(600), FONTS, false),
        ("W2", true, list(500), FONTS, false),
        ("W", true, range(&[600]), FONTS, true),
        ("W2", true, range(&[-900, 300, 700]), FONTS, true),
        ("Encoding", false, names.into(), FONTS, false),
        (
            "Widths",
            false,
            vec![number(600); ENTRIES].into(),
            FONTS,
            false,
        ),
        // Every range has every code.
        (
            "ToUnicode",
            true,
            cmap("beginbfrange", "<0000><FFFF><0041> ", "endbfrange"),
            1,
            false,
        ),
        (
            "Encoding",
            true,
            cmap("begincidrange", "<0000><FFFF> 0 ", "endcidrange"),
            1,
            false,
        ),
    ];
    let slow = slow_scans(
        cases
            .into_iter()
            .map(|(key, composite, value, count, own)| {
                (key, copies(composite, key, value, count, own))
            }),
        &[],
    );
    assert!(slow.is_empty(), "{slow:?}");
}

/// Resources that share one long value cost no more than each of them read once, and what one
/// operator needs is limited for the page.
#[test]
fn values_of_resources_do_not_drive_time() {
    use fixture_suite::builder::{name, text_string, Doc};
    use lopdf::{dictionary, Dictionary, Object, ObjectId, Stream};
    const USES: usize = 3000;
    const ITEMS: usize = 300_000;
    let numbers = |n: usize, value: fn(usize) -> f64| -> Object {
        let numbers = (0..n).map(|i| Object::Real(value(i)));
        numbers.collect::<Vec<_>>().into()
    };
    let calculator = |words: usize| {
        let program = format!("{{{}dup dup}}", "1 add 1 sub ".repeat(words / 4));
        let limits = |n: usize| numbers(2 * n, |i| (i % 2) as f64);
        let dict = dictionary! { "FunctionType" => 4, "Domain" => limits(1), "Range" => limits(3) };
        Object::from(Stream::new(dict, program.into_bytes()))
    };
    // `count` resources with the same value, and operators that use each of them.
    let resources = |kind: &str, value: &dyn Fn(&mut Doc) -> Object, count: usize, ops: &str| {
        let mut d = Doc::new();
        let value = value(&mut d);
        let resources: Dictionary = (0..count)
            .map(|i| (format!("R{i}"), value.clone()))
            .collect();
        d.resources[0].set(kind, resources);
        let group =
            d.d.add_object(dictionary! { "Type" => "OCG", "Name" => text_string("x") });
        let off = vec![Object::from(group)];
        let settings = dictionary! { "OCGs" => off.clone(), "D" => dictionary! { "OFF" => off } };
        d.catalog_extra.set("OCProperties", settings);
        for i in 0..count {
            d.draw(0, &ops.replace('#', &format!("R{i}")));
        }
        d.finish()
    };
    let separation = |f: ObjectId| -> Object {
        vec![name("Separation"), name("X"), name("DeviceRGB"), f.into()].into()
    };
    let paint = "/# cs 0.5 scn 10 10 5 5 re f";
    let member =
        |groups: ObjectId| dictionary! { "Type" => "OCMD", "OCGs" => groups, "P" => "AllOn" };
    let cases = [
        (
            "one calculator function for every colour",
            resources(
                "ColorSpace",
                &|d| separation(d.d.add_object(calculator(16_000))),
                1,
                &format!("/# cs {}", "0.5 scn 10 10 5 5 re f ".repeat(ITEMS)),
            ),
        ),
        (
            "stitched functions",
            resources(
                "ColorSpace",
                &|d| {
                    let ramp = dictionary! { "FunctionType" => 2, "Domain" => vec![0.into(), 1.into()], "N" => 1 };
                    let ramp = Object::from(d.d.add_object(ramp));
                    let stitched = dictionary! {
                        "FunctionType" => 3, "Domain" => vec![0.into(), 1.into()],
                        "Functions" => vec![ramp; ITEMS],
                        "Bounds" => numbers(ITEMS - 1, |i| (i + 1) as f64 / ITEMS as f64),
                        "Encode" => numbers(2 * ITEMS, |i| (i % 2) as f64)
                    };
                    separation(d.d.add_object(stitched))
                },
                USES,
                paint,
            ),
        ),
        (
            "colorants",
            resources(
                "ColorSpace",
                &|d| {
                    let function = d.d.add_object(calculator(4));
                    let names = d.d.add_object(vec![name("A"); ITEMS]);
                    let space = [
                        name("DeviceN"),
                        names.into(),
                        name("DeviceRGB"),
                        function.into(),
                    ];
                    d.d.add_object(space.to_vec()).into()
                },
                USES,
                paint,
            ),
        ),
        (
            "colour table",
            resources(
                "ColorSpace",
                &|d| {
                    let table = Stream::new(Dictionary::new(), vec![128; 60_000_000]);
                    let table = d.d.add_object(table);
                    vec![name("Indexed"), name("DeviceRGB"), 255.into(), table.into()].into()
                },
                USES,
                paint,
            ),
        ),
        (
            "replacement text in marks",
            resources(
                "Properties",
                &|d| {
                    let text = d.d.add_object(text_string(&"a".repeat(2_000_000)));
                    d.d.add_object(dictionary! { "ActualText" => text, "Alt" => text })
                        .into()
                },
                60,
                "/Span /# BDC 10 10 5 5 re f",
            ),
        ),
        (
            "visibility expression",
            resources(
                "Properties",
                &|d| {
                    let mut inner = d.d.add_object(dictionary! { "Type" => "OCG" });
                    for _ in 0..16 {
                        let mut items = vec![Object::from(inner); 10];
                        items.insert(0, name("And"));
                        inner = d.d.add_object(items);
                    }
                    dictionary! { "Type" => "OCMD", "VE" => inner }.into()
                },
                1,
                "/OC /# BDC 10 10 5 5 re f EMC",
            ),
        ),
        (
            "optional content groups",
            resources(
                "Properties",
                &|d| {
                    let group = Object::from(d.d.add_object(dictionary! { "Type" => "OCG" }));
                    member(d.d.add_object(vec![group; ITEMS])).into()
                },
                USES,
                "/OC /# BDC 10 10 5 5 re f EMC",
            ),
        ),
    ];
    let beyond_limits = ["one calculator function for every colour"];
    let slow = slow_scans(cases.into_iter(), &beyond_limits);
    assert!(slow.is_empty(), "{slow:?}");
}

/// What lies behind text is painted for each point that is looked at. That takes little time and
/// memory for long outlines and for masks used at many places.
#[test]
fn backgrounds_do_not_drive_time() {
    use fixture_suite::builder::Doc;
    use lopdf::{dictionary, Object, Stream};
    let letter = "0 g BT /F1 9 Tf 10 100 Td (A) Tj ET";
    let line = |y: usize| format!("0 g BT /F1 40 Tf 10 {y} Td (WWWWWWWWWWWWWWWW) Tj ET ");
    let zigzag = |points: usize| -> String {
        let y = |i: usize| if i.is_multiple_of(2) { 0 } else { 700 };
        let point = |i: usize| format!("{:.3} {} l ", i as f64 * 600.0 / points as f64, y(i));
        format!("0 0 m {}", (1..points).map(point).collect::<String>())
    };
    let content = |ops: String| {
        let mut d = Doc::new();
        let bbox: Vec<Object> = [0, 0, 612, 792].map(Object::from).to_vec();
        let dict = dictionary! {
            "Type" => "XObject", "Subtype" => "Form", "BBox" => bbox,
            "Group" => dictionary! { "S" => "Transparency", "CS" => "DeviceGray" }
        };
        let boxes = "0.5 g ".to_string() + &"10 10 5 5 re f ".repeat(20_000);
        let form = d.d.add_object(Stream::new(dict, boxes.into_bytes()));
        let mask = dictionary! { "S" => "Luminosity", "G" => form };
        let states = dictionary! {
            "Mask" => dictionary! { "SMask" => mask },
            "Clear" => dictionary! { "ca" => Object::Real(0.5) }
        };
        d.resources[0].set("ExtGState", states);
        d.draw(0, &ops);
        d.finish()
    };
    let masked = |i: usize| format!("q 1 0 0 1 0.{i:03} 0 cm /Mask gs {letter} Q ");
    let lines: String = (0..16).map(|i| line(40 * i + 40)).collect();
    let cases = [
        (
            "one long stroke",
            content(format!("0.9 G 3 w {}S {lines}", zigzag(300_000))),
        ),
        (
            "outlines with many long lines",
            content(format!(
                "/Clear gs 0.9 g {}{letter}",
                format!("{}f ", zigzag(5800)).repeat(500)
            )),
        ),
        (
            "one mask at many places",
            content((0..100).map(masked).collect()),
        ),
    ];
    let slow = slow_scans(cases.into_iter(), &["one mask at many places"]);
    assert!(slow.is_empty(), "{slow:?}");
}

/// Text on a background that takes too much work was not checked, so the document does not pass.
#[test]
fn text_on_a_background_beyond_the_limit_does_not_pass() {
    use lopdf::{dictionary, Dictionary, Stream};
    let mut d = fixture_suite::builder::Doc::new();
    // An image that cannot be decoded may take as long as any other.
    let images: Dictionary = (0..1100)
        .map(|i| {
            let dict = dictionary! {
                "Type" => "XObject", "Subtype" => "Image", "Width" => 9, "Height" => 9,
                "ColorSpace" => "DeviceRGB", "BitsPerComponent" => 8, "Filter" => "DCTDecode"
            };
            let image = d.d.add_object(Stream::new(dict, vec![0; 9]));
            (format!("I{i}"), image.into())
        })
        .collect();
    d.resources[0].set("XObject", images);
    let draw = |i: usize| format!("q 612 0 0 792 0 0 cm /I{i} Do Q ");
    let images = (0..1100).map(draw).collect::<String>();
    d.draw(0, &format!("/Artifact BMC {images} EMC"));
    d.para(None, 0, 700.0, "Text");
    let report = Scanner::scan_bytes(&d.finish(), "layers.pdf", None).expect("scan");
    assert!(!report.scan.engine_completed);
    assert_eq!(report.results.wcag.status, "not-checked");
    // That is no matter of PDF/UA.
    assert_eq!(report.results.pdfua.status, "passed");
    let mut found = report.issues.iter();
    let issue = found.find(|i| i.id == "text-contrast/not-checked");
    assert_eq!(issue.expect("finding").occurrences.len(), 1);
}

/// What lies below the depth limit was not checked, so the document does not pass.
#[test]
fn structure_below_the_depth_limit_does_not_pass() {
    let mut d = fixture_suite::builder::Doc::new();
    let mut last = d.elem(None, "Div");
    for _ in 0..300 {
        last = d.elem(Some(last), "Div");
    }
    d.para(Some(last), 0, 700.0, "Text");
    let report = Scanner::scan_bytes(&d.finish(), "deep.pdf", None).expect("scan");
    assert!(!report.scan.engine_completed);
    assert_eq!(report.results.pdfua.status, "not-checked");
    assert!(report
        .issues
        .iter()
        .any(|i| i.id == "structure-tree/not-checked"));
}

/// The report on a file with these objects. The first is the catalog.
fn report_on(objects: &[String]) -> pave_core::ScanReport {
    let mut pdf = "%PDF-1.7\n".to_string();
    for (i, object) in objects.iter().enumerate() {
        pdf += &format!("{} 0 obj\n{object}\nendobj\n", i + 1);
    }
    pdf += "trailer <</Root 1 0 R>>\n";
    Scanner::scan_bytes(pdf.as_bytes(), "objects.pdf", None).expect("scan")
}

fn has_finding(report: &pave_core::ScanReport, id: &str) -> bool {
    report.issues.iter().any(|issue| issue.id == id)
}

/// A list of kids can have elements without an object number, and several elements can share it.
/// If such an element were read each time, the few objects below would stand for 2^256 of them.
#[test]
fn elements_without_an_object_number_are_read_once() {
    let catalog = "<</Type/Catalog/Pages 2 0 R/StructTreeRoot 4 0 R>>";
    let pages = "<</Type/Pages/Kids[3 0 R]/Count 1>>";
    let page = "<</Type/Page/Parent 2 0 R/MediaBox[0 0 99 99]>>";
    let mut objects = [catalog, pages, page, "<</Type/StructTreeRoot/K 5 0 R>>"].map(String::from);
    let list = |next: usize| {
        let element = format!("<</S/Div/P 4 0 R/K {next} 0 R>>");
        format!("[{element}{element}]")
    };
    // The list contains itself.
    let report = report_on(&[&objects[..], &[list(5)]].concat());
    assert!(has_finding(&report, "file-syntax/structure-loop"));
    // Each list leads to the next one.
    objects[3] = "<</Type/StructTreeRoot/K 6 0 R>>".into();
    let lists = (6..206).map(|at| list(at + 1)).collect::<Vec<_>>();
    let report = report_on(&[&objects[..], &["null".into()], &lists].concat());
    assert!(has_finding(&report, "file-syntax/structure-parents"));
    assert!(!has_finding(&report, "file-syntax/structure-loop"));
}

/// Many elements that share a long list of kids are not all checked, and neither are many pages
/// that share a long list of annotations.
#[test]
fn long_lists_that_many_share_are_not_read_for_all_of_them() {
    let numbers =
        |ids: std::ops::Range<usize>| -> String { ids.map(|id| format!("{id} 0 R ")).collect() };
    let file = |sharing: usize, entries: usize| {
        let first = 6 + sharing;
        let list = format!("[{}]", "null ".repeat(entries));
        let mut objects = vec![
            "<</Type/Catalog/Pages 2 0 R/StructTreeRoot 3 0 R>>".to_string(),
            format!(
                "<</Type/Pages/Count {sharing}/Kids[{}]>>",
                numbers(6..first)
            ),
            format!(
                "<</Type/StructTreeRoot/K[{}]>>",
                numbers(first..first + sharing)
            ),
            list.clone(),
            list,
        ];
        let page = "<</Type/Page/Parent 2 0 R/MediaBox[0 0 99 99]/Annots 5 0 R>>";
        objects.extend(vec![page.to_string(); sharing]);
        let element = "<</Type/StructElem/S/P/P 3 0 R/Pg 6 0 R/K 4 0 R>>";
        objects.extend(vec![element.to_string(); sharing]);
        report_on(&objects)
    };
    let unchecked = ["structure-tree/not-checked", "annotations/not-checked"];
    let few = file(11, 100);
    let many = file(11, 150_000);
    for id in unchecked {
        assert!(!has_finding(&few, id), "{id}");
        let issue = many.issues.iter().find(|issue| issue.id == id);
        // The first one is read, and then 1,000,000 entries again: six more lists.
        assert_eq!(issue.expect(id).occurrences.len(), 4, "{id}");
    }
    assert!(!many.scan.engine_completed);
    assert_ne!(many.results.pdfua.status, "passed");
}

/// A font program over the limit is not checked, and the report does not say that it conforms.
#[test]
fn a_font_program_over_the_limit_does_not_pass() {
    let scan = |length: usize| {
        let mut d = fixture_suite::builder::Doc::new();
        d.para(None, 0, 700.0, "Text");
        // Zeros after its end do not change a font program, and take little space in the file.
        let mut runs = Vec::new();
        let program = fixture_suite::font::truetype();
        for part in program.chunks(128) {
            runs.push(part.len() as u8 - 1);
            runs.extend_from_slice(part);
        }
        let mut left = length - program.len();
        while left > 0 {
            let run = if left == 129 { 127 } else { left.min(128) };
            runs.extend([(257 - run) as u8, 0]);
            left -= run;
        }
        runs.push(128);
        let is_program = |o: &&mut lopdf::Object| {
            let stream = o.as_stream().ok();
            stream.is_some_and(|s| s.dict.has(b"Length1"))
        };
        let file = d.d.objects.values_mut().find(is_program);
        let file = file.expect("a program").as_stream_mut().unwrap();
        file.dict.set("Filter", "RunLengthDecode");
        file.dict.set("Length1", length as i64);
        file.set_content(runs);
        let report = Scanner::scan_bytes(&d.finish(), "font.pdf", None).expect("scan");
        let ids: Vec<String> = report.issues.iter().map(|i| i.id.clone()).collect();
        (
            report.results.pdfua.status,
            report.scan.engine_completed,
            ids,
        )
    };
    let limit = 64 << 20;
    let quality = "headings/none".to_string();
    assert_eq!(
        scan(limit),
        ("passed".to_string(), true, vec![quality.clone()])
    );
    let unknown = vec![quality, "font-program/not-checked".to_string()];
    assert_eq!(scan(limit + 1), ("not-checked".to_string(), false, unknown));
}

/// Only the start of a long text is read, but white space there does not hide the text.
#[test]
fn a_text_after_much_white_space_is_a_text() {
    for blanks in [4_095, 4_096, 60_000] {
        for text in ["X", ""] {
            let mut d = fixture_suite::builder::Doc::new();
            let alt = format!("{}{text}", " ".repeat(blanks));
            d.figure(None, 0, 72.0, 600.0, Some(&alt));
            let report = Scanner::scan_bytes(&d.finish(), "alt.pdf", None).expect("scan");
            let missing = report
                .issues
                .iter()
                .any(|i| i.id.starts_with("figure-alt/"));
            assert_eq!(missing, text.is_empty(), "{blanks} blanks and {text:?}");
        }
    }
}

/// Number all bookmarks in outline order so two with the same title can be told apart.
#[test]
fn bookmark_destinations_need_a_page() {
    let places = listed("bookmark-destination/missing", "doc-bookmark-destinations");
    assert_eq!(places.len(), 3, "{places:?}");
    for place in &places {
        assert!(place["pageNumber"].is_null());
    }
    assert_eq!(places[0]["context"], "Bookmark 2 \"Appendix\"");
    assert_eq!(places[1]["context"], "Bookmark 4 \"Appendix\"");
    let long = format!("Bookmark 5 \"{}...\"", "Z".repeat(100));
    assert_eq!(places[2]["context"], long);
}

/// There is no limit to the number of bookmarks that are checked.
#[test]
fn every_bookmark_is_checked() {
    use lopdf::dictionary;
    const COUNT: usize = 100_001;
    let mut d = fixture_suite::cases::basic();
    d.meta.outline = None;
    d.meta.lang = None;
    let outlines = d.d.new_object_id();
    let ids: Vec<_> = (0..COUNT).map(|_| d.d.new_object_id()).collect();
    for (i, &id) in ids.iter().enumerate() {
        let mut item = dictionary! {
            "Title" => lopdf::Object::string_literal("Bookmark"), "Parent" => outlines
        };
        if let Some(&next) = ids.get(i + 1) {
            item.set("Next", next);
        }
        d.d.objects.insert(id, item.into());
    }
    let (first, last) = (ids[0], ids[COUNT - 1]);
    let root = dictionary! {
        "Type" => "Outlines", "First" => first, "Last" => last, "Count" => COUNT as i64
    };
    d.d.objects.insert(outlines, root.into());
    d.catalog_extra.set("Outlines", outlines);
    let report = Scanner::scan_bytes(&d.finish(), "bookmarks.pdf", None).expect("scan");
    let mut found = report.issues.iter();
    let issue = found.find(|i| i.id == "bookmark-language/undetermined");
    assert_eq!(issue.expect("finding").occurrence_count, COUNT);
}

/// A file that needs a password says so. Without its trailer, an unencrypted file is still read.
#[test]
fn files_that_cannot_be_read_as_usual() {
    let pdf = fixture_suite::cases::basic().finish();
    let mut doc = lopdf::Document::load_mem(&pdf).unwrap();
    doc.trailer
        .set("ID", vec![lopdf::Object::string_literal("a"); 2]);
    let version = lopdf::EncryptionVersion::V2 {
        document: &doc,
        owner_password: "owner",
        user_password: "secret",
        key_length: 128,
        permissions: lopdf::Permissions::all(),
    };
    doc.encrypt(&lopdf::EncryptionState::try_from(version).unwrap())
        .unwrap();
    let mut locked = Vec::new();
    doc.save_to(&mut locked).unwrap();
    let error = Scanner::scan_bytes(&locked, "f.pdf", None).unwrap_err();
    assert!(error.contains("password"), "{error}");
    let export = pave_core::leaf_export::extract_page_leaves(&locked, None, None);
    assert_eq!(export.unwrap_err(), error);

    let issues = |pdf: &[u8]| {
        let report = Scanner::scan_bytes(pdf, "f.pdf", None).unwrap();
        let issues = report.issues.iter().map(|i| i.id.clone());
        (report.document.pages, issues.collect::<Vec<_>>())
    };
    let find = |word: &[u8]| pdf.windows(word.len()).rposition(|w| w == word).unwrap();
    let whole = issues(&pdf);
    // The cross-reference stream is there, but nothing leads to it.
    assert_eq!(issues(&pdf[..find(b"startxref")]), whole);
    // There is no cross-reference stream either.
    let objects = &pdf[..find(b"/XRef")];
    let last = objects.windows(6).rposition(|w| w == b"endobj").unwrap();
    assert_eq!(issues(&pdf[..last + 6]), whole);
}

/// An entry of a table of contents is right if its visible title is the first heading below the
/// target of its link, or a heading on the page if the link goes to the page.
#[test]
fn a_contents_entry_is_compared_with_the_heading_that_its_link_shows() {
    let name = "tags-toci-targets";
    let report = Scanner::scan_bytes(&build(name), name, None).expect("scan");
    let found = report.issues.iter();
    let found = found.filter(|i| i.id.starts_with("toc-target/"));
    let places = |i: &pave_core::models::IssueGroup| {
        let bounds = i.occurrences.iter().filter_map(|o| o.bounds.as_ref());
        bounds
            .map(|b| b.top.round() as i64 / 10)
            .collect::<Vec<_>>()
    };
    let mut found: Vec<_> = found.map(|i| (i.id.as_str(), places(i))).collect();
    found.sort();
    let expected = [
        ("toc-target/invalid", vec![53]),
        ("toc-target/not-a-heading", vec![59]),
        ("toc-target/wrong-heading", vec![57, 55]),
    ];
    assert_eq!(found, expected);
}

/// An annotation needs a type (ISO 32000-1, Table 164), and what a printer's mark paints has to be
/// marked as an artifact (ISO 14289-1, 7.18.8). Neither is a barrier for readers.
#[test]
fn annotation_types_and_printer_marks_are_checked() {
    let untyped = "annotation-type/missing";
    assert_eq!(places(untyped, "annot-no-subtype"), [(1, 72, 600)]);
    assert_eq!(failures("annot-no-subtype", "pdfua"), [untyped]);
    let painted = "printer-mark/content";
    let name = "annot-printermark-content";
    assert_eq!(places(painted, name), [(1, 100, 0), (1, 200, 0)]);
    assert_eq!(failures(name, "pdfua"), [painted]);
    for name in ["annot-no-subtype", name] {
        assert_eq!(failures(name, "wcag").len(), 0);
    }
}

/// The types of a PDF 2.0 file come from its namespaces, for WCAG too, if it does not say that it
/// is PDF/UA-1 (ISO 32000-2, 14.7.4 and 14.8.6).
#[test]
fn namespaces_say_what_types_are_in_files_without_a_pdfua_identifier() {
    use fixture_suite::builder::{xmp, Doc};
    use fixture_suite::part_2::PDF_2;
    // A heading, a part and what is in it, with types of a namespace of their own.
    const OWN: [(&str, &str); 4] = [
        ("section", "H1"),
        ("text-unit", "Part"),
        ("text", "P"),
        ("pic", "Figure"),
    ];
    let found = |is_own: bool, tags: [&str; 2], inside: &[&str]| -> Vec<String> {
        let mut d = Doc::new();
        d.d.version = "2.0".to_string();
        d.meta.xmp_raw = Some(Some(xmp(Some("ADA fixture"), None)));
        let mut space = d.namespace(PDF_2, &[]);
        if is_own {
            let types = OWN.map(|(own, standard)| (own, standard, space));
            space = d.namespace("https://example.com/ns", &types);
        }
        let heading = d.elem(None, tags[0]);
        d.text(heading, 0, 72.0, 700.0, 18.0, "ADA fixture");
        let part = d.elem(None, tags[1]);
        let mut elements = vec![heading, part];
        for (line, tag) in inside.iter().enumerate() {
            let element = d.elem(Some(part), tag);
            d.text(element, 0, 72.0, 660.0 - 20.0 * line as f32, 12.0, "Text");
            elements.push(element);
        }
        for element in elements {
            d.set(element, "NS", space);
        }
        let report = Scanner::scan_bytes(&d.finish(), "f.pdf", None).expect("scan");
        let issues = report.issues.into_iter();
        let issues = issues.filter(|issue| issue.standards.iter().any(|s| s != "pdfua"));
        issues.map(|issue| issue.id).collect()
    };
    let none: [&str; 0] = [];
    assert_eq!(found(true, ["section", "text-unit"], &["text"]), none);
    assert_eq!(found(false, ["H1", "P"], &["Strong", "Em"]), none);
    assert_eq!(found(false, ["H1", "Aside"], &["H2", "P"]), none);
    let picture = found(true, ["section", "text-unit"], &["pic"]);
    assert_eq!(picture, ["figure-alt/missing"]);
}

/// What starts without being asked for: actions for the focus (WCAG 2.2, 3.2.1) and for a new value
/// (3.2.2), and time limits (2.2.1). Only a field that opens something else is a failure.
#[test]
fn actions_that_nobody_asked_for_are_reported() {
    let found = |name: &str| -> Vec<String> {
        let report = Scanner::scan_bytes(&build(name), name, None).expect("scan");
        let issues = report.issues.iter();
        let lines = issues.flat_map(|issue| {
            let place = |o: &Occurrence| match (o.page_number, o.bounds) {
                (Some(_), Some(bounds)) => format!("at {}", bounds.bottom),
                (Some(page), None) => format!("on page {page}"),
                _ => "in the document".to_string(),
            };
            let line = move |o: &Occurrence| {
                let context = o.context.as_deref().unwrap_or_default();
                format!("{} {} {}: {context}", issue.status, issue.id, place(o))
            };
            issue.occurrences.iter().map(line)
        });
        lines.collect()
    };
    let on_focus = [
        "failed change-on-focus/leaves at 620: /AA /Fo is a URI action",
        "failed change-on-focus/leaves at 590: /AA /Fo is a SubmitForm action",
        "warning media/beep at 590: /AA /Fo calls beep",
        "warning change-on-focus/unexpected at 560: /AA /Fo is a Named action",
        "warning change-on-focus/unexpected at 530: /AA /Fo calls setFocus",
    ];
    assert_eq!(found("actions-on-focus"), on_focus);
    assert_eq!(
        failures("actions-on-focus", "wcag"),
        ["change-on-focus/leaves"]
    );
    assert_eq!(failures("actions-on-focus", "pdfua").len(), 0);
    let on_input = [
        "warning change-on-input/unexpected at 620: /AA /K is a SubmitForm action",
        "warning change-on-input/unexpected at 590: /AA /V calls submitForm",
        "warning change-on-input/unexpected at 530: /AA /V calls pageNum",
        "warning change-on-input/unexpected at 470: /A is a SubmitForm action",
    ];
    assert_eq!(found("actions-on-input"), on_input);
    let timed = [
        "warning time-limit/script in the document: /OpenAction calls setTimeOut",
        "warning time-limit/script in the document: Document script \"Clock\" calls setInterval",
        "warning time-limit/script on page 1: /AA /O calls setInterval",
        "warning time-limit/script at 600: /A calls setTimeOut",
        "warning time-limit/page on page 1: After 2 s",
    ];
    assert_eq!(found("actions-timed"), timed);
}

/// What a film or a sound tells is for a person to judge (Matterhorn 03-002, 05-001, 05-002). The
/// report says where they are.
#[test]
fn films_and_sounds_are_for_a_person_to_judge() {
    // The lower edge of each place, and its context.
    let found = |id: &str, name: &str| -> Vec<(i64, String)> {
        let about = |place: &serde_json::Value| {
            let edge = place["bounds"]["bottom"].as_f64().unwrap_or(0.0);
            let context = place["context"].as_str().unwrap_or_default();
            (edge.round() as i64, context.replace('"', ""))
        };
        listed(id, name).iter().map(about).collect()
    };
    let at = |places: &[(i64, &str)]| -> Vec<(i64, String)> {
        places
            .iter()
            .map(|(y, text)| (*y, text.to_string()))
            .collect()
    };
    let name = "media-films-and-sounds";
    let films = [(660, "harbour.mp4"), (500, "ferry.mov"), (420, "ships.mp4")];
    assert_eq!(found("media/film", name), at(&films));
    let sounds = [
        (580, "gulls.mp3"),
        (540, "Waves.WAV"),
        (460, ""),
        (380, "wind.mp3"),
    ];
    assert_eq!(found("media/sound", name), at(&sounds));
    assert_eq!(found("media/starts-by-itself", name), []);

    let name = "media-starts-by-itself";
    let starting = [
        (0, "/OpenAction is a Movie action"),
        (0, "/AA /O is a Sound action"),
        (660, "/AA /PO is a Rendition action"),
        (580, "/RichMediaSettings has the condition PV"),
    ];
    assert_eq!(found("media/starts-by-itself", name), at(&starting));
    for name in ["media-films-and-sounds", "media-starts-by-itself"] {
        assert_eq!(failures(name, "pdfua").len(), 0, "{name}");
        assert_eq!(failures(name, "wcag").len(), 0, "{name}");
    }
}

/// Matterhorn 15-004. A box around a text is often made with a table.
#[test]
fn tables_with_one_line_may_be_none() {
    let name = "struct-table-one-line";
    let found = contexts("table-cells/one-line", name);
    let found: Vec<&str> = found.iter().map(|(_, context)| context.as_str()).collect();
    let expected = [
        "One cell",
        "One row with 3 cells",
        "One column with 2 cells",
    ];
    assert_eq!(found, expected);
    assert_eq!(listed("table-cells/missing", name).len(), 1);
}

/// Matterhorn 02-002. The name of a style says what its author meant.
#[test]
fn types_mean_what_their_names_say() {
    let name = "type-names-hidden";
    let found = |finding: &str| -> Vec<String> {
        let found = contexts(&format!("role-map-meaning/{finding}"), name);
        found.into_iter().map(|(_, context)| context).collect()
    };
    let headings = [
        "\"heading 1\" is a P: \"Before you start\"",
        "\"Heading_2_-_Numbered\" is a P: \"1. The tools\"",
        "\"Überschrift 3\" is a P: \"The spade\"",
        "\"h4-tasks\" is a P: \"Clean it\"",
    ];
    assert_eq!(found("heading"), headings);
    let captions = [
        "\"Caption,Figure\" is a P: \"Figure 1: A spade\"",
        "\"Figure_Caption\" is a P: \"Figure 2: A tree\"",
    ];
    assert_eq!(found("caption"), captions);
    assert_eq!(findings_of("role-map-meaning", "type-names-right"), []);
}

/// Matterhorn 22-001. The tags have one order, so a thread that contradicts it may be wrong, or
/// the tags are.
#[test]
fn threads_of_articles_follow_the_tags() {
    let id = "article-thread/other-order";
    let name = "threads-other-order";
    let context = "Thread \"News\" goes from \"The market is at noon in front of the town hall.\" back to \"Ferries leave at seven and go back in the evening.\"";
    assert_eq!(contexts(id, name), [(1, context.to_string())]);
    assert_eq!(contexts(id, "threads-in-order"), []);
}

/// A gradient that `sh` paints is content like any other (ISO 14289-1, 7.1).
#[test]
fn untagged_gradients_are_reported() {
    let name = "content-shading-untagged";
    let found = places("content-tagging/untagged-shading", name);
    assert_eq!(found, [(1, 72, 560), (1, 72, 500)]);
}

/// The link of a contents entry can stand after its label, and a link can lead to a footnote with
/// any kind of destination (ISO 32000-1, Table 151, and ISO 32000-2, 12.3.2.3).
#[test]
fn links_are_followed_to_their_place() {
    let found = |name: &str, id: &str| -> Vec<i64> {
        places(id, name).iter().map(|place| place.2).collect()
    };
    let wrong = found("tags-toci-label-first", "toc-target/wrong-heading");
    assert_eq!(wrong, [598]);
    let unreferenced = found("tags-note-targets", "note-reference/none");
    // The notes 8 and 9, whose links only lead to the page, and 10, which has none.
    assert_eq!(unreferenced, [238, 198, 158]);
}

/// ISO 32000-2, 7.9.2.2: a text string can be in UTF-8, and then starts with its byte order mark.
/// The mark is no part of the text, so a string with nothing else is empty.
#[test]
fn text_strings_can_be_in_utf8() {
    let found = |name: &str| {
        let report = Scanner::scan_bytes(&build(name), name, None).expect("scan");
        report.issues.into_iter().map(|i| i.id).collect::<Vec<_>>()
    };
    assert_eq!(found("doc-text-utf8"), [""; 0]);
    assert_eq!(found("doc-text-utf8-empty"), ["figure-alt/missing"]);
}

/// ISO 14289-1, 7.5 asks for a `/Scope` on every header cell if `/Headers` do not connect the
/// cells. WCAG 1.3.1 only needs relations that software can determine, and it can if a header cell
/// starts a row, or if there is no data cell in its row or column.
#[test]
fn wcag_needs_no_scope_where_the_place_of_a_header_cell_is_clear() {
    let found = |name: &str| {
        let report = Scanner::scan_bytes(&build(name), name, None).expect("scan");
        let found = report.issues.into_iter();
        let found = found.filter(|i| i.id.starts_with("header-cells/"));
        found
            .map(|i| (i.id, i.standards.len(), i.occurrence_count))
            .collect::<Vec<_>>()
    };
    let no_scope = |count| ("header-cells/no-scope".to_string(), 1, count);
    let unclear = |count| ("header-cells/unassociated".to_string(), 2, count);
    assert_eq!(found("struct-table-th-no-scope"), [no_scope(5)]);
    assert_eq!(failures("struct-table-th-no-scope", "wcag"), [""; 0]);
    assert_eq!(found("struct-table-th-places"), [no_scope(5), unclear(1)]);
    // An empty cell in the corner is no data, and a `NonStruct` element is no structure.
    assert_eq!(found("struct-table-th-empty-corner"), [no_scope(4)]);
    assert_eq!(found("struct-table-th-nonstruct"), [no_scope(3)]);
}

/// Where the header cells of a very wide table are is not known, which is no failure of WCAG.
#[test]
fn a_very_wide_table_is_not_checked_for_the_place_of_its_headers() {
    use lopdf::dictionary;
    for (columns, expected) in [(999, "passed"), (1_000, "not-checked")] {
        let mut d = fixture_suite::cases::basic();
        let table = d.elem(None, "Table");
        for (row, role) in ["TH", "TD"].into_iter().enumerate() {
            let row_element = d.elem(Some(table), "TR");
            for (column, span) in [columns, 1].into_iter().enumerate() {
                let cell = d.elem(Some(row_element), role);
                d.set(cell, "A", dictionary! { "O" => "Table", "ColSpan" => span });
                let (x, y) = (72.0 + 120.0 * column as f32, 620.0 - 20.0 * row as f32);
                d.text(cell, 0, x, y, 12.0, "Cell");
            }
        }
        let report = Scanner::scan_bytes(&d.finish(), "wide.pdf", None).expect("scan");
        assert_eq!(report.results.wcag.status, expected, "{columns} columns");
        let mut issues = report.issues.iter();
        let no_scope = issues.find(|i| i.id == "header-cells/no-scope");
        assert_eq!(no_scope.expect("finding").occurrence_count, 2);
    }
}

/// Every field that a page shows needs a name. Fields are told apart by their names (`/T`), and a
/// field does not inherit the description (`/TU`) of the one above it (ISO 32000-1, 12.7.3).
#[test]
fn every_form_field_needs_its_own_description() {
    let missing = "field-name/missing";
    let unnamed = |name: &str| places(missing, name);
    assert_eq!(unnamed("annot-field-unlisted").len(), 2);
    assert_eq!(unnamed("annot-fields-inherit-type").len(), 2);
    for name in [
        "annot-field-on-no-page",
        "annot-field-unlisted-named",
        "annot-fields-inherit-type-named",
        "annot-field-two-widgets",
    ] {
        assert_eq!(failures(name, "pdfua"), [""; 0], "{name}");
        assert_eq!(failures(name, "wcag"), [""; 0], "{name}");
    }
}

/// Only an embedded font needs a `/CIDToGIDMap` (ISO 32000-1, Table 117).
#[test]
fn a_font_that_is_not_embedded_needs_no_map_to_its_glyphs() {
    let failed = failures("text-type0-not-embedded", "pdfua");
    assert_eq!(failed, ["font-embedding/not-embedded"]);
}

/// `/RoleMap` also gives standard types another meaning, which PDF/UA forbids, but which programs
/// follow (ISO 32000-1, 14.7.3). A `Note` that is a `P` needs no `/ID`.
#[test]
fn mapped_standard_types_have_the_meaning_that_the_file_gives_them() {
    let failed = failures("struct-note-mapped", "pdfua");
    assert_eq!(failed, ["role-map-standard/remapped"]);
}

/// Only a value that names a language declares one (ISO 32000-1, 14.9.2; BCP 47).
#[test]
fn a_language_has_to_be_named() {
    use fixture_suite::cases::{texts_with_language, LANGUAGE_VALUES};
    /// The findings about languages, without those about the catalog's value itself.
    fn undetermined(lang: Option<&str>) -> Vec<(String, usize)> {
        let pdf = texts_with_language(lang).finish();
        let report = Scanner::scan_bytes(&pdf, "language.pdf", None).expect("scan");
        let found = report.issues.into_iter();
        found
            .filter(|i| i.id.ends_with("-language/undetermined"))
            .map(|i| (i.id, i.occurrence_count))
            .collect()
    }
    let none = undetermined(None);
    assert_eq!(none.len(), 8, "{none:?}");
    let (named, not_named) = LANGUAGE_VALUES.split_at(LANGUAGE_VALUES.len() / 2);
    for value in named {
        assert_eq!(undetermined(Some(value)), [], "{value:?}");
    }
    for value in not_named {
        assert_eq!(undetermined(Some(value)), none, "{value:?}");
    }

    let name = "doc-lang-on-parts";
    let count = places("text-language/undetermined", name).len();
    assert_eq!(count, 2 * not_named.len());
    let report = Scanner::scan_bytes(&build(name), name, None).expect("scan");
    for (finding, values) in [
        ("malformed", ["english please", "en_US"].as_slice()),
        ("unknown", &["eng", "zzz"]),
        ("private", &["qaa", "x-none"]),
        ("irregular", &["i-klingon"]),
        ("zero-byte", &["de"]),
    ] {
        let id = format!("part-language/{finding}");
        let failed = ["malformed", "unknown", "zero-byte"].contains(&finding);
        let status = if failed { "failed" } else { "warning" };
        let found = report.issues.iter().filter(|i| i.id == id);
        assert!(found.clone().all(|i| i.status == status), "{finding}");
        // Programs that read the value as a string of C do not see the zero byte.
        let only_ua = found.clone().all(|i| i.standards == ["pdfua"]);
        assert_eq!(only_ua, finding == "zero-byte", "{finding}");
        let places = found.flat_map(|i| &i.occurrences);
        let contexts: Vec<_> = places.filter_map(|o| o.context.as_deref()).collect();
        assert_eq!(contexts.len(), 2 * values.len(), "{contexts:?}");
        for value in values {
            let value = format!("/Lang is \"{value}\"");
            let about = contexts.iter().filter(|c| c.contains(&value));
            assert_eq!(about.count(), 2, "{value}: {contexts:?}");
        }
    }
}

/// A script does not say what language a text is in, but it can say that the declared one is wrong.
#[test]
fn text_has_the_letters_of_its_language() {
    let name = "doc-lang-other-script";
    let report = Scanner::scan_bytes(&build(name), name, None).expect("scan");
    let mut issues = report.issues.iter();
    let issue = issues.find(|i| i.id == "language-script/other");
    let issue = issue.expect("notice");
    assert_eq!(
        (issue.status.as_str(), issue.standards.len()),
        ("warning", 1)
    );
    let places = issue.occurrences.iter();
    let found: Vec<_> = places.filter_map(|o| o.context.as_deref()).collect();
    assert_eq!(
        found,
        [
            "/Lang is \"en-US\", but this is in Cyrillic script: \"мама читает книгу\"",
            "/Lang is \"ru-Latn\", but this is in Cyrillic script: \"мама читает книгу\"",
            "/Lang is \"ru\", but this is in Latin script: \"This line is a whole sentence, and it is in English.\"",
            "/Lang is \"en-US\", but this is in Han and Kana script: \"吾輩は猫である。名前はまだ無い。\"",
        ]
    );
}

/// The small words of a text say what language it is in, if it has enough of them.
#[test]
fn text_has_the_words_of_its_language() {
    let id = "language-words/other";
    let places = contexts(id, "doc-lang-other-words");
    let found: Vec<_> = places.iter().map(|(_, context)| context.as_str()).collect();
    assert_eq!(
        found,
        [
            "/Lang is \"en-US\", but this looks like French: \"L’eau de la ville est dans le puits et sur la place.\"",
            "/Lang is \"en-US\", but this looks like German: \"Das Wasser ist in dem Brunnen und nicht auf der Straße.\"",
            "/Lang is \"de\", but this looks like English: \"The water is in the well and not on the street.\"",
            "/Lang is \"en-US\", but this looks like French: \"L'eau est dans le puits.\"",
        ]
    );
    // Two paragraphs that are too short on their own are one text.
    let heights = listed(id, "doc-lang-other-words").into_iter().map(|place| {
        let [_, _, bottom, _, top] = whole(&place);
        top - bottom > 24
    });
    assert_eq!(heights.collect::<Vec<_>>(), [false, false, false, true]);
}

/// Replacement text (`/ActualText`) is what assistive technology reads, so its words and script
/// are checked against the declared language while the replaced glyphs are ignored.
#[test]
fn actual_text_is_checked_against_declared_language() {
    let words: Vec<_> = contexts("language-words/other", "doc-lang-actual-text")
        .into_iter()
        .map(|(_, context)| context)
        .collect();
    assert_eq!(
        words,
        [
            "/Lang is \"en-US\", but this looks like Latin: \"Lorem ipsum dolor sit amet, consectetur adipiscing elit. Sed\"",
            "/Lang is \"en-US\", but this looks like French: \"L'eau de la ville est dans le puits et sur la place.\"",
        ]
    );
    let scripts: Vec<_> = contexts("language-script/other", "doc-lang-actual-text")
        .into_iter()
        .map(|(_, context)| context)
        .collect();
    assert_eq!(
        scripts,
        ["/Lang is \"en-US\", but this is in Cyrillic script: \"мама читает книгу\""]
    );

    let controls = "doc-lang-actual-text-controls";
    assert!(contexts("language-words/other", controls).is_empty());
    assert!(contexts("language-script/other", controls).is_empty());
    let report = Scanner::scan_bytes(&build(controls), controls, None).expect("scan");
    assert_eq!(report.results.pdfua.status, "passed");
    assert_eq!(report.results.wcag.status, "passed");
}

/// What the catalog's `/Lang` says about the document's language.
#[test]
fn the_document_language_is_a_registered_code() {
    for (value, finding) in [
        ("fil", None),
        ("haw", None),
        ("EN-gb", None),
        ("en-US\0", None),
        ("", Some("page-language/missing")),
        (" ", Some("page-language/missing")),
        ("en_US", Some("page-language/malformed")),
        ("zzz", Some("page-language/unknown")),
        ("eng", Some("page-language/unknown")),
        ("abcd", Some("page-language/unknown")),
        ("qaa", Some("page-language/private")),
        ("qtz-DE", Some("page-language/private")),
        ("x-none", Some("page-language/private")),
        ("und", Some("page-language/unspecific")),
        ("MUL", Some("page-language/unspecific")),
        ("mis", Some("page-language/unspecific")),
        ("zxx", Some("page-language/none")),
        ("i-klingon", Some("page-language/irregular")),
    ] {
        let mut d = fixture_suite::cases::basic();
        d.meta.lang = Some(value.into());
        let report = Scanner::scan_bytes(&d.finish(), "language.pdf", None).expect("scan");
        let ids = report.issues.iter().map(|i| i.id.as_str());
        let about = |rule: &str| {
            let ids = ids.clone();
            ids.filter(|id| id.starts_with(rule)).collect::<Vec<_>>()
        };
        assert_eq!(
            about("page-language/"),
            Vec::from_iter(finding),
            "{value:?}"
        );
        let ends_wrong = about("document-language/zero-byte").len();
        assert_eq!(ends_wrong, usize::from(value.ends_with('\0')), "{value:?}");
    }
}

/// Artifacts are not read aloud, so WCAG does not ask for their language.
#[test]
fn the_language_of_artifacts_only_matters_for_pdfua() {
    let name = "doc-lang-on-elements-artifacts";
    let finding = "text-language/undetermined".to_string();
    assert_eq!(places(&finding, name).len(), 2);
    assert!(failures(name, "pdfua").contains(&finding));
    assert!(!failures(name, "wcag").contains(&finding));
}

/// A structure element finds its content by an identifier. It has to stand for one sequence of its
/// stream, and a form with such content can only be painted once (ISO 14289-1, 7.20).
#[test]
fn an_identifier_stands_for_one_piece_of_content() {
    let found = |name: &str| {
        let report = Scanner::scan_bytes(&build(name), name, None).expect("scan");
        let places = report.issues.iter().flat_map(|issue| {
            let places = issue.occurrences.iter().map(|o| {
                let top = o.bounds.as_ref().map_or(0, |b| b.top as i64 / 10);
                let context = o.context.clone().unwrap_or_default();
                (issue.id.clone(), o.page_number, top, context)
            });
            places.collect::<Vec<_>>()
        });
        places.collect::<Vec<_>>()
    };
    assert_eq!(found("xobject-tagged-form"), []);
    assert_eq!(found("xobject-untagged-form-reused"), []);
    let again = |page, top| {
        let context = "The form is first painted on page 1".to_string();
        (
            "reused-form/tagged-content".to_string(),
            Some(page),
            top,
            context,
        )
    };
    let reused = found("xobject-tagged-form-reused");
    assert_eq!(reused, [again(1, 44), again(2, 54)]);
    let repeated = |top, place: &str| {
        let context = format!("Identifier {place}");
        let id = "file-syntax/marked-content-repeated".to_string();
        (id, Some(1), top, context)
    };
    let expected = [
        repeated(58, "2 is used again in the content of the page"),
        repeated(52, "0 is used again in the form 11 0"),
    ];
    assert_eq!(found("text-mcid-repeated"), expected);
}

/// A header cell that a data cell names in `/Headers` has to be a `TH` of the same table.
#[test]
fn headers_name_header_cells_of_the_table() {
    assert_eq!(findings_of("header-cells", "struct-table-headers-ids"), []);
    let unknown = |id: &str| ("unknown".to_string(), format!("/Headers names \"{id}\""));
    let found = findings_of("header-cells", "struct-table-headers-unknown");
    assert_eq!(found[0], unknown("other"));
    let found = findings_of("header-cells", "struct-table-headers-data-cell");
    assert_eq!(found, [unknown("first")]);
}

/// A finding says what a reader has to know to find and fix the problem: which font, which
/// text, or which parent element.
#[test]
fn findings_say_what_they_are_about() {
    for (name, id, expected) in [
        (
            "font-not-embedded",
            "font-embedding/not-embedded",
            "Font Helvetica",
        ),
        (
            "text-type0-cmap-mismatch",
            "cid-ordering/mismatch",
            "Font PaveBoxCID: \"Identity\" in the font and \"CustomOrd\" in the CMap",
        ),
        (
            "text-type0-cmap-mismatch",
            "cid-registry/mismatch",
            "Font PaveBoxCID: \"Adobe\" in the font and \"CustomReg\" in the CMap",
        ),
        (
            "text-type0-cmap-mismatch",
            "cid-supplement/too-low",
            "Font PaveBoxCID: 0 in the font and 2 in the CMap",
        ),
        (
            "text-type0-cmap-mismatch",
            "cmap-writing-mode/mismatch",
            "Font PaveBoxCID: 1 in the dictionary and 0 in the data",
        ),
        (
            "text-type0-no-cidtogidmap",
            "cid-to-gid-map/invalid",
            "Font PaveBoxCID",
        ),
        (
            "font-type0-unembedded-non-table118-cmap",
            "cmap-embedding/not-embedded",
            "Font PaveBoxCID: CMap \"CustomNonStandardCMap\"",
        ),
        (
            "font-type0-usecmap-custom-stream",
            "cmap-parent/not-predefined",
            "Font PaveBoxCID",
        ),
        (
            "text-nonsymbolic-tt-no-encoding",
            "truetype-encoding/unsupported",
            "Font PaveBox",
        ),
        (
            "text-symbolic-tt-encoding",
            "symbolic-truetype/has-encoding",
            "Font PaveBox",
        ),
        (
            "font-nonsymbolic-tt-non-agl",
            "truetype-glyph-names/unlisted",
            "Font PaveBox: \".notdef\", \"g5167\"",
        ),
        (
            "font-cmap-symbol",
            "unicode-mapping/unmapped",
            "Font PaveBox: character code 65",
        ),
        (
            "text-tounicode-nul",
            "unicode-mapping/invalid",
            "Font PaveBoxCID: character code 3",
        ),
        (
            "doc-title-path",
            "title-quality/looks-generated",
            "The title is \"C:\\Users\\fixture\\report.docx\"",
        ),
        (
            "doc-lang-primary-unknown",
            "document-language/unknown",
            "The catalog /Lang is \"abcde\"",
        ),
        (
            "doc-lang-invalid",
            "page-language/malformed",
            "The catalog /Lang is \"en_US!\"",
        ),
        (
            "struct-figure-alt-filename",
            "alt-quality/looks-generated",
            "The text is \"image001.png\"",
        ),
        (
            "annot-url-text-no-link",
            "url-text/no-link",
            "\"https://example.com/\"",
        ),
        (
            "struct-p-with-alt",
            "text-alt/present",
            "The alternative text is \"Alternate text\"",
        ),
        (
            "struct-note-duplicate-id",
            "note-id-unique/duplicate",
            "The /ID is \"dup-note\"",
        ),
        (
            "struct-toci-two-links",
            "toc-link/multiple",
            "The entry has 2 links",
        ),
        (
            "struct-li-two-bodies",
            "list-body/not-one",
            "The item has 2 LBody elements",
        ),
        (
            "tree-text-in-list",
            "content-placement/not-allowed",
            "In element L",
        ),
        (
            "annot-link-in-p",
            "link-tagging/wrong-element",
            "Link to \"https://example.com/\", in element P",
        ),
        (
            "tree-widget-in-p",
            "widget-tagging/wrong-element",
            "Field name, in element P",
        ),
        (
            "annot-field-not-tagged",
            "widget-tagging/untagged",
            "Field name",
        ),
        (
            "content-text-not-tagged",
            "content-tagging/untagged-text",
            "\"Untagged text.\"",
        ),
        (
            "content-artifact-text-body",
            "artifact-text/in-body",
            "\"This sentence is body text but marked as an artifact.\"",
        ),
        (
            "tree-annot-in-p",
            "annotation-tagging/wrong-element",
            "Square annotation, in element P",
        ),
        (
            "annot-square-not-tagged",
            "annotation-tagging/untagged",
            "Square annotation",
        ),
        (
            "link-not-tagged",
            "link-tagging/untagged",
            "Link to \"https://example.com/\"",
        ),
        (
            "annot-square-no-contents",
            "annotation-alt/missing",
            "Square annotation",
        ),
        ("tags-in-list", "nesting-P/not-allowed", "In element L"),
        (
            "tags-block-in-paragraph",
            "nesting-Sect/block-context",
            "In element P",
        ),
    ] {
        let report = Scanner::scan_bytes(&build(name), name, None).expect("scan");
        let issue = report.issues.iter().find(|issue| issue.id == id);
        let context = issue.and_then(|issue| issue.occurrences[0].context.as_deref());
        assert_eq!(context, Some(expected), "{name}: {id}");
    }
}

/// Types of a namespace mean what that namespace says (ISO 32000-2, 14.8.6), but not in a file that
/// says it is PDF/UA-1.
#[test]
fn types_have_namespaces() {
    let ids = |name: &str| {
        let report = Scanner::scan_bytes(&build(name), name, None).expect("scan");
        let ids = report.issues.iter().map(|issue| issue.id.clone());
        ids.collect::<Vec<_>>()
    };
    assert_eq!(ids("namespace-types"), ["note-reference/none"]);
    let report = Scanner::scan_bytes(&build("namespace-types-unmapped"), "", None).expect("scan");
    let unmapped = report
        .issues
        .iter()
        .filter(|i| i.id == "role-map-custom/unmapped");
    let unmapped: Vec<_> = unmapped
        .map(|issue| {
            let context = issue.occurrences[0].context.as_deref();
            (issue.caption.as_str(), context.expect("a namespace"))
        })
        .collect();
    assert_eq!(
        unmapped,
        [
            (
                "Custom structure type \"TOC\" is not mapped to a standard type",
                "The type is in the namespace \"http://iso.org/pdf2/ssn\" (Document/TOC)",
            ),
            (
                "Custom structure type \"text\" is not mapped to a standard type",
                "The type is in the namespace \"https://example.com/ns\"",
            ),
            (
                "Custom structure type \"caption\" is not mapped to a standard type",
                "The type is in the namespace \"http://www.w3.org/1999/xhtml\"",
            ),
        ]
    );
    let in_part_1 = ids("namespace-in-pdfua-1");
    let count = |id: &str| in_part_1.iter().filter(|found| *found == id).count();
    assert_eq!(count("role-map-custom/unmapped"), 4);
    assert_eq!(count("formula-alt/missing"), 1);
}

/// The size of a report does not depend on how often a picture is used.
#[test]
fn a_picture_has_one_preview() {
    use lopdf::{dictionary, Object, Stream};
    const PAGES: usize = 40;
    let mut d = fixture_suite::builder::Doc::new();
    let picture = dictionary! {
        "Type" => "XObject", "Subtype" => "Image", "Width" => 9, "Height" => 9,
        "ColorSpace" => "DeviceRGB", "BitsPerComponent" => 8, "Filter" => "DCTDecode"
    };
    let [first, second] = [0xd8, 0xd9].map(|byte| {
        let picture = Stream::new(picture.clone(), vec![byte; 30_000]);
        Object::from(d.d.add_object(picture))
    });
    for page in 0..PAGES {
        if page > 0 {
            d.add_page();
        }
        let picture = if page % 2 == 0 { &first } else { &second };
        d.resources[page].set("XObject", dictionary! { "Logo" => picture.clone() });
        d.draw(page, "q 90 0 0 90 72 600 cm /Logo Do Q");
    }
    let file = d.finish();
    let report = Scanner::scan_bytes(&file, "logo.pdf", None).expect("scan");
    let mut found = report.issues.iter();
    let issue = found.find(|i| i.id == "content-tagging/untagged-image");
    let places = &issue.expect("finding").occurrences;
    assert_eq!(places.len(), PAGES);
    let has_preview = |place: &Occurrence| {
        let snippet = place.snippet.as_ref().expect("snippet");
        snippet.image_data.is_some()
    };
    let with_preview: Vec<_> = places
        .iter()
        .filter(|place| has_preview(place))
        .map(|place| place.page_number)
        .collect();
    assert_eq!(with_preview, [Some(1), Some(2)]);
    assert!(serde_json::to_string(&report).unwrap().len() < 100_000);

    struct NoPreviews;
    impl pave_core::hooks::ScanHooks for NoPreviews {
        fn wants_image_previews(&self) -> bool {
            false
        }
    }
    let report = Scanner::scan_bytes_with_hooks(&file, "logo.pdf", None, &NoPreviews);
    let json = serde_json::to_string(&report.expect("scan")).unwrap();
    assert!(!json.contains("imageData"));
}

/// A coordinate can be too large for a number in a report.
#[test]
fn reports_with_huge_coordinates_can_be_read_back() {
    use lopdf::dictionary;
    let mut d = fixture_suite::cases::basic();
    let link = dictionary! {
        "Subtype" => "Link", "Rect" => vec![0.into(), 0.into(), 777.into(), 10.into()],
        "Contents" => fixture_suite::builder::text_string("Example"),
    };
    d.annot(0, link, None);
    let huge = format!("{}.0", "9".repeat(310));
    let file = d.finish();
    // The offsets in the file are wrong then, so it is repaired.
    let at = file.windows(4).position(|part| part == b" 777").unwrap();
    let file = [&file[..=at], huge.as_bytes(), &file[at + 4..]].concat();
    let report = Scanner::scan_bytes(&file, "huge.pdf", None).expect("scan");
    let mut found = report.issues.iter();
    let issue = found.find(|i| i.id == "link-tagging/untagged");
    let places = &issue.expect("finding").occurrences;
    assert!(places.iter().all(|place| place.bounds.is_none()));
    let json = serde_json::to_string(&report).unwrap();
    serde_json::from_str::<pave_core::ScanReport>(&json).expect("a report");
}

#[test]
fn document_titles_identify_the_subject() {
    let source = "title-quality/looks-generated";
    let placeholder = "title-quality/placeholder";
    assert_eq!(listed(source, "doc-title-autogenerated").len(), 1);
    assert_eq!(listed(placeholder, "doc-title-placeholder").len(), 1);
    let check = |info: &str, xmp: Option<&str>| {
        let mut doc = fixture_suite::builder::Doc::new();
        doc.meta.title = Some(info.into());
        doc.meta.xmp_title = xmp.map(str::to_owned);
        let report = Scanner::scan_bytes(&doc.finish(), "sample.pdf", None).unwrap();
        let mut found = Vec::new();
        for issue in report
            .issues
            .iter()
            .filter(|i| i.id.starts_with("title-quality/"))
        {
            assert_eq!(issue.status, "warning");
            assert_eq!(issue.standards, ["quality"]);
            found.push(issue.id.clone());
        }
        found
    };
    for title in [
        "Microsoft Word - Public meeting notes.rtf",
        "Board meeting_April_2026.DOCX",
        "Project.graffle",
    ] {
        assert_eq!(check(title, None), [source], "{title}");
    }
    for title in [
        "Untitled",
        "Untitled design",
        "Untitled document",
        "Untitled presentation",
        "Présentation PowerPoint",
        "PowerPoint   Presentation",
        "Title of your event",
        "Paper Title (use style: paper title)",
    ] {
        assert_eq!(
            check("Spring concert", Some(title)),
            [placeholder],
            "{title}"
        );
    }
    for title in [
        "PowerPoint Presentation Skills",
        "Review of Untitled",
        "Untitled (1975)",
        "Microsoft Word - Keyboard shortcuts",
        "How to open a .docx",
        "Read Budget.docx",
        "Read Budget_2026.docx",
        "Annual Report",
        "M-23-06",
        "PCTF",
        "Title of your event registration form",
    ] {
        assert!(check("Untitled", Some(title)).is_empty(), "{title}");
    }
}

/// The places of a finding in the named fixture, as they are in the report.
fn listed(id: &str, name: &str) -> Vec<serde_json::Value> {
    let report = Scanner::scan_bytes(&build(name), name, None).expect("scan");
    let issues = report.issues.iter().filter(|issue| issue.id == id);
    issues
        .flat_map(|issue| &issue.occurrences)
        .map(|found| serde_json::to_value(found).unwrap())
        .collect()
}

/// A place in a report as page, left, bottom, right and top, in whole points.
fn whole(place: &serde_json::Value) -> [i64; 5] {
    let side = |name: &str| place["bounds"][name].as_f64().expect("bounds").round() as i64;
    let page = place["pageNumber"].as_i64().expect("a page");
    [
        page,
        side("left"),
        side("bottom"),
        side("right"),
        side("top"),
    ]
}

/// The box of a finding covers what is on its own page only. The report names the other pages that
/// the element is on, and where it is there.
#[test]
fn elements_have_a_box_on_each_of_their_pages() {
    let found = listed("table-cells/missing", "place-table-two-pages");
    let [table] = found.as_slice() else {
        panic!("{found:?}");
    };
    let element = &table["element"];
    let [next] = element["otherPages"].as_array().unwrap().as_slice() else {
        panic!("{element}");
    };
    assert_eq!(whole(table), [1, 470, 68, 539, 80]);
    assert_eq!(whole(next), [2, 45, 688, 114, 700]);
    assert_eq!(element["path"], "Document/Table");
    assert_eq!(element["pageCount"], 2);
}

/// A finding about a structure element says which one it is, in fields of its own.
#[test]
fn findings_name_their_structure_element() {
    let name = "place-figure-lines";
    let found = listed("figure-alt/missing", name);
    let [figure] = found.as_slice() else {
        panic!("{found:?}");
    };
    // The lines are 4 points wide.
    assert_eq!(whole(figure), [1, 98, 398, 302, 602]);
    let element = &figure["element"];
    assert_eq!(element["path"], "Document/Figure");
    assert_eq!(element["pageCount"], serde_json::Value::Null);
    let object = u32::try_from(element["objectNumber"].as_u64().unwrap()).unwrap();
    let doc = lopdf::Document::load_mem(&build(name)).unwrap();
    let object = doc.get_dictionary((object, 0)).unwrap();
    assert_eq!(object.get(b"S").unwrap().as_name().unwrap(), b"Figure");
}

/// Paths on a page have a place each, up to a limit for each page. All of them are counted.
#[test]
fn untagged_paths_have_places() {
    let (id, name) = ("content-tagging/untagged-path", "place-line-art");
    let found: Vec<_> = listed(id, name).iter().map(whole).collect();
    assert_eq!(found[..2], [[1, 99, 499, 301, 501], [1, 72, 400, 77, 405]]);
    let on_page = |page| found.iter().filter(|place| place[0] == page).count();
    assert_eq!((on_page(1), on_page(2)), (50, 1_000));
    let report = Scanner::scan_bytes(&build(name), name, None).unwrap();
    let issue = report.issues.iter().find(|issue| issue.id == id).unwrap();
    assert_eq!(issue.occurrence_count, 1_150);
}

/// Two findings in one place are two entries if they are about different things.
#[test]
fn findings_in_one_place_are_told_apart() {
    let found = listed("link-tagging/untagged", "place-links");
    let contexts: Vec<_> = found.iter().map(|place| &place["context"]).collect();
    assert_eq!(contexts.len(), 2, "{contexts:?}");
    assert_ne!(contexts[0], contexts[1]);
    assert_eq!(whole(&found[0]), whole(&found[1]));
}

/// Content in a form that is turned has the smallest upright box around it.
#[test]
fn turned_content_has_a_box_around_it() {
    // Six glyphs of 12 points each, from 4 points below the line to 16 above it.
    let text = listed("content-tagging/untagged-text", "place-turned-form");
    assert_eq!(whole(&text[0]), [1, 289, 197, 354, 262]);
    let path = listed("content-tagging/untagged-path", "place-turned-form");
    assert_eq!(whole(&path[0]), [1, 251, 235, 335, 320]);
    let image = listed("content-tagging/untagged-image", "place-turned-form");
    assert_eq!(whole(&image[0]), [1, 215, 271, 300, 356]);
}

/// The sides of a box are in order and have at most three decimals.
#[test]
fn boxes_are_in_order() {
    let found = listed("annotation-tagging/untagged", "annot-inverted-rect");
    let bounds = &found[0]["bounds"];
    let side = |name: &str| bounds[name].as_f64().unwrap();
    assert!(side("left") < side("right") && side("bottom") < side("top"));
}

/// Links that differ from the text around them only by a similar colour (WCAG 2.2, 1.4.1).
#[test]
fn links_need_more_than_a_similar_colour() {
    let found = listed("link-color/similar", "link-color-similar");
    let texts: Vec<&str> = found
        .iter()
        .map(|place| {
            let context = place["context"].as_str().unwrap();
            let start = "Contrast ratio 1.31:1 to the text around it (minimum 3.0:1): ";
            context.strip_prefix(start).expect(context)
        })
        .collect();
    let expected = [
        "\"this guide\"",
        "\"the end\"",
        "\"Our start\"",
        "\"underlined text\"",
        "\"a white border\"",
        "\"3\"",
        "\"long words\"",
        "\"upwards\"",
    ];
    assert_eq!(texts, expected);
    assert_eq!(found[0]["element"]["path"], "Document/P[2]/Link");
    assert_eq!(whole(&found[0]), [1, 158, 617, 230, 630]);
    for name in ["link-color-signs", "link-color-elsewhere"] {
        let found = listed("link-color/similar", name);
        assert!(found.is_empty(), "{name}: {found:?}");
    }
}

#[test]
fn unstyled_uri_links_in_styled_lists_are_flagged() {
    let found = listed("link-color/unstyled", "link-color-unstyled");
    assert_eq!(found.len(), 4, "{found:?}");
    let paths: Vec<&str> = found
        .iter()
        .map(|f| f["element"]["path"].as_str().unwrap_or(""))
        .collect();
    assert_eq!(
        paths,
        vec![
            "Document/L/LI[4]/LBody/Link",
            "Document/P[2]/Link",
            "Document/P[3]/Link",
            "Document/P[4]/Link",
        ]
    );
    let ctx0 = found[0]["context"].as_str().unwrap_or("");
    assert!(ctx0.contains("\"Quarterly appendix\""), "{ctx0}");
    let ctx1 = found[1]["context"].as_str().unwrap_or("");
    assert!(ctx1.contains("\"policy guidance\""), "{ctx1}");
    let ctx2 = found[2]["context"].as_str().unwrap_or("");
    assert!(ctx2.contains("\"XML Form Template\""), "{ctx2}");
    let ctx3 = found[3]["context"].as_str().unwrap_or("");
    assert!(ctx3.contains("\"global digital health\""), "{ctx3}");
    for name in ["link-color-unstyled-controls", "link-color-signs"] {
        let hits = listed("link-color/unstyled", name);
        assert!(hits.is_empty(), "{name}: {hits:?}");
    }
    // `link-color-elsewhere` has one black external URI link embedded directly inside plain prose;
    // its standalone link, list entry, leaders, index numbers, and TOC entry stay quiet.
    let elsewhere = listed("link-color/unstyled", "link-color-elsewhere");
    assert_eq!(elsewhere.len(), 1, "{elsewhere:?}");
    assert!(
        elsewhere[0]["context"]
            .as_str()
            .unwrap_or("")
            .contains("\"as black as the rest\""),
        "{elsewhere:?}"
    );
}

/// A visible local link with no destination needs review at the link on the page.
#[test]
fn missing_link_destinations_are_quality_warnings() {
    let id = "link-destination/missing";
    let name = "link-destination-missing";
    let report = Scanner::scan_bytes(&build(name), name, None).unwrap();
    let issue = report.issues.iter().find(|issue| issue.id == id).expect(id);
    assert_eq!(issue.status, "warning");
    assert_eq!(issue.standards, ["quality"]);
    assert_eq!(issue.occurrence_count, 5);
    let bottoms: Vec<_> = issue
        .occurrences
        .iter()
        .map(|place| {
            assert_eq!(place.page_number, Some(1));
            place.bounds.expect("link rectangle").bottom
        })
        .collect();
    assert_eq!(bottoms, [617.0, 593.0, 569.0, 545.0, 357.0]);
    assert!(listed(id, "link-destination-other").is_empty());
    // The table of contents has its own, more specific warning.
    assert!(listed(id, "tags-toci-targets").is_empty());
    assert_eq!(
        places(id, "link-destination-named"),
        [(1, 72, 617), (1, 72, 569), (1, 72, 521), (1, 72, 473)]
    );
    assert!(listed(id, "link-destination-incomplete").is_empty());
}

/// The clickable areas of a Link together cover the text that its tag names.
#[test]
fn links_cover_their_tagged_text() {
    let id = "link-area/partial";
    let found = listed(id, "link-area-partial");
    assert_eq!(found.len(), 2, "{found:?}");
    assert_eq!(whole(&found[0]), [1, 130, 618, 187, 630]);
    assert_eq!(whole(&found[1]), [1, 72, 562, 151, 574]);
    for (place, path) in found
        .iter()
        .zip(["Document/P[2]/Link", "Document/P[3]/Link"])
    {
        assert_eq!(place["element"]["path"], path);
    }
    for name in ["link-area-complete", "link-color-similar"] {
        let found = listed(id, name);
        assert!(found.is_empty(), "{name}: {found:?}");
    }
}

/// A placeholder tells nothing about a figure or a field. Whether other texts fit needs a person.
#[test]
fn placeholders_are_no_descriptions() {
    let contexts = |id: &str, name: &str| -> Vec<String> {
        let found = listed(id, name).into_iter();
        found
            .map(|place| place["context"].as_str().unwrap().to_string())
            .collect()
    };
    assert_eq!(
        contexts("alt-quality/placeholder", "text-alt-placeholders"),
        [
            "The text is \"image\"",
            "The text is \"Figure 2\"",
            "The text is \"Insert alt text here\"",
            "The text is \".\""
        ]
    );
    assert_eq!(
        contexts("alt-quality/placeholder", "text-alt-placeholders-more"),
        [
            "The text is \"Chart\"",
            "The text is \"Diagram\"",
            "The text is \"Thumbnail Image\"",
            "The text is \"Cattura10\"",
        ]
    );
    assert_eq!(
        contexts("alt-quality/looks-generated", "text-alt-placeholders-more"),
        [
            "The text is \"Screenshot 2026-01-01 at 10.00.00.png\"",
            "The text is \"quarterly results (2).jpg\"",
        ]
    );
    assert_eq!(
        contexts("alt-quality/placeholder", "text-alt-placeholders-controls"),
        Vec::<String>::new()
    );
    assert_eq!(
        contexts(
            "alt-quality/looks-generated",
            "text-alt-placeholders-controls"
        ),
        Vec::<String>::new()
    );
    assert_eq!(
        contexts("field-name-quality/placeholder", "annot-field-placeholders"),
        [
            "The name is \"undefined\"",
            "The name is \".\"",
            "The name is \"topmostSubform[0].Page1[0].f1_01[0]\""
        ]
    );
    assert_eq!(
        contexts(
            "field-name-quality/placeholder",
            "annot-field-placeholders-more"
        ),
        [
            "The name is \"DropDownList1\"",
            "The name is \"LijstKeuzerondje\"",
            "The name is \"1\"",
            "The name is \"[2]\"",
        ]
    );
    assert_eq!(
        contexts(
            "field-name-quality/placeholder",
            "annot-field-placeholders-controls"
        ),
        Vec::<String>::new()
    );
    assert_eq!(
        contexts(
            "field-name-quality/placeholder",
            "annot-field-matching-label"
        ),
        ["The name is \"Combo box\"", "The name is \"1\""]
    );
    for name in [
        "text-alt-placeholders",
        "text-alt-placeholders-more",
        "text-alt-placeholders-controls",
        "annot-field-placeholders",
        "annot-field-placeholders-more",
        "annot-field-placeholders-controls",
    ] {
        for standard in ["pdfua", "wcag"] {
            assert_eq!(failures(name, standard), Vec::<String>::new(), "{name}");
        }
    }
    let gibberish = contexts("alt-quality/placeholder", "text-alt-gibberish");
    assert!(gibberish.is_empty());
}

#[test]
fn decorative_text_is_flagged_without_affecting_controls() {
    assert_eq!(listed("decorative-text/rule", "decorative-text").len(), 2);
    assert_eq!(
        listed("decorative-text/fill-in", "decorative-text").len(),
        1
    );
    assert_eq!(
        listed("decorative-text/leaders", "decorative-text").len(),
        2
    );
    assert!(findings_of("decorative-text", "decorative-text-controls").is_empty());
    for name in ["decorative-text", "decorative-text-controls"] {
        for standard in ["pdfua", "wcag"] {
            assert_eq!(failures(name, standard), Vec::<String>::new(), "{name}");
        }
    }
}

#[test]
fn spaced_text_letters_are_flagged_without_affecting_controls() {
    assert_eq!(
        listed("spaced-text/letters", "spaced-text-letters").len(),
        2
    );
    assert!(findings_of("spaced-text", "spaced-text-letters-controls").is_empty());
    for name in ["spaced-text-letters", "spaced-text-letters-controls"] {
        for standard in ["pdfua", "wcag"] {
            assert_eq!(failures(name, standard), Vec::<String>::new(), "{name}");
        }
    }
}

#[test]
fn struck_text_is_flagged_without_affecting_controls() {
    assert_eq!(
        listed("struck-text/unmarked", "struck-text-unmarked").len(),
        3
    );
    assert!(findings_of("struck-text", "struck-text-controls").is_empty());
    for name in ["struck-text-unmarked", "struck-text-controls"] {
        for standard in ["pdfua", "wcag"] {
            assert_eq!(failures(name, standard), Vec::<String>::new(), "{name}");
        }
    }
}

#[test]
fn drawn_checkboxes_are_flagged_without_affecting_controls() {
    assert_eq!(
        listed(
            "drawn-checkbox/no-alternative",
            "drawn-checkbox-no-alternative"
        )
        .len(),
        4
    );
    assert!(findings_of("drawn-checkbox", "drawn-checkbox-controls").is_empty());
    for name in ["drawn-checkbox-no-alternative", "drawn-checkbox-controls"] {
        for standard in ["pdfua", "wcag"] {
            assert_eq!(failures(name, standard), Vec::<String>::new(), "{name}");
        }
    }
}

#[test]
fn drawn_icon_stacked_glyphs_are_flagged_without_affecting_controls() {
    assert_eq!(
        listed("drawn-icon/stacked-glyphs", "drawn-icon-stacked-glyphs").len(),
        3
    );
    assert!(findings_of("drawn-icon", "drawn-icon-controls").is_empty());
    for name in ["drawn-icon-stacked-glyphs", "drawn-icon-controls"] {
        for standard in ["pdfua", "wcag"] {
            assert_eq!(failures(name, standard), Vec::<String>::new(), "{name}");
        }
    }
}

#[test]
fn column_merged_headings_are_flagged_without_affecting_controls() {
    let found = listed("heading-text/in-text", "heading-text-column-merged");
    let contexts: Vec<&str> = found.iter().filter_map(|o| o["context"].as_str()).collect();
    assert_eq!(
        contexts,
        vec![
            "\"EASTERN WOODLAND SPECIES\" is bold",
            "\"SHARED WETLAND SPECIES\" is bold",
            "\"WESTERN COASTAL SPECIES\" is bold",
            "\"SUBALPINE CONIFER SPECIES HIGH ELEVATION GROUP\" is bold",
        ]
    );
    assert!(findings_of("heading-text", "heading-text-column-merged-controls").is_empty());
    for name in [
        "heading-text-column-merged",
        "heading-text-column-merged-controls",
    ] {
        for standard in ["pdfua", "wcag"] {
            assert_eq!(failures(name, standard), Vec::<String>::new(), "{name}");
        }
    }
}

#[test]
fn widget_subcaption_is_not_flagged_as_heading() {
    let found = listed(
        "heading-text/in-paragraph",
        "heading-text-widget-subcaption",
    );
    let contexts: Vec<&str> = found.iter().filter_map(|o| o["context"].as_str()).collect();
    assert_eq!(contexts, vec!["\"Certification Statement\" is bold"]);
    for standard in ["pdfua", "wcag"] {
        assert_eq!(
            failures("heading-text-widget-subcaption", standard),
            Vec::<String>::new()
        );
    }
}

/// The pictures behind the texts are read in every format, and give a contrast.
#[test]
fn texts_on_pictures_have_a_contrast() {
    let places = listed("text-contrast/below-aa", "contrast-picture-formats");
    assert_eq!(places.len(), 14);
    let found = findings_of("text-contrast", "contrast-picture-formats");
    assert!(
        !found.iter().any(|(id, _)| id == "not-checked"),
        "{found:?}"
    );
}

/// The larger document of the comparison with WebAssembly reaches what only larger files do.
#[test]
fn the_larger_document_reaches_the_limits() {
    use fixture_suite::large;
    let pdf = large::document();
    let report = Scanner::scan_bytes(&pdf, "large.pdf", None).expect("scan");
    let most = |id: &str| {
        let issue = report.issues.iter().find(|issue| issue.id == id);
        let issue = issue.unwrap_or_else(|| panic!("no {id}"));
        (issue.occurrence_count, issue.occurrences.len())
    };
    let untagged = most("content-tagging/untagged-text");
    assert_eq!(untagged, (large::UNTAGGED, large::UNTAGGED));
    let (figures, listed) = most("figure-alt/missing");
    assert!(figures > large::FIGURES, "{figures}");
    assert!(listed < figures, "{listed}");

    let leaves = pave_core::leaf_export::extract_page_leaves(&pdf, None, None).expect("leaves");
    let shapes = &leaves.pages[1];
    assert_eq!(
        shapes.leaf_count + shapes.leaves_left_out,
        large::SHAPES + 2
    );
    assert!(shapes.leaves_left_out > 0);
}
