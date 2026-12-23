// Copyright 2026 Matias Miranda Noriega (NullPtrError)
// SPDX-License-Identifier: MPL-2.0

//! The script that a letter belongs to, and the scripts that a language is written in.

use crate::language::Tag;
use crate::language_codes::USUAL_SCRIPTS;
use Script::*;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[rustfmt::skip]
pub enum Script {
    Latin, Greek, Cyrillic, Armenian, Hebrew, Arabic, Thaana, Devanagari, Bengali, Gurmukhi,
    Gujarati, Oriya, Tamil, Telugu, Kannada, Malayalam, Sinhala, Thai, Lao, Tibetan, Myanmar,
    Georgian, Hangul, Ethiopic, Khmer, Kana, Bopomofo, Han,
}

/// The blocks of Unicode with letters of these scripts, in order.
#[rustfmt::skip]
const BLOCKS: [(u32, u32, Script); 63] = [
    (0x0041, 0x024F, Latin), (0x0250, 0x02AF, Latin), (0x0370, 0x03FF, Greek),
    (0x0400, 0x052F, Cyrillic), (0x0530, 0x058F, Armenian), (0x0590, 0x05FF, Hebrew),
    (0x0600, 0x06FF, Arabic), (0x0750, 0x077F, Arabic), (0x0780, 0x07BF, Thaana),
    (0x0870, 0x08FF, Arabic), (0x0900, 0x097F, Devanagari), (0x0980, 0x09FF, Bengali),
    (0x0A00, 0x0A7F, Gurmukhi), (0x0A80, 0x0AFF, Gujarati), (0x0B00, 0x0B7F, Oriya),
    (0x0B80, 0x0BFF, Tamil), (0x0C00, 0x0C7F, Telugu), (0x0C80, 0x0CFF, Kannada),
    (0x0D00, 0x0D7F, Malayalam), (0x0D80, 0x0DFF, Sinhala), (0x0E00, 0x0E7F, Thai),
    (0x0E80, 0x0EFF, Lao), (0x0F00, 0x0FFF, Tibetan), (0x1000, 0x109F, Myanmar),
    (0x10A0, 0x10FF, Georgian), (0x1100, 0x11FF, Hangul), (0x1200, 0x139F, Ethiopic),
    (0x1780, 0x17FF, Khmer), (0x1C80, 0x1C8F, Cyrillic), (0x1C90, 0x1CBF, Georgian),
    (0x1E00, 0x1EFF, Latin), (0x1F00, 0x1FFF, Greek), (0x2C60, 0x2C7F, Latin),
    (0x2D00, 0x2D2F, Georgian), (0x2D80, 0x2DDF, Ethiopic), (0x2DE0, 0x2DFF, Cyrillic),
    (0x2E80, 0x2FDF, Han), (0x3005, 0x3007, Han), (0x3021, 0x3029, Han), (0x3041, 0x30FF, Kana),
    (0x3100, 0x312F, Bopomofo), (0x3130, 0x318F, Hangul), (0x31A0, 0x31BF, Bopomofo),
    (0x31F0, 0x31FF, Kana), (0x3400, 0x4DBF, Han), (0x4E00, 0x9FFF, Han),
    (0xA640, 0xA69F, Cyrillic), (0xA720, 0xA7FF, Latin), (0xA8E0, 0xA8FF, Devanagari),
    (0xA960, 0xA97F, Hangul), (0xA9E0, 0xA9FF, Myanmar), (0xAA60, 0xAA7F, Myanmar),
    (0xAC00, 0xD7FF, Hangul), (0xF900, 0xFAFF, Han), (0xFB00, 0xFB06, Latin),
    (0xFB13, 0xFB17, Armenian), (0xFB1D, 0xFB4F, Hebrew), (0xFB50, 0xFDFF, Arabic),
    (0xFE70, 0xFEFC, Arabic), (0xFF21, 0xFF5A, Latin), (0xFF66, 0xFF9F, Kana),
    (0xFFA0, 0xFFDC, Hangul), (0x20000, 0x323AF, Han),
];

impl Script {
    /// The script of a letter. Digits, signs and letters of rare scripts have none.
    pub fn of(c: char) -> Option<Script> {
        if c.is_ascii() {
            return c.is_ascii_alphabetic().then_some(Latin);
        }
        // The micro sign is a letter to Unicode.
        if !c.is_alphabetic() || c == '\u{B5}' {
            return None;
        }
        let code = u32::from(c);
        let after = BLOCKS.partition_point(|&(first, ..)| first <= code);
        let (_, last, script) = BLOCKS[after.checked_sub(1)?];
        (code <= last).then_some(script)
    }

    /// Whether a letter is a syllable or a word.
    pub fn has_syllables(self) -> bool {
        matches!(self, Hangul | Kana | Bopomofo | Han)
    }
}

/// A set of scripts.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Scripts(u32);

impl Scripts {
    fn from_code(code: &str) -> Option<Scripts> {
        let scripts: &[Script] = match code.to_ascii_lowercase().as_str() {
            "latn" | "latf" | "latg" => &[Latin],
            "grek" => &[Greek],
            "cyrl" | "cyrs" => &[Cyrillic],
            "armn" => &[Armenian],
            "hebr" => &[Hebrew],
            "arab" | "aran" => &[Arabic],
            "thaa" => &[Thaana],
            "deva" => &[Devanagari],
            "beng" => &[Bengali],
            "guru" => &[Gurmukhi],
            "gujr" => &[Gujarati],
            "orya" => &[Oriya],
            "taml" => &[Tamil],
            "telu" => &[Telugu],
            "knda" => &[Kannada],
            "mlym" => &[Malayalam],
            "sinh" => &[Sinhala],
            "thai" => &[Thai],
            "laoo" => &[Lao],
            "tibt" => &[Tibetan],
            "mymr" => &[Myanmar],
            "geor" => &[Georgian],
            "ethi" => &[Ethiopic],
            "khmr" => &[Khmer],
            "hang" => &[Hangul],
            "kore" => &[Hangul, Han],
            "jpan" | "hrkt" | "hira" | "kana" => &[Kana, Han],
            "hani" | "hans" | "hant" | "hanb" => &[Han, Bopomofo],
            _ => return None,
        };
        let mut set = Scripts::default();
        scripts.iter().for_each(|&script| set.add(script));
        Some(set)
    }

    /// The scripts that a text with this language tag is written in: the one that the tag names,
    /// or the usual one of its language. There is no answer for languages with several scripts.
    pub fn of_language(tag: &str) -> Option<Scripts> {
        if Tag::read(tag) != Tag::Language {
            return None;
        }
        let mut parts = tag.split('-');
        let language = parts.next()?.to_ascii_lowercase();
        // Extensions start after a part of one character.
        let mut parts = parts.take_while(|part| part.len() > 1);
        if let Some(script) =
            parts.find(|p| p.len() == 4 && p.bytes().all(|b| b.is_ascii_alphabetic()))
        {
            return Scripts::from_code(script);
        }
        // The registry has no usual script for Chinese, because it tells the simplified
        // characters from the traditional ones.
        if ["zh", "cmn", "yue"].contains(&language.as_str()) {
            return Scripts::from_code("Hani");
        }
        let usual = USUAL_SCRIPTS.binary_search_by_key(&language.as_str(), |&(code, _)| code);
        Scripts::from_code(USUAL_SCRIPTS[usual.ok()?].1)
    }

    pub fn has(self, script: Script) -> bool {
        self.0 >> script as u32 & 1 == 1
    }

    pub fn add(&mut self, script: Script) {
        self.0 |= 1 << script as u32;
    }

    /// The names of the scripts, for a report.
    pub fn names(self) -> String {
        let mut names: Vec<String> = Vec::new();
        for (.., script) in BLOCKS {
            let name = format!("{script:?}");
            if self.has(script) && !names.contains(&name) {
                names.push(name);
            }
        }
        names.join(" and ")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn blocks_are_in_order() {
        assert!(BLOCKS.iter().all(|&(first, last, _)| first <= last));
        assert!(BLOCKS.windows(2).all(|pair| pair[0].1 < pair[1].0));
    }

    #[test]
    fn letters_have_a_script() {
        for (text, script) in [
            ("aZ\u{E9}\u{F8}\u{1EC7}\u{FB01}\u{FF21}", Latin),
            ("\u{3B1}\u{3A9}\u{1F00}", Greek),
            ("\u{43C}\u{410}\u{451}", Cyrillic),
            ("\u{5D0}\u{FB2A}", Hebrew),
            ("\u{628}\u{FEE1}", Arabic),
            ("\u{E01}", Thai),
            ("\u{AC00}\u{3131}", Hangul),
            ("\u{3042}\u{30A2}\u{FF71}", Kana),
            ("\u{4E00}\u{20000}\u{3005}", Han),
        ] {
            for c in text.chars() {
                assert_eq!(Script::of(c), Some(script), "{c:?}");
            }
        }
        // Digits, signs, marks, symbols for units and mathematical letters are used everywhere.
        for c in "0 .\u{D7}\u{F7}\u{B5}\u{661}\u{3002}\u{30FB}\u{1D6FC}\u{E000}\u{301}".chars() {
            assert_eq!(Script::of(c), None, "{c:?}");
        }
    }

    #[test]
    fn languages_have_scripts() {
        for (tag, names) in [
            ("en-US", Some("Latin")),
            ("RU", Some("Cyrillic")),
            ("ru-Latn", Some("Latin")),
            ("sr-Cyrl-RS", Some("Cyrillic")),
            ("ja", Some("Han and Kana")),
            ("zh-CN", Some("Han and Bopomofo")),
            ("zh-Latn-pinyin", Some("Latin")),
            ("fil", None),
            ("sr", None),
            ("en-Zyyy", None),
            ("zzz", None),
            ("", None),
        ] {
            let found = Scripts::of_language(tag).map(Scripts::names);
            assert_eq!(found.as_deref(), names, "{tag}");
        }
    }
}
