//! PAVE: reads objects and content streams that the parser proper refuses.
//!
//! One wrong character makes the parser give up on a whole object, and with it a page, a font or
//! the structure tree. In lenient mode such an object is read again here: what cannot be
//! understood becomes `null` or is left out, the rest is kept, and the first problem is noted.
//! In a content stream, only the operation with the wrong character is read here.

use super::*;
use std::fmt;

/// What is wrong with an object or a content stream that was read only in part.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum ObjectDamage {
    /// A word that has no meaning where it is.
    Word,
    /// A `#` in a name without two hexadecimal digits after it.
    NameEscape,
    /// A number that cannot be read.
    Number,
    /// A reference with a number too large for an object.
    Reference,
    /// A string without its end, or with characters that do not belong in it.
    String,
    /// A bracket that closes nothing.
    ExtraBracket,
    /// An array or a dictionary without its end.
    Unclosed,
    /// A dictionary entry that does not begin with a name.
    Key,
    /// A dictionary key, or an object, without a value.
    NoValue,
    /// Arrays or dictionaries nested deeper than the parser follows.
    Nesting,
    /// A stream whose data does not begin on a new line.
    StreamStart,
    /// A stream whose `/Length` is missing or wrong.
    StreamLength,
    /// A stream whose end is not marked by `endstream`.
    StreamEnd,
    /// An operator between the items of an array.
    OperatorInArray,
    /// Operands at the end of a content stream, without an operator after them.
    NoOperator,
    /// An inline image without its `ID` or `EI`, or with more or less data than its size needs.
    InlineImage,
    /// More values than are kept.
    TooManyValues,
}

impl fmt::Display for ObjectDamage {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Word => "unknown word",
            Self::NameEscape => "name with an incomplete # code",
            Self::Number => "invalid number",
            Self::Reference => "reference with an invalid object number",
            Self::String => "string without an end or with invalid characters",
            Self::ExtraBracket => "closing bracket without an opening one",
            Self::Unclosed => "array or dictionary without an end",
            Self::Key => "dictionary entry without a name",
            Self::NoValue => "value missing",
            Self::Nesting => "arrays or dictionaries nested too deeply",
            Self::StreamStart => "stream keyword without a line end after it",
            Self::StreamLength => "stream without a usable length",
            Self::StreamEnd => "stream without an end marker",
            Self::OperatorInArray => "operator inside an array",
            Self::NoOperator => "operands without an operator",
            Self::InlineImage => "inline image with an invalid beginning, size or end",
            Self::TooManyValues => "too many values",
        })
    }
}

/// ISO 32000-1, Table 105.
const TEXT_STATE: [&[u8]; 7] = [b"Tc", b"Tw", b"Tz", b"TL", b"Tf", b"Tr", b"Ts"];

struct Recovery<'a> {
    rest: ParserInput<'a>,
    custom_real: Option<RealParser>,
    /// The first problem.
    damage: Option<ObjectDamage>,
    /// Arrays and dictionaries that are open here.
    arrays: usize,
    dictionaries: usize,
    /// In a content stream, there are operators but no references.
    content: bool,
    /// A string without its end took the rest of the content stream, or an operation has too many
    /// values.
    cut: bool,
}

/// An object of an object stream. `input` ends where the next object begins.
pub(crate) fn direct_object(input: ParserInput, custom_real: Option<RealParser>) -> (Object, ObjectDamage) {
    let mut recovery = Recovery::new(input, custom_real);
    let object = recovery.value(crate::reader::MAX_NESTING_DEPTH);
    let damage = recovery.damage.unwrap_or(ObjectDamage::NoValue);
    (object.unwrap_or(Object::Null), damage)
}

/// The object after an `n g obj` header. `input` ends where the next object begins.
pub(super) fn object(
    input: ParserInput, custom_real: Option<RealParser>, length_of: impl FnOnce(&Dictionary) -> Option<usize>,
) -> (Object, ObjectDamage) {
    let mut recovery = Recovery::new(input, custom_real);
    let object = recovery.value(crate::reader::MAX_NESTING_DEPTH);
    let after = skip_space_bytes(recovery.rest);
    let object = match object {
        Some(Object::Dictionary(dict)) if after.starts_with(b"stream") => {
            let (body, lone_cr) = stream_keyword_eol(after).unwrap_or_else(|| {
                recovery.note(ObjectDamage::StreamStart);
                (&after[b"stream".len()..], false)
            });
            let (data, damage) = stream_data(body, length_of(&dict));
            recovery.damage = recovery.damage.or(damage);
            let mut stream = Stream::new(dict, data.to_vec());
            stream.lone_cr_eol = lone_cr;
            Object::from(stream)
        }
        other => other.unwrap_or(Object::Null),
    };
    (object, recovery.damage.unwrap_or(ObjectDamage::NoValue))
}

/// The data of a stream, and what is wrong with it. `body` begins after the `stream` keyword and
/// ends where the next object begins.
pub(crate) fn stream_data(body: ParserInput, length: Option<usize>) -> (ParserInput, Option<ObjectDamage>) {
    let length = length.filter(|&length| length <= body.len());
    if let Some(length) = length {
        let blank = body[length..].iter().take_while(|&&c| is_whitespace(c)).count();
        let after = &body[length + blank..];
        if after.starts_with(b"endstream") {
            return (&body[..length], None);
        }
        if after.starts_with(b"endobj") {
            return (&body[..length], Some(ObjectDamage::StreamEnd));
        }
    }
    let line_before = |end: usize| {
        let data = &body[..end];
        let data = data.strip_suffix(b"\n").unwrap_or(data);
        data.strip_suffix(b"\r").unwrap_or(data)
    };
    let find = |word: &[u8], from: usize| body[from..].windows(word.len()).position(|w| w == word).map(|at| from + at);
    // The data can contain the word itself, so what `/Length` covers is searched last.
    let from = length.unwrap_or(0);
    if let Some(end) = find(b"endstream", from).or_else(|| find(b"endstream", 0)) {
        return (line_before(end), Some(ObjectDamage::StreamLength));
    }
    let data = find(b"endobj", from).or_else(|| find(b"endobj", 0)).map_or(body, line_before);
    // `endstream` can be cut or misspelled.
    let line = data.iter().rposition(|&c| c == b'\n' || c == b'\r').map_or(0, |at| at + 1);
    let marker = data[line..].starts_with(b"end") && data.len() - line <= 12;
    (if marker { line_before(line) } else { data }, Some(ObjectDamage::StreamEnd))
}

/// Reads the operations of a content stream that the parser proper refuses.
pub(super) struct ContentRecovery {
    custom_real: Option<RealParser>,
    /// Each search for the end of an inline image can take the whole stream.
    image_searches: usize,
}

/// What `ContentRecovery` made of an operation.
pub(super) struct Recovered<'a> {
    /// The operator and what follows it. `None` at the end of the stream.
    pub next: Option<(ParserInput<'a>, std::borrow::Cow<'static, str>)>,
    /// `None` if nothing is wrong: the parser proper does not know form feeds, for example.
    pub damage: Option<ObjectDamage>,
    /// What follows in the stream could not be read.
    pub lost: bool,
}

impl ContentRecovery {
    pub fn new(custom_real: Option<RealParser>) -> Self {
        Self { custom_real, image_searches: 100 }
    }

    /// The operation at `input`. Its operands are put into `operands`.
    #[cold]
    #[inline(never)]
    pub fn operation<'a>(&mut self, input: ParserInput<'a>, operands: &mut Vec<Object>) -> Recovered<'a> {
        let mut recovery = Recovery { content: true, ..Recovery::new(input, self.custom_real) };
        let mut lost = false;
        operands.clear();
        limits::begin_operation();
        let next = loop {
            while let Some(operand) = recovery.value(crate::reader::MAX_NESTING_DEPTH) {
                if operands.len() < limits::OPERATION_VALUES {
                    operands.push(operand);
                } else {
                    recovery.too_many_values();
                }
            }
            let Ok((rest, name)) = operator(recovery.rest) else {
                // The end, perhaps after a comment.
                if !operands.is_empty() {
                    recovery.note(ObjectDamage::NoOperator);
                }
                lost = recovery.cut;
                break None;
            };
            if name != "BI" {
                break Some((skip_content_space(rest), name));
            }
            if !operands.is_empty() {
                recovery.note(ObjectDamage::InlineImage);
                operands.clear();
            }
            recovery.rest = rest;
            match recovery.inline_image(&mut self.image_searches) {
                Ok(Some(image)) => {
                    operands.push(image);
                    break Some((skip_content_space(recovery.rest), name));
                }
                Ok(None) => {}
                Err(()) => {
                    lost = true;
                    break None;
                }
            }
        };
        Recovered { next, damage: recovery.damage, lost }
    }
}

impl<'a> Recovery<'a> {
    fn new(rest: ParserInput<'a>, custom_real: Option<RealParser>) -> Self {
        Self { rest, custom_real, damage: None, arrays: 0, dictionaries: 0, content: false, cut: false }
    }

    fn note(&mut self, damage: ObjectDamage) {
        self.damage.get_or_insert(damage);
    }

    /// Counts a value. `false` if there are too many, so that it must be dropped.
    fn keeps_value(&mut self) -> bool {
        let keeps = count_values(1, !self.content);
        if !keeps {
            self.too_many_values();
        }
        keeps
    }

    /// Reading over the values of an operation takes as long as reading them, and no page needs so
    /// many. So its content ends here.
    fn too_many_values(&mut self) {
        self.note(ObjectDamage::TooManyValues);
        if self.content {
            self.cut = true;
            self.rest = &[];
        }
    }

    fn skip(&mut self, count: usize) {
        self.rest = &self.rest[count..];
    }

    /// The next value. `None` at the end of the object, and at a bracket that closes one of the
    /// open arrays and dictionaries.
    fn value(&mut self, depth: usize) -> Option<Object> {
        loop {
            self.rest = skip_space_bytes(self.rest);
            let dictionary = self.rest.starts_with(b"<<");
            return Some(match *self.rest.first()? {
                b'[' | b'<' if depth == 0 && (dictionary || self.rest[0] == b'[') => {
                    self.note(ObjectDamage::Nesting);
                    self.skip_nested();
                    Object::Null
                }
                b'[' => Object::Array(self.array(depth - 1)),
                b'<' if dictionary => Object::Dictionary(self.dictionary(depth - 1)),
                b'<' => self.hexadecimal_string(),
                b'(' => Object::string_literal(self.literal_string()),
                b'/' => Object::Name(self.name()),
                b'0'..=b'9' | b'+' | b'-' | b'.' => self.number(),
                _ if self.extra_bracket() => continue,
                // Brackets that close something, or a comment up to the end of the object.
                b']' | b'>' | b'%' => return None,
                _ if self.content => {
                    let word = &self.rest[..self.rest.iter().take_while(|&&c| is_regular(c)).count()];
                    let value = match word {
                        b"null" => Some(Object::Null),
                        b"true" => Some(Object::Boolean(true)),
                        b"false" => Some(Object::Boolean(false)),
                        _ if self.is_operator(word) => return None,
                        _ => None,
                    };
                    self.skip(word.len());
                    let Some(value) = value else {
                        let state = TEXT_STATE.contains(&word);
                        self.note(if state { ObjectDamage::OperatorInArray } else { ObjectDamage::Word });
                        continue;
                    };
                    value
                }
                _ => match self.word()? {
                    b"null" => Object::Null,
                    b"true" => Object::Boolean(true),
                    b"false" => Object::Boolean(false),
                    _ => {
                        self.note(ObjectDamage::Word);
                        Object::Null
                    }
                },
            });
        }
    }

    /// Whether a word of a content stream begins with an operator. Unknown ones do not end an
    /// array or a dictionary. Neither do operators for the text state end an array: some
    /// programs write them between the strings of a `TJ`, and viewers show all the strings.
    fn is_operator(&self, word: ParserInput) -> bool {
        let inside = self.arrays + self.dictionaries > 0;
        let known = |name| matches!(name, std::borrow::Cow::Borrowed(_));
        operator(word).is_ok_and(|(_, name)| !inside || known(name))
            && !(self.arrays > 0 && TEXT_STATE.contains(&word))
    }

    /// Reads over a bracket here that belongs to no string, array or dictionary.
    fn extra_bracket(&mut self) -> bool {
        let extra = match self.rest.first() {
            Some(b')' | b'{' | b'}') => true,
            Some(b']') => self.arrays == 0,
            Some(b'>') => self.dictionaries == 0 || !self.rest.starts_with(b">>"),
            _ => false,
        };
        if extra {
            self.note(ObjectDamage::ExtraBracket);
            self.skip(1);
        }
        extra
    }

    /// A run of regular characters. `None`, and nothing is read, if it ends the object.
    fn word(&mut self) -> Option<ParserInput<'a>> {
        let word = &self.rest[..self.rest.iter().take_while(|&&c| is_regular(c)).count()];
        let ends = matches!(word, b"obj" | b"stream" | b"xref" | b"trailer" | b"startxref");
        if ends || word.starts_with(b"endobj") || word.starts_with(b"endstream") {
            return None;
        }
        self.skip(word.len());
        Some(word)
    }

    fn array(&mut self, depth: usize) -> Vec<Object> {
        self.skip(1);
        self.arrays += 1;
        let mut items = Vec::new();
        while let Some(item) = self.value(depth) {
            if self.keeps_value() {
                items.push(item);
            }
        }
        self.arrays -= 1;
        match self.rest.first() {
            Some(b']') => self.skip(1),
            _ => self.note(ObjectDamage::Unclosed),
        }
        items
    }

    fn dictionary(&mut self, depth: usize) -> Dictionary {
        self.skip(2);
        self.dictionaries += 1;
        let mut dict = Dictionary::new();
        loop {
            self.rest = skip_space_bytes(self.rest);
            if self.rest.first() == Some(&b'/') {
                let key = self.name();
                match self.value(depth) {
                    Some(value) if self.keeps_value() => dict.set(key, value),
                    Some(_) => {}
                    None => self.note(ObjectDamage::NoValue),
                }
            } else if self.rest.starts_with(b">>") {
                self.skip(2);
                break;
            } else if !self.extra_bracket() {
                // Not a key: read over it.
                let damage = self.damage;
                if self.value(depth).is_none() {
                    self.note(ObjectDamage::Unclosed);
                    break;
                }
                self.damage = damage.or(Some(ObjectDamage::Key));
            }
        }
        self.dictionaries -= 1;
        dict
    }

    /// Reads over an array or a dictionary, whatever its depth.
    fn skip_nested(&mut self) {
        let mut open = 0usize;
        loop {
            self.rest = skip_space_bytes(self.rest);
            match self.rest.first() {
                None | Some(b'%') => return,
                Some(b'[') => {
                    open += 1;
                    self.skip(1);
                }
                Some(b']') => {
                    open -= 1;
                    self.skip(1);
                }
                Some(b'<') if self.rest.starts_with(b"<<") => {
                    open += 1;
                    self.skip(2);
                }
                Some(b'>') if self.rest.starts_with(b">>") => {
                    open -= 1;
                    self.skip(2);
                }
                Some(b'(') => {
                    self.literal_string();
                }
                Some(&c) if is_delimiter(c) => self.skip(1),
                Some(_) => {
                    if self.word().is_none() {
                        return;
                    }
                }
            }
            if open == 0 {
                return;
            }
        }
    }

    /// A `#` without two hexadecimal digits stands for itself.
    fn name(&mut self) -> Vec<u8> {
        let mut out = Vec::new();
        self.skip(1);
        loop {
            match *self.rest {
                [b'#', high, low, ..] if high.is_ascii_hexdigit() && low.is_ascii_hexdigit() => {
                    out.push(hex_value(high) << 4 | hex_value(low));
                    self.skip(3);
                }
                [c, ..] if is_regular(c) => {
                    if c == b'#' {
                        self.note(ObjectDamage::NameEscape);
                    }
                    out.push(c);
                    self.skip(1);
                }
                _ => return out,
            }
        }
    }

    fn number(&mut self) -> Object {
        if !self.content {
            if let Some((rest, reference)) = try_reference(self.rest) {
                self.rest = rest;
                return reference;
            }
            if let Some(rest) = after_reference(self.rest) {
                self.note(ObjectDamage::Reference);
                self.rest = rest;
                return Object::Null;
            }
        }
        if let Ok((rest, number)) = number_with(self.rest, self.custom_real) {
            self.rest = rest;
            return number;
        }
        // More than one sign, a sign or a point alone, or a number too large for an integer.
        self.note(ObjectDamage::Number);
        let count = self.rest.iter().take_while(|&&c| c.is_ascii_digit() || b"+-.".contains(&c)).count();
        let text = &self.rest[..count];
        self.skip(count);
        let digits = text.iter().position(|c| !b"+-".contains(c)).unwrap_or(count);
        let negative = text[..digits].ends_with(b"-");
        match number_with(&text[digits..], self.custom_real) {
            Ok((_, Object::Integer(value))) => Object::Integer(if negative { -value } else { value }),
            Ok((_, Object::Real(value))) => Object::Real(if negative { -value } else { value }),
            _ => match str::from_utf8(&text[digits..]).map(f64::from_str) {
                Ok(Ok(value)) => Object::Real(if negative { -value } else { value }),
                _ => Object::Integer(0),
            },
        }
    }

    fn literal_string(&mut self) -> Vec<u8> {
        if let Ok((rest, text)) = literal_string_to(self.rest, crate::reader::MAX_BRACKET) {
            self.rest = rest;
            return text;
        }
        self.note(ObjectDamage::String);
        if let Ok((rest, text)) = literal_string_to(self.rest, usize::MAX) {
            self.rest = rest;
            return text;
        }
        if self.content {
            self.cut = true;
            self.rest = &[];
            return Vec::new();
        }
        // Without its end, it is taken up to the end of the object.
        const END: &[u8] = b"endobj";
        let end = self.rest.windows(END.len()).position(|w| w == END).unwrap_or(self.rest.len());
        let text = self.rest[..end].trim_ascii_end();
        let mut closed = text.strip_suffix(b">>").unwrap_or(text).trim_ascii_end().to_vec();
        self.skip(end);
        let (end, open) = (closed.len(), closed.iter().filter(|&&c| c == b'(').count());
        closed.resize(end + open, b')');
        literal_string_to(&closed, usize::MAX).map_or_else(|_| closed[1..end].to_vec(), |(_, text)| text)
    }

    fn hexadecimal_string(&mut self) -> Object {
        if let Ok((rest, string)) = hexadecimal_string(self.rest) {
            self.rest = rest;
            return string;
        }
        self.note(ObjectDamage::String);
        self.skip(1);
        // Other characters are left out. Without its end, it goes on as long as there are digits.
        let end = self.rest.iter().position(|&c| is_delimiter(c)).filter(|&at| self.rest[at] == b'>');
        let digits = |c: &u8| c.is_ascii_hexdigit() || is_whitespace(*c);
        let text = &self.rest[..end.unwrap_or_else(|| self.rest.iter().take_while(|c| digits(c)).count())];
        self.skip(text.len() + usize::from(end.is_some()));
        let digits: Vec<u8> = text.iter().filter(|c| c.is_ascii_hexdigit()).map(|&c| hex_value(c)).collect();
        let bytes = digits.chunks(2).map(|pair| pair[0] << 4 | pair.get(1).unwrap_or(&0)).collect();
        Object::String(bytes, StringFormat::Hexadecimal)
    }
}

impl Recovery<'_> {
    /// The inline image after a `BI`. `None` if it has no data. An error if it has no end.
    fn inline_image(&mut self, searches: &mut usize) -> Result<Option<Object>, ()> {
        let mut dict = Dictionary::new();
        loop {
            self.rest = skip_space_bytes(self.rest);
            if self.rest.first() == Some(&b'/') {
                let key = self.name();
                match self.value(crate::reader::MAX_NESTING_DEPTH) {
                    Some(value) => dict.set(key, value),
                    None => self.note(ObjectDamage::NoValue),
                }
            } else if let Some(rest) = self.rest.strip_prefix(b"ID") {
                self.rest = rest;
                break;
            } else if self.value(crate::reader::MAX_NESTING_DEPTH).is_some() {
                self.note(ObjectDamage::Key);
            } else {
                self.note(ObjectDamage::InlineImage);
                self.rest = self.rest.strip_prefix(b"EI").unwrap_or(self.rest);
                return Ok(None);
            }
        }
        let after_id = self.rest.len();
        let data = match self.rest.first() {
            Some(&c) if is_whitespace(c) => &self.rest[1..],
            _ => self.rest,
        };
        let (data, rest) = self.inline_image_data(data, &dict, searches).ok_or_else(|| {
            self.note(ObjectDamage::InlineImage);
        })?;
        self.rest = rest;
        let mut stream = Stream::new(Dictionary::new(), data.to_vec());
        stream.dict = dict;
        stream.inline_rest = Some(after_id);
        Ok(Some(Object::from(stream)))
    }
}

impl<'a> Recovery<'a> {
    /// The data of an inline image, and what follows its `EI`.
    fn inline_image_data(
        &mut self, data: ParserInput<'a>, dict: &Dictionary, searches: &mut usize,
    ) -> Option<(ParserInput<'a>, ParserInput<'a>)> {
        // Without a filter, the size of the image says where its data ends.
        if let Ok((rest, exact)) = image_data_slice(data, dict) {
            let blank = rest.iter().take_while(|&&c| is_whitespace(c)).count();
            if let Some(rest) = rest[blank..].strip_prefix(b"EI") {
                return Some((exact, rest));
            }
            self.note(ObjectDamage::InlineImage);
        }
        *searches = searches.checked_sub(1)?;
        let filter = match dict.get_opt(b"F").or_else(|| dict.get_opt(b"Filter")) {
            Some(Object::Name(name)) => Some(name.as_slice()),
            Some(Object::Array(names)) => names.first().and_then(|name| name.as_name().ok()),
            _ => None,
        };
        let (end, after) = find_inline_image_ei(data, filter).or_else(|| {
            let marker = |at: usize| {
                data[at..].starts_with(b"EI")
                    && at.checked_sub(1).is_none_or(|before| is_whitespace(data[before]))
                    && data.get(at + 2).is_none_or(|&c| !is_regular(c))
            };
            let at = (0..data.len()).find(|&at| marker(at))?;
            Some((at.saturating_sub(1), at + 2))
        })?;
        Some((&data[..end], &data[after..]))
    }
}

/// What follows `n g R` with numbers of any length.
fn after_reference(input: ParserInput) -> Option<ParserInput> {
    let number = |input: ParserInput<'_>| input.iter().take_while(|c| c.is_ascii_digit()).count();
    let first = number(input);
    let rest = skip_space_bytes(&input[first..]);
    let second = number(rest);
    let after = skip_space_bytes(&rest[second..]);
    let spaced = rest.len() < input.len() - first && after.len() < rest.len() - second;
    let rest = after.strip_prefix(b"R")?;
    (first > 0 && second > 0 && spaced && !rest.first().is_some_and(|&c| is_regular(c))).then_some(rest)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn read(input: &str) -> (Object, ObjectDamage) {
        direct_object(input.as_bytes(), None)
    }

    /// `ObjectDamage::NoValue` stands for "nothing is wrong" where a value is read.
    fn check(input: &str, expected: Object, damage: ObjectDamage) {
        assert_eq!(read(input), (expected, damage), "{input}");
    }

    #[test]
    fn what_cannot_be_read_becomes_null_or_is_left_out() {
        use ObjectDamage::*;
        let ints = |items: &[i64]| Object::Array(items.iter().map(|&i| i.into()).collect());
        check("[1 2 test]", vec![1.into(), 2.into(), Object::Null].into(), Word);
        check("[1 2) 3]", ints(&[1, 2, 3]), ExtraBracket);
        check("[1 --2 +-3]", ints(&[1, -2, -3]), Number);
        check("[1 - . 4]", ints(&[1, 0, 0, 4]), Number);
        check("[1 123456789012345678901]", vec![1.into(), Object::Real(123456789012345678901.0)].into(), Number);
        check("[1 2", ints(&[1, 2]), Unclosed);
        check("[1 2 endobj", ints(&[1, 2]), Unclosed);
        check("[99999999999 0 R 5]", vec![Object::Null, 5.into()].into(), Reference);
        check("[1 99999999999 0 Rest]", vec![1.into(), Object::Integer(99999999999), 0.into(), Object::Null].into(), Word);
        check("/Im#1", Object::Name(b"Im#1".to_vec()), NameEscape);
        check("/a#20b#c#23#", Object::Name(b"a b#c##".to_vec()), NameEscape);
        check("(a(b) >> endobj", Object::string_literal("a(b)"), String);
        check(r"(a\", Object::string_literal(r"a\"), String);
        check("<48 65z6C>", Object::String(b"Hel".to_vec(), StringFormat::Hexadecimal), String);
        check("<48 6 /A", Object::String(b"H\x60".to_vec(), StringFormat::Hexadecimal), String);
        check(">", Object::Null, ExtraBracket);
        check("", Object::Null, NoValue);
        check("% no value", Object::Null, NoValue);
        check("endobj", Object::Null, NoValue);
    }

    #[test]
    fn a_dictionary_keeps_its_other_entries() {
        use ObjectDamage::*;
        let wanted = dictionary! { "A" => 1, "B" => 2 };
        for (input, damage) in [
            ("<< /A 1 /B 2", Unclosed),
            ("<< /A 1 /B 2 endobj", Unclosed),
            ("<< /A 1 /B 2 3 0 obj", Key),
            ("<< /A 1) /B 2 >>", ExtraBracket),
            ("<< /A 1] /B 2 >>", ExtraBracket),
            ("<< /A 1 > /B 2 >>", ExtraBracket),
            ("<< /A 1 ca 1. /B 2 >>", Key),
            ("<< /A 1 null /B 2 >>", Key),
            ("<< /A 1 /B 2 /C >>", NoValue),
        ] {
            check(input, wanted.clone().into(), damage);
        }
        check("[<< /A 1 /B 2 ] 5", vec![wanted.clone().into()].into(), Unclosed);
        check("<< /C [1 /A 1 >>", dictionary! { "C" => vec![1.into(), "A".into(), 1.into()] }.into(), Unclosed);
        check("<< /A 1 /C ## 0 R /B 2 >>", dictionary! { "A" => 1, "C" => Object::Null, "B" => 2 }.into(), Word);
    }

    #[test]
    fn deep_nesting_is_cut() {
        let deep = |depth: usize| format!("[{}7 (]) [ ] << >>{} 8]", "[".repeat(depth), "]".repeat(depth));
        let (object, damage) = read(&deep(100_000));
        assert_eq!(damage, ObjectDamage::Nesting);
        assert_eq!(object.as_array().unwrap()[1..], [8.into()]);
        let (object, damage) = read(&deep(50));
        assert_eq!((object.as_array().unwrap().len(), damage), (2, ObjectDamage::NoValue));
        let (object, damage) = read(&format!("{}{}", "(".repeat(5_000), ")".repeat(5_000)));
        assert_eq!((object.as_str().unwrap().len(), damage), (9_998, ObjectDamage::String));
    }

    /// The operations of a content stream as text, what is wrong with it, and whether its rest is lost.
    fn read_content(content: &[u8]) -> (String, Vec<ObjectDamage>, bool) {
        use crate::content::FastOp;
        let (mut text, mut damages, mut cut) = (String::new(), Vec::new(), false);
        let read = content_each_fast::<()>(
            content,
            Some(&mut |damage, lost| {
                damages.push(damage);
                cut |= lost;
            }),
            |op| {
                let (operator, operands) = match op {
                    FastOp::Numeric { operator, nums, len } => (operator.to_owned(), format!("{:?}", &nums[..len.into()])),
                    FastOp::InlineImage(image) => ("BI".to_owned(), format!("[image {}]", image.data.len())),
                    FastOp::General(op) => (op.operator.to_owned(), match op.operands {
                        [Object::Stream(image)] => format!("[image {}]", image.content.len()),
                        operands => format!("{operands:?}"),
                    }),
                };
                text += &format!("{operator}{operands} ");
                Ok(())
            },
        );
        assert!(read.is_ok());
        (text.trim_end().to_owned(), damages, cut)
    }

    #[test]
    fn content_goes_on_after_a_syntax_error() {
        use ObjectDamage::*;
        for (content, operations, damage) in [
            ("q } Q", "q[] Q[]", &[ExtraBracket][..]),
            ("q 1 ) w Q", "q[] w[1] Q[]", &[ExtraBracket]),
            ("q \u{fc}\u{fc} Q", "q[] Q[]", &[Word]),
            ("/Im#1 Do Q", "Do[/Im#1] Q[]", &[NameEscape]),
            ("--5 w Q", "w[-5] Q[]", &[Number]),
            ("[(a) 5 (b) TJ Q", "TJ[[(a) 5 (b)]] Q[]", &[Unclosed]),
            ("[(a) foo (b)] TJ Q", "TJ[[(a) (b)]] Q[]", &[Word]),
            ("[(a) 1 Tc 5 (b)] TJ Q", "TJ[[(a) 1 5 (b)]] Q[]", &[OperatorInArray]),
            ("[(a)] ] TJ Q", "TJ[[(a)]] Q[]", &[ExtraBracket]),
            ("/P << /MCID 1 BDC Q", "BDC[/P, <</MCID 1>>] Q[]", &[Unclosed]),
            ("/P << /MCID >> BDC Q", "BDC[/P, <<>>] Q[]", &[NoValue]),
            ("<4x1> Tj Q", "Tj[<41>] Q[]", &[String]),
            ("q 1 0 0", "q[]", &[NoOperator]),
            ("} q } Q }", "q[] Q[]", &[ExtraBracket, ExtraBracket, ExtraBracket]),
            // Nothing is wrong with these.
            ("q\u{c}Q", "q[] Q[]", &[]),
            ("q % end", "q[]", &[]),
            ("q BI /W 1 /H 1 /BPC 8 /CS /G /F /Fl ID xx EI", "q[] BI[image 2]", &[]),
            // Inline images.
            ("BI /W 1 /H 1 /BPC 8 /CS /G ID xxx EI Q", "BI[image 3] Q[]", &[InlineImage]),
            ("BI /W 1 /H 1 /BPC 8 /CS /G ID xxx EI", "BI[image 3]", &[InlineImage]),
            ("BI /W 1 5 /H 1 /BPC 8 /CS /G ID x EI Q", "BI[image 1] Q[]", &[Key]),
            ("BI /W 1 /H 1 Q q", "Q[] q[]", &[InlineImage]),
            ("BI /W 1 /H 1 EI q", "q[]", &[InlineImage]),
        ] {
            let latin: Vec<u8> = content.chars().map(|c| c as u8).collect();
            assert_eq!(read_content(&latin), (operations.to_owned(), damage.to_vec(), false), "{content}");
        }
        for (content, operations, damage) in [
            ("q (a) Tj (b Tj Q", "q[] Tj[(a)]", &[String][..]),
            ("q } (b Tj Q", "q[]", &[ExtraBracket]),
            ("q BI /W 1 /H 1 /F /Fl ID xx Q", "q[]", &[InlineImage]),
        ] {
            assert_eq!(read_content(content.as_bytes()), (operations.to_owned(), damage.to_vec(), true), "{content}");
        }
    }

    #[test]
    fn many_errors_take_no_quadratic_time() {
        for part in ["<z ", "(a", "[<z", "<<", "BI /F /Fl ID x", "BI /F /Fl ID \tEI\t", "} ", "[ "] {
            let content = part.repeat(300_000);
            let start = std::time::Instant::now();
            read_content(content.as_bytes());
            direct_object(content.as_bytes(), None);
            assert!(start.elapsed().as_secs() < 20, "{part}: {:?}", start.elapsed());
        }
    }

    #[test]
    fn content_ends_at_an_operation_with_too_many_values() {
        let count = limits::OPERATION_VALUES + 5;
        let ints = "1 ".repeat(count);
        for content in [
            format!("Q {ints}w Q"),
            format!("Q [{ints}] TJ Q"),
            // Each array counts, also if it is empty.
            format!("Q [{}] TJ Q", "[] ".repeat(count)),
        ] {
            let (mut operators, mut damages) = (Vec::new(), Vec::new());
            let mut on_damage = |damage, lost| damages.push((damage, lost));
            let read = content_each_fast::<()>(content.as_bytes(), Some(&mut on_damage), |op| {
                let (operator, operands) = match op {
                    crate::content::FastOp::General(op) => (op.operator, op.operands.len()),
                    _ => ("Q", 0),
                };
                operators.push((operator.to_owned(), operands));
                Ok(())
            });
            assert!(read.is_ok());
            assert_eq!(operators, [("Q".to_owned(), 0)]);
            assert_eq!(damages, [(ObjectDamage::TooManyValues, true)]);
            assert!(crate::content::Content::decode_strict(content.as_bytes()).is_err());
        }
        // The next operation begins to count again.
        let half = "1 ".repeat(count / 2);
        assert_eq!(read_content(format!("[{half}] TJ [{half}] TJ [{half}] TJ").as_bytes()).1, []);
    }

    #[test]
    fn stream_data_ends_where_it_can() {
        use ObjectDamage::*;
        for (body, length, data, damage) in [
            ("12345\nendstream endobj", Some(5), "12345", None),
            ("12345\n\n\nendstream endobj", Some(5), "12345", None),
            ("12345\nendobj", Some(5), "12345", Some(StreamEnd)),
            ("12345\r\nendstream endobj", Some(3), "12345", Some(StreamLength)),
            ("12345 endstream endobj", Some(99), "12345 ", Some(StreamLength)),
            ("12345\nendstream endobj", Some(20), "12345", Some(StreamLength)),
            ("1 endstream 5\nendstream endobj", Some(12), "1 endstream 5", Some(StreamLength)),
            ("12345\nendstrem\nendobj", None, "12345", Some(StreamEnd)),
            ("12345\nendobj", None, "12345", Some(StreamEnd)),
            ("12345\nend", None, "12345", Some(StreamEnd)),
            ("endst", None, "", Some(StreamEnd)),
            ("12345", Some(9), "12345", Some(StreamEnd)),
            ("", None, "", Some(StreamEnd)),
        ] {
            assert_eq!(stream_data(body.as_bytes(), length), (data.as_bytes(), damage), "{body:?} {length:?}");
        }
    }
}
