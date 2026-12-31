// Copyright 2026 Matias Miranda Noriega (NullPtrError)
// SPDX-License-Identifier: MPL-2.0

//! `url-text` (quality): a web or e-mail address in the text is a link, so that nobody has to copy
//! it. A link without a tag counts here; `link-tagging` reports what is wrong with it.

use crate::collector::IssueCollector;
use crate::content_model::{each_parallel, union_all, Leaf, LeafKind, Mark, PageContent};
use crate::context::ValidationContext;
use crate::fasthash::{FastMap, FastSet};
use crate::models::{quoted, Bounds, Occurrence};
use crate::rules::link_color::link_areas;
use crate::rules::text_runs::neighbours;
use crate::structure_model::StructureModel;
use std::ops::Range;

/// Pages with fewer leaves are read by one thread.
const LEAVES_FOR_THREADS: usize = 16_384;
/// Characters of the name of a server that are read.
const LONGEST_HOST: usize = 256;
/// How many characters are compared with links, for each page.
const MOST_WORK: usize = 20_000_000;

/// An address in a marked-content sequence.
struct Address<'a> {
    /// The structure element that the sequence belongs to.
    owner: Option<&'a str>,
    text: String,
    bounds: Bounds,
    /// The places of its characters, if they are known.
    cells: Vec<Bounds>,
}

impl Address<'_> {
    /// Whether at least half of it is on one of the `areas`, or `None` if that takes too long.
    fn is_on(&self, areas: &[Bounds], work: &mut usize) -> Option<bool> {
        let cells = match self.cells.as_slice() {
            [] => std::slice::from_ref(&self.bounds),
            cells => cells,
        };
        *work = work.checked_sub(areas.len() * cells.len())?;
        let is_in = |cell: &&Bounds| {
            let (x, y) = (
                (cell.left + cell.right) / 2.0,
                (cell.bottom + cell.top) / 2.0,
            );
            let mut areas = areas.iter();
            areas.any(|a| a.left <= x && x <= a.right && a.bottom <= y && y <= a.top)
        };
        Some(cells.iter().filter(is_in).count() * 2 >= cells.len())
    }
}

pub fn check_web_addresses(
    ctx: &ValidationContext,
    model: &StructureModel,
    pages: &[PageContent],
    collector: &mut IssueCollector,
) {
    let leaves: usize = pages.iter().map(|page| page.leaves.len()).sum();
    let threads = match leaves {
        0..LEAVES_FOR_THREADS => 1,
        _ => std::thread::available_parallelism().map_or(1, usize::from),
    };
    let found = each_parallel(pages.len(), threads.min(8), &[], usize::MAX, &|index| {
        addresses_on(&pages[index])
    });
    for (page, addresses) in pages.iter().zip(found) {
        let mut areas = None;
        let mut work = MOST_WORK;
        for address in addresses {
            let has_tag = address.owner.is_some_and(|owner| {
                model.owner_attached(owner) && model.owner_chain_role(owner, "Link")
            });
            let is_link = if has_tag {
                Some(true)
            } else {
                address.is_on(
                    areas.get_or_insert_with(|| link_areas(ctx, page)),
                    &mut work,
                )
            };
            let Some(is_link) = is_link else { break };
            if is_link {
                collector.record_pass(&["quality"]);
                continue;
            }
            let place = Occurrence::at(Some(page.page_number), Some(address.bounds));
            collector.add_issue(
                "url-text/no-link",
                "Web address in the text is not a link",
                "failed",
                &["quality"],
                place.about(quoted(&address.text)),
            );
        }
    }
}

/// A part of what readers get of a sequence.
enum Piece<'a> {
    /// `/Alt` or `/ActualText`, which stands for the content.
    Text(&'a str),
    Strings(&'a Leaf),
}

/// The addresses that `page` shows in tagged content.
fn addresses_on(page: &PageContent) -> Vec<Address<'_>> {
    // The leaves of each sequence, with the depth of its mark in them.
    let mut order: Vec<(&Mark, Vec<(usize, usize)>)> = Vec::new();
    let mut numbers: FastMap<u64, usize> = Default::default();
    for (index, leaf) in page.leaves.iter().enumerate() {
        for (depth, mark) in leaf.marks.iter().enumerate() {
            let Some(sequence) = mark.seq else { continue };
            if mark.mcid.is_none() || mark.tag == "Artifact" {
                continue;
            }
            let number = *numbers.entry(sequence).or_insert(order.len());
            if number == order.len() {
                order.push((mark, Vec::new()));
            }
            order[number].1.push((index, depth));
        }
    }
    let crop = page.crop_box.or(page.media_box).map(Bounds::in_order);
    let is_on_page = |bounds: &Bounds| {
        let bounds = bounds.in_order();
        crop.is_some_and(|crop| {
            crop.right > bounds.left
                && crop.left < bounds.right
                && crop.top > bounds.bottom
                && crop.bottom < bounds.top
        })
    };
    let mut found = Vec::new();
    let (mut pieces, mut text) = (Vec::new(), String::new());
    for (mark, leaves) in order {
        read(page, mark, &leaves, &mut pieces);
        text.clear();
        pieces.iter().for_each(|piece| piece.add_to(&mut text));
        if !may_have_address(&text) {
            continue;
        }
        let (characters, cells) = characters(&pieces);
        for range in addresses(&characters) {
            let cells: Vec<Bounds> = cells[range.clone()].iter().flatten().copied().collect();
            let bounds = union_all(cells.iter().copied())
                .or_else(|| page.bounds_of(leaves.iter().map(|&(leaf, _)| leaf)));
            let Some(bounds) = bounds.filter(is_on_page) else {
                continue;
            };
            found.push(Address {
                owner: mark.owner.as_deref(),
                text: characters[range].iter().collect(),
                bounds,
                cells,
            });
        }
    }
    found
}

/// Reads the sequence of `mark` into `pieces`.
fn read<'a>(
    page: &'a PageContent,
    mark: &'a Mark,
    leaves: &[(usize, usize)],
    pieces: &mut Vec<Piece<'a>>,
) {
    pieces.clear();
    let own_text = |mark: &'a Mark| mark.alt.as_deref().or(mark.actual_text.as_deref());
    if let Some(text) = own_text(mark) {
        pieces.push(Piece::Text(text));
        return;
    }
    let mut replaced = FastSet::default();
    for &(index, depth) in leaves {
        let leaf = &page.leaves[index];
        let mut inner = leaf.marks[depth + 1..].iter();
        if let Some((mark, text)) = inner.find_map(|mark| Some((mark, own_text(mark)?))) {
            if replaced.insert(mark.seq) {
                pieces.push(Piece::Text(text));
            }
            continue;
        }
        // The text of a form that is painted in the sequence belongs to the form.
        let stream = leaf.in_form.then(|| leaf.raw.get_str("streamObjectId"));
        if leaf.kind == LeafKind::Text && stream.flatten() == mark.stream.as_deref() {
            pieces.push(Piece::Strings(leaf));
        }
    }
}

/// Stands for a character that has no text.
const UNKNOWN: &str = "\u{FFFD}";

impl Piece<'_> {
    fn add_to(&self, text: &mut String) {
        match self {
            Self::Text(own) => text.push_str(own),
            Self::Strings(leaf) => text.extend(
                (leaf.strings.items())
                    .filter_map(|glyph| glyph.text.as_deref().or((!glyph.nul).then_some(UNKNOWN))),
            ),
        }
    }
}

/// The characters of the pieces and their places, with a space or an end of a line between strings
/// that are apart.
fn characters(pieces: &[Piece]) -> (Vec<char>, Vec<Option<Bounds>>) {
    let (mut characters, mut cells) = (Vec::new(), Vec::new());
    let mut last: Option<Bounds> = None;
    for piece in pieces {
        let leaf = match piece {
            Piece::Text(own) => {
                characters.extend(own.chars());
                cells.resize(characters.len(), None);
                last = None;
                continue;
            }
            Piece::Strings(leaf) => leaf,
        };
        for (string, glyphs) in leaf.strings.iter().enumerate() {
            let place = leaf.bounds(string);
            if let Some((last, next)) = last.as_ref().zip(place.as_ref()) {
                match neighbours(last, next) {
                    None => characters.push('\n'),
                    Some(true) => characters.push(' '),
                    Some(false) => {}
                }
                cells.resize(characters.len(), None);
            }
            last = place.or(last);
            let places = leaf.glyph_rects.get(string).unwrap_or_default();
            for (index, glyph) in glyphs.unwrap_or_default().iter().enumerate() {
                let text = glyph.text.as_deref().or((!glyph.nul).then_some(UNKNOWN));
                characters.extend(text.unwrap_or_default().chars());
                cells.resize(characters.len(), places.get(index).copied().or(place));
            }
        }
    }
    (characters, cells)
}

/// Whether `text` can have an address in it. Most texts have none, and this is quick to find out.
fn may_have_address(text: &str) -> bool {
    let bytes = text.as_bytes();
    let starts = |three: &[u8]| {
        three[0] == b'@' || three.eq_ignore_ascii_case(b"www") || three.eq_ignore_ascii_case(b"htt")
    };
    bytes.contains(&b'.') && bytes.windows(3).any(starts)
}

/// Finds web addresses (`http://`, `https://`, `www.`) and e-mail addresses, but not those that are
/// a value in a piece of code, such as `xmlns="http://www.w3.org/1999/xhtml"`.
fn addresses(text: &[char]) -> Vec<Range<usize>> {
    let mut found = Vec::new();
    let (mut at, mut end) = (0, 0);
    while at < text.len() {
        let address = match text[at] {
            'h' | 'H' | 'w' | 'W' => web_address(text, at),
            '@' => mail_address(text, end, at),
            _ => None,
        };
        at += 1;
        if let Some(address) = address {
            end = address.end;
            at = at.max(end);
            if !is_value(&text[..address.start]) && !is_namespace_uri(&text[..address.start]) {
                found.push(address);
            }
        }
    }
    found
}

/// The web address that starts at `start`.
fn web_address(text: &[char], start: usize) -> Option<Range<usize>> {
    let has = |prefix: &str| {
        let mut characters = text[start..].iter().map(char::to_ascii_lowercase);
        prefix.chars().all(|c| characters.next() == Some(c))
    };
    let is_host = |c: &&char| c.is_ascii_alphanumeric() || "-@:%._+~#=".contains(**c);
    // There are also names such as `www2`.
    let prefix = ["http://", "https://", "www"]
        .into_iter()
        .find(|p| has(p))?;
    let host = text[start + prefix.len()..].iter().take(LONGEST_HOST);
    let host: Vec<char> = host.take_while(is_host).copied().collect();
    let dots = if prefix == "www" { 2 } else { 1 };
    let mut names = host.split(|c| *c == '.');
    let first = names.next()?;
    let has_names = names.filter(|name| !name.is_empty()).count() >= dots;
    if !has_names || (prefix != "www" && first.is_empty()) {
        return None;
    }
    let length = text[start..].iter().take_while(|c| goes_on(**c)).count();
    Some(start..without_closing(text, start..start + length))
}

/// Whether `c` can be in the middle of an address.
fn goes_on(c: char) -> bool {
    match c {
        '<' | '>' | '"' => false,
        // Ligatures
        '\u{FB00}'..='\u{FB06}' => true,
        // Chinese and Japanese text goes on without a blank.
        _ => c.is_ascii_graphic() || (c.is_alphabetic() && c < '\u{2E80}'),
    }
}

/// The end of `address` without the signs that belong to the sentence around it.
fn without_closing(text: &[char], address: Range<usize>) -> usize {
    let count = |sign| {
        let signs = text[address.clone()].iter();
        signs.filter(|c| **c == sign).count()
    };
    // Brackets that nothing in the address opens.
    let mut extra = [('(', ')'), ('[', ']'), ('{', '}')]
        .map(|(open, close)| (close, count(close).saturating_sub(count(open))));
    let mut end = address.end;
    while end > address.start {
        let last = text[end - 1];
        if let Some((_, extra)) = extra.iter_mut().find(|(c, extra)| *c == last && *extra > 0) {
            *extra -= 1;
        } else if !".,;:!?'*".contains(last) {
            break;
        }
        end -= 1;
    }
    end
}

/// The e-mail address with the `@` at `at`, which starts at `first` or after it.
fn mail_address(text: &[char], first: usize, at: usize) -> Option<Range<usize>> {
    let is_name = |c: &&char| c.is_ascii_alphanumeric() || "._%+-".contains(**c);
    let is_host = |c: &&char| c.is_ascii_alphanumeric() || ".-".contains(**c);
    let name = text[first..at].iter().rev().take(LONGEST_HOST);
    let start = at - name.take_while(is_name).count();
    let start = start + (text[start..at].iter().take_while(|c| **c == '.')).count();
    let host = text[at + 1..].iter().take(LONGEST_HOST);
    let host = &text[at + 1..][..host.take_while(is_host).count()];
    let closing = host.iter().rev().take_while(|c| !c.is_ascii_alphanumeric());
    let host = &host[..host.len() - closing.count()];
    let dot = host.iter().rposition(|c| *c == '.')?;
    let is_mail = start < at && dot > 0 && host[dot + 1].is_ascii_alphabetic();
    is_mail.then_some(start..at + 1 + host.len())
}

/// Whether what comes after `before` is the value of an attribute, as in `name="value"`.
fn is_value(before: &[char]) -> bool {
    let Some((quote, before)) = before.split_last() else {
        return false;
    };
    let is_blank = |c: &&char| c.is_whitespace();
    matches!(quote, '"' | '\'' | '\u{201C}' | '\u{201D}' | '\u{2019}')
        && before.iter().rev().find(|c| !is_blank(c)) == Some(&'=')
}

/// Whether what comes after `before` is introduced in prose as an XML namespace identifier
/// (for example `namespace http://ns.adobe.com/xdp/` or `namespace URI: http://...`), which is
/// an identifier rather than a navigable web link.
fn is_namespace_uri(before: &[char]) -> bool {
    let mut end = before.len();
    while end > 0
        && (before[end - 1].is_whitespace()
            || matches!(
                before[end - 1],
                ':' | '"' | '\'' | '\u{201C}' | '\u{2018}' | '<' | '(' | '['
            ))
    {
        end -= 1;
    }
    let word_before = |pos: usize| -> Option<(usize, String)> {
        let mut e = pos;
        while e > 0 && before[e - 1].is_whitespace() {
            e -= 1;
        }
        let mut s = e;
        while s > 0 && before[s - 1].is_ascii_alphabetic() {
            s -= 1;
        }
        (s < e).then(|| {
            (
                s,
                before[s..e]
                    .iter()
                    .map(char::to_ascii_lowercase)
                    .collect::<String>(),
            )
        })
    };
    let Some((prev_pos, word)) = word_before(end) else {
        return false;
    };
    if matches!(word.as_str(), "namespace" | "xmlns") {
        return true;
    }
    if matches!(word.as_str(), "of" | "uri" | "urn" | "identifier" | "name") {
        return word_before(prev_pos).is_some_and(|(_, w)| w == "namespace");
    }
    false
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn addresses_end_where_the_sentence_goes_on() {
        let cases: [(&str, &[&str]); 20] = [
            (
                "See https://example.com/ for more.",
                &["https://example.com/"],
            ),
            ("(www.example.com).", &["www.example.com"]),
            (
                "WWW2.example.com, HTTP://A.B!",
                &["WWW2.example.com", "HTTP://A.B"],
            ),
            ("https://example.com/a_(b)", &["https://example.com/a_(b)"]),
            (
                "(https://example.com/a_(b))",
                &["https://example.com/a_(b)"],
            ),
            (
                "<http://example.com/?a=1&b=2>",
                &["http://example.com/?a=1&b=2"],
            ),
            ("http://user@example.com/", &["http://user@example.com/"]),
            (
                "\u{ff08}http://example.com/a\u{ff09}\u{4f60}",
                &["http://example.com/a"],
            ),
            (
                "http://example.com/\u{fc}ber",
                &["http://example.com/\u{fc}ber"],
            ),
            (
                "mailto:first.last@old-town.example.org.",
                &["first.last@old-town.example.org"],
            ),
            (
                "a@example.com;b@example.com",
                &["a@example.com", "b@example.com"],
            ),
            ("...a@example.com", &["a@example.com"]),
            ("Here:http://example.com\nNext", &["http://example.com"]),
            (
                "<a xmlns=\"http://example.com/ns\" b = 'http://example.com/ns'>",
                &[],
            ),
            (
                "Each packet uses the namespace of http://ns.example.org/app/.",
                &[],
            ),
            (
                "Target namespace URI: http://ns.example.org/schema/1.0",
                &[],
            ),
            ("Declared under xmlns \"http://ns.example.org/v2\"", &[]),
            (
                "See the namespace guide at https://example.org/docs for details.",
                &["https://example.org/docs"],
            ),
            ("www.example, http://localhost/a.b, www...", &[]),
            ("@example.com, a@example, 3@5.50, a@.com, a@", &[]),
        ];
        for (text, expected) in cases {
            let characters: Vec<char> = text.chars().collect();
            let found = addresses(&characters).into_iter();
            let found: Vec<String> = found.map(|r| characters[r].iter().collect()).collect();
            assert_eq!(found, expected, "{text}");
            assert!(expected.is_empty() || may_have_address(text), "{text}");
        }
    }
}
