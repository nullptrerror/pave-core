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

impl Operations {
    /// The operands a list holds before a new one is started (56-byte objects: 224 KiB).
    pub(crate) const CHUNK: usize = 4096;

    /// The operations `Content::decode_strict` reads (or its error).
    pub fn decode_strict(data: &[u8]) -> Result<Self> {
        crate::parser::content_strict_flat(data).map_err(|e| e.into())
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
