use log::{error, warn};
use std::cmp;
use std::collections::{BTreeMap, HashMap, HashSet};
use std::convert::TryInto;
#[cfg(not(feature = "async"))]
use std::fs::File;
#[cfg(not(feature = "async"))]
use std::io::Read;
use std::path::Path;
use std::sync::{Mutex, MutexGuard, PoisonError};

#[cfg(feature = "rayon")]
use rayon::prelude::*;
#[cfg(feature = "async")]
use tokio::fs::File;
#[cfg(feature = "async")]
use tokio::io::{AsyncRead, AsyncReadExt};
#[cfg(feature = "async")]
use tokio::pin;

use crate::common_data_structures;
use crate::encryption::{self, DecryptionError, EncryptionState};
use crate::error::{ParseError, XrefError};
use crate::document::LostPage;
use crate::limits::{self, Meter};
use crate::load_options::{FilterFunc, LoadOptions};
use crate::object_stream::ObjectStream;
use crate::parser;
use crate::xref::{Xref, XrefEntry, XrefType};
use crate::{Dictionary, Document, Error, IncrementalDocument, Object, ObjectDamage, ObjectId, Result};

#[cfg(not(feature = "async"))]
impl Document {
    /// Load a PDF document from a specified file path.
    #[inline]
    pub fn load<P: AsRef<Path>>(path: P) -> Result<Document> {
        Self::load_with_options(path, LoadOptions::default())
    }

    /// Load a PDF document from a specified file path with the given options.
    #[inline]
    pub fn load_with_options<P: AsRef<Path>>(path: P, options: LoadOptions) -> Result<Document> {
        let file = File::open(path)?;
        let capacity = Some(file.metadata()?.len() as usize);
        Self::load_internal(file, capacity, options)
    }

    /// Load a PDF document from a specified file path with a password for encrypted PDFs.
    #[inline]
    pub fn load_with_password<P: AsRef<Path>>(path: P, password: &str) -> Result<Document> {
        Self::load_with_options(path, LoadOptions::with_password(password))
    }

    #[deprecated(since = "0.41.0", note = "Use load_with_options instead")]
    #[inline]
    pub fn load_filtered<P: AsRef<Path>>(path: P, filter_func: FilterFunc) -> Result<Document> {
        Self::load_with_options(path, LoadOptions::with_filter(filter_func))
    }

    /// Load a PDF document from an arbitrary source.
    #[inline]
    pub fn load_from<R: Read>(source: R) -> Result<Document> {
        Self::load_from_with_options(source, LoadOptions::default())
    }

    /// Load a PDF document from an arbitrary source with the given options.
    #[inline]
    pub fn load_from_with_options<R: Read>(source: R, options: LoadOptions) -> Result<Document> {
        Self::load_internal(source, None, options)
    }

    /// Load a PDF document from an arbitrary source with a password for encrypted PDFs.
    #[deprecated(since = "0.41.0", note = "Use load_from_with_options instead")]
    #[inline]
    pub fn load_from_with_password<R: Read>(source: R, password: &str) -> Result<Document> {
        Self::load_from_with_options(source, LoadOptions::with_password(password))
    }

    fn load_internal<R: Read>(mut source: R, capacity: Option<usize>, options: LoadOptions) -> Result<Document> {
        let mut buffer = capacity.map(Vec::with_capacity).unwrap_or_default();
        source.read_to_end(&mut buffer)?;

        Reader {
            buffer: &buffer,
            document: Document::new(),
            encryption_state: None,
            raw_objects: BTreeMap::new(),
            password: options.password,
            strict: options.strict,
            max_decompressed_size: options.max_decompressed_size,
            normal_offsets: Vec::new(),
            damaged: Mutex::default(),
        }
        .read(options.filter)
    }

    /// Load a PDF document from a memory slice.
    pub fn load_mem(buffer: &[u8]) -> Result<Document> {
        Self::load_mem_with_options(buffer, LoadOptions::default())
    }

    /// Load a PDF document from a memory slice with the given options.
    pub fn load_mem_with_options(buffer: &[u8], options: LoadOptions) -> Result<Document> {
        Reader {
            buffer,
            document: Document::new(),
            encryption_state: None,
            raw_objects: BTreeMap::new(),
            password: options.password,
            strict: options.strict,
            max_decompressed_size: options.max_decompressed_size,
            normal_offsets: Vec::new(),
            damaged: Mutex::default(),
        }
        .read(options.filter)
    }

    /// Load a PDF document from a memory slice with a password for encrypted PDFs.
    #[deprecated(since = "0.41.0", note = "Use load_mem_with_options instead")]
    pub fn load_mem_with_password(buffer: &[u8], password: &str) -> Result<Document> {
        Self::load_mem_with_options(buffer, LoadOptions::with_password(password))
    }

    /// Load PDF metadata (title and page count) without loading the entire document.
    /// This is much faster for large PDFs when you only need basic information.
    #[inline]
    pub fn load_metadata<P: AsRef<Path>>(path: P) -> Result<PdfMetadata> {
        let file = File::open(path)?;
        let capacity = Some(file.metadata()?.len() as usize);
        Self::load_metadata_internal(file, capacity, None)
    }

    /// Load PDF metadata from a file path with a password for encrypted PDFs.
    #[inline]
    pub fn load_metadata_with_password<P: AsRef<Path>>(path: P, password: &str) -> Result<PdfMetadata> {
        let file = File::open(path)?;
        let capacity = Some(file.metadata()?.len() as usize);
        Self::load_metadata_internal(file, capacity, Some(password.to_string()))
    }

    /// Load PDF metadata from an arbitrary source without loading the entire document.
    #[inline]
    pub fn load_metadata_from<R: Read>(source: R) -> Result<PdfMetadata> {
        Self::load_metadata_internal(source, None, None)
    }

    /// Load PDF metadata from an arbitrary source with a password for encrypted PDFs.
    #[inline]
    pub fn load_metadata_from_with_password<R: Read>(source: R, password: &str) -> Result<PdfMetadata> {
        Self::load_metadata_internal(source, None, Some(password.to_string()))
    }

    /// Load PDF metadata from a memory slice without loading the entire document.
    #[inline]
    pub fn load_metadata_mem(buffer: &[u8]) -> Result<PdfMetadata> {
        Reader {
            buffer,
            document: Document::new(),
            encryption_state: None,
            raw_objects: BTreeMap::new(),
            password: None,
            strict: false,
            max_decompressed_size: None,
            normal_offsets: Vec::new(),
            damaged: Mutex::default(),
        }
        .read_metadata()
    }

    /// Load PDF metadata from a memory slice with a password for encrypted PDFs.
    #[inline]
    pub fn load_metadata_mem_with_password(buffer: &[u8], password: &str) -> Result<PdfMetadata> {
        Reader {
            buffer,
            document: Document::new(),
            encryption_state: None,
            raw_objects: BTreeMap::new(),
            password: Some(password.to_string()),
            strict: false,
            max_decompressed_size: None,
            normal_offsets: Vec::new(),
            damaged: Mutex::default(),
        }
        .read_metadata()
    }

    fn load_metadata_internal<R: Read>(
        mut source: R, capacity: Option<usize>, password: Option<String>,
    ) -> Result<PdfMetadata> {
        let mut buffer = capacity.map(Vec::with_capacity).unwrap_or_default();
        source.read_to_end(&mut buffer)?;

        Reader {
            buffer: &buffer,
            document: Document::new(),
            encryption_state: None,
            raw_objects: BTreeMap::new(),
            password,
            strict: false,
            max_decompressed_size: None,
            normal_offsets: Vec::new(),
            damaged: Mutex::default(),
        }
        .read_metadata()
    }
}

#[cfg(feature = "async")]
impl Document {
    pub async fn load<P: AsRef<Path>>(path: P) -> Result<Document> {
        Self::load_with_options(path, LoadOptions::default()).await
    }

    /// Load a PDF document from a specified file path with the given options.
    pub async fn load_with_options<P: AsRef<Path>>(path: P, options: LoadOptions) -> Result<Document> {
        let file = File::open(path).await?;
        let metadata = file.metadata().await?;
        let capacity = Some(metadata.len() as usize);
        Self::load_internal(file, capacity, options).await
    }

    /// Load a PDF document from a specified file path with a password for encrypted PDFs.
    pub async fn load_with_password<P: AsRef<Path>>(path: P, password: &str) -> Result<Document> {
        Self::load_with_options(path, LoadOptions::with_password(password)).await
    }

    #[deprecated(since = "0.41.0", note = "Use load_with_options instead")]
    pub async fn load_filtered<P: AsRef<Path>>(path: P, filter_func: FilterFunc) -> Result<Document> {
        Self::load_with_options(path, LoadOptions::with_filter(filter_func)).await
    }

    async fn load_internal<R: AsyncRead>(source: R, capacity: Option<usize>, options: LoadOptions) -> Result<Document> {
        pin!(source);

        let mut buffer = capacity.map(Vec::with_capacity).unwrap_or_default();
        source.read_to_end(&mut buffer).await?;

        Reader {
            buffer: &buffer,
            document: Document::new(),
            encryption_state: None,
            raw_objects: BTreeMap::new(),
            password: options.password,
            strict: options.strict,
            max_decompressed_size: options.max_decompressed_size,
            normal_offsets: Vec::new(),
            damaged: Mutex::default(),
        }
        .read(options.filter)
    }

    /// Load a PDF document from a memory slice.
    pub fn load_mem(buffer: &[u8]) -> Result<Document> {
        Self::load_mem_with_options(buffer, LoadOptions::default())
    }

    /// Load a PDF document from a memory slice with the given options.
    pub fn load_mem_with_options(buffer: &[u8], options: LoadOptions) -> Result<Document> {
        Reader {
            buffer,
            document: Document::new(),
            encryption_state: None,
            raw_objects: BTreeMap::new(),
            password: options.password,
            strict: options.strict,
            max_decompressed_size: options.max_decompressed_size,
            normal_offsets: Vec::new(),
            damaged: Mutex::default(),
        }
        .read(options.filter)
    }

    /// Load PDF metadata (title and page count) without loading the entire document.
    /// This is much faster for large PDFs when you only need basic information.
    #[inline]
    pub async fn load_metadata<P: AsRef<Path>>(path: P) -> Result<PdfMetadata> {
        let file = File::open(path).await?;
        let metadata = file.metadata().await?;
        let capacity = Some(metadata.len() as usize);
        Self::load_metadata_internal(file, capacity, None).await
    }

    /// Load PDF metadata from a file path with a password for encrypted PDFs.
    #[inline]
    pub async fn load_metadata_with_password<P: AsRef<Path>>(path: P, password: &str) -> Result<PdfMetadata> {
        let file = File::open(path).await?;
        let metadata = file.metadata().await?;
        let capacity = Some(metadata.len() as usize);
        Self::load_metadata_internal(file, capacity, Some(password.to_string())).await
    }

    /// Load PDF metadata from an arbitrary source without loading the entire document.
    #[inline]
    pub async fn load_metadata_from<R: AsyncRead>(source: R) -> Result<PdfMetadata> {
        Self::load_metadata_internal(source, None, None).await
    }

    /// Load PDF metadata from an arbitrary source with a password for encrypted PDFs.
    #[inline]
    pub async fn load_metadata_from_with_password<R: AsyncRead>(source: R, password: &str) -> Result<PdfMetadata> {
        Self::load_metadata_internal(source, None, Some(password.to_string())).await
    }

    /// Load PDF metadata from a memory slice without loading the entire document.
    #[inline]
    pub fn load_metadata_mem(buffer: &[u8]) -> Result<PdfMetadata> {
        Reader {
            buffer,
            document: Document::new(),
            encryption_state: None,
            raw_objects: BTreeMap::new(),
            password: None,
            strict: false,
            max_decompressed_size: None,
            normal_offsets: Vec::new(),
            damaged: Mutex::default(),
        }
        .read_metadata()
    }

    /// Load PDF metadata from a memory slice with a password for encrypted PDFs.
    #[inline]
    pub fn load_metadata_mem_with_password(buffer: &[u8], password: &str) -> Result<PdfMetadata> {
        Reader {
            buffer,
            document: Document::new(),
            encryption_state: None,
            raw_objects: BTreeMap::new(),
            password: Some(password.to_string()),
            strict: false,
            max_decompressed_size: None,
            normal_offsets: Vec::new(),
            damaged: Mutex::default(),
        }
        .read_metadata()
    }

    async fn load_metadata_internal<R: AsyncRead>(
        source: R, capacity: Option<usize>, password: Option<String>,
    ) -> Result<PdfMetadata> {
        pin!(source);

        let mut buffer = capacity.map(Vec::with_capacity).unwrap_or_default();
        source.read_to_end(&mut buffer).await?;

        Reader {
            buffer: &buffer,
            document: Document::new(),
            encryption_state: None,
            raw_objects: BTreeMap::new(),
            password,
            strict: false,
            max_decompressed_size: None,
            normal_offsets: Vec::new(),
            damaged: Mutex::default(),
        }
        .read_metadata()
    }
}

impl TryInto<Document> for &[u8] {
    type Error = Error;

    fn try_into(self) -> Result<Document> {
        Reader {
            buffer: self,
            document: Document::new(),
            encryption_state: None,
            raw_objects: BTreeMap::new(),
            password: None,
            strict: false,
            max_decompressed_size: None,
            normal_offsets: Vec::new(),
            damaged: Mutex::default(),
        }
        .read(None)
    }
}

#[cfg(not(feature = "async"))]
impl IncrementalDocument {
    /// Load a PDF document from a specified file path.
    #[inline]
    pub fn load<P: AsRef<Path>>(path: P) -> Result<Self> {
        let file = File::open(path)?;
        let capacity = Some(file.metadata()?.len() as usize);
        Self::load_internal(file, capacity)
    }

    /// Load a PDF document from an arbitrary source.
    #[inline]
    pub fn load_from<R: Read>(source: R) -> Result<Self> {
        Self::load_internal(source, None)
    }

    fn load_internal<R: Read>(mut source: R, capacity: Option<usize>) -> Result<Self> {
        let mut buffer = capacity.map(Vec::with_capacity).unwrap_or_default();
        source.read_to_end(&mut buffer)?;

        let document = Reader {
            buffer: &buffer,
            document: Document::new(),
            encryption_state: None,
            raw_objects: BTreeMap::new(),
            password: None,
            strict: false,
            max_decompressed_size: None,
            normal_offsets: Vec::new(),
            damaged: Mutex::default(),
        }
        .read(None)?;

        Ok(IncrementalDocument::create_from(buffer, document))
    }

    /// Load a PDF document from a memory slice.
    pub fn load_mem(buffer: &[u8]) -> Result<Document> {
        buffer.try_into()
    }
}

#[cfg(feature = "async")]
impl IncrementalDocument {
    /// Load a PDF document from a specified file path.
    #[inline]
    pub async fn load<P: AsRef<Path>>(path: P) -> Result<Self> {
        let file = File::open(path).await?;
        let metadata = file.metadata().await?;
        let capacity = Some(metadata.len() as usize);
        Self::load_internal(file, capacity).await
    }

    /// Load a PDF document from an arbitrary source.
    #[inline]
    pub async fn load_from<R: AsyncRead>(source: R) -> Result<Self> {
        Self::load_internal(source, None).await
    }

    async fn load_internal<R: AsyncRead>(source: R, capacity: Option<usize>) -> Result<Self> {
        pin!(source);

        let mut buffer = capacity.map(Vec::with_capacity).unwrap_or_default();
        source.read_to_end(&mut buffer).await?;

        let document = Reader {
            buffer: &buffer,
            document: Document::new(),
            encryption_state: None,
            raw_objects: BTreeMap::new(),
            password: None,
            strict: false,
            max_decompressed_size: None,
            normal_offsets: Vec::new(),
            damaged: Mutex::default(),
        }
        .read(None)?;

        Ok(IncrementalDocument::create_from(buffer, document))
    }

    /// Load a PDF document from a memory slice.
    pub fn load_mem(buffer: &[u8]) -> Result<Document> {
        buffer.try_into()
    }
}

impl TryInto<IncrementalDocument> for &[u8] {
    type Error = Error;

    fn try_into(self) -> Result<IncrementalDocument> {
        let document = Reader {
            buffer: self,
            document: Document::new(),
            encryption_state: None,
            raw_objects: BTreeMap::new(),
            password: None,
            strict: false,
            max_decompressed_size: None,
            normal_offsets: Vec::new(),
            damaged: Mutex::default(),
        }
        .read(None)?;

        Ok(IncrementalDocument::create_from(self.to_vec(), document))
    }
}

pub struct Reader<'a> {
    pub buffer: &'a [u8],
    pub document: Document,
    pub encryption_state: Option<EncryptionState>,
    pub raw_objects: BTreeMap<ObjectId, &'a [u8]>, // The bytes of encrypted objects
    pub password: Option<String>,                 // Password for encrypted PDFs
    pub strict: bool,                             // Reject non-conforming PDFs when true
    /// Maximum decompressed size, in bytes, allowed for any single stream
    /// (object streams and cross-reference streams) decoded during loading.
    /// `None` (the default) applies no limit; set it to guard against
    /// decompression bombs. See [`crate::LoadOptions`].
    pub max_decompressed_size: Option<usize>,
    /// Sorted unique byte offsets of every `XrefEntry::Normal` entry in the
    /// final cross-reference table. Built once when the table is complete so
    /// object-boundary lookups can binary-search the successor offset instead
    /// of scanning all xref entries on each call.
    normal_offsets: Vec<usize>,
    /// PAVE: the objects that were read only in part (see [`Document::damaged_objects`]).
    damaged: Mutex<BTreeMap<ObjectId, ObjectDamage>>,
}

/// Maximum allowed embedding of literal strings.
pub const MAX_BRACKET: usize = 100;

pub const MAX_NESTING_DEPTH: usize = 100;

/// Cap on reconstructed cross-reference entries, bounding memory on hostile inputs.
const MAX_RECONSTRUCTED_OBJECTS: usize = 1_000_000;

/// Cap on how many trailing `trailer` dictionaries are inspected for a `/Root`.
const MAX_TRAILER_CANDIDATES: usize = 16;

/// PDF metadata extracted without loading the entire document.
/// This is useful for quickly getting basic information about large PDFs.
#[derive(Debug, Clone)]
pub struct PdfMetadata {
    /// Document title from Info dictionary
    pub title: Option<String>,
    /// Document author from Info dictionary
    pub author: Option<String>,
    /// Document subject from Info dictionary
    pub subject: Option<String>,
    /// Document keywords from Info dictionary
    pub keywords: Option<String>,
    /// Application that created the document
    pub creator: Option<String>,
    /// Application that produced the document
    pub producer: Option<String>,
    /// Document creation date (PDF date format: D:YYYYMMDDHHmmSSOHH'mm')
    pub creation_date: Option<String>,
    /// Document modification date (PDF date format: D:YYYYMMDDHHmmSSOHH'mm')
    pub modification_date: Option<String>,
    /// Custom Info dictionary entries that are not part of the standard set above.
    ///
    /// Producers commonly use the Info dictionary to attach application-specific
    /// metadata (for example, Microsoft Information Protection labels stored as
    /// `MSIP_Label_{GUID}_{Property}` keys). Such entries used to be discarded
    /// by the metadata-only loader; they are now preserved here as raw `Object`
    /// values so callers can inspect or decode them as needed.
    pub custom: HashMap<Vec<u8>, Object>,
    /// Number of pages in the document
    pub page_count: u32,
    /// PDF version
    pub version: String,
    /// Whether the document declares encryption (an `/Encrypt` entry in the
    /// trailer). When `true`, string and stream contents are encrypted; the
    /// standard Info fields above are populated only if the document could be
    /// decrypted — e.g. an empty user password, or a password supplied via a
    /// `*_with_password` loader.
    pub encrypted: bool,
}

struct InfoMetadata {
    title: Option<String>,
    author: Option<String>,
    subject: Option<String>,
    keywords: Option<String>,
    creator: Option<String>,
    producer: Option<String>,
    creation_date: Option<String>,
    modification_date: Option<String>,
    custom: HashMap<Vec<u8>, Object>,
}

impl InfoMetadata {
    fn empty() -> Self {
        Self {
            title: None,
            author: None,
            subject: None,
            keywords: None,
            creator: None,
            producer: None,
            creation_date: None,
            modification_date: None,
            custom: HashMap::new(),
        }
    }
}

/// Standard Info dictionary keys defined in PDF 1.7 §14.3.3 ("Document
/// Information Dictionary"). Any other key is preserved on
/// `PdfMetadata::custom` rather than dropped.
const STANDARD_INFO_KEYS: &[&[u8]] = &[
    b"Title",
    b"Author",
    b"Subject",
    b"Keywords",
    b"Creator",
    b"Producer",
    b"CreationDate",
    b"ModDate",
    b"Trapped",
];

impl<'a> Reader<'a> {
    /// Read metadata (title and page count) without loading the entire document.
    /// This is much faster for large PDFs when you only need basic information.
    ///
    /// For encrypted PDFs, use `Document::load_metadata_with_password()` instead.
    pub fn read_metadata(mut self) -> Result<PdfMetadata> {
        let offset = self.buffer.windows(5).position(|w| w == b"%PDF-").unwrap_or(0);
        self.buffer = &self.buffer[offset..];
        let _counting = limits::count_for(Some(Meter::new(self.buffer.len())));

        let version = parser::header(self.buffer, self.strict).ok_or(ParseError::InvalidFileHeader)?;

        let (xref, trailer) = match self.resolve_xref_and_trailer() {
            Ok(resolved) => resolved,
            Err(err) => match self.reconstruct_xref_and_trailer() {
                Some(reconstructed) => {
                    warn!("cross-reference resolution failed ({err}); recovered by scanning for indirect objects");
                    // deliberate: no on-disk table exists to point at. Zero marks the
                    // offset "unknown" so `Document::new_from_prev` omits `/Prev` instead
                    // of recording end-of-file; `object_end` clamps to the buffer either way.
                    self.document.xref_start = 0;
                    reconstructed
                }
                None => return Err(err),
            },
        };

        self.set_reference_table(xref);
        self.document.trailer = trailer.clone();
        let encrypted = self.document.trailer.get(b"Encrypt").is_ok();
        // For encrypted PDFs, set up decryption so the Info dictionary can be
        // read. If the document is protected by a password we cannot supply,
        // still report what we have (notably `encrypted`) rather than failing
        // the whole call; callers needing the Info fields should use a
        // `*_with_password` loader.
        let needs_password = if encrypted {
            match self.setup_encryption_for_metadata() {
                Ok(()) => false,
                // No usable password was available (empty password failed and
                // none was supplied): report `encrypted` without the Info
                // fields. A wrong supplied password still surfaces as an error.
                Err(Error::Unimplemented(_)) => true,
                Err(e) => return Err(e),
            }
        } else {
            false
        };

        let info_metadata = if needs_password {
            InfoMetadata::empty()
        } else {
            self.extract_info_metadata()?
        };
        let page_count = if needs_password { 0 } else { self.extract_page_count()? };

        Ok(PdfMetadata {
            title: info_metadata.title,
            author: info_metadata.author,
            subject: info_metadata.subject,
            keywords: info_metadata.keywords,
            creator: info_metadata.creator,
            producer: info_metadata.producer,
            creation_date: info_metadata.creation_date,
            modification_date: info_metadata.modification_date,
            custom: info_metadata.custom,
            page_count,
            version,
            encrypted,
        })
    }

    fn extract_info_metadata(&self) -> Result<InfoMetadata> {
        let info_ref = match self.document.trailer.get(b"Info") {
            Ok(obj) => obj.as_reference().ok(),
            Err(_) => return Ok(InfoMetadata::empty()),
        };

        let info_id = match info_ref {
            Some(id) => id,
            None => return Ok(InfoMetadata::empty()),
        };

        let mut already_seen = HashSet::new();
        let info_obj = match self.get_object(info_id, &mut already_seen) {
            Ok(obj) => obj,
            Err(_) => return Ok(InfoMetadata::empty()),
        };

        let info_dict = match info_obj.as_dict() {
            Ok(dict) => dict,
            Err(_) => return Ok(InfoMetadata::empty()),
        };

        let mut custom = HashMap::new();
        for (key, value) in info_dict.iter() {
            if STANDARD_INFO_KEYS.contains(&key.as_slice()) {
                continue;
            }
            custom.insert(key.clone(), value.clone());
        }

        Ok(InfoMetadata {
            title: Self::extract_string_field(info_dict, b"Title"),
            author: Self::extract_string_field(info_dict, b"Author"),
            subject: Self::extract_string_field(info_dict, b"Subject"),
            keywords: Self::extract_string_field(info_dict, b"Keywords"),
            creator: Self::extract_string_field(info_dict, b"Creator"),
            producer: Self::extract_string_field(info_dict, b"Producer"),
            creation_date: Self::extract_string_field(info_dict, b"CreationDate"),
            modification_date: Self::extract_string_field(info_dict, b"ModDate"),
            custom,
        })
    }

    fn extract_string_field(dict: &Dictionary, key: &[u8]) -> Option<String> {
        match dict.get(key) {
            Ok(obj) => match obj {
                Object::String(_bytes, _) => common_data_structures::decode_text_string(obj).ok(),
                _ => None,
            },
            Err(_) => None,
        }
    }

    fn extract_page_count(&self) -> Result<u32> {
        let root_ref = match self.document.trailer.get(b"Root").and_then(Object::as_reference) {
            Ok(id) => id,
            Err(_) => return Ok(0),
        };

        let mut already_seen = HashSet::new();
        let catalog_obj = match self.get_object(root_ref, &mut already_seen) {
            Ok(obj) => obj,
            Err(_) => return Ok(0),
        };

        let catalog_dict = match catalog_obj.as_dict() {
            Ok(dict) => dict,
            Err(_) => return Ok(0),
        };

        let pages_ref = match catalog_dict.get(b"Pages").and_then(Object::as_reference) {
            Ok(id) => id,
            Err(_) => return Ok(0),
        };

        self.get_pages_tree_count(pages_ref, &mut HashSet::new(), 0).or(Ok(0))
    }

    fn get_pages_tree_count(&self, pages_id: ObjectId, seen: &mut HashSet<ObjectId>, depth: usize) -> Result<u32> {
        // `seen` catches a repeated node (a cycle); it does not bound the depth of a long,
        // non-cyclic /Pages chain with no /Count, which recurses once per level. Cap that
        // separately, matching this crate's existing MAX_NESTING_DEPTH budget.
        if depth >= MAX_NESTING_DEPTH {
            return Ok(0);
        }
        if seen.contains(&pages_id) {
            return Err(Error::ReferenceCycle(pages_id));
        }
        seen.insert(pages_id);

        let mut already_seen = HashSet::new();
        let pages_obj = match self.get_object(pages_id, &mut already_seen) {
            Ok(obj) => obj,
            Err(_) => return Ok(0),
        };

        let pages_dict = match pages_obj.as_dict() {
            Ok(dict) => dict,
            Err(_) => return Ok(0),
        };

        match pages_dict.get_type() {
            Ok(type_name) if type_name == b"Page" => Ok(1),
            Ok(type_name) if type_name == b"Pages" => {
                if let Ok(count_obj) = pages_dict.get(b"Count")
                    && let Ok(count) = count_obj.as_i64()
                    && count >= 0
                {
                    return Ok(count as u32);
                }

                let kids = match pages_dict.get(b"Kids").and_then(Object::as_array) {
                    Ok(arr) => arr,
                    Err(_) => return Ok(0),
                };

                let mut total = 0u32;
                for kid in kids.iter() {
                    if let Ok(kid_ref) = kid.as_reference()
                        && let Ok(count) = self.get_pages_tree_count(kid_ref, seen, depth + 1)
                    {
                        total += count;
                    }
                }
                Ok(total)
            }
            _ => Ok(1),
        }
    }

    /// Read whole document.
    pub fn read(mut self, filter_func: Option<FilterFunc>) -> Result<Document> {
        let offset = self.buffer.windows(5).position(|w| w == b"%PDF-").unwrap_or(0);
        self.buffer = &self.buffer[offset..];
        let _counting = limits::count_for(Some(Meter::new(self.buffer.len())));

        // The document structure can be expressed in PEG as:
        //   document <- header indirect_object* xref trailer xref_start
        let version = parser::header(self.buffer, self.strict).ok_or(ParseError::InvalidFileHeader)?;

        //The binary_mark is in line 2 after the pdf version. If at other line number, then will be declared as invalid
        // pdf.
        if let Some(pos) = self.buffer.iter().position(|&byte| byte == b'\n')
            && let Some(binary_mark) = parser::binary_mark(&self.buffer[pos + 1..])
            && binary_mark.iter().all(|&byte| byte >= 128)
        {
            self.document.binary_mark = binary_mark;
        }

        // Fall back to reconstruction only after all standard resolution fails.
        let (xref, trailer) = match self.resolve_xref_and_trailer() {
            Ok(resolved) => resolved,
            Err(err) => match self.reconstruct_xref_and_trailer() {
                Some(reconstructed) => {
                    warn!("cross-reference resolution failed ({err}); recovered by scanning for indirect objects");
                    // deliberate: no on-disk table exists to point at. Zero marks the
                    // offset "unknown" so `Document::new_from_prev` omits `/Prev` instead
                    // of recording end-of-file; `object_end` clamps to the buffer either way.
                    self.document.xref_start = 0;
                    reconstructed
                }
                None => return Err(err),
            },
        };

        self.document.version = version;
        self.document.max_id = xref.size - 1;
        self.document.trailer = trailer;
        let xref = self.correct_object_offsets(xref);
        limits::check()?;
        self.set_reference_table(xref);

        // Check if encrypted
        let is_encrypted = self.document.trailer.get(b"Encrypt").is_ok();

        if is_encrypted {
            // For encrypted PDFs, use a special loading strategy
            self.load_encrypted_document(filter_func)?;
        } else {
            // For non-encrypted PDFs, use the normal loading
            self.load_objects_raw(filter_func)?;
            // PAVE: in lenient mode, a table that does not lead to all pages is not trusted (its
            // offsets may be shifted, or it may leave out objects). Rebuild it by scanning for
            // object headers, and keep the result if it has more pages, or a catalog where there
            // was none.
            let pages = self.document.page_iter().count();
            let missing = |lost: &LostPage| matches!(lost, LostPage::Missing(_));
            if !self.strict
                && filter_func.is_none()
                && (pages == 0 || self.document.lost_pages().iter().any(missing))
                && let Some((xref, trailer)) = self.reconstruct_xref_and_trailer()
            {
                let had_catalog = self.document.catalog().is_ok();
                // Only one set of objects is held at a time.
                self.document.objects.clear();
                let read = (
                    std::mem::replace(&mut self.document.reference_table, xref.clone()),
                    std::mem::replace(&mut self.document.trailer, trailer),
                    std::mem::replace(&mut self.document.max_id, xref.size.saturating_sub(1)),
                    std::mem::replace(&mut self.document.xref_start, 0),
                );
                self.set_reference_table(xref);
                self.load_objects_raw(filter_func)?;
                let more_pages = self.document.page_iter().count() > pages;
                if more_pages || (!had_catalog && self.document.catalog().is_ok()) {
                    warn!("the cross-reference table leaves out pages; recovered by scanning for indirect objects");
                } else {
                    let xref;
                    (xref, self.document.trailer, self.document.max_id, self.document.xref_start) = read;
                    self.document.objects.clear();
                    self.set_reference_table(xref);
                    self.load_objects_raw(filter_func)?;
                }
            }
        }

        // Object-stream members join `objects` only during loading, after
        // `max_id` was derived from the xref size. Keep the ceiling at least
        // at the highest loaded object so new ids cannot collide with live ones.
        if let Some(&max_loaded_id) = self.document.objects.keys().next_back() {
            self.document.max_id = self.document.max_id.max(max_loaded_id.0);
        }

        self.resolve_indirect_stream_filters();
        limits::check()?;
        if !self.strict {
            self.document.make_pages_indirect();
            let mut damaged = std::mem::take(&mut *self.damaged_mut());
            damaged.retain(|id, _| self.document.objects.contains_key(id));
            self.document.damaged_objects = damaged;
        }

        Ok(self.document)
    }

    /// Resolves indirect `/Filter` and `/DecodeParms` entries (and indirect elements inside
    /// filter or parameter arrays) on stream dictionaries so `Stream::filters()` and
    /// decompression work whether those entries are direct or indirect (ISO 32000-1, 7.3.10
    /// and Table 5).
    fn resolve_indirect_stream_filters(&mut self) {
        fn needs_resolve(obj: &Object) -> bool {
            match obj {
                Object::Reference(_) => true,
                Object::Array(items) => items.iter().any(|item| matches!(item, Object::Reference(_))),
                _ => false,
            }
        }
        /// What a chain of references leads to.
        fn target<'d>(doc: &'d Document, obj: &'d Object) -> Option<&'d Object> {
            let mut cur = obj;
            for _ in 0..=MAX_NESTING_DEPTH {
                match cur {
                    Object::Reference(id) => cur = doc.objects.get(id)?,
                    other => return Some(other),
                }
            }
            None
        }
        /// PAVE: a copy for the dictionary of one stream. `None` if it would take too much memory:
        /// many streams can refer to the same large object.
        fn copy(obj: &Object) -> Option<Object> {
            fn count(obj: &Object) -> bool {
                match obj {
                    Object::Name(bytes) | Object::String(bytes, _) => limits::read(bytes.len()),
                    Object::Array(items) => limits::values(items.len()) && items.iter().all(count),
                    Object::Dictionary(dict) => {
                        limits::values(dict.len()) && dict.iter().all(|(key, value)| limits::read(key.len()) && count(value))
                    }
                    Object::Stream(_) => false,
                    _ => true,
                }
            }
            count(obj).then(|| obj.clone())
        }
        /// PAVE: the items of an array are filter names, parameter dictionaries or null, so an
        /// array among them stays as it is. Resolving it as well did not end for an array that
        /// contains itself.
        fn resolve_entry(doc: &Document, obj: &Object) -> Option<Object> {
            match target(doc, obj)? {
                Object::Array(items) => {
                    let resolve = |item| match target(doc, item) {
                        None | Some(Object::Array(_)) => copy(item),
                        Some(target) => copy(target).or_else(|| copy(item)),
                    };
                    limits::values(items.len()).then(|| items.iter().map(resolve).collect::<Option<_>>().map(Object::Array))?
                }
                other => copy(other),
            }
        }

        let mut updates: Vec<(ObjectId, Option<Object>, Option<Object>)> = Vec::new();
        for (&id, obj) in &self.document.objects {
            if let Object::Stream(stream) = obj {
                let filter = stream
                    .dict
                    .get_opt(b"Filter")
                    .filter(|o| needs_resolve(o))
                    .and_then(|o| resolve_entry(&self.document, o));
                let parms = stream
                    .dict
                    .get_opt(b"DecodeParms")
                    .filter(|o| needs_resolve(o))
                    .and_then(|o| resolve_entry(&self.document, o));
                if filter.is_some() || parms.is_some() {
                    updates.push((id, filter, parms));
                }
            }
        }
        for (id, filter, parms) in updates {
            if let Some(Object::Stream(stream)) = self.document.objects.get_mut(&id) {
                if let Some(f) = filter {
                    stream.dict.set(b"Filter", f);
                }
                if let Some(p) = parms {
                    stream.dict.set(b"DecodeParms", p);
                }
            }
        }
    }

    fn load_encrypted_document(&mut self, _filter_func: Option<FilterFunc>) -> Result<()> {
        let _counting = limits::count_for(Some(Meter::new(self.buffer.len())));
        // First, extract all raw object bytes without parsing
        let entries: Vec<_> = self
            .document
            .reference_table
            .entries
            .iter()
            .map(|(k, v)| (*k, v.clone()))
            .collect();

        let mut object_streams = Vec::new();
        const END: &[u8] = b"endobj";
        let object_ends: Vec<usize> = self
            .buffer
            .windows(END.len())
            .enumerate()
            .filter(|(_, window)| *window == END)
            .map(|(at, _)| at + END.len())
            .collect();

        for (obj_num, entry) in entries {
            if !limits::kept() {
                return Err(Error::LoadLimit);
            }
            match entry {
                XrefEntry::Normal { offset, .. } => {
                    if let Ok((obj_id, raw_bytes)) = self.extract_raw_object(offset as usize, &object_ends) {
                        self.raw_objects.insert(obj_id, raw_bytes);
                    }
                }
                XrefEntry::Compressed { container, index } => {
                    // Store compressed object info for later processing
                    object_streams.push((obj_num, container, index));
                }
                XrefEntry::Free | XrefEntry::UnusableFree => {
                    // Skip free entries
                }
            }
        }

        let encrypt_obj_ids = self.parse_encryption_dictionary()?;

        if self.authenticate_and_setup_encryption(false)?.is_none() {
            return Ok(());
        }

        if let Some(ref state) = self.encryption_state {
            let encrypt_ref = self
                .document
                .trailer
                .get(b"Encrypt")
                .ok()
                .and_then(|o| o.as_reference().ok());

            for (obj_id, raw_bytes) in &self.raw_objects {
                if encrypt_obj_ids.contains(obj_id) {
                    continue;
                }
                if !limits::kept() {
                    return Err(Error::LoadLimit);
                }

                if let Ok((id, mut obj)) = self.parse_raw_object(raw_bytes) {
                    self.recover_stream_content(id, &mut obj, raw_bytes);
                    let _ = encryption::decrypt_object(state, *obj_id, &mut obj);
                    self.document.objects.insert(id, obj);
                }
            }

            let mut streams_to_process: std::collections::HashMap<u32, Vec<(u32, u16)>> =
                std::collections::HashMap::new();
            for (obj_num, container_id, index) in object_streams {
                streams_to_process
                    .entry(container_id)
                    .or_default()
                    .push((obj_num, index));
            }

            for (container_id, objects_in_stream) in streams_to_process {
                if !limits::kept() {
                    return Err(Error::LoadLimit);
                }
                if let Some(container_obj) = self.document.objects.get(&(container_id, 0))
                    && let Ok(stream) = container_obj.as_stream()
                {
                    match ObjectStream::new_with_limit(stream, self.max_decompressed_size) {
                        Ok(object_stream) => {
                            for (obj_num, _index) in objects_in_stream {
                                let obj_id = (obj_num, 0);
                                if let Some(obj) = object_stream.objects.get(&obj_id) {
                                    self.document.objects.insert(obj_id, obj.clone());
                                }
                            }
                            self.note_damages(&object_stream.damaged);
                        }
                        Err(_e) => {}
                    }
                }
            }

            let mut stored_state = state.clone();
            // Record the /Encrypt dictionary's object id so that a later
            // incremental save can restore `/Encrypt N G R` in the appended
            // trailer. See `IncrementalDocument::save_internal`.
            stored_state.encrypt_object_id = encrypt_ref;
            self.document.encryption_state = Some(stored_state);

            if let Some(enc_ref) = encrypt_ref {
                self.document.objects.remove(&enc_ref);
            }
            self.document.trailer.remove(b"Encrypt");
        }

        limits::check()
    }

    fn parse_raw_object(&self, raw_bytes: &[u8]) -> Result<(ObjectId, Object)> {
        // Parse the raw bytes as an indirect object
        parser::indirect_object(raw_bytes, 0, None, self, &mut HashSet::new(), None, true)
    }

    /// Install a fully merged cross-reference table and derive its sorted
    /// offset index. All later object-boundary lookups go through that index,
    /// so it must be rebuilt whenever the table is replaced.
    fn set_reference_table(&mut self, xref: Xref) {
        let mut normal_offsets: Vec<usize> = xref
            .entries
            .values()
            .filter_map(|entry| match entry {
                XrefEntry::Normal { offset, .. } => Some(*offset as usize),
                _ => None,
            })
            .collect();
        normal_offsets.sort_unstable();
        normal_offsets.dedup();
        self.normal_offsets = normal_offsets;
        self.document.reference_table = xref;
    }

    fn load_objects_raw(&mut self, filter_func: Option<FilterFunc>) -> Result<()> {
        self.damaged_mut().clear();
        let meter = Meter::new(self.buffer.len());
        let _counting = limits::count_for(Some(meter.clone()));
        let is_encrypted = self.document.trailer.get(b"Encrypt").is_ok();
        let mut zero_length_streams: Vec<ObjectId> = Vec::new();
        let mut object_streams: Vec<(ObjectId, Object)> = Vec::new();

        // Build a map of which container each compressed object belongs to
        // according to the xref. This prevents stale ObjStm copies (e.g., from
        // linearization first-page sections) from overriding the correct version.
        enum CompressedMap {
            Dense(Vec<u32>),
            Sparse(HashMap<u32, u32>),
        }
        impl CompressedMap {
            #[inline]
            fn get(&self, obj_num: u32) -> Option<u32> {
                match self {
                    Self::Dense(v) => v
                        .get(obj_num as usize)
                        .copied()
                        .filter(|&c| c != 0)
                        .map(|c| c - 1),
                    Self::Sparse(m) => m.get(&obj_num).copied(),
                }
            }
        }
        enum ContainerSet {
            Bits(Vec<u64>),
            Sparse(HashSet<u32>),
        }
        impl ContainerSet {
            #[inline]
            fn contains(&self, id: u32) -> bool {
                match self {
                    Self::Bits(bits) => bits
                        .get((id as usize) >> 6)
                        .is_some_and(|&w| (w & (1u64 << (id & 63))) != 0),
                    Self::Sparse(s) => s.contains(&id),
                }
            }
        }
        let mut compressed_count = 0usize;
        let mut max_compressed_id = 0u32;
        let mut max_container_id = 0u32;
        for (&id, entry) in &self.document.reference_table.entries {
            if let XrefEntry::Compressed { container, .. } = *entry {
                compressed_count += 1;
                max_compressed_id = max_compressed_id.max(id);
                max_container_id = max_container_id.max(container);
            }
        }
        let compressed_obj_containers = if compressed_count == 0 {
            CompressedMap::Dense(Vec::new())
        } else if max_compressed_id <= 4_000_000 {
            let mut v = vec![0u32; max_compressed_id as usize + 1];
            for (&id, entry) in &self.document.reference_table.entries {
                if let XrefEntry::Compressed { container, .. } = *entry {
                    v[id as usize] = container.saturating_add(1);
                }
            }
            CompressedMap::Dense(v)
        } else {
            CompressedMap::Sparse(
                self.document
                    .reference_table
                    .entries
                    .iter()
                    .filter_map(|(&id, entry)| match *entry {
                        XrefEntry::Compressed { container, .. } => Some((id, container)),
                        _ => None,
                    })
                    .collect(),
            )
        };
        let compressed_containers = if compressed_count == 0 {
            ContainerSet::Bits(Vec::new())
        } else if max_container_id <= 4_000_000 {
            let mut bits = vec![0u64; ((max_container_id as usize) >> 6) + 1];
            for entry in self.document.reference_table.entries.values() {
                if let XrefEntry::Compressed { container, .. } = *entry {
                    bits[(container as usize) >> 6] |= 1u64 << (container & 63);
                }
            }
            ContainerSet::Bits(bits)
        } else {
            ContainerSet::Sparse(
                self.document
                    .reference_table
                    .entries
                    .values()
                    .filter_map(|entry| match *entry {
                        XrefEntry::Compressed { container, .. } => Some(container),
                        _ => None,
                    })
                    .collect(),
            )
        };
        let is_obj_stm = |object_id: ObjectId, stream: &crate::Stream| -> bool {
            stream.dict.has_type(b"ObjStm")
                || (!self.strict
                    && compressed_containers.contains(object_id.0)
                    && stream.dict.has(b"N")
                    && stream.dict.has(b"First"))
        };
        let normal_offsets = &self.normal_offsets;
        type LoadedEntry = (u32, u16, ObjectId, Object, bool);

        let load_one = |xref_id: u32,
                        offset: u32,
                        generation: u16,
                        custom_real: Option<parser::RealParser>,
                        already_seen: &mut HashSet<ObjectId>,
                        local_obj_streams: &mut Vec<(ObjectId, Object)>,
                        local_zero_len: &mut Vec<ObjectId>|
         -> Result<Option<LoadedEntry>> {
            if !limits::kept() {
                return Err(Error::LoadLimit);
            }
            already_seen.clear();
            // PAVE: seed the current xref entry so indirect stream /Length lookups
            // pointing back into this object (directly or via a compressed /ObjStm)
            // terminate with Error::ReferenceCycle instead of overflowing the stack.
            already_seen.insert((xref_id, generation));
            let offset = offset as usize;
            let next_index = normal_offsets.partition_point(|&next| next <= offset);
            let next_object = normal_offsets.get(next_index).copied();
            let end = self.object_end(offset, next_object);
            let result = self.read_object_to(offset, end, None, already_seen, true);
            let (object_id, mut object) = match result {
                Ok(obj) => obj,
                Err(e) => {
                    if is_encrypted {
                        warn!("Skipping encrypted object at offset {}: {:?}", offset, e);
                        return Ok(None);
                    }
                    error!("Object load error at offset {}: {e:?}", offset);
                    return if self.strict { Err(e) } else { Ok(None) };
                }
            };
            // PAVE: in lenient mode, defer entries whose indirect object header disagrees
            // with their xref entry number until all matching entries are collected so
            // collisions and stray headers can be disambiguated from shifted xref tables.
            if !self.strict && object_id.0 != xref_id {
                return Ok(Some((xref_id, generation, object_id, object, false)));
            }
            if let Some(filter_func) = filter_func
                && filter_func(object_id, &mut object).is_none()
            {
                return Ok(None);
            }

            // PAVE: the content of an object stream is needed now.
            if object.as_stream().is_ok_and(|stream| is_obj_stm(object_id, stream)) {
                self.recover_stream_content(object_id, &mut object, &self.buffer[..end]);
            }
            if let Ok(stream) = object.as_stream() {
                if is_obj_stm(object_id, stream) && !is_encrypted {
                    let container_id = object_id.0;
                    let start_len = local_obj_streams.len();
                    let mut damaged = Vec::new();
                    if let Err(e) = ObjectStream::parse_into_with_limit(
                        stream,
                        self.max_decompressed_size,
                        custom_real,
                        |obj_num| {
                            compressed_obj_containers
                                .get(obj_num)
                                .is_none_or(|c| c == container_id)
                        },
                        local_obj_streams,
                        &mut damaged,
                    ) {
                        local_obj_streams.truncate(start_len);
                        error!("Object stream load error for {object_id:?}: {e:?}");
                        return if self.strict { Err(e) } else { Ok(None) };
                    }
                    self.note_damages(&damaged);
                    if let Some(filter_func) = filter_func {
                        let mut write = start_len;
                        for read in start_len..local_obj_streams.len() {
                            let (id, mut obj) = std::mem::replace(
                                &mut local_obj_streams[read],
                                ((0, 0), Object::Null),
                            );
                            if let Some(kept) = filter_func(id, &mut obj) {
                                local_obj_streams[write] = kept;
                                write += 1;
                            }
                        }
                        local_obj_streams.truncate(write);
                    }
                } else if stream.content.is_empty() {
                    local_zero_len.push(object_id);
                }
            }

            Ok(Some((xref_id, generation, object_id, object, true)))
        };

        let normal_entries: Vec<(u32, u32, u16)> = self
            .document
            .reference_table
            .entries
            .iter()
            .filter_map(|(&xref_id, entry)| match *entry {
                XrefEntry::Normal { offset, generation } => Some((xref_id, offset, generation)),
                _ => None,
            })
            .collect();

        // PAVE: parse indirect objects and object streams in parallel across worker threads on
        // native targets (without requiring the rayon feature) while preserving deterministic
        // entry merge order and propagating any thread-local real parser hook.
        let loaded: Vec<LoadedEntry> = {
            #[cfg(not(target_arch = "wasm32"))]
            let batch_size: usize = if compressed_count > 0 { 8 } else { 32 };
            #[cfg(not(target_arch = "wasm32"))]
            let threads = {
                let total_entries = normal_entries.len() + compressed_count;
                let min_normal = if compressed_count > 0 { 8 } else { 64 };
                if normal_entries.len() >= min_normal && total_entries >= 1_024 {
                    std::thread::available_parallelism()
                        .map_or(1, usize::from)
                        .min(16)
                        .min(normal_entries.len().div_ceil(batch_size).max(1))
                } else {
                    1
                }
            };
            #[cfg(target_arch = "wasm32")]
            let threads = 1usize;

            if threads >= 2 {
                #[cfg(not(target_arch = "wasm32"))]
                {
                    use std::sync::atomic::{AtomicUsize, Ordering};
                    let real_parser = crate::parser::real_parser();
                    let next_batch = AtomicUsize::new(0);
                    let total_batches = normal_entries.len().div_ceil(batch_size);
                    let worker_results: Vec<
                        Result<Vec<(usize, Vec<LoadedEntry>, Vec<(ObjectId, Object)>, Vec<ObjectId>)>>,
                    > = std::thread::scope(|scope| {
                        let handles: Vec<_> = (0..threads)
                            .map(|_| {
                                let load_one = &load_one;
                                let normal_entries = &normal_entries;
                                let next_batch = &next_batch;
                                let meter = meter.clone();
                                scope.spawn(move || {
                                    crate::parser::set_real_parser(real_parser);
                                    let _counting = limits::count_for(Some(meter));
                                    let mut seen = HashSet::new();
                                    let mut out = Vec::new();
                                    loop {
                                        let batch_idx = next_batch.fetch_add(1, Ordering::Relaxed);
                                        if batch_idx >= total_batches {
                                            break;
                                        }
                                        let start = batch_idx * batch_size;
                                        let end = (start + batch_size).min(normal_entries.len());
                                        let mut local_loaded = Vec::with_capacity(end - start);
                                        let mut local_os = Vec::new();
                                        let mut local_zl = Vec::new();
                                        for &(xref_id, offset, generation) in &normal_entries[start..end] {
                                            if let Some(item) = load_one(
                                                xref_id,
                                                offset,
                                                generation,
                                                real_parser,
                                                &mut seen,
                                                &mut local_os,
                                                &mut local_zl,
                                            )? {
                                                local_loaded.push(item);
                                            }
                                        }
                                        out.push((batch_idx, local_loaded, local_os, local_zl));
                                    }
                                    Ok(out)
                                })
                            })
                            .collect();
                        handles
                            .into_iter()
                            .map(|h| h.join().expect("object loader thread panicked"))
                            .collect()
                    });
                    let mut batches = Vec::with_capacity(total_batches);
                    for res in worker_results {
                        batches.extend(res?);
                    }
                    batches.sort_unstable_by_key(|(idx, _, _, _)| *idx);
                    let mut all_loaded = Vec::with_capacity(normal_entries.len());
                    for (_, l, os, zl) in batches {
                        all_loaded.extend(l);
                        object_streams.extend(os);
                        zero_length_streams.extend(zl);
                    }
                    all_loaded
                }
                #[cfg(target_arch = "wasm32")]
                unreachable!()
            } else {
                let real_parser = crate::parser::real_parser();
                let mut seen = HashSet::new();
                let mut all_loaded = Vec::with_capacity(normal_entries.len());
                for &(xref_id, offset, generation) in &normal_entries {
                    if let Some(item) = load_one(
                        xref_id,
                        offset,
                        generation,
                        real_parser,
                        &mut seen,
                        &mut object_streams,
                        &mut zero_length_streams,
                    )? {
                        all_loaded.push(item);
                    }
                }
                all_loaded
            }
        };

        let has_mismatched = loaded.iter().any(|(_, _, _, _, finalized)| !*finalized);
        if !has_mismatched {
            // PAVE: build `document.objects` via sorted bulk `BTreeMap::from_iter`, avoiding
            // O(N log N) random tree splits on compressed object streams while preserving exact
            // precedence (normal entries override compressed entries; last normal wins; first
            // compressed entry wins).
            if object_streams.is_empty() {
                if loaded.windows(2).all(|w| w[0].2 < w[1].2) {
                    self.document.objects = loaded
                        .into_iter()
                        .map(|(_, _, header_id, object, _)| (header_id, object))
                        .collect();
                } else {
                    let mut all: Vec<(ObjectId, u32, Object)> = loaded
                        .into_iter()
                        .enumerate()
                        .map(|(i, (_, _, header_id, object, _))| {
                            (header_id, u32::MAX - (i as u32), object)
                        })
                        .collect();
                    all.sort_unstable_by_key(|&(id, ord, _)| (id, ord));
                    all.dedup_by(|later, earlier| later.0 == earlier.0);
                    self.document.objects = all.into_iter().map(|(id, _, obj)| (id, obj)).collect();
                }
            } else {
                // Sort compact 16-byte index keys instead of moving 56-byte `Object`s, then move
                // each winning `Object` once into bulk-constructed `BTreeMap::from_iter`.
                let mut loaded_objs: Vec<Object> = Vec::with_capacity(loaded.len());
                let mut os_objs: Vec<Object> = Vec::with_capacity(object_streams.len());
                let mut keys: Vec<(ObjectId, u32, u32)> =
                    Vec::with_capacity(loaded.len() + object_streams.len());
                for (i, (_, _, header_id, object, _)) in loaded.into_iter().enumerate() {
                    loaded_objs.push(object);
                    // High bit 0 = normal entry; inverted order so last normal entry wins.
                    keys.push((header_id, u32::MAX - (i as u32), i as u32));
                }
                for (i, (id, entry)) in object_streams.into_iter().enumerate() {
                    os_objs.push(entry);
                    // High bit 1 = compressed entry; forward order so first compressed entry wins.
                    keys.push((id, i as u32, (i as u32) | 0x8000_0000));
                }
                keys.sort_unstable_by_key(|&(id, ord, tag)| (id, tag >> 31, ord));
                keys.dedup_by(|later, earlier| later.0 == earlier.0);
                self.document.objects = keys
                    .into_iter()
                    .map(|(id, _, tag)| {
                        let idx = (tag & 0x7fff_ffff) as usize;
                        let obj = if (tag & 0x8000_0000) == 0 {
                            std::mem::replace(&mut loaded_objs[idx], Object::Null)
                        } else {
                            std::mem::replace(&mut os_objs[idx], Object::Null)
                        };
                        (id, obj)
                    })
                    .collect();
            }
        } else {
            let mut objects = BTreeMap::new();
            let mut mismatched = Vec::new();
            for (xref_id, generation, header_id, object, finalized) in loaded {
                if finalized {
                    objects.insert(header_id, object);
                } else {
                    mismatched.push((xref_id, generation, header_id, object));
                }
            }

            let mut all_header_nums: HashSet<u32> = objects.keys().map(|&(n, _)| n).collect();
            for &(_, _, header_id, _) in &mismatched {
                all_header_nums.insert(header_id.0);
            }
            for (xref_id, generation, header_id, mut object) in mismatched {
                if !limits::kept() {
                    return Err(Error::LoadLimit);
                }
                let object_id = if objects.contains_key(&header_id)
                    || (!all_header_nums.contains(&xref_id)
                        && !self.document.reference_table.entries.contains_key(&header_id.0))
                {
                    (xref_id, generation)
                } else {
                    header_id
                };
                if let Some(filter_func) = filter_func
                    && filter_func(object_id, &mut object).is_none()
                {
                    continue;
                }
                if let Ok(stream) = object.as_stream() {
                    if is_obj_stm(object_id, stream) && !is_encrypted {
                        match ObjectStream::new_with_limit(stream, self.max_decompressed_size) {
                            Ok(obj_stream) => {
                                self.note_damages(&obj_stream.damaged);
                                let container_id = object_id.0;
                                if let Some(filter_func) = filter_func {
                                    let objs: BTreeMap<(u32, u16), Object> = obj_stream
                                        .objects
                                        .into_iter()
                                        .filter(|((obj_num, _), _)| {
                                            compressed_obj_containers
                                                .get(*obj_num)
                                                .is_none_or(|c| c == container_id)
                                        })
                                        .filter_map(|(id, mut obj)| filter_func(id, &mut obj))
                                        .collect();
                                    object_streams.extend(objs);
                                } else {
                                    object_streams.extend(obj_stream.objects.into_iter().filter(
                                        |((obj_num, _), _)| {
                                            compressed_obj_containers
                                                .get(*obj_num)
                                                .is_none_or(|c| c == container_id)
                                        },
                                    ));
                                }
                            }
                            Err(e) => {
                                error!("Object stream load error for {object_id:?}: {e:?}");
                                continue;
                            }
                        }
                    } else if stream.content.is_empty() {
                        zero_length_streams.push(object_id);
                    }
                }
                objects.entry(object_id).or_insert(object);
            }

            self.document.objects = objects;

            // Only add entries, but never replace entries
            for (id, entry) in object_streams {
                self.document.objects.entry(id).or_insert(entry);
            }
        }

        for object_id in zero_length_streams {
            if !limits::kept() {
                return Err(Error::LoadLimit);
            }
            // PAVE: without a usable `/Length`, the content ends at `endstream`.
            if self.read_stream_content(object_id).is_err()
                && let Some(mut object) = self.document.objects.remove(&object_id)
            {
                let start = object.as_stream().ok().and_then(|stream| stream.start_position);
                let next = start.map(|start| self.normal_offsets.partition_point(|&next| next <= start));
                let end = self.object_end(start.unwrap_or(0), next.and_then(|i| self.normal_offsets.get(i).copied()));
                self.recover_stream_content(object_id, &mut object, &self.buffer[..end]);
                self.document.objects.insert(object_id, object);
            }
        }

        limits::check()
    }

    fn damaged_mut(&self) -> MutexGuard<'_, BTreeMap<ObjectId, ObjectDamage>> {
        self.damaged.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// PAVE: an object was read only in part.
    pub(crate) fn note_damage(&self, id: ObjectId, damage: ObjectDamage) {
        self.damaged_mut().entry(id).or_insert(damage);
    }

    fn note_damages(&self, damaged: &[(ObjectId, ObjectDamage)]) {
        for &(id, damage) in damaged {
            self.note_damage(id, damage);
        }
    }

    /// PAVE: gives a stream whose `/Length` leads nowhere its content, in lenient mode. `buffer`
    /// ends where the object does.
    fn recover_stream_content(&self, id: ObjectId, object: &mut Object, buffer: &[u8]) {
        if let Object::Stream(stream) = object
            && !self.strict
            && stream.content.is_empty()
            && let Some(body) = stream.start_position.and_then(|start| buffer.get(start..))
        {
            let (data, _) = parser::damaged::stream_data(body, None);
            limits::read(data.len());
            stream.set_content(data.to_vec());
            self.note_damage(id, ObjectDamage::StreamLength);
        }
    }

    fn read_stream_content(&mut self, object_id: ObjectId) -> Result<()> {
        let length = self.get_stream_length(object_id)?;
        let stream = self
            .document
            .get_object_mut(object_id)
            .and_then(Object::as_stream_mut)?;
        let start = stream
            .start_position
            .ok_or_else(|| Error::InvalidStream("missing start position".to_string()))?;

        if length < 0 {
            return Err(Error::InvalidStream("negative stream length.".to_string()));
        }

        let length = usize::try_from(length).map_err(|e| Error::NumericCast(e.to_string()))?;
        let end = start + length;

        if end > self.buffer.len() {
            return Err(Error::InvalidStream("stream extends after document end.".to_string()));
        }

        limits::read(length);
        stream.set_content(self.buffer[start..end].to_vec());
        Ok(())
    }

    fn get_stream_length(&self, object_id: ObjectId) -> Result<i64> {
        let object = self.document.get_object(object_id)?;
        let stream = object.as_stream()?;
        stream
            .dict
            .get(b"Length")
            .and_then(|value| self.document.dereference(value))
            .and_then(|(_id, obj)| match obj.as_i64() {
                Ok(length) => Ok(length),
                // ISO 32000-1 s7.3.8.2 requires /Length to be an integer, but some producers
                // write it as a real ("42." instead of "42"). Accept one whose value is
                // integral and in range rather than dropping the stream's content.
                Err(err) => match obj.as_f32() {
                    Ok(value) if value.fract() == 0.0 && value >= -(2f32.powi(63)) && value < 2f32.powi(63) => {
                        Ok(value as i64)
                    }
                    _ => Err(err),
                },
            })
            .inspect_err(|_err| {
                error!(
                    "stream dictionary of '{} {} R' is missing the Length entry",
                    object_id.0, object_id.1
                );
            })
    }

    /// Get object offset by object ID.
    fn get_offset(&self, id: ObjectId) -> Result<u32> {
        let entry = self.document.reference_table.get(id.0).ok_or(Error::MissingXrefEntry)?;
        match *entry {
            XrefEntry::Normal { offset, generation } if generation == id.1 => Ok(offset),
            _ => Err(Error::MissingXrefEntry),
        }
    }

    /// Load a compressed object from an object stream (for lightweight metadata extraction)
    fn get_compressed_object(&self, id: ObjectId, already_seen: &mut HashSet<ObjectId>) -> Result<Object> {
        let entry = self.document.reference_table.get(id.0).ok_or(Error::MissingXrefEntry)?;

        let container_id = match entry {
            XrefEntry::Compressed { container, .. } => *container,
            _ => return Err(Error::MissingXrefEntry),
        };

        let container_id = (container_id, 0);
        let container_obj = self.get_object(container_id, already_seen)?;
        let container_stream = container_obj.as_stream()?;
        let object_stream = ObjectStream::new_with_limit(container_stream, self.max_decompressed_size)?;
        object_stream.objects.get(&id).cloned().ok_or(Error::MissingXrefEntry)
    }

    pub fn get_object(&self, id: ObjectId, already_seen: &mut HashSet<ObjectId>) -> Result<Object> {
        if already_seen.contains(&id) {
            warn!("reference cycle detected resolving object {} {}", id.0, id.1);
            return Err(Error::ReferenceCycle(id));
        }
        if already_seen.len() >= MAX_NESTING_DEPTH {
            warn!("object resolution depth limit exceeded resolving {} {}", id.0, id.1);
            return Err(Error::ReferenceLimit);
        }
        already_seen.insert(id);

        if let Some(entry) = self.document.reference_table.get(id.0)
            && matches!(entry, XrefEntry::Compressed { .. })
        {
            return self.get_compressed_object(id, already_seen);
        }

        let offset = self.get_offset(id)?;
        let (_, mut obj) = self.read_object(offset as usize, Some(id), already_seen)?;

        if let Some(ref state) = self.encryption_state {
            let encrypt_ref = self
                .document
                .trailer
                .get(b"Encrypt")
                .ok()
                .and_then(|o| o.as_reference().ok());
            if let Some(enc_ref) = encrypt_ref
                && id != enc_ref
            {
                encryption::decrypt_object(state, id, &mut obj).map_err(Error::Decryption)?;
            }
        }

        Ok(obj)
    }

    fn parse_encryption_dictionary(&mut self) -> Result<Vec<ObjectId>> {
        // PAVE: ISO 32000-1 §7.3.10 & §7.6.1 permit /Encrypt dictionary entries (such as /O or /U)
        // to be indirect references, and prohibit encrypting objects belonging to /Encrypt.
        // Pre-load the /Encrypt dictionary and any indirect objects it references before auth.
        let mut encrypt_ids: Vec<ObjectId> = Vec::new();
        let mut pending: Vec<ObjectId> = Vec::new();
        let collect_refs = |obj: &Object, queue: &mut Vec<ObjectId>| {
            let mut stack: Vec<&Object> = vec![obj];
            while let Some(cur) = stack.pop() {
                match cur {
                    Object::Reference(id) => queue.push(*id),
                    Object::Dictionary(d) => stack.extend(d.iter().map(|(_, v)| v)),
                    Object::Array(a) => stack.extend(a.iter()),
                    _ => {}
                }
            }
        };

        if let Ok(enc) = self.document.trailer.get(b"Encrypt") {
            let cloned = enc.clone();
            collect_refs(&cloned, &mut pending);
        }

        while let Some(id) = pending.pop() {
            if encrypt_ids.contains(&id) {
                continue;
            }
            encrypt_ids.push(id);
            let parsed = if self.raw_objects.is_empty() {
                let mut seen = HashSet::from([id]);
                self.get_offset(id)
                    .ok()
                    .and_then(|offset| self.read_object(offset as usize, Some(id), &mut seen).ok())
                    .map(|(_, obj)| obj)
            } else {
                self.raw_objects
                    .get(&id)
                    .and_then(|raw_bytes| self.parse_raw_object(raw_bytes).ok())
                    .map(|(_, obj)| obj)
            };
            if let Some(obj) = parsed {
                collect_refs(&obj, &mut pending);
                self.document.objects.insert(id, obj);
            }
        }

        Ok(encrypt_ids)
    }

    fn authenticate_and_setup_encryption(&mut self, require_password: bool) -> Result<Option<String>> {
        let without_password = self.document.authenticate_password("");
        // PAVE: only a wrong password asks for another one. Other errors say what is not supported.
        match &without_password {
            Ok(()) | Err(Error::Decryption(DecryptionError::IncorrectPassword)) => {}
            Err(Error::NotEncrypted) => return Err(DecryptionError::MissingEncryptDictionary.into()),
            Err(_) => return without_password.map(|()| None),
        }
        let password_to_use: Option<String> = if without_password.is_ok() {
            Some(String::new())
        } else if let Some(ref pwd) = self.password {
            if self.document.authenticate_password(pwd).is_ok() {
                Some(pwd.clone())
            } else if require_password {
                return Err(Error::InvalidPassword);
            } else {
                warn!("Invalid password provided for encrypted PDF");
                return Err(Error::InvalidPassword);
            }
        } else if require_password {
            return Err(Error::Unimplemented(
                "PDF is encrypted and requires a password. Use Document::load_metadata_with_password() instead.",
            ));
        } else {
            warn!("PDF is encrypted and requires a password");
            return Ok(None);
        };

        if let Some(ref password) = password_to_use {
            let state = EncryptionState::decode(&self.document, password)?;
            self.encryption_state = Some(state);
        }

        Ok(password_to_use)
    }

    fn setup_encryption_for_metadata(&mut self) -> Result<()> {
        self.parse_encryption_dictionary()?;
        self.authenticate_and_setup_encryption(true)?;
        Ok(())
    }

    /// The object at `offset` with its bytes up to the next of `object_ends`, the sorted offsets
    /// that follow each `endobj`.
    ///
    /// PAVE: the bytes are borrowed and the ends found once. Copying each object up to its
    /// `endobj` took quadratic memory in a file whose objects do not end.
    fn extract_raw_object(&self, offset: usize, object_ends: &[usize]) -> Result<(ObjectId, &'a [u8])> {
        if offset > self.buffer.len() {
            return Err(Error::InvalidOffset(offset));
        }

        // Find object header (e.g., "19 0 obj")
        let slice = &self.buffer[offset..];

        // Parse object ID
        let mut pos = 0;
        while pos < slice.len() && slice[pos].is_ascii_whitespace() {
            pos += 1;
        }

        // Get object number
        let num_start = pos;
        while pos < slice.len() && slice[pos].is_ascii_digit() {
            pos += 1;
        }
        let obj_num: u32 = std::str::from_utf8(&slice[num_start..pos])
            .ok()
            .and_then(|s| s.parse().ok())
            .ok_or(Error::Parse(ParseError::InvalidXref))?;

        // Skip whitespace
        while pos < slice.len() && slice[pos].is_ascii_whitespace() {
            pos += 1;
        }

        // Get generation number
        let gen_start = pos;
        while pos < slice.len() && slice[pos].is_ascii_digit() {
            pos += 1;
        }
        let obj_gen: u16 = std::str::from_utf8(&slice[gen_start..pos])
            .ok()
            .and_then(|s| s.parse().ok())
            .ok_or(Error::Parse(ParseError::InvalidXref))?;

        // Skip to "obj"
        while pos < slice.len() && slice[pos].is_ascii_whitespace() {
            pos += 1;
        }
        if pos + 3 > slice.len() || &slice[pos..pos + 3] != b"obj" {
            return Err(Error::Parse(ParseError::InvalidXref));
        }
        pos += 3;

        limits::read(pos);
        let next = object_ends.partition_point(|&end| end < offset + pos);
        let end = object_ends.get(next).copied().unwrap_or(self.buffer.len());
        let buffer: &'a [u8] = self.buffer;
        let raw_bytes = &buffer[offset..end];

        Ok(((obj_num, obj_gen), raw_bytes))
    }

    fn read_object(
        &self, offset: usize, expected_id: Option<ObjectId>, already_seen: &mut HashSet<ObjectId>,
    ) -> Result<(ObjectId, Object)> {
        let next_index = self.normal_offsets.partition_point(|&next| next <= offset);
        let end = self.object_end(offset, self.normal_offsets.get(next_index).copied());
        let recover = already_seen.len() <= 1;
        self.read_object_to(offset, end, expected_id, already_seen, recover)
    }

    fn object_end(&self, offset: usize, next_object: Option<usize>) -> usize {
        let xref_start = (self.document.xref_start > offset).then_some(self.document.xref_start);
        next_object
            .into_iter()
            .chain(xref_start)
            .min()
            .unwrap_or(self.buffer.len())
            .min(self.buffer.len())
    }

    fn read_object_to(
        &self, offset: usize, end: usize, expected_id: Option<ObjectId>, already_seen: &mut HashSet<ObjectId>,
        recover: bool,
    ) -> Result<(ObjectId, Object)> {
        if offset > end || end > self.buffer.len() {
            return Err(Error::InvalidOffset(offset));
        }

        // Objects are parsed against the full buffer so a wrong *neighbor*
        // xref offset cannot truncate a well-formed object; `end` only limits
        // how far malformed-stream length recovery may scan.
        parser::indirect_object(self.buffer, offset, expected_id, self, already_seen, Some(end), recover)
    }

    /// Parse the cross-reference section recorded at `offset`, first correcting
    /// the offset if it is slightly miswritten (lenient mode only).
    fn xref_and_trailer_at(&self, offset: usize) -> Result<(Xref, Dictionary)> {
        let offset = self.correct_xref_offset(offset);
        parser::xref_and_trailer(&self.buffer[offset..], self)
    }

    /// Resolve the cross-reference table/stream and trailer, including the
    /// `/Prev` chain, and record the resolved start offset on the document.
    fn resolve_xref_and_trailer(&mut self) -> Result<(Xref, Dictionary)> {
        let xref_start = Self::get_xref_start_with_strict(self.buffer, self.strict)?;
        if xref_start > self.buffer.len() {
            return Err(Error::Xref(XrefError::Start));
        }
        let xref_start = self.correct_xref_offset(xref_start);
        self.document.xref_start = xref_start;

        let (mut xref, mut trailer) = self.xref_and_trailer_at(xref_start)?;

        // PAVE: in a hybrid-reference file every section's trailer may name an xref
        // stream (/XRefStm) holding the objects its table leaves out (or lists as free);
        // merge it into its own section, before older sections (newer ones keep
        // priority). Upstream read only the newest trailer's /XRefStm, inside the /Prev
        // loop, so one behind a /Prev was lost.
        let merge_stream = |reader: &mut Self, section_xref: &mut Xref, section: &Dictionary| -> Result<()> {
            if let Some(start) = section.get(b"XRefStm").ok().and_then(|offset| offset.as_i64().ok()) {
                if start < 0 || start as usize > reader.buffer.len() {
                    return Err(Error::Xref(XrefError::StreamStart));
                }
                let (stream_xref, _) = reader.xref_and_trailer_at(start as usize)?;
                for (id, entry) in stream_xref.entries {
                    if matches!(section_xref.entries.get(&id), None | Some(XrefEntry::Free | XrefEntry::UnusableFree)) {
                        section_xref.entries.insert(id, entry);
                    }
                }
            }
            Ok(())
        };
        merge_stream(self, &mut xref, &trailer)?;
        trailer.remove(b"XRefStm");

        // Read previous Xrefs of linearized or incremental updated document.
        let mut already_seen = HashSet::new();
        let mut prev_xref_start = trailer.remove(b"Prev");
        // PAVE: some producers write the offset as a reference (`/Prev 1234 0 R`).
        let strict = self.strict;
        let number = |offset: Object| match offset {
            Object::Reference((offset, 0)) if !strict => Some(i64::from(offset)),
            offset => offset.as_i64().ok(),
        };
        while let Some(prev) = prev_xref_start.and_then(number) {
            if already_seen.contains(&prev) {
                break;
            }
            already_seen.insert(prev);
            limits::check()?;
            if prev < 0 || prev as usize > self.buffer.len() {
                return Err(Error::Xref(XrefError::PrevStart));
            }

            let (mut prev_xref, prev_trailer) = self.xref_and_trailer_at(prev as usize)?;
            merge_stream(self, &mut prev_xref, &prev_trailer)?;
            xref.merge(prev_xref);

            prev_xref_start = prev_trailer.get(b"Prev").cloned().ok();
        }
        let xref_entry_count = xref.max_id().checked_add(1).ok_or(ParseError::InvalidXref)?;
        if xref.size != xref_entry_count {
            warn!(
                "Size entry of trailer dictionary is {}, correct value is {}.",
                xref.size, xref_entry_count
            );
            xref.size = xref_entry_count;
        }

        Ok((xref, trailer))
    }

    /// Last-resort recovery: rebuild the cross-reference table by scanning the
    /// raw bytes for indirect-object headers and locating a trailer with a
    /// usable `/Root`. Returns `None` (caller keeps the original error) when
    /// strict mode forbids recovery or nothing usable was found.
    fn reconstruct_xref_and_trailer(&self) -> Option<(Xref, Dictionary)> {
        if self.strict {
            return None;
        }
        u32::try_from(self.buffer.len()).ok()?;

        let markers = Self::scan_object_markers(self.buffer);
        if markers.is_empty() {
            return None;
        }

        // PAVE: objects in object streams have no header of their own.
        let streams = self.objects_of_type(&markers, b"ObjStm");
        let mut streams = streams.iter().peekable();
        let mut xref = Xref::new(markers.len() as u32, XrefType::CrossReferenceTable);
        for &(offset, (number, generation)) in &markers {
            // Incremental updates append, so later revisions win.
            xref.insert(number, XrefEntry::Normal { offset, generation });
            if let Some((_, stream)) = streams.next_if(|(at, _)| *at == offset)
                && let Ok(stream) = stream.as_stream()
            {
                let inside = ObjectStream::object_numbers(stream, self.max_decompressed_size);
                for (index, inner) in inside.unwrap_or_default().into_iter().enumerate() {
                    if inner != number && inner <= MAX_RECONSTRUCTED_OBJECTS as u32 {
                        let (container, index) = (number, index as u16);
                        xref.insert(inner, XrefEntry::Compressed { container, index });
                    }
                }
            }
        }
        // Normalize like `resolve_xref_and_trailer`: size spans object numbers
        // up to the highest, not physical copies across incremental updates.
        xref.size = xref.max_id().saturating_add(1);

        let trailer = match self.find_latest_trailer(&xref) {
            Some((_, trailer)) => trailer,
            None => self.trailer_from_objects(&markers, &xref)?,
        };
        warn!(
            "reconstructed cross-reference table with {} objects by scanning for indirect objects",
            xref.entries.len()
        );
        Some((xref, trailer))
    }

    /// PAVE: the objects at `markers` whose `/Type` is `name`, with their offsets. Only objects in
    /// which the name occurs are parsed, and each only up to the next marker.
    fn objects_of_type(&self, markers: &[(u32, ObjectId)], name: &[u8]) -> Vec<(u32, Object)> {
        let pattern = [b"/", name].concat();
        let find = |bytes: &[u8], word: &[u8]| bytes.windows(word.len()).position(|window| window == word);
        // Knows no other objects: the table that would lead to them is the one being rebuilt.
        let mut part = Reader {
            buffer: self.buffer,
            document: Document::new(),
            encryption_state: None,
            raw_objects: BTreeMap::new(),
            password: None,
            strict: self.strict,
            max_decompressed_size: self.max_decompressed_size,
            normal_offsets: Vec::new(),
            damaged: Mutex::default(),
        };
        let mut found: Vec<(u32, Object)> = Vec::new();
        for (i, &(offset, id)) in markers.iter().enumerate() {
            let end = markers.get(i + 1).map_or(self.buffer.len(), |next| next.0 as usize);
            let bytes = &self.buffer[offset as usize..end];
            let dictionary = &bytes[..find(bytes, b"stream").unwrap_or(bytes.len())];
            if find(dictionary, &pattern).is_none() {
                continue;
            }
            part.buffer = &self.buffer[..end];
            let object = part.read_object_to(offset as usize, end, Some(id), &mut HashSet::from([id]), true);
            let Ok((_, mut object)) = object else { continue };
            if object.type_name().is_ok_and(|found| found == name) {
                // The `/Length` is in another object, so take everything up to `endstream`.
                if let Object::Stream(stream) = &mut object
                    && let Some(start) = stream.start_position
                    && stream.content.is_empty()
                    && let Some(length) = Self::search_substring(&part.buffer[start..], b"endstream", 0)
                {
                    stream.set_content(self.buffer[start..start + length].to_vec());
                }
                found.push((offset, object));
            }
        }
        found
    }

    /// PAVE: a trailer for a file without a usable one: the dictionary of the last cross-reference
    /// stream with a `/Root` that exists, or else the last catalog (ISO 32000-1, 7.5.5 and 7.5.8.2).
    fn trailer_from_objects(&self, markers: &[(u32, ObjectId)], xref: &Xref) -> Option<Dictionary> {
        let streams = self.objects_of_type(markers, b"XRef");
        let from_stream = streams.into_iter().rev().find_map(|(_, object)| {
            let mut dict = object.as_stream().ok()?.dict.clone();
            let root = dict.get(b"Root").and_then(Object::as_reference).ok()?;
            for key in [&b"Length"[..], b"W", b"Index", b"Filter", b"DecodeParms", b"Prev", b"Type"] {
                dict.remove(key);
            }
            xref.entries.contains_key(&root.0).then_some(dict)
        });
        from_stream.or_else(|| {
            // Without the encryption dictionary, strings and streams would be read as they are.
            if self.buffer.windows(8).any(|window| window == b"/Encrypt") {
                return None;
            }
            let last = |(offset, _): &(u32, Object)| {
                let marker = &markers[markers.partition_point(|m| m.0 < *offset)];
                let current = matches!(xref.get(marker.1.0), Some(XrefEntry::Normal { offset: at, .. }) if at == offset);
                current.then_some(marker.1)
            };
            let root = self.objects_of_type(markers, b"Catalog").iter().rev().find_map(last)?;
            Some(Dictionary::from_iter([("Root", Object::Reference(root))]))
        })
    }

    /// PAVE: in lenient mode, point cross-reference entries whose offset leads to no object header
    /// at the last header in the file with their number, as viewers do (ISO 32000-1, 7.5.4).
    /// Entries that lead to the header of another object are left to `load_objects_raw`.
    fn correct_object_offsets(&self, mut xref: Xref) -> Xref {
        if self.strict || u32::try_from(self.buffer.len()).is_err() {
            return xref;
        }
        let leads_to_header = |offset: usize| {
            // Then the document is not read, and there is no use in going on.
            if !limits::kept() {
                return true;
            }
            // An offset inside `12 0 obj` would read as `2 0 obj`.
            let inside_number = offset > 0
                && self.buffer.get(offset).is_some_and(u8::is_ascii_digit)
                && self.buffer[offset - 1].is_ascii_digit();
            !inside_number
                && self
                    .buffer
                    .get(offset..)
                    .is_some_and(|rest| parser::parse_indirect_header(rest).is_some())
        };
        let mut wrong: Vec<(&u32, &mut XrefEntry)> = xref
            .entries
            .iter_mut()
            .filter(|(_, entry)| matches!(**entry, XrefEntry::Normal { offset, .. } if !leads_to_header(offset as usize)))
            .collect();
        if wrong.is_empty() {
            return xref;
        }
        // Later revisions are appended, so the last header of a number wins.
        let found: HashMap<u32, (u32, u16)> = Self::scan_object_markers(self.buffer)
            .into_iter()
            .map(|(offset, (number, generation))| (number, (offset, generation)))
            .collect();
        let mut corrected = 0;
        for (number, entry) in &mut wrong {
            if let Some(&(offset, generation)) = found.get(number) {
                **entry = XrefEntry::Normal { offset, generation };
                corrected += 1;
            }
        }
        warn!(
            "{} cross-reference entries lead to no object; found {corrected} of the objects by their header",
            wrong.len()
        );
        xref
    }

    /// Collect `(offset, id)` of every indirect-object header in one pass.
    /// Only headers starting a line (optional leading blanks allowed) count,
    /// stream payloads are skipped wholesale, and object numbers beyond
    /// [`MAX_RECONSTRUCTED_OBJECTS`] are rejected so a forged header can
    /// neither shadow a genuine entry nor poison the reconstructed size.
    fn scan_object_markers(buffer: &[u8]) -> Vec<(u32, ObjectId)> {
        const STREAM_KEYWORD: &[u8] = b"stream";
        const END_STREAM_KEYWORD: &[u8] = b"endstream";

        let mut markers = Vec::new();
        let mut oversized_number_warned = false;
        let mut at_line_start = true;
        // PAVE: false once no `endstream` follows, so that it is not looked for again.
        let mut streams_end = true;
        // PAVE: up to here, no `/Length` was found.
        let mut looked_at = 0;
        let mut pos = 0;
        while pos < buffer.len() {
            // Skip raw stream data: an uncompressed payload may embed
            // convincing `N G obj` lines whose later offsets would otherwise
            // override the genuine entries for those object numbers.
            if buffer[pos..].starts_with(STREAM_KEYWORD)
                && !buffer[..pos].ends_with(b"end")
                // PAVE: the keyword follows a dictionary. Elsewhere it is a word, as in a comment.
                && buffer[..pos].trim_ascii_end().ends_with(b">>")
                && matches!(buffer.get(pos + STREAM_KEYWORD.len()), Some(b'\r' | b'\n'))
            {
                let after_keyword = pos + STREAM_KEYWORD.len();
                let end = streams_end
                    .then(|| {
                        buffer[after_keyword..]
                            .windows(END_STREAM_KEYWORD.len())
                            .position(|window| window == END_STREAM_KEYWORD)
                    })
                    .flatten();
                streams_end = end.is_some();
                if let Some(relative) = end {
                    pos = after_keyword + relative + END_STREAM_KEYWORD.len();
                    at_line_start = false;
                    continue;
                }
                // Damaged stream without terminator: fall back to the
                // dictionary's /Length hint so the payload cannot hide
                // line-start pseudo headers, while objects written after it
                // stay reachable.
                if let Some(resume) = Self::payload_end_by_length(buffer, looked_at, pos) {
                    pos = resume;
                    at_line_start = false;
                    continue;
                }
                // Unusable /Length too: nothing bounds the payload, so keep
                // scanning byte by byte rather than dropping what follows.
                looked_at = after_keyword;
            }
            // Anchor at line starts so pseudo headers buried after another
            // token (string literal, comment) are never mistaken for markers.
            if at_line_start
                && buffer[pos].is_ascii_digit()
                && let Some(id) = Self::parse_object_header(&buffer[pos..])
            {
                // A huge bogus number would inflate `size` (and thus
                // `max_id`) via `Xref::insert`; genuine numbering stays
                // within the same cap as the marker count.
                if id.0 > MAX_RECONSTRUCTED_OBJECTS as u32 {
                    if !oversized_number_warned {
                        warn!("ignoring object headers numbered above {MAX_RECONSTRUCTED_OBJECTS}");
                        oversized_number_warned = true;
                    }
                } else {
                    if markers.len() == MAX_RECONSTRUCTED_OBJECTS {
                        warn!(
                            "object marker scan stopped at the {MAX_RECONSTRUCTED_OBJECTS}-marker cap; reconstruction may be incomplete"
                        );
                        break;
                    }
                    markers.push((pos as u32, id));
                }
            }
            // PAVE: some files put the next object on the same line.
            if buffer[pos..].starts_with(b"endobj") {
                pos += b"endobj".len();
                at_line_start = true;
                continue;
            }
            match buffer[pos] {
                b'\r' | b'\n' => at_line_start = true,
                b' ' | b'\t' => {}
                _ => at_line_start = false,
            }
            pos += 1;
        }
        markers
    }

    /// Resume offset past a stream payload according to a *direct* `/Length`
    /// integer in the dictionary preceding the `stream` keyword at
    /// `stream_pos`. The search is scoped to the current object (after the
    /// nearest preceding `obj` keyword) so a missing `/Length` cannot latch
    /// onto a previous object's value. Returns `None` when the hint is
    /// absent, indirect, or points outside the buffer — damaged files tend
    /// to carry wrong `/Length` values, so it must stay a hint, never a hard
    /// boundary.
    fn payload_end_by_length(buffer: &[u8], from: usize, stream_pos: usize) -> Option<usize> {
        const LENGTH_KEY: &[u8] = b"/Length";
        const OBJ_KEYWORD: &[u8] = b"obj";
        const STREAM_KEYWORD_LEN: usize = b"stream".len();

        // PAVE: a stream dictionary is short, and an unlimited search would be repeated for every
        // `stream` keyword of a damaged file. For the same reason, look only after the last one.
        const MAX_DICT: usize = 4096;
        let buffer_start = stream_pos.saturating_sub(MAX_DICT).max(from);
        let head = &buffer[buffer_start..stream_pos];
        let obj_pos = head
            .windows(OBJ_KEYWORD.len())
            .rposition(|window| window == OBJ_KEYWORD)?;
        let dict_region = &head[obj_pos + OBJ_KEYWORD.len()..];
        // Nearest `/Length` in this object's dictionary; parsing it validates
        // that the match really is a key with an integer value.
        let key_pos = dict_region
            .windows(LENGTH_KEY.len())
            .rposition(|window| window == LENGTH_KEY)?;
        let rest = &dict_region[key_pos + LENGTH_KEY.len()..];
        let digits_start = rest.iter().position(u8::is_ascii_digit)?;
        let digits_len = rest[digits_start..]
            .iter()
            .take_while(|byte| byte.is_ascii_digit())
            .count();
        if digits_len > 10 {
            return None;
        }
        // An indirect reference (`/Length 5 0 R`) continues with another
        // number token; a direct integer ends at a name, `>>`, or the keyword.
        match rest[digits_start + digits_len..]
            .iter()
            .copied()
            .find(|byte| !byte.is_ascii_whitespace())
        {
            Some(b'/') | Some(b'>') => {}
            _ => return None,
        }
        let length: usize = std::str::from_utf8(&rest[digits_start..digits_start + digits_len])
            .ok()?
            .parse()
            .ok()?;
        // Spec: the EOL after the `stream` keyword counts as CRLF or LF.
        let eol_len = match (
            buffer.get(stream_pos + STREAM_KEYWORD_LEN),
            buffer.get(stream_pos + STREAM_KEYWORD_LEN + 1),
        ) {
            (Some(b'\r'), Some(b'\n')) => 2,
            _ => 1,
        };
        let end = (stream_pos + STREAM_KEYWORD_LEN + eol_len).checked_add(length)?;
        (buffer.len() >= end).then_some(end)
    }

    /// Parse an `N G obj` header; the byte after `obj` must end the token.
    fn parse_object_header(input: &[u8]) -> Option<ObjectId> {
        // deliberate: caps at u32/u16 width bound work on pathological padding.
        fn digits(input: &[u8], cap: usize) -> Option<(&[u8], &[u8])> {
            let n = input.iter().take_while(|b| b.is_ascii_digit()).count();
            (0 < n && n <= cap).then(|| input.split_at(n))
        }
        fn spaces(input: &[u8]) -> Option<&[u8]> {
            let n = input
                .iter()
                .take_while(|&&b| matches!(b, b' ' | b'\t' | b'\r' | b'\n'))
                .count();
            (n > 0).then(|| &input[n..])
        }

        let (number, rest) = digits(input, 10)?;
        let number: u32 = std::str::from_utf8(number).ok()?.parse().ok()?;
        let rest = spaces(rest)?;
        let (generation, rest) = digits(rest, 5)?;
        let generation: u16 = std::str::from_utf8(generation).ok()?.parse().ok()?;
        let rest = spaces(rest)?;
        let tail = rest.strip_prefix(b"obj")?;
        match tail.first() {
            None => {}
            Some(&byte) if !byte.is_ascii_alphanumeric() => {}
            _ => return None,
        }
        Some((number, generation))
    }

    /// Newest backwards-scanned `trailer` whose `/Root` references a scanned object.
    fn find_latest_trailer(&self, xref: &Xref) -> Option<(usize, Dictionary)> {
        let mut bound = self.buffer.len();
        for _ in 0..MAX_TRAILER_CANDIDATES {
            let Some(pos) = Reader::search_substring(&self.buffer[..bound], b"trailer", 0) else {
                break;
            };
            bound = pos;

            let after_keyword = &self.buffer[pos + b"trailer".len()..];
            let Some(dict_start) = after_keyword.iter().position(|byte| !byte.is_ascii_whitespace()) else {
                continue;
            };
            let Ok((_, dict)) = parser::dictionary(&after_keyword[dict_start..]) else {
                continue;
            };
            if dict
                .get(b"Root")
                .and_then(Object::as_reference)
                .is_ok_and(|root| xref.entries.contains_key(&root.0))
            {
                return Some((pos, dict));
            }
        }
        None
    }

    /// Some generators write `startxref` (or trailer `Prev`) values that are
    /// slightly off — most commonly the offset of the line *after* the `xref`
    /// keyword instead of the keyword itself. Such files are otherwise intact,
    /// and common readers (Acrobat, poppler, mupdf, pdf.js) recover from them.
    /// In lenient mode, if `offset` does not point at a cross-reference table
    /// or an indirect object (cross-reference stream), scan a small window
    /// around it for the `xref` keyword and use the nearest match instead.
    fn correct_xref_offset(&self, offset: usize) -> usize {
        const RECOVERY_WINDOW: usize = 64;

        if self.strict || offset >= self.buffer.len() {
            return offset;
        }
        let rest = &self.buffer[offset..];
        if rest.starts_with(b"xref") || Self::starts_indirect_object(rest) {
            return offset;
        }

        let window_start = offset.saturating_sub(RECOVERY_WINDOW);
        let window_end = cmp::min(self.buffer.len(), offset + RECOVERY_WINDOW);
        let mut corrected: Option<usize> = None;
        for pos in window_start..window_end.saturating_sub(4) {
            if !self.buffer[pos..].starts_with(b"xref") {
                continue;
            }
            // `startxref` contains `xref`; never match inside it.
            if pos >= 5 && &self.buffer[pos - 5..pos] == b"start" {
                continue;
            }
            if corrected.is_none_or(|best: usize| pos.abs_diff(offset) < best.abs_diff(offset)) {
                corrected = Some(pos);
            }
        }
        match corrected {
            Some(pos) => {
                warn!(
                    "Cross-reference offset {} does not point at an xref section; using nearby offset {} instead.",
                    offset, pos
                );
                pos
            }
            None => offset,
        }
    }

    /// Whether `input` begins with an indirect-object header (`N G obj`), the
    /// form a cross-reference stream starts with.
    fn starts_indirect_object(input: &[u8]) -> bool {
        Self::parse_object_header(input).is_some()
    }

    #[cfg(test)]
    fn get_xref_start(buffer: &[u8]) -> Result<usize> {
        Self::get_xref_start_with_strict(buffer, false)
    }

    fn get_xref_start_with_strict(buffer: &[u8], strict: bool) -> Result<usize> {
        let seek_pos = buffer.len() - cmp::min(buffer.len(), 512);
        // PAVE: a file padded past its last %%EOF (blanks, zeros) by more than the 512
        // bytes searched: the last %%EOF anywhere. Upstream rebuilt the cross-reference
        // table from object headers instead, which loses objects in object streams and
        // fails outright without a `trailer` keyword (cross-reference streams only).
        Self::get_xref_start_from(buffer, seek_pos, strict).or_else(|err| match seek_pos {
            0 => Err(err),
            _ => Self::get_xref_start_from(buffer, 0, strict),
        })
    }

    fn get_xref_start_from(buffer: &[u8], seek_pos: usize, strict: bool) -> Result<usize> {
        Self::search_substring(buffer, b"%%EOF", seek_pos)
            .filter(|&eof_pos| eof_pos > 25)
            .and_then(|eof_pos| Self::search_substring(&buffer[..eof_pos], b"startxref", eof_pos - 25))
            .ok_or(Error::Xref(XrefError::Start))
            .and_then(|xref_pos| {
                if xref_pos <= buffer.len() {
                    let parsed = parser::xref_start(&buffer[xref_pos..])
                        .or_else(|| (!strict).then(|| parser::xref_start_lenient(&buffer[xref_pos..])).flatten());
                    match parsed {
                        Some(startxref) if startxref >= 0 => Ok(startxref as usize),
                        _ => Err(Error::Xref(XrefError::Start)),
                    }
                } else {
                    Err(Error::Xref(XrefError::Start))
                }
            })
    }

    fn search_substring(buffer: &[u8], pattern: &[u8], start_pos: usize) -> Option<usize> {
        buffer
            .get(start_pos..)?
            .windows(pattern.len())
            .rposition(|window| window == pattern)
            .map(|pos| start_pos + pos)
    }
}

#[cfg(all(test, not(feature = "async")))]
#[test]
fn load_document() {
    let mut doc = Document::load("assets/example.pdf").unwrap();
    assert_eq!(doc.version, "1.5");

    // Create temporary folder to store file.
    let temp_dir = tempfile::tempdir().unwrap();
    let file_path = temp_dir.path().join("test_2_load.pdf");
    doc.save(file_path).unwrap();
}

#[cfg(all(test, feature = "async"))]
#[tokio::test]
async fn load_document() {
    let mut doc = Document::load("assets/example.pdf").await.unwrap();
    assert_eq!(doc.version, "1.5");

    // Create temporary folder to store file.
    let temp_dir = tempfile::tempdir().unwrap();
    let file_path = temp_dir.path().join("test_2_load.pdf");
    doc.save(file_path).unwrap();
}

#[test]
#[should_panic(expected = "Xref(Start)")]
fn load_short_document() {
    let _doc = Document::load_mem(b"%PDF-1.5\n%%EOF\n").unwrap();
}

#[test]
fn load_document_with_preceding_bytes() {
    let mut content = Vec::new();
    content.extend(b"garbage");
    // PAVE: the vendored copy has no assets: read at run time, so the other tests compile.
    let Ok(example) = std::fs::read("assets/example.pdf") else { return };
    content.extend(example);
    let doc = Document::load_mem(&content).unwrap();
    assert_eq!(doc.version, "1.5");
}

#[test]
fn load_many_shallow_brackets() {
    let content: String = std::iter::repeat_n("()", MAX_BRACKET * 10)
        .flat_map(|x| x.chars())
        .collect();
    const STREAM_CRUFT: usize = 33;
    let doc = format!(
        "%PDF-1.5
1 0 obj<</Type/Pages/Kids[5 0 R]/Count 1/Resources 3 0 R/MediaBox[0 0 595 842]>>endobj
2 0 obj<</Type/Font/Subtype/Type1/BaseFont/Courier>>endobj
3 0 obj<</Font<</F1 2 0 R>>>>endobj
5 0 obj<</Type/Page/Parent 1 0 R/Contents[4 0 R]>>endobj
6 0 obj<</Type/Catalog/Pages 1 0 R>>endobj
4 0 obj<</Length {}>>stream
BT
/F1 48 Tf
100 600 Td
({}) Tj
ET
endstream endobj\n",
        content.len() + STREAM_CRUFT,
        content
    );
    let doc = format!(
        "{}xref
0 7
0000000000 65535 f 
0000000009 00000 n 
0000000096 00000 n 
0000000155 00000 n 
0000000291 00000 n 
0000000191 00000 n 
0000000248 00000 n 
trailer
<</Root 6 0 R/Size 7>>
startxref
{}
%%EOF",
        doc,
        doc.len()
    );

    let _doc = Document::load_mem(doc.as_bytes()).unwrap();
}

#[test]
fn load_too_deep_brackets() {
    let content: Vec<u8> = std::iter::repeat_n(b'(', MAX_BRACKET + 1)
        .chain(std::iter::repeat_n(b')', MAX_BRACKET + 1))
        .collect();
    let content = String::from_utf8(content).unwrap();
    const STREAM_CRUFT: usize = 33;
    let doc = format!(
        "%PDF-1.5
1 0 obj<</Type/Pages/Kids[5 0 R]/Count 1/Resources 3 0 R/MediaBox[0 0 595 842]>>endobj
2 0 obj<</Type/Font/Subtype/Type1/BaseFont/Courier>>endobj
3 0 obj<</Font<</F1 2 0 R>>>>endobj
5 0 obj<</Type/Page/Parent 1 0 R/Contents[7 0 R 4 0 R]>>endobj
6 0 obj<</Type/Catalog/Pages 1 0 R>>endobj
7 0 obj<</Length 45>>stream
BT /F1 48 Tf 100 600 Td (Hello World!) Tj ET
endstream
endobj
4 0 obj<</Length {}>>stream
BT
/F1 48 Tf
100 600 Td
({}) Tj
ET
endstream endobj\n",
        content.len() + STREAM_CRUFT,
        content
    );
    let doc = format!(
        "{}xref
0 7
0000000000 65535 f 
0000000009 00000 n 
0000000096 00000 n 
0000000155 00000 n 
0000000387 00000 n 
0000000191 00000 n 
0000000254 00000 n 
0000000297 00000 n 
trailer
<</Root 6 0 R/Size 7>>
startxref
{}
%%EOF",
        doc,
        doc.len()
    );

    let doc = Document::load_mem(doc.as_bytes()).unwrap();
    let pages = doc.get_pages().keys().cloned().collect::<Vec<_>>();
    assert_eq!("Hello World!\n", doc.extract_text(&pages).unwrap());
}

#[cfg(all(test, not(feature = "async")))]
#[test]
fn search_substring_finds_last_occurrence() {
    assert_eq!(Reader::search_substring(b"hello world", b"xyz", 0), None);
    assert_eq!(Reader::search_substring(b"hello world", b"world", 0), Some(6));

    let buffer = b"%%EOF\ntest%%EOF\nend";
    assert_eq!(Reader::search_substring(buffer, b"%%EOF", 0), Some(10));
    assert_eq!(Reader::search_substring(buffer, b"%%EOF", 6), Some(10));
    assert_eq!(Reader::search_substring(buffer, b"%%EOF", 15), None);
    assert_eq!(Reader::search_substring(b"%%EOF", b"%%EOF", 0), Some(0));

    let buffer_with_many_percents = b"%%%PDF-1.3%%%comment%%%more%%EOF";
    assert_eq!(
        Reader::search_substring(buffer_with_many_percents, b"%%EOF", 0),
        Some(27)
    );
}

#[cfg(all(test, not(feature = "async")))]
#[test]
fn get_xref_start_ignores_startxref_past_eof() {
    // Simulate a PDF with two revisions where the second has a corrupted %%EOF.
    // The valid %%EOF is at a known position; a second startxref appears after it
    // but belongs to the corrupted revision. get_xref_start must pick the
    // startxref *before* the valid %%EOF.
    let mut buf = Vec::new();
    // Padding so the buffer is large enough
    buf.extend_from_slice(&[b' '; 200]);
    // First (correct) startxref + xref offset + valid %%EOF
    let xref_offset = 100usize;
    let startxref_block = format!("startxref\n{}\n%%EOF\n", xref_offset);
    let _startxref_pos = buf.len();
    buf.extend_from_slice(startxref_block.as_bytes());
    // Second (corrupted) revision: another startxref pointing elsewhere, with %%EO\0
    let bad_block = "startxref\n999\n%%EO\x00\n".to_string();
    buf.extend_from_slice(bad_block.as_bytes());

    let result = Reader::get_xref_start(&buf).unwrap();
    // Should find the xref_offset from the first startxref (before valid %%EOF)
    assert_eq!(result, xref_offset);
    // Verify it did NOT pick up 999 from the corrupted revision
    assert_ne!(result, 999);
}

#[cfg(all(test, not(feature = "async")))]
#[test]
fn recovers_from_miswritten_startxref_offset() {
    // Some generators write the offset of the line *after* the `xref` keyword
    // into `startxref` instead of the offset of the keyword itself. Lenient
    // loading must recover; strict loading must still reject the file.
    let header = "%PDF-1.5\n";
    let obj1 = "1 0 obj<</Type/Catalog/Pages 2 0 R>>endobj\n";
    let obj2 = "2 0 obj<</Type/Pages/Kids[]/Count 0>>endobj\n";
    let o1 = header.len();
    let o2 = o1 + obj1.len();
    let body = format!("{header}{obj1}{obj2}");
    let xref_pos = body.len();
    let doc = format!(
        "{body}xref
0 3
0000000000 65535 f 
{o1:010} 00000 n 
{o2:010} 00000 n 
trailer
<</Root 1 0 R/Size 3>>
startxref
{}
%%EOF",
        xref_pos + 4 // past the `xref` keyword, onto the line after it
    );

    let loaded = Document::load_mem(doc.as_bytes()).unwrap();
    assert!(loaded.trailer.get(b"Root").is_ok());
    assert_eq!(loaded.xref_start, xref_pos);

    let strict = Document::load_mem_with_options(
        doc.as_bytes(),
        LoadOptions {
            strict: true,
            ..Default::default()
        },
    );
    assert!(strict.is_err());
}

#[cfg(all(test, not(feature = "async")))]
#[test]
fn stream_length_written_as_real() {
    // ISO 32000-1 s7.3.8.2 requires /Length to be an integer, but some generators
    // emit "/Length 42." instead of "/Length 42". Such a stream must still resolve
    // to its content rather than silently loading as empty.
    let obj4 = "4 0 obj\n<< /Length 42. >>\nstream\nBT /F1 12 Tf 20 100 Td (Hello World) Tj ET\nendstream\nendobj\n";
    let header = "%PDF-1.7\n";
    let obj1 = "1 0 obj\n<< /Type /Catalog /Pages 2 0 R >>\nendobj\n";
    let obj2 = "2 0 obj\n<< /Type /Pages /Kids [3 0 R] /Count 1 >>\nendobj\n";
    let obj3 = "3 0 obj\n<< /Type /Page /Parent 2 0 R /MediaBox [0 0 200 200] /Contents 4 0 R >>\nendobj\n";
    let o1 = header.len();
    let o2 = o1 + obj1.len();
    let o3 = o2 + obj2.len();
    let o4 = o3 + obj3.len();
    let body = format!("{header}{obj1}{obj2}{obj3}{obj4}");
    let xref_pos = body.len();
    let doc = format!(
        "{body}xref
0 5
0000000000 65535 f 
{o1:010} 00000 n 
{o2:010} 00000 n 
{o3:010} 00000 n 
{o4:010} 00000 n 
trailer
<< /Size 5 /Root 1 0 R >>
startxref
{xref_pos}
%%EOF
"
    );

    let loaded = Document::load_mem(doc.as_bytes()).unwrap();
    let stream = loaded.get_object((4, 0)).unwrap().as_stream().unwrap();
    assert_eq!(stream.content, b"BT /F1 12 Tf 20 100 Td (Hello World) Tj ET");
}

#[cfg(all(test, not(feature = "async")))]
#[test]
fn object_marker_parsing_accepts_only_real_headers() {
    assert_eq!(Reader::parse_object_header(b"12 0 obj<<"), Some((12, 0)));
    assert_eq!(Reader::parse_object_header(b"007 0 obj\n"), Some((7, 0)));
    assert_eq!(Reader::parse_object_header(b"5 2 obj>>"), Some((5, 2)));
    assert_eq!(Reader::parse_object_header(b"12\t3\r\nobj["), Some((12, 3)));
    assert_eq!(Reader::parse_object_header(b"2 0 objects"), None);
    assert_eq!(Reader::parse_object_header(b"99 88 objx"), None);
    assert_eq!(Reader::parse_object_header(b"12345678901 0 obj"), None);
    assert_eq!(Reader::parse_object_header(b"1 70000 obj"), None);
    assert_eq!(Reader::parse_object_header(b"1 0obj"), None);
    assert_eq!(Reader::parse_object_header(b"1  obj"), None);
    assert_eq!(Reader::parse_object_header(b"x 0 obj"), None);
}

#[cfg(all(test, not(feature = "async")))]
#[test]
fn get_xref_start_past_padding() {
    // (A file padded past %%EOF by more than the 512 bytes searched first.)
    let mut buf = b"%PDF-1.7\n".to_vec();
    buf.extend_from_slice(&[b' '; 100]);
    buf.extend_from_slice(b"startxref\n42\n%%EOF\n");
    buf.extend_from_slice(&[b' '; 1100]);
    assert_eq!(Reader::get_xref_start(&buf).unwrap(), 42);
    // (No %%EOF at all still fails.)
    assert!(Reader::get_xref_start(&[b' '; 2000]).is_err());
}

#[cfg(all(test, not(feature = "async")))]
#[test]
fn shifted_xref_table_preserves_header_object_ids() {
    // Shifted xref subsection starting at 1 whose first entry is free 65535 f:
    // xref entry k+1 points to object k 0 obj. Lenient loading must preserve every
    // object's declared header ID so /Root 1 0 R and /Pages 2 0 R resolve cleanly.
    let header = "%PDF-1.7\n";
    let o1 = "1 0 obj\n<< /Type /Catalog /Pages 2 0 R >>\nendobj\n";
    let o2 = "2 0 obj\n<< /Type /Pages /Kids [3 0 R] /Count 1 >>\nendobj\n";
    let o3 = "3 0 obj\n<< /Type /Page /Parent 2 0 R /MediaBox [0 0 200 200] >>\nendobj\n";
    let p1 = header.len();
    let p2 = p1 + o1.len();
    let p3 = p2 + o2.len();
    let body = format!("{header}{o1}{o2}{o3}");
    let xref = body.len();
    let pdf = format!(
        "{body}xref\n1 4\n0000000000 65535 f \n{p1:010} 00000 n \n{p2:010} 00000 n \n{p3:010} 00000 n \ntrailer\n<< /Size 5 /Root 1 0 R >>\nstartxref\n{xref}\n%%EOF\n"
    );
    let doc = Document::load_mem(pdf.as_bytes()).expect("shifted xref loads");
    assert_eq!(doc.get_pages().len(), 1);
    assert!(doc.get_object((1, 0)).is_ok());
    assert!(doc.get_object((2, 0)).is_ok());
    assert!(doc.get_object((3, 0)).is_ok());
}

#[cfg(all(test, not(feature = "async")))]
#[test]
fn stray_misnumbered_header_uses_xref_id() {
    // Xref entry 4 points to a stream whose header mistakenly says "9 0 obj" (9 not in xref).
    // Lenient loading keys it under its xref entry (4, 0) so /Contents 4 0 R resolves.
    let header = "%PDF-1.7\n";
    let o1 = "1 0 obj\n<< /Type /Catalog /Pages 2 0 R >>\nendobj\n";
    let o2 = "2 0 obj\n<< /Type /Pages /Kids [3 0 R] /Count 1 >>\nendobj\n";
    let o3 = "3 0 obj\n<< /Type /Page /Parent 2 0 R /MediaBox [0 0 200 200] /Contents 4 0 R >>\nendobj\n";
    let o4 = "9 0 obj\n<< /Length 2 >>\nstream\nqQ\nendstream\nendobj\n";
    let p1 = header.len();
    let p2 = p1 + o1.len();
    let p3 = p2 + o2.len();
    let p4 = p3 + o3.len();
    let body = format!("{header}{o1}{o2}{o3}{o4}");
    let xref = body.len();
    let pdf = format!(
        "{body}xref\n0 5\n0000000000 65535 f \n{p1:010} 00000 n \n{p2:010} 00000 n \n{p3:010} 00000 n \n{p4:010} 00000 n \ntrailer\n<< /Size 5 /Root 1 0 R >>\nstartxref\n{xref}\n%%EOF\n"
    );
    let doc = Document::load_mem(pdf.as_bytes()).expect("stray header loads");
    assert!(doc.get_object((4, 0)).unwrap().as_stream().is_ok());
}

#[cfg(all(test, not(feature = "async")))]
#[test]
fn indirect_stream_filter_resolves_for_decompression() {
    use flate2::write::ZlibEncoder;
    use flate2::Compression;
    use std::io::Write;

    let plain = b"q 0 0 0 rg 10 10 20 20 re f Q";
    let mut enc = ZlibEncoder::new(Vec::new(), Compression::default());
    enc.write_all(plain).unwrap();
    let compressed = enc.finish().unwrap();

    let mut buf: Vec<u8> = Vec::new();
    buf.extend_from_slice(b"%PDF-1.7\n");
    let p1 = buf.len();
    buf.extend_from_slice(b"1 0 obj\n<< /Type /Catalog /Pages 2 0 R >>\nendobj\n");
    let p2 = buf.len();
    buf.extend_from_slice(b"2 0 obj\n<< /Type /Pages /Kids [3 0 R] /Count 1 >>\nendobj\n");
    let p3 = buf.len();
    buf.extend_from_slice(b"3 0 obj\n<< /Type /Page /Parent 2 0 R /MediaBox [0 0 200 200] /Contents 4 0 R >>\nendobj\n");
    let p4 = buf.len();
    buf.extend_from_slice(format!("4 0 obj\n<< /Filter 5 0 R /Length {} >>\nstream\n", compressed.len()).as_bytes());
    buf.extend_from_slice(&compressed);
    buf.extend_from_slice(b"\nendstream\nendobj\n");
    let p5 = buf.len();
    buf.extend_from_slice(b"5 0 obj\n[/FlateDecode]\nendobj\n");
    let xref = buf.len();
    buf.extend_from_slice(
        format!(
            "xref\n0 6\n0000000000 65535 f \n{p1:010} 00000 n \n{p2:010} 00000 n \n{p3:010} 00000 n \n{p4:010} 00000 n \n{p5:010} 00000 n \ntrailer\n<< /Size 6 /Root 1 0 R >>\nstartxref\n{xref}\n%%EOF\n"
        )
        .as_bytes(),
    );

    let doc = Document::load_mem(&buf).expect("indirect /Filter stream loads");
    let stream = doc.get_object((4, 0)).unwrap().as_stream().unwrap();
    assert_eq!(stream.decompressed_content().unwrap(), plain);
}

#[cfg(all(test, not(feature = "async")))]
#[test]
fn parallel_object_loading_matches_expected_objects() {
    // Build a valid PDF exceeding the 1,024-object parallel threshold (1,200 objects)
    // including an ObjStm container and normal indirect objects.
    let mut buf: Vec<u8> = Vec::new();
    buf.extend_from_slice(b"%PDF-1.7\n");
    let mut offsets: Vec<(u32, usize)> = Vec::new();
    offsets.push((1, buf.len()));
    buf.extend_from_slice(b"1 0 obj\n<< /Type /Catalog /Pages 2 0 R >>\nendobj\n");
    offsets.push((2, buf.len()));
    buf.extend_from_slice(b"2 0 obj\n<< /Type /Pages /Kids [3 0 R] /Count 1 >>\nendobj\n");
    offsets.push((3, buf.len()));
    buf.extend_from_slice(b"3 0 obj\n<< /Type /Page /Parent 2 0 R /MediaBox [0 0 200 200] >>\nendobj\n");
    let total: u32 = 1_205;
    for id in 4..total {
        offsets.push((id, buf.len()));
        buf.extend_from_slice(format!("{id} 0 obj\n<< /Index {id} /Label (obj-{id}) >>\nendobj\n").as_bytes());
    }
    // ObjStm holding compressed object 1206.
    offsets.push((total, buf.len()));
    let os_body = b"1206 0\n<< /Compressed true >>";
    buf.extend_from_slice(
        format!(
            "{total} 0 obj\n<< /Type /ObjStm /N 1 /First 7 /Length {} >>\nstream\n",
            os_body.len()
        )
        .as_bytes(),
    );
    buf.extend_from_slice(os_body);
    buf.extend_from_slice(b"\nendstream\nendobj\n");

    let xref = buf.len();
    buf.extend_from_slice(format!("xref\n0 {}\n0000000000 65535 f \n", total + 1).as_bytes());
    for &(_, off) in &offsets {
        buf.extend_from_slice(format!("{off:010} 00000 n \n").as_bytes());
    }
    buf.extend_from_slice(
        format!(
            "trailer\n<< /Size {} /Root 1 0 R >>\nstartxref\n{xref}\n%%EOF\n",
            total + 1
        )
        .as_bytes(),
    );

    let doc = Document::load_mem(&buf).expect("parallel >1024-object PDF loads");
    assert_eq!(doc.get_dictionary((4, 0)).unwrap().get(b"Index").unwrap().as_i64().unwrap(), 4);
    assert_eq!(
        doc.get_dictionary((1_204, 0)).unwrap().get(b"Index").unwrap().as_i64().unwrap(),
        1_204
    );
    assert_eq!(
        doc.get_dictionary((1_206, 0)).unwrap().get(b"Compressed").unwrap().as_bool().unwrap(),
        true
    );
}

#[cfg(all(test, not(feature = "async")))]
#[test]
fn startxref_separated_by_space_loads_leniently_and_fails_strictly() {
    let header = "%PDF-1.7\n";
    let o1 = "1 0 obj\n<< /Type /Catalog /Pages 2 0 R >>\nendobj\n";
    let o2 = "2 0 obj\n<< /Type /Pages /Kids [3 0 R] /Count 1 >>\nendobj\n";
    let o3 = "3 0 obj\n<< /Type /Page /Parent 2 0 R /MediaBox [0 0 200 200] >>\nendobj\n";
    let p1 = header.len();
    let p2 = p1 + o1.len();
    let p3 = p2 + o2.len();
    let body = format!("{header}{o1}{o2}{o3}");
    let xref = body.len();
    let pdf = format!(
        "{body}xref\n0 4\n0000000000 65535 f \n{p1:010} 00000 n \n{p2:010} 00000 n \n{p3:010} 00000 n \ntrailer\n<< /Size 4 /Root 1 0 R >>\nstartxref {xref}\n%%EOF\n"
    );
    let loaded = Document::load_mem(pdf.as_bytes()).expect("lenient load accepts startxref space");
    assert_eq!(loaded.get_pages().len(), 1);
    let strict = Document::load_mem_with_options(
        pdf.as_bytes(),
        LoadOptions {
            strict: true,
            ..Default::default()
        },
    );
    assert!(strict.is_err());
}

#[cfg(all(test, not(feature = "async")))]
#[test]
fn objstm_self_referential_length_terminates_without_stack_overflow() {
    // ISO 32000-1 §7.5.7 forbids storing an ObjStm's /Length inside an object stream.
    // Object 5 (ObjStm) references /Length 4 0 R, while object 4 is compressed inside
    // object 5 itself. Loading must break the cycle cleanly rather than overflowing the stack.
    let mut buf: Vec<u8> = Vec::new();
    buf.extend_from_slice(b"%PDF-1.5\n");
    let p1 = buf.len();
    buf.extend_from_slice(b"1 0 obj\n<< /Type /Catalog /Pages 2 0 R >>\nendobj\n");
    let p2 = buf.len();
    buf.extend_from_slice(b"2 0 obj\n<< /Type /Pages /Kids [3 0 R] /Count 1 >>\nendobj\n");
    let p3 = buf.len();
    buf.extend_from_slice(b"3 0 obj\n<< /Type /Page /Parent 2 0 R /MediaBox [0 0 200 100] >>\nendobj\n");
    let p5 = buf.len();
    buf.extend_from_slice(
        b"5 0 obj\n<< /Type /ObjStm /N 1 /First 4 /Length 4 0 R >>\nstream\n4 0 12\nendstream\nendobj\n",
    );
    let p6 = buf.len();
    let mut xref_data: Vec<u8> = Vec::new();
    let mut push_entry = |t: u8, f2: u16, f3: u8| {
        xref_data.push(t);
        xref_data.extend_from_slice(&f2.to_be_bytes());
        xref_data.push(f3);
    };
    push_entry(0, 0, 255); // 0: free
    push_entry(1, p1 as u16, 0); // 1: Catalog
    push_entry(1, p2 as u16, 0); // 2: Pages
    push_entry(1, p3 as u16, 0); // 3: Page
    push_entry(2, 5, 0); // 4: compressed inside ObjStm 5
    push_entry(1, p5 as u16, 0); // 5: ObjStm whose /Length points to 4 0 R
    push_entry(1, p6 as u16, 0); // 6: XRef
    buf.extend_from_slice(
        format!(
            "6 0 obj\n<< /Type /XRef /Size 7 /W [1 2 1] /Root 1 0 R /Length {} >>\nstream\n",
            xref_data.len()
        )
        .as_bytes(),
    );
    buf.extend_from_slice(&xref_data);
    buf.extend_from_slice(format!("\nendstream\nendobj\nstartxref\n{p6}\n%%EOF\n").as_bytes());

    // PAVE: the stream is read up to `endstream`, so the length is found after all.
    let lenient = Document::load_mem(&buf).expect("lenient load reads a cyclic ObjStm without crashing");
    assert_eq!(lenient.get_pages().len(), 1);
    assert_eq!(lenient.get_object((4, 0)).unwrap(), &Object::Integer(12));
    assert_eq!(lenient.damaged_objects, BTreeMap::from([((5, 0), ObjectDamage::StreamLength)]));
}

#[cfg(all(test, not(feature = "async")))]
#[test]
fn lenient_compressed_container_without_objstm_type_loads() {
    // Object 1 is referenced as a Type 2 compressed-object container in the xref stream
    // and carries /N and /First, but declares a non-standard /Type entry.
    let obj2 = "<< /Type /Catalog /Pages 3 0 R >>\n";
    let obj3 = "<< /Type /Pages /Kids [4 0 R] /Count 1 >>\n";
    let obj4 = "<< /Type /Page /Parent 3 0 R /MediaBox [0 0 200 100] >>\n";
    let off2 = 0usize;
    let off3 = obj2.len();
    let off4 = off3 + obj3.len();
    let header_tbl = format!("2 {off2} 3 {off3} 4 {off4} ");
    let first = header_tbl.len();
    let body = format!("{header_tbl}{obj2}{obj3}{obj4}");

    let mut buf: Vec<u8> = Vec::new();
    buf.extend_from_slice(b"%PDF-1.5\n");
    let p1 = buf.len();
    buf.extend_from_slice(
        format!(
            "1 0 obj\n<< /Type /CustomStream /N 3 /First {first} /Length {} >>\nstream\n{body}endstream\nendobj\n",
            body.len()
        )
        .as_bytes(),
    );
    let p5 = buf.len();
    let mut xref_data: Vec<u8> = Vec::new();
    let mut push_entry = |t: u8, f2: u16, f3: u8| {
        xref_data.push(t);
        xref_data.extend_from_slice(&f2.to_be_bytes());
        xref_data.push(f3);
    };
    push_entry(0, 0, 255); // 0: free
    push_entry(1, p1 as u16, 0); // 1: container stream
    push_entry(2, 1, 0); // 2: Catalog in 1
    push_entry(2, 1, 1); // 3: Pages in 1
    push_entry(2, 1, 2); // 4: Page in 1
    push_entry(1, p5 as u16, 0); // 5: XRef
    buf.extend_from_slice(
        format!(
            "5 0 obj\n<< /Type /XRef /Size 6 /W [1 2 1] /Root 2 0 R /Length {} >>\nstream\n",
            xref_data.len()
        )
        .as_bytes(),
    );
    buf.extend_from_slice(&xref_data);
    buf.extend_from_slice(format!("\nendstream\nendobj\nstartxref\n{p5}\n%%EOF\n").as_bytes());

    let lenient = Document::load_mem(&buf).expect("lenient load unpacks Type 2 xref container");
    assert_eq!(lenient.get_pages().len(), 1);
    let strict = Document::load_mem_with_options(
        &buf,
        LoadOptions {
            strict: true,
            ..Default::default()
        },
    )
    .expect("strict load succeeds without unpacking non-ObjStm");
    assert!(strict.get_object((2, 0)).is_err());
}

#[cfg(all(test, not(feature = "async")))]
#[test]
fn shifted_object_offsets_trigger_xref_reconstruction_in_lenient_mode() {
    let mut buf = Vec::new();
    buf.extend_from_slice(b"%PDF-1.4\n");
    let p1 = buf.len();
    buf.extend_from_slice(b"1 0 obj\n<< /Type /Catalog /Pages 2 0 R >>\nendobj\n");
    let p2 = buf.len();
    buf.extend_from_slice(b"2 0 obj\n<< /Type /Pages /Kids [3 0 R] /Count 1 >>\nendobj\n");
    let p3 = buf.len();
    buf.extend_from_slice(b"3 0 obj\n<< /Type /Page /Parent 2 0 R /MediaBox [0 0 200 100] >>\nendobj\n");
    let xref_pos = buf.len();
    // Write a syntactically valid xref at the right startxref offset, but shift every
    // object entry offset forward by +22 bytes so `/Root` misses at its declared offset.
    let s1 = p1 + 22;
    let s2 = p2 + 22;
    let s3 = p3 + 22;
    buf.extend_from_slice(
        format!(
            "xref\n0 4\n0000000000 65535 f \n{s1:010} 00000 n \n{s2:010} 00000 n \n{s3:010} 00000 n \ntrailer\n<< /Size 4 /Root 1 0 R >>\nstartxref\n{xref_pos}\n%%EOF\n"
        )
        .as_bytes(),
    );

    let lenient = Document::load_mem(&buf).expect("lenient load reconstructs shifted xref");
    assert!(lenient.catalog().is_ok());
    assert_eq!(lenient.get_pages().len(), 1);

    let strict = Document::load_mem_with_options(
        &buf,
        LoadOptions {
            strict: true,
            ..Default::default()
        },
    );
    assert!(strict.is_err());
}

#[cfg(all(test, not(feature = "async")))]
fn pdf_with_offsets(objects: &[&str], shift: impl Fn(usize) -> usize, trailer: &str) -> Vec<u8> {
    let mut body = String::from("%PDF-1.7\n");
    let mut table = String::from("0000000000 65535 f \n");
    for (i, object) in objects.iter().enumerate() {
        let offset = body.len() + shift(i + 1);
        table.push_str(&format!("{offset:010} 00000 n \n"));
        body.push_str(&format!("{} 0 obj\n{object}\nendobj\n", i + 1));
    }
    let (size, start) = (objects.len() + 1, body.len());
    format!("{body}xref\n0 {size}\n{table}trailer\n<< /Size {size} /Root 1 0 R {trailer} >>\nstartxref\n{start}\n%%EOF\n")
        .into_bytes()
}

#[cfg(all(test, not(feature = "async")))]
#[test]
fn objects_at_wrong_offsets_are_found_by_their_header() {
    let mut objects = vec![
        "<< /Type /Catalog /Pages 2 0 R >>",
        "<< /Type /Pages /Kids [3 0 R] /Count 1 >>",
        "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 200 100] /Resources 12 0 R >>",
    ];
    objects.resize(11, "null");
    objects.push("<< /Marker /Twelve >>");
    // Two bytes late: past the number. One byte late: in the middle of it, which reads as `2 0 obj`.
    for late in [1, 2, 5, 30] {
        let pdf = pdf_with_offsets(&objects, |n| if n == 12 { late } else { 0 }, "");
        let doc = Document::load_mem(&pdf).expect("loads");
        let found = doc.get_object((12, 0)).and_then(Object::as_dict);
        assert!(found.is_ok_and(|d| d.has(b"Marker")), "{late} bytes late");
        assert!(doc.get_object((2, 0)).unwrap().as_dict().unwrap().has(b"Kids"));
        assert_eq!(doc.get_pages().len(), 1);
    }
}

/// A damaged file must not cost more than time proportional to its size.
#[cfg(all(test, not(feature = "async")))]
#[test]
fn scanning_for_objects_takes_linear_time() {
    let began = std::time::Instant::now();
    let mut pdf = b"%PDF-1.7\n1 0 obj\n<< /Type /Catalog /Pages 2 0 R >>\nendobj\n".to_vec();
    pdf.extend(b">>stream\n".repeat(100_000));
    pdf.extend(b"trailer\n<< /Root 1 0 R >>\n%%EOF\n");
    let _ = Document::load_mem(&pdf);

    // 60,000 encrypted objects that only end with the last one.
    let mut body = String::from("%PDF-1.7\n1 0 obj\n<< /Type /Catalog >>\nendobj\n");
    let mut table = String::from("0000000000 65535 f \n0000000009 00000 n \n");
    for n in 2..60_000 {
        table.push_str(&format!("{:010} 00000 n \n", body.len()));
        body.push_str(&format!("{n} 0 obj <</A 1>>\n"));
    }
    body.push_str("endobj\n");
    let start = body.len();
    let pdf = format!("{body}xref\n0 60000\n{table}trailer\n<< /Size 60000 /Root 1 0 R /Encrypt << /Filter /Standard >> >>\nstartxref\n{start}\n%%EOF\n");
    let _ = Document::load_mem(pdf.as_bytes());
    assert!(began.elapsed().as_secs() < 20, "{:?}", began.elapsed());
}

#[cfg(all(test, not(feature = "async")))]
mod recovery_tests {
    use super::*;

    const CATALOG: &str = "<< /Type /Catalog /Pages 2 0 R >>";
    const PAGES: &str = "<< /Type /Pages /Kids [3 0 R] /Count 1 >>";
    const PAGE: &str = "<< /Type /Page /Parent 2 0 R >>";

    fn pages(pdf: &[u8]) -> usize {
        Document::load_mem(pdf).map_or(0, |doc| doc.get_pages().len())
    }

    #[test]
    fn a_table_without_the_pages_is_rebuilt() {
        // The entry of the page tree leads to a wrong object, which has a valid header.
        let pdf = pdf_with_offsets(&[CATALOG, PAGES, PAGE, "<< /Kids [] >>"], |_| 0, "");
        let at = |n: usize| pdf.windows(7).position(|w| w == format!("{n} 0 obj").as_bytes()).unwrap();
        let text = String::from_utf8(pdf.clone()).unwrap();
        let wrong = text.replace(&format!("{:010} 00000 n", at(2)), &format!("{:010} 00000 n", at(4)));
        assert_ne!(text, wrong);
        assert_eq!(pages(wrong.as_bytes()), 1);

        // One of two pages is not in the table.
        let two = "<< /Type /Pages /Kids [3 0 R 4 0 R] /Count 2 >>";
        let pdf = pdf_with_offsets(&[CATALOG, two, PAGE, PAGE], |_| 0, "");
        let text = String::from_utf8(pdf).unwrap();
        let start = text.rfind("xref\n0 5").unwrap();
        let short = text[..start].to_string() + &text[start..].replacen("0 5", "0 4", 1).replacen(" 00000 n \ntrailer", " 00000 f \ntrailer", 1);
        assert_eq!(pages(short.as_bytes()), 2);

        // Nothing better is found for a document that has no pages.
        let empty = "<< /Type /Pages /Kids [] /Count 0 >>";
        let doc = Document::load_mem(&pdf_with_offsets(&[CATALOG, empty], |_| 0, "/Info 1 0 R")).unwrap();
        assert!(doc.trailer.has(b"Info") && doc.xref_start > 0);
        assert_eq!(doc.objects.len(), 2);
    }

    #[test]
    fn a_damaged_object_is_read_in_part() {
        let load = |objects: &[&str]| Document::load_mem(&pdf_with_offsets(objects, |_| 0, "")).unwrap();
        let content = |doc: &Document, number: u32| doc.get_object((number, 0)).unwrap().as_stream().unwrap().content.clone();
        let stream = |dict: &str, rest: &str| format!("<< {dict} >>\nstream{rest}");

        let page = "<< /Type /Page /Annots [1 ## (a)] /Parent 2 0 R) /Contents 4 0 R";
        let doc = load(&[CATALOG, PAGES, page, "<< /Fine [1 2] >>"]);
        assert_eq!(doc.get_pages().len(), 1);
        assert!(doc.get_dictionary((3, 0)).unwrap().has(b"Contents"));
        assert_eq!(doc.damaged_objects, BTreeMap::from([((3, 0), ObjectDamage::Word)]));

        use ObjectDamage::{StreamEnd, StreamLength, StreamStart};
        for (object, damage) in [
            (stream("/Length 5", "\nBT ET\nendstream"), None),
            (stream("/Length 5", " BT ET\nendstream"), Some(StreamStart)),
            (stream("/Length 5", "\nBT ET"), Some(StreamEnd)),
            (stream("/Length 5", "\nBT ET\nendstrem"), Some(StreamEnd)),
            (stream("/Length 5 0 R", "\nBT ET"), Some(StreamEnd)),
            (stream("/Length 99 0 R", "\nBT ET\nendstream"), Some(StreamLength)),
            (stream("", "\nBT ET\nendstream"), Some(StreamLength)),
            (stream("", "\nBT ET"), Some(StreamLength)),
        ] {
            let doc = load(&[CATALOG, PAGES, PAGE, &object, "5"]);
            assert_eq!(content(&doc, 4).trim_ascii(), b"BT ET", "{object}");
            assert_eq!(doc.damaged_objects.get(&(4, 0)), damage.as_ref(), "{object}");
        }

        // In an object stream, one object does not take the next with it.
        let index = "3 0 5 34 6 40 ";
        let data = format!("{index}{:34}{:6}{:6}", PAGE, "[1 2", "[3 4]");
        let object = stream(&format!("/Type /ObjStm /N 3 /First {}", index.len()), &format!("\n{data}\nendstream"));
        let mut pdf = format!("%PDF-1.7\n1 0 obj\n{CATALOG}\nendobj\n2 0 obj\n{PAGES}\nendobj\n4 0 obj\n{object}\nendobj\n");
        pdf += "trailer\n<< /Size 7 /Root 1 0 R >>\n";
        let doc = Document::load_mem(pdf.as_bytes()).unwrap();
        assert_eq!(doc.get_pages().len(), 1);
        assert_eq!(doc.get_object((5, 0)).unwrap(), &Object::from(vec![1.into(), 2.into()]));
        assert_eq!(doc.get_object((6, 0)).unwrap(), &Object::from(vec![3.into(), 4.into()]));
        let expected = [((4, 0), StreamLength), ((5, 0), ObjectDamage::Unclosed)];
        assert_eq!(doc.damaged_objects, BTreeMap::from(expected));

        // The length of each object stream is in the next one, and is wrong. If each were read
        // twice, the time would double with every stream.
        let mut pdf = format!("%PDF-1.7\n1 0 obj\n{CATALOG}\nendobj\n2 0 obj\n{PAGES}\nendobj\n3 0 obj\n{PAGE}\nendobj\n");
        for number in (10..90).step_by(2) {
            let (inner, length) = (number + 1, if number < 88 { format!("{} 0 R", number + 3) } else { "1".into() });
            let dict = format!("/Type /ObjStm /N 1 /First 5 /Length {length}");
            pdf += &format!("{number} 0 obj\n{}\nendobj\n", stream(&dict, &format!("\n{inner} 0 1\nendstream x")));
        }
        pdf += "trailer\n<< /Size 91 /Root 1 0 R >>\n";
        let doc = Document::load_mem(pdf.as_bytes()).unwrap();
        assert_eq!((doc.objects.len(), doc.damaged_objects.len()), (83, 40));

        // Strict mode refuses the file, as before.
        let pdf = pdf_with_offsets(&[CATALOG, PAGES, page], |_| 0, "");
        assert!(Document::load_mem_with_options(&pdf, LoadOptions { strict: true, ..Default::default() }).is_err());
    }

    #[test]
    fn an_older_table_is_found_through_a_reference() {
        let mut pdf = pdf_with_offsets(&[CATALOG, PAGES, PAGE, "<< /Marker 1 >>"], |_| 0, "");
        let old = pdf.windows(5).rposition(|w| w == b"\nxref").unwrap() + 1;
        let (page, new) = (pdf.len(), pdf.len() + b"3 0 obj\n".len() + PAGE.len() + b"\nendobj\n".len());
        pdf.extend(format!("3 0 obj\n{PAGE}\nendobj\nxref\n3 1\n{page:010} 00000 n \ntrailer\n<< /Size 5 /Root 1 0 R /Prev {old} 0 R >>\nstartxref\n{new}\n%%EOF\n").bytes());
        let doc = Document::load_mem(&pdf).unwrap();
        assert!(doc.has_object((4, 0)) && doc.xref_start == new);
    }

    #[test]
    fn a_file_without_a_trailer_is_read_from_its_catalog() {
        let body = format!("%PDF-1.7\n1 0 obj\n{CATALOG}\nendobj 2 0 obj\n{PAGES}\nendobj\n3 0 obj\n{PAGE}\nendobj\n");
        assert_eq!(pages(body.as_bytes()), 1);
        assert_eq!(pages(format!("{body}trailer\n<< /Size 4 >>\n").as_bytes()), 1);
        // The strings of an encrypted file would not be decrypted.
        assert!(Document::load_mem(format!("{body}trailer\n<< /Encrypt 9 0 R >>\n").as_bytes()).is_err());
    }

    #[test]
    fn objects_in_object_streams_are_found_without_a_table() {
        let inner = [(1, CATALOG), (2, PAGES), (3, PAGE)];
        let (mut index, mut data) = (String::new(), String::new());
        for (number, object) in inner {
            index += &format!("{number} {} ", data.len());
            data += &format!("{object} ");
        }
        let (first, length) = (index.len(), index.len() + data.len());
        // The length is in an object after the stream, as producers that write in one pass do it.
        let stream = format!(
            "4 0 obj\n<< /Type /ObjStm /N 3 /First {first} /Length 5 0 R >>\nstream\n{index}{data}\nendstream\nendobj\n5 0 obj\n{length}\nendobj\n"
        );
        let trailer = "6 0 obj\n<< /Type /XRef /Size 7 /W [1 2 1] /Root 1 0 R /Marker 1 /Length 0 >>\nstream\n\nendstream\nendobj\n";
        let comment = "% The word at the end is no keyword: stream\n";
        let doc = Document::load_mem(format!("%PDF-1.7\n{comment}{stream}{trailer}").as_bytes()).unwrap();
        assert_eq!(doc.get_pages().len(), 1);
        assert!(doc.trailer.has(b"Marker") && !doc.trailer.has(b"W"));

        // A later revision outside the stream wins, an earlier one does not.
        let page = |mark: &str| format!("3 0 obj\n<< /Type /Page /{mark} 1 >>\nendobj\n");
        let (old, new) = (page("Old"), page("New"));
        for (pdf, mark) in [
            (format!("%PDF-1.7\n{old}{stream}{trailer}"), &b"Parent"[..]),
            (format!("%PDF-1.7\n{stream}{new}{trailer}"), b"New"),
        ] {
            let doc = Document::load_mem(pdf.as_bytes()).unwrap();
            assert!(doc.get_dictionary((3, 0)).unwrap().has(mark), "{pdf}");
        }
    }

    fn compressed(dict: &str, data: &[u8]) -> Vec<u8> {
        use std::io::Write;
        let mut encoder = flate2::write::ZlibEncoder::new(Vec::new(), flate2::Compression::best());
        encoder.write_all(data).unwrap();
        let data = encoder.finish().unwrap();
        let mut object = format!("<< {dict} /Filter /FlateDecode /Length {} >>\nstream\n", data.len()).into_bytes();
        object.extend(data);
        object.extend(b"\nendstream");
        object
    }

    /// Without a table, so that it is rebuilt. The numbers begin at 1.
    fn pdf_without_table(objects: &[&[u8]]) -> Vec<u8> {
        let mut pdf = b"%PDF-1.7\n".to_vec();
        for (i, object) in objects.iter().enumerate() {
            pdf.extend(format!("{} 0 obj\n", i + 1).bytes().chain(object.iter().copied()).chain(*b"\nendobj\n"));
        }
        pdf.extend(b"trailer\n<< /Root 1 0 R >>\n");
        pdf
    }

    /// Whether loading fails because the file would take too much memory.
    fn is_too_much(pdf: &[u8]) -> bool {
        match Document::load_mem(pdf) {
            Ok(_) => false,
            Err(err) => {
                assert!(matches!(err, Error::LoadLimit), "{err}");
                true
            }
        }
    }

    #[test]
    fn a_small_file_cannot_expand_without_limit() {
        // Arrays of many numbers, in object streams.
        let array = |count: usize| {
            let object = compressed("/Type /ObjStm /N 1 /First 5", format!("9 0  [{}]", "1 ".repeat(count)).as_bytes());
            pdf_without_table(&[CATALOG.as_bytes(), PAGES.as_bytes(), PAGE.as_bytes(), &object])
        };
        assert!(!is_too_much(&array(1_000_000)));
        assert!(is_too_much(&array(5_000_000)));

        // One large object with many numbers.
        let index: String = (10..5_010).map(|number| format!("{number} 0 ")).collect();
        let dict = format!("/Type /ObjStm /N 5000 /First {}", index.len());
        let object = compressed(&dict, format!("{index}({})", "a".repeat(100_000)).as_bytes());
        assert!(is_too_much(&pdf_without_table(&[CATALOG.as_bytes(), PAGES.as_bytes(), PAGE.as_bytes(), &object])));

        // A cross-reference stream with many entries.
        let table = |count: usize| {
            let rows = [1, 0, 9].repeat(count);
            let mut pdf = format!("%PDF-1.7\n1 0 obj\n{CATALOG}\nendobj\n").into_bytes();
            let start = pdf.len();
            pdf.extend(b"2 0 obj\n");
            pdf.extend(compressed(&format!("/Type /XRef /W [1 2 0] /Root 1 0 R /Size {count}"), &rows));
            pdf.extend(format!("\nendobj\nstartxref\n{start}\n%%EOF\n").bytes());
            pdf
        };
        assert!(!is_too_much(&table(100_000)));
        assert!(is_too_much(&table(5_000_000)));
    }

    #[test]
    fn many_entries_cannot_read_the_same_bytes_without_limit() {
        // Every entry leads to the same object, or to the spaces or the comment before it.
        let long = 300_000;
        for object in [
            format!("5 0 obj\n({})\nendobj\n", "a".repeat(long)),
            format!("5 0 obj\n<{}", "0".repeat(long)),
            format!("5 0 obj\n<< /Length {long} >>\nstream\n{}\nendstream\nendobj\n", "a".repeat(long)),
            format!("{}5 0 obj\nnull\nendobj\n", " ".repeat(long)),
            format!("%{}\n5 0 obj\nnull\nendobj\n", "a".repeat(long)),
            format!("%{}", "a".repeat(long)),
        ] {
            let mut pdf = format!("%PDF-1.7\n1 0 obj\n{CATALOG}\nendobj\n");
            let at = pdf.len();
            pdf += &object;
            let start = pdf.len();
            pdf += "xref\n0 2002\n0000000000 65535 f \n0000000009 00000 n \n";
            pdf += &format!("{at:010} 00000 n \n").repeat(2_000);
            pdf += &format!("trailer\n<< /Size 2002 /Root 1 0 R >>\nstartxref\n{start}\n%%EOF\n");
            assert!(is_too_much(pdf.as_bytes()), "{}", &object[..20]);
        }
    }

    #[test]
    fn an_indirect_filter_array_is_resolved_once() {
        let load = |arrays: &[&str]| {
            let stream = "<< /Filter 5 0 R /Length 3 >>\nstream\nq Q\nendstream";
            Document::load_mem(&pdf_with_offsets(&[&[CATALOG, PAGES, PAGE, stream], arrays].concat(), |_| 0, "")).unwrap()
        };
        let filter = |doc: &Document| doc.get_object((4, 0)).unwrap().as_stream().unwrap().dict.get(b"Filter").cloned().unwrap();
        let reference = |number: u32| Object::Reference((number, 0));

        let doc = load(&["[6 0 R /LZWDecode 7 0 R]", "/FlateDecode", "6 0 R"]);
        assert_eq!(filter(&doc), vec!["FlateDecode".into(), "LZWDecode".into(), "FlateDecode".into()].into());
        // Arrays in the array have no meaning, and could contain themselves.
        assert_eq!(filter(&load(&["[5 0 R]"])), vec![reference(5)].into());
        assert_eq!(filter(&load(&["[6 0 R 6 0 R]", "[5 0 R 5 0 R]"])), vec![reference(6), reference(6)].into());
        assert_eq!(filter(&load(&["6 0 R", "5 0 R"])), reference(5));

        // Every stream would get its own copy.
        let stream = "<< /Filter 5 0 R /Length 3 >>\nstream\nq Q\nendstream";
        for (array, item) in [
            (format!("[{}]", "/A ".repeat(10_000)), String::new()),
            ("[6 0 R]".to_owned(), format!("<< /A [{}] >>", "1 ".repeat(10_000))),
            ("[6 0 R]".to_owned(), format!("/{}", "a".repeat(300_000))),
        ] {
            let mut objects = vec![CATALOG, PAGES, PAGE, stream, &array, &item];
            objects.resize(1_000, stream);
            assert!(is_too_much(&pdf_with_offsets(&objects, |_| 0, "")), "{array:.9}");
        }
    }
}
