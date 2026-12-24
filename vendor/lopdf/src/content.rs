use super::Object;
use crate::Result;
use std::borrow::Cow;
use crate::writer::Writer;
use std::io::Write;

#[derive(Debug, Clone)]
pub struct Operation {
    /// PAVE: borrowed for the PDF's own operators (`operator_name`): parsing a content
    /// stream allocates no name per operation.
    pub operator: Cow<'static, str>,
    pub operands: Vec<Object>,
}

impl Operation {
    pub fn new(operator: &str, operands: Vec<Object>) -> Operation {
        Operation {
            operator: operator_name(operator),
            operands,
        }
    }
}

/// PAVE: an operator's name: borrowed when it is one of the PDF's operators (ISO 32000-2,
/// Table A.1), owned otherwise.
pub fn operator_name(name: &str) -> Cow<'static, str> {
    macro_rules! known {
        ($($op:literal)*) => { match name { $($op => Cow::Borrowed($op),)* _ => Cow::Owned(name.to_owned()) } };
    }
    known!("b" "B" "b*" "B*" "BDC" "BI" "BMC" "BT" "BX" "c" "cm" "CS" "cs" "d" "d0" "d1" "Do" "DP" "EI" "EMC" "ET" "EX"
        "f" "F" "f*" "G" "g" "gs" "h" "i" "ID" "j" "J" "K" "k" "l" "m" "M" "MP" "n" "q" "Q" "re" "RG" "rg" "ri" "s" "S"
        "SC" "sc" "SCN" "scn" "sh" "T*" "Tc" "Td" "TD" "Tf" "Tj" "TJ" "TL" "Tm" "Tr" "Ts" "Tw" "Tz" "v" "w" "W" "W*" "y"
        "'" "\"")
}

/// PAVE: a content stream's operations with their operands in lists shared by many operations
/// (`Operations::decode_strict`): reading a stream allocates no list per operation, and a list
/// is never moved to grow (a new one starts), so the operands are not copied, nor room kept
/// for more than one list's worth.
#[derive(Debug, Clone, Default)]
pub struct Operations {
    /// Per operation, its operator, the list of its operands and where they end in it (they
    /// start where the previous operation's end, or at the start of a list it does not share).
    pub(crate) operators: Vec<(Cow<'static, str>, u32, u32)>,
    pub(crate) chunks: Vec<Vec<Object>>,
}

/// An operation of `Operations`.
#[derive(Debug, Clone, Copy)]
pub struct Op<'a> {
    pub operator: &'a str,
    pub operands: &'a [Object],
}

/// PAVE: borrowed scalar value inside a fast-path inline-image dictionary (`BI ... ID ... EI`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum InlineAtom<'a> {
    Int(i64),
    Bool(bool),
    Name(&'a [u8]),
}

/// PAVE: borrowed value inside a fast-path inline-image dictionary (scalar or the inline
/// `/DP` sub-dictionary stored in [`InlineImageFast::sub_entries`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum InlineValue<'a> {
    Atom(InlineAtom<'a>),
    SubDict(u8),
}

/// PAVE: zero-allocation borrowed inline image (`BI ... ID ... EI`) yielded by
/// [`Operations::for_each_strict_fast`] for common unescaped inline-image dictionaries.
#[derive(Debug, Clone, Copy)]
pub struct InlineImageFast<'a> {
    pub entries: [(&'a [u8], InlineValue<'a>); 12],
    pub len: u8,
    pub sub_entries: [(&'a [u8], InlineAtom<'a>); 8],
    pub raw_dict: &'a [u8],
    pub data: &'a [u8],
}

/// PAVE: streamed PDF content operation returned by [`Operations::for_each_strict_fast`].
/// High-frequency numeric-only standard operators and simple inline images are delivered
/// without heap allocation or `Object` drop overhead, while all other operations fall back
/// identically to [`Op`].
#[derive(Debug, Clone, Copy)]
pub enum FastOp<'a> {
    Numeric {
        operator: &'static str,
        nums: [f64; 6],
        len: u8,
    },
    InlineImage(&'a InlineImageFast<'a>),
    General(Op<'a>),
}

/// Outcome error from [`Operations::for_each_strict`]: either a PDF content-stream syntax error
/// or an early exit from the caller's callback alongside the unparsed remainder of the stream.
#[derive(Debug)]
pub enum ContentEachError<'a, E> {
    Parse(crate::Error),
    Callback(E, &'a [u8]),
}

impl Operations {
    /// PAVE: how many values one operation can have, with those in arrays and dictionaries.
    /// [`Operations::for_each_fast`] ends at an operation with more.
    pub const MAX_VALUES: usize = crate::limits::OPERATION_VALUES;

    /// The operands a list holds before a new one is started (56-byte objects: 224 KiB).
    pub(crate) const CHUNK: usize = 4096;

    /// The operations `Content::decode_strict` reads (or its error).
    pub fn decode_strict(data: &[u8]) -> Result<Self> {
        crate::parser::content_strict_flat(data).map_err(|e| e.into())
    }

    /// PAVE: streams the exact operations `Operations::decode_strict` reads, reusing one
    /// operand scratch buffer per call instead of materializing every operation in memory.
    pub fn for_each_strict<'a, E>(
        data: &'a [u8],
        f: impl FnMut(Op<'_>) -> std::result::Result<(), E>,
    ) -> std::result::Result<(), ContentEachError<'a, E>> {
        crate::parser::content_strict_each(data, f)
    }

    /// PAVE: streams the exact operations `Operations::decode_strict` reads, using a zero-alloc
    /// numeric fast path (`FastOp::Numeric`) for standard pure-numeric PDF operators.
    pub fn for_each_strict_fast<'a, E>(
        data: &'a [u8],
        f: impl FnMut(FastOp<'_>) -> std::result::Result<(), E>,
    ) -> std::result::Result<(), ContentEachError<'a, E>> {
        crate::parser::content_strict_each_fast(data, f)
    }

    /// PAVE: `for_each_strict_fast` that goes on after syntax errors if there is an `on_damage`:
    /// what cannot be understood is left out. `on_damage` gets each error, and whether the rest
    /// of the stream is lost with it.
    pub fn for_each_fast<'a, E>(
        data: &'a [u8],
        on_damage: Option<&mut dyn FnMut(crate::ObjectDamage, bool)>,
        f: impl FnMut(FastOp<'_>) -> std::result::Result<(), E>,
    ) -> std::result::Result<(), ContentEachError<'a, E>> {
        crate::parser::content_each_fast(data, on_damage, f)
    }

    /// PAVE: validates the unparsed suffix of a content stream under strict syntax rules
    /// without allocating an `Operations` buffer.
    pub fn validate_strict_tail(data: &[u8]) -> Result<()> {
        match crate::parser::content_strict_each(data, |_| std::result::Result::<(), ()>::Ok(())) {
            Ok(()) => Ok(()),
            Err(ContentEachError::Parse(e)) => Err(e),
            Err(ContentEachError::Callback((), _)) => unreachable!(),
        }
    }

    pub fn len(&self) -> usize {
        self.operators.len()
    }

    pub fn is_empty(&self) -> bool {
        self.operators.is_empty()
    }

    pub fn iter(&self) -> impl Iterator<Item = Op<'_>> + '_ {
        let (mut chunk, mut start) = (0, 0);
        self.operators.iter().map(move |(operator, list, end)| {
            if *list != chunk {
                (chunk, start) = (*list, 0);
            }
            let operands = &self.chunks[*list as usize][start..*end as usize];
            start = *end as usize;
            Op { operator, operands }
        })
    }
}

#[derive(Debug, Clone)]
pub struct Content<Operations: AsRef<[Operation]> = Vec<Operation>> {
    pub operations: Operations,
}

impl<Operations: AsRef<[Operation]>> Content<Operations> {
    /// Encode content operations.
    pub fn encode(&self) -> Result<Vec<u8>> {
        let mut buffer = Vec::new();
        let mut first_operation = true;
        for operation in self.operations.as_ref() {
            // Add new line after each operation except the last one.
            if first_operation {
                first_operation = false;
            } else {
                buffer.write_all(b"\n")?;
            }
            for operand in &operation.operands {
                Writer::write_object(&mut buffer, operand)?;
                buffer.write_all(b" ")?;
            }
            buffer.write_all(operation.operator.as_bytes())?;
        }
        Ok(buffer)
    }
}
