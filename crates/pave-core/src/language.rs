// Copyright 2026 Matias Miranda Noriega (NullPtrError)
// SPDX-License-Identifier: MPL-2.0

//! What a language tag says: `/Lang` in a PDF (ISO 32000-1, 14.9.2) and `xml:lang` in its
//! metadata. Both hold a tag of BCP 47 (RFC 5646), such as `en-US`.

use crate::language_codes::REGISTERED;
use crate::models::quoted;
use crate::pdf_utils::{get_dict_entry, get_str};
use lopdf::{Dictionary, Document, Object};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Tag {
    /// It starts with the registered code of a language.
    Language,
    /// An old registration, such as `i-klingon`.
    Irregular,
    /// `zxx`, for content that is not in a language.
    NoLanguage,
    /// Nothing, which means that the language is not known.
    Empty,
    /// `und`, `mis` or `mul`: an undetermined language, one without a code, or several.
    Unspecific,
    /// `x-...`, or `qaa` to `qtz`: only those who agreed on it know the meaning.
    Private,
    /// It starts with a code that is not registered.
    Unknown,
    /// It does not have the form of a tag.
    Malformed,
}

/// What is wrong with a tag: the last part of the finding's id, the end of its caption (after
/// "Document language"), and its status.
pub type Problem = (&'static str, &'static str, &'static str);

impl Tag {
    pub fn read(text: &str) -> Tag {
        // Some programs write the zero byte that ends a string in C.
        let text = text.trim_end_matches('\0');
        if text.chars().all(char::is_whitespace) {
            return Tag::Empty;
        }
        let mut parts = text.split('-');
        let first = parts.next().unwrap_or_default();
        let is_part = |part: &str| (1..=8).contains(&part.len());
        if !is_part(first)
            || !first.bytes().all(|b| b.is_ascii_alphabetic())
            || !parts.all(|p| is_part(p) && p.bytes().all(|b| b.is_ascii_alphanumeric()))
        {
            return Tag::Malformed;
        }
        match first.to_ascii_lowercase().as_bytes() {
            b"i" => Tag::Irregular,
            b"x" | [b'q', b'a'..=b't', _] => Tag::Private,
            b"zxx" => Tag::NoLanguage,
            b"und" | b"mis" | b"mul" => Tag::Unspecific,
            code if is_registered(code) => Tag::Language,
            _ => Tag::Unknown,
        }
    }

    /// Whether the tag says what language the content is in, or that it is in none.
    pub fn is_declaration(self) -> bool {
        matches!(self, Tag::Language | Tag::Irregular | Tag::NoLanguage)
    }

    /// What is wrong with the tag as the language of a part of the content. Some programs write
    /// `x-none` for text whose language they do not know, so a private code is no failure there:
    /// the declaration around it holds.
    pub fn problem(self) -> Option<Problem> {
        match self {
            Tag::Malformed => Some(("malformed", "is not a valid language tag", "failed")),
            Tag::Unknown => Some(("unknown", "is not a registered language code", "failed")),
            Tag::Private => Some((
                "private",
                "is a private code that other software cannot interpret",
                "warning",
            )),
            Tag::Irregular => Some((
                "irregular",
                "uses an old \"i-\" registration that few tools support",
                "warning",
            )),
            Tag::Language | Tag::NoLanguage | Tag::Empty | Tag::Unspecific => None,
        }
    }

    /// What is wrong with the tag as the language of a whole document.
    pub fn problem_in_catalog(self) -> Option<Problem> {
        match self {
            Tag::Private => self.problem().map(|(id, text, _)| (id, text, "failed")),
            Tag::Unspecific => Some((
                "unspecific",
                "is a code for an undetermined language or for several languages",
                "failed",
            )),
            Tag::NoLanguage => Some((
                "none",
                "is the code for content that is not in a language",
                "warning",
            )),
            _ => self.problem(),
        }
    }
}

/// Whether two or three lower-case letters are the code of a language.
fn is_registered(code: &[u8]) -> bool {
    let first = match code.len() {
        2 => 0,
        3 => 26 * 26,
        _ => return false,
    };
    let letters = code.iter().map(|letter| usize::from(letter - b'a'));
    let place = first + letters.fold(0, |sum, letter| sum * 26 + letter);
    REGISTERED[place / 64] >> (place % 64) & 1 == 1
}

/// Whether a tag that says something ends with a zero byte, as a string in C does. Programs that are
/// written in C do not notice, but it is no part of a tag (RFC 3066, 2.1).
pub fn ends_in_zero(text: &str) -> bool {
    text.ends_with('\0') && Tag::read(text) != Tag::Empty
}

/// The end of the caption of a finding about such a tag.
pub const ENDS_IN_ZERO: &str = "ends with a zero byte, which a language tag may not have";

/// Says in a finding what `/Lang` is.
pub fn describe(text: &str) -> String {
    let code = text.split('-').next().unwrap_or_default();
    let hint = if code.len() == 3 && Tag::read(text) == Tag::Unknown {
        " (a language with a code of two letters has no code of three letters)"
    } else {
        ""
    };
    format!("/Lang is {}{hint}", quoted(text))
}

/// The value of a `/Lang`. It keeps a zero byte at the end, which other texts lose.
pub fn value(object: &Object) -> Option<String> {
    let mut text = get_str(object)?;
    if matches!(object, Object::String(bytes, _) if bytes.ends_with(b"\0")) && !text.ends_with('\0')
    {
        text.push('\0');
    }
    Some(text)
}

/// The `/Lang` of a catalog or a structure element.
pub fn entry(doc: &Document, dict: &Dictionary) -> Option<String> {
    get_dict_entry(doc, dict, b"Lang").and_then(value)
}

/// Whether the `/Lang` of a catalog or a structure element is a declaration.
pub fn is_declared(doc: &Document, dict: &Dictionary) -> bool {
    entry(doc, dict).is_some_and(|text| Tag::read(&text).is_declaration())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn codes_are_those_of_the_registry() {
        for code in [
            "aa", "de", "en", "iw", "zu", "aaa", "cmn", "fil", "haw", "zza",
        ] {
            assert_eq!(Tag::read(code), Tag::Language, "{code}");
        }
        for code in [
            "jp", "xx", "zz", "ger", "eng", "zzz", "a", "engl", "deutsch",
        ] {
            assert_ne!(Tag::read(code), Tag::Language, "{code}");
        }
        let count: u32 = REGISTERED.iter().map(|word| word.count_ones()).sum();
        assert_eq!(count, 8262);
    }

    #[test]
    fn the_whole_tag_has_a_form() {
        for text in [
            "en-US",
            "EN-us",
            "zh-Hant-TW",
            "de-CH-1996",
            "en-x-own",
            "en-US\0",
        ] {
            assert_eq!(Tag::read(text), Tag::Language, "{text}");
        }
        for text in [
            "en_US",
            "en-",
            "-en",
            "en--US",
            "en US",
            "en-123456789",
            "e1",
            "\u{440}\u{443}",
            "en\0US",
        ] {
            assert_eq!(Tag::read(text), Tag::Malformed, "{text}");
        }
    }
}
