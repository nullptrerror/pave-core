// Copyright 2026 Matias Miranda Noriega (NullPtrError)
// SPDX-License-Identifier: MPL-2.0

//! JSON values as compact bytes.
//!
//! A content leaf has some eighty fields; as `serde_json::Value`s every one is an allocation
//! or more, made, read once and freed. Encoded, a value is a run of bytes in a buffer:
//! `encode` writes a `Value`, `encode_serialize` anything serde can write (the same bytes
//! as `encode` of its `serde_json::to_value`, without making the `Value`), `decode` reads
//! one back.
//!
//! The encoding: a tag byte, then
//! 0 null, 1 false, 2 true; 3 an unsigned integer below 256 (one byte); 4 another unsigned
//! integer, 5 a negative one, 6 a float (eight bytes each, little-endian); 7 a string (u32
//! length, UTF-8 bytes); 8 an array (u32 count, the items); 9 an object (u32 count, then per
//! entry, in key order, the key as u32 length and bytes, and its value). The three kinds of
//! number stay what they are: 1 is not 1.0, and -0.0 keeps its sign.
use serde::ser::{self, Serialize};
use serde_json::{Map, Number, Value};
use std::collections::BTreeMap;

pub(crate) fn length(n: usize, out: &mut Vec<u8>) {
    out.extend_from_slice(&(n as u32).to_le_bytes());
}

pub(crate) fn unsigned(u: u64, out: &mut Vec<u8>) {
    if u < 256 {
        out.push(3);
        out.push(u as u8);
    } else {
        out.push(4);
        out.extend_from_slice(&u.to_le_bytes());
    }
}

pub(crate) fn signed(i: i64, out: &mut Vec<u8>) {
    if i >= 0 {
        unsigned(i as u64, out);
    } else {
        out.push(5);
        out.extend_from_slice(&i.to_le_bytes());
    }
}

/// (A float that is not finite is null, as in a `Value`.)
pub(crate) fn float(f: f64, out: &mut Vec<u8>) {
    if f.is_finite() {
        out.push(6);
        out.extend_from_slice(&f.to_bits().to_le_bytes());
    } else {
        out.push(0);
    }
}

pub(crate) fn string(s: &str, out: &mut Vec<u8>) {
    out.push(7);
    length(s.len(), out);
    out.extend_from_slice(s.as_bytes());
}

/// Compact binary encoding (tag 10) for finite `[f64; 2]` subpath lists (`16` bytes/point vs
/// `23` bytes/point for generic nested arrays). Returns `false` without mutating `out` if any
/// coordinate is non-finite so callers can fall back to generic array encoding.
pub(crate) fn encode_packed_subpaths(subpaths: &[Vec<[f64; 2]>], out: &mut Vec<u8>) -> bool {
    let start = out.len();
    let total_pts: usize = subpaths.iter().map(Vec::len).sum();
    out.reserve(5 + subpaths.len() * 4 + total_pts * 16);
    out.push(10);
    length(subpaths.len(), out);
    for sub in subpaths {
        length(sub.len(), out);
        for &[x, y] in sub {
            if !x.is_finite() || !y.is_finite() {
                out.truncate(start);
                return false;
            }
            out.extend_from_slice(&x.to_bits().to_le_bytes());
            out.extend_from_slice(&y.to_bits().to_le_bytes());
        }
    }
    true
}

/// Compact binary encoding (tag 11) for raw bytes that decode as a lowercase hex `Value::String`.
pub(crate) fn hex_bytes(data: &[u8], out: &mut Vec<u8>) {
    out.reserve(5 + data.len());
    out.push(11);
    length(data.len(), out);
    out.extend_from_slice(data);
}

/// Writes a value's bytes.
pub fn encode(value: &Value, out: &mut Vec<u8>) {
    match value {
        Value::Null => out.push(0),
        Value::Bool(false) => out.push(1),
        Value::Bool(true) => out.push(2),
        Value::Number(n) => {
            if let Some(u) = n.as_u64() {
                unsigned(u, out);
            } else if let Some(i) = n.as_i64() {
                out.push(5);
                out.extend_from_slice(&i.to_le_bytes());
            } else {
                out.push(6);
                out.extend_from_slice(&n.as_f64().unwrap_or(0.).to_bits().to_le_bytes());
            }
        }
        Value::String(s) => string(s, out),
        Value::Array(items) => {
            out.push(8);
            length(items.len(), out);
            for item in items {
                encode(item, out);
            }
        }
        Value::Object(map) => {
            out.push(9);
            length(map.len(), out);
            for (key, item) in map {
                length(key.len(), out);
                out.extend_from_slice(key.as_bytes());
                encode(item, out);
            }
        }
    }
}

/// Reads one value's bytes from the front of `bytes`.
pub fn decode(bytes: &mut &[u8]) -> Value {
    fn take<'a>(bytes: &mut &'a [u8], n: usize) -> &'a [u8] {
        let (head, rest) = bytes.split_at(n);
        *bytes = rest;
        head
    }
    fn length(bytes: &mut &[u8]) -> usize {
        u32::from_le_bytes(take(bytes, 4).try_into().unwrap()) as usize
    }
    fn string(bytes: &mut &[u8]) -> String {
        let n = length(bytes);
        String::from_utf8_lossy(take(bytes, n)).into_owned()
    }
    match take(bytes, 1)[0] {
        0 => Value::Null,
        1 => Value::Bool(false),
        2 => Value::Bool(true),
        3 => Value::Number(Number::from(take(bytes, 1)[0] as u64)),
        4 => Value::Number(Number::from(u64::from_le_bytes(
            take(bytes, 8).try_into().unwrap(),
        ))),
        5 => Value::Number(Number::from(i64::from_le_bytes(
            take(bytes, 8).try_into().unwrap(),
        ))),
        6 => Number::from_f64(f64::from_bits(u64::from_le_bytes(
            take(bytes, 8).try_into().unwrap(),
        )))
        .map_or(Value::Null, Value::Number),
        7 => Value::String(string(bytes)),
        8 => {
            let n = length(bytes);
            Value::Array((0..n).map(|_| decode(bytes)).collect())
        }
        9 => {
            let n = length(bytes);
            let mut map = Map::new();
            for _ in 0..n {
                let key = string(bytes);
                map.insert(key, decode(bytes));
            }
            Value::Object(map)
        }
        10 => {
            let n_subs = length(bytes);
            let mut subs = Vec::with_capacity(n_subs);
            for _ in 0..n_subs {
                let n_pts = length(bytes);
                let mut pts = Vec::with_capacity(n_pts);
                for _ in 0..n_pts {
                    let x = f64::from_bits(u64::from_le_bytes(take(bytes, 8).try_into().unwrap()));
                    let y = f64::from_bits(u64::from_le_bytes(take(bytes, 8).try_into().unwrap()));
                    pts.push(Value::Array(vec![
                        Number::from_f64(x).map_or(Value::Null, Value::Number),
                        Number::from_f64(y).map_or(Value::Null, Value::Number),
                    ]));
                }
                subs.push(Value::Array(pts));
            }
            Value::Array(subs)
        }
        _ => {
            const DIGITS: &[u8; 16] = b"0123456789abcdef";
            let n = length(bytes);
            let raw = take(bytes, n);
            let mut out = String::with_capacity(n * 2);
            for &b in raw {
                out.push(DIGITS[(b >> 4) as usize] as char);
                out.push(DIGITS[(b & 15) as usize] as char);
            }
            Value::String(out)
        }
    }
}

/// An encoded value read where it lies, without making its `Value` (`decode` does): what
/// the `Value` would answer, for the readers here.
#[derive(Clone, Copy, Debug)]
pub struct View<'a>(&'a [u8]);

impl<'a> View<'a> {
    /// The value at the front of `bytes`.
    pub fn new(bytes: &'a [u8]) -> View<'a> {
        View(bytes)
    }

    fn tag(self) -> u8 {
        self.0[0]
    }

    fn length_at(self, at: usize) -> usize {
        u32::from_le_bytes(self.0[at..at + 4].try_into().unwrap()) as usize
    }

    /// The bytes the value takes.
    fn size(self) -> usize {
        match self.tag() {
            0..=2 => 1,
            3 => 2,
            4..=6 => 9,
            7 => 5 + self.length_at(1),
            8 => {
                let mut at = 5;
                for _ in 0..self.length_at(1) {
                    at += View(&self.0[at..]).size();
                }
                at
            }
            9 => {
                let mut at = 5;
                for _ in 0..self.length_at(1) {
                    at += 4 + self.length_at(at);
                    at += View(&self.0[at..]).size();
                }
                at
            }
            10 => {
                let mut at = 5;
                for _ in 0..self.length_at(1) {
                    let pts = self.length_at(at);
                    at += 4 + pts * 16;
                }
                at
            }
            _ => 5 + self.length_at(1),
        }
    }

    pub fn is_null(self) -> bool {
        self.tag() == 0 || (self.tag() == 6 && !self.float().is_finite())
    }
    fn float(self) -> f64 {
        f64::from_bits(u64::from_le_bytes(self.0[1..9].try_into().unwrap()))
    }
    pub fn as_bool(self) -> Option<bool> {
        match self.tag() {
            1 => Some(false),
            2 => Some(true),
            _ => None,
        }
    }
    pub fn as_u64(self) -> Option<u64> {
        match self.tag() {
            3 => Some(self.0[1] as u64),
            4 => Some(u64::from_le_bytes(self.0[1..9].try_into().unwrap())),
            _ => None,
        }
    }
    pub fn as_i64(self) -> Option<i64> {
        match self.tag() {
            3 | 4 => self.as_u64().and_then(|u| i64::try_from(u).ok()),
            5 => Some(i64::from_le_bytes(self.0[1..9].try_into().unwrap())),
            _ => None,
        }
    }
    pub fn as_f64(self) -> Option<f64> {
        match self.tag() {
            3 | 4 => self.as_u64().map(|u| u as f64),
            5 => self.as_i64().map(|i| i as f64),
            6 => Some(self.float()).filter(|f| f.is_finite()),
            _ => None,
        }
    }
    pub fn is_number(self) -> bool {
        self.as_f64().is_some()
    }
    pub fn as_str(self) -> Option<&'a str> {
        if self.tag() == 7 {
            std::str::from_utf8(&self.0[5..5 + self.length_at(1)]).ok()
        } else {
            None
        }
    }

    /// An array's items.
    pub fn items(self) -> Option<ViewItems<'a>> {
        (self.tag() == 8).then(|| ViewItems {
            rest: &self.0[5..],
            left: self.length_at(1),
            read: false,
        })
    }

    /// Compact binary subpath list (`tag == 10`), yielding one point iterator per subpath.
    pub fn packed_subpaths(self) -> Option<PackedSubpaths<'a>> {
        (self.tag() == 10).then(|| PackedSubpaths {
            rest: &self.0[5..],
            left: self.length_at(1),
        })
    }

    /// Raw binary bytes stored with `tag == 11` (decodes to lowercase hex `Value::String`).
    pub fn hex_bytes(self) -> Option<&'a [u8]> {
        (self.tag() == 11).then(|| &self.0[5..5 + self.length_at(1)])
    }

    /// Decodes this view into an owned `serde_json::Value`.
    pub fn to_value(self) -> Value {
        let mut b = self.0;
        decode(&mut b)
    }

    /// An object's field (the last of the name, as in a `Value`).
    pub fn get(self, key: &str) -> Option<View<'a>> {
        if self.tag() != 9 {
            return None;
        }
        let (mut at, mut found) = (5, None);
        let count = self.length_at(1);
        for i in 0..count {
            let n = self.length_at(at);
            let name = &self.0[at + 4..at + 4 + n];
            at += 4 + n;
            let value = View(&self.0[at..]);
            if name == key.as_bytes() {
                found = Some(value);
            }
            // (Nothing follows the last entry: its size is not needed.)
            if i + 1 < count {
                at += value.size();
            }
        }
        found
    }
}

/// The items of an encoded array (`View::items`). An item is stepped over only on the way to
/// the next (finding where an item ends means reading all of it): the last item read, as by
/// `last`, is never.
#[derive(Clone, Debug)]
pub struct ViewItems<'a> {
    rest: &'a [u8],
    left: usize,
    read: bool,
}

impl<'a> Iterator for ViewItems<'a> {
    type Item = View<'a>;
    fn next(&mut self) -> Option<View<'a>> {
        if self.left == 0 {
            return None;
        }
        // (`rest` starts with the item read before, if any.)
        if self.read {
            self.rest = &self.rest[View(self.rest).size()..];
        }
        self.read = true;
        self.left -= 1;
        Some(View(self.rest))
    }
    fn size_hint(&self) -> (usize, Option<usize>) {
        (self.left, Some(self.left))
    }
}

impl ExactSizeIterator for ViewItems<'_> {}

/// Iterator over subpaths encoded in compact binary format (`tag == 10`).
#[derive(Clone, Debug)]
pub struct PackedSubpaths<'a> {
    rest: &'a [u8],
    left: usize,
}

impl<'a> Iterator for PackedSubpaths<'a> {
    type Item = PackedPoints<'a>;
    #[inline]
    fn next(&mut self) -> Option<PackedPoints<'a>> {
        if self.left == 0 {
            return None;
        }
        let n_pts = u32::from_le_bytes(self.rest[..4].try_into().unwrap()) as usize;
        let byte_len = n_pts * 16;
        let pts = &self.rest[4..4 + byte_len];
        self.rest = &self.rest[4 + byte_len..];
        self.left -= 1;
        Some(PackedPoints { bytes: pts })
    }
    fn size_hint(&self) -> (usize, Option<usize>) {
        (self.left, Some(self.left))
    }
}

impl ExactSizeIterator for PackedSubpaths<'_> {}

/// Iterator over `[f64; 2]` vertices inside one compact subpath.
#[derive(Clone, Debug)]
pub struct PackedPoints<'a> {
    bytes: &'a [u8],
}

impl PackedPoints<'_> {
    #[inline]
    pub fn len(&self) -> usize {
        self.bytes.len() / 16
    }

    #[inline]
    pub fn is_empty(&self) -> bool {
        self.bytes.is_empty()
    }
}

impl Iterator for PackedPoints<'_> {
    type Item = [f64; 2];
    #[inline]
    fn next(&mut self) -> Option<[f64; 2]> {
        if self.bytes.len() < 16 {
            return None;
        }
        let x = f64::from_bits(u64::from_le_bytes(self.bytes[0..8].try_into().unwrap()));
        let y = f64::from_bits(u64::from_le_bytes(self.bytes[8..16].try_into().unwrap()));
        self.bytes = &self.bytes[16..];
        Some([x, y])
    }
    fn size_hint(&self) -> (usize, Option<usize>) {
        let n = self.len();
        (n, Some(n))
    }
}

impl ExactSizeIterator for PackedPoints<'_> {}

/// Writes the bytes `encode` writes for `serde_json::to_value(value)` (null if that fails),
/// without making the `Value`.
pub fn encode_serialize<T: Serialize + ?Sized>(value: &T, out: &mut Vec<u8>) {
    let start = out.len();
    if value.serialize(Writer { out: &mut *out }).is_err() {
        // (What the writer does not take, `serde_json` does: rare kinds of map keys, say.)
        out.truncate(start);
        encode(&serde_json::to_value(value).unwrap_or(Value::Null), out);
    }
}

/// A field name of a `Record`: most are the walker's own, written as they are.
#[derive(Clone, Debug)]
pub enum Key {
    Static(&'static str),
    Owned(Box<str>),
}

impl Key {
    pub fn as_str(&self) -> &str {
        match self {
            Key::Static(s) => s,
            Key::Owned(s) => s,
        }
    }
}

impl Key {
    /// The same key (a static one by its address, mostly).
    fn same(&self, other: &Key) -> bool {
        match (self, other) {
            (Key::Static(a), Key::Static(b)) if a.as_ptr() == b.as_ptr() && a.len() == b.len() => {
                true
            }
            _ => self.as_str() == other.as_str(),
        }
    }
}

/// A record's keys: its own (a record being written), or a list it shares with the other
/// records of the same keys (`Record::take_shared`: the leaves of a page have a few dozen
/// lists of some eighty keys).
#[derive(Clone, Debug)]
enum Keys {
    Own(Vec<Key>),
    Shared(std::sync::Arc<[Key]>),
}

impl Default for Keys {
    fn default() -> Keys {
        Keys::Own(Vec::new())
    }
}

impl std::ops::Deref for Keys {
    type Target = [Key];
    fn deref(&self) -> &[Key] {
        match self {
            Keys::Own(keys) => keys,
            Keys::Shared(keys) => keys,
        }
    }
}

impl Keys {
    /// The keys as a list of the record's own (a shared one copied).
    fn own(&mut self) -> &mut Vec<Key> {
        if let Keys::Shared(keys) = self {
            *self = Keys::Own(keys.to_vec());
        }
        match self {
            Keys::Own(keys) => keys,
            Keys::Shared(_) => unreachable!(),
        }
    }
}

type RetainedKeyList = (std::sync::Arc<[Key]>, Vec<bool>, std::sync::Arc<[Key]>);

/// Key lists records share (`Record::take_shared`, `Record::retain_in`): the last ones
/// made, the latest first.
#[derive(Default)]
pub struct KeyLists {
    lists: Vec<std::sync::Arc<[Key]>>,
    /// Lists retained from shared ones (`Record::retain_in`): the list, which of its keys
    /// were kept, and the list of those.
    retained: Vec<RetainedKeyList>,
    /// (Which keys a record being retained keeps.)
    kept: Vec<bool>,
}

impl KeyLists {
    /// The lists kept, of each kind: past them, the oldest goes.
    const KEPT: usize = 32;

    /// A list of `keys`: one kept, else a new one (then kept).
    fn of(&mut self, keys: &[Key]) -> std::sync::Arc<[Key]> {
        let same = |list: &[Key]| {
            list.len() == keys.len() && list.iter().zip(keys).all(|(a, b)| a.same(b))
        };
        if let Some(i) = self.lists.iter().position(|list| same(list)) {
            if i > 0 {
                let list = self.lists.remove(i);
                self.lists.insert(0, list);
            }
            return self.lists[0].clone();
        }
        if self.lists.len() == Self::KEPT {
            self.lists.pop();
        }
        self.lists.insert(0, keys.iter().cloned().collect());
        self.lists[0].clone()
    }

    /// The keys of shared list `source` that `kept` keeps (in their order), as a list kept.
    fn retained(&mut self, source: &std::sync::Arc<[Key]>, kept: &[bool]) -> std::sync::Arc<[Key]> {
        if let Some(i) = self
            .retained
            .iter()
            .position(|(list, k, _)| std::sync::Arc::ptr_eq(list, source) && k[..] == *kept)
        {
            if i > 0 {
                let entry = self.retained.remove(i);
                self.retained.insert(0, entry);
            }
            return self.retained[0].2.clone();
        }
        let list: std::sync::Arc<[Key]> = source
            .iter()
            .zip(kept)
            .filter(|(_, &k)| k)
            .map(|(key, _)| key.clone())
            .collect();
        if self.retained.len() == Self::KEPT {
            self.retained.pop();
        }
        self.retained
            .insert(0, (source.clone(), kept.to_vec(), list.clone()));
        list
    }
}

/// A JSON object's fields, encoded: per field its key and where its value's bytes end. A
/// key written again replaces its value, as in a `serde_json::Map`: the last one counts
/// (`position`, `get`, `to_value`); the fields before it stay in the record (`replaced`).
#[derive(Clone, Debug, Default)]
pub struct Record {
    keys: Keys,
    ends: Vec<u32>,
    bytes: Vec<u8>,
}

impl Record {
    pub fn with_capacity(fields: usize, bytes: usize) -> Record {
        Record {
            keys: Keys::Own(Vec::with_capacity(fields)),
            ends: Vec::with_capacity(fields),
            bytes: Vec::with_capacity(bytes),
        }
    }

    /// A record of an object's entries (keys moved in); empty for anything else.
    pub fn from_value(value: Value) -> Record {
        let mut record = Record::default();
        record.extend(value);
        record
    }

    #[inline]
    fn field(&mut self, key: Key) {
        self.keys.own().push(key);
        self.ends.push(self.bytes.len() as u32);
    }

    /// Empties the record while retaining its allocated capacities (for scratch reuse).
    #[inline]
    pub fn clear(&mut self) {
        self.keys.own().clear();
        self.ends.clear();
        self.bytes.clear();
    }

    /// Writes a field: its value as serde writes it into JSON (see `encode_serialize`).
    pub fn set<T: Serialize + ?Sized>(&mut self, key: &'static str, value: &T) {
        encode_serialize(value, &mut self.bytes);
        self.field(Key::Static(key));
    }

    /// Writes a boolean field directly without going through serde dispatch.
    #[inline]
    pub fn set_bool(&mut self, key: &'static str, value: bool) {
        self.bytes.push(if value { 2 } else { 1 });
        self.field(Key::Static(key));
    }

    /// Writes a `null` field directly.
    #[inline]
    pub fn set_null(&mut self, key: &'static str) {
        self.bytes.push(0);
        self.field(Key::Static(key));
    }

    /// Writes an `f64` field directly (non-finite encoded as null, matching JSON).
    #[inline]
    pub fn set_f64(&mut self, key: &'static str, value: f64) {
        float(value, &mut self.bytes);
        self.field(Key::Static(key));
    }

    /// Writes an `Option<f64>` field directly.
    #[inline]
    pub fn set_opt_f64(&mut self, key: &'static str, value: Option<f64>) {
        match value {
            Some(v) => float(v, &mut self.bytes),
            None => self.bytes.push(0),
        }
        self.field(Key::Static(key));
    }

    /// Writes an `Option<bool>` field directly.
    #[inline]
    pub fn set_opt_bool(&mut self, key: &'static str, value: Option<bool>) {
        match value {
            Some(v) => self.bytes.push(if v { 2 } else { 1 }),
            None => self.bytes.push(0),
        }
        self.field(Key::Static(key));
    }

    /// Writes an `i64` field directly.
    #[inline]
    pub fn set_i64(&mut self, key: &'static str, value: i64) {
        signed(value, &mut self.bytes);
        self.field(Key::Static(key));
    }

    /// Writes an `Option<i64>` field directly.
    #[inline]
    pub fn set_opt_i64(&mut self, key: &'static str, value: Option<i64>) {
        match value {
            Some(v) => signed(v, &mut self.bytes),
            None => self.bytes.push(0),
        }
        self.field(Key::Static(key));
    }

    /// Writes a `u64` field directly.
    #[inline]
    pub fn set_u64(&mut self, key: &'static str, value: u64) {
        unsigned(value, &mut self.bytes);
        self.field(Key::Static(key));
    }

    /// Writes a string field directly.
    #[inline]
    pub fn set_str(&mut self, key: &'static str, value: &str) {
        string(value, &mut self.bytes);
        self.field(Key::Static(key));
    }

    /// Writes an `Option<&str>` field directly.
    #[inline]
    pub fn set_opt_str(&mut self, key: &'static str, value: Option<&str>) {
        match value {
            Some(s) => string(s, &mut self.bytes),
            None => self.bytes.push(0),
        }
        self.field(Key::Static(key));
    }

    /// Writes a slice of `f64` values as a JSON array directly.
    #[inline]
    pub fn set_f64_slice(&mut self, key: &'static str, values: &[f64]) {
        self.bytes.reserve(5 + values.len() * 9);
        self.bytes.push(8);
        length(values.len(), &mut self.bytes);
        for &v in values {
            float(v, &mut self.bytes);
        }
        self.field(Key::Static(key));
    }

    /// Writes an `Option<&[f64]>` field directly.
    #[inline]
    pub fn set_opt_f64_slice(&mut self, key: &'static str, values: Option<&[f64]>) {
        match values {
            Some(vs) => {
                self.bytes.reserve(5 + vs.len() * 9);
                self.bytes.push(8);
                length(vs.len(), &mut self.bytes);
                for &v in vs {
                    float(v, &mut self.bytes);
                }
            }
            None => self.bytes.push(0),
        }
        self.field(Key::Static(key));
    }

    /// Writes a field holding a JSON value.
    pub fn set_value(&mut self, key: &'static str, value: &Value) {
        encode(value, &mut self.bytes);
        self.field(Key::Static(key));
    }

    /// Writes a field holding an array of JSON values.
    pub fn set_values(&mut self, key: &'static str, values: &[Value]) {
        self.bytes.push(8);
        length(values.len(), &mut self.bytes);
        for value in values {
            encode(value, &mut self.bytes);
        }
        self.field(Key::Static(key));
    }

    /// Writes a field holding a value already encoded (the bytes `encode` wrote for it).
    pub fn set_encoded(&mut self, key: &'static str, bytes: &[u8]) {
        self.bytes.extend_from_slice(bytes);
        self.field(Key::Static(key));
    }

    /// Writes a field whose value `write` encodes (the bytes `encode` would write).
    pub fn set_written(&mut self, key: &'static str, write: impl FnOnce(&mut Vec<u8>)) {
        write(&mut self.bytes);
        self.field(Key::Static(key));
    }

    /// Writes a field holding a JSON value or null.
    pub fn set_option(&mut self, key: &'static str, value: Option<&Value>) {
        match value {
            Some(value) => encode(value, &mut self.bytes),
            None => self.bytes.push(0),
        }
        self.field(Key::Static(key));
    }

    /// Writes every entry of an object (keys moved in); anything else writes nothing.
    pub fn extend(&mut self, object: Value) {
        let Value::Object(map) = object else { return };
        for (key, value) in map {
            encode(&value, &mut self.bytes);
            self.field(Key::Owned(key.into_boxed_str()));
        }
    }

    /// Keeps only the fields whose key `keep` accepts (in place, in their order).
    pub fn retain(&mut self, mut keep: impl FnMut(&str) -> bool) {
        // The first field dropped: the fields before it stay where they are (and a record
        // that keeps every field keeps its keys, shared or not).
        let Some(first) = self.keys.iter().position(|k| !keep(k.as_str())) else {
            return;
        };
        let keys = self.keys.own();
        let (mut fields, mut written, mut start) = (
            first,
            if first == 0 {
                0
            } else {
                self.ends[first - 1] as usize
            },
            self.ends[first] as usize,
        );
        for i in first + 1..keys.len() {
            let end = self.ends[i] as usize;
            if keep(keys[i].as_str()) {
                self.bytes.copy_within(start..end, written);
                written += end - start;
                keys.swap(fields, i);
                self.ends[fields] = written as u32;
                fields += 1;
            }
            start = end;
        }
        keys.truncate(fields);
        self.ends.truncate(fields);
        self.bytes.truncate(written);
    }

    /// `retain`; a record whose keys are shared gets a shared list of the keys it keeps (those
    /// records retained alike from the same list share).
    pub fn retain_in(&mut self, mut keep: impl FnMut(&str) -> bool, lists: &mut KeyLists) {
        let Keys::Shared(source) = &self.keys else {
            return self.retain(keep);
        };
        let source = source.clone();
        let mut kept = std::mem::take(&mut lists.kept);
        kept.clear();
        kept.extend(source.iter().map(|k| keep(k.as_str())));
        if let Some(first) = kept.iter().position(|&k| !k) {
            // The bytes moved as `retain` moves them.
            let (mut fields, mut written, mut start) = (
                first,
                if first == 0 {
                    0
                } else {
                    self.ends[first - 1] as usize
                },
                self.ends[first] as usize,
            );
            for (i, &is_kept) in kept.iter().enumerate().skip(first + 1) {
                let end = self.ends[i] as usize;
                if is_kept {
                    self.bytes.copy_within(start..end, written);
                    written += end - start;
                    self.ends[fields] = written as u32;
                    fields += 1;
                }
                start = end;
            }
            self.ends.truncate(fields);
            self.bytes.truncate(written);
            self.keys = Keys::Shared(lists.retained(&source, &kept));
        }
        lists.kept = kept;
    }

    /// The record as written, in room of its size, leaving this one empty with the room it
    /// had (a scratch record, written again).
    pub fn take_fitted(&mut self) -> Record {
        let record = Record {
            keys: Keys::Own(std::mem::take(self.keys.own())),
            ends: self.ends.as_slice().to_vec(),
            bytes: self.bytes.as_slice().to_vec(),
        };
        self.ends.clear();
        self.bytes.clear();
        record
    }

    /// `take_fitted`, the record's keys a list of `lists` (shared with the other records of
    /// the same keys).
    pub fn take_shared(&mut self, lists: &mut KeyLists) -> Record {
        let keys = lists.of(&self.keys);
        let record = Record {
            keys: Keys::Shared(keys),
            ends: self.ends.as_slice().to_vec(),
            bytes: self.bytes.as_slice().to_vec(),
        };
        self.keys.own().clear();
        self.ends.clear();
        self.bytes.clear();
        record
    }

    /// Gives back the room reserved beyond what was written (a record that is kept).
    pub fn shrink_to_fit(&mut self) {
        if let Keys::Own(keys) = &mut self.keys {
            keys.shrink_to_fit();
        }
        self.ends.shrink_to_fit();
        self.bytes.shrink_to_fit();
    }

    /// The number of fields written, replaced ones included.
    pub fn len(&self) -> usize {
        self.keys.len()
    }

    pub fn is_empty(&self) -> bool {
        self.keys.is_empty()
    }

    pub fn keys(&self) -> &[Key] {
        &self.keys
    }

    /// Whether the record's keys are a list shared with other records (`take_shared`).
    pub fn shares_keys(&self) -> bool {
        matches!(self.keys, Keys::Shared(_))
    }

    /// The shared key-list `Arc`, when the record shares its keys (`take_shared`).
    pub fn shared_keys(&self) -> Option<&std::sync::Arc<[Key]>> {
        match &self.keys {
            Keys::Shared(keys) => Some(keys),
            Keys::Own(_) => None,
        }
    }

    /// Total encoded payload bytes held by this record.
    #[inline]
    pub fn byte_len(&self) -> usize {
        self.bytes.len()
    }

    /// The encoded value of field `i`.
    #[inline]
    pub fn value_bytes(&self, i: usize) -> &[u8] {
        let start = if i == 0 { 0 } else { self.ends[i - 1] as usize };
        &self.bytes[start..self.ends[i] as usize]
    }

    /// The value of field `i`.
    pub fn value(&self, i: usize) -> Value {
        decode(&mut self.value_bytes(i))
    }

    /// The field that counts for a key (its last).
    pub fn position(&self, key: &str) -> Option<usize> {
        self.keys.iter().rposition(|k| k.as_str() == key)
    }

    /// `position` of each of `keys` (at most 64), found in one pass over the record's keys,
    /// most of which are passed over by their length and end bytes alone.
    pub fn positions<const N: usize>(&self, keys: &[&str; N]) -> [Option<usize>; N] {
        assert!(N <= 64);
        // (Of the walker's 87 leaf keys, 33 share this with one of the 16 a page build seeks;
        // 136 would share the length alone.)
        fn signature(key: &str) -> usize {
            let b = key.as_bytes();
            match (b.first(), b.last()) {
                (Some(&f), Some(&l)) => (b.len() * 13 + l as usize * 3 + f as usize) & 63,
                _ => 0,
            }
        }
        // Per signature, the keys sought that have it, a bit each.
        let mut by_signature = [0u64; 64];
        for (j, key) in keys.iter().enumerate() {
            by_signature[signature(key)] |= 1 << j;
        }
        let mut found = [None; N];
        for (i, k) in self.keys.iter().enumerate() {
            let k = k.as_str();
            let mut sought = by_signature[signature(k)];
            while sought != 0 {
                let j = sought.trailing_zeros() as usize;
                sought &= sought - 1;
                // (A key written again: its last field counts.)
                if keys[j] == k {
                    found[j] = Some(i);
                }
            }
        }
        found
    }

    /// The value of a key, if written.
    pub fn get(&self, key: &str) -> Option<Value> {
        self.position(key).map(|i| self.value(i))
    }

    /// Whether a later field has the key of field `i` (so its value does not count).
    pub fn replaced(&self, i: usize) -> bool {
        let key = self.keys[i].as_str();
        self.keys[i + 1..].iter().any(|k| k.as_str() == key)
    }

    /// The object the record stands for.
    pub fn to_value(&self) -> Value {
        let mut map = Map::new();
        for (i, key) in self.keys.iter().enumerate() {
            map.insert(key.as_str().to_string(), self.value(i));
        }
        Value::Object(map)
    }
}

/// Computes `position` of each key in `wanted` (at most 64) over a key slice in one pass.
pub fn key_positions<const N: usize>(slice: &[Key], wanted: &[&str; N]) -> [Option<usize>; N] {
    assert!(N <= 64);
    fn signature(key: &str) -> usize {
        let b = key.as_bytes();
        match (b.first(), b.last()) {
            (Some(&f), Some(&l)) => (b.len() * 13 + l as usize * 3 + f as usize) & 63,
            _ => 0,
        }
    }
    let mut by_signature = [0u64; 64];
    for (j, key) in wanted.iter().enumerate() {
        by_signature[signature(key)] |= 1 << j;
    }
    let mut found = [None; N];
    for (i, k) in slice.iter().enumerate() {
        let k = k.as_str();
        let mut sought = by_signature[signature(k)];
        while sought != 0 {
            let j = sought.trailing_zeros() as usize;
            sought &= sought - 1;
            if wanted[j] == k {
                found[j] = Some(i);
            }
        }
    }
    found
}

#[derive(Clone, Copy, Debug)]
struct BatchEntry {
    key_list: u32,
    byte_start: usize,
    end_start: usize,
    strip_text_runs: bool,
    drop_geometry: bool,
    drop_ctm: bool,
    kept: bool,
}

/// Contiguous arena of encoded leaf records for one page, avoiding per-leaf heap
/// allocations and atomic refcount operations between walking and packing.
#[derive(Default, Debug)]
pub struct RecordBatch {
    key_lists: Vec<std::sync::Arc<[Key]>>,
    last_key_list: usize,
    bytes: Vec<u8>,
    ends: Vec<u32>,
    entries: Vec<BatchEntry>,
    scratch_keys: Vec<Key>,
}

/// Direct writer appending one record's encoded fields straight into a [`RecordBatch`]
/// without intermediate `bytes`/`ends` copies.
pub struct RecordWriter<'a> {
    keys: &'a mut Vec<Key>,
    ends: &'a mut Vec<u32>,
    bytes: &'a mut Vec<u8>,
    byte_start: usize,
    end_start: usize,
}

impl RecordWriter<'_> {
    #[inline]
    fn field(&mut self, key: Key) {
        self.keys.push(key);
        self.ends.push((self.bytes.len() - self.byte_start) as u32);
    }

    pub fn set<T: Serialize + ?Sized>(&mut self, key: &'static str, value: &T) {
        encode_serialize(value, self.bytes);
        self.field(Key::Static(key));
    }

    #[inline]
    pub fn set_bool(&mut self, key: &'static str, value: bool) {
        self.bytes.push(if value { 2 } else { 1 });
        self.field(Key::Static(key));
    }

    #[inline]
    pub fn set_null(&mut self, key: &'static str) {
        self.bytes.push(0);
        self.field(Key::Static(key));
    }

    #[inline]
    pub fn set_f64(&mut self, key: &'static str, value: f64) {
        float(value, self.bytes);
        self.field(Key::Static(key));
    }

    #[inline]
    pub fn set_opt_f64(&mut self, key: &'static str, value: Option<f64>) {
        match value {
            Some(v) => float(v, self.bytes),
            None => self.bytes.push(0),
        }
        self.field(Key::Static(key));
    }

    #[inline]
    pub fn set_opt_bool(&mut self, key: &'static str, value: Option<bool>) {
        match value {
            Some(v) => self.bytes.push(if v { 2 } else { 1 }),
            None => self.bytes.push(0),
        }
        self.field(Key::Static(key));
    }

    #[inline]
    pub fn set_i64(&mut self, key: &'static str, value: i64) {
        signed(value, self.bytes);
        self.field(Key::Static(key));
    }

    #[inline]
    pub fn set_opt_i64(&mut self, key: &'static str, value: Option<i64>) {
        match value {
            Some(v) => signed(v, self.bytes),
            None => self.bytes.push(0),
        }
        self.field(Key::Static(key));
    }

    #[inline]
    pub fn set_u64(&mut self, key: &'static str, value: u64) {
        unsigned(value, self.bytes);
        self.field(Key::Static(key));
    }

    #[inline]
    pub fn set_str(&mut self, key: &'static str, value: &str) {
        string(value, self.bytes);
        self.field(Key::Static(key));
    }

    #[inline]
    pub fn set_opt_str(&mut self, key: &'static str, value: Option<&str>) {
        match value {
            Some(s) => string(s, self.bytes),
            None => self.bytes.push(0),
        }
        self.field(Key::Static(key));
    }

    #[inline]
    pub fn set_f64_slice(&mut self, key: &'static str, values: &[f64]) {
        self.bytes.reserve(5 + values.len() * 9);
        self.bytes.push(8);
        length(values.len(), self.bytes);
        for &v in values {
            float(v, self.bytes);
        }
        self.field(Key::Static(key));
    }

    #[inline]
    pub fn set_opt_f64_slice(&mut self, key: &'static str, values: Option<&[f64]>) {
        match values {
            Some(vs) => {
                self.bytes.reserve(5 + vs.len() * 9);
                self.bytes.push(8);
                length(vs.len(), self.bytes);
                for &v in vs {
                    float(v, self.bytes);
                }
            }
            None => self.bytes.push(0),
        }
        self.field(Key::Static(key));
    }

    pub fn set_values(&mut self, key: &'static str, values: &[Value]) {
        if values.is_empty() {
            self.bytes.extend_from_slice(&[8, 0, 0, 0, 0]);
        } else {
            self.bytes.push(8);
            length(values.len(), self.bytes);
            for value in values {
                encode(value, self.bytes);
            }
        }
        self.field(Key::Static(key));
    }

    #[inline]
    pub fn set_encoded(&mut self, key: &'static str, bytes: &[u8]) {
        self.bytes.extend_from_slice(bytes);
        self.field(Key::Static(key));
    }

    #[inline]
    pub fn set_written(&mut self, key: &'static str, write: impl FnOnce(&mut Vec<u8>)) {
        write(self.bytes);
        self.field(Key::Static(key));
    }

    #[inline]
    pub fn set_option(&mut self, key: &'static str, value: Option<&Value>) {
        match value {
            Some(value) => encode(value, self.bytes),
            None => self.bytes.push(0),
        }
        self.field(Key::Static(key));
    }

    /// Decodes the last written value for `key` in the current record (rare edge-case paths).
    pub fn get(&self, key: &str) -> Option<Value> {
        let i = self.keys.iter().rposition(|k| k.as_str() == key)?;
        let ends = &self.ends[self.end_start..];
        let start = if i == 0 { 0 } else { ends[i - 1] as usize };
        let end = ends[i] as usize;
        let mut slice = &self.bytes[self.byte_start + start..self.byte_start + end];
        Some(decode(&mut slice))
    }
}

impl RecordBatch {
    /// Allocates a batch with capacity hints sized for a decoded content stream of `stream_bytes`
    /// to avoid repeated multi-megabyte reallocations on large vector/map pages.
    pub fn with_capacity_hint(stream_bytes: usize) -> Self {
        if stream_bytes < 65_536 {
            return Self::default();
        }
        let bytes_cap = (stream_bytes / 2).min(64 << 20);
        let entries_cap = (stream_bytes / 256).min(1 << 20);
        Self {
            key_lists: Vec::with_capacity(16),
            last_key_list: 0,
            bytes: Vec::with_capacity(bytes_cap),
            ends: Vec::with_capacity(entries_cap.saturating_mul(10).min(8 << 20)),
            entries: Vec::with_capacity(entries_cap),
            scratch_keys: Vec::with_capacity(32),
        }
    }

    pub fn len(&self) -> usize {
        self.entries.len()
    }

    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    /// Bytes of encoded fields held by the batch.
    #[inline]
    pub fn byte_len(&self) -> usize {
        self.bytes.len()
    }

    pub fn key_lists(&self) -> &[std::sync::Arc<[Key]>] {
        &self.key_lists
    }

    /// Writes a new record directly into the batch's contiguous buffers without copying.
    pub fn push_with(&mut self, write: impl FnOnce(&mut RecordWriter<'_>)) {
        self.scratch_keys.clear();
        let byte_start = self.bytes.len();
        let end_start = self.ends.len();
        {
            let mut writer = RecordWriter {
                keys: &mut self.scratch_keys,
                ends: &mut self.ends,
                bytes: &mut self.bytes,
                byte_start,
                end_start,
            };
            write(&mut writer);
        }
        let keys = &self.scratch_keys;
        let same = |list: &[Key]| {
            list.len() == keys.len() && list.iter().zip(keys).all(|(a, b)| a.same(b))
        };
        let key_list = if self
            .key_lists
            .get(self.last_key_list)
            .is_some_and(|list| same(list))
        {
            self.last_key_list as u32
        } else if let Some(i) = self.key_lists.iter().position(|list| same(list)) {
            self.last_key_list = i;
            i as u32
        } else {
            let i = self.key_lists.len();
            self.key_lists.push(keys.iter().cloned().collect());
            self.last_key_list = i;
            i as u32
        };
        self.entries.push(BatchEntry {
            key_list,
            byte_start,
            end_start,
            strip_text_runs: false,
            drop_geometry: false,
            drop_ctm: false,
            kept: true,
        });
    }

    /// Returns `(record_bytes, field_ends)` for record `index` so callers can index many
    /// fields in a tight loop without reloading the `BatchEntry`.
    #[inline]
    pub fn record_parts(&self, index: usize) -> (&[u8], &[u32]) {
        let entry = self.entries[index];
        let len = self.key_lists[entry.key_list as usize].len();
        let ends = &self.ends[entry.end_start..entry.end_start + len];
        let byte_len = ends.last().copied().unwrap_or(0) as usize;
        (
            &self.bytes[entry.byte_start..entry.byte_start + byte_len],
            ends,
        )
    }

    /// Appends `scratch`'s encoded fields into the batch and clears `scratch` for reuse.
    pub fn push_scratch(&mut self, scratch: &mut Record) {
        let keys = scratch.keys();
        let same = |list: &[Key]| {
            list.len() == keys.len() && list.iter().zip(keys).all(|(a, b)| a.same(b))
        };
        let key_list = if self
            .key_lists
            .get(self.last_key_list)
            .is_some_and(|list| same(list))
        {
            self.last_key_list as u32
        } else if let Some(i) = self.key_lists.iter().position(|list| same(list)) {
            self.last_key_list = i;
            i as u32
        } else {
            let i = self.key_lists.len();
            self.key_lists.push(keys.iter().cloned().collect());
            self.last_key_list = i;
            i as u32
        };
        let byte_start = self.bytes.len();
        let end_start = self.ends.len();
        self.bytes.extend_from_slice(&scratch.bytes);
        self.ends.extend_from_slice(&scratch.ends);
        self.entries.push(BatchEntry {
            key_list,
            byte_start,
            end_start,
            strip_text_runs: false,
            drop_geometry: false,
            drop_ctm: false,
            kept: true,
        });
        scratch.clear();
    }

    #[inline]
    pub fn get(&self, index: usize) -> RecordRef<'_> {
        RecordRef { batch: self, index }
    }

    pub fn iter(&self) -> impl Iterator<Item = RecordRef<'_>> + '_ {
        (0..self.entries.len()).map(move |index| RecordRef { batch: self, index })
    }

    /// Marks record `index` so text-run extraction fields are omitted during packing.
    #[inline]
    pub fn mark_strip_text_runs(&mut self, index: usize) {
        self.entries[index].strip_text_runs = true;
    }

    /// Marks record `index` so contrast-only path/image geometry fields (`subpaths`,
    /// `strokeSubpaths`, `strokeClosed`, `inlineImage`, `clipBounds`) are omitted during packing.
    #[inline]
    pub fn mark_drop_geometry(&mut self, index: usize) {
        self.entries[index].drop_geometry = true;
    }

    /// Marks record `index` so `ctm` is omitted during packing (safe for non-Form paths and
    /// images outside the page's text contrast ROI).
    #[inline]
    pub fn mark_drop_ctm(&mut self, index: usize) {
        self.entries[index].drop_ctm = true;
    }

    /// Marks record `index` as skipped so packing omits it.
    #[inline]
    pub fn mark_dropped(&mut self, index: usize) {
        self.entries[index].kept = false;
    }

    /// Materializes every kept record as a standalone `Record` (for public APIs and rare
    /// unpacked fallbacks).
    pub fn into_records(self) -> Vec<Record> {
        const STRIP: [&str; 4] = ["textRuns", "textRunFlips", "glyphOrigins", "glyphRects"];
        let mut lists = KeyLists::default();
        let mut out = Vec::with_capacity(self.entries.len());
        for (i, entry) in self.entries.iter().enumerate() {
            if !entry.kept {
                continue;
            }
            let r = self.get(i);
            let mut rec = r.to_record();
            if entry.strip_text_runs {
                rec.retain_in(|k| !STRIP.contains(&k), &mut lists);
            }
            out.push(rec);
        }
        out
    }
}

/// Borrowed view of one record inside a [`RecordBatch`].
#[derive(Clone, Copy)]
pub struct RecordRef<'a> {
    batch: &'a RecordBatch,
    index: usize,
}

impl<'a> RecordRef<'a> {
    #[inline]
    pub fn key_list_id(self) -> usize {
        self.batch.entries[self.index].key_list as usize
    }

    #[inline]
    pub fn strip_text_runs(self) -> bool {
        self.batch.entries[self.index].strip_text_runs
    }

    #[inline]
    pub fn drop_geometry(self) -> bool {
        self.batch.entries[self.index].drop_geometry
    }

    #[inline]
    pub fn drop_ctm(self) -> bool {
        self.batch.entries[self.index].drop_ctm
    }

    #[inline]
    pub fn kept(self) -> bool {
        self.batch.entries[self.index].kept
    }

    #[inline]
    pub fn keys(self) -> &'a [Key] {
        &self.batch.key_lists[self.key_list_id()]
    }

    #[inline]
    pub fn len(self) -> usize {
        self.keys().len()
    }

    #[inline]
    pub fn is_empty(self) -> bool {
        self.len() == 0
    }

    #[inline]
    pub fn value_bytes(self, i: usize) -> &'a [u8] {
        let entry = self.batch.entries[self.index];
        let ends = &self.batch.ends[entry.end_start..entry.end_start + self.len()];
        let start = if i == 0 { 0 } else { ends[i - 1] as usize };
        let end = ends[i] as usize;
        &self.batch.bytes[entry.byte_start + start..entry.byte_start + end]
    }

    pub fn value(self, i: usize) -> Value {
        decode(&mut self.value_bytes(i))
    }

    pub fn to_value(self) -> Value {
        let mut map = Map::new();
        for (i, key) in self.keys().iter().enumerate() {
            map.insert(key.as_str().to_string(), self.value(i));
        }
        Value::Object(map)
    }

    pub fn to_record(self) -> Record {
        let entry = self.batch.entries[self.index];
        let len = self.len();
        let ends = &self.batch.ends[entry.end_start..entry.end_start + len];
        let byte_len = ends.last().copied().unwrap_or(0) as usize;
        Record {
            keys: Keys::Shared(self.batch.key_lists[entry.key_list as usize].clone()),
            ends: ends.to_vec(),
            bytes: self.batch.bytes[entry.byte_start..entry.byte_start + byte_len].to_vec(),
        }
    }
}

/// Something the writer leaves to `serde_json` (see `encode_serialize`).
#[derive(Debug)]
pub struct Unsupported;
impl std::fmt::Display for Unsupported {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("not written directly")
    }
}
impl std::error::Error for Unsupported {}
impl ser::Error for Unsupported {
    fn custom<M: std::fmt::Display>(_: M) -> Self {
        Unsupported
    }
}

struct Writer<'a> {
    out: &'a mut Vec<u8>,
}

/// An array being written: its count is filled in at its end.
pub struct Items<'a> {
    out: &'a mut Vec<u8>,
    at: usize,
    count: usize,
}

impl Items<'_> {
    fn item<T: Serialize + ?Sized>(&mut self, value: &T) -> Result<(), Unsupported> {
        self.count += 1;
        value.serialize(Writer {
            out: &mut *self.out,
        })
    }
    fn finish(self) -> Result<(), Unsupported> {
        self.out[self.at..self.at + 4].copy_from_slice(&(self.count as u32).to_le_bytes());
        Ok(())
    }
}

impl ser::SerializeSeq for Items<'_> {
    type Ok = ();
    type Error = Unsupported;
    fn serialize_element<T: Serialize + ?Sized>(&mut self, value: &T) -> Result<(), Unsupported> {
        self.item(value)
    }
    fn end(self) -> Result<(), Unsupported> {
        self.finish()
    }
}
impl ser::SerializeTuple for Items<'_> {
    type Ok = ();
    type Error = Unsupported;
    fn serialize_element<T: Serialize + ?Sized>(&mut self, value: &T) -> Result<(), Unsupported> {
        self.item(value)
    }
    fn end(self) -> Result<(), Unsupported> {
        self.finish()
    }
}
impl ser::SerializeTupleStruct for Items<'_> {
    type Ok = ();
    type Error = Unsupported;
    fn serialize_field<T: Serialize + ?Sized>(&mut self, value: &T) -> Result<(), Unsupported> {
        self.item(value)
    }
    fn end(self) -> Result<(), Unsupported> {
        self.finish()
    }
}

/// An object being written: its entries, encoded, are written in key order at its end (a
/// key given twice keeps its last value, as in a `serde_json::Map`).
pub struct Entries<'a> {
    out: &'a mut Vec<u8>,
    entries: BTreeMap<String, Vec<u8>>,
    key: Option<String>,
}

impl Entries<'_> {
    fn entry<T: Serialize + ?Sized>(&mut self, key: String, value: &T) -> Result<(), Unsupported> {
        let mut bytes = Vec::new();
        value.serialize(Writer { out: &mut bytes })?;
        self.entries.insert(key, bytes);
        Ok(())
    }
    fn finish(self) -> Result<(), Unsupported> {
        self.out.push(9);
        length(self.entries.len(), self.out);
        for (key, bytes) in self.entries {
            length(key.len(), self.out);
            self.out.extend_from_slice(key.as_bytes());
            self.out.extend_from_slice(&bytes);
        }
        Ok(())
    }
}

impl ser::SerializeMap for Entries<'_> {
    type Ok = ();
    type Error = Unsupported;
    fn serialize_key<T: Serialize + ?Sized>(&mut self, key: &T) -> Result<(), Unsupported> {
        self.key = Some(key.serialize(KeyWriter)?);
        Ok(())
    }
    fn serialize_value<T: Serialize + ?Sized>(&mut self, value: &T) -> Result<(), Unsupported> {
        let key = self.key.take().ok_or(Unsupported)?;
        self.entry(key, value)
    }
    fn end(self) -> Result<(), Unsupported> {
        self.finish()
    }
}
impl ser::SerializeStruct for Entries<'_> {
    type Ok = ();
    type Error = Unsupported;
    fn serialize_field<T: Serialize + ?Sized>(
        &mut self,
        key: &'static str,
        value: &T,
    ) -> Result<(), Unsupported> {
        self.entry(key.to_string(), value)
    }
    fn end(self) -> Result<(), Unsupported> {
        self.finish()
    }
}

impl<'a> ser::Serializer for Writer<'a> {
    type Ok = ();
    type Error = Unsupported;
    type SerializeSeq = Items<'a>;
    type SerializeTuple = Items<'a>;
    type SerializeTupleStruct = Items<'a>;
    type SerializeTupleVariant = ser::Impossible<(), Unsupported>;
    type SerializeMap = Entries<'a>;
    type SerializeStruct = Entries<'a>;
    type SerializeStructVariant = ser::Impossible<(), Unsupported>;

    fn serialize_bool(self, v: bool) -> Result<(), Unsupported> {
        self.out.push(if v { 2 } else { 1 });
        Ok(())
    }
    fn serialize_i8(self, v: i8) -> Result<(), Unsupported> {
        signed(v as i64, self.out);
        Ok(())
    }
    fn serialize_i16(self, v: i16) -> Result<(), Unsupported> {
        signed(v as i64, self.out);
        Ok(())
    }
    fn serialize_i32(self, v: i32) -> Result<(), Unsupported> {
        signed(v as i64, self.out);
        Ok(())
    }
    fn serialize_i64(self, v: i64) -> Result<(), Unsupported> {
        signed(v, self.out);
        Ok(())
    }
    fn serialize_i128(self, _: i128) -> Result<(), Unsupported> {
        Err(Unsupported)
    }
    fn serialize_u8(self, v: u8) -> Result<(), Unsupported> {
        unsigned(v as u64, self.out);
        Ok(())
    }
    fn serialize_u16(self, v: u16) -> Result<(), Unsupported> {
        unsigned(v as u64, self.out);
        Ok(())
    }
    fn serialize_u32(self, v: u32) -> Result<(), Unsupported> {
        unsigned(v as u64, self.out);
        Ok(())
    }
    fn serialize_u64(self, v: u64) -> Result<(), Unsupported> {
        unsigned(v, self.out);
        Ok(())
    }
    fn serialize_u128(self, _: u128) -> Result<(), Unsupported> {
        Err(Unsupported)
    }
    fn serialize_f32(self, v: f32) -> Result<(), Unsupported> {
        float(v as f64, self.out);
        Ok(())
    }
    fn serialize_f64(self, v: f64) -> Result<(), Unsupported> {
        float(v, self.out);
        Ok(())
    }
    fn serialize_char(self, v: char) -> Result<(), Unsupported> {
        string(v.encode_utf8(&mut [0; 4]), self.out);
        Ok(())
    }
    fn serialize_str(self, v: &str) -> Result<(), Unsupported> {
        string(v, self.out);
        Ok(())
    }
    fn serialize_bytes(self, v: &[u8]) -> Result<(), Unsupported> {
        self.out.push(8);
        length(v.len(), self.out);
        for &b in v {
            unsigned(b as u64, self.out);
        }
        Ok(())
    }
    fn serialize_none(self) -> Result<(), Unsupported> {
        self.out.push(0);
        Ok(())
    }
    fn serialize_some<T: Serialize + ?Sized>(self, value: &T) -> Result<(), Unsupported> {
        value.serialize(self)
    }
    fn serialize_unit(self) -> Result<(), Unsupported> {
        self.out.push(0);
        Ok(())
    }
    fn serialize_unit_struct(self, _: &'static str) -> Result<(), Unsupported> {
        self.out.push(0);
        Ok(())
    }
    fn serialize_unit_variant(
        self,
        _: &'static str,
        _: u32,
        variant: &'static str,
    ) -> Result<(), Unsupported> {
        string(variant, self.out);
        Ok(())
    }
    fn serialize_newtype_struct<T: Serialize + ?Sized>(
        self,
        _: &'static str,
        value: &T,
    ) -> Result<(), Unsupported> {
        value.serialize(self)
    }
    fn serialize_newtype_variant<T: Serialize + ?Sized>(
        self,
        _: &'static str,
        _: u32,
        variant: &'static str,
        value: &T,
    ) -> Result<(), Unsupported> {
        self.out.push(9);
        length(1, self.out);
        length(variant.len(), self.out);
        self.out.extend_from_slice(variant.as_bytes());
        value.serialize(self)
    }
    fn serialize_seq(self, _: Option<usize>) -> Result<Items<'a>, Unsupported> {
        self.out.push(8);
        let at = self.out.len();
        self.out.extend_from_slice(&[0; 4]);
        Ok(Items {
            out: self.out,
            at,
            count: 0,
        })
    }
    fn serialize_tuple(self, len: usize) -> Result<Items<'a>, Unsupported> {
        self.serialize_seq(Some(len))
    }
    fn serialize_tuple_struct(self, _: &'static str, len: usize) -> Result<Items<'a>, Unsupported> {
        self.serialize_seq(Some(len))
    }
    fn serialize_tuple_variant(
        self,
        _: &'static str,
        _: u32,
        _: &'static str,
        _: usize,
    ) -> Result<Self::SerializeTupleVariant, Unsupported> {
        Err(Unsupported)
    }
    fn serialize_map(self, _: Option<usize>) -> Result<Entries<'a>, Unsupported> {
        Ok(Entries {
            out: self.out,
            entries: BTreeMap::new(),
            key: None,
        })
    }
    fn serialize_struct(self, _: &'static str, _: usize) -> Result<Entries<'a>, Unsupported> {
        Ok(Entries {
            out: self.out,
            entries: BTreeMap::new(),
            key: None,
        })
    }
    fn serialize_struct_variant(
        self,
        _: &'static str,
        _: u32,
        _: &'static str,
        _: usize,
    ) -> Result<Self::SerializeStructVariant, Unsupported> {
        Err(Unsupported)
    }
}

/// A map key as `serde_json` writes one: strings, characters, integers and booleans (other
/// keys are left to `serde_json`).
struct KeyWriter;

impl ser::Serializer for KeyWriter {
    type Ok = String;
    type Error = Unsupported;
    type SerializeSeq = ser::Impossible<String, Unsupported>;
    type SerializeTuple = ser::Impossible<String, Unsupported>;
    type SerializeTupleStruct = ser::Impossible<String, Unsupported>;
    type SerializeTupleVariant = ser::Impossible<String, Unsupported>;
    type SerializeMap = ser::Impossible<String, Unsupported>;
    type SerializeStruct = ser::Impossible<String, Unsupported>;
    type SerializeStructVariant = ser::Impossible<String, Unsupported>;

    fn serialize_bool(self, v: bool) -> Result<String, Unsupported> {
        Ok(v.to_string())
    }
    fn serialize_i8(self, v: i8) -> Result<String, Unsupported> {
        Ok(v.to_string())
    }
    fn serialize_i16(self, v: i16) -> Result<String, Unsupported> {
        Ok(v.to_string())
    }
    fn serialize_i32(self, v: i32) -> Result<String, Unsupported> {
        Ok(v.to_string())
    }
    fn serialize_i64(self, v: i64) -> Result<String, Unsupported> {
        Ok(v.to_string())
    }
    fn serialize_u8(self, v: u8) -> Result<String, Unsupported> {
        Ok(v.to_string())
    }
    fn serialize_u16(self, v: u16) -> Result<String, Unsupported> {
        Ok(v.to_string())
    }
    fn serialize_u32(self, v: u32) -> Result<String, Unsupported> {
        Ok(v.to_string())
    }
    fn serialize_u64(self, v: u64) -> Result<String, Unsupported> {
        Ok(v.to_string())
    }
    fn serialize_f32(self, _: f32) -> Result<String, Unsupported> {
        Err(Unsupported)
    }
    fn serialize_f64(self, _: f64) -> Result<String, Unsupported> {
        Err(Unsupported)
    }
    fn serialize_char(self, v: char) -> Result<String, Unsupported> {
        Ok(v.to_string())
    }
    fn serialize_str(self, v: &str) -> Result<String, Unsupported> {
        Ok(v.to_string())
    }
    fn serialize_bytes(self, _: &[u8]) -> Result<String, Unsupported> {
        Err(Unsupported)
    }
    fn serialize_none(self) -> Result<String, Unsupported> {
        Err(Unsupported)
    }
    fn serialize_some<T: Serialize + ?Sized>(self, _: &T) -> Result<String, Unsupported> {
        Err(Unsupported)
    }
    fn serialize_unit(self) -> Result<String, Unsupported> {
        Err(Unsupported)
    }
    fn serialize_unit_struct(self, _: &'static str) -> Result<String, Unsupported> {
        Err(Unsupported)
    }
    fn serialize_unit_variant(
        self,
        _: &'static str,
        _: u32,
        variant: &'static str,
    ) -> Result<String, Unsupported> {
        Ok(variant.to_string())
    }
    fn serialize_newtype_struct<T: Serialize + ?Sized>(
        self,
        _: &'static str,
        value: &T,
    ) -> Result<String, Unsupported> {
        value.serialize(self)
    }
    fn serialize_newtype_variant<T: Serialize + ?Sized>(
        self,
        _: &'static str,
        _: u32,
        _: &'static str,
        _: &T,
    ) -> Result<String, Unsupported> {
        Err(Unsupported)
    }
    fn serialize_seq(self, _: Option<usize>) -> Result<Self::SerializeSeq, Unsupported> {
        Err(Unsupported)
    }
    fn serialize_tuple(self, _: usize) -> Result<Self::SerializeTuple, Unsupported> {
        Err(Unsupported)
    }
    fn serialize_tuple_struct(
        self,
        _: &'static str,
        _: usize,
    ) -> Result<Self::SerializeTupleStruct, Unsupported> {
        Err(Unsupported)
    }
    fn serialize_tuple_variant(
        self,
        _: &'static str,
        _: u32,
        _: &'static str,
        _: usize,
    ) -> Result<Self::SerializeTupleVariant, Unsupported> {
        Err(Unsupported)
    }
    fn serialize_map(self, _: Option<usize>) -> Result<Self::SerializeMap, Unsupported> {
        Err(Unsupported)
    }
    fn serialize_struct(
        self,
        _: &'static str,
        _: usize,
    ) -> Result<Self::SerializeStruct, Unsupported> {
        Err(Unsupported)
    }
    fn serialize_struct_variant(
        self,
        _: &'static str,
        _: u32,
        _: &'static str,
        _: usize,
    ) -> Result<Self::SerializeStructVariant, Unsupported> {
        Err(Unsupported)
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn views_read_as_values() {
        use super::*;
        let value = serde_json::json!({"a": [1, 300, -2, 1.5, null, true, "x", {"bytes": [65, 66]}], "b": {"c": 0.25}, "a2": "é"});
        let mut bytes = Vec::new();
        encode(&value, &mut bytes);
        let view = View::new(&bytes);
        let a: Vec<View> = view.get("a").unwrap().items().unwrap().collect();
        assert_eq!(a.len(), 8);
        assert_eq!(
            (a[0].as_u64(), a[1].as_u64(), a[2].as_i64(), a[3].as_f64()),
            (Some(1), Some(300), Some(-2), Some(1.5))
        );
        assert_eq!(
            (a[2].as_f64(), a[4].is_null(), a[5].as_bool(), a[6].as_str()),
            (Some(-2.), true, Some(true), Some("x"))
        );
        assert!(a[0].is_number() && !a[4].is_number() && !a[6].is_number());
        let codes: Vec<u64> = a[7]
            .get("bytes")
            .unwrap()
            .items()
            .unwrap()
            .filter_map(View::as_u64)
            .collect();
        assert_eq!(codes, vec![65, 66]);
        assert_eq!(
            view.get("b")
                .and_then(|b| b.get("c"))
                .and_then(View::as_f64),
            Some(0.25)
        );
        assert_eq!(view.get("a2").and_then(View::as_str), Some("é"));
        assert!(view.get("z").is_none() && a[0].get("bytes").is_none() && a[7].items().is_none());
    }

    use super::*;
    use serde_json::json;
    use std::collections::HashMap;

    /// A view answers as the value decoded from its bytes: fields (missing ones too), items
    /// however they are reached (in turn, by position, the last), and scalars.
    fn view_answers_as(view: View, value: &Value) {
        assert_eq!(view.is_null(), value.is_null());
        assert_eq!(
            (view.as_bool(), view.as_u64(), view.as_i64(), view.as_str()),
            (
                value.as_bool(),
                value.as_u64(),
                value.as_i64(),
                value.as_str()
            )
        );
        assert_eq!(
            view.as_f64().map(f64::to_bits),
            value.as_f64().map(f64::to_bits)
        );
        assert_eq!(view.is_number(), value.is_number());
        assert_eq!(view.size(), {
            let mut bytes = Vec::new();
            encode(value, &mut bytes);
            bytes.len()
        });
        match value.as_array() {
            Some(items) => {
                let views = view.items().unwrap();
                assert_eq!(views.len(), items.len());
                for (v, item) in views.clone().zip(items) {
                    view_answers_as(v, item);
                }
                assert_eq!(views.clone().count(), items.len());
                match (views.clone().last(), items.last()) {
                    (Some(v), Some(item)) => view_answers_as(v, item),
                    (v, item) => assert!(v.is_none() && item.is_none()),
                }
                for k in 0..=items.len() {
                    match (views.clone().nth(k), items.get(k)) {
                        (Some(v), Some(item)) => view_answers_as(v, item),
                        (v, item) => assert!(v.is_none() && item.is_none()),
                    }
                    // (Part read, the rest still reads alike.)
                    let mut rest = views.clone();
                    for _ in 0..k {
                        rest.next();
                    }
                    assert_eq!(rest.len(), items.len() - k);
                    for (v, item) in rest.zip(&items[k..]) {
                        view_answers_as(v, item);
                    }
                }
            }
            None => assert!(view.items().is_none()),
        }
        for key in ["a", "bytes", "kind", "", "zz", "missing"] {
            match (view.get(key), value.get(key)) {
                (Some(v), Some(item)) => view_answers_as(v, item),
                (v, item) => assert!(v.is_none() && item.is_none(), "{key}"),
            }
        }
        if let Some(map) = value.as_object() {
            for (key, item) in map {
                view_answers_as(view.get(key).unwrap(), item);
            }
        }
    }

    #[test]
    fn views_answer_as_decoded_values() {
        let mut seed = 0x2545F4914F6CDD1Du64;
        let mut next = move || {
            seed ^= seed << 13;
            seed ^= seed >> 7;
            seed ^= seed << 17;
            seed
        };
        fn make(next: &mut dyn FnMut() -> u64, depth: u32) -> Value {
            let keys = ["a", "bytes", "kind", "", "zz", "b", "ctm"];
            match next() % if depth > 3 { 8 } else { 11 } {
                0 => Value::Null,
                1 => json!(false),
                2 => json!(true),
                3 => json!(next() % 256),
                4 => json!(next()),
                5 => json!(-((next() >> 2) as i64) - 1),
                6 => json!(f64::from_bits(next()).clamp(-1e300, 1e300)),
                7 => json!(["", "x", "\u{e9}\u{4e2d}", "kind"][(next() % 4) as usize]),
                8 | 9 => Value::Array((0..next() % 6).map(|_| make(next, depth + 1)).collect()),
                _ => Value::Object(
                    (0..next() % 5)
                        .map(|_| {
                            (
                                keys[(next() % 7) as usize].to_string(),
                                make(next, depth + 1),
                            )
                        })
                        .collect(),
                ),
            }
        }
        for _ in 0..20_000 {
            let value = make(&mut next, 0);
            let mut bytes = Vec::new();
            encode(&value, &mut bytes);
            view_answers_as(View::new(&bytes), &value);
            assert_eq!(decode(&mut bytes.as_slice()), value);
        }
    }

    fn same<T: Serialize + ?Sized>(value: &T) {
        let mut direct = Vec::new();
        encode_serialize(value, &mut direct);
        let mut through = Vec::new();
        encode(&serde_json::to_value(value).unwrap(), &mut through);
        assert_eq!(direct, through);
        let back = decode(&mut direct.as_slice());
        assert_eq!(
            back.to_string(),
            serde_json::to_value(value).unwrap().to_string()
        );
    }

    #[test]
    fn serialized_values_encode_as_their_json_values_do() {
        same(&0.0f64);
        same(&-0.0f64);
        same(&f64::NAN);
        same(&f64::INFINITY);
        same(&1.0f64);
        same(&(1.0f64 / 3.0));
        same(&5e-324f64);
        same(&0.1f32);
        same(&f32::NAN);
        same(&0u8);
        same(&255u8);
        same(&256u16);
        same(&u64::MAX);
        same(&-1i8);
        same(&i64::MIN);
        same(&7i64);
        same(&300i32);
        same(&usize::MAX);
        same(&true);
        same(&false);
        same(&'é');
        same("text");
        same(&String::from("\u{4e2d}\u{0}"));
        same(&None::<f64>);
        same(&Some(2.5f64));
        same(&());
        same(&Some(None::<i32>));
        same(&[1.0f64, 2.0]);
        same(&vec![[0.5f64, 1.5], [2.0, -3.0]]);
        same(&Vec::<f64>::new());
        same(&(1u8, "a", -2.5f64));
        same(&vec![vec![Some(1i64), None], vec![]]);
        same(&[[[0.0f64; 2]; 3]; 2]);
        let mut map = HashMap::new();
        map.insert("b".to_string(), 2.0f64);
        map.insert("a".to_string(), 1.0);
        map.insert("c".to_string(), f64::NAN);
        same(&map);
        let mut numbered = HashMap::new();
        numbered.insert(10i64, "ten");
        numbered.insert(-2, "minus two");
        numbered.insert(3, "three");
        same(&numbered);
        let mut flags = HashMap::new();
        flags.insert(true, 1u8);
        flags.insert(false, 0u8);
        same(&flags);
        same(
            &json!({"kind":"path","ctm":[1.0,0.0,0.0,-1.0,72.5,700.25],"index":3,"none":{},"nested":[[1,[2.5,"x"]],{"b":true,"a":[null]}],"big":u64::MAX,"low":i64::MIN}),
        );
        same(&vec![json!({"z":1,"a":{"y":[],"b":null}}), Value::Null]);
    }

    #[test]
    fn keys_serde_json_writes_itself_still_encode() {
        // A float key is left to serde_json (written as it formats it), the rest of the
        // value with it.
        struct FloatKey;
        impl Serialize for FloatKey {
            fn serialize<S: ser::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
                use ser::SerializeMap;
                let mut map = serializer.serialize_map(Some(2))?;
                map.serialize_entry("b", &[1u8, 2])?;
                map.serialize_entry(&0.5f64, &1u8)?;
                map.end()
            }
        }
        same(&FloatKey);
        same(&vec![Some(FloatKey), None]);
        let mut bytes = vec![42];
        encode_serialize(&FloatKey, &mut bytes);
        assert_eq!(bytes[0], 42);
        assert_eq!(decode(&mut &bytes[1..]), json!({"0.5": 1, "b": [1, 2]}));
    }

    #[test]
    fn records_read_like_the_objects_they_stand_for() {
        let mut record = Record::with_capacity(8, 64);
        record.set("kind", "path");
        record.set("ctm", &[1.0f64, 0., 0., 1., 5., 6.]);
        record.set_values("marks", &[json!({"tag": "P", "mcid": 3}), Value::Null]);
        record.set_option("pattern", None);
        record.set_value("color", &json!([0.5, 0.25, 1]));
        record.extend(json!({"operator": "f", "kind": "text"}));
        record.set("streamUnpainted", &true);
        record.set("streamUnpainted", &false);
        let object = json!({"kind": "text", "ctm": [1.0, 0., 0., 1., 5., 6.], "marks": [{"tag": "P", "mcid": 3}, null], "pattern": null,
            "color": [0.5, 0.25, 1], "operator": "f", "streamUnpainted": false});
        assert_eq!(record.to_value().to_string(), object.to_string());
        assert_eq!(record.get("kind"), Some(json!("text")));
        assert_eq!(record.get("streamUnpainted"), Some(json!(false)));
        assert_eq!(record.get("missing"), None);
        assert_eq!(record.len(), 9);
        assert!(
            record.replaced(0) && !record.replaced(1) && record.replaced(7) && !record.replaced(8)
        );
        // Fields sought together are found as one by one (keys of one length, written again,
        // missing, long or empty).
        let sought = [
            "kind",
            "ctm",
            "marks",
            "missing",
            "operator",
            "streamUnpainted",
            "color",
            "pattern",
            "",
            "a key longer than thirty-two bytes!",
            "kind",
        ];
        assert_eq!(
            record.positions(&sought),
            sought.map(|k| record.position(k))
        );
        record.extend(json!({"a key longer than thirty-two bytes!": 1, "": 2, "a key longer than thirty-two bytes?": 3}));
        assert_eq!(
            record.positions(&sought),
            sought.map(|k| record.position(k))
        );
        assert!(record.positions(&sought)[9].is_some() && record.positions(&sought)[8].is_some());
        assert_eq!(Record::from_value(object.clone()).to_value(), object);
        assert!(Record::from_value(json!([1])).is_empty());
    }

    #[test]
    fn encoded_fields_and_fitted_records_read_as_written() {
        let metadata = json!({"baseFontName": "Helvetica", "fontBBox": [-166., -225., 1000., 931.], "fontMatrix": null});
        let mut encoded = Vec::new();
        encode(&metadata, &mut encoded);
        let mut scratch = Record::with_capacity(80, 2048);
        for round in 0..2 {
            scratch.set("index", &round);
            scratch.set_encoded("fontMetadata", &encoded);
            scratch.extend(json!({"operator": "Tj"}));
            let record = scratch.take_fitted();
            assert!(
                scratch.is_empty() && scratch.bytes.is_empty() && scratch.bytes.capacity() >= 2048
            );
            assert_eq!(record.bytes.capacity(), record.bytes.len());
            assert_eq!(
                record.to_value(),
                json!({"index": round, "fontMetadata": metadata, "operator": "Tj"})
            );
        }
    }

    #[test]
    fn shared_key_lists_read_as_written() {
        let mut scratch = Record::with_capacity(80, 2048);
        let mut lists = KeyLists::default();
        let mut records = Vec::new();
        for round in 0..3 {
            scratch.set("index", &round);
            scratch.set("kind", if round == 1 { "path" } else { "text" });
            if round != 1 {
                scratch.set("textRuns", &[round as f64; 2]);
            }
            scratch.extend(json!({"operator": "Tj"}));
            records.push(scratch.take_shared(&mut lists));
            assert!(scratch.is_empty() && scratch.bytes.is_empty());
        }
        let shared = |r: &Record| match &r.keys {
            Keys::Shared(k) => Some(k.clone()),
            Keys::Own(_) => None,
        };
        assert!(std::sync::Arc::ptr_eq(
            &shared(&records[0]).unwrap(),
            &shared(&records[2]).unwrap()
        ));
        assert!(!std::sync::Arc::ptr_eq(
            &shared(&records[0]).unwrap(),
            &shared(&records[1]).unwrap()
        ));
        assert_eq!(
            records[1].to_value(),
            json!({"index": 1, "kind": "path", "operator": "Tj"})
        );
        // Keeping every field keeps the list shared; dropping one gives the record its own.
        records[2].retain(|_| true);
        assert!(shared(&records[2]).is_some());
        records[2].retain(|key| key != "textRuns");
        assert!(shared(&records[2]).is_none());
        assert_eq!(
            records[2].to_value(),
            json!({"index": 2, "kind": "text", "operator": "Tj"})
        );
        assert_eq!(
            records[0].to_value(),
            json!({"index": 0, "kind": "text", "textRuns": [0.0, 0.0], "operator": "Tj"})
        );
        records[0].set("kind", "image");
        assert_eq!(records[0].get("kind"), Some(json!("image")));
        assert_eq!(records[2].get("kind"), Some(json!("text")));
    }

    #[test]
    fn records_retained_in_lists_read_as_retained_ones() {
        let mut scratch = Record::with_capacity(80, 2048);
        let mut lists = KeyLists::default();
        let keys = [
            "kind",
            "textRuns",
            "ctm",
            "glyphRects",
            "operator",
            "glyphRects",
            "placement",
        ];
        let mut records = Vec::new();
        for round in 0..3 {
            for (i, key) in keys.iter().enumerate() {
                scratch.set(key, &[(round * 10 + i) as f64 + 0.5; 2]);
            }
            records.push(scratch.take_shared(&mut lists));
        }
        let drop = |key: &str| key != "textRuns" && key != "glyphRects";
        let mut own = records[1].clone();
        own.keys = Keys::Own(own.keys.to_vec());
        own.retain(drop);
        for record in &mut records {
            record.retain_in(drop, &mut lists);
        }
        let shared = |r: &Record| match &r.keys {
            Keys::Shared(k) => Some(k.clone()),
            Keys::Own(_) => None,
        };
        assert!(std::sync::Arc::ptr_eq(
            &shared(&records[0]).unwrap(),
            &shared(&records[2]).unwrap()
        ));
        assert_eq!(
            (
                records[1]
                    .keys()
                    .iter()
                    .map(Key::as_str)
                    .collect::<Vec<_>>(),
                &records[1].ends,
                &records[1].bytes
            ),
            (
                own.keys().iter().map(Key::as_str).collect::<Vec<_>>(),
                &own.ends,
                &own.bytes
            )
        );
        assert_eq!(
            records[2].to_value(),
            json!({"kind": [20.5, 20.5], "ctm": [22.5, 22.5], "operator": [24.5, 24.5], "placement": [26.5, 26.5]})
        );
        // Keeping every field changes nothing.
        let before = records[0].clone();
        records[0].retain_in(|_| true, &mut lists);
        assert!(
            std::sync::Arc::ptr_eq(&shared(&records[0]).unwrap(), &shared(&before).unwrap())
                && records[0].bytes == before.bytes
        );
    }

    #[test]
    fn retained_fields_read_as_before() {
        let mut record = Record::with_capacity(8, 64);
        record.set("a", &1);
        record.set("glyphs", &[[1.5f64, 2.], [3., 4.]]);
        record.set("kind", "text");
        record.set("glyphs", "again");
        record.set("ctm", &[1.0f64, 0., 0., 1., 5., 6.]);
        record.set("last", &[true]);
        record.retain(|key| key != "glyphs" && key != "a" && key != "last");
        assert_eq!(
            record.to_value(),
            json!({"kind": "text", "ctm": [1.0, 0., 0., 1., 5., 6.]})
        );
        assert_eq!(
            record.keys().iter().map(Key::as_str).collect::<Vec<_>>(),
            ["kind", "ctm"]
        );
        assert_eq!(record.get("ctm"), Some(json!([1.0, 0., 0., 1., 5., 6.])));
        record.retain(|_| false);
        assert!(record.is_empty() && record.to_value() == json!({}));
        // Fields before the first one dropped, and after it.
        let mut record = Record::with_capacity(8, 64);
        for (i, key) in [
            "kind",
            "ctm",
            "textRuns",
            "operator",
            "glyphRects",
            "placement",
        ]
        .into_iter()
        .enumerate()
        {
            record.set(key, &[i as f64 + 0.5; 3]);
        }
        record.retain(|key| key != "textRuns" && key != "glyphRects");
        assert_eq!(
            record.to_value(),
            json!({"kind": [0.5, 0.5, 0.5], "ctm": [1.5, 1.5, 1.5], "operator": [3.5, 3.5, 3.5], "placement": [5.5, 5.5, 5.5]})
        );
        assert_eq!(record.value_bytes(3), {
            let mut b = Vec::new();
            encode(&json!([5.5, 5.5, 5.5]), &mut b);
            b
        });
        record.retain(|_| true);
        assert_eq!(record.len(), 4);
    }

    #[test]
    fn values_come_back_as_they_went_in() {
        for value in [
            json!({"one": 1, "oneFloat": 1.0, "negativeZero": -0.0, "tiny": 5e-324, "huge": 1.7976931348623157e308, "minus": -3, "s": "\u{e9}"}),
            json!([]),
            json!(null),
        ] {
            let mut bytes = Vec::new();
            encode(&value, &mut bytes);
            let mut rest = bytes.as_slice();
            let back = decode(&mut rest);
            assert!(rest.is_empty());
            assert_eq!(back.to_string(), value.to_string());
        }
    }

    #[test]
    fn compact_subpaths_and_hex_bytes_round_trip_losslessly() {
        let subs = vec![
            vec![[0.0, -1.5], [10.25, 20.5], [10.25, 0.0]],
            vec![[100.0, 200.0]],
        ];
        let mut packed = Vec::new();
        assert!(encode_packed_subpaths(&subs, &mut packed));
        assert_eq!(View::new(&packed).size(), packed.len());
        let read_back: Vec<Vec<[f64; 2]>> = View::new(&packed)
            .packed_subpaths()
            .expect("packed subpaths view")
            .map(|pts| pts.collect())
            .collect();
        assert_eq!(read_back, subs);
        let mut slice = packed.as_slice();
        assert_eq!(decode(&mut slice), json!(subs));
        assert!(slice.is_empty());

        // Non-finite coordinates cleanly decline compact encoding without mutating `out`.
        let bad = vec![vec![[1.0, f64::NAN]]];
        let mut out = vec![42u8];
        assert!(!encode_packed_subpaths(&bad, &mut out));
        assert_eq!(out, vec![42u8]);

        // Raw binary bytes decode to identical lowercase hex strings.
        let raw = [0x00u8, 0x0a, 0x5f, 0xab, 0xff];
        let mut hb = Vec::new();
        hex_bytes(&raw, &mut hb);
        assert_eq!(View::new(&hb).size(), hb.len());
        assert_eq!(View::new(&hb).hex_bytes(), Some(raw.as_slice()));
        let mut slice = hb.as_slice();
        assert_eq!(decode(&mut slice), json!("000a5fabff"));
        assert!(slice.is_empty());
    }
}
