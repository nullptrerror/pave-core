// Copyright 2026 Matias Miranda Noriega (NullPtrError)
// SPDX-License-Identifier: MPL-2.0

//! PDF functions (ISO 32000-1, 7.10), read once and then evaluated for every colour or pixel.

use crate::pdf_utils::{decompress_stream_or_raw, get_array, get_number, resolve, ReadOnce};
use lopdf::{Dictionary, Document, Object, ObjectId, Stream};
use std::sync::{Arc, OnceLock};

/// Levels of functions that use other functions.
const MAX_DEPTH: usize = 8;
/// The most outputs a function may have. A colour space has up to 32 colorants (ISO 32000-1,
/// Table C.1).
pub(crate) const MAX_OUTPUTS: usize = 32;
/// Functions that one stitching function may use. Real ones have up to 255.
const MAX_PARTS: usize = 4096;
/// Inputs of a sampled function. The work doubles with each.
const MAX_SAMPLED_INPUTS: usize = 8;
/// Bytes of the samples of one function, and of all functions of a document.
const MAX_SAMPLE_BYTES: usize = 64 << 20;
const MAX_ALL_SAMPLE_BYTES: usize = 256 << 20;
/// Bytes read of a calculator function.
const MAX_PROGRAM_BYTES: usize = 1 << 20;
/// The most values on the stack of a calculator function. ISO 32000-1, 7.10.5.1 asks readers for
/// 100.
const MAX_STACK: usize = 1000;
/// Words and braces in a calculator function. The longest of 413 real ones has 6,000.
const MAX_WORDS: usize = 16_384;
/// Levels of braces in a calculator function.
const MAX_BLOCKS: usize = 32;

/// The functions of a document. Those that several objects use are read once.
#[derive(Default)]
pub struct Functions {
    read: ReadOnce<(ObjectId, usize), Option<Arc<Function>>>,
    /// The first object whose samples are too many together with those of the ones before it.
    end_of_samples: OnceLock<Option<ObjectId>>,
}

#[derive(Debug)]
pub struct Function {
    pub domain: Vec<[f64; 2]>,
    pub kind: Kind,
    cost: u64,
}

#[derive(Debug)]
pub enum Kind {
    /// One function for each output, or for each group of outputs.
    List(Vec<Arc<Function>>),
    Sampled(Sampled),
    Exponential {
        /// The outputs for 0 and for 1.
        ends: Vec<[f64; 2]>,
        exponent: f64,
    },
    Stitching {
        /// `None`: this part cannot be evaluated.
        functions: Vec<Option<Arc<Function>>>,
        /// Each bound, and the largest one up to it: the bounds should ascend, but may not.
        bounds: Vec<[f64; 2]>,
        encode: Vec<[f64; 2]>,
    },
    Calculator {
        program: Vec<Step>,
        outputs: usize,
    },
}

#[derive(Debug)]
pub struct Sampled {
    /// Samples in each dimension.
    pub size: Vec<usize>,
    pub bits: usize,
    pub encode: Vec<[f64; 2]>,
    pub decode: Vec<[f64; 2]>,
    pub range: Vec<[f64; 2]>,
    pub samples: Vec<u8>,
}

impl Functions {
    /// The function, or the list of functions with one output each, that `object` is.
    pub fn read(&self, doc: &Document, object: &Object) -> Option<Arc<Function>> {
        self.read_at(doc, object, 0)
    }

    fn read_at(&self, doc: &Document, object: &Object, depth: usize) -> Option<Arc<Function>> {
        if depth > MAX_DEPTH {
            return None;
        }
        let (id, object) = doc.dereference(object).ok()?;
        // The depth is part of the key, so a function that uses itself ends here as well. Samples
        // use no other function, and there should be one copy of them.
        let is_sampled = Layout::of(doc, object).is_some();
        let key = id.map(|id| (id, if is_sampled { 0 } else { depth }));
        self.read.get(key, || {
            let has_room = !is_sampled || id.is_none_or(|id| self.has_room(doc, id));
            let function = has_room.then(|| self.function(doc, object, depth));
            function.flatten().map(Arc::new)
        })
    }

    /// Whether the samples of the function `id` are among the first `MAX_ALL_SAMPLE_BYTES` of the
    /// document. This does not depend on which function is read first.
    fn has_room(&self, doc: &Document, id: ObjectId) -> bool {
        let end = self.end_of_samples.get_or_init(|| {
            let mut total = 0usize;
            let mut objects = doc.objects.iter();
            let end = objects.find(|(_, object)| {
                total += Layout::of(doc, object).map_or(0, |layout| layout.bytes);
                total > MAX_ALL_SAMPLE_BYTES
            });
            end.map(|(id, _)| *id)
        });
        end.is_none_or(|end| id < end)
    }

    fn function(&self, doc: &Document, object: &Object, depth: usize) -> Option<Function> {
        let (dict, stream) = match object {
            // A list inside another function is not valid.
            Object::Array(items) if depth == 0 && items.len() <= MAX_OUTPUTS => {
                let read = |item| self.read_at(doc, item, depth + 1);
                let functions: Option<Vec<_>> = items.iter().map(read).collect();
                let functions = functions?;
                return Some(Function {
                    domain: Vec::new(),
                    cost: functions.iter().map(|f| f.cost).sum(),
                    kind: Kind::List(functions),
                });
            }
            Object::Dictionary(dict) => (dict, None),
            Object::Stream(stream) => (&stream.dict, Some(stream)),
            _ => return None,
        };
        let entry = |key| dict.get_opt(key).and_then(|o| resolve(doc, o));
        let (kind, cost) = match entry(b"FunctionType")?.as_i64().ok()? {
            0 => {
                let sampled = Sampled::read(doc, stream?, Layout::of(doc, object)?)?;
                let corners = 1 << sampled.size.len();
                let cost = corners * (sampled.range.len() * sampled.bits.div_ceil(8)) as u64;
                (Kind::Sampled(sampled), cost)
            }
            2 => {
                let ends = |key, default| {
                    let mut values = numbers(doc, dict, key).unwrap_or_else(|| vec![default]);
                    values.truncate(MAX_OUTPUTS);
                    values
                };
                let ends: Vec<_> = (ends(b"C0", 0.).into_iter().zip(ends(b"C1", 1.)))
                    .map(|(first, last)| [first, last])
                    .collect();
                let cost = ends.len() as u64;
                let exponent = entry(b"N").and_then(get_number).unwrap_or(1.);
                (Kind::Exponential { ends, exponent }, cost)
            }
            3 => {
                let functions = entry(b"Functions")?.as_array().ok()?;
                if functions.len() > MAX_PARTS {
                    return None;
                }
                let read = |item| self.read_at(doc, item, depth + 1);
                let functions: Vec<_> = functions.iter().map(read).collect();
                let most = functions.iter().flatten().map(|f| f.cost).max();
                let mut most_yet = f64::NEG_INFINITY;
                let bounds = numbers(doc, dict, b"Bounds").unwrap_or_default();
                let bounds = bounds.into_iter().map(|bound| {
                    most_yet = most_yet.max(bound);
                    [bound, most_yet]
                });
                let kind = Kind::Stitching {
                    functions,
                    bounds: bounds.collect(),
                    encode: pairs(numbers(doc, dict, b"Encode").unwrap_or_default()),
                };
                (kind, most.unwrap_or(0))
            }
            4 => {
                let program = decompress_stream_or_raw(stream?, MAX_PROGRAM_BYTES);
                let program = read_program(&program)?;
                let outputs = numbers(doc, dict, b"Range")?.len() / 2;
                let cost = steps_cost(&program);
                (Kind::Calculator { program, outputs }, cost)
            }
            _ => return None,
        };
        let domain = pairs(numbers(doc, dict, b"Domain").unwrap_or_default());
        Some(Function {
            domain,
            kind,
            cost: cost + 1,
        })
    }
}

fn numbers(doc: &Document, dict: &Dictionary, key: &[u8]) -> Option<Vec<f64>> {
    // `/Encode` has the most, a pair for each part of a stitching function.
    let numbers = get_array(doc, dict.get_opt(key)?)?
        .iter()
        .take(2 * MAX_PARTS);
    Some(
        numbers
            .filter_map(|o| get_number(resolve(doc, o)?))
            .collect(),
    )
}

fn pairs(numbers: Vec<f64>) -> Vec<[f64; 2]> {
    numbers.as_chunks::<2>().0.to_vec()
}

/// Limits `value` to the interval between two numbers from the file, given in either order.
pub(crate) fn within(value: f64, [a, b]: [f64; 2]) -> f64 {
    value.max(a.min(b)).min(a.max(b))
}

fn interpolate(x: f64, [x0, x1]: [f64; 2], [y0, y1]: [f64; 2]) -> f64 {
    if x1 != x0 {
        y0 + (x - x0) * (y1 - y0) / (x1 - x0)
    } else {
        y0
    }
}

impl Function {
    /// The most work that one evaluation takes, in steps of a few nanoseconds.
    pub fn cost(&self) -> u64 {
        self.cost
    }

    pub fn evaluate(&self, input: &[f64]) -> Option<Vec<f64>> {
        let domain = self.domain.first().copied().unwrap_or([0., 1.]);
        let x = within(input.first().copied().unwrap_or(0.), domain);
        match &self.kind {
            Kind::List(functions) => {
                let mut outputs = Vec::with_capacity(functions.len());
                for function in functions {
                    outputs.extend(function.evaluate(input)?);
                }
                Some(outputs)
            }
            Kind::Sampled(sampled) => sampled.evaluate(&self.domain, input),
            Kind::Exponential { ends, exponent } => {
                let power = x.powf(*exponent);
                Some(ends.iter().map(|[a, b]| a + power * (b - a)).collect())
            }
            Kind::Stitching {
                functions,
                bounds,
                encode,
            } => {
                let part = bounds.partition_point(|&[_, most]| x >= most);
                let part = part.min(functions.len().saturating_sub(1));
                let low = part.checked_sub(1).map_or(domain[0], |i| bounds[i][0]);
                let high = bounds.get(part).map_or(domain[1], |bound| bound[0]);
                let encode = encode.get(part).copied().unwrap_or([0., 1.]);
                let x = if high > low {
                    interpolate(x, [low, high], encode)
                } else {
                    encode[0]
                };
                functions.get(part)?.as_ref()?.evaluate(&[x])
            }
            Kind::Calculator { program, outputs } => {
                let mut stack: Vec<Value> = input.iter().map(|&v| Value::Real(v)).collect();
                run(program, &mut stack)?;
                let first = stack.len().checked_sub(*outputs)?;
                stack[first..].iter().map(|v| v.number()).collect()
            }
        }
    }
}

/// What the entries of a sampled function say about its samples.
struct Layout {
    /// Samples in each dimension.
    size: Vec<usize>,
    range: Vec<[f64; 2]>,
    bits: usize,
    /// The length of the samples, up to `MAX_SAMPLE_BYTES`.
    bytes: usize,
}

impl Layout {
    fn of(doc: &Document, function: &Object) -> Option<Self> {
        let dict = &function.as_stream().ok()?.dict;
        let integer = |key| resolve(doc, dict.get_opt(key)?)?.as_i64().ok();
        if integer(b"FunctionType") != Some(0) {
            return None;
        }
        let size = numbers(doc, dict, b"Size")?;
        let size: Vec<usize> = size.iter().map(|&s| s.max(1.) as usize).collect();
        let range = pairs(numbers(doc, dict, b"Range")?);
        let bits = integer(b"BitsPerSample")?;
        let bits = [1, 2, 4, 8, 12, 16, 24, 32]
            .into_iter()
            .find(|&b| b == bits)? as usize;
        if !(1..=MAX_SAMPLED_INPUTS).contains(&size.len())
            || !(1..=MAX_OUTPUTS).contains(&range.len())
        {
            return None;
        }
        let of_a_point = range.len() * bits;
        let bits_of_all = (size.iter()).try_fold(of_a_point, |bits, &size| bits.checked_mul(size));
        let bytes = bits_of_all?.div_ceil(8);
        (bytes <= MAX_SAMPLE_BYTES).then_some(Self {
            size,
            range,
            bits,
            bytes,
        })
    }
}

impl Sampled {
    fn read(doc: &Document, stream: &Stream, layout: Layout) -> Option<Self> {
        let Layout {
            size,
            range,
            bits,
            bytes,
        } = layout;
        let of_each = |key, count| {
            let pairs = pairs(numbers(doc, &stream.dict, key)?);
            Some(pairs).filter(|p| p.len() >= count)
        };
        let whole = || size.iter().map(|&s| [0., (s - 1) as f64]).collect();
        let mut samples = decompress_stream_or_raw(stream, MAX_SAMPLE_BYTES);
        samples.truncate(bytes);
        samples.shrink_to_fit();
        Some(Self {
            encode: of_each(b"Encode", size.len()).unwrap_or_else(whole),
            decode: of_each(b"Decode", range.len()).unwrap_or_else(|| range.clone()),
            samples,
            size,
            bits,
            range,
        })
    }

    fn sample(&self, index: usize, output: usize) -> Option<f64> {
        let bits = self.bits;
        let start = index.checked_mul(self.range.len())?.checked_add(output)?;
        let start = start.checked_mul(bits)?;
        let mut value = 0u64;
        if bits >= 8 && start.is_multiple_of(8) && bits != 12 {
            for byte in self.samples.get(start / 8..)?.get(..bits / 8)? {
                value = value << 8 | u64::from(*byte);
            }
            return Some(value as f64);
        }
        for bit in start..start.checked_add(bits)? {
            value = value << 1 | u64::from(self.samples.get(bit / 8)? >> (7 - bit % 8) & 1);
        }
        Some(value as f64)
    }

    fn evaluate(&self, domain: &[[f64; 2]], input: &[f64]) -> Option<Vec<f64>> {
        if domain.len() < self.size.len() {
            return None;
        }
        let at: Vec<f64> = (self.size.iter().zip(domain).zip(&self.encode).enumerate())
            .map(|(i, ((&size, &domain), &encode))| {
                let x = within(input.get(i).copied().unwrap_or(0.), domain);
                interpolate(x, domain, encode).clamp(0., (size - 1) as f64)
            })
            .collect();
        let mut outputs = vec![0.; self.range.len()];
        for corner in 0..1usize << self.size.len() {
            let (mut weight, mut index, mut stride) = (1., 0usize, 1usize);
            for (i, (&size, &at)) in self.size.iter().zip(&at).enumerate() {
                let low = at.floor() as usize;
                let part = at - low as f64;
                let high = corner >> i & 1 == 1;
                weight *= if high { part } else { 1. - part };
                let step = if high { low + 1 } else { low }.min(size - 1);
                index = index.checked_add(step.checked_mul(stride)?)?;
                // Too large a stride only matters when a later input needs it.
                stride = stride.saturating_mul(size);
            }
            if weight == 0. {
                continue;
            }
            for (output, sum) in outputs.iter_mut().enumerate() {
                *sum += weight * self.sample(index, output)?;
            }
        }
        let most = ((1u64 << self.bits) - 1) as f64;
        for ((value, &decode), &range) in outputs.iter_mut().zip(&self.decode).zip(&self.range) {
            *value = within(interpolate(*value, [0., most], decode), range);
        }
        Some(outputs)
    }
}

/// Operand of a calculator function (ISO 32000-1, 7.10.5).
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Value {
    Int(i64),
    Real(f64),
    Bool(bool),
}

impl Value {
    fn number(self) -> Option<f64> {
        match self {
            Self::Int(i) => Some(i as f64),
            Self::Real(r) => Some(r),
            Self::Bool(_) => None,
        }
    }
}

/// A step of a calculator function.
#[derive(Debug)]
pub enum Step {
    Push(Value),
    Do(Operator),
    If(Vec<Step>),
    IfElse(Vec<Step>, Vec<Step>),
    /// Not a word of the language. The function has no result if it gets here.
    Unknown,
}

macro_rules! operators {
    ($($operator:ident $name:literal)*) => {
        #[derive(Clone, Copy, Debug, PartialEq)]
        pub enum Operator { $($operator,)* }
        impl Operator {
            fn named(name: &str) -> Option<Self> {
                match name { $($name => Some(Self::$operator),)* _ => None }
            }
        }
    };
}
operators! {
    Abs "abs" Add "add" And "and" Atan "atan" Bitshift "bitshift" Ceiling "ceiling" Copy "copy"
    Cos "cos" Cvi "cvi" Cvr "cvr" Div "div" Dup "dup" Eq "eq" Exch "exch" Exp "exp" Floor "floor"
    Ge "ge" Gt "gt" Idiv "idiv" Index "index" Le "le" Ln "ln" Log "log" Lt "lt" Mod "mod"
    Mul "mul" Ne "ne" Neg "neg" Not "not" Or "or" Pop "pop" Roll "roll" Round "round" Sin "sin"
    Sqrt "sqrt" Sub "sub" Truncate "truncate" Xor "xor"
}

/// There are no loops, so no step is done twice. Those that move the stack count for more.
fn steps_cost(steps: &[Step]) -> u64 {
    let cost = |step: &Step| match step {
        Step::Do(Operator::Copy | Operator::Roll) => MAX_STACK as u64 / 16,
        Step::Push(_) | Step::Do(_) | Step::Unknown => 1,
        Step::If(steps) => 1 + steps_cost(steps),
        Step::IfElse(yes, no) => 1 + steps_cost(yes).max(steps_cost(no)),
    };
    steps.iter().map(cost).sum()
}

fn read_program(program: &[u8]) -> Option<Vec<Step>> {
    let program = String::from_utf8_lossy(program);
    let lines = program.split(['\r', '\n']);
    let lines = lines.map(|line| line.split_once('%').map_or(line, |(before, _)| before));
    let mut words = Vec::new();
    for word in lines.flat_map(|line| line.split(|c: char| c.is_whitespace() || c == '\0')) {
        for word in word.split_inclusive(['{', '}']) {
            let (name, brace) = match word.strip_suffix(['{', '}']) {
                Some(name) => (name, &word[name.len()..]),
                None => (word, ""),
            };
            words.extend([name, brace].into_iter().filter(|w| !w.is_empty()));
        }
        if words.len() >= MAX_WORDS {
            return None;
        }
    }
    let mut words = words.into_iter();
    (words.next() == Some("{")).then(|| read_block(&mut words, 0))?
}

/// The steps up to the brace that closes the block.
fn read_block<'a>(words: &mut impl Iterator<Item = &'a str>, depth: usize) -> Option<Vec<Step>> {
    if depth > MAX_BLOCKS {
        return None;
    }
    let mut steps = Vec::new();
    // Blocks that no `if` or `ifelse` has used yet.
    let mut blocks = Vec::new();
    loop {
        let word = words.next()?;
        match word {
            "{" => {
                blocks.push(read_block(words, depth + 1)?);
                continue;
            }
            "if" => steps.push(Step::If(blocks.pop()?)),
            "ifelse" => {
                let (no, yes) = (blocks.pop()?, blocks.pop()?);
                steps.push(Step::IfElse(yes, no));
            }
            _ if !blocks.is_empty() => return None,
            "}" => return Some(steps),
            "true" => steps.push(Step::Push(Value::Bool(true))),
            "false" => steps.push(Step::Push(Value::Bool(false))),
            _ => steps.push(if let Ok(number) = word.parse() {
                Step::Push(Value::Int(number))
            } else if let Some(number) = word.parse().ok().filter(|n: &f64| n.is_finite()) {
                Step::Push(Value::Real(number))
            } else {
                Operator::named(word).map_or(Step::Unknown, Step::Do)
            }),
        }
        if !blocks.is_empty() {
            return None;
        }
    }
}

fn run(program: &[Step], stack: &mut Vec<Value>) -> Option<()> {
    for step in program {
        if stack.len() > MAX_STACK {
            return None;
        }
        match step {
            Step::Push(value) => stack.push(*value),
            Step::Do(operator) => operate(*operator, stack)?,
            Step::If(yes) => match stack.pop()? {
                Value::Bool(true) => run(yes, stack)?,
                Value::Bool(false) => {}
                _ => return None,
            },
            Step::IfElse(yes, no) => match stack.pop()? {
                Value::Bool(condition) => run(if condition { yes } else { no }, stack)?,
                _ => return None,
            },
            Step::Unknown => return None,
        }
    }
    Some(())
}

fn operate(operator: Operator, stack: &mut Vec<Value>) -> Option<()> {
    use Operator::*;
    use Value::{Bool, Int, Real};
    let number = |stack: &mut Vec<Value>| stack.pop()?.number();
    let integer = |stack: &mut Vec<Value>| match stack.pop()? {
        Int(i) => Some(i),
        _ => None,
    };
    let result = match operator {
        Add | Sub | Mul => {
            let (b, a) = (stack.pop()?, stack.pop()?);
            let whole = match (operator, a, b) {
                (Add, Int(a), Int(b)) => a.checked_add(b),
                (Sub, Int(a), Int(b)) => a.checked_sub(b),
                (Mul, Int(a), Int(b)) => a.checked_mul(b),
                _ => None,
            };
            let (a, b) = (a.number()?, b.number()?);
            whole.map_or_else(
                || {
                    Real(match operator {
                        Add => a + b,
                        Sub => a - b,
                        _ => a * b,
                    })
                },
                Int,
            )
        }
        Div | Atan | Exp => {
            let (b, a) = (number(stack)?, number(stack)?);
            Real(match operator {
                Div => a / b,
                Exp => a.powf(b),
                _ => {
                    let degrees = a.atan2(b).to_degrees();
                    degrees + if degrees < 0. { 360. } else { 0. }
                }
            })
        }
        Idiv | Mod => {
            let (b, a) = (integer(stack)?, integer(stack)?);
            Int(if operator == Idiv {
                a.checked_div(b)?
            } else {
                a.checked_rem(b)?
            })
        }
        Neg => match stack.pop()? {
            Int(i) => i.checked_neg().map_or(Real(-(i as f64)), Int),
            value => Real(-value.number()?),
        },
        Abs => match stack.pop()? {
            Int(i) => i.checked_abs().map_or(Real((i as f64).abs()), Int),
            value => Real(value.number()?.abs()),
        },
        Ceiling | Floor | Round | Truncate => match stack.pop()? {
            Int(i) => Int(i),
            value => {
                let value = value.number()?;
                Real(match operator {
                    Ceiling => value.ceil(),
                    Floor => value.floor(),
                    Round => (value + 0.5).floor(),
                    _ => value.trunc(),
                })
            }
        },
        Sqrt => Real(number(stack)?.sqrt()),
        Sin => Real(number(stack)?.to_radians().sin()),
        Cos => Real(number(stack)?.to_radians().cos()),
        Ln => Real(number(stack)?.ln()),
        Log => Real(number(stack)?.log10()),
        Cvi => Int(number(stack)?.trunc() as i64),
        Cvr => Real(number(stack)?),
        Eq | Ne | Gt | Ge | Lt | Le => {
            let (b, a) = (stack.pop()?, stack.pop()?);
            Bool(match (operator, a, b) {
                (Eq, Bool(a), Bool(b)) => a == b,
                (Ne, Bool(a), Bool(b)) => a != b,
                _ => {
                    let (a, b) = (a.number()?, b.number()?);
                    match operator {
                        Eq => a == b,
                        Ne => a != b,
                        Gt => a > b,
                        Ge => a >= b,
                        Lt => a < b,
                        _ => a <= b,
                    }
                }
            })
        }
        And | Or | Xor => match (operator, stack.pop()?, stack.pop()?) {
            (And, Bool(b), Bool(a)) => Bool(a && b),
            (Or, Bool(b), Bool(a)) => Bool(a || b),
            (_, Bool(b), Bool(a)) => Bool(a ^ b),
            (And, Int(b), Int(a)) => Int(a & b),
            (Or, Int(b), Int(a)) => Int(a | b),
            (_, Int(b), Int(a)) => Int(a ^ b),
            _ => return None,
        },
        Not => match stack.pop()? {
            Bool(b) => Bool(!b),
            Int(i) => Int(!i),
            Real(_) => return None,
        },
        Bitshift => {
            let (shift, value) = (integer(stack)?, integer(stack)?);
            Int(if shift >= 0 {
                let shift = u32::try_from(shift).ok();
                shift.and_then(|s| value.checked_shl(s)).unwrap_or(0)
            } else {
                value >> shift.unsigned_abs().min(63)
            })
        }
        Pop => {
            stack.pop()?;
            return Some(());
        }
        Exch => {
            let last = stack.len().checked_sub(2)?;
            stack.swap(last, last + 1);
            return Some(());
        }
        Dup => *stack.last()?,
        Copy => {
            let count = usize::try_from(integer(stack)?).ok()?;
            let first = stack.len().checked_sub(count)?;
            stack.extend_from_within(first..);
            return Some(());
        }
        Index => {
            let down = usize::try_from(integer(stack)?).ok()?;
            *stack.iter().rev().nth(down)?
        }
        Roll => {
            let (by, count) = (integer(stack)?, integer(stack)?);
            let first = stack.len().checked_sub(usize::try_from(count).ok()?)?;
            if count > 0 {
                stack[first..].rotate_right(by.rem_euclid(count) as usize);
            }
            return Some(());
        }
    };
    stack.push(result);
    Some(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use lopdf::dictionary;

    fn evaluate(doc: &Document, function: &Object, input: &[f64]) -> Option<Vec<f64>> {
        Functions::default().read(doc, function)?.evaluate(input)
    }

    /// Many small streams can have samples of 64 MiB each. The first ones are read, whichever a page
    /// needs first, and each is kept once.
    #[test]
    fn all_samples_together_are_bounded() {
        let mut doc = Document::with_version("1.7");
        let sampled = |doc: &mut Document, size: i64| {
            let dict = dictionary! {
                "FunctionType" => 0, "BitsPerSample" => 8, "Size" => vec![size.into()],
                "Domain" => vec![0.into(), 1.into()], "Range" => vec![0.into(), 1.into()],
                "Encode" => vec![0.into(), 0.into()],
            };
            Object::Reference(doc.add_object(Stream::new(dict, vec![0xFF; 8])))
        };
        let too_large = sampled(&mut doc, (64 << 20) + 1);
        let large: Vec<_> = (0..5).map(|_| sampled(&mut doc, 64 << 20)).collect();
        let small = sampled(&mut doc, 4);
        for order in [[0, 1, 2, 3, 4], [4, 3, 2, 1, 0]] {
            let functions = Functions::default();
            let is_read = order.map(|at| functions.read(&doc, &large[at]).is_some());
            assert_eq!(is_read, order.map(|at| at < 4));
            assert!(functions.read(&doc, &too_large).is_none());
            assert!(functions.read(&doc, &small).is_none());
        }

        // More data than there are samples, at two depths.
        let mut doc = Document::with_version("1.7");
        let small = sampled(&mut doc, 4);
        let functions = Functions::default();
        let alone = functions.read(&doc, &small).unwrap();
        let list = functions.read(&doc, &vec![small].into()).unwrap();
        let (Kind::Sampled(one), Kind::List(list)) = (&alone.kind, &list.kind) else {
            panic!("other kinds");
        };
        assert_eq!(one.samples.len(), 4);
        assert!(Arc::ptr_eq(&alone, &list[0]));
        assert_eq!(alone.evaluate(&[0.5]), Some(vec![1.]));
    }

    /// A damaged function gives no color or a color from the values it has. It never panics and
    /// never costs more than its size.
    #[test]
    fn damaged_functions_are_bounded() {
        let mut doc = Document::with_version("1.7");
        let ramp = |domain: Vec<Object>| {
            Object::Dictionary(dictionary! {
                "FunctionType" => 2, "Domain" => domain, "C0" => vec![0.into()], "C1" => vec![1.into()], "N" => 1
            })
        };
        // The limits of the domain are the wrong way round, or missing.
        let reversed = ramp(vec![1.into(), 0.into()]);
        assert_eq!(evaluate(&doc, &reversed, &[0.5]), Some(vec![0.5]));
        assert_eq!(evaluate(&doc, &ramp(vec![]), &[0.5]), Some(vec![0.5]));
        let stitched = Object::Dictionary(dictionary! {
            "FunctionType" => 3, "Domain" => Vec::<Object>::new(), "Bounds" => Vec::<Object>::new(),
            "Encode" => vec![0.into(), 1.into()], "Functions" => vec![ramp(vec![0.into(), 1.into()])]
        });
        assert_eq!(evaluate(&doc, &stitched, &[0.5]), Some(vec![0.5]));

        // A list of functions that holds itself 100 times would take 100^8 steps.
        let id = doc.new_object_id();
        doc.set_object(id, vec![Object::Reference(id); 100]);
        let list = Object::Reference(id);
        assert_eq!(evaluate(&doc, &list, &[0.5]), None);

        // The sample table is larger than any address, so there is no sample to read.
        let size: Vec<Object> = vec![i64::MAX.into(), i64::MAX.into()];
        let sampled = Object::from(lopdf::Stream::new(
            dictionary! {
                "FunctionType" => 0, "BitsPerSample" => 32, "Range" => vec![0.into(), 1.into()],
                "Domain" => vec![0.into(), 1.into(), 0.into(), 1.into()],
                "Size" => size
            },
            vec![0; 64],
        ));
        assert_eq!(evaluate(&doc, &sampled, &[1., 1.]), None);

        let calculator = |program: &str| {
            let dict = dictionary! {
                "FunctionType" => 4, "Domain" => vec![0.into(), 1.into()], "Range" => vec![0.into(), 1.into()]
            };
            let stream = lopdf::Stream::new(dict, program.as_bytes().to_vec());
            evaluate(&doc, &Object::from(stream), &[0.5])
        };
        // The smallest integer has no positive counterpart, and dividing it by -1 overflows.
        let least = i64::MIN;
        assert_eq!(calculator(&format!("{{{least} -1 idiv}}")), None);
        assert_eq!(calculator(&format!("{{{least} -1 mod}}")), None);
        assert_eq!(
            calculator(&format!("{{{least} neg}}")),
            Some(vec![2f64.powi(63)])
        );
        assert_eq!(
            calculator(&format!("{{{least} abs}}")),
            Some(vec![2f64.powi(63)])
        );
        assert_eq!(calculator("{1 4294967296 bitshift}"), Some(vec![0.]));
        assert_eq!(
            calculator(&format!("{{-8 {least} bitshift}}")),
            Some(vec![-1.])
        );
        // These are not numbers in the language.
        assert_eq!(calculator("{nan}"), None);
        assert_eq!(calculator("{infinity}"), None);
        // Each step doubles the stack. Without a limit, 40 steps need terabytes.
        let doubling: String = (0..40).map(|n| format!("{} copy ", 1u64 << n)).collect();
        assert_eq!(calculator(&format!("{{{doubling}}}")), None);
    }

    #[test]
    fn postscript_calculator_functions() {
        let doc = Document::with_version("1.7");
        let f = |program: &str, outputs: usize| {
            Object::from(lopdf::Stream::new(
                dictionary! {
                    "FunctionType" => 4,
                    "Domain" => vec![0.into(), 1.into(), 0.into(), 1.into()],
                    "Range" => (0..2 * outputs).map(|i| (i % 2) as i64).map(Object::from).collect::<Vec<_>>()
                },
                program.as_bytes().to_vec(),
            ))
        };
        assert_eq!(
            evaluate(&doc, &f("{0 0}", 4), &[0.25, 0.5]),
            Some(vec![0.25, 0.5, 0., 0.])
        );
        assert_eq!(
            evaluate(&doc, &f("{exch 0 0 4 1 roll}", 4), &[0.25, 0.5]),
            Some(vec![0., 0.5, 0.25, 0.])
        );
        let branch = f("{pop dup 0.5 gt {1 sub neg} {2 mul} ifelse}", 1);
        assert_eq!(evaluate(&doc, &branch, &[0.75, 0.]), Some(vec![0.25]));
        assert_eq!(evaluate(&doc, &branch, &[0.25, 0.]), Some(vec![0.5]));
        assert_eq!(evaluate(&doc, &f("{add 3 index}", 1), &[1., 2.]), None);
        assert_eq!(evaluate(&doc, &f("{add {pop} if}", 1), &[0., 0.]), None);
        // Only a word that is reached counts, and a comment is not one.
        let unknown = f("{pop dup 0.5 gt {what} {2 mul} ifelse % twice\n}", 1);
        assert_eq!(evaluate(&doc, &unknown, &[0.25, 0.]), Some(vec![0.5]));
        assert_eq!(evaluate(&doc, &unknown, &[0.75, 0.]), None);
        // Blocks need an operator, and the braces of a deep file no stack.
        assert_eq!(evaluate(&doc, &f("{pop {1}}", 1), &[0., 0.]), None);
        let deep = "{".repeat(8000) + &"}".repeat(8000);
        assert_eq!(evaluate(&doc, &f(&deep, 1), &[0., 0.]), None);
    }

    #[test]
    fn stitched_functions() {
        let doc = Document::with_version("1.7");
        let level = |value: f64| -> Object {
            dictionary! {
                "FunctionType" => 2, "Domain" => vec![0.into(), 1.into()], "N" => 1,
                "C0" => vec![value.into()], "C1" => vec![(value + 1.).into()]
            }
            .into()
        };
        let stitched = |bounds: [f64; 2], x| {
            let stitched = dictionary! {
                "FunctionType" => 3, "Domain" => vec![0.into(), 1.into()],
                "Functions" => vec![level(10.), level(20.), level(30.)],
                "Bounds" => bounds.map(Object::from).to_vec(),
                "Encode" => [0, 1, 1, 0, 0, 1].map(Object::from).to_vec()
            };
            evaluate(&doc, &stitched.into(), &[x])
        };
        assert_eq!(stitched([0.25, 0.5], 0.125), Some(vec![10.5]));
        assert_eq!(stitched([0.25, 0.5], 0.25), Some(vec![21.]));
        assert_eq!(stitched([0.25, 0.5], 1.), Some(vec![31.]));
        // Bounds in the wrong order: the first one above the input decides.
        assert_eq!(stitched([0.75, 0.25], 0.5), Some(vec![10. + 0.5 / 0.75]));
        assert_eq!(stitched([0.75, 0.25], 0.75), Some(vec![30. + 0.5 / 0.75]));
    }

    #[test]
    fn sampled_functions() {
        let doc = Document::with_version("1.7");
        let sampled = |bits: i64, size: &[i64], samples: &[u8], input: &[f64]| {
            let limits = [0, 1].repeat(size.len()).into_iter().map(Object::from);
            let dict = dictionary! {
                "FunctionType" => 0, "BitsPerSample" => bits, "Domain" => limits.collect::<Vec<_>>(),
                "Range" => vec![0.into(), 255.into()],
                "Size" => size.iter().map(|&s| s.into()).collect::<Vec<Object>>()
            };
            evaluate(&doc, &Stream::new(dict, samples.to_vec()).into(), input)
        };
        assert_eq!(sampled(8, &[3], &[0, 10, 30], &[0.75]), Some(vec![20.]));
        // The first input changes fastest.
        let square = [0, 10, 20, 30];
        assert_eq!(sampled(8, &[2, 2], &square, &[1., 0.]), Some(vec![10.]));
        assert_eq!(sampled(8, &[2, 2], &square, &[0.5, 0.5]), Some(vec![15.]));
        // Samples follow each other without padding.
        assert_eq!(sampled(12, &[2], &[0, 0x0f, 0xff], &[1.]), Some(vec![255.]));
        assert_eq!(sampled(4, &[3], &[0x0f, 0], &[0.5]), Some(vec![255.]));
        // Too few samples, and a size that no function has.
        assert_eq!(sampled(8, &[3], &[0, 10], &[1.]), None);
        assert_eq!(sampled(7, &[3], &[0, 10, 30], &[0.]), None);
    }
}
