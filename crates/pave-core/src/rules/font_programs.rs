// Copyright 2026 Matias Miranda Noriega (NullPtrError)
// SPDX-License-Identifier: MPL-2.0

//! Checks that compare a font dictionary with the embedded font program (ISO 14289-1, 7.21.4 to
//! 7.21.8): the glyphs that the text needs, their widths, the lists of glyphs in a subset, and the
//! character maps of TrueType fonts. Also whether `/ToUnicode` gives glyphs the characters that the
//! program has for them.
//!
//! A finding needs proof. What a program, an encoding or a character map does not answer in a way
//! that is read here is left out, and a font whose program cannot be read gives a warning.

use super::fonts::{invisible, resolve_direct_font};
use super::part_2::is_private_use;
use crate::collector::{IssueCollector, NOT_CHECKED};
use crate::content_model::{LeafKind, PageContent};
use crate::fasthash::{FastMap, FastSet};
use crate::font_program::truetype::{Cmap, TrueType};
use crate::font_program::{cff::Cff, FontProgram, Format};
use crate::font_values::FontValues;
use crate::letters::{fits, is_evidence};
use crate::models::{quoted, Occurrence};
use crate::pdf_utils::*;
use crate::standard_fonts::{MAC_ROMAN_ENCODING, STANDARD_ENCODING, WIN_ANSI_ENCODING};
use crate::structure_model::StructureModel;
use crate::text::GlyphText;
use lopdf::{Dictionary, Document, Object, ObjectId, Stream};
use std::cell::{Cell, OnceCell, RefCell};
use std::sync::Arc;
use unicode_normalization::UnicodeNormalization;

const UA: &[&str] = &["pdfua"];

/// Bytes of font programs that one scan decompresses.
const MAX_PROGRAM_BYTES: usize = 512 << 20;
/// Largest difference between two widths that count as the same, in thousandths of the text size.
const WIDTH_TOLERANCE: f64 = 1.;
/// Character codes that a finding names.
const NAMED_CODES: usize = 5;
/// Codes in the character maps of one font program, and of all programs of a scan, that are read to
/// find the characters of its glyphs. Large fonts have 65,535 glyphs.
const MAX_MAPPED_CODES: usize = 1 << 18;
const MAX_MAPPED_CODES_OF_SCAN: usize = 1 << 24;

/// Where a text string is: page, leaf and string.
type Place = (usize, usize, usize);

/// A character code that the document shows with one font.
struct UsedCode {
    code: u32,
    place: Place,
    /// The first place where the text is not in the invisible rendering mode.
    painted: Option<Place>,
}

struct UsedFont<'a> {
    font: &'a Dictionary,
    /// Unless it is a direct object.
    id: Option<Arc<str>>,
    codes: Vec<UsedCode>,
}

/// A finding for one font.
struct Finding {
    id: &'static str,
    caption: &'static str,
    status: &'static str,
    place: Place,
    detail: String,
}

/// What the checks of one font found.
#[derive(Default)]
struct Outcome {
    passed: usize,
    findings: Vec<Finding>,
    wrong_codes: FastMap<u32, WrongLetters>,
    /// Character codes whose `/ToUnicode` maps to `U+F020` (normally a blank symbol-font space)
    /// even though the embedded TrueType glyph draws a visible outline.
    outlined_pua_blanks: FastSet<u32>,
}

/// The codes of a font that `/ToUnicode` gives other letters than the font program.
pub struct OtherLetters {
    font: Arc<str>,
    label: String,
    codes: FastMap<u32, WrongLetters>,
    outlined_pua_blanks: FastSet<u32>,
}

struct WrongLetters {
    /// What the font program says.
    own: Arc<str>,
    /// What `/ToUnicode` says.
    given: GlyphText,
    /// Whether `given` cannot be right. Otherwise a person has to look.
    is_certain: bool,
}

/// What a font program says about a glyph by its name.
#[derive(Default)]
struct Named {
    text: Option<Arc<str>>,
    letters: Option<Letters>,
}

/// A code whose text the font program does not confirm.
struct Unconfirmed {
    code: u32,
    glyph: u32,
    name: Option<Arc<str>>,
    given: GlyphText,
}

/// What a glyph stands for that has a certain kind of wrong letters.
enum Letters {
    /// Several Latin letters in one glyph, such as `fi`.
    Ligature(Arc<str>),
    /// A Greek letter, and the Latin one with its code in the encoding of the Symbol font.
    Greek(Arc<str>, char),
}

impl Letters {
    fn of(text: &str) -> Option<Self> {
        let symbols = crate::encodings::symbol();
        let mut latin = ('A'..='Z').chain('a'..='z');
        if let Some(latin) = latin.find(|&c| symbols[c as usize] == Some(text)) {
            return Some(Self::Greek(text.into(), latin));
        }
        let letters = plain(text);
        let is_ligature = letters.len() > 1 && letters.bytes().all(|b| b.is_ascii_alphabetic());
        is_ligature.then(|| Self::Ligature(letters.into()))
    }

    fn text(&self) -> &Arc<str> {
        match self {
            Self::Ligature(text) | Self::Greek(text, _) => text,
        }
    }

    /// Whether `given` cannot be right for the glyph: it has only some letters of the ligature, or
    /// is the Latin letter in place of the Greek one.
    ///
    /// Other differences prove nothing. Names of glyphs can be made up, and scripts whose letters
    /// are joined have several values for the same glyph.
    fn differ_from(&self, given: &str) -> bool {
        match self {
            Self::Ligature(own) => {
                let given = plain(given);
                let mut parts = own.as_bytes().windows(given.len().max(1));
                !given.is_empty()
                    && given.len() < own.len()
                    && parts.any(|part| part.eq_ignore_ascii_case(given.as_bytes()))
            }
            Self::Greek(_, latin) => given.chars().eq([*latin]),
        }
    }
}

/// A character that no reader can make sense of.
fn says_nothing(c: char) -> bool {
    is_private_use(c) || matches!(c, '\0' | '\u{FFFD}' | '\u{FEFF}' | '\u{FFFE}' | '\u{FFFF}')
}

/// The text with its ligatures and other compatibility characters taken apart.
fn plain(text: &str) -> String {
    text.nfkd().collect()
}

fn check_program_group(
    scan: &Scan<'_>,
    fonts: &[UsedFont<'_>],
    sources: &[Option<Source<'_>>],
    group: &[usize],
    limit: usize,
) -> (Vec<(usize, Outcome)>, usize) {
    let stream = sources[group[0]].as_ref().expect("filtered").program;
    let data = stream.plain_content_and_completeness(limit);
    let is_over_limit = matches!(
        data,
        Err(lopdf::Error::Decompress(
            lopdf::DecompressError::MemoryLimitExceeded { .. }
        ))
    );
    let data = data.ok();
    let bytes = data.as_ref().map_or(0, |(data, _)| data.len());
    let format = data.as_ref().and_then(|(data, _)| Format::of(data));
    // A program that is not all there would seem to lack glyphs.
    let program = data
        .as_ref()
        .filter(|(_, complete)| *complete)
        .and_then(|(data, _)| FontProgram::parse(data))
        .map(Program::new);
    let mut results = Vec::with_capacity(group.len());
    for &i in group {
        let source = sources[i].as_ref().expect("filtered");
        let mut outcome = match &program {
            Some(program) => check_font(scan, &fonts[i], source, program),
            None => Outcome {
                findings: vec![Finding {
                    id: "font-program/not-checked",
                    caption: if is_over_limit {
                        "Embedded font program is too large and was not checked"
                    } else {
                        "Embedded font program cannot be read and was not checked"
                    },
                    status: NOT_CHECKED,
                    place: fonts[i].codes[0].place,
                    detail: String::new(),
                }],
                ..Outcome::default()
            },
        };
        if let Some(format) = format {
            let place = fonts[i].codes[0].place;
            let found = other_format(scan.doc, source, format, place);
            outcome.findings.extend(found);
        }
        results.push((i, outcome));
    }
    (results, bytes)
}

pub fn check_font_programs(
    doc: &Document,
    pages: &[PageContent],
    values: &FontValues,
    collector: &mut IssueCollector,
) -> Vec<OtherLetters> {
    let fonts = used_fonts(doc, pages);
    let sources: Vec<Option<Source>> = fonts.iter().map(|f| Source::of(doc, f.font)).collect();
    // Fonts that share a program follow each other, so that it is read once.
    let mut order: Vec<usize> = (0..fonts.len()).filter(|&i| sources[i].is_some()).collect();
    order.sort_by_key(|&i| sources[i].as_ref().map(|s| s.program_id));
    let mut outcomes: Vec<Outcome> = fonts.iter().map(|_| Outcome::default()).collect();
    let same = |a: &usize, b: &usize| {
        let id = |i: usize| sources[i].as_ref().and_then(|s| s.program_id);
        id(*a).is_some() && id(*a) == id(*b)
    };
    let groups: Vec<&[usize]> = order.chunk_by(same).collect();

    #[cfg_attr(target_arch = "wasm32", allow(unused_mut))]
    let mut parallel_done = false;
    #[cfg(not(target_arch = "wasm32"))]
    if groups.len() >= 2 {
        let workers = std::thread::available_parallelism()
            .map_or(1, usize::from)
            .clamp(1, 8)
            .min(groups.len());
        if workers >= 2 {
            use std::sync::atomic::{AtomicUsize, Ordering};
            type GroupOutcome = (Vec<(usize, Outcome)>, usize, usize);
            let next = AtomicUsize::new(0);
            let real_parser = lopdf::real_parser();
            let group_results: Vec<GroupOutcome> = std::thread::scope(|scope| {
                let mut handles = Vec::with_capacity(workers);
                for _ in 0..workers {
                    handles.push(scope.spawn(|| {
                        lopdf::set_real_parser(real_parser);
                        let mut mine = Vec::new();
                        loop {
                            let idx = next.fetch_add(1, Ordering::Relaxed);
                            if idx >= groups.len() {
                                break;
                            }
                            let local_scan = Scan {
                                doc,
                                values,
                                codes_left: Cell::new(MAX_MAPPED_CODES_OF_SCAN),
                            };
                            let (res, bytes) = check_program_group(
                                &local_scan,
                                &fonts,
                                &sources,
                                groups[idx],
                                MAX_AUX_DECOMPRESSED_BYTES,
                            );
                            let codes_used = MAX_MAPPED_CODES_OF_SCAN - local_scan.codes_left.get();
                            mine.push((res, bytes, codes_used));
                        }
                        mine
                    }));
                }
                let mut all = Vec::with_capacity(groups.len());
                for h in handles {
                    all.extend(h.join().expect("font program worker panicked"));
                }
                all
            });
            let total_bytes: usize = group_results
                .iter()
                .fold(0usize, |acc, (_, b, _)| acc.saturating_add(*b));
            let total_codes: usize = group_results
                .iter()
                .fold(0usize, |acc, (_, _, c)| acc.saturating_add(*c));
            // Parallel results are provably identical to sequential whenever neither global cap
            // could have been reached by any earlier group.
            if total_bytes.saturating_add(MAX_AUX_DECOMPRESSED_BYTES) <= MAX_PROGRAM_BYTES
                && total_codes <= MAX_MAPPED_CODES_OF_SCAN
            {
                for (res, _, _) in group_results {
                    for (i, outcome) in res {
                        outcomes[i] = outcome;
                    }
                }
                parallel_done = true;
            }
        }
    }

    if !parallel_done {
        let scan = Scan {
            doc,
            values,
            codes_left: Cell::new(MAX_MAPPED_CODES_OF_SCAN),
        };
        let mut left = MAX_PROGRAM_BYTES;
        for group in groups {
            let limit = left.min(MAX_AUX_DECOMPRESSED_BYTES);
            let (res, bytes) = check_program_group(&scan, &fonts, &sources, group, limit);
            left = left.saturating_sub(bytes);
            for (i, outcome) in res {
                outcomes[i] = outcome;
            }
        }
    }
    let mut other_letters = Vec::new();
    for (font, outcome) in fonts.iter().zip(outcomes) {
        for _ in 0..outcome.passed {
            collector.record_pass(UA);
        }
        if let Some(id) = font
            .id
            .clone()
            .filter(|_| !outcome.wrong_codes.is_empty() || !outcome.outlined_pua_blanks.is_empty())
        {
            other_letters.push(OtherLetters {
                font: id,
                label: super::fonts::font_label(doc, font.font),
                codes: outcome.wrong_codes,
                outlined_pua_blanks: outcome.outlined_pua_blanks,
            });
        }
        for finding in outcome.findings {
            let (page, leaf, string) = finding.place;
            let page = &pages[page];
            let mut occurrence =
                Occurrence::at(Some(page.page_number), page.text_at(leaf).bounds(string));
            let label = super::fonts::font_label(doc, font.font);
            occurrence.context = Some(if finding.detail.is_empty() {
                label
            } else {
                format!("{label}: {}", finding.detail)
            });
            collector.add_issue(finding.id, finding.caption, finding.status, UA, occurrence);
        }
    }
    other_letters
}

/// Reports fonts with wrong letters, each at the first of them that readers get as text.
pub fn check_other_letters(
    model: &StructureModel,
    pages: &[PageContent],
    fonts: &[OtherLetters],
    collector: &mut IssueCollector,
) {
    if fonts.is_empty() {
        return;
    }
    /// The first wrong letters of a font that are read, and where.
    #[derive(Default)]
    struct Read<'a> {
        found: Vec<&'a WrongLetters>,
        first: Option<Occurrence>,
    }
    // Those that a person has to look at, and those that are certain.
    let mut read: Vec<[Read; 2]> = fonts.iter().map(|_| Default::default()).collect();
    let by_id: FastMap<&str, usize> = fonts.iter().map(|f| &*f.font).zip(0..).collect();
    for page in pages {
        let mut last: Option<(*const _, bool, Option<bool>)> = None;
        for leaf in page.leaves.iter().filter(|l| l.kind == LeafKind::Text) {
            let font = leaf.font_object.as_deref().and_then(|id| by_id.get(id));
            let Some(&font) = font.filter(|_| !leaf.artifact) else {
                continue;
            };
            let (codes, outlined_blanks, read) = (
                &fonts[font].codes,
                &fonts[font].outlined_pua_blanks,
                &mut read[font],
            );
            let want_wrong = !read.iter().all(|read| read.found.len() == NAMED_CODES);
            let want_blank = !outlined_blanks.is_empty() && !invisible(leaf);
            if !want_wrong && !want_blank {
                continue;
            }
            let marks = Arc::as_ptr(&leaf.marks);
            let (is_replaced, mut alt_or_label) = match last {
                Some((known, is_replaced, alt_or_label)) if std::ptr::eq(known, marks) => {
                    (is_replaced, alt_or_label)
                }
                _ => (super::text::is_replaced(model, &leaf.marks), None),
            };
            if is_replaced {
                last = Some((marks, true, alt_or_label));
                continue;
            }
            let skip_pua = if want_blank {
                *alt_or_label
                    .get_or_insert_with(|| super::text::is_alt_or_label(model, &leaf.marks))
            } else {
                true
            };
            last = Some((marks, false, alt_or_label));
            for (string, glyphs) in leaf.strings.iter().enumerate() {
                let glyphs = glyphs.unwrap_or_default();
                let mut hit_outlined_blank = false;
                let mut has_other_pua = false;
                for glyph in glyphs {
                    if want_wrong {
                        if let Some(wrong) = codes.get(&glyph.code) {
                            let Read { found, first } = &mut read[usize::from(wrong.is_certain)];
                            first.get_or_insert_with(|| {
                                Occurrence::at(Some(page.page_number), leaf.bounds(string))
                            });
                            let is_same =
                                |f: &&WrongLetters| f.own == wrong.own && *f.given == *wrong.given;
                            if found.len() < NAMED_CODES && !found.iter().any(is_same) {
                                found.push(wrong);
                            }
                        }
                    }
                    if !skip_pua {
                        if outlined_blanks.contains(&glyph.code) {
                            hit_outlined_blank = true;
                        }
                        if glyph.text.as_deref().is_some_and(|t| {
                            t.chars().any(|c| is_private_use(c) && c != '\u{f020}')
                        }) {
                            has_other_pua = true;
                        }
                    }
                }
                if hit_outlined_blank && !has_other_pua {
                    let font_name = leaf.font["baseFontName"]
                        .as_str()
                        .map_or("Font without a name".to_string(), |name| {
                            format!("Font {name}")
                        });
                    let place = Occurrence::at(Some(page.page_number), leaf.bounds(string))
                        .about(format!("{font_name}: U+F020"));
                    collector.add_issue(
                        "unicode-mapping/private-use",
                        "Text has a symbol without a standard meaning (private use area); if it says something, it needs a text",
                        "warning",
                        &["wcag"],
                        place,
                    );
                }
            }
        }
    }
    for (font, read) in fonts.iter().zip(read) {
        for (Read { found, first }, is_certain) in read.into_iter().zip([false, true]) {
            let Some(first) = first else {
                continue;
            };
            let named = found.iter().enumerate().map(|(i, wrong)| {
                let is_given = if i == 0 { "is given as" } else { "as" };
                format!("{} {is_given} {}", quoted(&wrong.own), value(&wrong.given))
            });
            let named: Vec<String> = named.collect();
            let (id, caption, status) = if is_certain {
                (
                    "unicode-mapping/other-letters",
                    "Text has letters with the Unicode values of other ones, so it is read aloud and searched wrongly",
                    "failed",
                )
            } else {
                (
                    "unicode-mapping/other-character",
                    "Embedded font has another character for a glyph than /ToUnicode, so the text may be read aloud wrongly",
                    "warning",
                )
            };
            let about = first.about(format!("{}: {}", font.label, named.join(", ")));
            collector.add_issue(id, caption, status, &["wcag"], about);
        }
    }
}

/// A text for a report. What cannot be seen is named by its code.
fn value(text: &str) -> String {
    if text.chars().any(|c| !c.is_whitespace() && !c.is_control()) {
        return quoted(text);
    }
    let codes = text
        .chars()
        .take(NAMED_CODES)
        .map(|c| format!("U+{:04X}", u32::from(c)));
    codes.collect::<Vec<_>>().join(" ")
}

/// Every font that text is shown with, and the codes it is used for, in the order of the document.
fn used_fonts<'a>(doc: &'a Document, pages: &[PageContent]) -> Vec<UsedFont<'a>> {
    struct CodeIndex {
        small_index: [u32; 256],
        small_painted: [u64; 4],
        extra: FastMap<u32, u32>,
    }
    impl CodeIndex {
        fn new() -> Self {
            Self {
                small_index: [u32::MAX; 256],
                small_painted: [0; 4],
                extra: FastMap::default(),
            }
        }
    }
    const PAINTED_BIT: u32 = 1 << 31;

    let mut fonts: Vec<UsedFont> = Vec::new();
    let mut indices: Vec<CodeIndex> = Vec::new();
    let mut by_id: FastMap<Arc<str>, Option<usize>> = FastMap::default();
    let mut by_address: FastMap<usize, usize> = FastMap::default();
    let mut last_id: Option<(*const str, Option<usize>)> = None;
    let mut page_ids = None;
    for (p, page) in pages.iter().enumerate() {
        for (l, leaf) in page.texts() {
            if !leaf.strings.any_present() {
                continue;
            }
            let mut add = |font: &'a Dictionary| {
                fonts.push(UsedFont {
                    font,
                    id: leaf.font_object.clone(),
                    codes: Vec::new(),
                });
                indices.push(CodeIndex::new());
                fonts.len() - 1
            };
            let at = match &leaf.font_object {
                Some(id) => {
                    let ptr = Arc::as_ptr(id);
                    if let Some((prev, cached)) = last_id {
                        if std::ptr::eq(prev, ptr) {
                            cached
                        } else {
                            let found = match by_id.get(id) {
                                Some(&at) => at,
                                None => {
                                    let at = font_by_id(doc, id).map(&mut add);
                                    by_id.insert(id.clone(), at);
                                    at
                                }
                            };
                            last_id = Some((ptr, found));
                            found
                        }
                    } else {
                        let found = match by_id.get(id) {
                            Some(&at) => at,
                            None => {
                                let at = font_by_id(doc, id).map(&mut add);
                                by_id.insert(id.clone(), at);
                                at
                            }
                        };
                        last_id = Some((ptr, found));
                        found
                    }
                }
                None => {
                    let page_ids = page_ids.get_or_insert_with(|| doc.get_pages());
                    let page_id = page_ids.get(&page.page_number).copied();
                    resolve_direct_font(doc, page_id, leaf).map(|font| {
                        *by_address
                            .entry(font as *const Dictionary as usize)
                            .or_insert_with(|| add(font))
                    })
                }
            };
            let Some(at) = at else {
                continue;
            };
            let codes = &mut fonts[at].codes;
            let idx = &mut indices[at];
            let painted = !invisible(leaf);
            for (s, glyphs) in leaf.strings.iter().enumerate() {
                let Some(glyphs) = glyphs else {
                    continue;
                };
                let place = (p, l, s);
                for glyph in glyphs {
                    let code = glyph.code;
                    if code < 256 {
                        let c = code as usize;
                        let bit = 1u64 << (c & 63);
                        let word = &mut idx.small_painted[c >> 6];
                        if painted {
                            if (*word & bit) != 0 {
                                continue;
                            }
                            *word |= bit;
                            let slot = &mut idx.small_index[c];
                            if *slot == u32::MAX {
                                *slot = codes.len() as u32;
                                codes.push(UsedCode {
                                    code,
                                    place,
                                    painted: Some(place),
                                });
                            } else {
                                codes[*slot as usize].painted = Some(place);
                            }
                        } else if idx.small_index[c] == u32::MAX {
                            idx.small_index[c] = codes.len() as u32;
                            codes.push(UsedCode {
                                code,
                                place,
                                painted: None,
                            });
                        }
                    } else if let Some(entry) = idx.extra.get_mut(&code) {
                        if painted && (*entry & PAINTED_BIT) == 0 {
                            codes[*entry as usize].painted = Some(place);
                            *entry |= PAINTED_BIT;
                        }
                    } else {
                        let pos = codes.len() as u32;
                        codes.push(UsedCode {
                            code,
                            place,
                            painted: painted.then_some(place),
                        });
                        idx.extra
                            .insert(code, if painted { pos | PAINTED_BIT } else { pos });
                    }
                }
            }
        }
    }
    fonts.retain(|f| !f.codes.is_empty());
    fonts
}

fn font_by_id<'a>(doc: &'a Document, id: &str) -> Option<&'a Dictionary> {
    let (number, generation) = id.split_once(':')?;
    let id: ObjectId = (number.parse().ok()?, generation.parse().ok()?);
    get_dict(doc, doc.get_object(id).ok()?)
}

/// The program of a font has another format than the file says. A viewer that trusts the file cannot
/// read it.
fn other_format(doc: &Document, source: &Source, format: Format, place: Place) -> Option<Finding> {
    let subtype = get_dict_entry(doc, &source.program.dict, b"Subtype");
    let subtype = subtype.and_then(|subtype| subtype.as_name().ok());
    if format.fits(source.key, subtype) {
        return None;
    }
    let said = String::from_utf8_lossy(subtype.unwrap_or(source.key));
    Some(Finding {
        id: "font-program/other-format",
        caption: "Embedded font program is not of the format that the file says",
        status: "failed",
        place,
        detail: format!("the file says {said}, and the program is {}", format.name()),
    })
}

/// The parts of a font dictionary that belong to its embedded program.
struct Source<'a> {
    subtype: &'a [u8],
    /// The CIDFont of a composite font.
    descendant: Option<&'a Dictionary>,
    descendant_id: Option<ObjectId>,
    descriptor: &'a Dictionary,
    /// The entry of the descriptor that has the program.
    key: &'static [u8],
    program: &'a Stream,
    program_id: Option<ObjectId>,
}

impl<'a> Source<'a> {
    fn of(doc: &'a Document, font: &'a Dictionary) -> Option<Self> {
        let name = |dict| get_dict_entry(doc, dict, b"Subtype").and_then(|s| s.as_name().ok());
        let mut subtype = name(font)?;
        let (mut descendant, mut descendant_id) = (None, None);
        if subtype == b"Type0" {
            let fonts = get_dict_entry(doc, font, b"DescendantFonts")?;
            let first = get_array(doc, fonts)?.first()?;
            descendant_id = first.as_reference().ok();
            let first = get_dict(doc, first)?;
            subtype = name(first)?;
            descendant = Some(first);
        }
        let owner = descendant.unwrap_or(font);
        let descriptor = get_dict(doc, get_dict_entry(doc, owner, b"FontDescriptor")?)?;
        [&b"FontFile"[..], b"FontFile2", b"FontFile3"]
            .into_iter()
            .find_map(|key| {
                Some(Self {
                    subtype,
                    descendant,
                    descendant_id,
                    descriptor,
                    key,
                    program: get_dict_entry(doc, descriptor, key)?.as_stream().ok()?,
                    program_id: descriptor.get(key).ok()?.as_reference().ok(),
                })
            })
    }

    fn flag(&self, doc: &Document, bit: i64) -> bool {
        get_dict_entry(doc, self.descriptor, b"Flags")
            .and_then(|f| f.as_i64().ok())
            .is_some_and(|f| f & bit != 0)
    }
}

const SYMBOLIC: i64 = 1 << 2;
const NONSYMBOLIC: i64 = 1 << 5;

/// A font program with the lookups that several fonts can share.
struct Program<'a> {
    program: FontProgram<'a>,
    /// The lists of glyphs already compared with this program, by their address and that of the
    /// `/CIDToGIDMap` they depend on.
    lists: RefCell<FastSet<(usize, usize)>>,
    post_names: OnceCell<FastMap<&'a [u8], u32>>,
    cff_names: OnceCell<Option<FastMap<&'a [u8], u32>>>,
    sorted_names: OnceCell<Option<Vec<Vec<u8>>>>,
    cids: OnceCell<Option<FastMap<u32, u32>>>,
    /// The names of a TrueType program.
    names: OnceCell<Vec<Option<&'a [u8]>>>,
    /// What the glyphs stand for that were looked at.
    letters: OnceCell<RefCell<FastMap<u32, Named>>>,
    /// Glyphs with their characters in the maps for Unicode, sorted.
    characters: OnceCell<Vec<(u32, char)>>,
}

impl<'a> Program<'a> {
    fn new(program: FontProgram<'a>) -> Self {
        Self {
            program,
            lists: RefCell::default(),
            post_names: OnceCell::new(),
            cff_names: OnceCell::new(),
            sorted_names: OnceCell::new(),
            cids: OnceCell::new(),
            names: OnceCell::new(),
            letters: OnceCell::new(),
            characters: OnceCell::new(),
        }
    }

    /// The character maps for Unicode, which only TrueType programs have.
    fn unicode_maps(&self) -> impl Iterator<Item = &Cmap<'a>> {
        let maps = match &self.program {
            FontProgram::TrueType(font) => &font.cmaps[..],
            _ => &[],
        };
        maps.iter().filter(|map| map.is_unicode())
    }

    /// The ligatures that a TrueType program has in a character map for Unicode.
    fn mapped_ligatures(&self) -> FastMap<u32, Named> {
        let mut found = FastMap::default();
        for map in self.unicode_maps() {
            for ligature in '\u{FB00}'..='\u{FB06}' {
                if let Some(glyph) = map.glyph(ligature.into()).filter(|&g| g != 0) {
                    let letters = Letters::of(ligature.encode_utf8(&mut [0; 4]));
                    found.insert(
                        glyph,
                        Named {
                            text: None,
                            letters,
                        },
                    );
                }
            }
        }
        found
    }

    /// The characters of a glyph in the maps for Unicode that say what it shows.
    fn characters(&self, scan: &Scan, glyph: u32) -> impl Iterator<Item = char> + '_ {
        let all = self.characters.get_or_init(|| {
            let mut found = Vec::new();
            let mut left = MAX_MAPPED_CODES;
            for map in self.unicode_maps() {
                let limit = left.min(scan.codes_left.get());
                let read = map.each(limit, |code, glyph| {
                    let character = char::from_u32(code).filter(|&c| is_evidence(c));
                    found.extend(character.map(|c| (glyph, c)));
                });
                left -= read;
                scan.codes_left.set(scan.codes_left.get() - read);
            }
            found.sort_unstable();
            found.dedup();
            found
        });
        let own = &all[all.partition_point(|&(g, _)| g < glyph)..];
        own.iter()
            .take_while(move |&&(g, _)| g == glyph)
            .map(|&(_, c)| c)
    }

    /// What a glyph stands for by its name.
    fn named(&self, glyph: u32) -> Named {
        let text = self.name(glyph).and_then(|name| {
            let name = std::str::from_utf8(name).ok()?;
            crate::text::agl_unicode(name, false)
        });
        Named {
            letters: text.as_deref().and_then(Letters::of),
            text: text.map(Arc::from),
        }
    }

    fn name(&self, glyph: u32) -> Option<&[u8]> {
        match &self.program {
            FontProgram::Type1(font) => font.name(glyph),
            FontProgram::Cff(font) => font.name(glyph),
            FontProgram::TrueType(font) => {
                let names = self.names.get_or_init(|| font.names());
                names.get(glyph as usize).copied().flatten()
            }
        }
    }

    /// Glyphs of a CFF program by CID.
    fn cids(&self, font: &Cff) -> Option<&FastMap<u32, u32>> {
        let found = self.cids.get_or_init(|| {
            let cids = font.cids()?;
            Some(cids.into_iter().map(u32::from).zip(0..).collect())
        });
        found.as_ref()
    }

    /// The glyph with a name in a program that is not TrueType, 0 if there is none.
    fn glyph_named(&self, name: &[u8]) -> Option<u32> {
        let found = match &self.program {
            FontProgram::Type1(font) => font.glyph_names().get(name),
            FontProgram::Cff(font) => self.cff_names(font)?.get(name),
            FontProgram::TrueType(_) => return None,
        };
        Some(found.copied().unwrap_or(0))
    }

    fn cff_names(&self, font: &Cff<'a>) -> Option<&FastMap<&'a [u8], u32>> {
        let names = self.cff_names.get_or_init(|| font.glyph_names());
        names.as_ref()
    }

    /// Every glyph name but `.notdef`, sorted.
    fn sorted_names(&self) -> Option<&[Vec<u8>]> {
        let sorted = self.sorted_names.get_or_init(|| {
            let mut names: Vec<Vec<u8>> = match &self.program {
                FontProgram::Type1(font) => font.glyph_names().keys().map(|n| n.to_vec()).collect(),
                FontProgram::Cff(font) => {
                    let names = self.cff_names(font)?.keys();
                    names.map(|n| n.to_vec()).collect()
                }
                FontProgram::TrueType(_) => return None,
            };
            names.retain(|n| n != b".notdef");
            names.sort_unstable();
            Some(names)
        });
        sorted.as_deref()
    }
}

/// What a character code shows.
#[derive(Clone, Copy, PartialEq)]
enum Shown {
    Glyph(u32),
    /// The code stands for `.notdef`.
    Notdef,
    /// The code stands for a glyph that the program does not have.
    Missing,
    /// It cannot be told.
    Unknown,
}

struct Scan<'a> {
    doc: &'a Document,
    values: &'a FontValues,
    /// How many codes of character maps can still be read.
    codes_left: Cell<usize>,
}

fn check_font(scan: &Scan, font: &UsedFont, source: &Source, program: &Program) -> Outcome {
    let doc = scan.doc;
    let mut outcome = Outcome::default();
    let start = font.codes[0].place;
    match source.descendant {
        Some(descendant) => {
            check_composite(scan, font, source, descendant, program, &mut outcome);
        }
        None => check_simple(scan, font, source, program, &mut outcome),
    }
    if is_subset(doc, source.descendant.unwrap_or(font.font)) {
        check_glyph_lists(doc, source, program, start, &mut outcome);
    }
    outcome
}

fn is_subset(doc: &Document, font: &Dictionary) -> bool {
    get_dict_entry(doc, font, b"BaseFont")
        .and_then(|n| n.as_name().ok())
        .and_then(|n| n.split_at_checked(6))
        .is_some_and(|(tag, rest)| {
            tag.iter().all(u8::is_ascii_uppercase) && rest.first() == Some(&b'+')
        })
}

impl Outcome {
    fn add(&mut self, found: Option<Finding>) {
        match found {
            Some(finding) => self.findings.push(finding),
            None => self.passed += 1,
        }
    }

    /// One finding for all `codes`, at the first of them.
    fn add_codes(&mut self, id: &'static str, caption: &'static str, codes: &[(u32, Place)]) {
        self.add(codes.first().map(|&(_, place)| {
            let named: Vec<String> = codes
                .iter()
                .take(NAMED_CODES)
                .map(|(code, _)| code.to_string())
                .collect();
            let more = codes.len() - named.len();
            let detail = format!(
                "character code{} {}{}",
                if codes.len() == 1 { "" } else { "s" },
                named.join(", "),
                if more == 0 {
                    String::new()
                } else {
                    format!(" and {more} more")
                }
            );
            Finding {
                id,
                caption,
                status: "failed",
                place,
                detail,
            }
        }));
    }

    /// Compares the characters that glyphs stand for with those that `/ToUnicode` gives them.
    fn check_letters(
        &mut self,
        scan: &Scan,
        font: &UsedFont,
        program: &Program,
        shown: impl Fn(u32) -> Shown,
    ) {
        let Some(map) = scan.values.cmaps.to_unicode(scan.doc, font.font) else {
            return;
        };
        let known = || RefCell::new(program.mapped_ligatures());
        let mut known = program.letters.get_or_init(known).borrow_mut();
        let mut unconfirmed = Vec::new();
        let mut names = 0;
        for &UsedCode { code, .. } in &font.codes {
            let Shown::Glyph(glyph) = shown(code) else {
                continue;
            };
            let Some(given) = map.unicode(code) else {
                continue;
            };
            let own = known.entry(glyph).or_insert_with(|| program.named(glyph));
            if let Some(letters) = own.letters.as_ref().filter(|l| l.differ_from(&given)) {
                let own = Arc::clone(letters.text());
                let is_certain = true;
                self.wrong_codes.insert(
                    code,
                    WrongLetters {
                        own,
                        given,
                        is_certain,
                    },
                );
                continue;
            }
            // Values that say nothing have findings of their own.
            if given.is_empty() || given.chars().any(says_nothing) {
                if given.chars().any(|c| c == '\u{f020}')
                    && matches!(&program.program, FontProgram::TrueType(tt) if tt.has_outline(glyph))
                {
                    self.outlined_pua_blanks.insert(code);
                }
                continue;
            }
            names += usize::from(own.text.is_some());
            let mut characters = given.chars();
            let first = characters.next().filter(|_| characters.next().is_none());
            let is_mapped = |c: char| {
                let mut maps = program.unicode_maps();
                maps.any(|map| map.glyph(c.into()) == Some(glyph))
            };
            let is_confirmed = first.is_some_and(is_mapped)
                || own.text.as_ref().is_some_and(|name| fits(name, &given));
            if !is_confirmed {
                let name = own.text.clone();
                unconfirmed.push(Unconfirmed {
                    code,
                    glyph,
                    name,
                    given,
                });
            }
        }
        self.compare_characters(scan, program, unconfirmed, names);
    }

    /// Finds codes whose text is another one than each character that the program has for the glyph.
    /// `names` is the number of glyphs with a name that stands for a character.
    fn compare_characters(
        &mut self,
        scan: &Scan,
        program: &Program,
        unconfirmed: Vec<Unconfirmed>,
        names: usize,
    ) {
        let mut only_named = Vec::new();
        for Unconfirmed {
            code,
            glyph,
            name,
            given,
        } in unconfirmed
        {
            let mut characters = program.characters(scan, glyph).peekable();
            let mut buffer = [0; 4];
            let wrong = |own: &str| WrongLetters {
                own: own.into(),
                given: given.clone(),
                is_certain: false,
            };
            match characters.peek().copied() {
                Some(own) => {
                    if !characters.any(|c| fits(c.encode_utf8(&mut [0; 4]), &given)) {
                        let own = own.encode_utf8(&mut buffer);
                        self.wrong_codes.insert(code, wrong(own));
                    }
                }
                None => {
                    let name = name.filter(|name| name.chars().all(is_evidence));
                    only_named.extend(name.map(|name| (code, wrong(&name))));
                }
            }
        }
        // Some programs make up names for the glyphs. Then most of them are wrong.
        if only_named.len() * 2 <= names {
            self.wrong_codes.extend(only_named);
        }
    }

    /// Compares what the codes show and how wide the glyphs are.
    fn check_codes(
        &mut self,
        scan: &Scan,
        font: &UsedFont,
        program: &Program,
        shown: impl Fn(u32) -> Shown,
        declared: impl Fn(u32) -> Option<f64>,
    ) {
        self.check_letters(scan, font, program, &shown);
        let (mut notdef, mut missing) = (Vec::new(), Vec::new());
        let mut widths = Vec::new();
        let mut known = false;
        for used in &font.codes {
            let glyph = match (shown(used.code), used.painted) {
                (Shown::Unknown, _) => continue,
                (Shown::Notdef, _) => {
                    notdef.push((used.code, used.place));
                    continue;
                }
                (Shown::Missing, Some(place)) => {
                    missing.push((used.code, place));
                    continue;
                }
                (Shown::Glyph(glyph), Some(place)) => (glyph, place),
                (_, None) => {
                    known = true;
                    continue;
                }
            };
            known = true;
            let (glyph, place) = glyph;
            if let (Some(pdf), Some(own)) = (declared(used.code), program.program.width(glyph)) {
                widths.push((used.code, place, pdf, own));
            }
        }
        if known || !notdef.is_empty() || !missing.is_empty() {
            self.add_codes(
                "font-glyphs/notdef",
                "Text uses the .notdef glyph, which stands for no character",
                &notdef,
            );
            self.add_codes(
                "font-glyphs/missing",
                "Text uses a glyph that the embedded font program does not have",
                &missing,
            );
        }
        if widths.is_empty() {
            return;
        }
        let wrong: Vec<_> = widths
            .iter()
            .filter(|(_, _, pdf, own)| (pdf - own).abs() > WIDTH_TOLERANCE + 1e-6)
            .collect();
        self.add(wrong.first().map(|&&(code, place, pdf, own)| {
            let mut detail = format!(
                "character code {code} is {} wide in the font dictionary and {} in the font program",
                (pdf * 100.).round() / 100.,
                (own * 100.).round() / 100.
            );
            if wrong.len() > 1 {
                detail += &format!(", and {} more differ", wrong.len() - 1);
            }
            Finding {
                id: "font-widths/mismatch",
                caption: "Glyph widths in the font dictionary differ from the embedded font program",
                status: "failed",
                place,
                detail,
            }
        }));
    }
}

fn check_composite(
    scan: &Scan,
    font: &UsedFont,
    source: &Source,
    descendant: &Dictionary,
    program: &Program,
    outcome: &mut Outcome,
) {
    let &Scan { doc, values, .. } = scan;
    // A CMap that builds on an embedded one is not followed.
    let own_parent = get_dict_entry(doc, font.font, b"Encoding")
        .and_then(|e| e.as_stream().ok())
        .and_then(|s| get_dict_entry(doc, &s.dict, b"UseCMap"))
        .is_some_and(|parent| parent.as_stream().is_ok());
    let Some(cid_of) = (!own_parent)
        .then(|| crate::walker::cid_finder(doc, font.font, &values.cmaps))
        .flatten()
    else {
        return;
    };
    let map = cid_to_gid_map(doc, descendant);
    let glyph_of = |cid: u32| match &program.program {
        FontProgram::TrueType(own) if source.subtype == b"CIDFontType2" => {
            match map.as_ref().map(|m| m.glyph(cid)) {
                None => Shown::Unknown,
                Some(glyph) if glyph == 0 || glyph >= own.glyph_count() => Shown::Missing,
                Some(glyph) => Shown::Glyph(glyph),
            }
        }
        FontProgram::Cff(own) if source.subtype == b"CIDFontType0" => match program.cids(own) {
            None => Shown::Unknown,
            Some(cids) => cids.get(&cid).map_or(Shown::Missing, |&g| Shown::Glyph(g)),
        },
        _ => Shown::Unknown,
    };
    let shown = |code| match cid_of(code) {
        0 => Shown::Notdef,
        cid => glyph_of(cid),
    };
    let widths = values.cid_widths(doc, source.descendant_id, descendant);
    let declared = |code| Some(widths.as_ref().ok()?.get(cid_of(code)));
    outcome.check_codes(scan, font, program, shown, declared);
}

/// `/CIDToGIDMap` of a TrueType CIDFont.
enum GlyphMap {
    Identity,
    Bytes(Vec<u8>),
}

impl GlyphMap {
    fn glyph(&self, cid: u32) -> u32 {
        match self {
            Self::Identity => cid,
            Self::Bytes(map) => map
                .as_chunks::<2>()
                .0
                .get(cid as usize)
                .map_or(0, |b| u32::from(u16::from_be_bytes(*b))),
        }
    }
}

/// `None`: the map is not valid, which is a finding of its own.
fn cid_to_gid_map(doc: &Document, cid_font: &Dictionary) -> Option<GlyphMap> {
    match get_dict_entry(doc, cid_font, b"CIDToGIDMap") {
        None => Some(GlyphMap::Identity),
        Some(Object::Name(name)) if name.as_slice() == b"Identity" => Some(GlyphMap::Identity),
        // Two bytes for each of 65,536 CIDs.
        Some(Object::Stream(map)) => decompress_stream(map, 1 << 18).map(GlyphMap::Bytes),
        Some(_) => None,
    }
}

/// What the `/Encoding` of a simple font says about a code.
#[derive(Clone)]
enum CodeName<'a> {
    Name(&'a [u8]),
    /// The encoding has no name for the code.
    Unnamed,
    /// The encoding of the font program applies.
    BuiltIn,
    Unknown,
}

fn code_names<'a>(
    doc: &'a Document,
    font: &'a Dictionary,
    default: CodeName<'a>,
) -> Vec<CodeName<'a>> {
    let table = |names: &'static [&'static str; 256]| {
        let name = |n: &&'static str| match n.as_bytes() {
            [] => CodeName::Unnamed,
            name => CodeName::Name(name),
        };
        names.iter().map(name).collect::<Vec<_>>()
    };
    let named = |name: &[u8]| match name {
        b"WinAnsiEncoding" => table(&WIN_ANSI_ENCODING),
        b"MacRomanEncoding" => table(&MAC_ROMAN_ENCODING),
        b"StandardEncoding" => table(&STANDARD_ENCODING),
        _ => vec![CodeName::Unknown; 256],
    };
    let encoding = match get_dict_entry(doc, font, b"Encoding") {
        Some(Object::Name(name)) => return named(name),
        Some(Object::Dictionary(encoding)) => encoding,
        _ => return vec![default; 256],
    };
    let mut names = match get_dict_entry(doc, encoding, b"BaseEncoding") {
        Some(Object::Name(name)) => named(name),
        _ => vec![default; 256],
    };
    for (code, name) in differences(doc, encoding) {
        names[code] = CodeName::Name(name);
    }
    names
}

fn check_simple(
    scan: &Scan,
    font: &UsedFont,
    source: &Source,
    program: &Program,
    outcome: &mut Outcome,
) {
    let doc = scan.doc;
    let first = get_dict_entry(doc, font.font, b"FirstChar").and_then(get_number);
    let widths = get_dict_entry(doc, font.font, b"Widths").and_then(|w| get_array(doc, w));
    let missing = get_dict_entry(doc, source.descriptor, b"MissingWidth").and_then(get_number);
    let declared = |code: u32| {
        let at = f64::from(code) - first?;
        match widths?.get(at.max(0.) as usize).filter(|_| at >= 0.) {
            Some(width) => resolve(doc, width).and_then(get_number),
            None => Some(missing.unwrap_or(0.)),
        }
    };
    match (&program.program, source.subtype) {
        (FontProgram::TrueType(own), b"TrueType") => {
            let nonsymbolic = source.flag(doc, NONSYMBOLIC);
            let symbolic = source.flag(doc, SYMBOLIC);
            if nonsymbolic != symbolic {
                check_cmaps(doc, font, own, symbolic, outcome);
            }
            let standard = CodeName::Unnamed;
            let names = code_names(doc, font.font, standard);
            let by_name = !symbolic && font.font.has(b"Encoding");
            let shown = |code: u32| {
                let name = names.get(code as usize).unwrap_or(&CodeName::Unnamed);
                truetype_glyph(program, own, name, by_name, code)
            };
            outcome.check_codes(scan, font, program, shown, declared);
        }
        (FontProgram::Type1(_) | FontProgram::Cff(_), b"Type1" | b"MMType1") => {
            if matches!(&program.program, FontProgram::Cff(own) if own.is_cid_keyed()) {
                return;
            }
            let names = code_names(doc, font.font, CodeName::BuiltIn);
            let shown = |code: u32| {
                let glyph = |found: Option<u32>, none| match found {
                    None => Shown::Unknown,
                    Some(0) => none,
                    Some(glyph) => Shown::Glyph(glyph),
                };
                match names.get(code as usize).unwrap_or(&CodeName::Unnamed) {
                    CodeName::Unnamed | CodeName::Name(b".notdef") => Shown::Notdef,
                    CodeName::Name(name) => glyph(program.glyph_named(name), Shown::Missing),
                    CodeName::BuiltIn => glyph(
                        match &program.program {
                            FontProgram::Type1(own) => own.encoded(code as u8),
                            FontProgram::Cff(own) => own.encoded(code as u8),
                            FontProgram::TrueType(_) => None,
                        },
                        Shown::Notdef,
                    ),
                    CodeName::Unknown => Shown::Unknown,
                }
            };
            outcome.check_codes(scan, font, program, shown, declared);
        }
        _ => {}
    }
}

/// Finds a glyph as ISO 32000-1, 9.6.6.4 describes, and then in every other way that viewers
/// try. Only a code that none of them finds is missing.
fn truetype_glyph<'a>(
    program: &Program<'a>,
    font: &TrueType<'a>,
    name: &CodeName,
    by_name: bool,
    code: u32,
) -> Shown {
    let name = match name {
        // ISO 32000-1 fills the gaps of the encoding with the standard one.
        CodeName::Unnamed if by_name => match STANDARD_ENCODING.get(code as usize) {
            None | Some(&"") => return Shown::Notdef,
            Some(name) => &CodeName::Name(name.as_bytes()),
        },
        CodeName::Name(b".notdef") if by_name => return Shown::Notdef,
        name => name,
    };
    // Without a character map no code leads to a glyph. That is a finding of its own, and viewers
    // take the code as the glyph.
    let mut unknown = font.cmaps.is_empty();
    let mut look = |platform: u16, encoding: u16, code: u32| {
        let found = font.cmap(platform, encoding).map(|c| c.glyph(code));
        unknown |= found == Some(None);
        found
            .flatten()
            .filter(|&g| g != 0 && g < font.glyph_count())
    };
    let from_code = |look: &mut dyn FnMut(u16, u16, u32) -> Option<u32>| {
        [0, 0xF000, 0xF100, 0xF200]
            .into_iter()
            .find_map(|high| look(3, 0, high + code))
            .or_else(|| look(1, 0, code))
            .or_else(|| look(3, 1, code))
            .or_else(|| (0..=6).find_map(|encoding| look(0, encoding, code)))
    };
    let from_name = |look: &mut dyn FnMut(u16, u16, u32) -> Option<u32>| {
        let CodeName::Name(name) = name else {
            return None;
        };
        let text = std::str::from_utf8(name).ok()?;
        let unicode = crate::text::agl_unicode(text, false).and_then(|t| {
            let mut chars = t.chars();
            chars.next().filter(|_| chars.next().is_none())
        });
        let mac = MAC_ROMAN_ENCODING.iter().position(|n| *n == text);
        unicode
            .and_then(|c| {
                let c = u32::from(c);
                look(3, 1, c)
                    .or_else(|| look(3, 10, c))
                    .or_else(|| (0..=6).find_map(|encoding| look(0, encoding, c)))
            })
            .or_else(|| look(1, 0, mac? as u32))
            .or_else(|| {
                let names = program.post_names.get_or_init(|| font.glyph_names());
                names.get(*name).copied()
            })
    };
    let found = if by_name {
        from_name(&mut look).or_else(|| from_code(&mut look))
    } else {
        from_code(&mut look).or_else(|| from_name(&mut look))
    };
    match found {
        Some(glyph) if glyph != 0 && glyph < font.glyph_count() => Shown::Glyph(glyph),
        _ if unknown => Shown::Unknown,
        _ => Shown::Missing,
    }
}

/// The character maps that ISO 14289-1, 7.21.6 asks for.
fn check_cmaps(
    doc: &Document,
    font: &UsedFont,
    program: &TrueType,
    symbolic: bool,
    outcome: &mut Outcome,
) {
    let has = |encoding| program.cmap(3, encoding).is_some();
    let place = font.codes[0].place;
    let finding = |id, caption| Finding {
        id,
        caption,
        status: "failed",
        place,
        detail: String::new(),
    };
    if symbolic {
        outcome.add((program.cmaps.len() != 1 && !has(0)).then(|| {
            if program.cmaps.is_empty() {
                finding(
                    "truetype-cmap/none",
                    "Embedded program of a symbolic TrueType font has no character map",
                )
            } else {
                finding(
                    "truetype-cmap/ambiguous",
                    "Embedded program of a symbolic TrueType font has several character maps and none is Microsoft Symbol (3,0)",
                )
            }
        }));
        return;
    }
    let only_symbol = program
        .cmaps
        .iter()
        .all(|c| (c.platform, c.encoding) == (3, 0));
    outcome.add(only_symbol.then(|| {
        finding(
            "truetype-cmap/none",
            "Embedded program of a non-symbolic TrueType font has no non-symbolic character map",
        )
    }));
    let has_differences = get_dict_entry(doc, font.font, b"Encoding")
        .and_then(|e| e.as_dict().ok())
        .is_some_and(|e| e.has(b"Differences"));
    if has_differences && !only_symbol {
        outcome.add((!has(1)).then(|| {
            finding(
                "truetype-cmap/no-unicode",
                "Encoding has /Differences but the embedded TrueType program has no Microsoft Unicode (3,1) character map",
            )
        }));
    }
}

/// `/CharSet` and `/CIDSet`, which have to list every glyph of a subset (ISO 14289-1, 7.21.4.2).
/// Fonts that share a list get one finding, at the first of them.
fn check_glyph_lists(
    doc: &Document,
    source: &Source,
    program: &Program,
    place: Place,
    outcome: &mut Outcome,
) {
    let key = if source.descendant.is_none() {
        b"CharSet".as_slice()
    } else {
        b"CIDSet"
    };
    let Some(list) = get_dict_entry(doc, source.descriptor, key) else {
        return;
    };
    let map = source
        .descendant
        .and_then(|d| get_dict_entry(doc, d, b"CIDToGIDMap"));
    let address = |object: &Object| object as *const Object as usize;
    let compared = (address(list), map.map_or(0, address));
    if !program.lists.borrow_mut().insert(compared) {
        return;
    }
    let finding = |id, caption, status, wrong: WrongGlyphs| {
        (wrong.count > 0).then(|| {
            let mut detail = wrong.named.join(", ");
            if wrong.count > wrong.named.len() {
                detail += &format!(" and {} more", wrong.count - wrong.named.len());
            }
            Finding {
                id,
                caption,
                status,
                place,
                detail,
            }
        })
    };
    match (list, source.descendant) {
        (Object::String(listed, _), None) => {
            let Some((incomplete, extra)) = compare_names(program, listed) else {
                return;
            };
            outcome.add(finding(
                "font-subset/charset-incomplete",
                "/CharSet does not list every glyph of the embedded font program",
                "failed",
                incomplete,
            ));
            outcome.add(finding(
                "font-subset/charset-extra",
                "/CharSet lists a glyph that the embedded font program does not have",
                "failed",
                extra,
            ));
        }
        (Object::Stream(set), Some(descendant)) => {
            let Some((incomplete, extra)) = compare_cids(doc, source, descendant, program, set)
            else {
                return;
            };
            outcome.add(finding(
                "font-subset/cidset-incomplete",
                "/CIDSet does not list every glyph of the embedded font program",
                "failed",
                incomplete,
            ));
            // The clause only asks that no glyph is left out.
            outcome.add(finding(
                "font-subset/cidset-extra",
                "/CIDSet lists a glyph that the embedded font program does not have",
                "warning",
                extra,
            ));
        }
        _ => {}
    }
}

/// Glyphs that are in only one of a list and a font program.
#[derive(Default)]
struct WrongGlyphs {
    count: usize,
    /// The first few.
    named: Vec<String>,
}

impl WrongGlyphs {
    fn add(&mut self, name: impl FnOnce() -> String) {
        self.count += 1;
        if self.named.len() < NAMED_CODES {
            self.named.push(name());
        }
    }
}

/// Glyphs that `/CharSet` leaves out, and those that the program does not have.
fn compare_names(program: &Program, listed: &[u8]) -> Option<(WrongGlyphs, WrongGlyphs)> {
    let own = program.sorted_names()?;
    let mut listed: Vec<&[u8]> = listed
        .split(|&b| b == b'/')
        .map(<[u8]>::trim_ascii)
        .filter(|n| !n.is_empty() && *n != b".notdef")
        .collect();
    listed.sort_unstable();
    listed.dedup();
    let mut extra = WrongGlyphs::default();
    for name in &listed {
        if own.binary_search_by(|n| n.as_slice().cmp(name)).is_err() {
            extra.add(|| String::from_utf8_lossy(name).into_owned());
        }
    }
    // The cost must follow the list, as many lists can belong to one large program.
    let left_out = own
        .iter()
        .filter(|n| listed.binary_search(&n.as_slice()).is_err());
    let incomplete = WrongGlyphs {
        count: own.len() - (listed.len() - extra.count),
        named: left_out
            .take(NAMED_CODES)
            .map(|n| String::from_utf8_lossy(n).into_owned())
            .collect(),
    };
    Some((incomplete, extra))
}

/// Glyphs that `/CIDSet` leaves out, and those that the program does not have.
fn compare_cids(
    doc: &Document,
    source: &Source,
    descendant: &Dictionary,
    program: &Program,
    set: &Stream,
) -> Option<(WrongGlyphs, WrongGlyphs)> {
    // One bit for each of 65,536 CIDs.
    let set = decompress_stream(set, 1 << 16)?;
    let listed = |cid: u32| {
        let byte = set.get(cid as usize / 8).copied().unwrap_or(0);
        byte & (0x80 >> (cid % 8)) != 0
    };
    let (mut incomplete, mut extra) = (WrongGlyphs::default(), WrongGlyphs::default());
    // `has` says whether the program has a glyph, and whether the list has to say so.
    let mut compare = |has: &dyn Fn(u32) -> (bool, bool)| {
        for cid in 1..65_536 {
            match (has(cid), listed(cid)) {
                ((_, true), false) => incomplete.add(|| format!("CID {cid}")),
                ((false, _), true) => extra.add(|| format!("CID {cid}")),
                _ => {}
            }
        }
    };
    match &program.program {
        FontProgram::Cff(font) if source.subtype == b"CIDFontType0" => {
            let cids = program.cids(font)?;
            compare(&|cid| {
                let has = cids.contains_key(&cid);
                (has, has)
            });
        }
        FontProgram::TrueType(font) if source.subtype == b"CIDFontType2" => {
            let map = cid_to_gid_map(doc, descendant)?;
            compare(&|cid| {
                let glyph = map.glyph(cid);
                let has = (1..font.glyph_count()).contains(&glyph);
                // A glyph without an outline can be a space or a glyph that was taken out.
                (has, has && font.has_outline(glyph))
            });
        }
        _ => return None,
    }
    Some((incomplete, extra))
}
