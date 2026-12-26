// Copyright 2026 Matias Miranda Noriega (NullPtrError)
// SPDX-License-Identifier: MPL-2.0

//! Whether the character that a font has for a glyph can be the one that a document gives it.
//!
//! Many characters look the same or stand for the same thing, and a font has only one glyph for them.
//! None of these is a difference.

use crate::rules::part_2::is_private_use;
use unicode_normalization::UnicodeNormalization;

/// Characters that share a glyph or are written for each other. The first one stands for all.
const ALIKE: &[&str] = &[
    "-\u{AD}‐‑‒–—―−⁃\u{2D7}ー",
    "'’‘‛ʼʻʹ′`´ˈ",
    "\"“”„‟″ʺ",
    ".․",
    ",‚",
    "·•∙⋅‧・●▪■◦",
    "/⁄∕",
    "|∣│¦ǀ",
    "~˜∼",
    "^ˆ",
    "°º˚○",
    "*∗⁎",
    ":∶",
    "<‹〈⟨",
    "<«",
    "Δ∆",
    "Σ∑",
    "Π∏",
    "ε∈ϵ",
    "φϕ",
    "ß",
    "DÐĐƉ",
    "AΑА",
    "BΒВ",
    "CСϹ",
    "EΕЕ",
    "HΗН",
    "IΙІӀl1",
    "JЈ",
    "KΚК",
    "MΜМ",
    "NΝ",
    "OΟО0",
    "PΡР",
    "SЅ",
    "TΤТ",
    "XΧХ×",
    "YΥҮ",
    "ZΖ",
    "iıι",
    "jȷϳ",
    "vν",
    "uυ",
    "kκ",
];

/// Brackets that face each other. Text from right to left has the other one than the page shows.
const MIRRORED: &[(char, char)] = &[
    ('(', ')'),
    ('[', ']'),
    ('{', '}'),
    ('<', '>'),
    ('«', '»'),
    ('‹', '›'),
    ('〈', '〉'),
    ('⟨', '⟩'),
    ('≤', '≥'),
];

/// Whether `own`, which a font has for a glyph, says something about what the glyph shows.
pub fn is_evidence(own: char) -> bool {
    let is_piece = matches!(own, '\u{239B}'..='\u{23B9}' | '\u{23D0}');
    !(is_piece || own.is_whitespace() || own.is_control() || is_private_use(own))
        && !matches!(own, '\u{FFFD}' | '\u{FEFF}' | '\u{200B}'..='\u{200F}' | '\u{2060}'..='\u{206F}')
}

/// Whether `given` can be the text of a glyph that shows `own`.
pub fn fits(own: &str, given: &str) -> bool {
    let small = |text: &str| text.nfkd().flat_map(char::to_lowercase).collect::<String>();
    if small(own) == small(given) {
        return true;
    }
    let [own, given] = [own, given].map(folded);
    if own.is_empty() || given.contains(&own) || !given.is_empty() && own.contains(&given) {
        return true;
    }
    // Letters of these scripts change their form with their neighbours, and share forms.
    let joined = |text: &str| text.chars().find_map(joining_block);
    joined(&own).is_some() && joined(&own) == joined(&given)
}

/// The text without what makes no difference: the case, accents, kinds of the same mark.
fn folded(text: &str) -> String {
    let one = |c: char| {
        let group = ALIKE.iter().find(|group| group.contains(c));
        group.and_then(|group| group.chars().next()).unwrap_or(c)
    };
    let left = |c: char| {
        let pair = MIRRORED.iter().find(|&&(_, right)| right == c);
        pair.map_or(c, |&(left, _)| left)
    };
    // Some letters only look alike as small ones and some only as capitals.
    let capitals = text.nfkd().flat_map(|c| left(one(c)).to_uppercase());
    capitals.map(one).filter(|c| !c.is_whitespace()).collect()
}

/// The script of a letter whose form depends on its neighbours.
fn joining_block(c: char) -> Option<u32> {
    let c = u32::from(c);
    match c {
        0x0600..=0x08FF | 0xFB50..=0xFDFF | 0xFE70..=0xFEFE => Some(0x0600),
        // The scripts of India and South-East Asia have blocks of 128 characters.
        0x0900..=0x109F | 0x1780..=0x17FF => Some(c & !0x7F),
        // Forms of Chinese characters that have a code of their own.
        0x2E80..=0x2FDF | 0x3400..=0x4DBF | 0x4E00..=0x9FFF | 0xF900..=0xFAFF => Some(0x4E00),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn characters_that_look_the_same_fit() {
        for (own, given) in [
            ("-", "\u{AD}"),
            ("-", "‑"),
            ("∆", "Δ"),
            ("j", "ȷ"),
            ("A", "Α"),
            ("p", "р"),
            ("a", "A"),
            ("L", "l"),
            ("I", "l"),
            ("i", "I"),
            ("ﬁ", "fi"),
            (".", " ."),
            ("(", ")"),
            ("»", "«"),
            ("é", "e"),
            ("½", "1⁄2"),
            ("ي", "ی"),
            ("μ", "µ"),
            ("Ω", "Ω"),
            ("②", "2"),
            ("⻑", "長"),
        ] {
            assert!(fits(own, given), "{own} {given}");
            assert!(fits(given, own), "{given} {own}");
        }
    }

    #[test]
    fn other_characters_do_not_fit() {
        for (own, given) in [
            ("⮊", ">"),
            ("1", "\u{18}"),
            ("a", "b"),
            ("•", "a"),
            ("✓", "4"),
            ("θ", "q"),
            ("A", " "),
            ("A", ""),
            ("ا", "a"),
            ("8", "B"),
        ] {
            assert!(!fits(own, given), "{own} {given}");
        }
    }

    #[test]
    fn pieces_and_codes_without_a_meaning_are_no_evidence() {
        for own in ['\u{F041}', '⎡', ' ', '\u{A0}', '\u{18}', '\u{FFFD}'] {
            assert!(!is_evidence(own), "{own:?}");
        }
        assert!(['a', '•', '⮊', '文'].into_iter().all(is_evidence));
    }
}
