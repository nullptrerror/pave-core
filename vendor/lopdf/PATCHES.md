# Local patches to `lopdf`

- **Upstream crate:** `lopdf` `0.45.0`
- **Upstream repository:** `https://github.com/J-F-Liu/lopdf`
- **Upstream licence:** `MIT` (see `LICENSE`)
- **Version of this fork:** its own number, which does not say which upstream version it is based on. It goes up with every release that changes the patches.

## Patches applied

1. **Compact `Object` representation (`src/object.rs`):**
   - Boxed `Object::Stream(Box<Stream>)` and used a shared process-seeded keyed 64-bit hasher (`DictionaryHasher`) so `Object` drops from 136 bytes to 56 bytes while avoiding SipHash overhead on short PDF dictionary keys.
   - Kept `Object::Real(f64)` as IEEE-754 `f64` to avoid `f32` coordinate rounding loss.
   - Added `Dictionary::get_opt` (missing-key lookup without allocating an error) and exact-length shrinking on parsed arrays and dictionaries.
2. **ISO 32000-1 parsing & stream metadata (`src/parser/mod.rs`, `src/parser_aux.rs`, `src/object.rs`, `src/encryption.rs`):**
   - Normalized unescaped CR, LF, and CRLF end-of-line markers in literal strings to a single LF (`ISO 32000-1`, 7.3.4.2).
   - Accepted all ISO 32000-1 Table 1 white-space characters (including NUL `0x00` and FF `0x0C` padding) between uncompressed inline-image pixel data and the `EI` operator (`ISO 32000-1`, 7.2.2 & 8.9.7), and recognized `EI` immediately following an explicit filter end-of-data marker (`0xFF 0xD9` for `DCTDecode`/`DCT`, `~>` for `ASCII85Decode`/`A85`, `>` for `ASCIIHexDecode`/`AHx`) in filtered inline images (`ISO 32000-1`, 7.4.2, 7.4.3, 7.4.8 & 8.9.7).
   - Recorded `Stream::lone_cr_eol` when a `stream` keyword is followed by a lone CR (`ISO 32000-1`, 7.3.8.1).
   - Recorded `Stream::inline_rest` and `Content::decode_strict_with_rests` for raw byte offsets around inline images and content operations.
   - Exposed encryption permission bits (`/P`).
   - Added optional thread-local `set_real_parser(Option<RealParser>)` and `real_parser()` hooks (defaults to `None`, using standard IEEE-754 `f64::from_str`).
   - Made `lopdf::encodings` public so `pave-core` can reuse `MAC_EXPERT_ENCODING` without duplicating the table.
3. **Hybrid-reference and padded-EOF loading (`src/reader.rs`):**
   - Support loading hybrid-reference PDFs with `/XRefStm` behind `/Prev`.
   - Search backwards past 512 bytes for the last `%%EOF` / `startxref` in files padded with trailing whitespace or null bytes, avoiding destructive object-header fallback that drops object streams.
   - Parallelize `load_objects_raw` across worker threads via `std::thread::scope` on native targets (when total xref entries >= 1,024 and normal entries >= 64, up to 16 workers) with per-thread scratch sets, `HashMap` compressed-container lookup, direct `ObjectStream::parse_into_with_limit` streaming without intermediate `BTreeMap` allocations, single-pass dictionary/stream dispatch in `parser::object`, and direct byte-level indirect object header parsing (`parse_indirect_header`).
4. **Strict flat content-stream parsing & fast lexical dispatch (`src/content.rs`, `src/parser/mod.rs`):**
   - Borrowed static `Cow<'static, str>` operator names for standard ISO 32000-2 PDF operators.
   - Added `Operations::decode_strict` storing operands in fixed 4,096-element chunks to avoid reallocation spikes on large content streams, and `Operations::for_each_strict` / `Operations::validate_strict_tail` for streaming single-buffer traversal on large streams.
   - Dispatched content operands and direct objects by leading byte and hand-parsed names, hexadecimal strings, and numbers without temporary `many0` buffers.
   - Hoisted the thread-local real-parser lookup out of the per-operand content loop, fast-pathed ASCII integers (<= 18 significant digits) and exact IEEE-754 decimals (<= 15 significant digits and <= 15 fractional digits) in a single byte pass inside `number_with`, direct-byte indirect reference matching, inline whitespace skipping, direct byte-slice operator matching, zero-clone inline image parsing, and comment/inline-image prefix guards in `content_strict_flat`.
   - Added a 256-byte `CHAR_CLASS` lookup table, direct byte-loop `space()`, `literal_string()` (with unescaped fast path), single-allocation unescaped `name()`, `array_with()`, and `inner_dictionary_with()` / `inner_dictionary_into_with()` (avoiding `shrink_to_fit()` reallocations on transient content-stream arrays and reusing a single `Box<Stream>` + dictionary/pixel buffers across streaming `BI` inline images in `content_strict_each`), first-byte operand loop dispatch in `operation_into_with`, and filter-first zero-error-alloc (`get_opt`) inline-image handling with an 8-byte SWAR `EI` scanner in `inline_image_impl_with()`.
   - Added `Operations::for_each_strict_fast` (`FastOp::Numeric`, `FastOp::InlineImage`, `FastOp::General`) with branch-light `parse_fast_num`, single-byte operator fast path, and `InlineImageFast::raw_dict` slice exposure for zero-allocation repeated inline-image dictionary caching.
5. **Defensive predictor decoding (`src/filters/mod.rs`, `src/filters/png.rs`, `src/object.rs`):**
   - Decode a last PNG row that is shorter than the others, as viewers do, instead of failing the whole stream. Fail with `DecompressError::Predictor` when the first row has no valid filter type.
   - Compute PNG and TIFF row sizes once in `RowLayout` with saturating arithmetic, and compare the declared row with the data before allocating row buffers, so `/Columns`, `/Colors`, and `/BitsPerComponent` cannot size an allocation or wrap (`ISO 32000-1`, 7.4.4.4, Table 8).
6. **Direct `/Encrypt` dictionaries, lenient stream framing, empty indirect objects, and xref collision safety (`src/document.rs`, `src/parser/mod.rs`, `src/reader.rs`):**
   - Accept a direct `/Encrypt` dictionary in the file trailer alongside an indirect reference (`ISO 32000-1`, Table 15).
   - In lenient mode, accept horizontal white space between the end of stream data and `endstream` (`ISO 32000-1`, 7.3.8.1).
   - In lenient mode, parse empty indirect objects (`n g obj endobj`) as `Object::Null` (`ISO 32000-1`, 7.3.10).
   - In lenient mode, resolve mis-numbered indirect object headers in two passes (`ISO 32000-1`, 7.5.4): matching entries are inserted first, then mismatched entries fall back to their cross-reference entry number on collision or when their own xref slot is unclaimed and their header number is outside the xref table, while preserving non-colliding shifted cross-reference tables.
   - Resolve indirect `/Filter` and `/DecodeParms` stream dictionary entries (including indirect references inside arrays) during document loading so `Stream::filters()` and decompression work for indirect filter objects (`ISO 32000-1`, 7.3.10 & Table 5).
   - Resolve indirect entries inside `/Encrypt` dictionaries (such as indirect `/O`, `/U`, `/OE`, `/UE`, `/Perms`, `/CF`, `/StmF`, `/StrF`) and skip decrypting indirect objects owned by `/Encrypt` (`ISO 32000-1`, 7.3.10 & 7.6.1).
   - Skip PDF `%` comments alongside white space in `ObjectStream` offset headers and before embedded objects (`ISO 32000-1`, 7.2.3 & 7.5.7).
   - In lenient mode, accept ISO 32000-1 Table 1 white-space (such as a single space in `startxref <offset>\n%%EOF`) around the `startxref` offset (`ISO 32000-1`, 7.5.5) while keeping strict mode compliant.
   - Propagate `already_seen` through `Reader::get_compressed_object`, enforce `MAX_NESTING_DEPTH` in `Reader::get_object`, and seed the active indirect object ID during object loading and `_indirect_object` parsing so self-referential or mutually cyclic `/ObjStm` `/Length` references fail cleanly with `Error::ReferenceCycle` instead of overflowing the stack (`ISO 32000-1`, 7.5.7).
   - In lenient mode, unpack indirect streams referenced as Type 2 compressed-object containers in the cross-reference table when they provide `/N` and `/First` even if `/Type` is omitted or non-standard (`ISO 32000-1`, 7.5.7 & 7.5.8.2), while keeping strict mode compliant with Table 16 (`/Type /ObjStm`).
   - Accept 2-byte cross-reference stream records such as `/W [0 2 0]` where `W[0]=0` defaults to entry type 1 and `W[2]=0` defaults to generation 0 (`ISO 32000-1`, 7.5.8.2 Tables 17 & 18) while continuing to reject degenerate 1-byte records.
   - In lenient mode, if a cross-reference table parses cleanly but its object byte offsets are shifted so the trailer `/Root` catalog cannot be loaded, fall back to indirect-object marker reconstruction (`reconstruct_xref_and_trailer`) and reload (`ISO 32000-1`, 7.5.4).
   - In lenient mode, point each cross-reference entry whose offset leads to no object header (or into the middle of an object number) at the last header in the file with its number (`Reader::correct_object_offsets`), so one wrong offset no longer drops the object without a trace (`ISO 32000-1`, 7.5.4).
   - Keep the time and memory for damaged files proportional to their size: look for `endstream` only until none is left, search at most 4,096 bytes back for a stream's `/Length`, and borrow the bytes of encrypted objects (`Reader::raw_objects`) with one list of `endobj` offsets instead of copying each object up to its next `endobj`.
7. **SIMD Flate decompression backend and reusable inflater (`Cargo.toml`, `src/object.rs`):**
   - Select `flate2`'s pure-Rust `zlib-rs` backend (`default-features = false, features = ["zlib-rs"]`) for SIMD-accelerated `FlateDecode` decompression across native and WebAssembly targets without requiring a C toolchain.
   - Reuse a thread-local `flate2::Decompress` state via `.reset()` and inflate directly into the target `Vec<u8>` in `Stream::decompress_zlib`, eliminating per-stream inflate-state and intermediate `BufReader` allocations on small font/CMap/object streams while keeping strict `MemoryLimitExceeded` bounds.
8. **Stream filters and damaged data (`src/object.rs`, `src/encryption.rs`, `src/error.rs`, `src/parser/mod.rs`):**
   - Give each filter its own entry of a `/DecodeParms` array (`Stream::filters_with_params`; `ISO 32000-1`, 7.3.8.2, Table 5). Before, an array was ignored.
   - Accept the short filter names of inline images (`ISO 32000-1`, Table 94) in every stream, as viewers do. Pass `Crypt` through, because streams are decrypted when the document is loaded.
   - Find a stream's own crypt filter also when `/DecodeParms` is an array, and use Identity when there are no parameters (`ISO 32000-1`, 7.4.10, Table 14).
   - Use the Identity crypt filter when `/StmF` or `/StrF` names it or is missing (`ISO 32000-1`, Tables 20 & 26), instead of decrypting with RC4. Refuse a document whose crypt filter is not defined or uses an unknown method (`Error::UnsupportedCryptFilter`), because its content would be read as if it were not encrypted.
   - Tell complete `FlateDecode` and `LZWDecode` data from data that ends early or is damaged (`Stream::plain_content_and_completeness`). A wrong or missing checksum, a missing LZW end code, and a stream of only white space count as complete. So does `FlateDecode` data that ends with a flush marker (an empty stored block, RFC 1951, 3.2.4) instead of a final block, which some programs write.
   - Do the same for `ASCII85Decode` data with other characters in it and for `RunLengthDecode` data that ends within a run. Skip NUL as white space in `ASCII85Decode` and `ASCIIHexDecode` data (`ISO 32000-1`, 7.2.2).
   - Give no output for `FlateDecode` data that has no valid header and cannot be read to its end. Before, bytes that are not compressed data at all gave a few random ones.
   - Let the buffer for decompressed `FlateDecode` data grow by half of its size instead of 4 MiB, except in WebAssembly. It is copied each time, which took quadratic time for large streams.
   - Show the cause in the text of `Error::Decompress`.
   - Mark a stream whose `/Length` was wrong and has been corrected (`Stream::wrong_length`), so that a report can name it (`ISO 32000-1`, 7.3.8.2).
   - Name the filter in the error for a filter that cannot be decoded, and do not send readers of a report to the upstream issue tracker.
   - Parse the first object number of a cross-reference section as `u64`, so that 32-bit and 64-bit builds read the same tables (`ISO 32000-1`, 7.5.4).
9. **Finding the pages of damaged and encrypted files (`src/document.rs`, `src/reader.rs`, `src/object_stream.rs`, `src/encryption.rs`, `src/encryption/algorithms.rs`):**
   - Read a node of the page tree without a usable `/Type` as a page, or as a `/Pages` node when it has `/Kids`, as viewers do (`ISO 32000-1`, 7.7.3). Read the root like every other node.
   - List the entries of the page tree that lead to no page (`Document::lost_pages`), so that a report can say that pages are missing.
   - Drop `PageTreeIter::size_hint`. It added up `/Count`, and `collect` reserved memory for that many pages, so a small file could end the process.
   - In lenient mode, rebuild the cross-reference table when it does not lead to all pages, not only when the catalog is missing, and keep the table of the file when the new one is no better.
   - In lenient mode, accept a reference as the value of `/Prev` (`/Prev 1234 0 R`), which some producers write for the offset.
   - Give pages and page tree nodes that are written directly in `/Kids` an object of their own (`Document::make_pages_indirect`; `ISO 32000-1`, Table 29).
   - When rebuilding, also list the objects in object streams (`ISO 32000-1`, 7.5.7), and take the trailer from the last cross-reference stream or, without one, point it at the last catalog. A file that mentions `/Encrypt` needs its trailer, because its content cannot be read without the encryption dictionary.
   - Find object headers that follow `endobj` on the same line, and do not take the word "stream" for the keyword unless it follows a dictionary. Look for the `/Length` of a stream without `endstream` only after the last one that was looked at.
   - Use an empty file identifier when `/ID` is missing, and RC4 keys of less than 128 bits in version 4 files (`ISO 32000-1`, 7.6.3.3).
   - Report an unsupported encryption handler, version, or key length as an error. Only a wrong password leaves the document without objects.
10. **Reading damaged objects in part (`src/parser/damaged.rs`, `src/parser/mod.rs`, `src/object_stream.rs`, `src/reader.rs`, `src/document.rs`):**
   - In lenient mode, read an object that the parser refuses a second time and keep what can be understood (`ISO 32000-1`, 7.3). Before, one wrong character removed the whole object. An unknown word becomes `null`; a `#` in a name without two hexadecimal digits stands for itself; extra brackets and dictionary entries without a name are left out; missing closing brackets are added at the end of the object; nesting deeper than the parser follows becomes `null`.
   - Find the end of a stream whose `/Length` or `endstream` is missing or wrong (`ISO 32000-1`, 7.3.8), and read a stream whose `stream` keyword has no line end after it. Before, such a stream was dropped, or had no content.
   - Do the same for the objects of an object stream, each up to where the next one begins.
   - List these objects and the first problem in each (`Document::damaged_objects`, `ObjectDamage`), so that a report can name them. Strict mode is unchanged.
11. **Reading content streams past a syntax error (`src/parser/damaged.rs`, `src/parser/mod.rs`, `src/content.rs`):**
   - Add `Operations::for_each_fast`, which can read an operation that the parser refuses a second time and then goes on with the next one (`ISO 32000-1`, 7.8.2). Before, one wrong character ended the content stream. Unknown words and extra brackets are left out, an operator ends an open array or dictionary, and text state operators inside an array are left out, as viewers do.
   - Accept comments and form feeds between operands there, and an inline image whose `EI` ends the stream. These are not errors.
   - Give up only at a string without its end, or an inline image without its `EI`, and say so.
   - End a hexadecimal string without its `>` at the next delimiter, also in objects. Before, each one was searched to the end of the object, so many of them took quadratic time.
   - The strict functions are unchanged.
12. **Limits for loading a document (`src/limits.rs`, `src/object.rs`, `src/reader.rs`, `src/object_stream.rs`, `src/parser_aux.rs`, `src/parser/mod.rs`, `src/parser/damaged.rs`, `src/error.rs`):**
   - Count what loading a document takes: values (items of arrays, entries of dictionaries, objects, and cross-reference entries), bytes that are read as objects, and bytes that object streams and cross-reference streams decode to. A count far above what the size of the file allows ends loading with `Error::LoadLimit`. Before, 200 KB could ask for 6 GB, because a number of two bytes takes 56 bytes in memory, and because many cross-reference entries can lead to the same large object.
   - The counts do not depend on how many threads load the objects. Object streams that decode to more than 4 MB are decoded one at a time.
   - Allow at most one million values in the operands of one content stream operation (`Operations::MAX_VALUES`). `Operations::for_each_fast` ends at an operation with more and reports `ObjectDamage::TooManyValues`; the strict functions refuse the stream.
   - Refuse a stream with more than 16 filters (`src/object.rs`). Each filter goes through all the data, so a file of 31 KB with 3,200 filters took seconds. Files use one or two.
   - Resolve the items of an indirect `/Filter` or `/DecodeParms` array only if they do not lead to another array, which has no meaning there (`ISO 32000-1`, Table 5). Before, an array that contains itself overflowed the stack.
