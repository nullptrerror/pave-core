use crate::limits;
use crate::parser;
use crate::{Document, Error, Object, ObjectDamage, ObjectId, Result, Stream};
use std::collections::BTreeMap;
use std::num::TryFromIntError;
use std::str::FromStr;

use log::warn;
#[cfg(feature = "rayon")]
use rayon::prelude::*;

#[derive(Debug)]
pub struct ObjectStream {
    pub objects: BTreeMap<ObjectId, Object>,
    max_objects: usize,
    compression_level: u32,
    /// PAVE: the objects that were read only in part.
    pub(crate) damaged: Vec<(ObjectId, ObjectDamage)>,
}

#[derive(Debug, Clone)]
pub struct ObjectStreamBuilder {
    max_objects: usize,
    compression_level: u32,
}

#[derive(Debug, Clone)]
pub struct ObjectStreamConfig {
    pub max_objects_per_stream: usize,
    pub compression_level: u32,
}

impl Default for ObjectStreamConfig {
    fn default() -> Self {
        Self {
            max_objects_per_stream: 100,
            compression_level: 6,
        }
    }
}

impl ObjectStream {
    /// Parse an existing object stream without modifying its encoded content or
    /// filter dictionary.
    ///
    /// This decodes the stream without any size limit. For untrusted input,
    /// prefer [`ObjectStream::new_with_limit`] to guard against decompression
    /// bombs.
    pub fn new(stream: &Stream) -> Result<ObjectStream> {
        Self::new_with_limit(stream, None)
    }

    /// Parse an existing object stream without modifying it, rejecting the
    /// decoded content if it would exceed `max_decompressed_size` bytes. `None`
    /// means no limit (the behavior of [`ObjectStream::new`]).
    pub fn new_with_limit(stream: &Stream, max_decompressed_size: Option<usize>) -> Result<ObjectStream> {
        let (mut pairs, mut damaged) = (Vec::new(), Vec::new());
        Self::parse_into_with_limit(
            stream,
            max_decompressed_size,
            parser::real_parser(),
            |_| true,
            &mut pairs,
            &mut damaged,
        )?;
        let objects: BTreeMap<ObjectId, Object> = pairs.into_iter().collect();
        Ok(ObjectStream {
            objects,
            max_objects: 100,
            compression_level: 6,
            damaged,
        })
    }

    /// PAVE: the numbers of the objects in the stream, in their order.
    pub(crate) fn object_numbers(stream: &Stream, max_decompressed_size: Option<usize>) -> Result<Vec<u32>> {
        let numbers = std::cell::RefCell::new(Vec::new());
        let note = |number| {
            numbers.borrow_mut().push(number);
            false
        };
        Self::parse_into_with_limit(stream, max_decompressed_size, None, note, &mut Vec::new(), &mut Vec::new())?;
        Ok(numbers.into_inner())
    }

    /// PAVE: stream-parses embedded objects directly into `out`, skipping entries rejected
    /// by `keep(obj_num)` before parsing and avoiding an intermediate `BTreeMap` per `ObjStm`.
    pub(crate) fn parse_into_with_limit(
        stream: &Stream,
        max_decompressed_size: Option<usize>,
        custom_real: Option<parser::RealParser>,
        keep: impl Fn(u32) -> bool,
        out: &mut Vec<(ObjectId, Object)>,
        damaged: &mut Vec<(ObjectId, ObjectDamage)>,
    ) -> Result<()> {
        // Object streams are decoded while the document is loaded, so
        // enforcing the limit here bounds the memory a single stream can use.
        let content = limits::decoded(max_decompressed_size, |max| match max {
            Some(max) => stream.get_plain_content_with_limit(max),
            None => stream.get_plain_content(),
        })?;

        if content.is_empty() {
            return Ok(());
        }

        let first_offset = stream
            .dict
            .get(b"First")
            .and_then(Object::as_i64)?
            .try_into()
            .map_err(|e: TryFromIntError| Error::NumericCast(e.to_string()))?;
        let index_block = content.get(..first_offset).ok_or(Error::InvalidOffset(first_offset))?;

        // PAVE: ISO 32000-1 §7.2.3 & §7.5.7 allow PDF comments (%...\r?\n) anywhere outside
        // strings/streams, including between the ObjStm offset table and /First or before an
        // embedded object's token. Skip comments alongside ASCII whitespace.
        let skip_ws_and_comments = |bytes: &[u8], mut i: usize| -> usize {
            while i < bytes.len() {
                if bytes[i].is_ascii_whitespace() || bytes[i] == 0 {
                    i += 1;
                } else if bytes[i] == b'%' {
                    i += 1;
                    while i < bytes.len() && bytes[i] != b'\n' && bytes[i] != b'\r' {
                        i += 1;
                    }
                } else {
                    break;
                }
            }
            i
        };

        let n = stream.dict.get(b"N").and_then(Object::as_i64)?;
        let est = usize::try_from(n).unwrap_or(0).min(1024);
        let mut numbers: Vec<Option<u32>> = Vec::with_capacity(est * 2);
        let mut idx_pos = 0usize;
        while idx_pos < index_block.len() {
            idx_pos = skip_ws_and_comments(index_block, idx_pos);
            if idx_pos >= index_block.len() {
                break;
            }
            let tok_start = idx_pos;
            let mut val: u64 = 0;
            let mut all_digits = true;
            while idx_pos < index_block.len()
                && !index_block[idx_pos].is_ascii_whitespace()
                && index_block[idx_pos] != 0
                && index_block[idx_pos] != b'%'
            {
                let b = index_block[idx_pos];
                if all_digits && b.is_ascii_digit() {
                    val = val.saturating_mul(10).saturating_add((b - b'0') as u64);
                } else {
                    all_digits = false;
                }
                idx_pos += 1;
            }
            // They take little memory, compared to other values.
            if numbers.len() % 8 == 7 && !limits::values(1) {
                return Err(Error::LoadLimit);
            }
            if all_digits && idx_pos > tok_start {
                numbers.push(u32::try_from(val).ok());
            } else {
                let token = std::str::from_utf8(&index_block[tok_start..idx_pos])
                    .map_err(|e| Error::InvalidObjectStream(e.to_string()))?;
                numbers.push(u32::from_str(token).ok());
            }
        }
        let len = numbers.len() / 2 * 2; // Ensure only pairs.

        if numbers.len().try_into().ok() != n.checked_mul(2) {
            warn!("object stream: the object stream dictionary specifies a wrong number of objects")
        }

        out.reserve(len / 2);
        let mut starts: Option<Vec<usize>> = None;
        for chunk in numbers[..len].chunks_exact(2) {
            let (Some(id), Some(rel_off)) = (chunk[0], chunk[1]) else {
                continue;
            };
            if !keep(id) {
                continue;
            }
            let offset = first_offset + rel_off as usize;
            if offset >= content.len() {
                warn!("out-of-bounds offset in object stream");
                continue;
            }
            let start = skip_ws_and_comments(&content, offset);
            if !limits::read(start - offset) {
                return Err(Error::LoadLimit);
            }
            if start >= content.len() {
                warn!("only whitespace after offset in object stream");
                continue;
            }
            let (object, length) = parser::direct_object_and_length(&content[start..], custom_real);
            if !(limits::values(1) & limits::read(length)) {
                return Err(Error::LoadLimit);
            }
            if let Some(object) = object {
                out.push(((id, 0), object));
            } else {
                // PAVE: keep what can be read of it, up to the next object.
                let starts = starts.get_or_insert_with(|| {
                    let mut starts: Vec<usize> =
                        numbers[..len].iter().skip(1).step_by(2).flatten().map(|&at| first_offset + at as usize).collect();
                    starts.sort_unstable();
                    starts
                });
                let next = starts.partition_point(|&at| at <= start);
                let end = starts.get(next).map_or(content.len(), |&end| end.min(content.len()));
                if !limits::read(end - start) {
                    return Err(Error::LoadLimit);
                }
                let (object, damage) = parser::damaged::direct_object(&content[start..end], custom_real);
                out.push(((id, 0), object));
                damaged.push(((id, 0), damage));
            }
        }

        Ok(())
    }

    /// Create a builder for constructing new object streams
    pub fn builder() -> ObjectStreamBuilder {
        ObjectStreamBuilder {
            max_objects: 100,
            compression_level: 6,
        }
    }

    /// Add an object to the stream
    pub fn add_object(&mut self, id: ObjectId, obj: Object) -> Result<()> {
        // Check if object can be added to stream
        if matches!(obj, Object::Stream(_)) {
            return Err(Error::InvalidObjectStream(
                "Stream objects cannot be stored in object streams".into(),
            ));
        }

        // Check capacity
        if self.objects.len() >= self.max_objects {
            return Err(Error::InvalidObjectStream(format!(
                "Object stream has reached maximum capacity of {} objects",
                self.max_objects
            )));
        }

        self.objects.insert(id, obj);
        Ok(())
    }

    /// Get the number of objects in the stream
    pub fn object_count(&self) -> usize {
        self.objects.len()
    }

    /// Build the stream content in the format required by PDF spec
    pub fn build_stream_content(&self) -> Result<Vec<u8>> {
        if self.objects.is_empty() {
            return Ok(Vec::new());
        }

        // Sort objects by ID for consistent output
        let mut sorted_objects: Vec<_> = self.objects.iter().collect();
        sorted_objects.sort_by_key(|(id, _)| *id);

        // First build the offset table to know its size
        let mut offset_entries = Vec::new();
        let mut current_offset = 0;

        for ((obj_num, _gen), obj) in &sorted_objects {
            // Store the object number and its offset
            offset_entries.push(format!("{obj_num} {current_offset}"));

            // Calculate size of this object's serialization
            let mut obj_bytes = Vec::new();
            crate::writer::Writer::write_object(&mut obj_bytes, obj)?;
            current_offset += obj_bytes.len() + 1; // +1 for space separator
        }

        // Build the complete offset table with proper spacing
        let offset_table = offset_entries.join(" ") + " ";

        // Now build the final content
        let mut content = Vec::new();
        content.extend_from_slice(offset_table.as_bytes());

        // Add serialized objects with space separators
        for ((_, _), obj) in &sorted_objects {
            let mut obj_bytes = Vec::new();
            crate::writer::Writer::write_object(&mut obj_bytes, obj)?;
            content.extend_from_slice(&obj_bytes);
            content.push(b' '); // Space separator between objects
        }

        Ok(content)
    }

    /// Convert to a Stream object ready for insertion into a PDF
    pub fn to_stream_object(&self) -> Result<Stream> {
        let content = self.build_stream_content()?;

        // Calculate where the first object starts
        // We need to find the size of the offset table
        let mut sorted_objects: Vec<_> = self.objects.iter().collect();
        sorted_objects.sort_by_key(|(id, _)| *id);

        // Build the offset entries to calculate exact size
        let mut offset_entries = Vec::new();
        let mut current_offset = 0;

        for ((obj_num, _gen), obj) in &sorted_objects {
            offset_entries.push(format!("{obj_num} {current_offset}"));

            // Calculate size of this object's serialization
            let mut obj_bytes = Vec::new();
            crate::writer::Writer::write_object(&mut obj_bytes, obj)?;
            current_offset += obj_bytes.len() + 1; // +1 for space separator
        }

        // The offset table is joined with spaces and has a trailing space
        let offset_table = offset_entries.join(" ") + " ";
        let first_offset = offset_table.len();

        let dict = dictionary! {
            "Type" => "ObjStm",
            "N" => self.objects.len() as i64,
            "First" => first_offset as i64,
        };

        let mut stream = Stream::new(dict, content);

        // Apply compression - object streams should always be compressed
        if self.compression_level > 0 {
            // Force compression by setting Filter directly
            use flate2::Compression;
            use flate2::write::ZlibEncoder;
            use std::io::prelude::*;

            let compression = match self.compression_level {
                0 => Compression::none(),
                1..=3 => Compression::fast(),
                4..=6 => Compression::default(),
                _ => Compression::best(),
            };

            let mut encoder = ZlibEncoder::new(Vec::new(), compression);
            encoder.write_all(&stream.content)?;
            let compressed = encoder.finish()?;

            stream.dict.set("Filter", "FlateDecode");
            stream.set_content(compressed);
        }

        Ok(stream)
    }

    /// Check if an object can be compressed into an object stream
    pub fn can_be_compressed(id: ObjectId, obj: &Object, doc: &Document) -> bool {
        // Rule 1: Stream objects cannot be compressed
        if matches!(obj, Object::Stream(_)) {
            return false;
        }

        // Rule 2: Objects with non-zero generation cannot be compressed
        if id.1 != 0 {
            return false;
        }

        // Rule 3: Only encryption dictionary cannot be compressed from trailer references
        if let Ok(Object::Reference(encrypt_ref)) = doc.trailer.get(b"Encrypt")
            && id == *encrypt_ref
        {
            return false;
        }

        // Rule 4: Specific object types that cannot be compressed
        if let Object::Dictionary(dict) = obj
            && let Ok(type_obj) = dict.get(b"Type")
            && let Ok(type_name) = type_obj.as_name()
        {
            match type_name {
                // Cross-reference streams and object streams cannot be compressed
                b"XRef" => return false,
                b"ObjStm" => return false,

                // Catalog can only be excluded in linearized PDFs
                b"Catalog" if Self::is_linearized(doc) => {
                    return false;
                }
                b"Catalog" => {}

                // Page, Pages, and all other types CAN be compressed
                _ => {}
            }
        }

        // Default: Allow compression
        true
    }

    /// Check if a PDF document is linearized
    fn is_linearized(doc: &Document) -> bool {
        // In a linearized PDF, the first object after the header should be a
        // linearization dictionary with /Linearized entry
        // For simplicity, we check if any object has a /Linearized entry
        for obj in doc.objects.values() {
            if let Object::Dictionary(dict) = obj
                && dict.has(b"Linearized")
            {
                return true;
            }
        }
        false
    }
}

impl ObjectStreamBuilder {
    /// Set the maximum number of objects per stream
    pub fn max_objects(mut self, max: usize) -> Self {
        self.max_objects = max;
        self
    }

    /// Set the compression level (0-9)
    pub fn compression_level(mut self, level: u32) -> Self {
        self.compression_level = level;
        self
    }

    /// Build the ObjectStream
    pub fn build(self) -> ObjectStream {
        ObjectStream {
            objects: BTreeMap::new(),
            max_objects: self.max_objects,
            compression_level: self.compression_level,
            damaged: Vec::new(),
        }
    }

    /// Get the current max_objects setting
    pub fn get_max_objects(&self) -> usize {
        self.max_objects
    }

    /// Get the current compression_level setting
    pub fn get_compression_level(&self) -> u32 {
        self.compression_level
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::dictionary;

    #[test]
    fn object_stream_skips_pdf_comments_in_index_and_objects() {
        let obj2 = "<< /Type /Catalog /Pages 3 0 R >>\n";
        let obj3 = "%% comment before Pages\n<< /Type /Pages /Count 0 >>\n";
        let header = format!("2 0\n3 {}\n%% trailing comment before /First\n", obj2.len());
        let first = header.len() as i64;
        let data = format!("{header}{obj2}{obj3}").into_bytes();
        let stream = Stream::new(
            dictionary! {
                "Type" => "ObjStm",
                "N" => 2,
                "First" => first,
            },
            data,
        );
        let parsed = ObjectStream::new(&stream).unwrap();
        assert_eq!(parsed.objects.len(), 2);
        assert!(parsed.objects.contains_key(&(2, 0)));
        assert!(parsed.objects.contains_key(&(3, 0)));
    }
}
