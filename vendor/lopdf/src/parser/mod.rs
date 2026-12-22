use super::{Dictionary, Object, ObjectId, Reader, Stream, StringFormat};
use crate::Error;
use crate::content::*;
use crate::error;
use crate::limits;
use crate::xref::*;
use std::cell::Cell;
use std::collections::HashSet;
use std::str::{self, FromStr};

/// Custom real-number parser callback type (`&[u8]` ASCII PDF real -> `f64`).
pub type RealParser = fn(&[u8]) -> f64;

std::thread_local! {
    static REAL_PARSER: Cell<Option<RealParser>> = const { Cell::new(None) };
}

/// Overrides PDF real-number parsing on the current thread (pass `None` to restore
/// standard IEEE-754 `f64::from_str` parsing).
pub fn set_real_parser(parser: Option<RealParser>) {
    REAL_PARSER.with(|slot| slot.set(parser));
}

/// Returns the active thread-local PDF real-number parser override, if any.
pub fn real_parser() -> Option<RealParser> {
    REAL_PARSER.with(Cell::get)
}

use nom::branch::alt;
use nom::bytes::complete::{tag, take, take_while};
#[cfg(test)]
use nom::bytes::complete::{take_while_m_n, take_while1};
use nom::character::complete::multispace1;
use nom::character::complete::{digit1, one_of};
#[cfg(test)]
use nom::character::complete::digit0;
use nom::character::complete::{space0, space1};
use nom::combinator::{map, map_res, opt, verify};
#[cfg(test)]
use nom::combinator::map_opt;
use nom::error::{ErrorKind, ParseError};
use nom::multi::{fold_many0, fold_many1, many0, many0_count};
use nom::sequence::{delimited, pair, preceded, separated_pair, terminated};
use nom::{AsBytes, AsChar, IResult, Input, Parser};

pub(crate) mod cmap_parser;
pub(crate) mod damaged;

pub(crate) type ParserInput<'a> = &'a [u8];
// Change this to something else that implements ParseError to get a
// different error type out of nom.
pub(crate) type NomError<'a> = nom::error::Error<ParserInput<'a>>;

pub(crate) type NomResult<'a, O, E = NomError<'a>> = IResult<ParserInput<'a>, O, E>;

#[inline]
fn strip_nom<O>(r: NomResult<O>) -> Option<O> {
    r.ok().map(|(_, o)| o)
}

#[inline]
fn convert_result<O, E>(result: Result<O, E>, input: ParserInput, error_kind: ErrorKind) -> NomResult<O> {
    result.map(|o| (input, o)).map_err(|_| {
        // this is a unit bind if NomError = ()
        let err: NomError = nom::error::Error::from_error_kind(input, error_kind);
        nom::Err::Error(err)
    })
}

#[inline]
fn offset_stream(object: &mut Object, offset: usize) {
    if let Object::Stream(stream) = object {
        stream.start_position = stream.start_position.and_then(|sp| sp.checked_add(offset));
    }
}

pub(crate) fn eol(input: ParserInput) -> NomResult<ParserInput> {
    alt((tag(&b"\r\n"[..]), tag(&b"\n"[..]), tag(&b"\r"[..]))).parse(input)
}

pub(crate) fn comment(input: ParserInput) -> NomResult<()> {
    map((tag(&b"%"[..]), take_while(|c: u8| !b"\r\n".contains(&c)), eol), |_| ()).parse(input)
}

/// A comment in a content stream runs to the end of its line or of the stream (a stream
/// whose last line is a comment need not end with an end-of-line marker).
fn content_comment(input: ParserInput) -> NomResult<()> {
    map((tag(&b"%"[..]), take_while(|c: u8| !b"\r\n".contains(&c)), alt((eol, nom::combinator::eof))), |_| ()).parse(input)
}

/// PAVE: single-cycle 256-byte character class lookup table (ISO 32000-1 Table 1 & 2).
/// Bit 0 (1): PDF white-space (` \t\n\r\0\x0C`).
/// Bit 1 (2): PDF delimiter (`()<>[]{}/%`).
/// Bit 2 (4): content-stream space (` \t\r\n`).
/// Bit 3 (8): direct literal-string byte (not `(`, `)`, `\`, `\r`, `\n`).
const CHAR_CLASS: [u8; 256] = {
    let mut table = [8u8; 256];
    // White-space (ISO 32000-1 Table 1)
    table[b' ' as usize] |= 1 | 4;
    table[b'\t' as usize] |= 1 | 4;
    table[b'\n' as usize] = 1 | 4; // not direct literal string
    table[b'\r' as usize] = 1 | 4; // not direct literal string
    table[0] |= 1;
    table[0x0C] |= 1;
    // Delimiters (ISO 32000-1 Table 2)
    table[b'(' as usize] = 2; // not direct literal string
    table[b')' as usize] = 2; // not direct literal string
    table[b'<' as usize] |= 2;
    table[b'>' as usize] |= 2;
    table[b'[' as usize] |= 2;
    table[b']' as usize] |= 2;
    table[b'{' as usize] |= 2;
    table[b'}' as usize] |= 2;
    table[b'/' as usize] |= 2;
    table[b'%' as usize] |= 2;
    // Escape char in literal strings
    table[b'\\' as usize] &= !8;
    table
};

#[inline]
pub(crate) fn is_whitespace(c: u8) -> bool {
    CHAR_CLASS[c as usize] & 1 != 0
}

#[inline]
fn is_delimiter(c: u8) -> bool {
    CHAR_CLASS[c as usize] & 2 != 0
}

#[inline]
fn is_regular(c: u8) -> bool {
    CHAR_CLASS[c as usize] & 3 == 0
}

#[inline]
fn is_direct_literal_string(c: u8) -> bool {
    CHAR_CLASS[c as usize] & 8 != 0
}

// (Read by `number` now; the parser as it was, in the tests, uses it.)
#[cfg(test)]
fn white_space(input: ParserInput) -> NomResult<()> {
    map(take_while(is_whitespace), |_| ()).parse(input)
}

#[inline]
fn space(input: ParserInput) -> NomResult<()> {
    Ok((skip_space_bytes(input), ()))
}

fn integer(input: ParserInput) -> NomResult<i64> {
    let (i, _) = pair(opt(one_of("+-")), digit1).parse(input)?;

    let int_input = &input[..input.len() - i.len()];
    convert_result(i64::from_str(str::from_utf8(int_input).unwrap()), i, ErrorKind::Digit)
}

// (Read by `number` now; the parser as it was, in the tests, uses it.)
#[cfg(test)]
fn real(input: ParserInput) -> NomResult<f64> {
    let (i, _) = pair(
        opt(one_of("+-")),
        alt((
            map((digit1, tag(&b"."[..]), digit0), |_| ()),
            map(pair(tag(&b"."[..]), digit1), |_| ()),
        )),
    )
    .parse(input)?;

    let float_input = &input[..input.len() - i.len()];
    Ok((i, parse_real(float_input.as_bytes())))
}

/// Parses a PDF real number as an IEEE-754 `f64`, or delegates to the optional
/// parser hook when provided.
#[inline]
pub(crate) fn parse_real_with(text: &[u8], custom: Option<RealParser>) -> f64 {
    if let Some(custom) = custom {
        return custom(text);
    }
    // Exact IEEE-754 fast path: any integer mantissa <= 2^53 - 1 (up to 15 decimal digits)
    // and power of ten 10^k (k <= 15, since 5^15 < 2^53) are both exactly representable in
    // f64, so a single IEEE-754 division produces the exact correctly-rounded result matching
    // `f64::from_str` bit-for-bit.
    const POW10: [f64; 16] = [
        1.0, 1e1, 1e2, 1e3, 1e4, 1e5, 1e6, 1e7, 1e8, 1e9, 1e10, 1e11, 1e12, 1e13, 1e14, 1e15,
    ];
    let neg = text.first() == Some(&b'-');
    let start = usize::from(matches!(text.first(), Some(b'+' | b'-')));
    let mut mantissa: u64 = 0;
    let mut digits: usize = 0;
    let mut frac: usize = 0;
    let mut seen_dot = false;
    let mut simple = true;
    for &b in &text[start..] {
        if b.is_ascii_digit() {
            let d = (b - b'0') as u64;
            if mantissa != 0 || d != 0 {
                digits += 1;
                if digits > 15 {
                    simple = false;
                    break;
                }
                mantissa = mantissa * 10 + d;
            }
            if seen_dot {
                frac += 1;
                if frac > 15 {
                    simple = false;
                    break;
                }
            }
        } else if b == b'.' && !seen_dot {
            seen_dot = true;
        } else {
            simple = false;
            break;
        }
    }
    if simple {
        let val = if mantissa == 0 {
            0.0
        } else if frac == 0 {
            mantissa as f64
        } else {
            (mantissa as f64) / POW10[frac]
        };
        return if neg { -val } else { val };
    }
    str::from_utf8(text)
        .ok()
        .and_then(|s| s.parse::<f64>().ok())
        .unwrap_or(0.0)
}

/// Parses a PDF real number as an IEEE-754 `f64`, or delegates to the optional
/// thread-local parser hook when installed via [`set_real_parser`].
#[cfg(test)]
pub(crate) fn parse_real(text: &[u8]) -> f64 {
    parse_real_with(text, real_parser())
}

pub(crate) fn hex_char(input: ParserInput) -> NomResult<u8> {
    map_res(
        verify(take(2usize), |h: ParserInput| {
            h.as_bytes().iter().copied().all(AsChar::is_hex_digit)
        }),
        |x: ParserInput| u8::from_str_radix(str::from_utf8(x).unwrap(), 16),
    )
    .parse(input)
}

#[cfg(test)]
fn oct_char(input: ParserInput) -> NomResult<u8> {
    map_res(
        take_while_m_n(1, 3, AsChar::is_oct_digit),
        // Spec requires us to ignore any overflow.
        |x: ParserInput| u16::from_str_radix(str::from_utf8(x).unwrap(), 8).map(|o| o as u8),
    )
    .parse(input)
}

/// PAVE: a name read byte by byte (as `many0` of a `#` and two hexadecimal digits, or a
/// regular character other than `#`, read it), with a single-allocation fast path when no
/// `#XX` escape appears.
pub(crate) fn name(input: ParserInput) -> NomResult<Vec<u8>> {
    let Some(rest) = input.strip_prefix(b"/") else {
        return Err(nom::Err::Error(NomError::from_error_kind(input, ErrorKind::Tag)));
    };
    let mut i = 0;
    while i < rest.len() {
        let c = rest[i];
        if c == b'#' || !is_regular(c) {
            break;
        }
        i += 1;
    }
    if rest.get(i) != Some(&b'#') {
        return Ok((&rest[i..], rest[..i].to_vec()));
    }
    let mut out = rest[..i].to_vec();
    loop {
        match rest.get(i) {
            Some(b'#') => match rest.get(i + 1..i + 3) {
                Some(&[high, low]) if high.is_ascii_hexdigit() && low.is_ascii_hexdigit() => {
                    out.push(hex_value(high) << 4 | hex_value(low));
                    i += 3;
                }
                _ => break,
            },
            Some(&c) if is_regular(c) => {
                out.push(c);
                i += 1;
            }
            _ => break,
        }
    }
    Ok((&rest[i..], out))
}

/// The value of a hexadecimal digit (one `is_ascii_hexdigit` accepts).
fn hex_value(c: u8) -> u8 {
    match c {
        b'0'..=b'9' => c - b'0',
        b'a'..=b'f' => c - b'a' + 10,
        _ => c - b'A' + 10,
    }
}

#[cfg(test)]
fn escape_sequence(input: ParserInput) -> NomResult<Option<u8>> {
    preceded(
        tag(&b"\\"[..]),
        alt((
            map(oct_char, Some),
            map(eol, |_| None),
            map(tag(&b"n"[..]), |_| Some(b'\n')),
            map(tag(&b"r"[..]), |_| Some(b'\r')),
            map(tag(&b"t"[..]), |_| Some(b'\t')),
            map(tag(&b"b"[..]), |_| Some(b'\x08')),
            map(tag(&b"f"[..]), |_| Some(b'\x0C')),
            map(take(1usize), |c: ParserInput| Some(c[0])),
        )),
    )
    .parse(input)
}

#[cfg(test)]
enum InnerLiteralString<'a> {
    Direct(ParserInput<'a>),
    Escape(Option<u8>),
    Eol,
    Nested(Vec<u8>),
}

#[cfg(test)]
impl InnerLiteralString<'_> {
    fn push(&self, output: &mut Vec<u8>) {
        match self {
            InnerLiteralString::Direct(s) => output.extend_from_slice(s),
            // PAVE: an unescaped end-of-line (CR, LF or CR LF) in a literal string is a
            // single LF (ISO 32000-1, 7.3.4.2).
            InnerLiteralString::Eol => output.push(b'\n'),
            InnerLiteralString::Escape(e) => output.extend(e),
            InnerLiteralString::Nested(n) => output.extend_from_slice(n),
        }
    }
}

#[cfg(test)]
fn inner_literal_string(depth: usize) -> impl Fn(ParserInput) -> NomResult<Vec<u8>> {
    move |input| {
        fold_many0(
            alt((
                map(take_while1(is_direct_literal_string), InnerLiteralString::Direct),
                map(escape_sequence, InnerLiteralString::Escape),
                map(eol, |_| InnerLiteralString::Eol),
                map(nested_literal_string(depth), InnerLiteralString::Nested),
            )),
            Vec::new,
            |mut out: Vec<u8>, value| {
                value.push(&mut out);
                out
            },
        )
        .parse(input)
    }
}

#[cfg(test)]
fn nested_literal_string(depth: usize) -> impl Fn(ParserInput) -> NomResult<Vec<u8>> {
    move |input| {
        if depth == 0 {
            map(verify(tag(&b"too deep"[..]), |_: &[u8]| false), |_| vec![]).parse(input)
        } else {
            map(
                delimited(tag(&b"("[..]), inner_literal_string(depth - 1), tag(&b")"[..])),
                |mut content| {
                    content.insert(0, b'(');
                    content.push(b')');
                    content
                },
            )
            .parse(input)
        }
    }
}

#[cfg(test)]
fn reference_literal_string(input: ParserInput) -> NomResult<Vec<u8>> {
    delimited(
        tag(&b"("[..]),
        inner_literal_string(crate::reader::MAX_BRACKET),
        tag(&b")"[..]),
    )
    .parse(input)
}

/// PAVE: direct byte-loop PDF literal string parser (ISO 32000-1, 7.3.4.2), fast-pathing
/// simple unescaped strings with a single slice copy and matching `reference_literal_string`
/// identically for escapes, octal overflows, EOL normalization, and nested parentheses.
fn literal_string(input: ParserInput) -> NomResult<Vec<u8>> {
    literal_string_to(input, crate::reader::MAX_BRACKET)
}

/// [`literal_string`] with parentheses nested up to `max_depth`.
fn literal_string_to(input: ParserInput, max_depth: usize) -> NomResult<Vec<u8>> {
    let Some(bytes) = input.strip_prefix(b"(") else {
        return Err(nom::Err::Error(NomError::from_error_kind(input, ErrorKind::Tag)));
    };
    let mut i = 0;
    while i < bytes.len() && is_direct_literal_string(bytes[i]) {
        i += 1;
    }
    if bytes.get(i) == Some(&b')') {
        return Ok((&bytes[i + 1..], bytes[..i].to_vec()));
    }
    let mut out = Vec::with_capacity(i + 16);
    out.extend_from_slice(&bytes[..i]);
    let mut depth = 0usize;
    while i < bytes.len() {
        let b = bytes[i];
        if is_direct_literal_string(b) {
            let start = i;
            i += 1;
            while i < bytes.len() && is_direct_literal_string(bytes[i]) {
                i += 1;
            }
            out.extend_from_slice(&bytes[start..i]);
            continue;
        }
        match b {
            b')' => {
                if depth == 0 {
                    return Ok((&bytes[i + 1..], out));
                }
                depth -= 1;
                out.push(b')');
                i += 1;
            }
            b'(' => {
                if depth >= max_depth {
                    return Err(nom::Err::Error(NomError::from_error_kind(&bytes[i..], ErrorKind::Tag)));
                }
                depth += 1;
                out.push(b'(');
                i += 1;
            }
            b'\r' => {
                out.push(b'\n');
                i += if bytes.get(i + 1) == Some(&b'\n') { 2 } else { 1 };
            }
            b'\n' => {
                out.push(b'\n');
                i += 1;
            }
            b'\\' => {
                i += 1;
                let Some(&next) = bytes.get(i) else {
                    return Err(nom::Err::Error(NomError::from_error_kind(&bytes[i..], ErrorKind::Tag)));
                };
                match next {
                    b'0'..=b'7' => {
                        let mut val = (next - b'0') as u16;
                        i += 1;
                        for _ in 0..2 {
                            if let Some(&d @ b'0'..=b'7') = bytes.get(i) {
                                val = (val << 3) | (d - b'0') as u16;
                                i += 1;
                            } else {
                                break;
                            }
                        }
                        out.push(val as u8);
                    }
                    b'\r' => {
                        i += if bytes.get(i + 1) == Some(&b'\n') { 2 } else { 1 };
                    }
                    b'\n' => {
                        i += 1;
                    }
                    b'n' => { out.push(b'\n'); i += 1; }
                    b'r' => { out.push(b'\r'); i += 1; }
                    b't' => { out.push(b'\t'); i += 1; }
                    b'b' => { out.push(b'\x08'); i += 1; }
                    b'f' => { out.push(b'\x0C'); i += 1; }
                    c => { out.push(c); i += 1; }
                }
            }
            _ => unreachable!(),
        }
    }
    Err(nom::Err::Error(NomError::from_error_kind(&bytes[i..], ErrorKind::Tag)))
}

// (Read by `hexadecimal_string` now; the parser as it was, in the tests, uses it.)
#[cfg(test)]
#[inline]
fn hex_digit(input: ParserInput) -> NomResult<u8> {
    map_opt(take(1usize), |c: ParserInput| {
        str::from_utf8(c).ok().and_then(|c| u8::from_str_radix(c, 16).ok())
    })
    .parse(input)
}

/// PAVE: a hexadecimal string read byte by byte (as `fold_many0` of white space and a
/// hexadecimal digit, then white space and `>`, read it).
fn hexadecimal_string(input: ParserInput) -> NomResult<Object> {
    let Some(mut rest) = input.strip_prefix(b"<") else {
        return Err(nom::Err::Error(NomError::from_error_kind(input, ErrorKind::Tag)));
    };
    let (mut out, mut second) = (Vec::new(), false);
    loop {
        let blank = rest.iter().take_while(|&&c| is_whitespace(c)).count();
        match rest.get(blank) {
            Some(&c) if c.is_ascii_hexdigit() => {
                if second { *out.last_mut().unwrap() |= hex_value(c); } else { out.push(hex_value(c) << 4); }
                second = !second;
                rest = &rest[blank + 1..];
            }
            _ => {
                rest = &rest[blank..];
                break;
            }
        }
    }
    match rest.strip_prefix(b">") {
        Some(rest) => Ok((rest, Object::String(out, StringFormat::Hexadecimal))),
        None => Err(nom::Err::Error(NomError::from_error_kind(rest, ErrorKind::Tag))),
    }
}

fn boolean(input: ParserInput) -> NomResult<Object> {
    alt((
        map(tag(&b"true"[..]), |_| Object::Boolean(true)),
        map(tag(&b"false"[..]), |_| Object::Boolean(false)),
    ))
    .parse(input)
}

fn null(input: ParserInput) -> NomResult<Object> {
    map(tag(&b"null"[..]), |_| Object::Null).parse(input)
}

fn array_with(
    input: ParserInput,
    depth: usize,
    custom_real: Option<RealParser>,
    shrink: bool,
) -> NomResult<Vec<Object>> {
    let Some(rest) = input.strip_prefix(b"[") else {
        return Err(nom::Err::Error(NomError::from_error_kind(input, ErrorKind::Tag)));
    };
    let mut rest = skip_space_bytes(rest);
    let mut items = Vec::new();
    let mut counted = 0;
    loop {
        if let Some(after) = rest.strip_prefix(b"]") {
            if !count_values(items.len() - counted, shrink) {
                return Err(nom::Err::Failure(NomError::from_error_kind(rest, ErrorKind::TooLarge)));
            }
            if shrink && items.capacity().saturating_sub(items.len()) >= 4 {
                items.shrink_to_fit();
            }
            return Ok((after, items));
        }
        match _direct_object_with(rest, depth, custom_real, shrink) {
            Ok((next, obj)) => {
                if next.len() == rest.len() {
                    return Err(nom::Err::Error(NomError::from_error_kind(rest, ErrorKind::Many0)));
                }
                items.push(obj);
                rest = next;
                if items.len() - counted == 1024 {
                    if !count_values(1024, shrink) {
                        return Err(nom::Err::Failure(NomError::from_error_kind(rest, ErrorKind::TooLarge)));
                    }
                    counted = items.len();
                }
            }
            Err(nom::Err::Error(_)) => {
                return Err(nom::Err::Error(NomError::from_error_kind(rest, ErrorKind::Tag)));
            }
            Err(e) => return Err(e),
        }
    }
}

/// PAVE: counts values of an object, or of an operation in a content stream (these are not
/// shrunk). `false` if there are too many.
#[inline]
fn count_values(count: usize, of_object: bool) -> bool {
    if of_object { limits::values(count) } else { limits::operation_values(count) }
}

pub(crate) fn dictionary(input: ParserInput) -> NomResult<Dictionary> {
    dictionary_with(input, crate::reader::MAX_NESTING_DEPTH, real_parser(), true)
}

fn dictionary_with(
    input: ParserInput,
    depth: usize,
    custom_real: Option<RealParser>,
    shrink: bool,
) -> NomResult<Dictionary> {
    let Some(rest) = input.strip_prefix(b"<<") else {
        return Err(nom::Err::Error(NomError::from_error_kind(input, ErrorKind::Tag)));
    };
    let rest = skip_space_bytes(rest);
    let (rest, dict) = inner_dictionary_with(rest, depth, custom_real, shrink, 0)?;
    match rest.strip_prefix(b">>") {
        Some(after) => Ok((after, dict)),
        None => Err(nom::Err::Error(NomError::from_error_kind(rest, ErrorKind::Tag))),
    }
}

fn inner_dictionary_with(
    rest: ParserInput,
    depth: usize,
    custom_real: Option<RealParser>,
    shrink: bool,
    initial_capacity: usize,
) -> NomResult<Dictionary> {
    let mut dict = if initial_capacity > 0 {
        Dictionary::with_capacity(initial_capacity)
    } else {
        Dictionary::new()
    };
    let (rest, ()) = inner_dictionary_into_with(rest, depth, custom_real, shrink, &mut dict)?;
    Ok((rest, dict))
}

/// PAVE: parses dictionary key-value pairs directly into an existing `Dictionary`
/// (reusing its backing table across streaming inline-image operations).
fn inner_dictionary_into_with<'a>(
    mut rest: ParserInput<'a>,
    depth: usize,
    custom_real: Option<RealParser>,
    shrink: bool,
    dict: &mut Dictionary,
) -> NomResult<'a, ()> {
    loop {
        if rest.first() != Some(&b'/') {
            break;
        }
        let Ok((after_key, key)) = name(rest) else {
            break;
        };
        let after_sp = skip_space_bytes(after_key);
        match _direct_object_with(after_sp, depth, custom_real, shrink) {
            Ok((next, value)) => {
                dict.set(key, value);
                rest = next;
                if !count_values(1, shrink) {
                    return Err(nom::Err::Failure(NomError::from_error_kind(rest, ErrorKind::TooLarge)));
                }
            }
            Err(nom::Err::Error(_)) => break,
            Err(e) => return Err(e),
        }
    }
    if shrink && dict.capacity().saturating_sub(dict.len()) >= 4 {
        dict.shrink_to_fit();
    }
    Ok((rest, ()))
}

pub(crate) fn dict_dup(input: ParserInput) -> NomResult<Dictionary> {
    delimited(
        (
            digit1,
            space1,
            tag(&b"dict"[..]),
            space1,
            tag(&b"dup"[..]),
            space1,
            tag(&b"begin"[..]),
            multispace1,
        ),
        fold_many0(
            terminated(
                pair(
                    terminated(name, space),
                    _direct_object(crate::reader::MAX_NESTING_DEPTH),
                ),
                pair(tag(&b"def"[..]), multispace1),
            ),
            Dictionary::new,
            |mut dict, (key, value)| {
                dict.set(key, value);
                dict
            },
        ),
        tag(&b"end"[..]),
    )
    .parse(input)
}

/// Recover the sole EOL-framed `endstream` immediately followed by `endobj`.
/// The caller must pass only bytes up to the current indirect-object boundary
/// so the scan cannot cross into a neighboring object.
fn recover_stream_length(input: ParserInput) -> Option<(ParserInput, ParserInput)> {
    const ENDSTREAM: &[u8] = b"endstream";
    let mut recovered = None;

    for (position, candidate) in input.windows(ENDSTREAM.len()).enumerate() {
        if candidate != ENDSTREAM {
            continue;
        }

        let data_end = if input[..position].ends_with(b"\r\n") {
            position - 2
        } else if input[..position].ends_with(b"\n") || input[..position].ends_with(b"\r") {
            position - 1
        } else {
            continue;
        };
        let after_endstream = &input[position + ENDSTREAM.len()..];
        let Ok((after_endobj, _)) = preceded(space, tag(&b"endobj"[..])).parse(after_endstream) else {
            continue;
        };
        if after_endobj.first().is_some_and(|&byte| !is_whitespace(byte)) {
            continue;
        }
        if recovered.is_some() {
            return None;
        }
        recovered = Some((after_endstream, &input[..data_end]));
    }

    recovered
}

/// PAVE: matches the `stream` keyword and EOL after a dictionary without moving the
/// dictionary unless a stream actually follows.
#[inline]
fn stream_keyword_eol(after_dict: ParserInput) -> Option<(ParserInput, bool)> {
    let after_sp = skip_space_bytes(after_dict);
    let after_kw = after_sp.strip_prefix(b"stream")?;
    let mut j = 0;
    while j < after_kw.len() && matches!(after_kw[j], b' ' | b'\t') {
        j += 1;
    }
    let after_hsp = &after_kw[j..];
    if let Some(rest) = after_hsp.strip_prefix(b"\r\n") {
        Some((rest, false))
    } else if let Some(rest) = after_hsp.strip_prefix(b"\n") {
        Some((rest, false))
    } else if let Some(rest) = after_hsp.strip_prefix(b"\r") {
        Some((rest, true))
    } else {
        None
    }
}

/// PAVE: parses the stream body after its dictionary (`<<...>>`) and `stream` EOL have
/// already been parsed, avoiding double-parsing every non-stream dictionary in `object()`.
#[allow(clippy::too_many_arguments)]
fn stream_from_dict<'a>(
    i: ParserInput<'a>,
    lone_cr: bool,
    dict: Dictionary,
    start_len: usize,
    reader: &Reader,
    already_seen: &mut HashSet<ObjectId>,
    recover_length: bool,
    recovery_bound: Option<usize>,
) -> NomResult<'a, Object> {
    let flag = |object: Object| match object {
        Object::Stream(mut stream) => {
            stream.lone_cr_eol = lone_cr;
            Object::Stream(stream)
        }
        other => other,
    };

    if let Ok(length) = dict.get(b"Length").and_then(|value| {
        if let Ok(id) = value.as_reference() {
            reader.get_object(id, already_seen).and_then(|value| value.as_i64())
        } else {
            value.as_i64()
        }
    }) {
        if length < 0 {
            // artificial error kind is created to allow descriptive nom errors
            return Err(nom::Err::Failure(NomError::from_error_kind(i, ErrorKind::LengthValue)));
        }
        let Ok(length) = usize::try_from(length) else {
            return Err(nom::Err::Failure(NomError::from_error_kind(i, ErrorKind::LengthValue)));
        };
        let end_marker = |rest| {
            if reader.strict {
                map(pair(opt(eol), tag(&b"endstream"[..])), |_| ()).parse(rest)
            } else {
                // PAVE: accept horizontal white space between the end of stream data and
                // `endstream` in lenient mode (some producers emit a space instead of EOL).
                map((space0, opt(eol), space0, tag(&b"endstream"[..])), |_| ()).parse(rest)
            }
        };
        return match terminated(take(length), end_marker).parse(i) {
            Ok((remaining, data)) => Ok((remaining, flag(Object::from(Stream::new(dict, data.to_vec()))))),
            Err(_) if recover_length && !reader.strict => {
                // The scan must not cross into a neighbouring indirect object,
                // so it stops at the xref-derived bound; parsing itself stays
                // unbounded. The bound arrived here as `input.len() - end`, and
                // `i` starts `input.len() - i.len()` bytes later, so the scan
                // covers exactly the first `i.len() - bound` bytes of `i`.
                let scan_end = recovery_bound.map_or(i.len(), |bound| i.len().saturating_sub(bound));
                let Some((remaining, data)) = recover_stream_length(&i[..scan_end]) else {
                    return Err(nom::Err::Failure(NomError::from_error_kind(i, ErrorKind::LengthValue)));
                };
                log::warn!(
                    "Stream Length is {length}, but the unambiguous object boundary gives {} bytes; using the recovered length.",
                    data.len()
                );
                let not_counted = data.get(length..);
                let mut stream = Stream::new(dict, data.to_vec());
                stream.wrong_length = !not_counted.is_some_and(|rest| rest.iter().all(|&b| is_whitespace(b)));
                Ok((remaining, flag(Object::from(stream))))
            }
            Err(_) => Err(nom::Err::Failure(NomError::from_error_kind(i, ErrorKind::LengthValue))),
        };
    }
    // Return position relative to the start of the stream dictionary.
    Ok((i, flag(Object::from(Stream::with_position(dict, start_len - i.len())))))
}

fn unsigned_int<I: FromStr>(input: ParserInput) -> NomResult<I> {
    map_res(digit1, |digits: ParserInput| {
        I::from_str(str::from_utf8(digits).unwrap())
    })
    .parse(input)
}

#[cfg(test)]
fn object_id(input: ParserInput) -> NomResult<ObjectId> {
    pair(terminated(unsigned_int, space), terminated(unsigned_int, space)).parse(input)
}

#[cfg(test)]
fn reference(input: ParserInput) -> NomResult<Object> {
    map(terminated(object_id, tag(&b"R"[..])), Object::Reference).parse(input)
}

fn skip_space_bytes(mut input: ParserInput) -> ParserInput {
    loop {
        let mut i = 0;
        while i < input.len() && is_whitespace(input[i]) {
            i += 1;
        }
        input = &input[i..];
        if input.first() == Some(&b'%') {
            let mut j = 1;
            while j < input.len() && input[j] != b'\r' && input[j] != b'\n' {
                j += 1;
            }
            if j < input.len() {
                if input[j] == b'\r' && input.get(j + 1) == Some(&b'\n') {
                    j += 2;
                } else {
                    j += 1;
                }
                input = &input[j..];
                continue;
            }
        }
        return input;
    }
}

/// Fast byte-level check for indirect references (`<u32> <u16> R`), avoiding nom combinator
/// overhead on every integer or real in PDF dictionaries and arrays.
#[inline]
fn try_reference(input: ParserInput) -> Option<(ParserInput, Object)> {
    let mut i = 0;
    while i < input.len() && input[i].is_ascii_digit() {
        i += 1;
    }
    if i == 0 || i > 10 {
        return None;
    }
    // Reference object number must be followed by whitespace/comment (not '.' or regular char).
    let after_num = &input[i..];
    if after_num.first().is_none_or(|&b| !is_whitespace(b) && b != b'%') {
        return None;
    }
    let after_sp1 = skip_space_bytes(after_num);
    let mut j = 0;
    while j < after_sp1.len() && after_sp1[j].is_ascii_digit() {
        j += 1;
    }
    if j == 0 || j > 5 {
        return None;
    }
    let after_gen = &after_sp1[j..];
    if after_gen.first().is_none_or(|&b| !is_whitespace(b) && b != b'%') {
        return None;
    }
    let after_sp2 = skip_space_bytes(after_gen);
    let rest = after_sp2.strip_prefix(b"R")?;
    let mut num: u64 = 0;
    for &b in &input[..i] {
        num = num * 10 + (b - b'0') as u64;
    }
    let num = u32::try_from(num).ok()?;
    let mut gen_num: u32 = 0;
    for &b in &after_sp1[..j] {
        gen_num = gen_num * 10 + (b - b'0') as u32;
    }
    let gen_num = u16::try_from(gen_num).ok()?;
    Some((rest, Object::Reference((num, gen_num))))
}

/// A direct object. PAVE: only the kinds of object that can begin with its first byte are
/// tried, in the order they all were (null, boolean, reference, real, integer, name, literal
/// string, hexadecimal string, array, dictionary): the same object or error, without the
/// attempts that fail on the first byte.
fn _direct_objects_with(
    input: ParserInput,
    depth: usize,
    custom_real: Option<RealParser>,
    shrink: bool,
) -> NomResult<Object> {
    match input.first() {
        Some(b'n') => null(input),
        Some(b't' | b'f') => boolean(input),
        Some(b'0'..=b'9') => match try_reference(input) {
            Some(found) => Ok(found),
            None => number_with(input, custom_real),
        },
        Some(b'+' | b'-' | b'.') => number_with(input, custom_real),
        Some(b'/') => name(input).map(|(r, n)| (r, Object::Name(n))),
        Some(b'(') => literal_string(input).map(|(r, s)| (r, Object::string_literal(s))),
        Some(b'<') => {
            if input.get(1) == Some(&b'<') {
                dictionary_with(input, depth, custom_real, shrink)
                    .map(|(r, d)| (r, Object::Dictionary(d)))
            } else {
                hexadecimal_string(input)
            }
        }
        Some(b'[') => array_with(input, depth, custom_real, shrink).map(|(r, a)| (r, Object::Array(a))),
        _ => Err(nom::Err::Error(NomError::from_error_kind(input, ErrorKind::Alt))),
    }
}

fn _direct_objects(depth: usize) -> impl Fn(ParserInput) -> NomResult<Object> {
    move |input| _direct_objects_with(input, depth, real_parser(), true)
}

fn _direct_object_with(
    input: ParserInput,
    depth: usize,
    custom_real: Option<RealParser>,
    shrink: bool,
) -> NomResult<Object> {
    if depth == 0 {
        return Err(nom::Err::Failure(NomError::from_error_kind(input, ErrorKind::TooLarge)));
    }
    let (rest, obj) = _direct_objects_with(input, depth - 1, custom_real, shrink)?;
    Ok((skip_space_bytes(rest), obj))
}

/// PAVE: a real, or else an integer (`alt((real, integer))`), read in a single byte pass:
/// accumulates both integer values (<= 18 digits) and exact IEEE-754 decimals (<= 15
/// significant digits and <= 15 fractional digits, when `custom_real` is `None`) inline
/// without rescanning the input bytes.
#[inline]
fn number_with(input: ParserInput, custom_real: Option<RealParser>) -> NomResult<Object> {
    const POW10: [f64; 16] = [
        1.0, 1e1, 1e2, 1e3, 1e4, 1e5, 1e6, 1e7, 1e8, 1e9, 1e10, 1e11, 1e12, 1e13, 1e14, 1e15,
    ];
    let first = input.first().copied();
    let neg = first == Some(b'-');
    let sign = usize::from(matches!(first, Some(b'+' | b'-')));
    let mut end = sign;
    let mut int_val: u64 = 0;
    let mut sig_digits: usize = 0;
    while end < input.len() {
        let b = input[end];
        if !b.is_ascii_digit() {
            break;
        }
        let d = (b - b'0') as u64;
        if int_val != 0 || d != 0 {
            sig_digits += 1;
            if sig_digits <= 18 {
                int_val = int_val * 10 + d;
            }
        }
        end += 1;
    }
    let whole = end - sign;
    if input.get(end) == Some(&b'.') {
        let mut frac_end = end + 1;
        if custom_real.is_some() {
            while frac_end < input.len() && input[frac_end].is_ascii_digit() {
                frac_end += 1;
            }
            let fraction = frac_end - (end + 1);
            if whole > 0 || fraction > 0 {
                return Ok((
                    &input[frac_end..],
                    Object::Real(parse_real_with(&input[..frac_end], custom_real)),
                ));
            }
        } else {
            let mut mantissa = int_val;
            let mut digits = sig_digits;
            let mut simple = digits <= 15;
            while frac_end < input.len() {
                let b = input[frac_end];
                if !b.is_ascii_digit() {
                    break;
                }
                if simple {
                    let d = (b - b'0') as u64;
                    if mantissa != 0 || d != 0 {
                        digits += 1;
                        if digits > 15 {
                            simple = false;
                        } else {
                            mantissa = mantissa * 10 + d;
                        }
                    }
                }
                frac_end += 1;
            }
            let fraction = frac_end - (end + 1);
            if whole > 0 || fraction > 0 {
                let val = if simple && fraction <= 15 {
                    let v = if mantissa == 0 {
                        0.0
                    } else if fraction == 0 {
                        mantissa as f64
                    } else {
                        (mantissa as f64) / POW10[fraction]
                    };
                    if neg { -v } else { v }
                } else {
                    str::from_utf8(&input[..frac_end])
                        .ok()
                        .and_then(|s| s.parse::<f64>().ok())
                        .unwrap_or(0.0)
                };
                return Ok((&input[frac_end..], Object::Real(val)));
            }
        }
    }
    if whole > 0 {
        if sig_digits <= 18 {
            let v = int_val as i64;
            return Ok((&input[end..], Object::Integer(if neg { -v } else { v })));
        }
        if let Ok(integer) = i64::from_str(str::from_utf8(&input[..end]).unwrap()) {
            return Ok((&input[end..], Object::Integer(integer)));
        }
    }
    Err(nom::Err::Error(NomError::from_error_kind(input, ErrorKind::Digit)))
}

fn _direct_object(depth: usize) -> impl Fn(ParserInput) -> NomResult<Object> {
    move |input| {
        if depth == 0 {
            return Err(nom::Err::Failure(NomError::from_error_kind(input, ErrorKind::TooLarge)));
        }
        terminated(_direct_objects(depth - 1), space).parse(input)
    }
}

pub(crate) fn direct_object_with_real(
    input: ParserInput,
    custom_real: Option<RealParser>,
) -> Option<Object> {
    direct_object_and_length(input, custom_real).0
}

/// PAVE: a direct object, and how many bytes were read, also if there is none.
pub(crate) fn direct_object_and_length(
    input: ParserInput, custom_real: Option<RealParser>,
) -> (Option<Object>, usize) {
    let read = _direct_object_with(input, crate::reader::MAX_NESTING_DEPTH, custom_real, true);
    let length = input.len() - rest_of(&read).len();
    (strip_nom(read), length)
}

/// PAVE: what a parser has not read, or where it gave up.
fn rest_of<'a, O>(read: &NomResult<'a, O>) -> ParserInput<'a> {
    match read {
        Ok((rest, _)) => rest,
        Err(nom::Err::Error(error) | nom::Err::Failure(error)) => error.input,
        Err(nom::Err::Incomplete(_)) => &[],
    }
}

#[allow(dead_code)]
pub fn direct_object(input: ParserInput) -> Option<Object> {
    direct_object_with_real(input, real_parser())
}

fn object<'a>(
    input: ParserInput<'a>, reader: &Reader, already_seen: &mut HashSet<ObjectId>, recover_stream_length: bool,
    recovery_bound: Option<usize>,
) -> NomResult<'a, Object> {
    let custom_real = real_parser();
    if input.starts_with(b"<<") {
        let (after_dict, dict) = dictionary_with(input, crate::reader::MAX_NESTING_DEPTH, custom_real, true)?;
        let (rest, obj) = match stream_keyword_eol(after_dict) {
            Some((body_start, lone_cr)) => stream_from_dict(
                body_start,
                lone_cr,
                dict,
                input.len(),
                reader,
                already_seen,
                recover_stream_length,
                recovery_bound,
            )?,
            // PAVE: `stream` without a line end after it is left to `damaged::object`.
            None if !reader.strict && skip_space_bytes(after_dict).starts_with(b"stream") => {
                return Err(nom::Err::Failure(NomError::from_error_kind(after_dict, ErrorKind::Tag)));
            }
            None => (after_dict, Object::Dictionary(dict)),
        };
        return Ok((skip_space_bytes(rest), obj));
    }
    let (rest, obj) = _direct_objects_with(input, crate::reader::MAX_NESTING_DEPTH, custom_real, true)?;
    Ok((skip_space_bytes(rest), obj))
}

/// PAVE: fast byte-level parser for `<u32> <u16> obj` indirect object headers.
#[inline]
pub(crate) fn parse_indirect_header(input: ParserInput) -> Option<(ParserInput, ObjectId)> {
    // Many offsets can lead to the same long comment.
    fn skip_space_bytes(input: ParserInput) -> ParserInput {
        let rest = crate::parser::skip_space_bytes(input);
        // A comment that does not end is not skipped, but was read.
        let unread = if rest.first() == Some(&b'%') { 0 } else { rest.len() };
        limits::read(input.len() - unread);
        rest
    }
    let rest = skip_space_bytes(input);
    let mut i = 0;
    let mut num: u64 = 0;
    while i < rest.len() && rest[i].is_ascii_digit() {
        num = num.checked_mul(10)?.checked_add((rest[i] - b'0') as u64)?;
        i += 1;
    }
    if i == 0 {
        return None;
    }
    let num = u32::try_from(num).ok()?;
    let after_num = &rest[i..];
    let after_sp1 = skip_space_bytes(after_num);
    if after_sp1.len() == after_num.len() {
        return None;
    }
    let mut j = 0;
    let mut gen_num: u32 = 0;
    while j < after_sp1.len() && after_sp1[j].is_ascii_digit() {
        gen_num = gen_num.checked_mul(10)?.checked_add((after_sp1[j] - b'0') as u32)?;
        j += 1;
    }
    if j == 0 {
        return None;
    }
    let gen_num = u16::try_from(gen_num).ok()?;
    let after_gen = &after_sp1[j..];
    let after_sp2 = skip_space_bytes(after_gen);
    if after_sp2.len() == after_gen.len() {
        return None;
    }
    let after_obj = after_sp2.strip_prefix(b"obj")?;
    Some((skip_space_bytes(after_obj), (num, gen_num)))
}

/// `recover`: in lenient mode, keep what can be read of an object that is damaged (PAVE).
pub fn indirect_object(
    input: ParserInput, offset: usize, expected_id: Option<ObjectId>, reader: &Reader,
    already_seen: &mut HashSet<ObjectId>, recovery_bound: Option<usize>, recover: bool,
) -> crate::Result<(ObjectId, Object)> {
    // Every downstream slice is a suffix of `input`, so express the absolute
    // end offset as the maximum length a suffix may have.
    let end = recovery_bound;
    let recovery_bound = recovery_bound.map(|end| input.len().saturating_sub(end));
    let parsed = _indirect_object(
        input.take_from(offset),
        offset,
        expected_id,
        reader,
        already_seen,
        true,
        recovery_bound,
    );
    let (id, mut object) = match parsed {
        Err(Error::IndirectObject { .. }) if recover && !reader.strict => {
            let end = end.unwrap_or(input.len()).max(offset);
            let (body, id) = parse_indirect_header(&input[offset..end]).ok_or(Error::IndirectObject { offset })?;
            limits::read(body.len());
            // Objects read for the `/Length` are not recovered in turn, so none is read twice.
            let mut seen = HashSet::from([id]);
            let (object, damage) = damaged::object(body, real_parser(), |dict| match dict.get(b"Length").ok()? {
                Object::Reference(id) => usize::try_from(reader.get_object(*id, &mut seen).ok()?.as_i64().ok()?).ok(),
                length => usize::try_from(length.as_i64().ok()?).ok(),
            });
            reader.note_damage(id, damage);
            return Ok((id, object));
        }
        other => other?,
    };

    offset_stream(&mut object, offset);

    Ok((id, object))
}

fn _indirect_object<'a>(
    input: ParserInput<'a>, offset: usize, expected_id: Option<ObjectId>, reader: &Reader,
    already_seen: &mut HashSet<ObjectId>, recover_stream_length: bool, recovery_bound: Option<usize>,
) -> crate::Result<(ObjectId, Object)> {
    let (i, object_id) = parse_indirect_header(input).ok_or(Error::IndirectObject { offset })?;
    if let Some(expected_id) = expected_id
        && object_id != expected_id
    {
        return Err(crate::error::Error::ObjectIdMismatch);
    }

    let object_offset = input.len() - i.len();
    // PAVE: ISO 32000-1 s7.3.10 — an empty indirect object (`n g obj endobj`) is treated as
    // `null` by conforming readers in lenient mode rather than dropping the object.
    if !reader.strict
        && let Some(after) = i.strip_prefix(b"endobj")
        && after.first().is_none_or(|&b| is_whitespace(b) || is_delimiter(b))
    {
        return Ok((object_id, Object::Null));
    }
    let inserted = already_seen.insert(object_id);
    let read = object(i, reader, already_seen, recover_stream_length, recovery_bound);
    let kept = limits::values(1) & limits::read(i.len() - rest_of(&read).len());
    let parsed = read.ok().filter(|_| kept).ok_or(Error::IndirectObject { offset });
    if inserted {
        already_seen.remove(&object_id);
    }
    let (_, mut object) = parsed?;

    offset_stream(&mut object, object_offset);

    Ok((object_id, object))
}

pub fn header(input: ParserInput, strict: bool) -> Option<String> {
    // Parse version digits (e.g. "1.7") separately from any trailing bytes
    // before the newline.  Some PDF generators (e.g. ImageMill) place binary
    // marker bytes on the header line which would fail UTF-8 validation.
    // In strict mode we reject such trailing bytes; in lenient mode we skip them.
    let (_, (version_raw, trailing)) = delimited(
        tag(&b"%PDF-"[..]),
        pair(
            take_while(|c: u8| c.is_ascii_digit() || c == b'.'),
            take_while(|c: u8| !b"\r\n".contains(&c)),
        ),
        pair(eol, many0_count(comment)),
    )
    .parse(input)
    .ok()?;

    if strict && !trailing.is_empty() {
        return None;
    }

    let version = str::from_utf8(version_raw).ok()?.to_string();
    Some(version)
}

pub fn binary_mark(input: ParserInput) -> Option<Vec<u8>> {
    strip_nom(
        map_res(
            delimited(
                tag(&b"%"[..]),
                take_while(|c: u8| !b"\r\n".contains(&c)),
                pair(eol, many0_count(comment)),
            ),
            |v: ParserInput| Ok::<Vec<u8>, ()>(v.to_vec()),
        )
        .parse(input),
    )
}

/// Decode CrossReferenceTable
fn xref(input: ParserInput, strict: bool) -> NomResult<Xref> {
    // ISO 32000-1 s7.5.4 requires every entry to be exactly 20 bytes, ending in one of the
    // 2-byte terminators SP CR, SP LF or CR LF. Many generators instead emit 19-byte entries
    // ending in a bare LF, which qpdf, pikepdf, PDFium and PDF.js all accept. Accept those
    // too when parsing leniently, but keep the conforming 2-byte forms first in the `alt` so
    // that a bare CR never matches the CR of a conforming CR LF and strands its LF.
    let xref_eol = move |i| {
        let conforming = alt((tag(&b" \r"[..]), tag(&b" \n"[..]), tag(&b"\r\n"[..])));
        if strict {
            map(conforming, |_| ()).parse(i)
        } else {
            map(alt((conforming, tag(&b"\n"[..]), tag(&b"\r"[..]))), |_| ()).parse(i)
        }
    };
    let xref_entry = pair(
        separated_pair(unsigned_int, tag(&b" "[..]), unsigned_int::<u32>),
        delimited(tag(&b" "[..]), map(one_of("nf"), |k| k == 'n'), xref_eol),
    );

    let xref_section = pair(
        // PAVE: `u64`, so that a 32-bit build reads the same tables as a 64-bit one.
        separated_pair(unsigned_int::<u64>, tag(&b" "[..]), unsigned_int::<u32>),
        preceded(pair(opt(tag(&b" "[..])), eol), many0(xref_entry)),
    );

    delimited(
        pair(tag(&b"xref"[..]), preceded(opt(tag(&b" "[..])), eol)),
        fold_many1(
            xref_section,
            || -> Xref { Xref::new(0, XrefType::CrossReferenceTable) },
            |mut xref, ((start, _count), entries)| {
                let mut skipped = 0usize;
                for (index, ((offset, generation), is_normal)) in entries.into_iter().enumerate() {
                    if is_normal && let Ok(generation) = generation.try_into() {
                        // `start` is read from the subsection header, so it is untrusted:
                        // `start + index` can overflow, and object numbers are u32, so a
                        // `start` above u32::MAX would truncate into a valid-looking number
                        // that silently displaces a legitimate entry. Skip whatever cannot
                        // be represented, as an out-of-range generation is skipped above.
                        match start.checked_add(index as u64).and_then(|id| u32::try_from(id).ok()) {
                            Some(id) => xref.insert(id, XrefEntry::Normal { offset, generation }),
                            None => skipped += 1,
                        }
                    }
                }
                if skipped > 0 {
                    log::warn!(
                        "cross-reference subsection starting at {start} has {skipped} entr{} with an object number beyond u32; skipping",
                        if skipped == 1 { "y" } else { "ies" }
                    );
                }
                xref
            },
        ),
        space,
    )
    .parse(input)
}

fn trailer(input: ParserInput) -> NomResult<Dictionary> {
    delimited(pair(tag(&b"trailer"[..]), space), dictionary, space).parse(input)
}

pub fn xref_and_trailer(input: ParserInput, reader: &Reader) -> crate::Result<(Xref, Dictionary)> {
    let xref_trailer = map(pair(|i| xref(i, reader.strict), trailer), |(mut xref, trailer)| {
        xref.size = trailer
            .get(b"Size")
            .and_then(Object::as_i64)
            .map_err(|_| error::ParseError::InvalidTrailer)? as u32;
        Ok((xref, trailer))
    });
    alt((
        xref_trailer,
        (|input| {
            _indirect_object(input, 0, None, reader, &mut HashSet::new(), false, None)
                .map(|(_, obj)| {
                    let res = match obj {
                        Object::Stream(stream) => decode_xref_stream_with_limit(*stream, reader.max_decompressed_size),
                        _ => Err(crate::error::ParseError::InvalidXref.into()),
                    };
                    (input, res)
                })
                .map_err(|_| {
                    // artificial error kind is created to allow descriptive nom errors
                    nom::Err::Error(NomError::from_error_kind(input, ErrorKind::Fail))
                })
        }),
    ))
    .parse(input)
    .map(|(_, o)| o)
    .map_err(|_| error::ParseError::InvalidTrailer)?
}

pub fn xref_start(input: ParserInput) -> Option<i64> {
    strip_nom(
        delimited(
            pair(tag(&b"startxref"[..]), preceded(opt(tag(&b" "[..])), eol)),
            trim_spaces(integer),
            (eol, tag(&b"%%EOF"[..]), space),
        )
        .parse(input),
    )
}

/// PAVE: lenient `startxref` parser (ISO 32000-1, 7.5.5) accepting any Table 1 white-space
/// (such as a single space in `startxref 8004\n%%EOF`) between `startxref`, the offset, and `%%EOF`.
pub fn xref_start_lenient(input: ParserInput) -> Option<i64> {
    let rest = input.strip_prefix(b"startxref")?;
    let mut i = 0;
    while i < rest.len() && is_whitespace(rest[i]) {
        i += 1;
    }
    if i == 0 {
        return None;
    }
    let (rest, offset) = integer(&rest[i..]).ok()?;
    let mut j = 0;
    while j < rest.len() && is_whitespace(rest[j]) {
        j += 1;
    }
    if j == 0 {
        return None;
    }
    rest[j..].strip_prefix(b"%%EOF")?;
    Some(offset)
}

fn trim_spaces<'a, O>(
    p: impl Parser<ParserInput<'a>, Output = O, Error = NomError<'a>>,
) -> impl Parser<ParserInput<'a>, Output = O, Error = NomError<'a>> {
    delimited(many0(tag(" ")), p, many0(tag(" ")))
}

// The following code create parser to parse content stream.

#[inline]
fn skip_content_space(input: ParserInput) -> ParserInput {
    let mut i = 0;
    while i < input.len() && CHAR_CLASS[input[i] as usize] & 4 != 0 {
        i += 1;
    }
    &input[i..]
}

fn content_space(input: ParserInput) -> NomResult<()> {
    Ok((skip_content_space(input), ()))
}

#[inline]
fn operator(input: ParserInput) -> NomResult<std::borrow::Cow<'static, str>> {
    let mut n = 0;
    while n < input.len() && (input[n].is_ascii_alphabetic() || matches!(input[n], b'*' | b'\'' | b'"')) {
        n += 1;
    }
    if n == 0 {
        return Err(nom::Err::Error(NomError::from_error_kind(input, ErrorKind::TakeWhile1)));
    }
    let op_bytes = &input[..n];
    let op = match op_bytes {
        b"m" => std::borrow::Cow::Borrowed("m"),
        b"l" => std::borrow::Cow::Borrowed("l"),
        b"c" => std::borrow::Cow::Borrowed("c"),
        b"v" => std::borrow::Cow::Borrowed("v"),
        b"y" => std::borrow::Cow::Borrowed("y"),
        b"h" => std::borrow::Cow::Borrowed("h"),
        b"re" => std::borrow::Cow::Borrowed("re"),
        b"S" => std::borrow::Cow::Borrowed("S"),
        b"s" => std::borrow::Cow::Borrowed("s"),
        b"f" => std::borrow::Cow::Borrowed("f"),
        b"F" => std::borrow::Cow::Borrowed("F"),
        b"f*" => std::borrow::Cow::Borrowed("f*"),
        b"B" => std::borrow::Cow::Borrowed("B"),
        b"B*" => std::borrow::Cow::Borrowed("B*"),
        b"b" => std::borrow::Cow::Borrowed("b"),
        b"b*" => std::borrow::Cow::Borrowed("b*"),
        b"n" => std::borrow::Cow::Borrowed("n"),
        b"W" => std::borrow::Cow::Borrowed("W"),
        b"W*" => std::borrow::Cow::Borrowed("W*"),
        b"q" => std::borrow::Cow::Borrowed("q"),
        b"Q" => std::borrow::Cow::Borrowed("Q"),
        b"cm" => std::borrow::Cow::Borrowed("cm"),
        b"w" => std::borrow::Cow::Borrowed("w"),
        b"J" => std::borrow::Cow::Borrowed("J"),
        b"j" => std::borrow::Cow::Borrowed("j"),
        b"M" => std::borrow::Cow::Borrowed("M"),
        b"d" => std::borrow::Cow::Borrowed("d"),
        b"ri" => std::borrow::Cow::Borrowed("ri"),
        b"i" => std::borrow::Cow::Borrowed("i"),
        b"gs" => std::borrow::Cow::Borrowed("gs"),
        b"BT" => std::borrow::Cow::Borrowed("BT"),
        b"ET" => std::borrow::Cow::Borrowed("ET"),
        b"Tc" => std::borrow::Cow::Borrowed("Tc"),
        b"Tw" => std::borrow::Cow::Borrowed("Tw"),
        b"Tz" => std::borrow::Cow::Borrowed("Tz"),
        b"TL" => std::borrow::Cow::Borrowed("TL"),
        b"Tf" => std::borrow::Cow::Borrowed("Tf"),
        b"Tr" => std::borrow::Cow::Borrowed("Tr"),
        b"Ts" => std::borrow::Cow::Borrowed("Ts"),
        b"Td" => std::borrow::Cow::Borrowed("Td"),
        b"TD" => std::borrow::Cow::Borrowed("TD"),
        b"Tm" => std::borrow::Cow::Borrowed("Tm"),
        b"T*" => std::borrow::Cow::Borrowed("T*"),
        b"Tj" => std::borrow::Cow::Borrowed("Tj"),
        b"TJ" => std::borrow::Cow::Borrowed("TJ"),
        b"'" => std::borrow::Cow::Borrowed("'"),
        b"\"" => std::borrow::Cow::Borrowed("\""),
        b"d0" => std::borrow::Cow::Borrowed("d0"),
        b"d1" => std::borrow::Cow::Borrowed("d1"),
        b"CS" => std::borrow::Cow::Borrowed("CS"),
        b"cs" => std::borrow::Cow::Borrowed("cs"),
        b"SC" => std::borrow::Cow::Borrowed("SC"),
        b"sc" => std::borrow::Cow::Borrowed("sc"),
        b"SCN" => std::borrow::Cow::Borrowed("SCN"),
        b"scn" => std::borrow::Cow::Borrowed("scn"),
        b"G" => std::borrow::Cow::Borrowed("G"),
        b"g" => std::borrow::Cow::Borrowed("g"),
        b"RG" => std::borrow::Cow::Borrowed("RG"),
        b"rg" => std::borrow::Cow::Borrowed("rg"),
        b"K" => std::borrow::Cow::Borrowed("K"),
        b"k" => std::borrow::Cow::Borrowed("k"),
        b"sh" => std::borrow::Cow::Borrowed("sh"),
        b"Do" => std::borrow::Cow::Borrowed("Do"),
        b"MP" => std::borrow::Cow::Borrowed("MP"),
        b"DP" => std::borrow::Cow::Borrowed("DP"),
        b"BMC" => std::borrow::Cow::Borrowed("BMC"),
        b"BDC" => std::borrow::Cow::Borrowed("BDC"),
        b"EMC" => std::borrow::Cow::Borrowed("EMC"),
        b"BX" => std::borrow::Cow::Borrowed("BX"),
        b"EX" => std::borrow::Cow::Borrowed("EX"),
        b"BI" => std::borrow::Cow::Borrowed("BI"),
        b"ID" => std::borrow::Cow::Borrowed("ID"),
        b"EI" => std::borrow::Cow::Borrowed("EI"),
        _ => std::borrow::Cow::Owned(str::from_utf8(op_bytes).unwrap().to_owned()),
    };
    Ok((&input[n..], op))
}

/// PAVE: an operand. Only the kinds of object that can begin with its first byte are tried,
/// in the order they all were (null, boolean, real, integer, name, literal string,
/// hexadecimal string, array, dictionary): the same object or error, without the attempts
/// that fail on the first byte.
#[inline]
fn operand_with(input: ParserInput, custom_real: Option<RealParser>) -> NomResult<Object> {
    let (input, object) = match input.first() {
        Some(b'0'..=b'9' | b'-' | b'+' | b'.') => number_with(input, custom_real),
        Some(b'/') => name(input).map(|(r, n)| (r, Object::Name(n))),
        Some(b'(') => literal_string(input).map(|(r, s)| (r, Object::string_literal(s))),
        Some(b'<') => {
            if input.get(1) == Some(&b'<') {
                dictionary_with(input, crate::reader::MAX_NESTING_DEPTH, custom_real, false)
                    .map(|(r, d)| (r, Object::Dictionary(d)))
            } else {
                hexadecimal_string(input)
            }
        }
        Some(b'[') => array_with(input, crate::reader::MAX_NESTING_DEPTH, custom_real, false)
            .map(|(r, a)| (r, Object::Array(a))),
        Some(b'n') => null(input),
        Some(b't' | b'f') => boolean(input),
        _ => Err(nom::Err::Error(NomError::from_error_kind(input, ErrorKind::Alt))),
    }?;
    Ok((skip_content_space(input), object))
}

/// An operation: comments, then an inline image or operands and an operator. PAVE: the
/// operands are gathered in `scratch` (kept from operation to operation) and moved into a
/// vector of their number, in place of a vector of room for four (`many0`) per operation.
fn operation<'a>(input: ParserInput<'a>, scratch: &mut Vec<Object>, custom_real: Option<RealParser>) -> NomResult<'a, Operation> {
    scratch.clear();
    let (rest, operator) = operation_into_with(input, scratch, custom_real, None)?;
    Ok((rest, Operation { operator, operands: scratch.drain(..).collect() }))
}

/// PAVE: `operation`, its operands pushed onto `operands` (on an error, those read stay
/// there). When `reusable_stream` is supplied, inline images reuse that `Box<Stream>` and
/// its inner `Dictionary` / `Vec<u8>` buffers instead of allocating per `BI` operation.
fn operation_into_with<'a>(
    mut input: ParserInput<'a>,
    operands: &mut Vec<Object>,
    custom_real: Option<RealParser>,
    reusable_stream: Option<&mut Option<Box<Stream>>>,
) -> NomResult<'a, std::borrow::Cow<'static, str>> {
    limits::begin_operation();
    let start = operands.len();
    // A comment consumes its end-of-line marker, so also skip any
    // white space that follows it (e.g. an indented next line).
    while input.first() == Some(&b'%') {
        let (next, ()) = content_comment(input)?;
        input = skip_content_space(next);
    }
    if input.starts_with(b"BI") {
        match inline_image_single_with(input, custom_real, reusable_stream) {
            Ok((input, (image, operator))) => {
                operands.push(image);
                return Ok((input, operator));
            }
            Err(nom::Err::Error(_)) => {}
            Err(e) => return Err(e),
        }
    }
    let mut rest = input;
    loop {
        let Some(&first) = rest.first() else { break };
        if operands.len() - start > limits::OPERATION_VALUES {
            return Err(nom::Err::Failure(NomError::from_error_kind(rest, ErrorKind::TooLarge)));
        }
        match first {
            b'0'..=b'9' | b'-' | b'+' | b'.' => match number_with(rest, custom_real) {
                Ok((next, object)) => {
                    operands.push(object);
                    rest = skip_content_space(next);
                }
                Err(nom::Err::Error(_)) => break,
                Err(e) => return Err(e),
            },
            b'/' | b'(' | b'<' | b'[' => match operand_with(rest, custom_real) {
                Ok((next, object)) => {
                    if next.len() == rest.len() {
                        return Err(nom::Err::Error(NomError::from_error_kind(rest, ErrorKind::Many0)));
                    }
                    operands.push(object);
                    rest = next;
                }
                Err(nom::Err::Error(_)) => break,
                Err(e) => return Err(e),
            },
            b'n' if rest.starts_with(b"null") => match operand_with(rest, custom_real) {
                Ok((next, object)) => {
                    operands.push(object);
                    rest = next;
                }
                Err(nom::Err::Error(_)) => break,
                Err(e) => return Err(e),
            },
            b't' if rest.starts_with(b"true") => match operand_with(rest, custom_real) {
                Ok((next, object)) => {
                    operands.push(object);
                    rest = next;
                }
                Err(nom::Err::Error(_)) => break,
                Err(e) => return Err(e),
            },
            b'f' if rest.starts_with(b"false") => match operand_with(rest, custom_real) {
                Ok((next, object)) => {
                    operands.push(object);
                    rest = next;
                }
                Err(nom::Err::Error(_)) => break,
                Err(e) => return Err(e),
            },
            _ => break,
        }
    }
    let (rest, operator) = operator(rest)?;
    Ok((skip_content_space(rest), operator))
}

/// PAVE: `operations`, into `flat` (each operation's operands moved into its lists).
fn operations_into_with<'a>(
    mut input: ParserInput<'a>,
    flat: &mut Operations,
    custom_real: Option<RealParser>,
) -> NomResult<'a, ()> {
    loop {
        // A new list once the last is at its size and almost full (an operation with more
        // operands than are left grows it once).
        let last = flat.chunks.last().expect("a list");
        if last.capacity() >= Operations::CHUNK && last.capacity() - last.len() < 64 {
            flat.chunks.push(Vec::with_capacity(Operations::CHUNK));
        }
        let list = flat.chunks.len() - 1;
        let operands = &mut flat.chunks[list];
        let start = operands.len();
        match operation_into_with(input, operands, custom_real, None) {
            Ok((rest, operator)) => {
                if rest.len() == input.len() {
                    return Err(nom::Err::Error(NomError::from_error_kind(input, ErrorKind::Many0)));
                }
                let end = operands.len();
                flat.operators.push((operator, list as u32, end as u32));
                input = rest;
            }
            Err(nom::Err::Error(_)) => {
                operands.truncate(start);
                return Ok((input, ()));
            }
            Err(e) => return Err(e),
        }
    }
}

/// PAVE: `many0(operation)`, with `rests` given the length of the content after each
/// operation.
fn operations<'a>(mut input: ParserInput<'a>, mut rests: Option<&mut Vec<usize>>) -> NomResult<'a, Vec<Operation>> {
    let custom_real = real_parser();
    let (mut operations, mut scratch) = (Vec::new(), Vec::new());
    loop {
        match operation(input, &mut scratch, custom_real) {
            Ok((rest, op)) => {
                if rest.len() == input.len() {
                    return Err(nom::Err::Error(NomError::from_error_kind(input, ErrorKind::Many0)));
                }
                operations.push(op);
                if let Some(rests) = rests.as_deref_mut() { rests.push(rest.len()); }
                input = rest;
            }
            Err(nom::Err::Error(_)) => return Ok((input, operations)),
            Err(e) => return Err(e),
        }
    }
}

#[cfg(test)]
fn inline_image(input: ParserInput) -> NomResult<(Vec<Object>, std::borrow::Cow<'static, str>)> {
    let (rest, (obj, op)) = inline_image_single_with(input, real_parser(), None)?;
    Ok((rest, (vec![obj], op)))
}

fn inline_image_single_with<'a>(
    input: ParserInput<'a>,
    custom_real: Option<RealParser>,
    reusable_stream: Option<&mut Option<Box<Stream>>>,
) -> NomResult<'a, (Object, std::borrow::Cow<'static, str>)> {
    let Some(rest) = input.strip_prefix(b"BI") else {
        return Err(nom::Err::Error(NomError::from_error_kind(input, ErrorKind::Tag)));
    };
    let rest = skip_content_space(rest);
    match inline_image_impl_with(rest, custom_real, reusable_stream) {
        Ok(res) => Ok(res),
        Err(nom::Err::Error(e)) => Err(nom::Err::Failure(e)),
        Err(e) => Err(e),
    }
}

/// PAVE: returns the explicit end-of-data byte sequence for self-delimiting inline-image
/// filters (`ISO 32000-1`, 7.4.2, 7.4.3 & 7.4.8) so `EI` immediately following EOD without
/// intervening white space is still recognized.
#[inline]
fn inline_image_filter_eod(filter: Option<&[u8]>) -> Option<&'static [u8]> {
    match filter {
        Some(b"DCTDecode" | b"DCT") => Some(b"\xFF\xD9"),
        Some(b"ASCII85Decode" | b"A85") => Some(b"~>"),
        Some(b"ASCIIHexDecode" | b"AHx") => Some(b">"),
        _ => None,
    }
}

/// PAVE: scans inline image bytes for `EI` bounded by SP/LF/CR (or immediately preceded by an
/// explicit filter EOD marker such as JPEG EOI `0xFF 0xD9`, ASCII85 `~>`, or ASCIIHex `>`)
/// using an 8-byte SWAR search for `b'E'` so filtered inline images skip non-matching bytes
/// 8 at a time. Returns `(data_end, after_ei)`.
#[inline]
fn find_inline_image_ei(bytes: &[u8], filter: Option<&[u8]>) -> Option<(usize, usize)> {
    let eod = inline_image_filter_eod(filter);
    let min_len = if eod.is_some() { 3 } else { 4 };
    if bytes.len() < min_len {
        return None;
    }
    const E_BROADCAST: u64 = 0x4545_4545_4545_4545;
    const LO_BITS: u64 = 0x0101_0101_0101_0101;
    const HI_BITS: u64 = 0x8080_8080_8080_8080;
    let swar_limit = bytes.len().saturating_sub(2);
    let mut i = 1usize;
    while i + 8 <= swar_limit {
        let word = u64::from_le_bytes(bytes[i..i + 8].try_into().unwrap());
        let xor = word ^ E_BROADCAST;
        let mut mask = xor.wrapping_sub(LO_BITS) & !xor & HI_BITS;
        while mask != 0 {
            let pos = i + (mask.trailing_zeros() as usize >> 3);
            if bytes[pos + 1] == b'I' {
                if matches!(bytes[pos - 1], b' ' | b'\n' | b'\r')
                    && matches!(bytes[pos + 2], b' ' | b'\n' | b'\r')
                {
                    return Some((pos - 1, pos + 2));
                }
                if let Some(marker) = eod
                    && pos >= marker.len()
                    && &bytes[pos - marker.len()..pos] == marker
                    && (is_whitespace(bytes[pos + 2]) || is_delimiter(bytes[pos + 2]))
                {
                    return Some((pos, pos + 2));
                }
            }
            mask &= mask - 1;
        }
        i += 8;
    }
    let tail_limit = if eod.is_some() {
        bytes.len().saturating_sub(1)
    } else {
        swar_limit
    };
    while i < tail_limit {
        if bytes[i] == b'E' && bytes[i + 1] == b'I' {
            if matches!(bytes[i - 1], b' ' | b'\n' | b'\r')
                && bytes.get(i + 2).is_some_and(|&b| matches!(b, b' ' | b'\n' | b'\r'))
            {
                return Some((i - 1, i + 2));
            }
            if let Some(marker) = eod
                && i >= marker.len()
                && &bytes[i - marker.len()..i] == marker
                && bytes.get(i + 2).is_none_or(|&b| is_whitespace(b) || is_delimiter(b))
            {
                return Some((i, i + 2));
            }
        }
        i += 1;
    }
    None
}

fn inline_image_impl_with<'a>(
    input: ParserInput<'a>,
    custom_real: Option<RealParser>,
    reusable_stream: Option<&mut Option<Box<Stream>>>,
) -> NomResult<'a, (Object, std::borrow::Cow<'static, str>)> {
    let mut stream = reusable_stream
        .and_then(Option::take)
        .unwrap_or_else(|| Box::new(Stream::new(Dictionary::with_capacity(6), Vec::new())));
    stream.dict.clear();
    stream.content.clear();
    stream.allows_compression = true;
    stream.start_position = None;
    stream.lone_cr_eol = false;
    stream.inline_rest = None;
    let (input, ()) =
        inner_dictionary_into_with(input, crate::reader::MAX_NESTING_DEPTH, custom_real, false, &mut stream.dict)?;
    // PAVE: ID is followed by a single white-space character; the image data may itself
    // start with bytes that look like white space (e.g. pixel values 0x20).
    let Some(input) = input.strip_prefix(b"ID") else {
        return Err(nom::Err::Error(NomError::from_error_kind(input, ErrorKind::Tag)));
    };
    let rest = input.len();
    let input = match input.first() {
        Some(b' ' | b'\t' | b'\n' | b'\r' | b'\x0c' | b'\0') => &input[1..],
        _ => input,
    };
    // PAVE: fast-path filtered inline images directly to EI scanning without constructing
    // and returning an intermediate Error::Unimplemented or Error::DictKey on every slice.
    let filter_obj = stream.dict.get_opt(b"F").or_else(|| stream.dict.get_opt(b"Filter"));
    let is_filtered = matches!(filter_obj, Some(Object::Name(_)) | Some(Object::Array(_)));
    let filter_name = filter_obj.and_then(|obj| match obj {
        Object::Name(n) => Some(n.as_slice()),
        Object::Array(arr) => arr.first().and_then(|first| first.as_name().ok()),
        _ => None,
    });
    if !is_filtered {
        if let Ok((mut input, data)) = image_data_slice(input, &stream.dict) {
            stream.content.extend_from_slice(data);
            stream.inline_rest = Some(rest);
            // PAVE: ISO 32000-1 Table 1 defines NUL (0x00) and FF (0x0C) as white-space
            // characters; accept any Table 1 white-space padding between pixel data and EI.
            let mut w = 0;
            while w < input.len() && is_whitespace(input[w]) {
                w += 1;
            }
            input = &input[w..];
            let Some(after_ei) = input.strip_prefix(b"EI") else {
                return Err(nom::Err::Error(NomError::from_error_kind(input, ErrorKind::Tag)));
            };
            let input = skip_content_space(after_ei);
            return Ok((input, (Object::Stream(stream), std::borrow::Cow::Borrowed("BI"))));
        }
    }
    // Filtered or unparseable inline image: locate the EI marker and preserve raw data.
    let (data_end, after_ei) = find_inline_image_ei(input, filter_name).ok_or_else(|| {
        let err: NomError = nom::error::Error::from_error_kind(input, ErrorKind::Fail);
        nom::Err::Failure(err)
    })?;
    stream.content.extend_from_slice(&input[..data_end]);
    let input = skip_content_space(&input[after_ei..]);
    stream.inline_rest = Some(rest);
    Ok((input, (Object::Stream(stream), std::borrow::Cow::Borrowed("BI"))))
}

fn image_data_slice<'a>(input: ParserInput<'a>, stream_dict: &Dictionary) -> crate::Result<(ParserInput<'a>, &'a [u8])> {
    let get_abbr = |key_abbr: &[u8], key: &[u8]| stream_dict.get_opt(key_abbr).or_else(|| stream_dict.get_opt(key));
    let req_abbr = |key_abbr: &[u8], key: &'static str| {
        get_abbr(key_abbr, key.as_bytes()).ok_or_else(|| Error::DictKey(key.to_string()))
    };
    // PAVE: check /F (/Filter) first so filtered inline images avoid redundant width/height/
    // colorspace lookups before falling back to EI scanning.
    match get_abbr(b"F", b"Filter") {
        None => {}
        Some(Object::Name(_)) | Some(Object::Array(_)) => {
            if log::log_enabled!(log::Level::Warn) {
                log::warn!("Filters for inline images are not yet implemented");
            }
            return Err(Error::Unimplemented("filters for inline images"));
        }
        Some(obj) => {
            return Err(Error::ObjectType {
                expected: "Name or Array",
                found: obj.enum_variant(),
            });
        }
    }
    let width = req_abbr(b"W", "Width")?.as_i64()? as usize;
    let height = req_abbr(b"H", "Height")?.as_i64()? as usize;
    let bpc = req_abbr(b"BPC", "BitsPerComponent")?.as_i64()? as usize;
    let im = get_abbr(b"IM", b"ImageMask").and_then(|x| x.as_bool().ok());
    let num_colors = match im {
        // If we have an image mask then we don't have a colorspace
        Some(true) => 1,
        // PAVE: an inline Indexed colour space ([/I base hival lookup]) has one component
        // per sample (8.9.7, Table 91).
        _ if get_abbr(b"CS", b"ColorSpace")
            .and_then(|cs| cs.as_array().ok())
            .and_then(|a| a.first())
            .and_then(|f| f.as_name().ok())
            .is_some_and(|n| n == b"I" || n == b"Indexed") =>
        {
            1
        }
        _ => {
            let colorspace = req_abbr(b"CS", "ColorSpace")?.as_name()?;
            match colorspace {
                // PAVE: G is the abbreviation of DeviceGray (8.9.7, Table 91).
                b"DeviceGray" | b"Gray" | b"G" => 1,
                b"DeviceRGB" | b"RGB" => 3,
                b"DeviceRGBA" | b"RGBA" => 4,
                b"DeviceCMYK" | b"CMYK" => 4,
                b"Pattern" => {
                    if log::log_enabled!(log::Level::Warn) {
                        log::warn!("Pattern colorspace is not allowed in inline images");
                    }
                    return Err(Error::InvalidInlineImage(String::from(
                        "Pattern colorspace is not allowed in inline images",
                    )));
                }
                _ => {
                    if log::log_enabled!(log::Level::Warn) {
                        log::warn!("Colorspace of inline image not recognized / not yet implemented");
                    }
                    return Err(Error::Unimplemented("inline image colorspaces"));
                }
            }
        }
    };

    let stride = (width * (num_colors * bpc)).div_ceil(8);
    let length = height * stride;
    if input.len() < length {
        return Err(crate::error::ParseError::EndOfInput.into());
    }
    Ok((&input[length..], &input[..length]))
}

fn _content(input: ParserInput) -> NomResult<Content<Vec<Operation>>> {
    let (input, ()) = content_space(input)?;
    let (input, operations) = operations(input, None)?;
    let (input, _) = many0(terminated(content_comment, content_space)).parse(input)?;
    Ok((input, Content { operations }))
}

pub fn content(input: ParserInput) -> Option<Content<Vec<Operation>>> {
    strip_nom(_content.parse(input))
}

/// PAVE: `content_strict` that also gives, per operation, the length of the content after it
/// (its trailing white space consumed), so that a caller can tell where each one ends.
pub fn content_strict_with_rests(input: ParserInput) -> Result<(Content<Vec<Operation>>, Vec<usize>), error::ParseError> {
    let fail = |_| error::ParseError::InvalidContentStream;
    let (input, _) = content_space(input).map_err(fail)?;
    let mut rests = Vec::new();
    let (input, operations) = operations(input, Some(&mut rests)).map_err(fail)?;
    let (rest, _) = many0(terminated(content_comment, content_space)).parse(input).map_err(fail)?;
    if !rest.is_empty() {
        return Err(error::ParseError::InvalidContentStream);
    }
    Ok((Content { operations }, rests))
}

/// PAVE: streams `content_strict` operations one by one into a single reused operand buffer,
/// avoiding large intermediate allocations on vector-heavy content streams.
pub fn content_strict_each<'a, E>(
    input: ParserInput<'a>,
    mut f: impl FnMut(crate::content::Op<'_>) -> std::result::Result<(), E>,
) -> std::result::Result<(), crate::content::ContentEachError<'a, E>> {
    use crate::content::{ContentEachError, Op};
    let fail = |_| ContentEachError::Parse(error::ParseError::InvalidContentStream.into());
    let custom_real = real_parser();
    let mut input = skip_content_space(input);
    let mut scratch: Vec<Object> = Vec::with_capacity(64);
    let mut reusable_stream: Option<Box<Stream>> = None;
    loop {
        if scratch.len() == 1 && matches!(scratch[0], Object::Stream(_)) {
            if let Some(Object::Stream(s)) = scratch.pop() {
                reusable_stream = Some(s);
            }
        } else {
            scratch.clear();
        }
        match operation_into_with(input, &mut scratch, custom_real, Some(&mut reusable_stream)) {
            Ok((rest, operator)) => {
                if rest.len() == input.len() {
                    return Err(ContentEachError::Parse(
                        error::ParseError::InvalidContentStream.into(),
                    ));
                }
                if let Err(err) = f(Op {
                    operator: &operator,
                    operands: &scratch,
                }) {
                    return Err(ContentEachError::Callback(err, rest));
                }
                input = rest;
            }
            Err(nom::Err::Error(_)) => break,
            Err(e) => return Err(fail(e)),
        }
    }
    let (rest, _) = many0(terminated(content_comment, content_space))
        .parse(input)
        .map_err(fail)?;
    if !rest.is_empty() {
        return Err(ContentEachError::Parse(
            error::ParseError::InvalidContentStream.into(),
        ));
    }
    Ok(())
}

/// PAVE: parses a PDF number with <= 15 significant digits and <= 15 fractional digits
/// directly into an exact `f64` matching `number_with(..., None)` bit-for-bit, returning
/// `None` for overflow/non-numeric tokens so callers can fall back to `operation_into_with`.
#[inline]
fn parse_fast_num(input: ParserInput) -> Option<(ParserInput, f64)> {
    const POW10: [f64; 16] = [
        1.0, 1e1, 1e2, 1e3, 1e4, 1e5, 1e6, 1e7, 1e8, 1e9, 1e10, 1e11, 1e12, 1e13, 1e14, 1e15,
    ];
    let first = *input.first()?;
    let neg = first == b'-';
    let sign = usize::from(matches!(first, b'+' | b'-'));
    let mut end = sign;
    while end < input.len() && input[end] == b'0' {
        end += 1;
    }
    let nonzero_start = end;
    let mut int_val: u64 = 0;
    while end < input.len() {
        let d = input[end].wrapping_sub(b'0');
        if d > 9 {
            break;
        }
        // A number with too many digits wraps here and is turned down below.
        int_val = int_val.wrapping_mul(10).wrapping_add(d as u64);
        end += 1;
    }
    let sig_digits = end - nonzero_start;
    if sig_digits > 15 {
        return None;
    }
    let whole = end - sign;
    if input.get(end) == Some(&b'.') {
        let frac_start = end + 1;
        let mut frac_end = frac_start;
        let mut mantissa = int_val;
        if mantissa == 0 {
            while frac_end < input.len() && input[frac_end] == b'0' {
                frac_end += 1;
            }
            let frac_nz = frac_end;
            while frac_end < input.len() {
                let d = input[frac_end].wrapping_sub(b'0');
                if d > 9 {
                    break;
                }
                mantissa = mantissa.wrapping_mul(10).wrapping_add(d as u64);
                frac_end += 1;
            }
            if frac_end - frac_nz > 15 {
                return None;
            }
        } else {
            while frac_end < input.len() {
                let d = input[frac_end].wrapping_sub(b'0');
                if d > 9 {
                    break;
                }
                mantissa = mantissa.wrapping_mul(10).wrapping_add(d as u64);
                frac_end += 1;
            }
            if sig_digits + (frac_end - frac_start) > 15 {
                return None;
            }
        }
        let fraction = frac_end - frac_start;
        if (whole == 0 && fraction == 0) || fraction > 15 {
            return None;
        }
        let v = if mantissa == 0 {
            0.0
        } else if fraction == 0 {
            mantissa as f64
        } else {
            (mantissa as f64) / POW10[fraction]
        };
        return Some((&input[frac_end..], if neg { -v } else { v }));
    }
    if whole == 0 {
        return None;
    }
    let v = int_val as i64;
    Some((&input[end..], (if neg { -v } else { v }) as f64))
}

/// PAVE: matches standard pure-numeric (or 0-operand) PDF content-stream operators that
/// accept `Operand::Number` (never `Operand::Integer` like `J`/`j`/`Tr`, never `R`/`BI`).
#[inline]
fn fast_numeric_operator(op_bytes: &[u8]) -> Option<&'static str> {
    match op_bytes {
        b"l" => Some("l"),
        b"m" => Some("m"),
        b"c" => Some("c"),
        b"h" => Some("h"),
        b"S" => Some("S"),
        b"s" => Some("s"),
        b"f" => Some("f"),
        b"F" => Some("F"),
        b"B" => Some("B"),
        b"b" => Some("b"),
        b"n" => Some("n"),
        b"W" => Some("W"),
        b"q" => Some("q"),
        b"Q" => Some("Q"),
        b"w" => Some("w"),
        b"g" => Some("g"),
        b"G" => Some("G"),
        b"k" => Some("k"),
        b"K" => Some("K"),
        b"v" => Some("v"),
        b"y" => Some("y"),
        b"M" => Some("M"),
        b"i" => Some("i"),
        b"re" => Some("re"),
        b"cm" => Some("cm"),
        b"rg" => Some("rg"),
        b"RG" => Some("RG"),
        b"f*" => Some("f*"),
        b"B*" => Some("B*"),
        b"b*" => Some("b*"),
        b"W*" => Some("W*"),
        b"BT" => Some("BT"),
        b"ET" => Some("ET"),
        b"Td" => Some("Td"),
        b"TD" => Some("TD"),
        b"Tm" => Some("Tm"),
        b"T*" => Some("T*"),
        b"Tc" => Some("Tc"),
        b"Tw" => Some("Tw"),
        b"Tz" => Some("Tz"),
        b"TL" => Some("TL"),
        b"Ts" => Some("Ts"),
        _ => None,
    }
}

/// PAVE: parses an unescaped PDF `/Name` token directly as a borrowed slice (`None` on `#` escape).
#[inline]
fn parse_plain_name(input: ParserInput<'_>) -> Option<(ParserInput<'_>, &[u8])> {
    let rest = input.strip_prefix(b"/")?;
    let mut i = 0usize;
    while i < rest.len() {
        let c = rest[i];
        if c == b'#' {
            return None;
        }
        if !is_regular(c) {
            break;
        }
        i += 1;
    }
    Some((&rest[i..], &rest[..i]))
}

/// PAVE: parses a simple PDF integer (`<= 18` significant digits, no `.`) directly into `i64`.
#[inline]
fn parse_plain_int(input: ParserInput) -> Option<(ParserInput, i64)> {
    let first = *input.first()?;
    let neg = first == b'-';
    let sign = usize::from(matches!(first, b'+' | b'-'));
    let mut end = sign;
    let mut val: u64 = 0;
    let mut sig = 0usize;
    while end < input.len() {
        let b = input[end];
        if !b.is_ascii_digit() {
            break;
        }
        let d = (b - b'0') as u64;
        if val != 0 || d != 0 {
            sig += 1;
            if sig > 18 {
                return None;
            }
            val = val * 10 + d;
        }
        end += 1;
    }
    if end == sign || input.get(end) == Some(&b'.') {
        return None;
    }
    let v = val as i64;
    Some((&input[end..], if neg { -v } else { v }))
}

/// PAVE: parses a simple inline-image scalar value (unescaped Name, integer, or bool).
#[inline]
fn parse_inline_atom(
    input: ParserInput<'_>,
) -> Option<(ParserInput<'_>, crate::content::InlineAtom<'_>)> {
    use crate::content::InlineAtom;
    match input.first()? {
        b'/' => {
            let (rest, n) = parse_plain_name(input)?;
            Some((rest, InlineAtom::Name(n)))
        }
        b'0'..=b'9' | b'-' | b'+' => {
            let (rest, v) = parse_plain_int(input)?;
            Some((rest, InlineAtom::Int(v)))
        }
        b't' => {
            let rest = input.strip_prefix(b"true")?;
            if rest.first().is_some_and(|&b| is_regular(b)) {
                return None;
            }
            Some((rest, InlineAtom::Bool(true)))
        }
        b'f' => {
            let rest = input.strip_prefix(b"false")?;
            if rest.first().is_some_and(|&b| is_regular(b)) {
                return None;
            }
            Some((rest, InlineAtom::Bool(false)))
        }
        _ => None,
    }
}

/// PAVE: zero-allocation fast path for common inline images (`BI ... ID ... EI`) whose
/// dictionary contains up to 12 unescaped-name entries with integer/bool/name values or a
/// 1-level `/DP << ... >>` sub-dictionary. Returns `None` on any complex or malformed case
/// so callers fall back identically to `inline_image_impl_with`.
fn parse_fast_inline_image<'a>(
    input: ParserInput<'a>,
) -> Option<(ParserInput<'a>, crate::content::InlineImageFast<'a>)> {
    use crate::content::{InlineAtom, InlineImageFast, InlineValue};
    let after_bi = input.strip_prefix(b"BI")?;
    if after_bi.first().is_some_and(|&b| is_regular(b)) {
        return None;
    }
    let dict_start = skip_space_bytes(after_bi);
    let mut rest = dict_start;
    let mut entries: [(&'a [u8], InlineValue<'a>); 12] = [(&[], InlineValue::Atom(InlineAtom::Int(0))); 12];
    let mut len = 0usize;
    let mut sub_entries: [(&'a [u8], InlineAtom<'a>); 8] = [(&[], InlineAtom::Int(0)); 8];
    let mut has_sub_dict = false;
    while rest.first() == Some(&b'/') {
        if len >= entries.len() {
            return None;
        }
        let (after_key, key) = parse_plain_name(rest)?;
        if entries[..len].iter().any(|(k, _)| *k == key) {
            return None;
        }
        let after_sp = skip_space_bytes(after_key);
        let (after_val, val) = if let Some(mut inner) = after_sp.strip_prefix(b"<<") {
            if has_sub_dict {
                return None;
            }
            has_sub_dict = true;
            inner = skip_space_bytes(inner);
            let mut slen = 0usize;
            while !inner.starts_with(b">>") {
                if slen >= sub_entries.len() || inner.first() != Some(&b'/') {
                    return None;
                }
                let (ak, sk) = parse_plain_name(inner)?;
                if sub_entries[..slen].iter().any(|(k, _)| *k == sk) {
                    return None;
                }
                let (av, sv) = parse_inline_atom(skip_space_bytes(ak))?;
                sub_entries[slen] = (sk, sv);
                slen += 1;
                inner = skip_space_bytes(av);
            }
            (inner.strip_prefix(b">>")?, InlineValue::SubDict(slen as u8))
        } else {
            let (av, atom) = parse_inline_atom(after_sp)?;
            (av, InlineValue::Atom(atom))
        };
        entries[len] = (key, val);
        len += 1;
        rest = skip_space_bytes(after_val);
    }
    let raw_dict = &dict_start[..dict_start.len() - rest.len()];
    let after_id = rest.strip_prefix(b"ID")?;
    let data_start = match after_id.first() {
        Some(b' ' | b'\t' | b'\n' | b'\r' | b'\x0c' | b'\0') => &after_id[1..],
        _ => after_id,
    };
    let find_entry = |abbr: &[u8], full: &[u8]| -> Option<InlineValue<'a>> {
        entries[..len]
            .iter()
            .find(|(k, _)| *k == abbr)
            .or_else(|| entries[..len].iter().find(|(k, _)| *k == full))
            .map(|(_, v)| *v)
    };
    let filter_entry = find_entry(b"F", b"Filter");
    let filter_name = match filter_entry {
        None => None,
        Some(InlineValue::Atom(InlineAtom::Name(name))) => Some(name),
        Some(_) => return None,
    };
    if filter_name.is_none() {
        let w = match find_entry(b"W", b"Width") {
            Some(InlineValue::Atom(InlineAtom::Int(v))) if v >= 0 => v as usize,
            _ => return None,
        };
        let h = match find_entry(b"H", b"Height") {
            Some(InlineValue::Atom(InlineAtom::Int(v))) if v >= 0 => v as usize,
            _ => return None,
        };
        let bpc = match find_entry(b"BPC", b"BitsPerComponent") {
            Some(InlineValue::Atom(InlineAtom::Int(v))) if v >= 0 => v as usize,
            _ => return None,
        };
        let is_mask = matches!(
            find_entry(b"IM", b"ImageMask"),
            Some(InlineValue::Atom(InlineAtom::Bool(true)))
        );
        let num_colors = if is_mask {
            1usize
        } else {
            match find_entry(b"CS", b"ColorSpace") {
                Some(InlineValue::Atom(InlineAtom::Name(b"DeviceGray" | b"Gray" | b"G"))) => 1,
                Some(InlineValue::Atom(InlineAtom::Name(b"DeviceRGB" | b"RGB"))) => 3,
                Some(InlineValue::Atom(InlineAtom::Name(b"DeviceRGBA" | b"RGBA" | b"DeviceCMYK" | b"CMYK"))) => 4,
                _ => return None,
            }
        };
        let stride = w.checked_mul(num_colors.checked_mul(bpc)?)?.div_ceil(8);
        let byte_len = h.checked_mul(stride)?;
        if data_start.len() >= byte_len {
            let data = &data_start[..byte_len];
            let mut tail = &data_start[byte_len..];
            let mut ws = 0usize;
            while ws < tail.len() && is_whitespace(tail[ws]) {
                ws += 1;
            }
            tail = &tail[ws..];
            if let Some(after_ei) = tail.strip_prefix(b"EI") {
                return Some((
                    skip_content_space(after_ei),
                    InlineImageFast { entries, len: len as u8, sub_entries, raw_dict, data },
                ));
            }
        }
        return None;
    }
    let (data_end, after_ei) = find_inline_image_ei(data_start, filter_name)?;
    let data = &data_start[..data_end];
    let next = skip_content_space(&data_start[after_ei..]);
    Some((next, InlineImageFast { entries, len: len as u8, sub_entries, raw_dict, data }))
}

/// PAVE: streams `content_strict` operations with a zero-alloc numeric fast path for
/// standard pure-numeric PDF operators (`FastOp::Numeric`), falling back identically to
/// `operation_into_with` (`FastOp::General`) for all other operations or custom real parsers.
pub fn content_strict_each_fast<'a, E>(
    input: ParserInput<'a>,
    f: impl FnMut(crate::content::FastOp<'_>) -> std::result::Result<(), E>,
) -> std::result::Result<(), crate::content::ContentEachError<'a, E>> {
    content_each_fast(input, None, f)
}

/// PAVE: `content_strict_each_fast` that goes on after syntax errors if there is an `on_damage`.
/// It gets each error, and whether the rest of the stream is lost with it.
pub fn content_each_fast<'a, E>(
    input: ParserInput<'a>,
    mut on_damage: Option<&mut dyn FnMut(damaged::ObjectDamage, bool)>,
    mut f: impl FnMut(crate::content::FastOp<'_>) -> std::result::Result<(), E>,
) -> std::result::Result<(), crate::content::ContentEachError<'a, E>> {
    use crate::content::{ContentEachError, FastOp, Op};
    let fail = |_| ContentEachError::Parse(error::ParseError::InvalidContentStream.into());
    let custom_real = real_parser();
    let mut input = skip_content_space(input);
    let mut scratch: Vec<Object> = Vec::with_capacity(64);
    let mut reusable_stream: Option<Box<Stream>> = None;
    let mut recovery = damaged::ContentRecovery::new(custom_real);
    loop {
        if custom_real.is_none() {
            if let Some(&first) = input.first() {
                if first == b'B' && input.starts_with(b"BI") {
                    if let Some((next, img)) = parse_fast_inline_image(input) {
                        if let Err(err) = f(FastOp::InlineImage(&img)) {
                            return Err(ContentEachError::Callback(err, next));
                        }
                        input = next;
                        continue;
                    }
                } else if first != b'%' {
                    let mut rest = input;
                    let mut nums = [0.0f64; 6];
                    let mut len = 0usize;
                    let mut ok = true;
                    while let Some(&b) = rest.first() {
                        match b {
                            b'0'..=b'9' | b'-' | b'+' | b'.' => {
                                if len >= 6 {
                                    ok = false;
                                    break;
                                }
                                match parse_fast_num(rest) {
                                    Some((next, v)) => {
                                        nums[len] = v;
                                        len += 1;
                                        rest = skip_content_space(next);
                                    }
                                    None => {
                                        ok = false;
                                        break;
                                    }
                                }
                            }
                            b'/' | b'(' | b'<' | b'[' => {
                                ok = false;
                                break;
                            }
                            _ => break,
                        }
                    }
                    if ok && !rest.is_empty() {
                        let single = if rest.len() == 1
                            || is_whitespace(rest[1])
                            || matches!(rest[1], b'%' | b'/' | b'(' | b'<' | b'[')
                        {
                            match rest[0] {
                                b'l' => Some("l"),
                                b'm' => Some("m"),
                                b'c' => Some("c"),
                                b'h' => Some("h"),
                                b'S' => Some("S"),
                                b's' => Some("s"),
                                b'f' => Some("f"),
                                b'F' => Some("F"),
                                b'B' => Some("B"),
                                b'b' => Some("b"),
                                b'n' => Some("n"),
                                b'W' => Some("W"),
                                b'q' => Some("q"),
                                b'Q' => Some("Q"),
                                b'w' => Some("w"),
                                b'g' => Some("g"),
                                b'G' => Some("G"),
                                b'k' => Some("k"),
                                b'K' => Some("K"),
                                b'v' => Some("v"),
                                b'y' => Some("y"),
                                b'M' => Some("M"),
                                b'i' => Some("i"),
                                _ => None,
                            }
                        } else {
                            None
                        };
                        if let Some(op) = single {
                            let next = skip_content_space(&rest[1..]);
                            if let Err(err) = f(FastOp::Numeric {
                                operator: op,
                                nums,
                                len: len as u8,
                            }) {
                                return Err(ContentEachError::Callback(err, next));
                            }
                            input = next;
                            continue;
                        }
                        let mut n = 0usize;
                        while n < rest.len()
                            && (rest[n].is_ascii_alphabetic()
                                || matches!(rest[n], b'*' | b'\'' | b'"'))
                        {
                            n += 1;
                        }
                        if n > 0 {
                            if let Some(op) = fast_numeric_operator(&rest[..n]) {
                                let next = skip_content_space(&rest[n..]);
                                if let Err(err) = f(FastOp::Numeric {
                                    operator: op,
                                    nums,
                                    len: len as u8,
                                }) {
                                    return Err(ContentEachError::Callback(err, next));
                                }
                                input = next;
                                continue;
                            }
                        }
                    }
                }
            }
        }
        if scratch.len() == 1 && matches!(scratch[0], Object::Stream(_)) {
            if let Some(Object::Stream(s)) = scratch.pop() {
                reusable_stream = Some(s);
            }
        } else {
            scratch.clear();
        }
        match operation_into_with(input, &mut scratch, custom_real, Some(&mut reusable_stream)) {
            Ok((rest, operator)) => {
                if rest.len() == input.len() {
                    return Err(ContentEachError::Parse(
                        error::ParseError::InvalidContentStream.into(),
                    ));
                }
                if let Err(err) = f(FastOp::General(Op {
                    operator: &operator,
                    operands: &scratch,
                })) {
                    return Err(ContentEachError::Callback(err, rest));
                }
                input = rest;
            }
            Err(_) if on_damage.is_some() => {
                let read = recovery.operation(input, &mut scratch);
                if let (Some(damage), Some(on_damage)) = (read.damage, on_damage.as_deref_mut()) {
                    on_damage(damage, read.lost);
                }
                let Some((rest, operator)) = read.next else { return Ok(()) };
                if let Err(err) = f(FastOp::General(Op {
                    operator: &operator,
                    operands: &scratch,
                })) {
                    return Err(ContentEachError::Callback(err, rest));
                }
                input = rest;
            }
            Err(nom::Err::Error(_)) => break,
            Err(e) => return Err(fail(e)),
        }
    }
    let (rest, _) = many0(terminated(content_comment, content_space))
        .parse(input)
        .map_err(fail)?;
    if !rest.is_empty() {
        return Err(ContentEachError::Parse(
            error::ParseError::InvalidContentStream.into(),
        ));
    }
    Ok(())
}

/// PAVE: `content_strict`, the operations' operands in lists shared by many operations
/// (`Operations`).
pub fn content_strict_flat(input: ParserInput) -> Result<Operations, error::ParseError> {
    let fail = |_| error::ParseError::InvalidContentStream;
    let custom_real = real_parser();
    let input = skip_content_space(input);
    let est_ops = (input.len() / 16).min(1 << 18);
    let est_chunk = Operations::CHUNK.min((input.len() / 8).max(64));
    let mut flat = Operations {
        operators: Vec::with_capacity(est_ops),
        chunks: vec![Vec::with_capacity(est_chunk)],
    };
    let (input, ()) = operations_into_with(input, &mut flat, custom_real).map_err(fail)?;
    let (rest, _) = many0(terminated(content_comment, content_space)).parse(input).map_err(fail)?;
    if !rest.is_empty() {
        return Err(error::ParseError::InvalidContentStream);
    }
    // (The last list, grown to its operands up to a list's size: no room kept past them.)
    if let Some(last) = flat.chunks.last_mut() {
        last.shrink_to_fit();
    }
    Ok(flat)
}

pub fn content_strict(input: ParserInput) -> Result<Content<Vec<Operation>>, error::ParseError> {
    let (rest, content) = _content
        .parse(input)
        .map_err(|_| error::ParseError::InvalidContentStream)?;
    if !rest.is_empty() {
        return Err(error::ParseError::InvalidContentStream);
    }
    Ok(content)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A number with more digits than a `u64` holds goes to the full parser, in every position.
    #[test]
    fn fast_numbers_turn_down_too_many_digits() {
        let long = "9".repeat(40);
        for text in [long.clone(), format!("0.{long}"), format!("1.{long}"), format!("-{long}.5")] {
            assert!(parse_fast_num(text.as_bytes()).is_none(), "{text}");
        }
        let (_, value) = parse_fast_num(b"-12.5 ").unwrap();
        assert_eq!(value, -12.5);
    }

    // The content parser as it was before PAVE's (`operand`, `operation`, `operations`),
    // to compare with.
    fn reference_name(input: ParserInput) -> NomResult<Vec<u8>> {
        preceded(
            tag(&b"/"[..]),
            many0(alt((
                preceded(tag(&b"#"[..]), hex_char),
                map_opt(take(1usize), |c: ParserInput| {
                    if c[0] != b'#' && is_regular(c[0]) {
                        Some(c[0])
                    } else {
                        None
                    }
                }),
            ))),
        )
        .parse(input)
    }

    fn reference_hexadecimal_string(input: ParserInput) -> NomResult<Object> {
        map(
            delimited(
                tag(&b"<"[..]),
                terminated(
                    fold_many0(
                        preceded(white_space, hex_digit),
                        || -> (Vec<u8>, bool) { (Vec::new(), false) },
                        |state, c| match state {
                            (mut out, false) => {
                                out.push(c << 4);
                                (out, true)
                            }
                            (mut out, true) => {
                                *out.last_mut().unwrap() |= c;
                                (out, false)
                            }
                        },
                    ),
                    white_space,
                ),
                tag(&b">"[..]),
            ),
            |(bytes, _)| Object::String(bytes, StringFormat::Hexadecimal),
        )
        .parse(input)
    }

    fn reference_direct_objects(depth: usize) -> impl Fn(ParserInput) -> NomResult<Object> {
        move |input| {
            alt((
                null,
                boolean,
                reference,
                map(real, Object::Real),
                map(integer, Object::Integer),
                map(reference_name, Object::Name),
                map(literal_string, Object::string_literal),
                reference_hexadecimal_string,
                map(reference_array(depth), Object::Array),
                map(reference_dictionary(depth), Object::Dictionary),
            ))
            .parse(input)
        }
    }

    fn reference_direct_object(depth: usize) -> impl Fn(ParserInput) -> NomResult<Object> {
        move |input| {
            if depth == 0 {
                return Err(nom::Err::Failure(NomError::from_error_kind(input, ErrorKind::TooLarge)));
            }
            terminated(reference_direct_objects(depth - 1), space).parse(input)
        }
    }

    fn reference_array(depth: usize) -> impl Fn(ParserInput) -> NomResult<Vec<Object>> {
        move |input| delimited(pair(tag(&b"["[..]), space), many0(reference_direct_object(depth)), tag(&b"]"[..])).parse(input)
    }

    fn reference_dictionary(depth: usize) -> impl Fn(ParserInput) -> NomResult<Dictionary> {
        move |input| {
            delimited(
                pair(tag(&b"<<"[..]), space),
                fold_many0(pair(terminated(reference_name, space), reference_direct_object(depth)), Dictionary::new, |mut dict, (key, value)| {
                    dict.set(key, value);
                    dict
                }),
                tag(&b">>"[..]),
            )
            .parse(input)
        }
    }

    /// What a parser gave as its callers see it: what it read and where it stopped, or
    /// whether it failed with an error or a failure (no caller reads an error's kind or place).
    fn outcome<O: std::fmt::Debug>(result: &NomResult<O>) -> String {
        match result {
            Ok((rest, read)) => format!("{read:?} {}", rest.len()),
            Err(nom::Err::Error(_)) => "error".into(),
            Err(nom::Err::Failure(_)) => "failure".into(),
            Err(nom::Err::Incomplete(_)) => "incomplete".into(),
        }
    }

    #[test]
    fn direct_objects_read_as_the_reference_parser_does() {
        const PIECES: &[&str] = &[
            "1", "-2", "+3", ".5", "-.25", "4.", "007", "0.0000001", "1.2.3", "+-1", "--2", "+", "-", ".", "-.", "99999999999999999999",
            "9223372036854775807", "-9223372036854775808", "9223372036854775808", "1 0 R", "12 0 R", "1 R", "1 0", "0 0 obj", "12abc",
            "null", "nullx", "true", "false", "truex", "t", "f", "n", "/F1", "/A#20B", "/A#2", "/#4", "/#", "/", "/a/b", "/a#zz", "/\u{80}",
            "(x)", "(a\\(b)", "(unclosed", "<41 4>", "<4G>", "<>", "< 4 1 >", "<41\x0c>", "<41", "<\u{80}>", "<<", ">>", "<</A 1/B [2 3]>>", "<</A",
            "[", "]", "[(a) -20 (b)]", "[1 2 R]", "[[[", "{", "*", "%comment\n", "%c", " ", "\n", "\r\n", "\t", "\x0c", "\x00", "\u{80}",
        ];
        let mut seed = 0x2545F4914F6CDD1Du64;
        let mut next = |n: usize| { seed ^= seed << 13; seed ^= seed >> 7; seed ^= seed << 17; (seed % n as u64) as usize };
        let mut read = 0;
        for _ in 0..60000 {
            let mut text = String::new();
            for _ in 0..1 + next(6) {
                text += PIECES[next(PIECES.len())];
                if next(2) == 0 { text.push(' '); }
            }
            let input = text.as_bytes();
            let depth = crate::reader::MAX_NESTING_DEPTH;
            let new = _direct_object(depth)(input);
            assert_eq!(outcome(&new), outcome(&reference_direct_object(depth)(input)), "{text:?}");
            assert_eq!(outcome(&name(input)), outcome(&reference_name(input)), "{text:?}");
            assert_eq!(outcome(&hexadecimal_string(input)), outcome(&reference_hexadecimal_string(input)), "{text:?}");
            if new.is_ok() { read += 1; }
        }
        assert!(read > 30000, "{read} read");
    }

    fn reference_operand(input: ParserInput) -> NomResult<Object> {
        terminated(
            alt((
                null,
                boolean,
                map(real, Object::Real),
                map(integer, Object::Integer),
                map(reference_name, Object::Name),
                map(literal_string, Object::string_literal),
                reference_hexadecimal_string,
                map(reference_array(crate::reader::MAX_NESTING_DEPTH), Object::Array),
                map(reference_dictionary(crate::reader::MAX_NESTING_DEPTH), Object::Dictionary),
            )),
            content_space,
        )
        .parse(input)
    }

    fn reference_operation(input: ParserInput) -> NomResult<Operation> {
        map(
            preceded(
                many0(terminated(content_comment, content_space)),
                alt((super::inline_image, terminated(pair(many0(reference_operand), super::operator), content_space))),
            ),
            |(operands, operator)| Operation { operator, operands },
        )
        .parse(input)
    }

    fn reference_content(input: ParserInput) -> NomResult<Content<Vec<Operation>>> {
        delimited(
            content_space,
            map(many0(reference_operation), |operations| Content { operations }),
            many0(terminated(content_comment, content_space)),
        )
        .parse(input)
    }

    fn reference_content_strict_with_rests(input: ParserInput) -> Result<(Content<Vec<Operation>>, Vec<usize>), error::ParseError> {
        let fail = |_| error::ParseError::InvalidContentStream;
        let (mut input, _) = content_space(input).map_err(fail)?;
        let (mut operations, mut rests) = (Vec::new(), Vec::new());
        loop {
            match reference_operation(input) {
                Ok((rest, op)) => {
                    if rest.len() == input.len() { return Err(error::ParseError::InvalidContentStream); }
                    operations.push(op);
                    rests.push(rest.len());
                    input = rest;
                }
                Err(nom::Err::Error(_)) => break,
                Err(_) => return Err(error::ParseError::InvalidContentStream),
            }
        }
        let (rest, _) = many0(terminated(content_comment, content_space)).parse(input).map_err(fail)?;
        if !rest.is_empty() {
            return Err(error::ParseError::InvalidContentStream);
        }
        Ok((Content { operations }, rests))
    }

    #[test]
    fn content_reads_as_the_reference_parser_does() {
        // Well-formed operands and operators; and pieces that are not, or not always.
        const GOOD: &[&str] = &[
            "1", "-2", "+3", ".5", "-.25", "4.", "0.0000001", "null", "true", "false", "/F1", "/A#20B", "/a/b",
            "(x)", "(a\\(b)", "(a(b)c)", "(\\101\\n)", "(a\r\nb)", "<41 4>", "<>", "<</A 1/B [2 3]>>", "[(a) -20 (b)]", "[1 2 R]", "[]",
            "Tj", "TJ", "T*", "'", "\"", "BT", "ET", "q", "Q", "cm", "re", "BDC", "EMC", "R", "Tf", "f*", "W*",
            "BI /W 1 /H 1 /BPC 8 /CS /G ID x EI", "BI /W 2 /H 1 /BPC 8 /CS /RGB ID abcdef EI", "%comment\n", "%c\r\n  ",
        ];
        const ODD: &[&str] = &[
            "1.5e3", "+", "-", ".", "99999999999999999999", "12abc", "nullx", "truex", "t", "f", "n", "/#4", "/", "(unclosed",
            "<4G>", "<<", ">>", "<</A", "[", "]", "[[[", "BI", "BIx", "ID", "EI", "{", "}", "*",
            "BI /W 1 /H 1 /BPC 8 /CS /G /F /AHx ID 00> EI", "%c", "\t", "\x0c", "\x00", "\u{80}",
        ];
        let mut seed = 0x9E3779B97F4A7C15u64;
        let mut next = |n: usize| { seed ^= seed << 13; seed ^= seed >> 7; seed ^= seed << 17; (seed % n as u64) as usize };
        let (mut checked, mut parsed) = (0, 0);
        for _ in 0..60000 {
            let mut text = String::new();
            for _ in 0..1 + next(12) {
                text += if next(8) == 0 { ODD[next(ODD.len())] } else { GOOD[next(GOOD.len())] };
                match next(4) { 0 => {}, 1 => text.push(' '), 2 => text.push('\n'), _ => text += "\r\n" }
            }
            let input = text.as_bytes();
            assert_eq!(format!("{:?}", _content(input)), format!("{:?}", reference_content(input)), "{text:?}");
            assert_eq!(format!("{:?}", content(input)), format!("{:?}", strip_nom(reference_content(input))), "{text:?}");
            assert_eq!(format!("{:?}", content_strict_with_rests(input)), format!("{:?}", reference_content_strict_with_rests(input)), "{text:?}");
            let listed = |ops: Vec<(&str, &[Object])>| ops.iter().map(|(operator, operands)| format!("{operator} {operands:?}")).collect::<Vec<_>>();
            let flat = content_strict_flat(input).map(|f| listed(f.iter().map(|op| (op.operator, op.operands)).collect()));
            let whole = content_strict(input).map(|c| listed(c.operations.iter().map(|op| (&*op.operator, &op.operands[..])).collect()));
            assert_eq!(format!("{flat:?}"), format!("{whole:?}"), "{text:?}");
            if content_strict(input).is_ok_and(|c| !c.operations.is_empty()) { parsed += 1; }
            checked += 1;
        }
        assert_eq!(checked, 60000);
        // (Over a quarter of the inputs read whole, the others up to an error: the comparison
        // is of operations, not only of errors.)
        assert!(parsed > 15000, "{parsed} of {checked} read");
    }

    #[test]
    fn long_contents_read_flat_as_content_strict_reads_them() {
        // Streams of many lists' worth of operands, some operations with more than a list has
        // left (a list grown), one ending in an error.
        let mut seed = 0x2545F4914F6CDD1Du64;
        let mut next = |n: usize| { seed ^= seed << 13; seed ^= seed >> 7; seed ^= seed << 17; (seed % n as u64) as usize };
        for (count, broken) in [(30000, false), (30000, true), (3000, false)] {
            let mut text = String::new();
            for _ in 0..count {
                let n = match next(50) { 0 => 70 + next(200), 1 => 0, _ => next(7) };
                for _ in 0..n { text += ["1 ", "/F1 ", "(a) ", "[1 (b)] "][next(4)]; }
                text += ["m\n", "Tj\n", "q\n", "re "][next(4)];
            }
            if broken { text += "1 2 )"; }
            let input = text.as_bytes();
            let listed = |ops: Vec<(&str, &[Object])>| ops.iter().map(|(operator, operands)| format!("{operator} {operands:?}")).collect::<Vec<_>>();
            let flat = content_strict_flat(input);
            let lists = flat.as_ref().map(|f| f.chunks.len()).unwrap_or(0);
            let flat = flat.map(|f| listed(f.iter().map(|op| (op.operator, op.operands)).collect()));
            let whole = content_strict(input).map(|c| listed(c.operations.iter().map(|op| (&*op.operator, &op.operands[..])).collect()));
            assert_eq!(format!("{flat:?}"), format!("{whole:?}"));
            assert_eq!(flat.map(|f| f.len()).ok(), (!broken).then_some(count));
            if !broken && count > 10000 { assert!(lists > 4, "{lists} lists"); }
        }
    }

    fn test_span(s: &'_ [u8]) -> ParserInput<'_> {
        s
    }

    fn tstrip<O>(r: NomResult<O>) -> Option<O> {
        r.ok().and_then(|(i, o)| if !i.is_empty() { None } else { Some(o) })
    }

    #[test]
    fn parse_real_number() {
        let real = |i| tstrip(real(i));

        assert_eq!(real(test_span(b"0.12")), Some(0.12));
        assert_eq!(real(test_span(b"-.12")), Some(-0.12));
        assert_eq!(real(test_span(b"10.")), Some(10.0));
        assert_eq!(real(test_span(b"+.5")), Some(0.5));
        assert_eq!(parse_real(b"209.8998"), 209.8998);

        // Verify the fast exact-IEEE-754 decimal path matches `f64::from_str` bit-for-bit.
        let edge_cases = [
            "0.0", "-0.0", "+0.0", ".0", "-.0", "0.", "1.", "-1.", ".5", "-.5",
            "0.000000000000001", "999999999999999.", "0.999999999999999",
            "123456789012345.0", "1234567890.12345", "-900719925474099.0",
            "0.1", "0.2", "0.3", "0.0000001", "1234567890123456.789",
            "000000000000000000123.456000000000", "1.7976931348623157",
        ];
        for s in edge_cases {
            let expected: f64 = s.parse().unwrap();
            let actual = parse_real_with(s.as_bytes(), None);
            assert_eq!(actual.to_bits(), expected.to_bits(), "mismatch on {s}");
        }
        let mut seed = 0x517cc1b727220a95u64;
        let mut next = || {
            seed ^= seed << 13;
            seed ^= seed >> 7;
            seed ^= seed << 17;
            seed
        };
        for _ in 0..20000 {
            let neg = next() & 1 == 0;
            let whole = next() % 1_000_000_000;
            let frac_len = (next() % 16) as usize;
            let frac_mod = 10u64.pow((frac_len as u32).min(15));
            let frac = next() % frac_mod;
            let s = if frac_len == 0 {
                format!("{}{whole}.", if neg { "-" } else { "" })
            } else {
                format!("{}{whole}.{frac:0width$}", if neg { "-" } else { "" }, width = frac_len)
            };
            let expected: f64 = s.parse().unwrap();
            let actual = parse_real_with(s.as_bytes(), None);
            assert_eq!(actual.to_bits(), expected.to_bits(), "mismatch on {s}");
        }
    }

    #[test]
    fn parse_string() {
        let literal_string = |i| tstrip(literal_string(i));

        // An unescaped CR LF in a literal string reads as a single LF (ISO 32000-1 7.3.4.2).
        let data = vec![
            ("()", ""),
            ("(text())", "text()"),
            ("(text\r\n\\\\(nested\\t\\b\\f))", "text\n\\(nested\t\x08\x0C)"),
            ("(text\\0\\53\\053\\0053)", "text\0++\x053"),
            ("(text line\\\n())", "text line()"),
        ];

        for (input, expected) in data {
            assert_eq!(
                literal_string(test_span(input.as_bytes())),
                Some(expected.as_bytes().to_vec()),
                "input: {:?} output: {:?}",
                input,
                expected,
            );
        }
    }

    #[test]
    fn parse_name() {
        let (text, expected) = (b"/ABC#5f", b"ABC\x5F");
        let result = tstrip(name(test_span(text)));
        assert_eq!(result, Some(expected.to_vec()));

        let (text, expected) = (b"/#cb#ce#cc#e5", b"\xcb\xce\xcc\xe5");
        let result = tstrip(name(test_span(text)));
        assert_eq!(result, Some(expected.to_vec()));
    }

    #[test]
    /// Run `cargo test -- --nocapture` to see output
    fn parse_content() {
        let stream = b"
2 J
BT
/F1 12 Tf
0 Tc
0 Tw
72.5 712 TD
[(Unencoded streams can be read easily) 65 (,) ] TJ
0 -14 TD
[(b) 20 (ut generally tak) 10 (e more space than \\311)] TJ
T* (encoded streams.) Tj
		";
        let content = tstrip(_content(test_span(stream)));
        println!("{:?}", content);
        assert!(content.is_some());
    }

    #[test]
    fn hex_partial() {
        // Example from PDF specification.
        let out = tstrip(hexadecimal_string(test_span(b"<901FA>")));

        match out {
            Some(Object::String(s, _)) => assert_eq!(s, b"\x90\x1F\xA0".to_vec()),
            _ => panic!("unexpected {:?}", out),
        }
    }

    #[test]
    fn hex_separated() {
        let out = tstrip(hexadecimal_string(test_span(b"<9 01F A>")));

        match out {
            Some(Object::String(s, _)) => assert_eq!(s, b"\x90\x1F\xA0".to_vec()),
            _ => panic!("unexpected {:?}", out),
        }
    }

    #[test]
    fn big_generation_value() {
        let input = b"xref
0 1
0000000000 65536 f\x20
0 16
0000000000 65535 f\x20
0000153238 00000 n\x20
0000000019 00000 n\x20
0000000313 00000 n\x20
0000000333 00000 n\x20
0000145531 00000 n\x20
0000153407 00000 n\x20
0000145554 00000 n\x20
0000152303 00000 n\x20
0000152324 00000 n\x20
0000152514 00000 n\x20
0000152880 00000 n\x20
0000153106 00000 n\x20
0000153139 00000 n\x20
0000153532 00000 n\x20
0000153629 00000 n\x20
trailer
<</Size 16/Root 14 0 R
/Info 15 0 R
/ID [ <9DDC4B621B3F485FF5ED0F57D00A028F>
<9DDC4B621B3F485FF5ED0F57D00A028F> ]
/DocChecksum /2BCC3C7DE26E6BF3573E4A6E8362221F
>>
startxref
153804\x20
%%EOF
";
        match xref(test_span(input), false) {
            Ok((_, re)) => assert_eq!(re.entries.len(), 15),
            Err(err) => panic!("unexpected {:?}", err),
        }
    }

    #[test]
    fn space_in_startxref_number() {
        let input = b"startxref
153804\x20
%%EOF
";
        match xref_start(test_span(input)) {
            Some(num) => assert_eq!(num, 153804),
            None => panic!("could not parse number in startxref"),
        }
    }

    #[test]
    fn header_standard() {
        // Standard header with proper EOL
        let input = b"%PDF-1.7\n%\xe2\xe3\xcf\xd3\n";
        assert_eq!(header(test_span(input), false), Some("1.7".to_string()));
    }

    #[test]
    fn header_with_binary_bytes_on_same_line() {
        // Some generators (e.g. ImageMill) place binary marker bytes on the
        // header line without a separating newline or '%' prefix.
        let input = b"%PDF-1.3 \xb0\x9f\x92\x9c\x9f\xd4\xe0\xce\xd0\xd0\xd0\r1 0 obj\r";
        assert_eq!(header(test_span(input), false), Some("1.3".to_string()));
    }

    #[test]
    fn header_with_binary_bytes_strict_rejects() {
        // In strict mode, binary bytes on the header line should cause a
        // parse failure (the raw bytes are not valid UTF-8).
        let input = b"%PDF-1.3 \xb0\x9f\x92\x9c\x9f\xd4\xe0\xce\xd0\xd0\xd0\r1 0 obj\r";
        assert_eq!(header(test_span(input), true), None);
    }

    #[test]
    fn header_cr_line_ending() {
        // CR-only line ending (common in older PDFs)
        let input = b"%PDF-1.3\r%\xe2\xe3\xcf\xd3\r";
        assert_eq!(header(test_span(input), false), Some("1.3".to_string()));
    }

    #[test]
    fn header_crlf_line_ending() {
        // CRLF line ending (common on Windows-generated PDFs)
        let input = b"%PDF-1.7\r\n%\xe2\xe3\xcf\xd3\r\n";
        assert_eq!(header(test_span(input), false), Some("1.7".to_string()));
    }

    #[test]
    fn header_pdf_2_0() {
        let input = b"%PDF-2.0\n%\xe2\xe3\xcf\xd3\n";
        assert_eq!(header(test_span(input), false), Some("2.0".to_string()));
    }

    #[test]
    fn content_strict_each_matches_decode_strict() {
        let valid_cases: &[&[u8]] = &[
            b"",
            b"   % trailing comment",
            b"q 1 0 0 1 10 20 cm 0 0 m 100.5 -20.25 l S Q\n% end",
            b"BT /F1 12 Tf [(Hello) -20 (World)] TJ ET",
            b"BI /W 2 /H 2 /CS /G /BPC 8 ID \x00\xFF\xFF\x00 EI q Q",
        ];
        for &case in valid_cases {
            let flat = Operations::decode_strict(case).expect("flat decode");
            let expected: Vec<(String, Vec<Object>)> = flat
                .iter()
                .map(|op| (op.operator.to_string(), op.operands.to_vec()))
                .collect();
            let mut got = Vec::new();
            Operations::for_each_strict(case, |op| {
                got.push((op.operator.to_string(), op.operands.to_vec()));
                Ok::<(), ()>(())
            })
            .expect("streaming decode");
            assert_eq!(got, expected);
        }
        let invalid_cases: &[&[u8]] = &[
            b"1 2 m (unclosed",
            b"q [1 2 Q",
            b"BI /W 2 /H 2 /CS /G /BPC 8 ID \x00\x01",
        ];
        for &case in invalid_cases {
            assert!(Operations::decode_strict(case).is_err());
            assert!(matches!(
                Operations::for_each_strict(case, |_| Ok::<(), ()>(())),
                Err(crate::content::ContentEachError::Parse(_))
            ));
            assert!(matches!(
                Operations::for_each_strict_fast(case, |_| Ok::<(), ()>(())),
                Err(crate::content::ContentEachError::Parse(_))
            ));
        }
    }

    #[test]
    fn content_strict_each_fast_matches_decode_strict() {
        let valid_cases: &[&[u8]] = &[
            b"",
            b"   % trailing comment",
            b"q 1 0 0 1 10 20 cm 0 0 m 100.5 -20.25 l -0 -0.0 l 1 2 3 4 5 6 c h f* S Q\n% end",
            b"1234567890123456789 0.1234567890123456789 m 1 2 3 4 5 6 7 l null f true S false Q",
            b"1 J 0 j 2 Tr 10 M [3 2] 0 d /CS1 cs 0.5 scn BT /F1 12 Tf [(Hello) -20 (World)] TJ ET",
            b"BI /W 2 /H 2 /CS /G /BPC 8 ID \x00\xFF\xFF\x00 EI q 1 0 0 rg 0 0 10 10 re W* n Q",
            b"BI /CS/CMYK /W 7 /H 1 /BPC 8 /F/Fl /DP<</Predictor 15 /Columns 7 /Colors 4>> ID abc\nEI Q",
        ];
        for &case in valid_cases {
            let flat = Operations::decode_strict(case).expect("flat decode");
            let expected: Vec<(String, Vec<f64>)> = flat
                .iter()
                .map(|op| {
                    let vals = op
                        .operands
                        .iter()
                        .map(|o| match o {
                            Object::Integer(i) => *i as f64,
                            Object::Real(r) => *r,
                            _ => f64::NAN,
                        })
                        .collect();
                    (op.operator.to_string(), vals)
                })
                .collect();
            let mut got = Vec::new();
            Operations::for_each_strict_fast(case, |op| {
                match op {
                    crate::content::FastOp::Numeric { operator, nums, len } => {
                        got.push((operator.to_string(), nums[..len as usize].to_vec()));
                    }
                    crate::content::FastOp::InlineImage(_) => {
                        got.push(("BI".to_string(), vec![f64::NAN]));
                    }
                    crate::content::FastOp::General(op) => {
                        let vals = op
                            .operands
                            .iter()
                            .map(|o| match o {
                                Object::Integer(i) => *i as f64,
                                Object::Real(r) => *r,
                                _ => f64::NAN,
                            })
                            .collect();
                        got.push((op.operator.to_string(), vals));
                    }
                }
                Ok::<(), ()>(())
            })
            .expect("fast streaming decode");
            assert_eq!(got.len(), expected.len());
            for ((g_op, g_v), (e_op, e_v)) in got.iter().zip(expected.iter()) {
                assert_eq!(g_op, e_op);
                assert_eq!(g_v.len(), e_v.len());
                for (a, b) in g_v.iter().zip(e_v.iter()) {
                    if a.is_nan() && b.is_nan() {
                        continue;
                    }
                    assert_eq!(a.to_bits(), b.to_bits(), "bit mismatch on {g_op}: {a} vs {b}");
                }
            }
        }
    }

    #[test]
    fn content_with_comments() {
        // It should be processed as usual but ignoring the comments
        let input = b"0.5 0.5 0.5 setrgbcolor
% This is a comment
100 100 moveto
(Hello, world!) show
% Another comment
";
        let out = content(test_span(input)).unwrap();
        let out_strict = content_strict(test_span(input)).unwrap();
        assert_eq!(out.operations.len(), out_strict.operations.len());
        assert_eq!(out.operations.len(), 3);
    }

    #[test]
    fn content_ending_in_a_comment_without_end_of_line() {
        let ops = content_strict(b"q Q\n%ODL-XObj_Content").unwrap().operations;
        assert_eq!(ops.len(), 2);
        assert_eq!(content_strict(b"%only a comment").unwrap().operations.len(), 0);
    }

    #[test]
    fn content_with_comment_followed_by_indented_line() {
        // A comment is equivalent to a single white-space character
        // (ISO 32000-2, 7.2.4), so a line starting with white space right
        // after a comment must not stop the parser (issue #535).
        let input = b"BT /F1 24 Tf
% comment
  100 100 Td (Hello World) Tj ET";
        let out = content(test_span(input)).unwrap();
        let out_strict = content_strict(test_span(input)).unwrap();
        assert_eq!(out.operations.len(), out_strict.operations.len());
        let ops: Vec<&str> = out.operations.iter().map(|o| &*o.operator).collect();
        assert_eq!(ops, vec!["BT", "Tf", "Td", "Tj", "ET"]);
    }

    #[test]
    fn inline_image_unknown_colorspace_skipped() {
        // Inline image with an unrecognized colorspace ("ICCBased" is not handled).
        // The parser should skip it and still parse the surrounding operations.
        let input = b"q 100 100 moveto
BI /W 2 /H 2 /CS /ICCBased /BPC 8
ID
\x00\x00\x00\x00\x00\x00\x00\x00\x00\x00\x00\x00
EI
(Hello) Tj Q";
        let out = content(test_span(input)).unwrap();
        // Should have: q, moveto, BI (skipped), Tj, Q = 5 operations
        let ops: Vec<&str> = out.operations.iter().map(|o| &*o.operator).collect();
        assert!(ops.contains(&"q"), "missing q, got: {:?}", ops);
        assert!(ops.contains(&"Tj"), "missing Tj, got: {:?}", ops);
        assert!(ops.contains(&"Q"), "missing Q, got: {:?}", ops);
    }

    #[test]
    fn inline_image() {
        let _ = env_logger::try_init();
        let input = b"BI /W 4 /H 4 /CS /RGB /BPC 8
ID
00000z0z00zzz00z0zzz0zzzEI aazazaazzzaazazzzazzz
EI";
        let out = super::inline_image(test_span(input)).unwrap().1;
        assert_eq!(&out.1, "BI");
        assert_eq!(
            &out.0[0].as_stream().unwrap().content,
            b"00000z0z00zzz00z0zzz0zzzEI aazazaazzzaazazzzazzz"
        )
    }

    #[test]
    fn xref_trailing_space_after_keyword() {
        // Some PDF generators emit "xref \n" with a trailing space.
        let input = b"xref \n0 3\n0000000000 65535 f \n0000000017 00000 n \n0000000081 00000 n \ntrailer\n<</Size 3/Root 1 0 R>>\nstartxref\n175\n%%EOF\n";
        match xref(test_span(input), false) {
            Ok((_, re)) => assert_eq!(re.entries.len(), 2),
            Err(err) => panic!("xref with trailing space should parse: {:?}", err),
        }
    }

    #[test]
    fn xref_entries_with_bare_eol_terminator() {
        // ISO 32000-1 s7.5.4 requires 20-byte entries, so the terminator is two bytes
        // (" \r", " \n" or "\r\n"). Many generators drop the padding space and emit
        // 19-byte entries ending in a bare "\n"; qpdf, pikepdf, PDFium and PDF.js all
        // accept these, so lenient parsing accepts them too.
        for (name, input) in [
            (
                "bare LF",
                &b"xref\n0 3\n0000000000 65535 f\n0000000017 00000 n\n0000000081 00000 n\ntrailer\n<</Size 3/Root 1 0 R>>\n"[..],
            ),
            (
                "bare CR",
                &b"xref\n0 3\n0000000000 65535 f\r0000000017 00000 n\r0000000081 00000 n\rtrailer\n<</Size 3/Root 1 0 R>>\n"[..],
            ),
        ] {
            match xref(test_span(input), false) {
                Ok((_, re)) => assert_eq!(re.entries.len(), 2, "{name} should yield both normal entries"),
                Err(err) => panic!("19-byte entries ({name}) should parse when lenient: {err:?}"),
            }
        }
    }

    #[test]
    fn xref_entries_with_bare_eol_rejected_when_strict() {
        // The 19-byte form is non-conforming, so strict mode must keep rejecting it.
        // At this level the rejection is indirect: the entries simply are not recognised,
        // leaving an empty section whose unconsumed lines then displace `trailer`. Assert
        // both halves -- the empty table here, and the document-level failure below.
        let input =
            b"xref\n0 3\n0000000000 65535 f\n0000000017 00000 n\n0000000081 00000 n\ntrailer\n<</Size 3/Root 1 0 R>>\n";
        if let Ok((_, re)) = xref(test_span(input), true) {
            assert_eq!(re.entries.len(), 0, "strict must not accept 19-byte entries");
        }

        // The contract that matters to callers: a document with 19-byte entries loads
        // leniently and is refused under `LoadOptions::strict`. The 20-byte build of the
        // very same document is the control -- it must load in *both* modes, so that the
        // strict rejection below is attributable to the terminator and nothing else.
        let load = |bytes: &[u8], strict: bool| {
            crate::Document::load_mem_with_options(
                bytes,
                crate::LoadOptions {
                    strict,
                    ..Default::default()
                },
            )
        };

        for (name, term, strict_should_load) in [("19-byte", "\n", false), ("20-byte", " \n", true)] {
            let header = "%PDF-1.7\n";
            let obj1 = "1 0 obj\n<< /Type /Catalog /Pages 2 0 R >>\nendobj\n";
            let obj2 = "2 0 obj\n<< /Type /Pages /Kids [3 0 R] /Count 1 >>\nendobj\n";
            let obj3 = "3 0 obj\n<< /Type /Page /Parent 2 0 R /MediaBox [0 0 200 200] >>\nendobj\n";
            let o1 = header.len();
            let o2 = o1 + obj1.len();
            let o3 = o2 + obj2.len();
            let body = format!("{header}{obj1}{obj2}{obj3}");
            let xref_pos = body.len();
            let doc = format!(
                "{body}xref\n0 4\n0000000000 65535 f{term}{o1:010} 00000 n{term}{o2:010} 00000 n{term}\
                 {o3:010} 00000 n{term}trailer\n<< /Size 4 /Root 1 0 R >>\nstartxref\n{xref_pos}\n%%EOF\n"
            );

            assert!(
                load(doc.as_bytes(), false).is_ok(),
                "{name} entries should load when lenient"
            );
            assert_eq!(
                load(doc.as_bytes(), true).is_ok(),
                strict_should_load,
                "{name} entries under strict parsing"
            );
        }
    }

    #[test]
    fn xref_entries_with_conforming_terminators() {
        // The three 20-byte terminators of s7.5.4 must keep parsing in both modes. In
        // particular the bare-CR alternative must not match the CR of a "\r\n" pair and
        // strand its LF, which would break the following entry.
        for (name, input) in [
            (
                "SP LF",
                &b"xref\n0 3\n0000000000 65535 f \n0000000017 00000 n \n0000000081 00000 n \ntrailer\n<</Size 3/Root 1 0 R>>\n"[..],
            ),
            (
                "SP CR",
                &b"xref\n0 3\n0000000000 65535 f \r0000000017 00000 n \r0000000081 00000 n \rtrailer\n<</Size 3/Root 1 0 R>>\n"[..],
            ),
            (
                "CR LF",
                &b"xref\n0 3\n0000000000 65535 f\r\n0000000017 00000 n\r\n0000000081 00000 n\r\ntrailer\n<</Size 3/Root 1 0 R>>\n"[..],
            ),
        ] {
            for strict in [false, true] {
                match xref(test_span(input), strict) {
                    Ok((_, re)) => assert_eq!(re.entries.len(), 2, "{name} (strict={strict}) lost an entry"),
                    Err(err) => panic!("conforming {name} entries should parse (strict={strict}): {err:?}"),
                }
            }
        }
    }

    #[test]
    fn xref_subsection_start_near_usize_max_is_skipped() {
        // A subsection header's start is read straight from the file, so it is untrusted.
        // A start of usize::MAX made `start + index` overflow: a panic wherever overflow
        // checks are on (a denial of service for any consumer parsing untrusted PDFs), and
        // a silent wrap to object 0 where they are not.
        let input = &b"xref\n18446744073709551615 2\n0000000000 65535 f \n0000000009 00000 n \ntrailer\n<</Size 2/Root 1 0 R>>\n"[..];
        for strict in [false, true] {
            match xref(test_span(input), strict) {
                Ok((_, re)) => assert!(
                    re.entries.is_empty(),
                    "unrepresentable object number was inserted (strict={strict}): {:?}",
                    re.entries
                ),
                Err(err) => panic!("xref should still parse (strict={strict}): {err:?}"),
            }
        }
    }

    #[test]
    fn xref_subsection_start_beyond_u32_does_not_displace_entries() {
        // Object numbers are u32, but the subsection start is parsed as usize and was cast
        // with `as u32`. A start above u32::MAX truncated into a valid-looking number --
        // 4294967297 becomes 1 -- silently overwriting a legitimate entry with an arbitrary
        // offset. No overflow occurs here, so a checked add alone would not catch it.
        let input = &b"xref\n0 2\n0000000000 65535 f \n0000000009 00000 n \n4294967297 1\n0000000999 00000 n \ntrailer\n<</Size 2/Root 1 0 R>>\n"[..];
        for strict in [false, true] {
            match xref(test_span(input), strict) {
                Ok((_, re)) => {
                    assert_eq!(
                        re.entries.len(),
                        1,
                        "(strict={strict}) unexpected entries: {:?}",
                        re.entries
                    );
                    assert!(
                        matches!(
                            re.get(1),
                            Some(XrefEntry::Normal {
                                offset: 9,
                                generation: 0
                            })
                        ),
                        "entry for object 1 was displaced (strict={strict}): {:?}",
                        re.get(1)
                    );
                }
                Err(err) => panic!("xref should still parse (strict={strict}): {err:?}"),
            }
        }
    }

    #[test]
    fn startxref_trailing_space_after_keyword() {
        // Some PDF generators emit "startxref \n" with a trailing space.
        let input = b"startxref \n135738\n%%EOF\n";
        match xref_start(test_span(input)) {
            Some(num) => assert_eq!(num, 135738),
            None => panic!("startxref with trailing space should parse"),
        }
    }

    #[test]
    fn content_silently_truncates_corrupted_data() {
        // Corrupted data with unterminated string literal
        let data = b"q 1 0 0 1 10 10 cm (corrupted Q";

        let content = content(data).unwrap();

        // Operations before the corruption returned without an error.
        // Trailing Q was silently dropped.
        assert_eq!(content.operations.len(), 2);
        assert_eq!(content.operations[0].operator, "q");
        assert_eq!(content.operations[1].operator, "cm");
    }

    #[test]
    fn content_strict_rejects_corrupted_data() {
        let data = b"q 1 0 0 1 10 10 cm (corrupted Q";
        assert!(content_strict(data).is_err());
    }

    fn on_big_stack(f: impl FnOnce() + Send + 'static) {
        std::thread::Builder::new()
            .stack_size(64 * 1024 * 1024)
            .spawn(f)
            .unwrap()
            .join()
            .unwrap();
    }

    #[test]
    fn deeply_nested_array_is_rejected() {
        on_big_stack(|| {
            let depth = 200_000;
            let mut input = Vec::with_capacity(depth * 2);
            input.extend(std::iter::repeat_n(b'[', depth));
            input.extend(std::iter::repeat_n(b']', depth));
            let result = _direct_object(crate::reader::MAX_NESTING_DEPTH)(input.as_slice());
            assert!(result.is_err());
        });
    }

    #[test]
    fn deeply_nested_dictionary_is_rejected() {
        on_big_stack(|| {
            let depth = 200_000;
            let mut input = Vec::with_capacity(depth * 6);
            for _ in 0..depth {
                input.extend_from_slice(b"<</K ");
            }
            for _ in 0..depth {
                input.extend_from_slice(b">>");
            }
            let result = _direct_object(crate::reader::MAX_NESTING_DEPTH)(input.as_slice());
            assert!(result.is_err());
        });
    }

    #[test]
    fn modestly_nested_array_still_parses() {
        let input = b"[[[[[1]]]]]";
        let obj = _direct_object(crate::reader::MAX_NESTING_DEPTH)(test_span(input));
        assert!(obj.is_ok());
    }

    #[test]
    fn empty_indirect_object_is_null_in_lenient_mode() {
        let header = "%PDF-1.7\n";
        let o1 = "1 0 obj\n<< /Type /Catalog /Pages 2 0 R /Extra 3 0 R >>\nendobj\n";
        let o2 = "2 0 obj\n<< /Type /Pages /Kids [] /Count 0 >>\nendobj\n";
        let o3 = "3 0 obj\nendobj\n";
        let p1 = header.len();
        let p2 = p1 + o1.len();
        let p3 = p2 + o2.len();
        let body = format!("{header}{o1}{o2}{o3}");
        let xref = body.len();
        let pdf = format!(
            "{body}xref\n0 4\n0000000000 65535 f \n{p1:010} 00000 n \n{p2:010} 00000 n \n{p3:010} 00000 n \ntrailer\n<< /Size 4 /Root 1 0 R >>\nstartxref\n{xref}\n%%EOF\n"
        );
        let doc = crate::Document::load_mem(pdf.as_bytes()).expect("lenient load");
        assert_eq!(doc.get_object((3, 0)).unwrap(), &Object::Null);

        let strict = crate::Document::load_mem_with_options(
            pdf.as_bytes(),
            crate::LoadOptions {
                strict: true,
                ..Default::default()
            },
        );
        assert!(strict.is_err());
    }

    #[test]
    fn fast_literal_string_matches_reference() {
        let cases: &[&[u8]] = &[
            b"()",
            b"(Hello world)",
            b"(nested (a (b) c) parens)",
            b"(escapes \\n\\r\\t\\b\\f\\\\\\(\\)\\x)",
            b"(octal \\0 \\7 \\77 \\101 \\401 \\3778)",
            b"(line\\\ncont\\\r\ncont2\\\rcont3)",
            b"(eols \r\n and \r and \n)",
            b"(unclosed",
            b"(trailing \\",
            b"not a string",
        ];
        for &c in cases {
            let got = literal_string(c);
            let want = reference_literal_string(c);
            assert_eq!(got.is_ok(), want.is_ok(), "case {:?}", String::from_utf8_lossy(c));
            if let (Ok((gr, gv)), Ok((wr, wv))) = (got, want) {
                assert_eq!((gr, gv), (wr, wv), "case {:?}", String::from_utf8_lossy(c));
            }
        }
    }

    #[test]
    fn single_pass_number_matches_reference_real_and_int() {
        let cases: &[&[u8]] = &[
            b"0 ",
            b"-0 ",
            b"+0 ",
            b"42 ",
            b"-123456789012345678 ",
            b"0000000000000000000042 ",
            b"-9223372036854775808 ",
            b"9223372036854775807 ",
            b"999999999999999999999 ",
            b"0.0 ",
            b"-0.0 ",
            b"+0.0 ",
            b".0 ",
            b"0. ",
            b"-0. ",
            b"-.0 ",
            b".5 ",
            b"-.25 ",
            b"123.456 ",
            b"0.000000000000001 ",
            b"0.0000000000000001 ",
            b"00000000000000001.5 ",
            b"1.5000000000000000 ",
            b"123456789012345.0 ",
            b"1234567890123456.5 ",
            b". ",
            b"-. ",
            b"+ ",
        ];
        for &c in cases {
            let got = number_with(c, None);
            let want_real = real(c).map(|(r, v)| (r, Object::Real(v)));
            let want = want_real.or_else(|_| integer(c).map(|(r, v)| (r, Object::Integer(v))));
            assert_eq!(got.is_ok(), want.is_ok(), "case {:?}", String::from_utf8_lossy(c));
            if let (Ok((gr, gv)), Ok((wr, wv))) = (got, want) {
                assert_eq!(gr, wr, "rest {:?}", String::from_utf8_lossy(c));
                match (gv, wv) {
                    (Object::Real(a), Object::Real(b)) => {
                        assert_eq!(a.to_bits(), b.to_bits(), "real bits {:?}", String::from_utf8_lossy(c));
                    }
                    (a, b) => assert_eq!(a, b, "val {:?}", String::from_utf8_lossy(c)),
                }
            }
        }
    }

    #[test]
    fn inline_image_accepts_ei_immediately_after_filter_eod() {
        // DCTDecode ending with JPEG EOI (0xFF 0xD9) directly followed by EI\n and another image.
        let mut stream = Vec::new();
        stream.extend_from_slice(b"q BI /W 1 /H 1 /BPC 8 /CS /G /F /DCTDecode ID ");
        stream.extend_from_slice(&[0xFF, 0xD8, 0x00, 0x01, 0x02, 0x03, 0x04, 0x05, 0xFF, 0xD9]);
        stream.extend_from_slice(b"EI\nQ q BI /W 1 /H 1 /BPC 8 /CS /G /F /A85 ID 87cURD]j7BEbo80~>EI\nQ ");
        stream.extend_from_slice(b"BI /W 1 /H 1 /BPC 8 /CS /G /F [/AHx] ID 80>EI");

        let ops = crate::content::Operations::decode_strict(&stream).expect("strict decode");
        let bi_payloads: Vec<&[u8]> = ops
            .iter()
            .filter(|op| op.operator == "BI")
            .map(|op| op.operands[0].as_stream().unwrap().content.as_slice())
            .collect();
        assert_eq!(bi_payloads.len(), 3);
        assert_eq!(
            bi_payloads[0],
            &[0xFF, 0xD8, 0x00, 0x01, 0x02, 0x03, 0x04, 0x05, 0xFF, 0xD9]
        );
        assert_eq!(bi_payloads[1], b"87cURD]j7BEbo80~>");
        assert_eq!(bi_payloads[2], b"80>");

        // Fast streaming parser must produce identical payloads and operator sequence.
        let mut fast_ops: Vec<&str> = Vec::new();
        let mut fast_payloads: Vec<Vec<u8>> = Vec::new();
        content_strict_each_fast(&stream, |op| -> Result<(), ()> {
            match op {
                crate::content::FastOp::InlineImage(img) => {
                    fast_ops.push("BI");
                    fast_payloads.push(img.data.to_vec());
                }
                crate::content::FastOp::General(g) if g.operator == "BI" => {
                    fast_ops.push("BI");
                    fast_payloads.push(g.operands[0].as_stream().unwrap().content.clone());
                }
                crate::content::FastOp::General(g) => fast_ops.push(match g.operator.as_ref() {
                    "q" => "q",
                    "Q" => "Q",
                    _ => "?",
                }),
                crate::content::FastOp::Numeric { operator, .. } => fast_ops.push(operator),
            }
            Ok(())
        })
        .expect("fast streaming decode");
        assert_eq!(fast_ops, vec!["q", "BI", "Q", "q", "BI", "Q", "BI"]);
        assert_eq!(fast_payloads.len(), 3);
        assert_eq!(fast_payloads[0], bi_payloads[0]);
        assert_eq!(fast_payloads[1], bi_payloads[1]);
        assert_eq!(fast_payloads[2], bi_payloads[2]);
    }
}
