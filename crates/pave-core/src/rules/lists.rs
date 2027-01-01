// Copyright 2026 Matias Miranda Noriega (NullPtrError)
// SPDX-License-Identifier: MPL-2.0

//! `list-numbering`: an ordered list has an explicit `ListNumbering` attribute (ISO 14289-1, 7.6)
//! that names the style of its labels (ISO 32000-1, Table 347).
//!
//! No entry of the file says that a list is ordered, so the labels have to show it: every item of
//! the list has one, and they count upwards one by one in the same style.
//!
//! `list-label`: the label of a list item is in an `Lbl` element (ISO 32000-1, Table 336).
//!
//! `list-tagging`: the same labels show where a list is not tagged as one (Matterhorn 16-003).

use crate::collector::IssueCollector;
use crate::content_model::{union, LeafKind, PageContent};
use crate::fasthash::{FastMap, FastSet};
use crate::models::{Bounds, Occurrence};
use crate::pdf_utils::get_name_string;
use crate::rules::artifacted::text as leaf_text;
use crate::rules::readable::Readable;
use crate::rules::reading_order::{is_in_a_line, turned};
use crate::rules::text::{append_sequence_text, page_by_number, Extent};
use crate::rules::texts::Texts;
use crate::structure_model::{ContentRef, Kid, StructureModel};

const PDFUA: &[&str] = &["pdfua"];
const QUALITY: &[&str] = &["quality"];
/// How far to look for a label. It stands at the start of an element, and a file may nest many
/// elements around the same content.
const LABEL_KIDS: usize = 500;
/// Two numbered paragraphs in a row may be chance.
const FEWEST_NUMBERED: usize = 3;
const FEWEST_BULLETED: usize = 2;
/// Longer text is no label. The longest Roman number below 4000 has 15 letters.
const LABEL_LENGTH: usize = 24;

/// The numbering styles of `ListNumbering`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Style {
    Decimal,
    UpperRoman,
    LowerRoman,
    UpperAlpha,
    LowerAlpha,
}

impl Style {
    const ALL: [Style; 5] = [
        Style::Decimal,
        Style::UpperRoman,
        Style::LowerRoman,
        Style::UpperAlpha,
        Style::LowerAlpha,
    ];

    fn name(self) -> &'static str {
        match self {
            Style::Decimal => "Decimal",
            Style::UpperRoman => "UpperRoman",
            Style::LowerRoman => "LowerRoman",
            Style::UpperAlpha => "UpperAlpha",
            Style::LowerAlpha => "LowerAlpha",
        }
    }

    /// The value of `number` in this style. `I` is 1 in one style and 9 in another.
    fn value(self, number: &str) -> Option<u32> {
        let all = |test: fn(&u8) -> bool| !number.is_empty() && number.as_bytes().iter().all(test);
        match self {
            Style::Decimal => (number.len() <= 4 && all(u8::is_ascii_digit))
                .then(|| number.parse().ok())
                .flatten(),
            Style::UpperRoman if all(u8::is_ascii_uppercase) => roman(number),
            Style::LowerRoman if all(u8::is_ascii_lowercase) => roman(&number.to_ascii_uppercase()),
            Style::UpperAlpha if number.len() == 1 && all(u8::is_ascii_uppercase) => {
                Some(u32::from(number.as_bytes()[0] - b'A') + 1)
            }
            Style::LowerAlpha if number.len() == 1 && all(u8::is_ascii_lowercase) => {
                Some(u32::from(number.as_bytes()[0] - b'a') + 1)
            }
            _ => None,
        }
    }
}

/// The value of a Roman number in capital letters, if it is written in the usual way.
fn roman(number: &str) -> Option<u32> {
    const DIGITS: [(&str, u32); 13] = [
        ("M", 1000),
        ("CM", 900),
        ("D", 500),
        ("CD", 400),
        ("C", 100),
        ("XC", 90),
        ("L", 50),
        ("XL", 40),
        ("X", 10),
        ("IX", 9),
        ("V", 5),
        ("IV", 4),
        ("I", 1),
    ];
    let (mut rest, mut value) = (number, 0);
    for (digit, worth) in DIGITS {
        let most = if digit.len() == 1 && !matches!(worth, 5 | 50 | 500) {
            3
        } else {
            1
        };
        for _ in 0..most {
            let Some(after) = rest.strip_prefix(digit) else {
                break;
            };
            rest = after;
            value += worth;
        }
    }
    (rest.is_empty() && value > 0).then_some(value)
}

fn is_opening(c: char) -> bool {
    matches!(c, '(' | '[')
}

fn is_closing(c: char) -> bool {
    matches!(c, '.' | ')' | ']' | ':')
}

/// The label of a list item.
struct Label {
    text: String,
    /// The range of `text` without the punctuation around it.
    number: std::ops::Range<usize>,
}

impl Label {
    /// Reads the text of an `Lbl` element, which is the label and nothing else.
    fn tagged(text: &str) -> Option<Label> {
        let text = trimmed(text);
        let start = text.len() - text.trim_start_matches(is_opening).len();
        let end = text.trim_end_matches(is_closing).len();
        (start < end && text.len() < LABEL_LENGTH).then(|| Label {
            text: text.to_string(),
            number: start..end,
        })
    }

    /// Reads the label at the start of an item without an `Lbl` element. Punctuation has to end
    /// it: in "3.5 mm" and "A dog" nothing is a label. A colon ends the number of a program line.
    fn untagged(text: &str) -> Option<Label> {
        let text = trimmed(text);
        let start = text.len() - text.trim_start_matches(is_opening).len();
        let end = start + text[start..].find(is_closing)?;
        let after = text[end..].trim_start_matches(is_closing);
        let ends = if text[end..].starts_with(':') {
            false
        } else if text[start..end].bytes().all(|b| b.is_ascii_digit()) {
            !after.starts_with(|c: char| c.is_ascii_digit())
        } else {
            after.starts_with(char::is_whitespace)
        };
        (start < end && ends).then(|| Label {
            text: text[..text.len() - after.len()].to_string(),
            number: start..end,
        })
    }

    fn number(&self) -> &str {
        &self.text[self.number.clone()]
    }

    fn has_punctuation(&self) -> bool {
        self.number.len() < self.text.len()
    }
}

/// Whether a text starts with a number or letter that counts the items of a list, such as "b.".
pub(super) fn starts_with_label(text: &str) -> bool {
    let is_number = |label: Label| {
        let mut styles = Style::ALL.iter();
        styles.any(|style| style.value(label.number()).is_some())
    };
    Label::untagged(text).is_some_and(is_number)
}

/// `text` without white space and invisible characters around it.
pub(super) fn trimmed(text: &str) -> &str {
    text.trim_matches(|c: char| {
        c.is_whitespace() || matches!(c, '\0' | '\u{ad}' | '\u{200b}'..='\u{200f}' | '\u{feff}')
    })
}

/// Labels that count upwards one by one, in every style in which they can be read.
#[derive(Clone, Copy)]
struct Count {
    /// The first and the last value in each of the styles.
    values: [Option<(u32, u32)>; Style::ALL.len()],
    labels: usize,
    punctuated: bool,
}

impl Count {
    fn starting_with(label: &Label) -> Option<Count> {
        let values = Style::ALL.map(|style| style.value(label.number()).map(|v| (v, v)));
        values.iter().any(Option::is_some).then(|| Count {
            values,
            labels: 1,
            punctuated: label.has_punctuation(),
        })
    }

    /// Adds the next label. Returns `false`, and changes nothing, if it does not go on counting.
    fn add(&mut self, label: &Label) -> bool {
        let mut values = self.values;
        for (style, value) in Style::ALL.into_iter().zip(&mut values) {
            *value = value.and_then(|(first, last)| {
                (style.value(label.number())? == last + 1).then_some((first, last + 1))
            });
        }
        if values.iter().all(Option::is_none) {
            return false;
        }
        self.values = values;
        self.labels += 1;
        self.punctuated &= label.has_punctuation();
        true
    }

    fn of(labels: &[Label]) -> Option<Count> {
        let mut count = Count::starting_with(labels.first()?)?;
        labels[1..].iter().all(|l| count.add(l)).then_some(count)
    }

    /// The style of at least two labels. Numbers without punctuation have to start at 1, because
    /// 2019 and 2020 are years.
    fn style(&self) -> Option<Style> {
        let mut read = Style::ALL.into_iter().zip(self.values);
        read.find_map(|(style, value)| {
            let (first, _) = value?;
            (self.labels >= 2 && (self.punctuated || first == 1)).then_some(style)
        })
    }
}

/// The start of the text of element `index`, long enough for a label. The text of inner lists
/// belongs to their own items.
fn opening_text(model: &StructureModel, index: usize, pages: &[PageContent]) -> String {
    let mut text = String::new();
    opening_text_into(model, index, pages, &mut text);
    text
}

fn opening_text_into(
    model: &StructureModel,
    index: usize,
    pages: &[PageContent],
    text: &mut String,
) {
    text.clear();
    let mut kids_left = LABEL_KIDS;
    add_text(model, index, pages, LABEL_LENGTH, text, &mut kids_left);
}

/// Like `opening_text`, also using `/ActualText` on structure elements (ISO 32000-1, 14.9.4) and
/// optionally skipping `Lbl` children so `LBody` text can be inspected after blank labels.
fn opening_text_with_actual(
    model: &StructureModel,
    index: usize,
    pages: &[PageContent],
    skip_lbl: bool,
) -> String {
    let mut text = String::new();
    let mut kids_left = LABEL_KIDS;
    add_text_with_actual(
        model,
        index,
        pages,
        LABEL_LENGTH,
        skip_lbl,
        &mut text,
        &mut kids_left,
    );
    text
}

fn add_text_with_actual(
    model: &StructureModel,
    index: usize,
    pages: &[PageContent],
    length: usize,
    skip_lbl: bool,
    text: &mut String,
    kids_left: &mut usize,
) {
    if let Some(actual) = model.text_entry(index, b"ActualText") {
        if !actual.is_empty() {
            text.push_str(&actual);
            return;
        }
    }
    let extent = Extent {
        bytes: length,
        leaves: length.max(100),
    };
    let element = &model.elements[index];
    for kid in &element.kids {
        if *kids_left == 0 || trimmed(text).len() >= length {
            return;
        }
        *kids_left -= 1;
        match *kid {
            Kid::Element(kid) => {
                let role = model.elements[kid].mapped.as_str();
                if role != "L" && (!skip_lbl || role != "Lbl") {
                    add_text_with_actual(model, kid, pages, length, skip_lbl, text, kids_left);
                }
            }
            Kid::Content(at) => {
                let Some(ContentRef::Mcid {
                    page: Some(page),
                    stream,
                    mcid,
                    ..
                }) = element.content.get(at)
                else {
                    continue;
                };
                if let Some(page) = page_by_number(pages, *page) {
                    append_sequence_text(page, *stream, *mcid, extent, text);
                }
            }
        }
    }
}

/// The text of element `index` without inner lists, at least its first `length` bytes.
pub(super) fn start_of_text(
    model: &StructureModel,
    index: usize,
    pages: &[PageContent],
    length: usize,
) -> String {
    let mut text = String::new();
    let mut kids_left = LABEL_KIDS;
    add_text(model, index, pages, length, &mut text, &mut kids_left);
    text
}

fn add_text(
    model: &StructureModel,
    index: usize,
    pages: &[PageContent],
    length: usize,
    text: &mut String,
    kids_left: &mut usize,
) {
    let extent = Extent {
        bytes: length,
        leaves: length.max(100),
    };
    let element = &model.elements[index];
    for kid in &element.kids {
        if *kids_left == 0 || trimmed(text).len() >= length {
            return;
        }
        *kids_left -= 1;
        match *kid {
            Kid::Element(kid) if model.elements[kid].mapped != "L" => {
                add_text(model, kid, pages, length, text, kids_left);
            }
            Kid::Element(_) => {}
            Kid::Content(at) => {
                let Some(ContentRef::Mcid {
                    page: Some(page),
                    stream,
                    mcid,
                    ..
                }) = element.content.get(at)
                else {
                    continue;
                };
                if let Some(page) = page_by_number(pages, *page) {
                    append_sequence_text(page, *stream, *mcid, extent, text);
                }
            }
        }
    }
}

/// The labels of the list `index`, if all of its items have one.
fn labels_with_buf(
    model: &StructureModel,
    index: usize,
    pages: &[PageContent],
    buf: &mut String,
) -> Option<Vec<Label>> {
    let is = |kid: &usize, tag: &str| model.elements[*kid].mapped == tag;
    let mut tagged = None;
    model
        .kid_elements(index)
        .filter(|kid| is(kid, "LI"))
        .map(|item| {
            let label = model.kid_elements(item).find(|kid| is(kid, "Lbl"));
            if *tagged.get_or_insert(label.is_some()) != label.is_some() {
                return None;
            }
            opening_text_into(model, label.unwrap_or(item), pages, buf);
            match label {
                Some(_) => Label::tagged(buf),
                None => Label::untagged(buf),
            }
        })
        .collect()
}

/// The labels of the list `index`, if all of its items have one.
fn labels(model: &StructureModel, index: usize, pages: &[PageContent]) -> Option<Vec<Label>> {
    let mut buf = String::new();
    labels_with_buf(model, index, pages, &mut buf)
}

/// Whether an item of the list `index` has a label element.
fn has_labels(model: &StructureModel, index: usize) -> bool {
    let is = |kid: usize, tag: &str| model.elements[kid].mapped == tag;
    let mut items = model.kid_elements(index).filter(|&kid| is(kid, "LI"));
    items.any(|item| model.kid_elements(item).any(|kid| is(kid, "Lbl")))
}

/// The value of `ListNumbering` on element `index` itself.
fn own_numbering(model: &StructureModel, index: usize) -> Option<String> {
    let value = model.owned_attribute(index, "List", b"ListNumbering");
    value.and_then(get_name_string)
}

/// The value of `ListNumbering` that holds for element `index`: its own or an inherited one.
fn numbering(model: &StructureModel, index: usize) -> Option<(String, bool)> {
    if let Some(own) = own_numbering(model, index) {
        return Some((own, true));
    }
    std::iter::successors(model.elements[index].parent, |&p| model.elements[p].parent)
        .find_map(|p| own_numbering(model, p))
        .map(|inherited| (inherited, false))
}

/// Whether an `Lbl` element carries a real label (non-blank text, `/ActualText`, `/Alt`,
/// `Figure`/`Formula`, or an object reference).
fn is_non_blank_label(model: &StructureModel, label: usize, pages: &[PageContent]) -> bool {
    if !trimmed(&opening_text_with_actual(model, label, pages, false)).is_empty() {
        return true;
    }
    let mut stack = vec![label];
    let mut left = LABEL_KIDS;
    while let Some(index) = stack.pop() {
        if left == 0 {
            break;
        }
        left -= 1;
        let elem = &model.elements[index];
        if matches!(elem.mapped.as_str(), "Figure" | "Formula")
            || model
                .text_entry(index, b"Alt")
                .is_some_and(|s| !trimmed(&s).is_empty())
            || elem
                .content
                .iter()
                .any(|c| matches!(c, ContentRef::Objr { .. }))
        {
            return true;
        }
        for &kid in &elem.kids {
            if let Kid::Element(child) = kid {
                stack.push(child);
            }
        }
    }
    false
}

/// Whether a list item carries real body content rather than being an empty or bullet-only
/// placeholder left behind in the structure tree.
fn item_has_body_content(model: &StructureModel, item: usize, text: &str) -> bool {
    let trimmed_text = trimmed(text);
    if !trimmed_text.is_empty() {
        let mut chars = trimmed_text.chars();
        if let Some(first) = chars.next() {
            let bullet_only = is_bullet(first) && trimmed(chars.as_str()).is_empty();
            if !bullet_only {
                return true;
            }
        }
    }
    let mut stack = vec![item];
    let mut left = LABEL_KIDS;
    while let Some(index) = stack.pop() {
        if left == 0 {
            break;
        }
        left -= 1;
        let elem = &model.elements[index];
        if matches!(
            elem.mapped.as_str(),
            "Figure" | "Formula" | "Table" | "Form" | "Link"
        ) || (index != item && elem.mapped == "L")
            || elem
                .content
                .iter()
                .any(|c| matches!(c, ContentRef::Objr { .. }))
        {
            return true;
        }
        for &kid in &elem.kids {
            if let Kid::Element(child) = kid {
                stack.push(child);
            }
        }
    }
    false
}

/// A hierarchical dotted number at the start of an item body, such as `"8.1 "` or `"8.0 "`.
struct DottedLabel {
    text: String,
    parts: Vec<u32>,
    ends_in_zero: bool,
}

impl DottedLabel {
    fn parse(text: &str) -> Option<DottedLabel> {
        let text = trimmed(text);
        let token_end = text.find(char::is_whitespace)?;
        let token = &text[..token_end];
        if trimmed(&text[token_end..]).is_empty() {
            return None;
        }
        if token.ends_with(':') {
            return None;
        }
        let core = token.trim_end_matches(['.', ')', ']']);
        let raw_parts: Vec<&str> = core.split('.').collect();
        if !(2..=6).contains(&raw_parts.len()) {
            return None;
        }
        let mut parts = Vec::with_capacity(raw_parts.len());
        for part in &raw_parts {
            if part.is_empty() || part.len() > 4 || !part.bytes().all(|b| b.is_ascii_digit()) {
                return None;
            }
            parts.push(part.parse().ok()?);
        }
        if parts[0] == 0 {
            return None;
        }
        let ends_in_zero = raw_parts.len() == 2 && raw_parts[1] == "0";
        Some(DottedLabel {
            text: token.to_string(),
            parts,
            ends_in_zero,
        })
    }

    fn sequential(labels: &[DottedLabel]) -> bool {
        if labels.len() < 2 {
            return false;
        }
        let depth = labels[0].parts.len();
        if !labels.iter().all(|l| l.parts.len() == depth) {
            return false;
        }
        // Sub-numbered items sharing a prefix: 8.1, 8.2, 8.3 or 2.1.1, 2.1.2.
        let prefix = &labels[0].parts[..depth - 1];
        let same_prefix = labels.iter().all(|l| &l.parts[..depth - 1] == prefix)
            && labels
                .windows(2)
                .all(|w| w[1].parts[depth - 1] == w[0].parts[depth - 1] + 1);
        if same_prefix {
            return true;
        }
        // Major `.0` section items: 8.0, 9.0, 10.0.
        labels.iter().all(|l| l.ends_in_zero && l.parts[0] < 100)
            && labels
                .windows(2)
                .all(|w| w[1].parts[0] == w[0].parts[0] + 1)
    }
}

/// Bullet prefix at the start of an item body: a Unicode/symbol bullet or Word's hollow-circle
/// `'o'` followed by whitespace and item text.
fn body_bullet(text: &str) -> Option<char> {
    let text = trimmed(text);
    let mut chars = text.chars();
    let first = chars.next()?;
    if is_bullet(first) {
        return (!trimmed(chars.as_str()).is_empty()).then_some(first);
    }
    if first == 'o' {
        let rest = chars.as_str();
        let after_space = rest.trim_start_matches(char::is_whitespace);
        if after_space.len() < rest.len() && !trimmed(after_space).is_empty() {
            return Some('o');
        }
    }
    None
}

/// What the items of the list `index` start with, if that is a label in all of them, but in no
/// `Lbl` element. `labels` are the numbers that the items start with.
fn labels_in_bodies(
    model: &StructureModel,
    index: usize,
    pages: &[PageContent],
    labels: Option<&[Label]>,
) -> Option<String> {
    let is = |kid: usize, tag: &str| model.elements[kid].mapped == tag;
    let all_items: Vec<usize> = model
        .kid_elements(index)
        .filter(|&kid| is(kid, "LI"))
        .collect();
    let has_label = |&item: &usize| {
        model
            .kid_elements(item)
            .any(|kid| is(kid, "Lbl") && is_non_blank_label(model, kid, pages))
    };
    if all_items.is_empty() || all_items.iter().any(has_label) {
        return None;
    }
    let texts: Vec<String> = all_items
        .iter()
        .filter_map(|&item| {
            let text = opening_text_with_actual(model, item, pages, true);
            item_has_body_content(model, item, &text).then_some(text)
        })
        .collect();
    if texts.len() == 1 {
        let own = own_numbering(model, index)?;
        let text = trimmed(&texts[0]);
        if let Some(style) = Style::ALL.into_iter().find(|s| s.name() == own) {
            let label = Label::untagged(text)?;
            let rest = text.strip_prefix(&label.text)?;
            let has_body = rest.starts_with(char::is_whitespace) && !trimmed(rest).is_empty();
            let valid = label.has_punctuation()
                && has_body
                && style.value(label.number()).is_some_and(|v| v <= 999);
            return valid.then(|| format!("The item starts with {}", label.text));
        }
        if matches!(own.as_str(), "Disc" | "Circle" | "Square") {
            let mut chars = text.chars();
            let first = chars.next()?;
            return (is_bullet(first) && !trimmed(chars.as_str()).is_empty())
                .then(|| "The item starts with a bullet".to_string());
        }
        return None;
    }
    if texts.len() < 2 {
        return None;
    }
    if let Some(labels) = labels {
        if Count::of(labels).and_then(|c| c.style()).is_some() {
            return Some(format!(
                "The items start with {} and {}",
                labels[0].text, labels[1].text
            ));
        }
    }
    if let Some(body_labels) = texts
        .iter()
        .map(|t| Label::untagged(t))
        .collect::<Option<Vec<_>>>()
    {
        if Count::of(&body_labels).and_then(|c| c.style()).is_some() {
            return Some(format!(
                "The items start with {} and {}",
                body_labels[0].text, body_labels[1].text
            ));
        }
    }
    if let Some(dotted) = texts
        .iter()
        .map(|t| DottedLabel::parse(t))
        .collect::<Option<Vec<_>>>()
    {
        if DottedLabel::sequential(&dotted) {
            return Some(format!(
                "The items start with {} and {}",
                dotted[0].text, dotted[1].text
            ));
        }
    }
    let first = body_bullet(&texts[0])?;
    let is_list = texts[1..].iter().all(|t| body_bullet(t) == Some(first));
    is_list.then(|| "The items start with a bullet".to_string())
}

/// Says how `ListNumbering` and the bullets of the list `index` differ.
fn other_bullet(model: &StructureModel, index: usize, labels: &[Label]) -> Option<String> {
    let first = labels.first()?.text.chars().next()?;
    let is_label = |label: &Label| label.text.chars().eq([first]);
    let is_o_bullet = first == 'o' && labels.len() >= 2;
    if (!is_bullet(first) && !is_o_bullet) || !labels.iter().all(is_label) {
        return None;
    }
    let value = own_numbering(model, index)?;
    if value == "Ordered" || Style::ALL.iter().any(|s| s.name() == value) {
        return Some(format!(
            "ListNumbering is {value}, but the labels are bullets"
        ));
    }
    let kind = match first {
        '\u{b7}' | '\u{2022}' | '\u{25cf}' | '\u{f0b7}' => "Disc",
        '\u{25cb}' | '\u{25e6}' | 'o' => "Circle",
        '\u{25a0}' | '\u{25aa}' | '\u{25ab}' | '\u{f0a7}' => "Square",
        _ => return None,
    };
    (matches!(value.as_str(), "Disc" | "Circle" | "Square") && value != kind)
        .then(|| format!("ListNumbering is {value}, but the labels are of the kind {kind}"))
}

pub fn check_list_numbering(
    model: &StructureModel,
    pages: &[PageContent],
    part: u32,
    collector: &mut IssueCollector,
) {
    for (index, element) in model.elements.iter().enumerate() {
        if element.mapped != "L" {
            continue;
        }
        if part == 2 {
            let value = numbering(model, index).map(|(value, _)| value);
            let none = value.as_deref().is_none_or(|value| value == "None");
            if none && has_labels(model, index) {
                collector.add_element_issue_with(
                    model,
                    index,
                    "list-numbering/not-stated",
                    "List has labels, but does not state their kind (ListNumbering)",
                    "failed",
                    PDFUA,
                    match value {
                        Some(_) => "ListNumbering is None".to_string(),
                        None => "The list has no ListNumbering attribute".to_string(),
                    },
                );
                continue;
            }
        }
        let labels = labels(model, index, pages);
        if let Some(context) = labels_in_bodies(model, index, pages, labels.as_deref()) {
            let place = Occurrence {
                context: Some(context),
                ..model.location(index)
            };
            collector.add_issue(
                "list-label/in-body",
                "Labels of the list items are not tagged as Lbl",
                "warning",
                QUALITY,
                model.named(index, place),
            );
        }
        let Some(labels) = labels else {
            continue;
        };
        if let Some(context) = other_bullet(model, index, &labels) {
            let place = Occurrence {
                context: Some(context),
                ..model.location(index)
            };
            collector.add_issue(
                "list-numbering/other-bullet",
                "List with bullets states another style than its labels have",
                "warning",
                PDFUA,
                model.named(index, place),
            );
            continue;
        }
        let Some(style) = Count::of(&labels).and_then(|c| c.style()) else {
            continue;
        };
        let start = format!(
            "labels start with {} and {}",
            labels[0].text, labels[1].text
        );
        let given = numbering(model, index);
        let (id, caption, status, context) = match given {
            Some((value, _)) if value == style.name() || value == "Ordered" => {
                collector.record_pass(PDFUA);
                continue;
            }
            Some((value, true)) => {
                let numbered = Style::ALL.iter().any(|s| s.name() == value);
                let context = format!("ListNumbering is {value}, but the {start}");
                if numbered {
                    (
                        "list-numbering/other-style",
                        "Numbered list states another style than its labels have",
                        "warning",
                        context,
                    )
                } else {
                    (
                        "list-numbering/unnumbered",
                        "Numbered list does not state that it is numbered",
                        "failed",
                        context,
                    )
                }
            }
            Some((_, false)) | None => (
                "list-numbering/missing",
                "Numbered list has no ListNumbering attribute",
                "failed",
                format!("The {start}"),
            ),
        };
        let place = Occurrence {
            context: Some(context),
            ..model.location(index)
        };
        collector.add_issue(id, caption, status, PDFUA, model.named(index, place));
    }
}

/// Whether `c` is drawn in front of list items and nowhere else in running text. Fonts for symbols
/// use the private characters.
fn is_bullet(c: char) -> bool {
    matches!(
        c,
        '\u{b7}'
            | '\u{2022}'
            | '\u{2023}'
            | '\u{25a0}'
            | '\u{25aa}'
            | '\u{25ab}'
            | '\u{25c6}'
            | '\u{25cb}'
            | '\u{25cf}'
            | '\u{25e6}'
            | '\u{2756}'
            | '\u{27a2}'
            | '\u{27a4}'
            | '\u{f06e}'
            | '\u{f075}'
            | '\u{f076}'
            | '\u{f0a7}'
            | '\u{f0a8}'
            | '\u{f0b7}'
            | '\u{f0d8}'
    )
}

/// The bullet that all items of the list `index` start with.
fn bullet_with_buf(
    model: &StructureModel,
    index: usize,
    pages: &[PageContent],
    buf: &mut String,
) -> Option<char> {
    let items = model.kid_elements(index);
    let mut items = items.filter(|&kid| model.elements[kid].mapped == "LI");
    let first_item = items.next()?;
    opening_text_into(model, first_item, pages, buf);
    let first = trimmed(buf).chars().next().filter(|&c| is_bullet(c))?;
    for item in items {
        opening_text_into(model, item, pages, buf);
        if trimmed(buf).chars().next().filter(|&c| is_bullet(c)) != Some(first) {
            return None;
        }
    }
    Some(first)
}

/// The bullet that all items of the list `index` start with.
fn bullet(model: &StructureModel, index: usize, pages: &[PageContent]) -> Option<char> {
    let mut buf = String::new();
    bullet_with_buf(model, index, pages, &mut buf)
}

/// What shows that neighbours in the structure tree belong to one list.
enum Mark {
    /// The paragraph starts with this bullet.
    Bullet(char),
    /// The label of a paragraph.
    Number(Label),
    /// The labels of a list.
    List(Vec<Label>),
    /// All items of the list start with this bullet.
    BulletList(char),
}

impl Mark {
    fn of(
        model: &StructureModel,
        index: usize,
        pages: &[PageContent],
        buf: &mut String,
    ) -> Option<Mark> {
        match model.elements[index].mapped.as_str() {
            "P" => {
                opening_text_into(model, index, pages, buf);
                let text = trimmed(buf);
                match text.chars().next()? {
                    c if is_bullet(c) && text.len() > c.len_utf8() => Some(Mark::Bullet(c)),
                    _ => Label::untagged(text).map(Mark::Number),
                }
            }
            "L" => match bullet_with_buf(model, index, pages, buf) {
                Some(bullet) => Some(Mark::BulletList(bullet)),
                None => labels_with_buf(model, index, pages, buf).map(Mark::List),
            },
            _ => None,
        }
    }
}

/// Neighbours in the structure tree that belong to one list.
struct Run {
    first: usize,
    members: usize,
    /// The mark of the first member.
    mark: Mark,
    count: Option<Count>,
    /// The first label of the second member.
    next: String,
}

impl Run {
    fn starting_with(first: usize, mark: Mark) -> Option<Run> {
        let count = match &mark {
            Mark::Bullet(_) | Mark::BulletList(_) => None,
            Mark::Number(label) => Some(Count::starting_with(label)?),
            Mark::List(labels) => Some(Count::of(labels)?),
        };
        Some(Run {
            first,
            members: 1,
            mark,
            count,
            next: String::new(),
        })
    }

    /// Adds the next neighbour. Returns `false`, and changes nothing, if it is not part of the
    /// same list.
    fn add(&mut self, mark: &Mark) -> bool {
        let labels = match (&self.mark, mark) {
            (Mark::Bullet(first), Mark::Bullet(next))
            | (Mark::BulletList(first), Mark::BulletList(next))
                if first == next =>
            {
                &[]
            }
            (Mark::Number(_), Mark::Number(label)) => std::slice::from_ref(label),
            (Mark::List(_), Mark::List(labels)) if !labels.is_empty() => labels,
            _ => return false,
        };
        let mut count = self.count;
        if let Some(count) = &mut count {
            if !labels.iter().all(|label| count.add(label)) {
                return false;
            }
        }
        if let (1, Some(label)) = (self.members, labels.first()) {
            self.next.clone_from(&label.text);
        }
        self.count = count;
        self.members += 1;
        true
    }

    /// The id, the caption, and the context of the finding, if the run is long enough for one.
    fn finding(&self) -> Option<(&'static str, &'static str, String)> {
        const PARAGRAPHS: (&str, &str) = (
            "list-tagging/paragraphs",
            "Paragraphs look like a list but are not tagged as one",
        );
        const SPLIT: (&str, &str) = (
            "list-tagging/split",
            "List goes on in a separate list element",
        );
        let Run { members, next, .. } = self;
        let is_numbered = self.count.is_some_and(|c| c.style().is_some());
        let ((id, caption), context) = match &self.mark {
            Mark::Bullet(_) if *members >= FEWEST_BULLETED => (
                PARAGRAPHS,
                format!("{members} paragraphs start with a bullet"),
            ),
            Mark::Number(Label { text, .. }) if is_numbered && *members >= FEWEST_NUMBERED => (
                PARAGRAPHS,
                format!("The first of {members} paragraphs start with {text} and {next}"),
            ),
            Mark::BulletList(_) if *members >= 2 => (
                SPLIT,
                format!("{members} lists in a row have the same bullet"),
            ),
            Mark::List(_) if is_numbered && *members >= 2 => (
                SPLIT,
                format!("The second of {members} lists in a row goes on with {next}"),
            ),
            _ => return None,
        };
        Some((id, caption, context))
    }
}

/// The label and body of an item must be visible together on the paragraph's page.
fn item_bounds(model: &StructureModel, item: usize, page: u32) -> Option<(Bounds, Bounds)> {
    let part = |role: &str| {
        let mut kids = model
            .kid_elements(item)
            .filter(|&kid| model.elements[kid].mapped == role);
        let places = model.pages(kids.next()?);
        if kids.next().is_some() || places.len() != 1 {
            return None;
        }
        places.bounds_on(page)
    };
    Some((part("Lbl")?, part("LBody")?))
}

/// A paragraph between two numbered lists can be intentional. Only ask for review when the
/// numbering continues and the paragraph sits just below the last item, at the body indent
/// on both sides of the break. The side of the label tells us which edge to compare.
fn continuation(
    model: &StructureModel,
    pages: &[PageContent],
    before: usize,
    paragraph: usize,
    after: usize,
    next: &[Label],
) -> Option<Occurrence> {
    let role = |index: usize| model.elements[index].mapped.as_str();
    if role(before) != "L" || role(paragraph) != "P" || model.pages(paragraph).len() != 1 {
        return None;
    }
    let place = model.location(paragraph);
    let page = place.page_number?;
    let p = place.bounds?;
    let items = |list| model.kid_elements(list).filter(|&kid| role(kid) == "LI");
    let (label, body) = item_bounds(model, items(before).last()?, page)?;
    let (next_label, next_body) = item_bounds(model, items(after).next()?, page)?;
    // Allow small placement differences within a quarter of a line. A detached paragraph
    // or one closer to the next item is weak evidence of a continuation.
    let height = label.height().min(next_label.height());
    let tolerance = height / 4.0;
    let gap = body.bottom - p.top;
    let below = p.bottom - next_body.top;
    if height <= 0.0
        || !(-tolerance..=height).contains(&gap)
        || below < gap - tolerance
        || below > 2.0 * height
    {
        return None;
    }
    let aligned = |a: f64, b: f64| (a - b).abs() <= tolerance;
    let left = label.right <= body.left
        && next_label.right <= next_body.left
        && aligned(p.left, body.left)
        && aligned(p.left, next_body.left);
    let right = label.left >= body.right
        && next_label.left >= next_body.right
        && aligned(p.right, body.right)
        && aligned(p.right, next_body.right);
    if !left && !right {
        return None;
    }
    let text = opening_text(model, paragraph, pages);
    if is_bullet(trimmed(&text).chars().next()?) || starts_with_label(&text) {
        return None;
    }
    let prior = labels(model, before, pages)?;
    let mut count = Count::of(&prior)?;
    if !next.iter().all(|label| count.add(label)) || count.style().is_none() {
        return None;
    }
    Some(place.about(format!(
        "This paragraph lines up with the text of item {}. The next list starts at {}.",
        prior.last()?.number(),
        next.first()?.number()
    )))
}

/// Visible non-whitespace glyph bounds of `element` on `page`, ignoring leading spaces or tabs.
fn visible_text_bounds(
    model: &StructureModel,
    pages: &[PageContent],
    element: usize,
    page: u32,
) -> Option<Bounds> {
    let page_content = page_by_number(pages, page)?;
    let mut combined: Option<Bounds> = None;
    for at in std::iter::once(element).chain(model.descendants(element)) {
        for content in &model.elements[at].content {
            let ContentRef::Mcid {
                page: Some(pg),
                stream,
                mcid,
                ..
            } = *content
            else {
                continue;
            };
            if pg != page {
                continue;
            }
            let Some(leaves) = page_content.sequence_leaves(stream, mcid) else {
                continue;
            };
            for &leaf_idx in leaves {
                let leaf = &page_content.leaves[leaf_idx];
                if leaf.kind != crate::content_model::LeafKind::Text || leaf.artifact {
                    continue;
                }
                for s in 0..leaf.string_count() {
                    if let (Some(glyphs), Some(rects)) =
                        (leaf.strings.get(s), leaf.glyph_rects.get(s))
                    {
                        for (g, r) in glyphs.iter().zip(rects.iter()) {
                            if !g.is_blank() && r.is_finite() {
                                combined = union(combined, r.in_order());
                            }
                        }
                    } else if let Some(b) = leaf.bounds(s) {
                        if leaf
                            .strings
                            .get(s)
                            .is_some_and(|gs| gs.iter().any(|g| !g.is_blank()))
                        {
                            combined = union(combined, b.in_order());
                        }
                    }
                }
            }
        }
    }
    combined
}

/// First single-page `Lbl`/`LBody` horizontal pair for any outer `LI` of `list` (using `page`
/// when present, otherwise another page with the same rotation when a list spans pages).
fn outer_item_bounds(
    model: &StructureModel,
    pages: &[PageContent],
    list: usize,
    page: u32,
) -> Option<(Bounds, Bounds)> {
    let role = |i: usize| model.elements[i].mapped.as_str();
    let target_rot = page_by_number(pages, page).map(|p| p.rotation)?;
    let items: Vec<usize> = model
        .kid_elements(list)
        .filter(|&k| role(k) == "LI")
        .collect();
    for &item in items.iter().rev() {
        if let Some(pair) = item_bounds(model, item, page) {
            return Some(pair);
        }
    }
    for &item in items.iter().rev() {
        let lbl = model
            .kid_elements(item)
            .find(|&k| role(k) == "Lbl")
            .and_then(|k| {
                let loc = model.location(k);
                Some((loc.page_number?, loc.bounds?.in_order()))
            });
        let Some((pg, lbl_b)) = lbl else {
            continue;
        };
        if page_by_number(pages, pg).is_none_or(|p| p.rotation != target_rot) {
            continue;
        }
        let body_b = model
            .kid_elements(item)
            .find(|&k| role(k) == "LBody")
            .and_then(|k| model.pages(k).bounds_on(pg))
            .map(Bounds::in_order);
        if let Some(body_b) = body_b {
            return Some((lbl_b, body_b));
        }
    }
    None
}

/// Deepest last `LI` of `list` (following nested `L` elements inside `LBody`) visible on `page`.
fn deepest_last_item_bounds(
    model: &StructureModel,
    list: usize,
    page: u32,
) -> Option<(Bounds, Bounds)> {
    let role = |i: usize| model.elements[i].mapped.as_str();
    let mut cur_list = list;
    let mut best: Option<(Bounds, Bounds)> = None;
    for _ in 0..8 {
        let last_li = model
            .kid_elements(cur_list)
            .filter(|&k| role(k) == "LI" && model.pages(k).bounds_on(page).is_some())
            .last()?;
        if let Some(pair) = item_bounds(model, last_li, page) {
            best = Some((pair.0.in_order(), pair.1.in_order()));
        }
        let nested_l = model
            .kid_elements(last_li)
            .find(|&k| role(k) == "LBody")
            .and_then(|lb| {
                model
                    .kid_elements(lb)
                    .filter(|&k| role(k) == "L" && model.pages(k).bounds_on(page).is_some())
                    .last()
            });
        match nested_l {
            Some(inner) => cur_list = inner,
            None => break,
        }
    }
    best
}

/// Checks whether an indented paragraph between two bulleted lists with the same bullet and
/// outer indent is a continuation/note belonging to the preceding list item.
fn bullet_continuation(
    model: &StructureModel,
    pages: &[PageContent],
    before: usize,
    paragraph: usize,
    after: usize,
    bullet_char: char,
) -> Option<Occurrence> {
    let role = |index: usize| model.elements[index].mapped.as_str();
    if role(before) != "L" || role(paragraph) != "P" || model.pages(paragraph).len() != 1 {
        return None;
    }
    if bullet(model, before, pages) != Some(bullet_char) {
        return None;
    }
    let place = model.location(paragraph);
    let page = place.page_number?;
    let p_ink = visible_text_bounds(model, pages, paragraph, page)?;
    let (outer_lbl, outer_body) = outer_item_bounds(model, pages, before, page)?;
    let (last_lbl, last_body) = deepest_last_item_bounds(model, before, page)?;
    let first_after = model.kid_elements(after).find(|&k| role(k) == "LI")?;
    let (next_lbl, next_body) = item_bounds(model, first_after, page)?;
    let (next_lbl, next_body) = (next_lbl.in_order(), next_body.in_order());

    let height = last_lbl.height().min(next_lbl.height());
    let tolerance = height / 4.0;
    let gap = last_body.bottom - p_ink.top;
    let below = p_ink.bottom - next_body.top;
    if height <= 0.0
        || !(-tolerance..=height).contains(&gap)
        || below < gap - tolerance
        || below > 2.5 * height
    {
        return None;
    }

    let aligned = |a: f64, b: f64, tol: f64| (a - b).abs() <= tol;
    let ltr = outer_lbl.left < outer_body.left
        && outer_lbl.right <= outer_body.left + tolerance
        && next_lbl.left < next_body.left
        && next_lbl.right <= next_body.left + tolerance
        && aligned(outer_lbl.left, next_lbl.left, tolerance)
        && aligned(outer_body.left, next_body.left, tolerance)
        && p_ink.left > next_lbl.left + tolerance
        && (aligned(p_ink.left, next_body.left, tolerance)
            || aligned(p_ink.left, last_lbl.left, height * 0.5)
            || aligned(p_ink.left, last_body.left, tolerance));
    let rtl = outer_lbl.right > outer_body.right
        && outer_lbl.left >= outer_body.right - tolerance
        && next_lbl.right > next_body.right
        && next_lbl.left >= next_body.right - tolerance
        && aligned(outer_lbl.right, next_lbl.right, tolerance)
        && aligned(outer_body.right, next_body.right, tolerance)
        && p_ink.right < next_lbl.right - tolerance
        && (aligned(p_ink.right, next_body.right, tolerance)
            || aligned(p_ink.right, last_lbl.right, height * 0.5)
            || aligned(p_ink.right, last_body.right, tolerance));
    if !ltr && !rtl {
        return None;
    }

    let full = crate::rules::text::element_text(model, paragraph, pages);
    let full = trimmed(&full);
    let first_ch = full.chars().next()?;
    if is_bullet(first_ch) || starts_with_label(full) || full.ends_with(':') {
        return None;
    }
    Some(
        Occurrence::at(Some(page), Some(p_ink))
            .in_element(paragraph)
            .about(
                "This indented paragraph sits between two lists with the same bullet and lines up with the preceding item"
                    .to_string(),
            ),
    )
}

/// Reports lists that are not tagged as one: paragraphs with bullets or with numbers that count
/// upwards, and lists that go on counting where the list before them ends. Blank elements between
/// them are only space.
pub(crate) fn check_list_tagging(
    model: &StructureModel,
    pages: &[PageContent],
    readable: &Readable,
    texts: &Texts,
    collector: &mut IssueCollector,
) {
    let mut reported_firsts: FastSet<usize> = Default::default();
    let mut report = |run: Option<Run>, collector: &mut IssueCollector| {
        // The parts of a document have numbers in its table of contents.
        let run = run.filter(|run| !texts.entries.contains(&run.first));
        let Some((run, finding)) = run.and_then(|r| r.finding().map(|f| (r, f))) else {
            return;
        };
        reported_firsts.insert(run.first);
        let (id, caption, context) = finding;
        let place = Occurrence {
            context: Some(context),
            ..model.location(run.first)
        };
        let place = model.named(run.first, place);
        collector.add_issue(id, caption, "warning", QUALITY, place);
    };
    let roots: Vec<Kid> = model.roots.iter().map(|&r| Kid::Element(r)).collect();
    let inner = model.elements.iter().map(|e| e.kids.as_slice());
    let mut text_buf = String::with_capacity(64);
    for kids in std::iter::once(roots.as_slice()).chain(inner) {
        let mut run: Option<Run> = None;
        let mut previous = [None; 2];
        for kid in kids {
            let index = match *kid {
                Kid::Element(kid) if readable.is_blank(kid) => continue,
                Kid::Element(kid) => Some(kid),
                Kid::Content(_) => None,
            };
            let marked = index
                .and_then(|kid| Mark::of(model, kid, pages, &mut text_buf).map(|mark| (kid, mark)));
            if let ([Some(before), Some(p)], Some((after, mark))) = (previous, &marked) {
                if !texts.entries.contains(&p) {
                    let found = match mark {
                        Mark::List(labels) => continuation(model, pages, before, p, *after, labels),
                        Mark::BulletList(ch) => {
                            bullet_continuation(model, pages, before, p, *after, *ch)
                        }
                        _ => None,
                    };
                    if let Some(place) = found {
                        collector.add_issue(
                            "list-tagging/continuation",
                            "Paragraph may belong to the preceding list item",
                            "warning",
                            QUALITY,
                            place,
                        );
                    }
                }
            }
            previous = [previous[1], index];
            if let (Some(run), Some((_, mark))) = (&mut run, &marked) {
                if run.add(mark) {
                    continue;
                }
            }
            report(run.take(), collector);
            run = marked.and_then(|(kid, mark)| Run::starting_with(kid, mark));
        }
        report(run, collector);
    }
    check_inline_bullet_lists(model, pages, texts, collector);
    if model.elements.iter().any(|e| e.mapped == "L") {
        check_nested_lists(model, readable, collector);
        check_flattened_sublists(model, pages, readable, collector);
        check_table_split_lists(model, pages, readable, collector);
    }
    check_wrapped_numbered_lists(model, pages, readable, texts, &reported_firsts, collector);
    check_detached_numbered_lists(model, pages, &reported_firsts, collector);
}

/// Checks whether a container's `Div`-wrapped (or inline-form-interleaved) paragraphs form a
/// single-page, left-aligned sequentially numbered list (`1.`, `2.`, `3.`, ...) that is not
/// tagged as an `L` element (Matterhorn 16-003; WCAG 2.2, 1.3.1).
#[inline(never)]
fn check_wrapped_numbered_lists(
    model: &StructureModel,
    pages: &[PageContent],
    readable: &Readable,
    texts: &Texts,
    reported_firsts: &FastSet<usize>,
    collector: &mut IssueCollector,
) {
    struct Item {
        kid_pos: usize,
        p: usize,
        wrapped: bool,
        page: u32,
        bounds: Bounds,
        turned: Bounds,
        value: u32,
        label: String,
    }

    let unwrap_single_p = |kid: usize| -> Option<(usize, bool)> {
        match model.elements[kid].mapped.as_str() {
            "P" => Some((kid, false)),
            "Div" => {
                let mut found = None;
                for &child in &model.elements[kid].children {
                    if readable.is_blank(child) {
                        continue;
                    }
                    let role = model.elements[child].mapped.as_str();
                    if role == "P" && found.is_none() {
                        found = Some(child);
                    } else if role != "Form" {
                        return None;
                    }
                }
                found.map(|p| (p, true))
            }
            _ => None,
        }
    };

    let page_rots: FastMap<u32, i64> = pages.iter().map(|p| (p.page_number, p.rotation)).collect();
    let page_rot = |page_num: u32| -> i64 { page_rots.get(&page_num).copied().unwrap_or(0) };

    let has_only_form_or_blank = |kid: usize| -> bool {
        if readable.is_blank(kid) {
            return true;
        }
        let role = model.elements[kid].mapped.as_str();
        if role == "Form" {
            return true;
        }
        role == "Div"
            && model.elements[kid]
                .children
                .iter()
                .all(|&c| readable.is_blank(c) || model.elements[c].mapped == "Form")
    };

    let is_inline_sibling = |kid: usize, a: &Item, b: &Item| -> bool {
        if has_only_form_or_blank(kid) {
            return true;
        }
        let loc = model.location(kid);
        if loc.page_number != Some(a.page) {
            return false;
        }
        let Some(raw_bounds) = loc.bounds else {
            return true;
        };
        let rot = page_rot(a.page);
        let tb = turned(&raw_bounds, rot);
        let on_row = |item: &Item| {
            let h = item.turned.height().max(8.0);
            let overlap = tb.top.min(item.turned.top) - tb.bottom.max(item.turned.bottom);
            overlap >= 0.35 * tb.height().min(h) && tb.left >= item.turned.left + 12.0
        };
        on_row(a) || on_row(b)
    };

    let mut excluded = vec![false; model.elements.len()];
    for (idx, el) in model.elements.iter().enumerate() {
        let own = matches!(el.mapped.as_str(), "L" | "Table" | "TOC" | "TOCI" | "Index");
        excluded[idx] = own || el.parent.is_some_and(|p| excluded[p]);
    }

    let mut elem_kids: Vec<usize> = Vec::new();
    let mut candidates: Vec<Item> = Vec::new();
    let mut text_buf = String::with_capacity(64);
    for (parent_idx, parent) in model.elements.iter().enumerate() {
        if excluded[parent_idx] || parent.kids.len() < FEWEST_NUMBERED {
            continue;
        }

        elem_kids.clear();
        for k in &parent.kids {
            if let Kid::Element(idx) = *k {
                if !readable.is_blank(idx) {
                    elem_kids.push(idx);
                }
            }
        }
        if elem_kids.len() < FEWEST_NUMBERED {
            continue;
        }

        candidates.clear();
        for (kid_pos, &kid) in elem_kids.iter().enumerate() {
            let Some((p, wrapped)) = unwrap_single_p(kid) else {
                continue;
            };
            if texts.entries.contains(&p) || model.pages(p).len() != 1 {
                continue;
            }
            opening_text_into(model, p, pages, &mut text_buf);
            let text = trimmed(&text_buf);
            let Some(label) = Label::untagged(text) else {
                continue;
            };
            if !label.has_punctuation() {
                continue;
            }
            let Some(value) = Style::Decimal.value(label.number()) else {
                continue;
            };
            let after = trimmed(&text[label.text.len()..]);
            let letters = after.chars().filter(|c| c.is_alphabetic()).count();
            let words = after.split_whitespace().count();
            if letters < 5 || words < 2 {
                continue;
            }
            let loc = model.location(p);
            let (Some(page), Some(bounds)) = (loc.page_number, loc.bounds) else {
                continue;
            };
            let tb = turned(&bounds, page_rot(page));
            if tb.height() <= 0.0 {
                continue;
            }
            candidates.push(Item {
                kid_pos,
                p,
                wrapped,
                page,
                bounds,
                turned: tb,
                value,
                label: label.text,
            });
        }

        if candidates.len() < FEWEST_NUMBERED {
            continue;
        }

        let mut i = 0usize;
        while i < candidates.len() {
            if candidates[i].value != 1 {
                i += 1;
                continue;
            }
            let mut run = vec![&candidates[i]];
            let mut j = i + 1;
            while j < candidates.len() {
                let prev = *run.last().unwrap();
                let next = &candidates[j];
                if next.page != prev.page || next.value != prev.value + 1 {
                    break;
                }
                let h = prev.turned.height().min(next.turned.height()).max(8.0);
                let left_diff = (next.turned.left - run[0].turned.left).abs();
                let gap = prev.turned.bottom - next.turned.top;
                if left_diff > 4.0 || gap < -0.5 * h || gap > 5.0 * h {
                    break;
                }
                // Check every sibling in the parent between prev and next.
                let between = &elem_kids[prev.kid_pos + 1..next.kid_pos];
                if !between.iter().all(|&k| is_inline_sibling(k, prev, next)) {
                    break;
                }
                // Also ensure no other non-inline sibling anywhere in the parent sits visually
                // in the vertical gap strictly between prev and next overlapping this column.
                let blocked_in_gap = elem_kids.iter().any(|&k| {
                    if k == elem_kids[prev.kid_pos]
                        || k == elem_kids[next.kid_pos]
                        || has_only_form_or_blank(k)
                    {
                        return false;
                    }
                    let loc = model.location(k);
                    if loc.page_number != Some(prev.page) {
                        return false;
                    }
                    let Some(rb) = loc.bounds else {
                        return false;
                    };
                    let tb = turned(&rb, page_rot(prev.page));
                    tb.top < prev.turned.bottom + 1.0
                        && tb.bottom > next.turned.top - 1.0
                        && tb.left < run[0].turned.left + 80.0
                });
                if blocked_in_gap {
                    break;
                }
                run.push(next);
                j += 1;
            }

            if run.len() >= FEWEST_NUMBERED {
                // Skip runs already reported by check_list_tagging, or pure direct-P runs with
                // no Div wrappers and no intervening non-blank inline siblings.
                let has_wrapper_or_gap = run.iter().any(|item| item.wrapped)
                    || run.windows(2).any(|w| w[1].kid_pos > w[0].kid_pos + 1);
                if has_wrapper_or_gap && !reported_firsts.contains(&run[0].p) {
                    let first = run[0];
                    let mut combined = Some(first.bounds);
                    for item in &run[1..] {
                        combined = union(combined, item.bounds);
                    }
                    let place = Occurrence {
                        page_number: Some(first.page),
                        bounds: combined,
                        context: Some(format!(
                            "The first of {} paragraphs start with {} and {}",
                            run.len(),
                            first.label,
                            run[1].label
                        )),
                        ..model.location(first.p)
                    };
                    collector.add_issue(
                        "list-tagging/paragraphs",
                        "Paragraphs look like a list but are not tagged as one",
                        "warning",
                        QUALITY,
                        model.named(first.p, place),
                    );
                }
                i = j;
            } else {
                i += 1;
            }
        }
    }
}

/// Detects visually aligned numbered lists (`1..N`, `N >= 3`) whose labels (`1.`, `2.`, `3.`, ...
/// or keyword-prefixed `Step 1`, `Step 2`, `Step 3`, ...) sit in separate `P` elements from their
/// paired right-hand item descriptions (Matterhorn 16-003; WCAG 2.2, 1.3.1).
#[inline(never)]
fn check_detached_numbered_lists(
    model: &StructureModel,
    pages: &[PageContent],
    reported_firsts: &FastSet<usize>,
    collector: &mut IssueCollector,
) {
    const EXCLUDED_ROLES: &[&str] = &[
        "Table", "L", "LI", "TOC", "TOCI", "Figure", "Note", "FENote", "Formula", "Caption", "H",
        "H1", "H2", "H3", "H4", "H5", "H6",
    ];
    const STEP_KEYWORDS: &[&str] = &[
        "step", "phase", "stage", "item", "part", "point", "goal", "tip", "rule",
    ];

    let mut valid_p: Option<Vec<Option<usize>>> = None;

    #[derive(Clone, Copy, PartialEq, Eq)]
    enum MarkerKind {
        Punct(u8),
        Bare,
    }

    struct Marker {
        elem: usize,
        raw: Bounds,
        tb: Bounds,
        value: u32,
        kind: MarkerKind,
        label: String,
        kw_bounds: Option<Bounds>,
        kw_text: Option<String>,
    }

    struct Desc {
        elem: usize,
        raw: Bounds,
        tb: Bounds,
        is_prose: bool,
    }

    let parse_marker_line = |text: &str| -> Option<(u32, MarkerKind, String)> {
        let s = trimmed(text);
        if s.is_empty() || s.len() > 4 {
            return None;
        }
        if let Some(d) = s.strip_suffix('.') {
            if !d.is_empty() && !d.starts_with('0') && d.bytes().all(|b| b.is_ascii_digit()) {
                let n: u32 = d.parse().ok()?;
                if (1..=99).contains(&n) {
                    return Some((n, MarkerKind::Punct(b'.'), s.to_string()));
                }
            }
            return None;
        }
        if let Some(d) = s.strip_suffix(')') {
            if !d.is_empty() && !d.starts_with('0') && d.bytes().all(|b| b.is_ascii_digit()) {
                let n: u32 = d.parse().ok()?;
                if (1..=99).contains(&n) {
                    return Some((n, MarkerKind::Punct(b')'), s.to_string()));
                }
            }
            return None;
        }
        if !s.starts_with('0') && s.bytes().all(|b| b.is_ascii_digit()) {
            let n: u32 = s.parse().ok()?;
            if (1..=99).contains(&n) {
                return Some((n, MarkerKind::Bare, s.to_string()));
            }
        }
        None
    };

    let mut buf = String::new();
    let mut p_lines: FastMap<usize, Vec<(Bounds, Bounds, String)>> = FastMap::default();

    for page in pages {
        // Fast zero-allocation pre-check: a detached numbered list (`1..=N`, `N >= 3`) requires
        // at least one narrow (`<= 28 pt`) non-artifact text string containing `'1'` (for `"1"`,
        // `"1."`, or `"1)"`, even if split across adjacent strings).
        let has_narrow_one = page.leaves.iter().any(|leaf| {
            if leaf.kind != LeafKind::Text || leaf.artifact {
                return false;
            }
            for i in 0..leaf.string_count() {
                let Some(raw) = leaf.bounds(i).map(Bounds::in_order) else {
                    continue;
                };
                if turned(&raw, page.rotation).width() > 28.0 {
                    continue;
                }
                let mut has_one = false;
                let mut valid = true;
                for piece in crate::rules::artifacted::text(leaf, i) {
                    for c in piece.chars() {
                        if c == '1' {
                            has_one = true;
                        } else if !(c == '.'
                            || c == ')'
                            || c.is_whitespace()
                            || matches!(c, '\0' | '\u{ad}' | '\u{200b}'..='\u{200f}' | '\u{feff}'))
                        {
                            valid = false;
                            break;
                        }
                    }
                    if !valid {
                        break;
                    }
                }
                if has_one && valid {
                    return true;
                }
            }
            false
        });
        if !has_narrow_one {
            continue;
        }

        // Lazily precompute `valid_p[elem]` = Some(enclosing non-excluded `P`) in O(n) once per
        // document only if at least one page has a narrow `'1'` candidate.
        let p_table = valid_p.get_or_insert_with(|| {
            let n = model.elements.len();
            let mut excluded = vec![false; n];
            let mut nearest_p = vec![None; n];
            for idx in 0..n {
                let el = &model.elements[idx];
                let own_excl = EXCLUDED_ROLES.contains(&el.mapped.as_str());
                excluded[idx] = own_excl || el.parent.is_some_and(|p| excluded[p]);
                nearest_p[idx] = if el.mapped == "P" {
                    Some(idx)
                } else {
                    el.parent.and_then(|p| nearest_p[p])
                };
            }
            nearest_p
                .into_iter()
                .map(|p| p.filter(|&p_idx| !excluded[p_idx]))
                .collect()
        });

        // Collect per-P non-artifact visual lines on this page.
        p_lines.clear();
        let mut last_marks: Option<(
            *const std::sync::Arc<crate::content_model::Mark>,
            Option<usize>,
        )> = None;

        for leaf in &page.leaves {
            if leaf.kind != LeafKind::Text || leaf.artifact {
                continue;
            }
            let marks_ptr = leaf.marks.as_ptr();
            let p_elem = match last_marks {
                Some((known, p)) if known == marks_ptr => p,
                _ => {
                    let p = leaf
                        .mcid_mark()
                        .and_then(|m| m.owner.as_deref())
                        .and_then(|o| model.index_of(o))
                        .and_then(|owner| p_table[owner]);
                    last_marks = Some((marks_ptr, p));
                    p
                }
            };
            let Some(p_elem) = p_elem else {
                continue;
            };
            let lines = p_lines.entry(p_elem).or_default();
            for i in 0..leaf.string_count() {
                let Some(raw) = leaf.bounds(i).map(Bounds::in_order) else {
                    continue;
                };
                buf.clear();
                for piece in crate::rules::artifacted::text(leaf, i) {
                    buf.push_str(piece);
                }
                if trimmed(&buf).is_empty() {
                    continue;
                }
                let tb = turned(&raw, page.rotation);
                let h = tb.height().max(4.0);
                if let Some((last_raw, last_tb, last_txt)) = lines.last_mut() {
                    let same_line =
                        (tb.bottom - last_tb.bottom).abs() <= 0.45 * h.max(last_tb.height());
                    if same_line {
                        if tb.left - last_tb.right > 0.15 * h
                            && !last_txt.ends_with(char::is_whitespace)
                            && !buf.starts_with(char::is_whitespace)
                        {
                            last_txt.push(' ');
                        }
                        *last_raw = union(Some(*last_raw), raw).unwrap_or(raw);
                        *last_tb = union(Some(*last_tb), tb).unwrap_or(tb);
                        last_txt.push_str(&buf);
                        continue;
                    }
                }
                lines.push((raw, tb, buf.clone()));
            }
        }

        if p_lines.len() < 6 {
            continue;
        }

        // Collect standalone step-keyword paragraphs (`Step`, `Phase`, etc.) and candidate markers
        // first; only build prose descriptions if the page has at least FEWEST_NUMBERED markers
        // starting at 1.
        let mut keywords: Vec<(Bounds, Bounds, String)> = Vec::new();
        let mut markers: Vec<Marker> = Vec::new();
        let mut single_line_marker_elems: FastSet<usize> = FastSet::default();

        for (&elem, lines) in &p_lines {
            let full_raw = lines.iter().fold(None, |acc, (r, _, _)| union(acc, *r));
            let full_tb = lines.iter().fold(None, |acc, (_, t, _)| union(acc, *t));
            let (Some(raw), Some(tb)) = (full_raw, full_tb) else {
                continue;
            };
            if lines.len() == 1 {
                let s = trimmed(&lines[0].2);
                let lower = s.to_ascii_lowercase();
                if STEP_KEYWORDS.contains(&lower.as_str()) && tb.width() <= 60.0 {
                    keywords.push((raw, tb, lower));
                }
                if let Some((value, kind, label)) = parse_marker_line(s) {
                    if tb.width() <= 28.0 {
                        markers.push(Marker {
                            elem,
                            raw,
                            tb,
                            value,
                            kind,
                            label,
                            kw_bounds: None,
                            kw_text: None,
                        });
                        single_line_marker_elems.insert(elem);
                    }
                }
            } else {
                // Multi-line P may hold standalone punctuated markers (`1.` at the end of a prompt,
                // or `3.` and `4.` on separate lines inside one P).
                for (lraw, ltb, ltxt) in lines {
                    if let Some((value, MarkerKind::Punct(delim), label)) = parse_marker_line(ltxt)
                    {
                        if ltb.width() <= 24.0 {
                            markers.push(Marker {
                                elem,
                                raw: *lraw,
                                tb: *ltb,
                                value,
                                kind: MarkerKind::Punct(delim),
                                label,
                                kw_bounds: None,
                                kw_text: None,
                            });
                        }
                    }
                }
            }
        }

        // Attach matching step keywords to bare-digit markers and drop bare markers without one.
        markers.retain_mut(|m| {
            if m.kind != MarkerKind::Bare {
                return true;
            }
            let h = m.tb.height().max(8.0);
            let matched = keywords.iter().find(|(_, ktb, _)| {
                let overlap = ktb.top.min(m.tb.top) - ktb.bottom.max(m.tb.bottom);
                overlap >= 0.45 * ktb.height().min(h)
                    && m.tb.left >= ktb.right - 2.0
                    && m.tb.left - ktb.right <= 24.0
            });
            if let Some((kraw, _, klower)) = matched {
                m.kw_bounds = Some(*kraw);
                m.kw_text = Some(klower.clone());
                true
            } else {
                false
            }
        });

        if markers.len() < FEWEST_NUMBERED || !markers.iter().any(|m| m.value == 1) {
            continue;
        }

        let mut descs: Vec<Desc> = Vec::with_capacity(p_lines.len());
        for (&elem, lines) in &p_lines {
            if single_line_marker_elems.contains(&elem) {
                continue;
            }
            let full_raw = lines.iter().fold(None, |acc, (r, _, _)| union(acc, *r));
            let full_tb = lines.iter().fold(None, |acc, (_, t, _)| union(acc, *t));
            let (Some(raw), Some(tb)) = (full_raw, full_tb) else {
                continue;
            };
            let mut letters = 0usize;
            let mut digits = 0usize;
            let mut words = 0usize;
            for (_, _, t) in lines {
                let s = trimmed(t);
                for c in s.chars() {
                    if c.is_alphabetic() {
                        letters += 1;
                    } else if c.is_ascii_digit() {
                        digits += 1;
                    }
                }
                words += s
                    .split_whitespace()
                    .filter(|w| w.chars().any(char::is_alphabetic))
                    .count();
            }
            let is_prose = letters >= 10 && words >= 2 && letters >= digits * 2;
            descs.push(Desc {
                elem,
                raw,
                tb,
                is_prose,
            });
        }

        // Sort markers top-to-bottom.
        crate::fasthash::shell_sort_by(&mut markers, |a, b| {
            b.tb.top
                .total_cmp(&a.tb.top)
                .then_with(|| a.tb.left.total_cmp(&b.tb.left))
        });

        // Group markers into vertically aligned columns of matching kind/keyword.
        let mut used = vec![false; markers.len()];
        for start in 0..markers.len() {
            if used[start] || markers[start].value != 1 {
                continue;
            }
            let mut run = vec![start];
            let mut expected = 2u32;
            for cand in (start + 1)..markers.len() {
                if used[cand] {
                    continue;
                }
                let prev = &markers[*run.last().unwrap()];
                let next = &markers[cand];
                if next.value != expected
                    || next.kind != prev.kind
                    || next.kw_text != prev.kw_text
                    || (next.tb.left - markers[start].tb.left).abs() > 6.0
                {
                    continue;
                }
                let gap = prev.tb.bottom - next.tb.top;
                if gap < -2.0 || gap > 120.0 {
                    continue;
                }
                run.push(cand);
                expected += 1;
            }
            if run.len() < FEWEST_NUMBERED {
                continue;
            }

            // Pair each marker 1-to-1 with a distinct right-hand prose `P` element.
            let mut paired: Vec<usize> = Vec::with_capacity(run.len());
            let mut all_paired = true;
            for (pos, &m_idx) in run.iter().enumerate() {
                let m = &markers[m_idx];
                let h = m.tb.height().max(8.0);
                let next_marker_top = run
                    .get(pos + 1)
                    .map_or(f64::NEG_INFINITY, |&ni| markers[ni].tb.top);
                let best = descs
                    .iter()
                    .enumerate()
                    .filter(|&(di, d)| {
                        d.is_prose
                            && d.elem != m.elem
                            && !paired.contains(&di)
                            && d.tb.left > m.tb.right + 2.0
                            && d.tb.left - m.tb.right <= 80.0
                            && d.tb.top <= m.tb.top + 1.2 * h
                            && d.tb.top >= m.tb.bottom - 1.5 * h
                            && d.tb.top > next_marker_top + 2.0
                    })
                    .min_by(|(_, a), (_, b)| {
                        let da = (a.tb.top - m.tb.top).abs() + (a.tb.left - m.tb.right);
                        let db = (b.tb.top - m.tb.top).abs() + (b.tb.left - m.tb.right);
                        da.total_cmp(&db)
                    });
                if let Some((di, _)) = best {
                    paired.push(di);
                } else {
                    all_paired = false;
                    break;
                }
            }
            if !all_paired {
                continue;
            }

            // Require all paired descriptions to share one left column and descend top-to-bottom.
            let min_dl = paired
                .iter()
                .map(|&di| descs[di].tb.left)
                .fold(f64::INFINITY, f64::min);
            let max_dl = paired
                .iter()
                .map(|&di| descs[di].tb.left)
                .fold(f64::NEG_INFINITY, f64::max);
            let descending = paired
                .windows(2)
                .all(|w| descs[w[0]].tb.top > descs[w[1]].tb.top);
            if max_dl - min_dl > 8.0 || !descending {
                continue;
            }

            // Reject multi-column tables where extra data blocks sit to the right on most rows.
            let extra_col_rows = paired
                .iter()
                .filter(|&&di| {
                    let d = &descs[di];
                    descs.iter().enumerate().any(|(oj, other)| {
                        oj != di
                            && other.tb.left > d.tb.right + 8.0
                            && other.tb.top.min(d.tb.top) - other.tb.bottom.max(d.tb.bottom)
                                > 0.3 * d.tb.height().min(other.tb.height())
                    })
                })
                .count();
            if extra_col_rows * 2 >= paired.len() {
                continue;
            }

            let first_elem = markers[run[0]].elem;
            if reported_firsts.contains(&first_elem)
                || reported_firsts.contains(&descs[paired[0]].elem)
            {
                continue;
            }

            for &m_idx in &run {
                used[m_idx] = true;
            }

            let mut combined: Option<Bounds> = None;
            for &m_idx in &run {
                combined = union(combined, markers[m_idx].raw);
                if let Some(kb) = markers[m_idx].kw_bounds {
                    combined = union(combined, kb);
                }
            }
            for &di in &paired {
                combined = union(combined, descs[di].raw);
            }

            let context = if let Some(kw) = markers[run[0]].kw_text.as_deref() {
                let cap_kw = format!(
                    "{}{}",
                    kw.chars().next().unwrap_or('S').to_ascii_uppercase(),
                    &kw[1..]
                );
                format!(
                    "The first of {} items start with {cap_kw} {} and {cap_kw} {}",
                    run.len(),
                    markers[run[0]].label,
                    markers[run[1]].label
                )
            } else {
                format!(
                    "The first of {} paragraphs start with {} and {}",
                    run.len(),
                    markers[run[0]].label,
                    markers[run[1]].label
                )
            };
            let place = Occurrence {
                page_number: Some(page.page_number),
                bounds: combined,
                context: Some(context),
                ..model.location(first_elem)
            };
            collector.add_issue(
                "list-tagging/paragraphs",
                "Paragraphs look like a list but are not tagged as one",
                "warning",
                QUALITY,
                model.named(first_elem, place),
            );
        }
    }
}

/// Checks whether consecutive rows in a single table column each wrap a sequentially numbered
/// single-item `L` element (`1.`, `2.`, `3.`, ...), splitting row numbering into separate
/// one-item lists instead of plain cell text (ISO 32000-1, 14.8.4.3.3; WCAG 2.2, 1.3.1).
#[inline(never)]
fn check_table_split_lists(
    model: &StructureModel,
    pages: &[PageContent],
    readable: &Readable,
    collector: &mut IssueCollector,
) {
    use crate::rules::tag_use::kids_of;

    struct ColRun {
        lists: Vec<usize>,
        count: Count,
        first_label: String,
        second_label: String,
    }

    let emit = |run: ColRun, collector: &mut IssueCollector| {
        if run.lists.len() < 3 {
            return;
        }
        let first = run.lists[0];
        let mut place = model.location(first);
        if let Some(page) = place.page_number {
            let mut combined = place.bounds;
            for &list_elem in &run.lists[1..] {
                if let Some(b) = model.pages(list_elem).bounds_on(page) {
                    combined = union(combined, b);
                }
            }
            place.bounds = combined;
        }
        place.context = Some(format!(
            "{} consecutive rows in one column each wrap a single-item list (starting with {} and {})",
            run.lists.len(),
            run.first_label,
            run.second_label
        ));
        collector.add_issue(
            "list-tagging/table-split",
            "Consecutive table rows wrap sequential numbering in separate single-item lists",
            "warning",
            QUALITY,
            model.named(first, place),
        );
    };

    let single_numbered_list = |cell: usize| -> Option<(usize, Label)> {
        let mut found_list = None;
        for kid in kids_of(model, cell) {
            if readable.is_blank(kid) {
                continue;
            }
            if model.elements[kid].mapped != "L" || found_list.is_some() {
                return None;
            }
            found_list = Some(kid);
        }
        let list_elem = found_list?;
        let mut non_blank_lis = 0usize;
        for kid in kids_of(model, list_elem) {
            if readable.is_blank(kid) {
                continue;
            }
            if model.elements[kid].mapped != "LI" {
                return None;
            }
            non_blank_lis += 1;
            if non_blank_lis > 1 {
                return None;
            }
        }
        if non_blank_lis != 1 {
            return None;
        }
        let mut lbls = labels(model, list_elem, pages)?;
        if lbls.len() != 1 {
            return None;
        }
        Some((list_elem, lbls.pop()?))
    };

    let role = |i: usize| model.elements[i].mapped.as_str();
    for (table, element) in model.elements.iter().enumerate() {
        if element.mapped != "Table" {
            continue;
        }
        let mut rows = Vec::new();
        for child in kids_of(model, table) {
            match role(child) {
                "TR" => rows.push(child),
                "THead" | "TBody" | "TFoot" => {
                    rows.extend(
                        kids_of(model, child)
                            .into_iter()
                            .filter(|&r| role(r) == "TR"),
                    );
                }
                _ => {}
            }
        }
        if rows.len() < 3 {
            continue;
        }
        let mut active: Vec<Option<ColRun>> = Vec::new();
        for &tr in &rows {
            let cells: Vec<usize> = kids_of(model, tr)
                .into_iter()
                .filter(|&c| matches!(role(c), "TD" | "TH"))
                .collect();
            if cells.len() > active.len() {
                active.resize_with(cells.len().min(32), || None);
            }
            for (col, slot) in active.iter_mut().enumerate() {
                let candidate = cells.get(col).and_then(|&c| single_numbered_list(c));
                if let Some((list_elem, lbl)) = candidate {
                    let extended = slot.as_mut().is_some_and(|run| {
                        if run.count.add(&lbl) {
                            if run.lists.len() == 1 {
                                run.second_label = lbl.text.clone();
                            }
                            run.lists.push(list_elem);
                            true
                        } else {
                            false
                        }
                    });
                    if !extended {
                        if let Some(old) = slot.take() {
                            emit(old, collector);
                        }
                        if let Some(count) = Count::starting_with(&lbl) {
                            *slot = Some(ColRun {
                                lists: vec![list_elem],
                                count,
                                first_label: lbl.text,
                                second_label: String::new(),
                            });
                        }
                    }
                } else if let Some(old) = slot.take() {
                    emit(old, collector);
                }
            }
        }
        for run in active.into_iter().flatten() {
            emit(run, collector);
        }
    }
}

/// Checks whether a non-blank `L` element sits directly inside another `L` element with no
/// preceding `LI` item (either wrapped inside a redundant `L` that has no `LI` items at all, or
/// placed before the parent list's first `LI`), which has no valid parent item even under
/// ISO/TS 32005 Use Case 1 (ISO 32000-1, 14.8.4.3.3; ISO 14289-2, 8.2.5.25).
#[inline(never)]
fn check_nested_lists(model: &StructureModel, readable: &Readable, collector: &mut IssueCollector) {
    for (parent, element) in model.elements.iter().enumerate() {
        if element.mapped != "L" {
            continue;
        }
        // If this L is itself a wrapper without LI children inside another L (e.g. L/L/L/LI),
        // the outer L already reports the redundant direct nesting.
        let parent_is_l = model.elements[parent]
            .parent
            .is_some_and(|gp| model.elements[gp].mapped == "L");
        let has_any_li = element.kids.iter().any(|kid| {
            matches!(*kid, Kid::Element(c) if model.elements[c].mapped == "LI" && !readable.is_blank(c))
        });
        if parent_is_l && !has_any_li {
            continue;
        }
        for &kid in &element.kids {
            let Kid::Element(child) = kid else {
                continue;
            };
            if readable.is_blank(child) {
                continue;
            }
            let role = model.elements[child].mapped.as_str();
            if role == "LI" {
                // Subsequent L siblings follow an LI item (ISO/TS 32005 Use Case 1).
                break;
            }
            if role != "L" {
                continue;
            }
            let context = if !has_any_li {
                "List is wrapped directly inside an L element that has no list items"
            } else {
                "Nested list appears directly inside L before any LI element"
            };
            let place = Occurrence {
                context: Some(context.to_string()),
                ..model.location(child)
            };
            let place = model.named(child, place);
            collector.add_issue(
                "list-tagging/nested-list",
                "List is nested directly inside another list without a parent list item",
                "warning",
                QUALITY,
                place,
            );
        }
    }
}

enum FlatMark {
    Numbered(Label),
    Bullet(char),
    Other,
}

struct FlatItem {
    element: usize,
    page: u32,
    bounds: Bounds,
    mark: FlatMark,
}

fn flat_item_mark(model: &StructureModel, li: usize, pages: &[PageContent]) -> FlatMark {
    let lbl = model
        .kid_elements(li)
        .find(|&k| model.elements[k].mapped == "Lbl" && is_non_blank_label(model, k, pages));
    if let Some(lbl) = lbl {
        let raw = opening_text_with_actual(model, lbl, pages, false);
        let text = trimmed(&raw);
        if let Some(label) = Label::tagged(text) {
            return FlatMark::Numbered(label);
        }
        if let Some(ch) = text.chars().next() {
            if is_bullet(ch) || ch == 'o' {
                return FlatMark::Bullet(ch);
            }
        }
        return FlatMark::Other;
    }
    let raw = opening_text_with_actual(model, li, pages, true);
    let text = trimmed(&raw);
    if let Some(label) = Label::untagged(text) {
        if label.has_punctuation() {
            if let Some(rest) = text.strip_prefix(&label.text) {
                if !trimmed(rest).is_empty() {
                    return FlatMark::Numbered(label);
                }
            }
        }
    }
    if let Some(ch) = body_bullet(text) {
        return FlatMark::Bullet(ch);
    }
    FlatMark::Other
}

/// Checks whether a flat `L` element contains indented sub-list items as direct `LI` siblings
/// instead of nesting them in an inner `L` element (ISO 32000-1, 14.8.4.3.3; Matterhorn 16-003).
#[inline(never)]
fn check_flattened_sublists(
    model: &StructureModel,
    pages: &[PageContent],
    readable: &Readable,
    collector: &mut IssueCollector,
) {
    let page_rotated: FastMap<u32, bool> = pages
        .iter()
        .map(|p| (p.page_number, p.rotation != 0))
        .collect();
    let mut items: Vec<FlatItem> = Vec::new();
    for (list_idx, element) in model.elements.iter().enumerate() {
        if element.mapped != "L" {
            continue;
        }
        items.clear();
        for &kid in &element.kids {
            let Kid::Element(li) = kid else {
                continue;
            };
            if model.elements[li].mapped != "LI" || readable.is_blank(li) {
                continue;
            }
            let loc = model.location(li);
            let (Some(page), Some(bounds)) = (loc.page_number, loc.bounds) else {
                continue;
            };
            if page_rotated.get(&page).copied().unwrap_or(true) {
                continue;
            }
            let bounds = bounds.in_order();
            let mark = flat_item_mark(model, li, pages);
            items.push(FlatItem {
                element: li,
                page,
                bounds,
                mark,
            });
        }
        if items.len() < 4 {
            continue;
        }

        // Partition items into outer items and contiguous indented sub-runs (>= 12 pt right of the
        // preceding outer item within its horizontal span on the same page).
        let mut outer_indices: Vec<usize> = Vec::new();
        let mut sub_runs: Vec<(usize, usize, usize)> = Vec::new(); // (outer_idx, start, end)
        let mut i = 0usize;
        while i < items.len() {
            let Some(&outer_idx) = outer_indices.last() else {
                outer_indices.push(i);
                i += 1;
                continue;
            };
            let outer = &items[outer_idx];
            let is_indented = |cand: &FlatItem| {
                cand.page == outer.page
                    && cand.bounds.left >= outer.bounds.left + 12.0
                    && cand.bounds.left < outer.bounds.right - 20.0
                    && cand.bounds.top <= outer.bounds.top + 2.0
            };
            if is_indented(&items[i]) {
                let start = i;
                while i < items.len() && is_indented(&items[i]) {
                    i += 1;
                }
                if i - start >= 2 {
                    sub_runs.push((outer_idx, start, i));
                } else {
                    // Single indented item is not a sub-run; keep scanning.
                }
            } else {
                outer_indices.push(i);
                i += 1;
            }
        }
        if outer_indices.len() < 2 || sub_runs.is_empty() {
            continue;
        }

        // Determine whether the outer items form a coherent numbered or bulleted list.
        let mut outer_style: Option<Style> = None;
        for style in Style::ALL {
            let mut asc_pairs = 0usize;
            let mut prev_val: Option<u32> = None;
            for &oi in &outer_indices {
                let val = match &items[oi].mark {
                    FlatMark::Numbered(l) => style.value(l.number()),
                    _ => None,
                };
                if let (Some(p), Some(v)) = (prev_val, val) {
                    if v == p + 1 {
                        asc_pairs += 1;
                    }
                }
                if val.is_some() {
                    prev_val = val;
                }
            }
            if asc_pairs >= 1 {
                outer_style = Some(style);
                break;
            }
        }
        let outer_bullet = if outer_style.is_none() {
            let mut counts: FastMap<char, usize> = Default::default();
            for &oi in &outer_indices {
                if let FlatMark::Bullet(c) = items[oi].mark {
                    *counts.entry(c).or_insert(0) += 1;
                }
            }
            counts.into_iter().find_map(|(c, n)| (n >= 2).then_some(c))
        } else {
            None
        };
        if outer_style.is_none() && outer_bullet.is_none() {
            continue;
        }

        // Check whether any indented sub-run forms an aligned nested list of a distinct style.
        let mut found: Option<(usize, String)> = None;
        for &(_outer_idx, start, end) in &sub_runs {
            let run = &items[start..end];
            let min_x = run
                .iter()
                .map(|it| it.bounds.left)
                .fold(f64::INFINITY, f64::min);
            let max_x = run
                .iter()
                .map(|it| it.bounds.left)
                .fold(f64::NEG_INFINITY, f64::max);
            if max_x - min_x > 10.0 {
                continue;
            }
            // Case A: numbered sub-run starting at 1 in a style distinct from outer_style.
            let mut inner_numbered = None;
            for style in Style::ALL {
                if outer_style == Some(style) {
                    continue;
                }
                let mut ok = true;
                for (k, it) in run.iter().enumerate() {
                    let expected = (k as u32) + 1;
                    let matches = match &it.mark {
                        FlatMark::Numbered(l) => style.value(l.number()) == Some(expected),
                        _ => false,
                    };
                    if !matches {
                        ok = false;
                        break;
                    }
                }
                if ok {
                    inner_numbered = Some(style);
                    break;
                }
            }
            if let Some(inner_style) = inner_numbered {
                found = Some((
                    run[0].element,
                    format!(
                        "{} indented {} sub-items are direct siblings inside the outer list",
                        run.len(),
                        inner_style.name()
                    ),
                ));
                break;
            }
            // Case B: bulleted sub-run inside a numbered outer list.
            if outer_style.is_some() {
                if let FlatMark::Bullet(first_ch) = run[0].mark {
                    if run
                        .iter()
                        .all(|it| matches!(it.mark, FlatMark::Bullet(c) if c == first_ch))
                    {
                        found = Some((
                            run[0].element,
                            format!(
                                "{} indented bulleted sub-items are direct siblings inside the outer list",
                                run.len()
                            ),
                        ));
                        break;
                    }
                }
            }
        }
        if let Some((first_li, context)) = found {
            let place = Occurrence {
                context: Some(context),
                ..model.location(first_li)
            };
            let place = model.named(first_li, place);
            collector.add_issue(
                "list-tagging/flattened-sublist",
                "Indented sub-list items are tagged as siblings of the outer list instead of a nested list",
                "warning",
                QUALITY,
                place,
            );
            let _ = list_idx;
        }
    }
}

/// Visual line assembled from direct text pieces inside a single non-list structure element.
struct BulletLine {
    bounds: Bounds,
    place: Bounds,
    first_x: f64,
    first_char: char,
    second_char: Option<char>,
    rest_alpha: usize,
}

impl BulletLine {
    fn is_item(&self) -> bool {
        is_bullet(self.first_char)
            && self.second_char.is_none_or(|c| !is_bullet(c))
            && self.rest_alpha >= 3
    }
}

/// Checks whether a single non-list element (such as a `P` or `Part`) packs two or more aligned
/// visual lines starting with the same bullet character instead of using `L` / `LI` list tags
/// (Matterhorn 16-003).
#[inline(never)]
fn check_inline_bullet_lists(
    model: &StructureModel,
    pages: &[PageContent],
    texts: &Texts,
    collector: &mut IssueCollector,
) {
    let numbers: FastMap<u32, usize> = pages.iter().map(|page| page.page_number).zip(0..).collect();
    let mut excluded = vec![false; model.elements.len()];
    for index in 0..model.elements.len() {
        let mapped = model.elements[index].mapped.as_str();
        let own_excluded = matches!(
            mapped,
            "L" | "LI"
                | "Lbl"
                | "LBody"
                | "TOC"
                | "TOCI"
                | "Code"
                | "Figure"
                | "Formula"
                | "Form"
                | "Annot"
                | "Artifact"
                | "Caption"
                | "Index"
        );
        excluded[index] = own_excluded || model.elements[index].parent.is_some_and(|p| excluded[p]);
    }

    let mut stack: Vec<(usize, usize)> = Vec::new();
    let mut seen_nodes: FastSet<usize> = Default::default();
    let mut seen_sequences: FastSet<*const usize> = Default::default();
    let mut seen_actual_seqs: FastSet<u64> = Default::default();
    let mut pieces: Vec<(usize, Bounds, Bounds, String)> = Vec::new();

    for index in 0..model.elements.len() {
        if excluded[index] || texts.entries.contains(&index) {
            continue;
        }
        let mapped = model.elements[index].mapped.as_str();
        if !matches!(
            mapped,
            "P" | "Part" | "Div" | "Sect" | "Art" | "Document" | "BlockQuote"
        ) {
            continue;
        }
        let elem = &model.elements[index];
        let has_inline_or_direct = !elem.content.is_empty()
            || elem.kids.iter().any(|kid| {
                matches!(kid, Kid::Element(c) if {
                    let r = model.elements[*c].mapped.as_str();
                    is_in_a_line(r) || r == "NonStruct"
                })
            });
        if !has_inline_or_direct {
            continue;
        }

        // Fast zero-allocation pre-scan: over 99% of elements have fewer than two bullet-bearing
        // pieces (every recognized bullet is non-ASCII), so skip string allocation and geometry
        // work unless the element can actually qualify.
        stack.clear();
        seen_nodes.clear();
        seen_sequences.clear();
        seen_actual_seqs.clear();
        seen_nodes.insert(index);
        stack.push((index, 0));
        let mut bullet_candidates = 0usize;

        'prescan: while let Some((cur, next)) = stack.pop() {
            let cur_el = &model.elements[cur];
            let Some(&kid) = cur_el.kids.get(next) else {
                continue;
            };
            stack.push((cur, next + 1));
            match kid {
                Kid::Element(child) => {
                    if excluded[child] {
                        continue;
                    }
                    let role = model.elements[child].mapped.as_str();
                    if (is_in_a_line(role) || role == "NonStruct") && seen_nodes.insert(child) {
                        stack.push((child, 0));
                    }
                }
                Kid::Content(ci) => {
                    let ContentRef::Mcid {
                        page: Some(page_num),
                        stream,
                        mcid,
                        ..
                    } = &cur_el.content[ci]
                    else {
                        continue;
                    };
                    let Some(&page_idx) = numbers.get(page_num) else {
                        continue;
                    };
                    let page = &pages[page_idx];
                    let Some(leaves) = page
                        .sequence_leaves(*stream, *mcid)
                        .filter(|leaves| seen_sequences.insert(leaves.as_ptr()))
                    else {
                        continue;
                    };
                    for &leaf_idx in leaves {
                        let leaf = &page.leaves[leaf_idx];
                        if leaf.kind != LeafKind::Text || leaf.artifact {
                            continue;
                        }
                        let actual_mark = leaf
                            .marks
                            .iter()
                            .rev()
                            .find_map(|m| m.actual_text.as_deref().map(|t| (m.seq, t)));
                        if let Some((seq, actual)) = actual_mark {
                            if let Some(seq) = seq {
                                if !seen_actual_seqs.insert(seq) {
                                    continue;
                                }
                            }
                            if !actual.is_ascii() && actual.chars().any(is_bullet) {
                                bullet_candidates += 1;
                                if bullet_candidates >= FEWEST_BULLETED {
                                    break 'prescan;
                                }
                            }
                            continue;
                        }
                        for i in 0..leaf.string_count() {
                            if leaf_text(leaf, i)
                                .any(|chunk| !chunk.is_ascii() && chunk.chars().any(is_bullet))
                            {
                                bullet_candidates += 1;
                                if bullet_candidates >= FEWEST_BULLETED {
                                    break 'prescan;
                                }
                            }
                        }
                    }
                }
            }
        }

        if bullet_candidates < FEWEST_BULLETED {
            continue;
        }

        stack.clear();
        seen_nodes.clear();
        seen_sequences.clear();
        seen_actual_seqs.clear();
        pieces.clear();

        seen_nodes.insert(index);
        stack.push((index, 0));
        let mut bullet_pieces = 0usize;

        while let Some((cur, next)) = stack.pop() {
            let cur_el = &model.elements[cur];
            let Some(&kid) = cur_el.kids.get(next) else {
                continue;
            };
            stack.push((cur, next + 1));
            match kid {
                Kid::Element(child) => {
                    if excluded[child] {
                        continue;
                    }
                    let role = model.elements[child].mapped.as_str();
                    if (is_in_a_line(role) || role == "NonStruct") && seen_nodes.insert(child) {
                        stack.push((child, 0));
                    }
                }
                Kid::Content(ci) => {
                    let ContentRef::Mcid {
                        page: Some(page_num),
                        stream,
                        mcid,
                        ..
                    } = &cur_el.content[ci]
                    else {
                        continue;
                    };
                    let Some(&page_idx) = numbers.get(page_num) else {
                        continue;
                    };
                    let page = &pages[page_idx];
                    let Some(leaves) = page
                        .sequence_leaves(*stream, *mcid)
                        .filter(|leaves| seen_sequences.insert(leaves.as_ptr()))
                    else {
                        continue;
                    };
                    for &leaf_idx in leaves {
                        let leaf = &page.leaves[leaf_idx];
                        if leaf.kind != LeafKind::Text || leaf.artifact {
                            continue;
                        }
                        let actual_mark = leaf
                            .marks
                            .iter()
                            .rev()
                            .find_map(|m| m.actual_text.as_deref().map(|t| (m.seq, t)));
                        if let Some((seq, actual)) = actual_mark {
                            if let Some(seq) = seq {
                                if !seen_actual_seqs.insert(seq) {
                                    continue;
                                }
                            }
                            let trimmed_actual = trimmed(actual);
                            if trimmed_actual.is_empty() {
                                continue;
                            }
                            let Some(rect) = leaf.rects.iter().flatten().copied().reduce(|a, b| {
                                union(Some(a.in_order()), b.in_order()).unwrap_or(a.in_order())
                            }) else {
                                continue;
                            };
                            let rect = rect.in_order();
                            let turned_rect = turned(&rect, page.rotation);
                            if trimmed_actual.chars().any(is_bullet) {
                                bullet_pieces += 1;
                            }
                            pieces.push((page_idx, turned_rect, rect, trimmed_actual.to_string()));
                            continue;
                        }
                        for i in 0..leaf.string_count() {
                            let s: String = leaf_text(leaf, i).collect();
                            let ts = trimmed(&s);
                            if ts.is_empty() {
                                continue;
                            }
                            let Some(rect) = leaf.bounds(i).map(Bounds::in_order) else {
                                continue;
                            };
                            let turned_rect = turned(&rect, page.rotation);
                            let non_ws = ts.chars().filter(|c| !c.is_whitespace()).take(2).count();
                            if non_ws >= 2 && turned_rect.height() > 1.5 * turned_rect.width() {
                                continue;
                            }
                            if ts.chars().any(is_bullet) {
                                bullet_pieces += 1;
                            }
                            pieces.push((page_idx, turned_rect, rect, ts.to_string()));
                        }
                    }
                }
            }
        }

        if bullet_pieces < FEWEST_BULLETED {
            continue;
        }

        // Group pieces per page into visual lines, then look for an aligned bulleted run.
        let mut by_page: std::collections::BTreeMap<usize, Vec<BulletLine>> =
            std::collections::BTreeMap::new();
        for (page_idx, bounds, place, text) in pieces.drain(..) {
            let mut non_ws_chars = text.chars().filter(|c| !c.is_whitespace());
            let Some(first_c) = non_ws_chars.next() else {
                continue;
            };
            let second_c = non_ws_chars.next();
            let alpha_total = text.chars().filter(|c| c.is_alphabetic()).count();
            let alpha_after_first =
                alpha_total.saturating_sub(usize::from(first_c.is_alphabetic()));

            let lines = by_page.entry(page_idx).or_default();
            if let Some(last) = lines.last_mut() {
                let min_h = last.bounds.height().min(bounds.height());
                let v_ov = last.bounds.top.min(bounds.top) - last.bounds.bottom.max(bounds.bottom);
                if min_h > 0.0
                    && v_ov >= 0.4 * min_h
                    && bounds.left >= last.bounds.left - 0.5 * min_h
                {
                    if bounds.left < last.first_x {
                        let prev_first_alpha = usize::from(last.first_char.is_alphabetic());
                        last.rest_alpha += prev_first_alpha + alpha_after_first;
                        last.first_x = bounds.left;
                        last.first_char = first_c;
                        last.second_char = second_c.or(Some(last.first_char));
                    } else {
                        if last.second_char.is_none() {
                            last.second_char = Some(first_c);
                        }
                        last.rest_alpha += alpha_total;
                    }
                    last.bounds = union(Some(last.bounds), bounds).unwrap_or(bounds);
                    last.place = union(Some(last.place), place).unwrap_or(place);
                    continue;
                }
            }
            lines.push(BulletLine {
                bounds,
                place,
                first_x: bounds.left,
                first_char: first_c,
                second_char: second_c,
                rest_alpha: alpha_after_first,
            });
        }

        let mut reported = false;
        for (page_idx, lines) in by_page {
            if reported {
                break;
            }
            // Track active run of aligned bullet items on this page.
            let mut run_bullet: Option<char> = None;
            let mut run_count = 0usize;
            let mut run_last_idx: Option<usize> = None;
            let mut run_place: Option<Bounds> = None;
            let mut best: Option<(usize, Bounds)> = None;

            for (li, line) in lines.iter().enumerate() {
                if !line.is_item() {
                    // Break an active run if a significantly larger heading line intervenes.
                    if let Some(prev_idx) = run_last_idx {
                        let prev_h = lines[prev_idx].bounds.height();
                        let cur_h = line.bounds.height();
                        if cur_h >= 1.25 * prev_h && cur_h >= prev_h + 1.5 {
                            if run_count >= FEWEST_BULLETED {
                                best = Some((run_count, run_place.unwrap_or(line.place)));
                                break;
                            }
                            run_bullet = None;
                            run_count = 0;
                            run_last_idx = None;
                            run_place = None;
                        }
                    }
                    continue;
                }
                let continues = match (run_bullet, run_last_idx) {
                    (Some(b), Some(prev_idx)) if b == line.first_char => {
                        let prev = &lines[prev_idx];
                        let h = prev.bounds.height().min(line.bounds.height());
                        h > 0.0
                            && (prev.bounds.height() - line.bounds.height()).abs() <= 2.0
                            && (line.first_x - prev.first_x).abs() <= 1.5 * h
                            && line.bounds.top <= prev.bounds.bottom + 0.25 * h
                            && prev.bounds.bottom - line.bounds.top <= 12.0 * h
                    }
                    _ => false,
                };
                if continues {
                    run_count += 1;
                    run_last_idx = Some(li);
                    run_place = union(run_place, line.place);
                } else {
                    if run_count >= FEWEST_BULLETED {
                        best = Some((run_count, run_place.unwrap_or(line.place)));
                        break;
                    }
                    run_bullet = Some(line.first_char);
                    run_count = 1;
                    run_last_idx = Some(li);
                    run_place = Some(line.place);
                }
            }
            if best.is_none() && run_count >= FEWEST_BULLETED {
                if let Some(area) = run_place {
                    best = Some((run_count, area));
                }
            }
            if let Some((count, area)) = best {
                let place = Occurrence::at(Some(pages[page_idx].page_number), Some(area))
                    .in_element(index)
                    .about(format!("{count} lines start with a bullet"));
                collector.add_issue(
                    "list-tagging/in-paragraph",
                    "Paragraph contains a bulleted list that is not tagged as one",
                    "warning",
                    QUALITY,
                    model.named(index, place),
                );
                reported = true;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn style(labels: &[&str], read: fn(&str) -> Option<Label>) -> Option<Style> {
        let labels: Option<Vec<Label>> = labels.iter().map(|text| read(text)).collect();
        Count::of(&labels?)?.style()
    }

    #[test]
    fn labels_that_count_upwards_have_a_style() {
        for (labels, expected) in [
            (&["1.", "2.", "3."][..], Some(Style::Decimal)),
            (&["1", "2"], Some(Style::Decimal)),
            (&["(9)", "(10)"], Some(Style::Decimal)),
            (&["01.", "02."], Some(Style::Decimal)),
            (&[" 1.\u{a0}", "\u{feff}2. "], Some(Style::Decimal)),
            (&["I.", "II."], Some(Style::UpperRoman)),
            (&["iii)", "iv)", "v)"], Some(Style::LowerRoman)),
            (&["A", "B"], Some(Style::UpperAlpha)),
            (&["i.", "j."], Some(Style::LowerAlpha)),
            (&["c.", "d."], Some(Style::LowerAlpha)),
            (&["2019", "2020"], None),
            (&["1.", "3."], None),
            (&["2.", "1."], None),
            (&["1.", "b."], None),
            (&["1."], None),
            (&["1.1", "1.2"], None),
            (&["-", "-"], None),
            (&["\u{2022}", "\u{2022}"], None),
            (&["", ""], None),
        ] {
            assert_eq!(style(labels, Label::tagged), expected, "{labels:?}");
        }
    }

    #[test]
    fn labels_without_a_tag_end_with_punctuation() {
        for (items, expected) in [
            (&["1. One", "2. Two"][..], Some(Style::Decimal)),
            (&["1.One", "2.Two"], Some(Style::Decimal)),
            (&["(a) One", "(b) Two"], Some(Style::LowerAlpha)),
            (&["1.5 mm", "2.5 mm"], None),
            (&["1 egg", "2 apples"], None),
            (&["1: x := 0", "2: return x"], None),
            (&["A dog", "B side"], None),
            (&["a.m.", "b.c."], None),
        ] {
            assert_eq!(style(items, Label::untagged), expected, "{items:?}");
        }
    }

    #[test]
    fn a_label_is_told_from_the_end_of_a_sentence() {
        for text in ["1. One", "(2) Two", "c. Three", "iv) Four"] {
            assert!(starts_with_label(text), "{text}");
        }
        for text in ["it. Then", "a tree", "i.e. trees", "etc. and", "c."] {
            assert!(!starts_with_label(text), "{text}");
        }
    }

    #[test]
    fn dotted_labels_and_body_bullets_are_recognised() {
        let is_dotted = |items: &[&str]| {
            items
                .iter()
                .map(|t| DottedLabel::parse(t))
                .collect::<Option<Vec<_>>>()
                .is_some_and(|d| DottedLabel::sequential(&d))
        };
        for items in [
            &["8.1 First", "8.2 Second", "8.3 Third"][..],
            &["4.1. Reagent", "4.2. Library"],
            &["6.3.1.1. Step one", "6.3.1.2. Step two"],
            &["8.0 Related", "9.0 References", "10.0 Attachments"],
        ] {
            assert!(is_dotted(items), "{items:?}");
        }
        for items in [
            &["1.5 mm bolt", "2.5 mm bolt"][..],
            &["0.1 mm", "0.2 mm"],
            &["8.1 First", "9.2 Second"],
            &["8.1", "8.2"],
            &["8.1: First", "8.2: Second"],
            &["2020.0 Year", "2021.0 Year"],
        ] {
            assert!(!is_dotted(items), "{items:?}");
        }
        assert_eq!(body_bullet("o Software House"), Some('o'));
        assert_eq!(body_bullet("\u{f0a8} Diamond item"), Some('\u{f0a8}'));
        assert_eq!(body_bullet("on Monday"), None);
        assert_eq!(body_bullet("o "), None);
        assert_eq!(body_bullet("\u{f0b7} "), None);
    }

    #[test]
    fn roman_numbers_are_read_as_written_usually() {
        for (number, value) in [
            ("I", Some(1)),
            ("IV", Some(4)),
            ("XLIX", Some(49)),
            ("MMMDCCCLXXXVIII", Some(3888)),
            ("IIII", None),
            ("VV", None),
            ("IC", None),
            ("MIX", Some(1009)),
            ("DOG", None),
            ("", None),
        ] {
            assert_eq!(roman(number), value, "{number}");
        }
    }
}
