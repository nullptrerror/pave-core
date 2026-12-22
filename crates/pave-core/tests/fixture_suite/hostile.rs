// Copyright 2026 Matias Miranda Noriega (NullPtrError)
// SPDX-License-Identifier: MPL-2.0

//! Damaged copies of the fixtures, to find numbers that drive memory, time, or a panic. A kind of
//! number is an entry such as `/Table /RowSpan`, an operand such as the second one of `Td`, or a
//! number in a CMap or a calculator function.

use lopdf::content::Content;
use lopdf::{Dictionary, Document, Object, ObjectId, Stream};
use std::collections::HashSet;

const INTEGERS: [i64; 7] = [
    i64::MAX,
    i64::MIN,
    4_294_967_295,
    2_000_000_000,
    1_000_000,
    -1,
    0,
];
const REALS: [f64; 4] = [1e38, -1e38, 1e-38, 0.5];
const CODES: [&str; 3] = ["<00000000>", "<FFFFFFFF>", "<FFFF>"];

#[derive(Clone)]
enum Step {
    Key(Vec<u8>),
    Index(usize),
}

enum Place {
    /// A number in an object, by the steps that lead to it.
    Entry(ObjectId, Vec<Step>),
    /// An operand in a content stream: operation, then operand.
    Operand(ObjectId, usize, usize),
    /// A token of a CMap or a calculator function, by its byte range.
    Token(ObjectId, std::ops::Range<usize>),
}

fn dictionary(object: &Object) -> Option<&Dictionary> {
    match object {
        Object::Dictionary(dict) => Some(dict),
        Object::Stream(stream) => Some(&stream.dict),
        _ => None,
    }
}

/// Collects the numbers below `object`. `name` says what they are, without list positions past the
/// first few, so that the same entry in many files counts once.
fn entries(object: &Object, name: &str, steps: &mut Vec<Step>, out: &mut Vec<(String, Vec<Step>)>) {
    if let Some(dict) = dictionary(object) {
        let kind = [b"Type".as_slice(), b"Subtype", b"S", b"O"]
            .iter()
            .filter_map(|key| dict.get(key).ok()?.as_name().ok())
            .map(|name| String::from_utf8_lossy(name).into_owned())
            .collect::<Vec<_>>()
            .join(" ");
        let name = if kind.is_empty() { name } else { &kind };
        for (key, value) in dict.iter() {
            steps.push(Step::Key(key.clone()));
            let name = format!("{name}/{}", String::from_utf8_lossy(key));
            entries(value, &name, steps, out);
            steps.pop();
        }
        return;
    }
    match object {
        Object::Array(items) => {
            for (i, item) in items.iter().enumerate() {
                steps.push(Step::Index(i));
                entries(item, &format!("{name}[{}]", i.min(6)), steps, out);
                steps.pop();
            }
        }
        Object::Integer(_) | Object::Real(_) => out.push((name.to_string(), steps.clone())),
        _ => {}
    }
}

fn plain(stream: &Stream) -> Vec<u8> {
    stream
        .get_plain_content_with_limit(1 << 20)
        .unwrap_or_default()
}

fn is_program(text: &[u8]) -> bool {
    text.starts_with(b"{") || text.windows(9).any(|w| w == b"begincmap")
}

/// Every place in `doc` that holds a number of a kind not in `seen`.
fn places(doc: &Document, seen: &mut HashSet<String>) -> Vec<(String, Place)> {
    let mut out = Vec::new();
    let mut add = |name: String, place: Place| {
        if seen.insert(name.clone()) {
            out.push((name, place));
        }
    };
    for (&id, object) in &doc.objects {
        let mut found = Vec::new();
        entries(object, "", &mut Vec::new(), &mut found);
        for (name, steps) in found {
            add(name, Place::Entry(id, steps));
        }
        let Object::Stream(stream) = object else {
            continue;
        };
        let text = plain(stream);
        if is_program(&text) {
            let mut at = 0;
            let mut previous = String::new();
            for token in text.split(|b| b.is_ascii_whitespace() || b"{}[]".contains(b)) {
                let range = at..at + token.len();
                at = range.end + 1;
                let word = String::from_utf8_lossy(token).into_owned();
                if word.parse::<f64>().is_ok() || (word.starts_with('<') && word.ends_with('>')) {
                    previous.push('#');
                    add(format!("program {previous}"), Place::Token(id, range));
                } else if !word.is_empty() {
                    previous = word;
                }
            }
        } else if let Ok(content) = Content::decode(&text) {
            for (i, operation) in content.operations.iter().enumerate() {
                for (k, operand) in operation.operands.iter().enumerate() {
                    if matches!(operand, Object::Integer(_) | Object::Real(_)) {
                        let name = format!("operand {} {k}", operation.operator);
                        add(name, Place::Operand(id, i, k));
                    }
                }
            }
        }
    }
    out
}

fn target<'a>(object: &'a mut Object, steps: &[Step]) -> &'a mut Object {
    steps.iter().fold(object, |object, step| match step {
        Step::Key(key) => match object {
            Object::Dictionary(dict) => dict.get_mut(key),
            Object::Stream(stream) => stream.dict.get_mut(key),
            _ => unreachable!("a key leads into a dictionary"),
        }
        .expect("the key exists"),
        Step::Index(i) => &mut object.as_array_mut().expect("an index leads into a list")[*i],
    })
}

fn stream_mut(doc: &mut Document, id: ObjectId) -> &mut Stream {
    doc.objects
        .get_mut(&id)
        .and_then(|object| object.as_stream_mut().ok())
        .expect("the stream exists")
}

fn save(mut doc: Document) -> Vec<u8> {
    let mut bytes = Vec::new();
    doc.save_to(&mut bytes).expect("a changed fixture saves");
    bytes
}

/// Builds the file of a case.
type Build<'a> = &'a dyn Fn() -> Vec<u8>;

/// Calls `visit` with the name and the file of each case: one number of a synthetic fixture replaced
/// by an extreme value. Without `all`, each kind of number is tried in the first fixture that has it.
pub fn cases(all: bool, visit: &mut dyn FnMut(String, Build)) {
    let mut seen = HashSet::new();
    for fixture in super::all() {
        if all {
            seen.clear();
        }
        let Ok(doc) = Document::load_mem(&(fixture.build)()) else {
            continue;
        };
        let numbers = INTEGERS
            .iter()
            .map(|&n| Object::Integer(n))
            .chain(REALS.iter().map(|&n| Object::Real(n)))
            .collect::<Vec<_>>();
        for (name, place) in places(&doc, &mut seen) {
            let title =
                |value: &dyn std::fmt::Debug| format!("{}: {name} = {value:?}", fixture.name);
            match &place {
                Place::Entry(id, steps) => {
                    for number in &numbers {
                        visit(title(number), &|| {
                            let mut doc = doc.clone();
                            let object = doc.objects.get_mut(id).expect("the object exists");
                            *target(object, steps) = number.clone();
                            save(doc)
                        });
                    }
                }
                Place::Operand(id, operation, operand) => {
                    for number in &numbers {
                        visit(title(number), &|| {
                            let mut doc = doc.clone();
                            let stream = stream_mut(&mut doc, *id);
                            let mut content = Content::decode(&plain(stream)).expect("decodes");
                            content.operations[*operation].operands[*operand] = number.clone();
                            stream.set_plain_content(content.encode().expect("encodes"));
                            save(doc)
                        });
                    }
                }
                Place::Token(id, range) => {
                    for text in CODES.into_iter().chain(["4294967295", "-1", "1e38"]) {
                        visit(title(&text), &|| {
                            let mut doc = doc.clone();
                            let stream = stream_mut(&mut doc, *id);
                            let mut program = plain(stream);
                            program.splice(range.clone(), text.bytes());
                            stream.set_plain_content(program);
                            save(doc)
                        });
                    }
                }
            }
        }
    }
}
