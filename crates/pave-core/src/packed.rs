// Copyright 2026 Matias Miranda Noriega (NullPtrError)
// SPDX-License-Identifier: MPL-2.0

//! A content leaf's object from the walker (`Leaf::raw`), kept small.
//!
//! The walker describes every painted object with some eighty fields of JSON. As
//! `serde_json::Value`s that is about 13 KB per leaf, and a document's pages are all loaded
//! at once: a code book of 1,200 pages held over 10 GB. The rasterizer reads most of the
//! fields, but of one page at a time; the structure checks read a handful. So the walker
//! writes a leaf's fields encoded (a `Record`, see `crate::leafcode`), and the
//! pages of a document keep their leaves packed (`pack`): every distinct value of a page
//! once, encoded, and per leaf the numbers of its values. A value is decoded when first read
//! and kept with the page (or the record); `Raw` indexes like the `Value` it stands for, so
//! readers do not change. `refresh` gives copies that decode for themselves: dropping them
//! frees what rasterizing a page decoded (see `PageContent::fresh`).
use crate::leafcode::{decode, Key, KeyLists, Record, RecordBatch};
use serde_json::{Map, Value};
use std::collections::HashMap;
use std::sync::Arc;
use std::sync::OnceLock;

static NULL: Value = Value::Null;

/// The walker's object of a leaf: indexed by key like a `Value` (a missing key is null).
pub struct Raw(Repr);

enum Repr {
    Owned(Value),
    /// Leaf number .1 of a packed page.
    Packed(Arc<Page>, u32),
    /// The walker's encoded fields, with the values read so far.
    Record(Box<Fields>),
    /// Taken out to be packed apart (`take_object`).
    Taken,
}

struct Fields {
    record: Record,
    read: OnceLock<Box<[OnceLock<Value>]>>,
}

impl Fields {
    fn get(&self, key: &str) -> Option<&Value> {
        let i = self.record.position(key)?;
        let read = self
            .read
            .get_or_init(|| (0..self.record.len()).map(|_| OnceLock::new()).collect());
        Some(read[i].get_or_init(|| self.record.value(i)))
    }
}

/// The packed leaves of a page.
struct Data {
    /// Every key of the page's leaves, sorted.
    keys: Vec<String>,
    /// `keys` by the high bits of their `hash_bytes`, open-addressed: a key's number plus
    /// one, 0 for an empty slot; a power of two at least twice their number. (The
    /// rasterizer reads several keys of a leaf at every pixel: one hash and, mostly, one
    /// comparison instead of a binary search's seven.)
    key_index: Box<[u16]>,
    shapes: Vec<Shape>,
    /// The distinct values, encoded (`encode`); value `i` is `pool[starts[i]..starts[i + 1]]`.
    pool: Vec<u8>,
    starts: Vec<u32>,
    /// Per leaf: its shape, and where its values' numbers start in `ids` (one per key of the
    /// shape, in its order).
    leaves: Vec<(u32, u32)>,
    /// The leaves' value numbers, one after the other (not a vector per leaf).
    ids: Vec<u32>,
}

impl Data {
    /// A leaf's shape and the numbers of its values.
    fn leaf(&self, leaf: u32) -> (u32, &[u32]) {
        let (shape, start) = self.leaves[leaf as usize];
        let start = start as usize;
        (
            shape,
            &self.ids[start..start + self.shapes[shape as usize].order.len()],
        )
    }
}

/// The keys of a leaf's object as numbers into `Data::keys`, in the object's order; and by
/// key number, the key's place in that order (`ABSENT`: the object has no such key).
struct Shape {
    order: Box<[u16]>,
    slot: Box<[u16]>,
}

type DecodedChunk = OnceLock<Box<[OnceLock<Value>]>>;

/// Packed leaves with the values decoded so far, in chunks made when first needed (the
/// structure checks read few values of a page).
struct Page {
    data: Arc<Data>,
    decoded: Box<[DecodedChunk]>,
}

const CHUNK: usize = 32;
const ABSENT: u16 = u16::MAX;

impl Data {
    /// The number of a key of the page (its place in `keys`).
    fn key_number(&self, key: &str) -> Option<usize> {
        let mask = self.key_index.len() - 1;
        let mut at = key_slot(key, self.key_index.len());
        loop {
            match self.key_index[at] {
                0 => return None,
                k if self.keys[k as usize - 1] == key => return Some(k as usize - 1),
                _ => at = (at + 1) & mask,
            }
        }
    }
}

/// A key's first slot in a `Data::key_index` of `size` slots.
fn key_slot(key: &str, size: usize) -> usize {
    (hash_bytes(key.as_bytes()) >> (64 - size.trailing_zeros())) as usize
}

impl Page {
    fn new(data: Arc<Data>) -> Page {
        let chunks = (data.starts.len() - 1).div_ceil(CHUNK);
        Page {
            data,
            decoded: (0..chunks).map(|_| OnceLock::new()).collect(),
        }
    }

    fn encoded(&self, id: usize) -> &[u8] {
        &self.data.pool[self.data.starts[id] as usize..self.data.starts[id + 1] as usize]
    }

    fn value(&self, id: usize) -> &Value {
        let chunk =
            self.decoded[id / CHUNK].get_or_init(|| (0..CHUNK).map(|_| OnceLock::new()).collect());
        chunk[id % CHUNK].get_or_init(|| decode(&mut self.encoded(id)))
    }

    fn get(&self, leaf: u32, key: &str) -> Option<&Value> {
        let data = &*self.data;
        let k = data.key_number(key)?;
        let (shape, ids) = data.leaf(leaf);
        let slot = data.shapes[shape as usize].slot[k];
        (slot != ABSENT).then(|| self.value(ids[slot as usize] as usize))
    }

    #[inline]
    fn get_encoded(&self, leaf: u32, key: &str) -> Option<&[u8]> {
        let data = &*self.data;
        let k = data.key_number(key)?;
        let (shape, ids) = data.leaf(leaf);
        let slot = data.shapes[shape as usize].slot[k];
        (slot != ABSENT).then(|| self.encoded(ids[slot as usize] as usize))
    }

    fn object(&self, leaf: u32) -> Value {
        let data = &*self.data;
        let (shape, ids) = data.leaf(leaf);
        let mut map = Map::new();
        for (&k, &id) in data.shapes[shape as usize].order.iter().zip(ids.iter()) {
            map.insert(
                data.keys[k as usize].clone(),
                decode(&mut self.encoded(id as usize)),
            );
        }
        Value::Object(map)
    }
}

/// Pre-resolved key numbers for a packed page (`Data::keys`), allowing O(1) slice lookups
/// across hundreds of thousands of leaves on the same page without repeating string hashes.
pub struct PageKeySlots<const N: usize> {
    page_ptr: usize,
    keys: [&'static str; N],
    key_nums: [Option<usize>; N],
}

impl<const N: usize> PageKeySlots<N> {
    pub fn new(keys: [&'static str; N]) -> Self {
        Self {
            page_ptr: 0,
            keys,
            key_nums: [None; N],
        }
    }

    #[inline]
    pub fn encoded<'a>(&mut self, raw: &'a Raw, slot_idx: usize) -> Option<&'a [u8]> {
        match &raw.0 {
            Repr::Packed(page, leaf) => {
                let ptr = Arc::as_ptr(page) as usize;
                if ptr != self.page_ptr {
                    self.page_ptr = ptr;
                    for (i, &k) in self.keys.iter().enumerate() {
                        self.key_nums[i] = page.data.key_number(k);
                    }
                }
                let k = self.key_nums[slot_idx]?;
                let data = &*page.data;
                let (shape, ids) = data.leaf(*leaf);
                let s = data.shapes[shape as usize].slot[k];
                (s != ABSENT).then(|| page.encoded(ids[s as usize] as usize))
            }
            _ => raw.encoded_any(self.keys[slot_idx]),
        }
    }

    #[inline]
    pub fn is_true(&mut self, raw: &Raw, slot_idx: usize) -> bool {
        if let Repr::Owned(value) = &raw.0 {
            return value.get(self.keys[slot_idx]) == Some(&Value::Bool(true));
        }
        self.encoded(raw, slot_idx)
            .is_some_and(|b| b.first() == Some(&2))
    }

    #[inline]
    pub fn is_null(&mut self, raw: &Raw, slot_idx: usize) -> bool {
        if let Repr::Owned(value) = &raw.0 {
            return value
                .get(self.keys[slot_idx])
                .is_none_or(|v| matches!(v, Value::Null));
        }
        self.encoded(raw, slot_idx)
            .is_none_or(|b| b.first() == Some(&0))
    }

    #[inline]
    pub fn get_f64(&mut self, raw: &Raw, slot_idx: usize) -> Option<f64> {
        if let Repr::Owned(value) = &raw.0 {
            return value.get(self.keys[slot_idx])?.as_f64();
        }
        crate::leafcode::View::new(self.encoded(raw, slot_idx)?).as_f64()
    }

    #[inline]
    pub fn has_nonempty_array(&mut self, raw: &Raw, slot_idx: usize) -> bool {
        if let Repr::Owned(value) = &raw.0 {
            return value
                .get(self.keys[slot_idx])
                .and_then(Value::as_array)
                .is_some_and(|a| !a.is_empty());
        }
        self.encoded(raw, slot_idx).is_some_and(|b| {
            b.len() >= 5 && b[0] == 8 && u32::from_le_bytes(b[1..5].try_into().unwrap()) > 0
        })
    }

    #[inline]
    pub fn get_rect(&mut self, raw: &Raw, slot_idx: usize) -> Option<[f64; 4]> {
        if let Repr::Owned(value) = &raw.0 {
            let a = value.get(self.keys[slot_idx])?.as_array()?;
            if a.len() < 4 {
                return None;
            }
            let (x0, y0, x1, y1) = (
                a[0].as_f64()?,
                a[1].as_f64()?,
                a[2].as_f64()?,
                a[3].as_f64()?,
            );
            return Some([x0.min(x1), y0.min(y1), x0.max(x1), y0.max(y1)]);
        }
        let v = crate::leafcode::View::new(self.encoded(raw, slot_idx)?);
        let mut it = v.items()?;
        let (x0, y0, x1, y1) = (
            it.next()?.as_f64()?,
            it.next()?.as_f64()?,
            it.next()?.as_f64()?,
            it.next()?.as_f64()?,
        );
        Some([x0.min(x1), y0.min(y1), x0.max(x1), y0.max(y1)])
    }

    #[inline]
    pub fn get_str<'a>(&mut self, raw: &'a Raw, slot_idx: usize) -> Option<&'a str> {
        if let Repr::Owned(value) = &raw.0 {
            return value.get(self.keys[slot_idx])?.as_str();
        }
        crate::leafcode::View::new(self.encoded(raw, slot_idx)?).as_str()
    }

    #[inline]
    pub fn get_mat(&mut self, raw: &Raw, slot_idx: usize) -> Option<[f64; 6]> {
        if let Repr::Owned(value) = &raw.0 {
            let a = value.get(self.keys[slot_idx])?.as_array()?;
            if a.len() < 6 {
                return None;
            }
            return Some([
                a[0].as_f64()?,
                a[1].as_f64()?,
                a[2].as_f64()?,
                a[3].as_f64()?,
                a[4].as_f64()?,
                a[5].as_f64()?,
            ]);
        }
        let v = crate::leafcode::View::new(self.encoded(raw, slot_idx)?);
        let mut it = v.items()?;
        Some([
            it.next()?.as_f64()?,
            it.next()?.as_f64()?,
            it.next()?.as_f64()?,
            it.next()?.as_f64()?,
            it.next()?.as_f64()?,
            it.next()?.as_f64()?,
        ])
    }
}

type PositionEntry<const N: usize> = (Arc<[Key]>, [Option<usize>; N]);

/// Small MRU cache mapping a record's shared key list (`Arc<[Key]>`) to precomputed
/// field positions for a fixed key set, eliminating per-leaf key scans across pages.
pub struct FieldPositionsCache<const N: usize> {
    entries: Vec<PositionEntry<N>>,
}

impl<const N: usize> Default for FieldPositionsCache<N> {
    fn default() -> Self {
        Self {
            entries: Vec::new(),
        }
    }
}

impl<const N: usize> FieldPositionsCache<N> {
    const CAP: usize = 8;

    #[inline]
    fn get_or_compute(&mut self, record: &Record, keys: &[&str; N]) -> [Option<usize>; N] {
        let Some(shared) = record.shared_keys() else {
            return record.positions(keys);
        };
        if let Some((first_arc, first_pos)) = self.entries.first() {
            if Arc::ptr_eq(first_arc, shared) {
                return *first_pos;
            }
        }
        if let Some(i) = self
            .entries
            .iter()
            .skip(1)
            .position(|(a, _)| Arc::ptr_eq(a, shared))
        {
            let idx = i + 1;
            let pos = self.entries[idx].1;
            let entry = self.entries.remove(idx);
            self.entries.insert(0, entry);
            return pos;
        }
        let pos = record.positions(keys);
        if self.entries.len() == Self::CAP {
            self.entries.pop();
        }
        self.entries.insert(0, (shared.clone(), pos));
        pos
    }
}

impl Raw {
    /// Bytes of the packed fields of all leaves of the page, 0 if they are not packed.
    pub fn page_bytes(&self) -> usize {
        let Repr::Packed(page, _) = &self.0 else {
            return 0;
        };
        let data = &page.data;
        data.pool.len() + 4 * (data.starts.len() + data.ids.len()) + 8 * data.leaves.len()
    }

    pub fn owned(value: Value) -> Raw {
        Raw(Repr::Owned(value))
    }

    /// A leaf's object as the walker encoded it.
    pub fn record(record: Record) -> Raw {
        Raw(Repr::Record(Box::new(Fields {
            record,
            read: OnceLock::new(),
        })))
    }

    /// The whole object (decoded anew when packed or encoded).
    pub fn to_value(&self) -> Value {
        match &self.0 {
            Repr::Owned(value) => value.clone(),
            Repr::Packed(page, leaf) => page.object(*leaf),
            Repr::Record(fields) => fields.record.to_value(),
            Repr::Taken => Value::Null,
        }
    }

    pub fn is_packed(&self) -> bool {
        matches!(self.0, Repr::Packed(..))
    }

    /// A field as the walker encoded it (`leafcode`), for an object read from its record.
    pub fn encoded(&self, key: &str) -> Option<&[u8]> {
        match &self.0 {
            Repr::Record(fields) => fields
                .record
                .position(key)
                .map(|i| fields.record.value_bytes(i)),
            _ => None,
        }
    }

    /// A field as `leafcode`-encoded bytes from either a packed page or an unpacked record,
    /// without decoding or caching any `serde_json::Value`.
    #[inline]
    pub fn encoded_any(&self, key: &str) -> Option<&[u8]> {
        match &self.0 {
            Repr::Packed(page, leaf) => page.get_encoded(*leaf, key),
            Repr::Record(fields) => fields
                .record
                .position(key)
                .map(|i| fields.record.value_bytes(i)),
            _ => None,
        }
    }

    /// Zero-allocation view of an encoded field on packed or record-backed leaves.
    #[inline]
    pub fn view(&self, key: &str) -> Option<crate::leafcode::View<'_>> {
        self.encoded_any(key).map(crate::leafcode::View::new)
    }

    /// Decodes a field into a transient owned `Value` without populating `Page::decoded`.
    pub fn decode_transient(&self, key: &str) -> Option<Value> {
        match &self.0 {
            Repr::Packed(page, leaf) => {
                let mut bytes = page.get_encoded(*leaf, key)?;
                Some(decode(&mut bytes))
            }
            Repr::Record(fields) => {
                let mut bytes = fields.record.value_bytes(fields.record.position(key)?);
                Some(decode(&mut bytes))
            }
            Repr::Owned(value) => value.get(key).cloned(),
            Repr::Taken => None,
        }
    }

    #[inline]
    pub fn is_true(&self, key: &str) -> bool {
        match &self.0 {
            Repr::Packed(page, leaf) => page
                .get_encoded(*leaf, key)
                .is_some_and(|b| b.first() == Some(&2)),
            Repr::Record(fields) => fields
                .record
                .position(key)
                .is_some_and(|i| fields.record.value_bytes(i).first() == Some(&2)),
            Repr::Owned(value) => value.get(key) == Some(&Value::Bool(true)),
            Repr::Taken => false,
        }
    }

    #[inline]
    pub fn is_null(&self, key: &str) -> bool {
        match &self.0 {
            Repr::Packed(page, leaf) => page
                .get_encoded(*leaf, key)
                .is_none_or(|b| crate::leafcode::View::new(b).is_null()),
            Repr::Record(fields) => fields
                .record
                .position(key)
                .is_none_or(|i| crate::leafcode::View::new(fields.record.value_bytes(i)).is_null()),
            Repr::Owned(value) => value.get(key).is_none_or(Value::is_null),
            Repr::Taken => true,
        }
    }

    #[inline]
    pub fn get_bool(&self, key: &str) -> Option<bool> {
        match &self.0 {
            Repr::Packed(page, leaf) => {
                crate::leafcode::View::new(page.get_encoded(*leaf, key)?).as_bool()
            }
            Repr::Record(fields) => {
                crate::leafcode::View::new(fields.record.value_bytes(fields.record.position(key)?))
                    .as_bool()
            }
            Repr::Owned(value) => value.get(key)?.as_bool(),
            Repr::Taken => None,
        }
    }

    #[inline]
    pub fn get_i64(&self, key: &str) -> Option<i64> {
        match &self.0 {
            Repr::Packed(page, leaf) => {
                crate::leafcode::View::new(page.get_encoded(*leaf, key)?).as_i64()
            }
            Repr::Record(fields) => {
                crate::leafcode::View::new(fields.record.value_bytes(fields.record.position(key)?))
                    .as_i64()
            }
            Repr::Owned(value) => value.get(key)?.as_i64(),
            Repr::Taken => None,
        }
    }

    #[inline]
    pub fn get_f64(&self, key: &str) -> Option<f64> {
        match &self.0 {
            Repr::Packed(page, leaf) => {
                crate::leafcode::View::new(page.get_encoded(*leaf, key)?).as_f64()
            }
            Repr::Record(fields) => {
                crate::leafcode::View::new(fields.record.value_bytes(fields.record.position(key)?))
                    .as_f64()
            }
            Repr::Owned(value) => value.get(key)?.as_f64(),
            Repr::Taken => None,
        }
    }

    #[inline]
    pub fn get_str(&self, key: &str) -> Option<&str> {
        match &self.0 {
            Repr::Packed(page, leaf) => {
                crate::leafcode::View::new(page.get_encoded(*leaf, key)?).as_str()
            }
            Repr::Record(fields) => {
                crate::leafcode::View::new(fields.record.value_bytes(fields.record.position(key)?))
                    .as_str()
            }
            Repr::Owned(value) => value.get(key)?.as_str(),
            Repr::Taken => None,
        }
    }

    #[inline]
    pub fn has_nonempty_array(&self, key: &str) -> bool {
        match &self.0 {
            Repr::Packed(page, leaf) => page.get_encoded(*leaf, key).is_some_and(|b| {
                b.len() >= 5 && b[0] == 8 && u32::from_le_bytes(b[1..5].try_into().unwrap()) > 0
            }),
            Repr::Record(fields) => fields.record.position(key).is_some_and(|i| {
                let b = fields.record.value_bytes(i);
                b.len() >= 5 && b[0] == 8 && u32::from_le_bytes(b[1..5].try_into().unwrap()) > 0
            }),
            Repr::Owned(value) => value
                .get(key)
                .and_then(Value::as_array)
                .is_some_and(|a| !a.is_empty()),
            Repr::Taken => false,
        }
    }

    #[inline]
    pub fn get_rect(&self, key: &str) -> Option<[f64; 4]> {
        if let Some(v) = self.view(key) {
            let mut it = v.items()?;
            let (x0, y0, x1, y1) = (
                it.next()?.as_f64()?,
                it.next()?.as_f64()?,
                it.next()?.as_f64()?,
                it.next()?.as_f64()?,
            );
            return Some([x0.min(x1), y0.min(y1), x0.max(x1), y0.max(y1)]);
        }
        if let Repr::Owned(value) = &self.0 {
            let a = value.get(key)?.as_array()?;
            if a.len() < 4 {
                return None;
            }
            let (x0, y0, x1, y1) = (
                a[0].as_f64()?,
                a[1].as_f64()?,
                a[2].as_f64()?,
                a[3].as_f64()?,
            );
            return Some([x0.min(x1), y0.min(y1), x0.max(x1), y0.max(y1)]);
        }
        None
    }

    #[inline]
    pub fn get_rgb(&self, key: &str) -> Option<[f64; 3]> {
        if let Some(v) = self.view(key) {
            let mut it = v.items()?;
            return Some([
                it.next()?.as_f64()?.clamp(0.0, 1.0),
                it.next()?.as_f64()?.clamp(0.0, 1.0),
                it.next()?.as_f64()?.clamp(0.0, 1.0),
            ]);
        }
        if let Repr::Owned(value) = &self.0 {
            let a = value.get(key)?.as_array()?;
            if a.len() < 3 {
                return None;
            }
            return Some([
                a[0].as_f64()?.clamp(0.0, 1.0),
                a[1].as_f64()?.clamp(0.0, 1.0),
                a[2].as_f64()?.clamp(0.0, 1.0),
            ]);
        }
        None
    }

    #[inline]
    pub fn get_mat(&self, key: &str) -> Option<[f64; 6]> {
        if let Some(v) = self.view(key) {
            let mut it = v.items()?;
            return Some([
                it.next()?.as_f64()?,
                it.next()?.as_f64()?,
                it.next()?.as_f64()?,
                it.next()?.as_f64()?,
                it.next()?.as_f64()?,
                it.next()?.as_f64()?,
            ]);
        }
        if let Repr::Owned(value) = &self.0 {
            let a = value.get(key)?.as_array()?;
            if a.len() < 6 {
                return None;
            }
            return Some([
                a[0].as_f64()?,
                a[1].as_f64()?,
                a[2].as_f64()?,
                a[3].as_f64()?,
                a[4].as_f64()?,
                a[5].as_f64()?,
            ]);
        }
        None
    }

    /// Fields as the walker encoded them (`encoded`), found in one pass; None for an object
    /// not read from its record.
    pub fn encoded_fields<const N: usize>(&self, keys: &[&str; N]) -> Option<[Option<&[u8]>; N]> {
        match &self.0 {
            Repr::Record(fields) => Some(
                fields
                    .record
                    .positions(keys)
                    .map(|i| i.map(|i| fields.record.value_bytes(i))),
            ),
            _ => None,
        }
    }

    /// Cached variant of `encoded_fields` using a per-builder `FieldPositionsCache` to reuse
    /// key positions across records sharing the same `Arc<[Key]>`.
    #[inline]
    pub fn encoded_fields_cached<const N: usize>(
        &self,
        keys: &[&str; N],
        cache: &mut FieldPositionsCache<N>,
    ) -> Option<[Option<&[u8]>; N]> {
        match &self.0 {
            Repr::Record(fields) => Some(
                cache
                    .get_or_compute(&fields.record, keys)
                    .map(|i| i.map(|i| fields.record.value_bytes(i))),
            ),
            _ => None,
        }
    }

    /// Takes the keys out of the object (a packed one is decoded first); a record whose keys
    /// are shared keeps them shared (`Record::retain_in`, with `lists`).
    pub fn remove(&mut self, keys: &[&str], lists: &mut KeyLists) {
        if let Repr::Packed(..) = self.0 {
            self.0 = Repr::Owned(self.to_value());
        }
        match &mut self.0 {
            Repr::Record(fields) => {
                // (Most keys are none of these by their length.)
                let lengths = keys.iter().fold(0u64, |m, k| m | 1 << k.len().min(63));
                fields.record.retain_in(
                    |key| lengths & 1 << key.len().min(63) == 0 || !keys.contains(&key),
                    lists,
                );
                fields.read = OnceLock::new();
            }
            Repr::Owned(Value::Object(map)) => {
                for key in keys {
                    map.remove(*key);
                }
            }
            _ => {}
        }
    }
}

impl Default for Raw {
    fn default() -> Raw {
        Raw(Repr::Owned(Value::Null))
    }
}

impl From<Value> for Raw {
    fn from(value: Value) -> Raw {
        Raw::owned(value)
    }
}

impl Clone for Raw {
    fn clone(&self) -> Raw {
        match &self.0 {
            Repr::Owned(value) => Raw(Repr::Owned(value.clone())),
            Repr::Packed(page, leaf) => Raw(Repr::Packed(page.clone(), *leaf)),
            Repr::Record(fields) => Raw::record(fields.record.clone()),
            Repr::Taken => Raw(Repr::Taken),
        }
    }
}

impl std::fmt::Debug for Raw {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        std::fmt::Debug::fmt(&self.to_value(), f)
    }
}

impl std::fmt::Display for Raw {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        std::fmt::Display::fmt(&self.to_value(), f)
    }
}

impl std::ops::Index<&str> for Raw {
    type Output = Value;
    fn index(&self, key: &str) -> &Value {
        match &self.0 {
            Repr::Owned(value) => &value[key],
            Repr::Packed(page, leaf) => page.get(*leaf, key).unwrap_or(&NULL),
            Repr::Record(fields) => fields.get(key).unwrap_or(&NULL),
            Repr::Taken => &NULL,
        }
    }
}

impl std::ops::IndexMut<&str> for Raw {
    /// (Writing unpacks the leaf: only leaves made on the side are written to.)
    fn index_mut(&mut self, key: &str) -> &mut Value {
        if !matches!(self.0, Repr::Owned(_)) {
            self.0 = Repr::Owned(self.to_value());
        }
        match &mut self.0 {
            Repr::Owned(value) => &mut value[key],
            _ => unreachable!(),
        }
    }
}

/// Packs the objects of a page's leaves (see the head of this module). Values that are
/// not objects stay as they are.
pub fn pack<'a>(raws: impl Iterator<Item = &'a mut Raw>) {
    let mut raws: Vec<&mut Raw> = raws.collect();
    let records: Vec<Record> = raws.iter_mut().filter_map(|raw| take_object(raw)).collect();
    let taken = raws.into_iter().filter(|raw| taken(raw));
    match encode_page(&records) {
        Some(packing) => attach(packing, taken),
        None => restore(records, taken),
    }
}

/// The packed objects of a page's leaves, made apart from the leaves (on another thread,
/// say: see `encode_page`) and given to them by `attach`.
pub struct Packing(Data);

/// The object of a leaf's `Raw` taken out to be packed apart (`encode_page`), as a record;
/// the leaf has none until `attach` or `restore`. None (and nothing taken) when the leaf's
/// object is not an unpacked object.
pub fn take_object(raw: &mut Raw) -> Option<Record> {
    if !matches!(raw.0, Repr::Record(_) | Repr::Owned(Value::Object(_))) {
        return None;
    }
    match std::mem::replace(&mut raw.0, Repr::Taken) {
        Repr::Record(fields) => Some(fields.record),
        Repr::Owned(value) => Some(Record::from_value(value)),
        _ => unreachable!(),
    }
}

/// Whether `take_object` took the leaf's object.
pub fn taken(raw: &Raw) -> bool {
    matches!(raw.0, Repr::Taken)
}

/// Packs the records `take_object` took from a page's leaves (in the leaves' order); None
/// when the page is not packed (see `pack`) and the leaves get their records back.
pub fn encode_page(records: &[Record]) -> Option<Packing> {
    encode_records(records).map(Packing)
}

/// Packs a contiguous [`RecordBatch`] directly without materializing per-leaf `Record`s;
/// None when the page is not packed (no keys, too many, or a pool past 32-bit offsets).
pub fn encode_batch(batch: &RecordBatch) -> Option<Packing> {
    encode_batch_data(batch, &[]).map(Packing)
}

/// Packs a contiguous [`RecordBatch`] while excluding keys in `exclude` that callers have
/// already extracted onto typed `Leaf` fields.
pub fn encode_batch_excluding(batch: &RecordBatch, exclude: &[&str]) -> Option<Packing> {
    encode_batch_data(batch, exclude).map(Packing)
}

/// Gives the leaves whose objects were packed (in the same order) their packed objects.
pub fn attach<'a>(packing: Packing, raws: impl Iterator<Item = &'a mut Raw>) {
    let page = Arc::new(Page::new(Arc::new(packing.0)));
    for (leaf, raw) in raws.enumerate() {
        raw.0 = Repr::Packed(page.clone(), leaf as u32);
    }
}

/// Gives the leaves their records back unpacked (`encode_page` did not pack them).
pub fn restore<'a>(records: Vec<Record>, raws: impl Iterator<Item = &'a mut Raw>) {
    for (record, raw) in records.into_iter().zip(raws) {
        *raw = Raw::record(record);
    }
}

/// (Keys are mostly the walker's own static names: the same name, the same address.)
fn same_key(a: &str, b: &str) -> bool {
    std::ptr::eq(a, b) || a == b
}

fn same_keys(a: &[Key], b: &[Key]) -> bool {
    a.len() == b.len()
        && (std::ptr::eq(a.as_ptr(), b.as_ptr())
            || a.iter()
                .zip(b)
                .all(|(a, b)| same_key(a.as_str(), b.as_str())))
}

/// The packed form of a page's leaf records; None when the page stays as it is (no keys,
/// too many, or a pool past 32-bit offsets).
fn encode_records(records: &[Record]) -> Option<Data> {
    // The records' key lists, each once, in order of first use, with the fields that count
    // (a key written again counts once, its last value): most records have the keys of the
    // one before them, the others are found by a hash of their keys.
    let mut lists: Vec<(&[Key], Vec<u16>)> = Vec::new();
    let mut list_ids: HashMap<u64, Vec<u32>, std::hash::BuildHasherDefault<Hashed>> =
        HashMap::default();
    let mut shape_of: Vec<u32> = Vec::with_capacity(records.len());
    // The shared lists of the records looked at, by where their keys are.
    let mut by_address: HashMap<(usize, usize), u32> = HashMap::new();
    for record in records {
        if let Some(&last) = shape_of.last() {
            if same_keys(lists[last as usize].0, record.keys()) {
                shape_of.push(last);
                continue;
            }
        }
        if record.len() > ABSENT as usize {
            return None;
        }
        // (Records sharing a key list, `Record::take_shared`: a list known by its address.
        // The lists hold different keys, so it is the one the hash finds.)
        let address = record
            .shares_keys()
            .then(|| (record.keys().as_ptr() as usize, record.len()));
        if let Some(&id) = address.and_then(|a| by_address.get(&a)) {
            shape_of.push(id);
            continue;
        }
        let hash = record.keys().iter().fold(record.len() as u64, |h, k| {
            (h.rotate_left(5) ^ hash_bytes(k.as_str().as_bytes()))
                .wrapping_mul(0x517c_c1b7_2722_0a95)
        });
        let candidates = list_ids.entry(hash).or_default();
        let id = match candidates
            .iter()
            .find(|&&id| same_keys(lists[id as usize].0, record.keys()))
        {
            Some(&id) => id,
            None => {
                let live = (0..record.len())
                    .filter(|&i| !record.replaced(i))
                    .map(|i| i as u16)
                    .collect();
                lists.push((record.keys(), live));
                candidates.push(lists.len() as u32 - 1);
                lists.len() as u32 - 1
            }
        };
        if let Some(address) = address {
            by_address.insert(address, id);
        }
        shape_of.push(id);
    }
    let mut keys: Vec<&str> = lists
        .iter()
        .flat_map(|(list, live)| live.iter().map(|&i| list[i as usize].as_str()))
        .collect();
    keys.sort_unstable();
    keys.dedup();
    if keys.len() >= ABSENT as usize {
        return None;
    }
    let shapes: Vec<Shape> = lists
        .iter()
        .map(|(list, live)| {
            let order: Box<[u16]> = live
                .iter()
                .map(|&i| {
                    keys.binary_search(&list[i as usize].as_str())
                        .expect("a key of the page") as u16
                })
                .collect();
            let mut slot = vec![ABSENT; keys.len()];
            for (place, &k) in order.iter().enumerate() {
                slot[k as usize] = place as u16;
            }
            Shape {
                order,
                slot: slot.into(),
            }
        })
        .collect();
    let est_unique = (records.len() * 4).clamp(64, 1 << 18);
    let mut pool: Vec<u8> = Vec::with_capacity(est_unique * 16);
    let mut starts: Vec<u32> = Vec::with_capacity(est_unique + 1);
    starts.push(0);
    // Distinct values by the hash of their encoding, stored in a compact hashbrown
    // HashTable<u32> referencing slices in `pool` via `starts`.
    let mut value_ids: hashbrown::HashTable<u32> = hashbrown::HashTable::with_capacity(est_unique);
    // Fast O(1) lookup for the three ubiquitous 1-byte scalars: 0 (null), 1 (false), 2 (true).
    let mut scalar_ids: [u32; 3] = [NONE; 3];
    // (The value numbers of all leaves in one vector of their number; starts are 32 bits.)
    let total: usize = shape_of
        .iter()
        .map(|&shape| lists[shape as usize].1.len())
        .sum();
    if total > u32::MAX as usize {
        return None;
    }
    let mut ids: Vec<u32> = Vec::with_capacity(total);
    let mut leaves: Vec<(u32, u32)> = Vec::with_capacity(records.len());
    let mut last_by_shape: Vec<Option<(usize, usize)>> = vec![None; shapes.len()];
    for (rec_idx, (record, &shape)) in records.iter().zip(&shape_of).enumerate() {
        // Most values are the previous leaf of the same shape's: its value, the same number.
        let same_shape = last_by_shape[shape as usize];
        let start = ids.len();
        for (place, &i) in lists[shape as usize].1.iter().enumerate() {
            let bytes = record.value_bytes(i as usize);
            let id = 'id: {
                if bytes.len() == 1 && bytes[0] <= 2 {
                    let slot = &mut scalar_ids[bytes[0] as usize];
                    if *slot != NONE {
                        break 'id *slot;
                    }
                    let id = starts.len() as u32 - 1;
                    pool.push(bytes[0]);
                    starts.push(pool.len() as u32);
                    *slot = id;
                    break 'id id;
                }
                if let Some((prev_idx, before_start)) = same_shape {
                    if records[prev_idx].value_bytes(i as usize) == bytes {
                        break 'id ids[before_start + place];
                    }
                }
                let hash = hash_bytes(bytes);
                match value_ids.entry(
                    hash,
                    |&candidate| {
                        &pool[starts[candidate as usize] as usize
                            ..starts[candidate as usize + 1] as usize]
                            == bytes
                    },
                    |&existing| {
                        hash_bytes(
                            &pool[starts[existing as usize] as usize
                                ..starts[existing as usize + 1] as usize],
                        )
                    },
                ) {
                    hashbrown::hash_table::Entry::Occupied(slot) => *slot.get(),
                    hashbrown::hash_table::Entry::Vacant(slot) => {
                        let id = starts.len() as u32 - 1;
                        pool.extend_from_slice(bytes);
                        starts.push(pool.len() as u32);
                        slot.insert(id);
                        id
                    }
                }
            };
            ids.push(id);
        }
        leaves.push((shape, start as u32));
        last_by_shape[shape as usize] = Some((rec_idx, start));
    }
    // (Offsets are 32 bits: a page past that stays as it is.)
    if pool.len() > u32::MAX as usize {
        return None;
    }
    pool.shrink_to_fit();
    let mut key_index = vec![0u16; (keys.len() * 2).next_power_of_two().max(2)].into_boxed_slice();
    for (k, key) in keys.iter().enumerate() {
        let mut at = key_slot(key, key_index.len());
        while key_index[at] != 0 {
            at = (at + 1) & (key_index.len() - 1);
        }
        key_index[at] = k as u16 + 1;
    }
    Some(Data {
        keys: keys.into_iter().map(str::to_string).collect(),
        key_index,
        shapes,
        pool,
        starts,
        leaves,
        ids,
    })
}

/// Packs kept records from a contiguous [`RecordBatch`] directly into [`Data`].
fn encode_batch_data(batch: &RecordBatch, exclude: &[&str]) -> Option<Data> {
    const STRIP: [&str; 4] = ["textRuns", "textRunFlips", "glyphOrigins", "glyphRects"];
    const GEOM: [&str; 25] = [
        "subpaths",
        "strokeSubpaths",
        "strokeClosed",
        "inlineImage",
        "inline",
        "stencil",
        "clipBounds",
        "lineWidth",
        "rasterLineWidth",
        "rasterLineCap",
        "lineCap",
        "rasterDash",
        "rasterDashArray",
        "rasterDashPhase",
        "fillAlpha",
        "strokeAlpha",
        "ownFillAlpha",
        "ownStrokeAlpha",
        "blendModeName",
        "groups",
        "groupMasks",
        "softMaskGroup",
        "ownSoftMask",
        "fillPattern",
        "strokePattern",
    ];
    let key_lists = batch.key_lists();
    // Map `(key_list_id, strip_text_runs, drop_geometry, drop_ctm)` directly to shape id in O(1).
    let mut pair_to_shape: Vec<u32> = vec![NONE; key_lists.len() * 8];
    let mut lists: Vec<(&[Key], Vec<u16>)> = Vec::new();
    let mut kept_entries: Vec<(usize, u32)> = Vec::with_capacity(batch.len());
    for idx in 0..batch.len() {
        let rec = batch.get(idx);
        if !rec.kept() {
            continue;
        }
        let kl = rec.key_list_id();
        let strip = rec.strip_text_runs();
        let drop_geom = rec.drop_geometry();
        let drop_ctm = rec.drop_ctm();
        let pair_idx = kl * 8
            + usize::from(strip)
            + (usize::from(drop_geom) << 1)
            + (usize::from(drop_ctm) << 2);
        let shape = if pair_to_shape[pair_idx] != NONE {
            pair_to_shape[pair_idx]
        } else {
            let list = &key_lists[kl][..];
            if list.len() > ABSENT as usize {
                return None;
            }
            let live: Vec<u16> = (0..list.len())
                .filter(|&i| {
                    let k = list[i].as_str();
                    !exclude.contains(&k)
                        && !(strip && STRIP.contains(&k))
                        && !(drop_geom && GEOM.contains(&k))
                        && !(drop_ctm && k == "ctm")
                        && !(drop_geom
                            && drop_ctm
                            && matches!(k, "userLineWidth" | "rasterUserLineWidth"))
                        && !list[i + 1..].iter().any(|later| later.as_str() == k)
                })
                .map(|i| i as u16)
                .collect();
            let id = lists.len() as u32;
            lists.push((list, live));
            pair_to_shape[pair_idx] = id;
            id
        };
        kept_entries.push((idx, shape));
    }
    let mut keys: Vec<&str> = lists
        .iter()
        .flat_map(|(list, live)| live.iter().map(|&i| list[i as usize].as_str()))
        .collect();
    keys.sort_unstable();
    keys.dedup();
    if keys.len() >= ABSENT as usize {
        return None;
    }
    let shapes: Vec<Shape> = lists
        .iter()
        .map(|(list, live)| {
            let order: Box<[u16]> = live
                .iter()
                .map(|&i| {
                    keys.binary_search(&list[i as usize].as_str())
                        .expect("a key of the page") as u16
                })
                .collect();
            let mut slot = vec![ABSENT; keys.len()];
            for (place, &k) in order.iter().enumerate() {
                slot[k as usize] = place as u16;
            }
            Shape {
                order,
                slot: slot.into(),
            }
        })
        .collect();
    let shape_skip_dedup: Vec<Box<[bool]>> = lists
        .iter()
        .map(|(list, live)| {
            live.iter()
                .map(|&i| {
                    matches!(
                        list[i as usize].as_str(),
                        "subpaths"
                            | "strokeSubpaths"
                            | "inlineImage"
                            | "rasterPath"
                            | "strokeCurves"
                            | "fillShape"
                            | "userBounds"
                    )
                })
                .collect()
        })
        .collect();
    let est_pool_entries = kept_entries.len().clamp(64, 1 << 16);
    let mut pool: Vec<u8> = Vec::with_capacity(est_pool_entries * 16);
    let mut starts: Vec<u32> = Vec::with_capacity(est_pool_entries + 1);
    starts.push(0);
    // Keep the deduplication table L1-cache-sized initially; high-cardinality unique geometry
    // fields bypass `value_ids` (still deduplicating consecutive repeats via `last_by_shape`).
    let mut value_ids: hashbrown::HashTable<u32> =
        hashbrown::HashTable::with_capacity(kept_entries.len().clamp(64, 2048));
    let mut scalar_ids: [u32; 3] = [NONE; 3];
    let mut small_u8_ids: [u32; 16] = [NONE; 16];
    let mut empty_array_id: u32 = NONE;
    let total: usize = kept_entries
        .iter()
        .map(|&(_, shape)| lists[shape as usize].1.len())
        .sum();
    if total > u32::MAX as usize {
        return None;
    }
    type LastShape<'a> = (&'a [u8], &'a [u32], usize);
    let mut ids: Vec<u32> = Vec::with_capacity(total);
    let mut leaves: Vec<(u32, u32)> = Vec::with_capacity(kept_entries.len());
    let mut last_by_shape: Vec<Option<LastShape<'_>>> = vec![None; shapes.len()];
    #[inline]
    fn field_slice<'a>(bytes: &'a [u8], ends: &[u32], i: usize) -> &'a [u8] {
        let start = if i == 0 { 0 } else { ends[i - 1] as usize };
        &bytes[start..ends[i] as usize]
    }
    for &(rec_idx, shape) in &kept_entries {
        let live = &lists[shape as usize].1;
        let start = ids.len();
        if live.is_empty() {
            leaves.push((shape, start as u32));
            continue;
        }
        let (rec_bytes, rec_ends) = batch.record_parts(rec_idx);
        let prev_parts = last_by_shape[shape as usize];
        if let Some((pb, _, before_start)) = prev_parts {
            if live.len() == rec_ends.len() && rec_bytes == pb {
                ids.extend_from_within(before_start..before_start + live.len());
                leaves.push((shape, start as u32));
                continue;
            }
        }
        let skip_dedup = &shape_skip_dedup[shape as usize];
        for (place, &i) in live.iter().enumerate() {
            let bytes = field_slice(rec_bytes, rec_ends, i as usize);
            let id = 'id: {
                if let Some((pb, pe, before_start)) = prev_parts {
                    if field_slice(pb, pe, i as usize) == bytes {
                        break 'id ids[before_start + place];
                    }
                }
                if bytes.len() == 1 && bytes[0] <= 2 {
                    let slot = &mut scalar_ids[bytes[0] as usize];
                    if *slot != NONE {
                        break 'id *slot;
                    }
                    let id = starts.len() as u32 - 1;
                    pool.push(bytes[0]);
                    starts.push(pool.len() as u32);
                    *slot = id;
                    break 'id id;
                }
                if bytes.len() == 2 && bytes[0] == 3 && (bytes[1] as usize) < small_u8_ids.len() {
                    let slot = &mut small_u8_ids[bytes[1] as usize];
                    if *slot != NONE {
                        break 'id *slot;
                    }
                    let id = starts.len() as u32 - 1;
                    pool.extend_from_slice(bytes);
                    starts.push(pool.len() as u32);
                    *slot = id;
                    break 'id id;
                }
                if bytes == [8, 0, 0, 0, 0] {
                    if empty_array_id != NONE {
                        break 'id empty_array_id;
                    }
                    let id = starts.len() as u32 - 1;
                    pool.extend_from_slice(bytes);
                    starts.push(pool.len() as u32);
                    empty_array_id = id;
                    break 'id id;
                }
                if skip_dedup[place] {
                    let id = starts.len() as u32 - 1;
                    pool.extend_from_slice(bytes);
                    starts.push(pool.len() as u32);
                    break 'id id;
                }
                let hash = hash_bytes(bytes);
                match value_ids.entry(
                    hash,
                    |&candidate| {
                        &pool[starts[candidate as usize] as usize
                            ..starts[candidate as usize + 1] as usize]
                            == bytes
                    },
                    |&existing| {
                        hash_bytes(
                            &pool[starts[existing as usize] as usize
                                ..starts[existing as usize + 1] as usize],
                        )
                    },
                ) {
                    hashbrown::hash_table::Entry::Occupied(slot) => *slot.get(),
                    hashbrown::hash_table::Entry::Vacant(slot) => {
                        let id = starts.len() as u32 - 1;
                        pool.extend_from_slice(bytes);
                        starts.push(pool.len() as u32);
                        slot.insert(id);
                        id
                    }
                }
            };
            ids.push(id);
        }
        leaves.push((shape, start as u32));
        last_by_shape[shape as usize] = Some((rec_bytes, rec_ends, start));
    }
    if pool.len() > u32::MAX as usize {
        return None;
    }
    pool.shrink_to_fit();
    let mut key_index = vec![0u16; (keys.len() * 2).next_power_of_two().max(2)].into_boxed_slice();
    for (k, key) in keys.iter().enumerate() {
        let mut at = key_slot(key, key_index.len());
        while key_index[at] != 0 {
            at = (at + 1) & (key_index.len() - 1);
        }
        key_index[at] = k as u16 + 1;
    }
    Some(Data {
        keys: keys.into_iter().map(str::to_string).collect(),
        key_index,
        shapes,
        pool,
        starts,
        leaves,
        ids,
    })
}

/// Makes packed raws decode for themselves: what they decode is freed with them, not kept
/// with the page they were copied from.
pub fn refresh<'a>(raws: impl Iterator<Item = &'a mut Raw>) {
    let mut made: Vec<(*const Page, Arc<Page>)> = Vec::new();
    for raw in raws {
        let Repr::Packed(page, _) = &mut raw.0 else {
            continue;
        };
        let old = Arc::as_ptr(page);
        let new = match made.iter().find(|(from, _)| *from == old) {
            Some((_, new)) => new.clone(),
            None => {
                let new = Arc::new(Page::new(page.data.clone()));
                made.push((old, new.clone()));
                new
            }
        };
        *page = new;
    }
}

const NONE: u32 = u32::MAX;

/// Hashes `hash_bytes` made: taken as they are.
#[derive(Default)]
struct Hashed(u64);

impl std::hash::Hasher for Hashed {
    fn write(&mut self, bytes: &[u8]) {
        for &b in bytes {
            self.0 = (self.0 << 8) | b as u64;
        }
    }
    fn write_u64(&mut self, n: u64) {
        self.0 = n;
    }
    fn finish(&self) -> u64 {
        self.0
    }
}

/// A fast hash of an encoded value (FxHash's step over 8-byte words).
fn hash_bytes(bytes: &[u8]) -> u64 {
    const K: u64 = 0x517c_c1b7_2722_0a95;
    let mut h = bytes.len() as u64;
    let (words, rest) = bytes.as_chunks::<8>();
    for &w in words {
        h = (h.rotate_left(5) ^ u64::from_le_bytes(w)).wrapping_mul(K);
    }
    for &b in rest {
        h = (h.rotate_left(5) ^ b as u64).wrapping_mul(K);
    }
    h
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::leafcode::encode;
    use serde_json::json;

    fn samples() -> Vec<Value> {
        vec![
            json!({ "kind": "text", "ctm": [1.0, 0.0, 0.0, -1.0, 72.5, 700.25], "index": 0, "fillColor": { "space": "DeviceGray", "components": [0.0] },
                "operands": ["(Hello)", "\u{e9}\u{4e2d}"], "artifact": false, "softMask": null, "big": u64::MAX, "low": i64::MIN, "minus": -3, "one": 1, "oneFloat": 1.0,
                "tiny": 5e-324, "third": 1.0 / 3.0, "negativeZero": -0.0, "huge": 1.7976931348623157e308, "empty": [], "none": {}, "nested": [[1, [2.5, "x"]], { "b": true, "a": [null] }] }),
            json!({ "kind": "path", "ctm": [1.0, 0.0, 0.0, -1.0, 72.5, 700.25], "index": 1, "stroked": true, "bounds": [0.1, 0.2, 0.30000000000000004, 256] }),
            json!({ "kind": "text", "ctm": [2.0, 0.0, 0.0, 2.0, 0.0, 0.0], "index": 300, "fillColor": { "space": "DeviceGray", "components": [0.0] }, "operands": [], "artifact": true }),
        ]
    }

    #[test]
    fn values_come_back_as_they_went_in() {
        for value in samples() {
            let mut bytes = Vec::new();
            encode(&value, &mut bytes);
            let mut rest = bytes.as_slice();
            let back = decode(&mut rest);
            assert!(rest.is_empty());
            assert_eq!(back, value);
            // Equal and of the same kind, to the bit (1 stays an integer, -0.0 its sign).
            assert_eq!(back.to_string(), value.to_string());
            assert_eq!(
                back["negativeZero"].as_f64().map(f64::to_bits),
                value["negativeZero"].as_f64().map(f64::to_bits)
            );
            assert_eq!(back["one"].is_u64(), value["one"].is_u64());
            assert_eq!(back["oneFloat"].is_f64(), value["oneFloat"].is_f64());
        }
    }

    #[test]
    fn packed_leaves_read_like_their_objects() {
        let originals = samples();
        // (A null among them stays a null and takes no leaf number.)
        let mut raws: Vec<Raw> = vec![
            Raw::owned(originals[0].clone()),
            Raw::default(),
            Raw::owned(originals[1].clone()),
            Raw::owned(originals[2].clone()),
        ];
        pack(raws.iter_mut());
        assert!(
            raws[0].is_packed()
                && !raws[1].is_packed()
                && raws[2].is_packed()
                && raws[3].is_packed()
        );
        for (raw, original) in [
            (&raws[0], &originals[0]),
            (&raws[2], &originals[1]),
            (&raws[3], &originals[2]),
        ] {
            for (key, value) in original.as_object().unwrap() {
                assert_eq!(&raw[key.as_str()], value, "{key}");
            }
            assert_eq!(raw.to_value(), *original);
            // Keys of other leaves and unknown keys are null, like a `Value`'s.
            assert!(raw["noSuchKey"].is_null());
        }
        assert!(raws[2]["operands"].is_null() && raws[1]["kind"].is_null());
        assert_eq!(raws[3]["fillColor"]["components"][0], json!(0.0));
        // The same value of two leaves is stored, and decoded, once.
        assert!(std::ptr::eq(&raws[0]["ctm"], &raws[2]["ctm"]));
        assert!(!std::ptr::eq(&raws[0]["ctm"], &raws[3]["ctm"]));
    }

    #[test]
    fn leaves_of_one_shape_share_it_wherever_they_are() {
        let s = samples();
        let order = [0, 1, 0, 2, 1, 1, 0];
        let mut raws: Vec<Raw> = order.iter().map(|&i| Raw::owned(s[i].clone())).collect();
        pack(raws.iter_mut());
        for (raw, &i) in raws.iter().zip(&order) {
            assert_eq!(raw.to_value(), s[i]);
        }
        let Repr::Packed(page, _) = &raws[0].0 else {
            panic!("packed")
        };
        assert_eq!(page.data.shapes.len(), 3);
        let shape = |raw: &Raw| match &raw.0 {
            Repr::Packed(page, leaf) => page.data.leaves[*leaf as usize].0,
            _ => unreachable!(),
        };
        assert_eq!(
            order.map(|i| i as u32),
            [0, 1, 2, 3, 4, 5, 6].map(|k| shape(&raws[k]))
        );
    }

    #[test]
    fn refreshed_copies_decode_for_themselves() {
        let originals = samples();
        let mut raws: Vec<Raw> = originals.iter().cloned().map(Raw::owned).collect();
        pack(raws.iter_mut());
        let mut copies = raws.clone();
        // A plain clone shares what its page decoded; a refreshed one does not.
        assert!(std::ptr::eq(&raws[0]["ctm"], &copies[0]["ctm"]));
        refresh(copies.iter_mut());
        assert!(!std::ptr::eq(&raws[0]["ctm"], &copies[0]["ctm"]));
        assert!(std::ptr::eq(&copies[0]["ctm"], &copies[1]["ctm"]));
        for (copy, original) in copies.iter().zip(&originals) {
            assert_eq!(copy.to_value(), *original);
        }
    }

    /// `key_number` finds each key of a page at its place in the sorted keys, and nothing
    /// for other keys.
    #[test]
    fn keys_are_found_by_their_index() {
        let names: [&'static str; 16] = [
            "kind",
            "ctm",
            "bounds",
            "fill",
            "operands",
            "runs",
            "fillColor",
            "strokeColor",
            "fillAlpha",
            "strokeAlpha",
            "clipBounds",
            "groups",
            "a",
            "b",
            "ab",
            "fillPattern",
        ];
        for n in 1..=names.len() {
            let mut record = Record::with_capacity(n, 64);
            for &key in &names[..n] {
                record.set_value(key, &json!(1));
            }
            let data = encode_records(std::slice::from_ref(&record)).expect("packed");
            assert!(data.key_index.len().is_power_of_two() && data.key_index.len() >= 2 * n);
            for (k, key) in data.keys.iter().enumerate() {
                assert_eq!(data.key_number(key), Some(k));
            }
            for missing in ["", "zz", "fil", "fillColour", "Kind", "kind ", "strokeAlph"]
                .iter()
                .chain(&names[n..])
            {
                assert_eq!(data.key_number(missing), None);
            }
        }
    }

    /// A page's values are numbered as they first appear (leaf by leaf, field by field), each
    /// distinct value once: so the packing is what it is however a value is found again.
    #[test]
    fn values_are_numbered_once_in_order_of_appearance() {
        let mut seed = 0x9E3779B97F4A7C15u64;
        let mut next = move || {
            seed ^= seed << 13;
            seed ^= seed >> 7;
            seed ^= seed << 17;
            seed
        };
        let lists: [&[&'static str]; 4] = [
            &["kind", "ctm", "bounds", "fill"],
            &["kind", "ctm", "operands", "fill", "runs"],
            &["kind", "ctm", "bounds", "fill", "ctm"],
            &["a"],
        ];
        let values = [
            json!(null),
            json!("text"),
            json!("path"),
            json!([1.0, 0.0, 0.0, 1.0, 5.0, 6.0]),
            json!([1.0, 0.0, 0.0, 1.0, 5.0, 7.0]),
            json!(3),
            json!({"bytes": [65, 66]}),
            json!([[0.5, 1.5]]),
        ];
        for _ in 0..300 {
            let mut records = Vec::new();
            let mut shape = 0;
            for _ in 0..next() % 40 {
                if next() % 4 == 0 {
                    shape = (next() % 4) as usize;
                }
                let mut record = Record::with_capacity(8, 64);
                for &key in lists[shape] {
                    record.set_value(
                        key,
                        &values[(next() % if next() % 3 == 0 { 8 } else { 2 }) as usize],
                    );
                }
                records.push(record);
            }
            let Some(data) = encode_records(&records) else {
                assert!(records.is_empty());
                continue;
            };
            let value = |id: u32| {
                &data.pool[data.starts[id as usize] as usize..data.starts[id as usize + 1] as usize]
            };
            let mut seen = 0u32;
            for (n, record) in records.iter().enumerate() {
                let (shape, ids) = data.leaf(n as u32);
                let order = &data.shapes[shape as usize].order;
                let live: Vec<usize> = (0..record.len()).filter(|&i| !record.replaced(i)).collect();
                assert_eq!(live.len(), ids.len());
                for ((&i, &id), &k) in live.iter().zip(ids.iter()).zip(order.iter()) {
                    assert_eq!(data.keys[k as usize], record.keys()[i].as_str());
                    assert_eq!(value(id), record.value_bytes(i));
                    assert!(id <= seen);
                    if id == seen {
                        seen += 1;
                    }
                }
            }
            assert_eq!(seen as usize, data.starts.len() - 1);
            let mut distinct: Vec<&[u8]> = (0..seen).map(value).collect();
            distinct.sort();
            distinct.dedup();
            assert_eq!(distinct.len(), seen as usize);
        }
    }

    #[test]
    fn writing_a_field_unpacks_the_leaf() {
        let mut raws: Vec<Raw> = samples().into_iter().map(Raw::owned).collect();
        pack(raws.iter_mut());
        raws[1]["clipBounds"] = json!([0, 0, 1, 1]);
        assert!(!raws[1].is_packed() && raws[0].is_packed());
        assert_eq!(raws[1]["clipBounds"], json!([0, 0, 1, 1]));
        assert_eq!(raws[1]["kind"], json!("path"));
        assert_eq!(raws[0]["kind"], json!("text"));
    }

    #[test]
    fn encode_batch_matches_encode_records_with_alternating_shapes_and_strip() {
        let mut state = 0x9e37_79b9_7f4a_7c15u64;
        let mut next = || {
            state ^= state << 13;
            state ^= state >> 7;
            state ^= state << 17;
            state
        };
        let lists: &[&[&str]] = &[
            &["kind", "bounds", "ctm", "artifact"],
            &[
                "kind",
                "textRuns",
                "textRunFlips",
                "glyphOrigins",
                "glyphRects",
                "operands",
            ],
            &["kind", "bounds", "artifact", "bounds"],
            &["kind", "operator", "ctm"],
        ];
        let values = [
            json!(null),
            json!(false),
            json!(true),
            json!(0),
            json!(42),
            json!("text"),
            json!([1.0, 2.0, 3.0, 4.0]),
            json!([]),
        ];
        let strip = ["textRuns", "textRunFlips", "glyphOrigins", "glyphRects"];
        for _ in 0..200 {
            let mut batch = RecordBatch::default();
            let mut scratch = Record::with_capacity(8, 64);
            let mut expected = Vec::new();
            let count = (next() % 50) as usize;
            for idx in 0..count {
                let shape = (next() % 4) as usize;
                for &key in lists[shape] {
                    scratch.set_value(key, &values[(next() % 8) as usize]);
                }
                let mut rec = scratch.clone();
                batch.push_scratch(&mut scratch);
                let dropped = next() % 11 == 0;
                if dropped {
                    batch.mark_dropped(idx);
                    continue;
                }
                if shape == 1 {
                    batch.mark_strip_text_runs(idx);
                    rec.retain(|k| !strip.contains(&k));
                }
                expected.push(rec);
            }
            let got = encode_batch_data(&batch, &[]);
            let want = encode_records(&expected);
            assert_eq!(got.is_some(), want.is_some());
            let (Some(got), Some(want)) = (got, want) else {
                continue;
            };
            assert_eq!(got.keys, want.keys);
            assert_eq!(got.pool, want.pool);
            assert_eq!(got.starts, want.starts);
            assert_eq!(got.leaves, want.leaves);
            assert_eq!(got.ids, want.ids);
        }
    }
}
