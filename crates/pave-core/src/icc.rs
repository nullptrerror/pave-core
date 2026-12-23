// Copyright 2026 Matias Miranda Noriega (NullPtrError)
// SPDX-License-Identifier: MPL-2.0

//! Colours in the space of an embedded ICC profile as sRGB (ICC.1:2010; ISO 32000-1, 8.6.5.5).
//!
//! A profile says how to get from its components to the profile connection space, CIE XYZ or
//! CIELAB with the white point D50. It does so with a curve for grey, with three curves and a
//! matrix, or with a table that has a colour for each point of a grid. The table for the relative
//! colorimetric intent comes first, because that is the intent of a page that names none
//! (ISO 32000-1, Table 52).

use crate::color::{lab_to_xyz, xyz_to_srgb, Rgb, D50};
use crate::hooks::ColorTransform;
use crate::pdf_utils::decompress_stream_or_raw;
use lopdf::Stream;

/// Bytes read of one profile. Real ones for CMYK have up to about 3 MiB.
const MAX_BYTES: usize = 16 << 20;
/// So many bytes a profile may have in any case.
const SMALL: usize = 4 << 10;
/// How many times as long as its stream a larger profile may be. This keeps many small streams from
/// taking much memory. The most that a real one compresses to is a sixth, most of them to a half.
const MAX_RATIO: usize = 16;

/// How far a profile may be off sRGB to be taken for it.
const SRGB_TOLERANCE: f64 = 1. / 255.;

#[derive(Debug)]
pub struct Profile {
    components: usize,
    model: Model,
}

#[derive(Debug)]
enum Model {
    Gray {
        curve: Curve,
        /// The curve gives the lightness of CIELAB instead of the luminance.
        is_lightness: bool,
    },
    Matrix {
        curves: [Curve; 3],
        /// The colour in XYZ of each component.
        colorants: [[f64; 3]; 3],
    },
    Table(Box<Table>),
}

#[derive(Debug)]
enum Curve {
    /// The function types of `parametricCurveType`, all as the most general one:
    /// `(ax + b)^g + e` from `d` on, and `cx + f` below.
    Formula {
        g: f64,
        a: f64,
        b: f64,
        c: f64,
        d: f64,
        e: f64,
        f: f64,
    },
    /// Values at equal distances from 0 to 1.
    Points(Vec<f32>),
}

/// The connection space of a table, and how its colours are written.
#[derive(Debug)]
enum Connection {
    Xyz,
    /// The factor to the usual writing: 16 bits had another one at first.
    Lab(f64),
}

#[derive(Debug)]
struct Table {
    input: Vec<Curve>,
    /// The points of the grid in each dimension. The last one varies fastest.
    grid: Vec<usize>,
    /// Three values for each point, of two bytes each if `is_wide`.
    points: Vec<u8>,
    is_wide: bool,
    /// Curves and a matrix with an offset after the grid.
    matrix: Option<([Curve; 3], [f64; 12])>,
    output: [Curve; 3],
    connection: Connection,
}

/// The bytes of a profile, read without ever going past the end.
#[derive(Clone, Copy)]
struct Bytes<'a>(&'a [u8]);

impl<'a> Bytes<'a> {
    fn from(self, start: usize) -> Option<Self> {
        self.0.get(start..).map(Self)
    }

    fn part(self, start: usize, length: usize) -> Option<&'a [u8]> {
        self.0.get(start..start.checked_add(length)?)
    }

    fn array<const N: usize>(self, at: usize) -> Option<[u8; N]> {
        self.part(at, N)?.try_into().ok()
    }

    fn u8(self, at: usize) -> Option<usize> {
        self.0.get(at).map(|&byte| byte.into())
    }

    fn u16(self, at: usize) -> Option<usize> {
        self.array(at).map(|bytes| u16::from_be_bytes(bytes).into())
    }

    fn u32(self, at: usize) -> Option<usize> {
        usize::try_from(u32::from_be_bytes(self.array(at)?)).ok()
    }

    /// An `s15Fixed16Number`.
    fn fixed(self, at: usize) -> Option<f64> {
        Some(f64::from(i32::from_be_bytes(self.array(at)?)) / 65536.)
    }

    fn fixed_array<const N: usize>(self, at: usize) -> Option<[f64; N]> {
        let mut numbers = [0.; N];
        for (i, number) in numbers.iter_mut().enumerate() {
            *number = self.fixed(at + 4 * i)?;
        }
        Some(numbers)
    }

    /// The data of a tag.
    fn tag(self, name: &[u8; 4]) -> Option<Self> {
        /// More than any version of the standard defines.
        const MOST_TAGS: usize = 256;
        let count = self.u32(128)?.min(MOST_TAGS);
        let mut entries = (0..count).map(|i| 132 + 12 * i);
        let entry = entries.find(|&at| self.part(at, 4) == Some(name))?;
        let (start, length) = (self.u32(entry + 4)?, self.u32(entry + 8)?);
        self.part(start, length).map(Self)
    }
}

impl Curve {
    const LINE: Curve = Curve::power(1.);

    const fn power(g: f64) -> Self {
        Curve::Formula {
            g,
            a: 1.,
            b: 0.,
            c: 0.,
            d: 0.,
            e: 0.,
            f: 0.,
        }
    }

    /// A `curveType` or `parametricCurveType`, and how many bytes it takes.
    fn read(data: Bytes) -> Option<(Self, usize)> {
        match data.part(0, 4)? {
            b"curv" => {
                let count = data.u32(8)?;
                let curve = match count {
                    0 => Curve::LINE,
                    1 => Curve::power(data.u16(12)? as f64 / 256.),
                    _ => Curve::points(data.part(12, count.checked_mul(2)?)?, true)?,
                };
                Some((curve, 12 + 2 * count))
            }
            b"para" => {
                let kind = data.u16(8)?;
                let count = *[1, 3, 4, 5, 7].get(kind)?;
                let mut p = [0.; 7];
                for (i, parameter) in p[..count].iter_mut().enumerate() {
                    *parameter = data.fixed(12 + 4 * i)?;
                }
                let [g, a, b, c, d, e, f] = p;
                // Where the power starts, if the type does not say so.
                let zero = if a == 0. { 0. } else { -b / a };
                let formula = |c, d, e, f| Curve::Formula {
                    g,
                    a,
                    b,
                    c,
                    d,
                    e,
                    f,
                };
                let curve = match kind {
                    0 => Curve::power(g),
                    1 => formula(0., zero, 0., 0.),
                    2 => formula(0., zero, c, c),
                    3 => formula(c, d, 0., 0.),
                    _ => formula(c, d, e, f),
                };
                Some((curve, 12 + 4 * count))
            }
            _ => None,
        }
    }

    fn points(bytes: &[u8], is_wide: bool) -> Option<Self> {
        let points: Vec<f32> = if is_wide {
            let pairs = bytes.as_chunks::<2>().0.iter();
            pairs
                .map(|&pair| f32::from(u16::from_be_bytes(pair)) / 65535.)
                .collect()
        } else {
            bytes.iter().map(|&byte| f32::from(byte) / 255.).collect()
        };
        (points.len() > 1).then_some(Curve::Points(points))
    }

    /// `N` curves one after another, each at a multiple of four bytes.
    fn list(data: Bytes, count: usize) -> Option<Vec<Self>> {
        let mut at = 0;
        let mut curves = Vec::new();
        for _ in 0..count {
            let (curve, length) = Self::read(data.from(at)?)?;
            curves.push(curve);
            at += length.next_multiple_of(4);
        }
        Some(curves)
    }

    fn three(data: Bytes) -> Option<[Self; 3]> {
        Self::list(data, 3)?.try_into().ok()
    }

    fn at(&self, x: f64) -> f64 {
        let x = x.clamp(0., 1.);
        let y = match self {
            &Curve::Formula {
                g,
                a,
                b,
                c,
                d,
                e,
                f,
            } => {
                if x >= d {
                    (a * x + b).max(0.).powf(g) + e
                } else {
                    c * x + f
                }
            }
            Curve::Points(points) => {
                let place = x * (points.len() - 1) as f64;
                let first = (place as usize).min(points.len() - 2);
                let part = place - first as f64;
                f64::from(points[first]) * (1. - part) + f64::from(points[first + 1]) * part
            }
        };
        if y.is_finite() {
            y.clamp(0., 1.)
        } else {
            0.
        }
    }
}

impl Table {
    fn read(data: Bytes, components: usize, is_lab: bool) -> Option<Self> {
        if data.u8(8)? != components || data.u8(9)? != 3 {
            return None;
        }
        match data.part(0, 4)? {
            b"mft1" => Self::read_plain(data, components, is_lab, false),
            b"mft2" => Self::read_plain(data, components, is_lab, true),
            b"mAB " => Self::read_curves(data, components, is_lab),
            _ => None,
        }
    }

    /// `lut8Type` or `lut16Type`.
    fn read_plain(data: Bytes, components: usize, is_lab: bool, is_wide: bool) -> Option<Self> {
        let grid = vec![data.u8(10)?; components];
        // The matrix is for profiles that start from XYZ.
        let (inputs, outputs, mut at) = if is_wide {
            (data.u16(48)?, data.u16(50)?, 52)
        } else {
            (256, 256, 48)
        };
        let width = 1 + usize::from(is_wide);
        let mut next = |count: usize| {
            let part = data.part(at, count.checked_mul(width)?)?;
            at += part.len();
            Some(part)
        };
        let mut input = Vec::new();
        for _ in 0..components {
            input.push(Curve::points(next(inputs)?, is_wide)?);
        }
        let points = next(points_of(&grid)?)?.to_vec();
        let mut output = Vec::new();
        for _ in 0..3 {
            output.push(Curve::points(next(outputs)?, is_wide)?);
        }
        let first_lab = 65535. / 65280.;
        Some(Self {
            input,
            grid,
            points,
            is_wide,
            matrix: None,
            output: output.try_into().ok()?,
            connection: if is_lab {
                Connection::Lab(if is_wide { first_lab } else { 1. })
            } else {
                Connection::Xyz
            },
        })
    }

    /// `lutAToBType`.
    fn read_curves(data: Bytes, components: usize, is_lab: bool) -> Option<Self> {
        let part = |entry: usize| match data.u32(entry)? {
            0 => None,
            start => data.from(start),
        };
        let matrix = match (part(16), part(20)) {
            (Some(matrix), Some(curves)) => {
                Some((Curve::three(curves)?, matrix.fixed_array::<12>(0)?))
            }
            _ => None,
        };
        let (input, grid, points, is_wide) = match part(24) {
            Some(table) => {
                let grid: Option<Vec<_>> = (0..components).map(|i| table.u8(i)).collect();
                let grid = grid?;
                let width = table.u8(16)?;
                if !(1..=2).contains(&width) {
                    return None;
                }
                let points = table.part(20, points_of(&grid)?.checked_mul(width)?)?;
                let input = Curve::list(part(28)?, components)?;
                (input, grid, points.to_vec(), width == 2)
            }
            // Three components may do without a grid.
            None if components == 3 => (Vec::new(), Vec::new(), Vec::new(), false),
            None => return None,
        };
        Some(Self {
            input,
            grid,
            points,
            is_wide,
            matrix,
            output: Curve::three(part(12)?)?,
            connection: if is_lab {
                Connection::Lab(1.)
            } else {
                Connection::Xyz
            },
        })
    }

    fn point(&self, index: usize) -> [f64; 3] {
        std::array::from_fn(|i| {
            let at = 3 * index + i;
            if self.is_wide {
                let pair = [self.points[2 * at], self.points[2 * at + 1]];
                f64::from(u16::from_be_bytes(pair)) / 65535.
            } else {
                f64::from(self.points[at]) / 255.
            }
        })
    }

    /// The colour between the points of the grid, from all corners of the cell around it.
    fn look_up(&self, components: &[f64]) -> [f64; 3] {
        // The corners so far, each with its share.
        let mut corners = [(0, 1.); 16];
        let mut count = 1;
        for ((curve, &size), &component) in self.input.iter().zip(&self.grid).zip(components) {
            let place = curve.at(component) * (size - 1) as f64;
            let first = (place as usize).min(size - 2);
            let part = place - first as f64;
            for i in 0..count {
                let (index, share) = corners[i];
                corners[i] = (index * size + first, share * (1. - part));
                corners[count + i] = (index * size + first + 1, share * part);
            }
            count *= 2;
        }
        let mut color = [0.; 3];
        for &(index, share) in corners[..count].iter().filter(|(_, share)| *share > 0.) {
            let point = self.point(index);
            for (sum, value) in color.iter_mut().zip(point) {
                *sum += share * value;
            }
        }
        color
    }

    fn to_rgb(&self, components: &[f64]) -> Rgb {
        let mut color = if self.grid.is_empty() {
            std::array::from_fn(|i| components[i])
        } else {
            self.look_up(components)
        };
        if let Some((curves, m)) = &self.matrix {
            let v: [f64; 3] = std::array::from_fn(|i| curves[i].at(color[i]));
            color = std::array::from_fn(|i| {
                m[3 * i] * v[0] + m[3 * i + 1] * v[1] + m[3 * i + 2] * v[2] + m[9 + i]
            });
        }
        let [x, y, z] = std::array::from_fn(|i| self.output[i].at(color[i]));
        let xyz = match self.connection {
            // 1.0 is written as 0x8000 of 0xFFFF.
            Connection::Xyz => [x, y, z].map(|v| v * (65535. / 32768.)),
            Connection::Lab(factor) => {
                let ab = |v: f64| v * 255. * factor - 128.;
                lab_to_xyz([(x * 100. * factor).min(100.), ab(y), ab(z)], &D50)
            }
        };
        xyz_to_srgb(xyz, &D50)
    }
}

/// The values of a grid with three for each point. At least two points are in each dimension.
fn points_of(grid: &[usize]) -> Option<usize> {
    let mut sizes = grid.iter();
    sizes.try_fold(3usize, |all, &size| {
        all.checked_mul(size).filter(|_| size > 1)
    })
}

impl Profile {
    /// The profile in a stream for colours with so many components, if it can be used.
    pub fn from_stream(stream: &Stream, components: usize) -> Option<Self> {
        let most = (stream.content.len().saturating_mul(MAX_RATIO)).clamp(SMALL, MAX_BYTES);
        Self::read(&decompress_stream_or_raw(stream, most), components)
    }

    pub fn read(bytes: &[u8], components: usize) -> Option<Self> {
        let bytes = Bytes(bytes);
        let space: &[u8; 4] = match components {
            1 => b"GRAY",
            3 => b"RGB ",
            4 => b"CMYK",
            _ => return None,
        };
        if bytes.part(36, 4)? != b"acsp" || bytes.part(16, 4)? != space {
            return None;
        }
        let is_lab = match bytes.part(20, 4)? {
            b"Lab " => true,
            b"XYZ " => false,
            _ => return None,
        };
        let mut tables = [b"A2B1", b"A2B0"].into_iter();
        let table = tables.find_map(|name| Table::read(bytes.tag(name)?, components, is_lab));
        let curve = |name| Some(Curve::read(bytes.tag(name)?)?.0);
        let model = match (table, components) {
            (Some(table), _) => Model::Table(Box::new(table)),
            (None, 1) => Model::Gray {
                curve: curve(b"kTRC")?,
                is_lightness: is_lab,
            },
            (None, 3) => {
                let colorant = |name| {
                    let tag = bytes.tag(name).filter(|t| t.part(0, 4) == Some(b"XYZ "))?;
                    tag.fixed_array::<3>(8)
                };
                Model::Matrix {
                    curves: [curve(b"rTRC")?, curve(b"gTRC")?, curve(b"bTRC")?],
                    colorants: [colorant(b"rXYZ")?, colorant(b"gXYZ")?, colorant(b"bXYZ")?],
                }
            }
            _ => return None,
        };
        Some(Self { components, model })
    }

    pub fn to_rgb(&self, components: &[f64]) -> Rgb {
        let mut color = [0.; 4];
        for (color, component) in color.iter_mut().zip(components) {
            *color = component.clamp(0., 1.);
        }
        match &self.model {
            Model::Gray {
                curve,
                is_lightness,
            } => {
                let value = curve.at(color[0]);
                let xyz = if *is_lightness {
                    lab_to_xyz([100. * value, 0., 0.], &D50)
                } else {
                    D50.map(|white| white * value)
                };
                xyz_to_srgb(xyz, &D50)
            }
            Model::Matrix { curves, colorants } => {
                let v: [f64; 3] = std::array::from_fn(|i| curves[i].at(color[i]));
                let xyz = std::array::from_fn(|i| (0..3).map(|k| colorants[k][i] * v[k]).sum());
                xyz_to_srgb(xyz, &D50)
            }
            Model::Table(table) => table.to_rgb(&color[..self.components]),
        }
    }

    /// Whether the profile makes hardly a difference to sRGB, as most of them do.
    pub fn is_srgb(&self) -> bool {
        const STEPS: usize = 8;
        let is_same = |color: &[f64], expected: Rgb| {
            let rgb = self.to_rgb(color);
            (rgb.iter().zip(expected)).all(|(a, b)| (a - b).abs() <= SRGB_TOLERANCE)
        };
        let step = |i: usize| i as f64 / STEPS as f64;
        match self.components {
            1 => (0..=4 * STEPS).all(|i| is_same(&[step(i) / 4.], [step(i) / 4.; 3])),
            3 => (0..(STEPS + 1).pow(3)).all(|i| {
                let color = [i / 81, i / 9 % 9, i % 9].map(step);
                is_same(&color, color)
            }),
            _ => false,
        }
    }
}

impl ColorTransform for Profile {
    fn eval8(&self, input: &[u8]) -> [u8; 3] {
        let mut color = [0.; 4];
        for (color, &byte) in color.iter_mut().zip(input) {
            *color = f64::from(byte) / 255.;
        }
        self.to_rgb(&color).map(|v| (v * 255.).round() as u8)
    }

    fn eval(&self, input: &[f64]) -> Rgb {
        self.to_rgb(input)
    }

    fn cost(&self) -> u64 {
        match &self.model {
            Model::Table(table) => 3 << table.grid.len(),
            _ => 3,
        }
    }
}
