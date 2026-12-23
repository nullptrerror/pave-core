// Copyright 2026 Matias Miranda Noriega (NullPtrError)
// SPDX-License-Identifier: MPL-2.0

//! The meshes of shadings: triangles (types 4 and 5) and patches with curved sides (types 6 and
//! 7), from ISO 32000-1, 8.7.4.5.5 to 8.7.4.5.8.

use crate::pdf_utils::{decompress_stream, get_array, get_dict_entry, get_number, resolve};
use lopdf::{Dictionary, Document, Stream};

/// Decoded data of a mesh. This is enough for `MAX_NUMBERS`.
const MAX_BYTES: usize = 6 << 20;
/// Coordinates and colour components of all corners and control points of a mesh.
const MAX_NUMBERS: usize = 1 << 20;
/// Each patch is taken for this many flat parts in both directions.
const PARTS: usize = 10;

type Point = [f64; 2];
/// The left, lower, right and upper side.
type Area = [f32; 4];

const NOWHERE: Area = [
    f32::INFINITY,
    f32::INFINITY,
    f32::NEG_INFINITY,
    f32::NEG_INFINITY,
];

#[derive(Debug)]
pub struct Mesh {
    pieces: Pieces,
    /// The colours of all corners, one after another, with `components` numbers each.
    colors: Vec<f32>,
    components: usize,
    /// The areas of the pieces as a tree. The parts of node `n` are the nodes `2 * n` and
    /// `2 * n + 1`, and the second half are the pieces.
    areas: Vec<Area>,
}

#[derive(Debug)]
enum Pieces {
    Triangles {
        points: Vec<[f32; 2]>,
        corners: Vec<[u32; 3]>,
    },
    Patches(Vec<Patch>),
}

#[derive(Debug, Clone)]
struct Patch {
    /// The control points in the order of a type 7 shading: around the border, then the inner ones.
    points: [[f32; 2]; 16],
    /// Which colours the corners have. They are the control points 0, 3, 6 and 9.
    corners: [u32; 4],
}

impl Mesh {
    /// Reads the mesh of a shading with the type `kind`, whose corners have a colour of `components`
    /// numbers. `None` if it is damaged or too large.
    pub fn read(doc: &Document, stream: &Stream, kind: i64, components: usize) -> Option<Self> {
        let data = decompress_stream(stream, MAX_BYTES)?;
        let mut reader = Reader::new(doc, &stream.dict, &data, components)?;
        let pieces = match kind {
            4 => reader.free_triangles(),
            5 => {
                let row = get_dict_entry(doc, &stream.dict, b"VerticesPerRow")?;
                reader.lattice(usize::try_from(row.as_i64().ok()?).ok()?)
            }
            6 => reader.patches(12),
            7 => reader.patches(16),
            _ => None,
        }?;
        let areas = tree(&pieces.areas());
        (areas.len() > 1).then_some(Self {
            pieces,
            colors: reader.colors,
            components,
            areas,
        })
    }

    /// Its size in memory.
    pub fn bytes(&self) -> usize {
        size_of_val(&self.areas[..])
            + size_of_val(&self.colors[..])
            + match &self.pieces {
                Pieces::Triangles { points, corners } => {
                    size_of_val(&points[..]) + size_of_val(&corners[..])
                }
                Pieces::Patches(patches) => size_of_val(&patches[..]),
            }
    }

    /// The colour at a point, if the mesh covers it. That is the one that is painted last. `spend`
    /// counts the work and says whether there is any left.
    pub fn color_at(&self, at: Point, spend: &impl Fn(usize) -> bool) -> Option<Vec<f64>> {
        let pieces = self.areas.len() / 2;
        let mut open = vec![1];
        while let Some(node) = open.pop() {
            if !spend(1) {
                return None;
            }
            let [left, lower, right, upper] = self.areas[node].map(f64::from);
            if at[0] < left || at[0] > right || at[1] < lower || at[1] > upper {
                continue;
            }
            match node.checked_sub(pieces) {
                None => open.extend([2 * node, 2 * node + 1]),
                Some(piece) => {
                    if let Some(color) = self.color_in(piece, at, spend) {
                        return Some(color);
                    }
                }
            }
        }
        None
    }

    fn color_in(
        &self,
        piece: usize,
        at: Point,
        spend: &impl Fn(usize) -> bool,
    ) -> Option<Vec<f64>> {
        match &self.pieces {
            Pieces::Triangles { points, corners } => {
                let corners = corners[piece];
                let triangle = corners.map(|corner| points[corner as usize].map(f64::from));
                Some(self.mix(&corners, &shares(triangle, at)?))
            }
            Pieces::Patches(patches) => {
                spend(PARTS * PARTS);
                let patch = &patches[piece];
                let [u, v] = patch.place_of(at)?;
                let shares = [(1. - u) * (1. - v), (1. - u) * v, u * v, u * (1. - v)];
                Some(self.mix(&patch.corners, &shares))
            }
        }
    }

    /// The colour that has these shares of the colours of some corners.
    fn mix(&self, corners: &[u32], shares: &[f64]) -> Vec<f64> {
        let mut mixed = vec![0.; self.components];
        for (&corner, share) in corners.iter().zip(shares) {
            let color = &self.colors[corner as usize * self.components..];
            for (sum, value) in mixed.iter_mut().zip(color) {
                *sum += share * f64::from(*value);
            }
        }
        mixed
    }
}

/// The shares of the corners of a triangle in a point, if that is inside of it.
fn shares([a, b, c]: [Point; 3], at: Point) -> Option<[f64; 3]> {
    // Neighbours must not leave a gap between them.
    const OUTSIDE: f64 = -1e-6;
    let across = |p: Point, q: Point| (p[0] - a[0]) * (q[1] - a[1]) - (p[1] - a[1]) * (q[0] - a[0]);
    let size = across(b, c);
    if size == 0. {
        return None;
    }
    let (of_b, of_c) = (across(at, c) / size, across(b, at) / size);
    let shares = [1. - of_b - of_c, of_b, of_c];
    shares
        .iter()
        .all(|&share| share >= OUTSIDE)
        .then_some(shares)
}

/// The areas of some pieces and of all nodes above them.
fn tree(pieces: &[Area]) -> Vec<Area> {
    if pieces.is_empty() {
        return Vec::new();
    }
    let first = pieces.len().next_power_of_two();
    let mut areas = vec![NOWHERE; 2 * first];
    areas[first..first + pieces.len()].copy_from_slice(pieces);
    for node in (1..first).rev() {
        let [a, b] = [areas[2 * node], areas[2 * node + 1]];
        areas[node] = [
            a[0].min(b[0]),
            a[1].min(b[1]),
            a[2].max(b[2]),
            a[3].max(b[3]),
        ];
    }
    areas
}

fn area_of<'p>(points: impl IntoIterator<Item = &'p [f32; 2]>) -> Area {
    points.into_iter().fold(NOWHERE, |area, [x, y]| {
        [
            area[0].min(*x),
            area[1].min(*y),
            area[2].max(*x),
            area[3].max(*y),
        ]
    })
}

impl Pieces {
    fn areas(&self) -> Vec<Area> {
        match self {
            Pieces::Triangles { points, corners } => corners
                .iter()
                .map(|corners| area_of(corners.iter().map(|&corner| &points[corner as usize])))
                .collect(),
            // A patch is between its control points.
            Pieces::Patches(patches) => patches.iter().map(|p| area_of(&p.points)).collect(),
        }
    }
}

impl Patch {
    /// The control points by column and row, as places in `points`.
    const GRID: [[usize; 4]; 4] = [[0, 1, 2, 3], [11, 12, 13, 4], [10, 15, 14, 5], [9, 8, 7, 6]];

    /// Finds the inner control points of a type 6 patch, which only has a border. The surface
    /// between straight lines from side to side is a surface of type 7 with these points.
    fn fill(&mut self) {
        let border = self.points.map(|point| point.map(f64::from));
        let at = |column: usize, row: usize| border[Self::GRID[column][row]];
        for (column, row) in [(1, 1), (1, 2), (2, 1), (2, 2)] {
            let (u, v) = (column as f64 / 3., row as f64 / 3.);
            self.points[Self::GRID[column][row]] = [0, 1].map(|axis| {
                let across = (1. - u) * at(0, row)[axis] + u * at(3, row)[axis];
                let up = (1. - v) * at(column, 0)[axis] + v * at(column, 3)[axis];
                let lower = (1. - u) * at(0, 0)[axis] + u * at(3, 0)[axis];
                let upper = (1. - u) * at(0, 3)[axis] + u * at(3, 3)[axis];
                (across + up - (1. - v) * lower - v * upper) as f32
            });
        }
    }

    /// Where a point is on the surface, from 0 to 1 in both directions. If the patch folds over
    /// itself, the largest `v` counts, and then the largest `u`.
    fn place_of(&self, at: Point) -> Option<Point> {
        let part = |index: usize| index as f64 / PARTS as f64;
        let weights: [[f64; 4]; PARTS + 1] = std::array::from_fn(|index| {
            let (t, s) = (part(index), 1. - part(index));
            [s * s * s, 3. * t * s * s, 3. * t * t * s, t * t * t]
        });
        // A row of points for each step of `v`.
        let row = |v: usize| -> [Point; PARTS + 1] {
            let curve = Self::GRID.map(|column| {
                let mut sum = [0.; 2];
                for (point, weight) in column.iter().zip(weights[v]) {
                    let point = self.points[*point];
                    sum[0] += weight * f64::from(point[0]);
                    sum[1] += weight * f64::from(point[1]);
                }
                sum
            });
            weights.map(|weights| {
                let axis = |axis: usize| (0..4).map(|i| weights[i] * curve[i][axis]).sum();
                [axis(0), axis(1)]
            })
        };
        let mut upper = row(PARTS);
        for v in (0..PARTS).rev() {
            let lower = row(v);
            for u in (0..PARTS).rev() {
                let [a, b, c, d] = [lower[u], lower[u + 1], upper[u], upper[u + 1]];
                if let Some([_, of_c, of_d]) = shares([b, c, d], at) {
                    let along = 1. - of_c;
                    return Some([part(u) + along * part(1), part(v) + (of_c + of_d) * part(1)]);
                }
                if let Some([_, of_b, of_c]) = shares([a, b, c], at) {
                    return Some([part(u) + of_b * part(1), part(v) + of_c * part(1)]);
                }
            }
            upper = lower;
        }
        None
    }
}

/// Reads the numbers of a mesh, which can have any number of bits.
struct Reader<'d> {
    data: &'d [u8],
    /// The next bit.
    at: usize,
    flag_bits: usize,
    point_bits: usize,
    color_bits: usize,
    /// The least and the largest value of both coordinates and all colour components.
    ranges: Vec<[f64; 2]>,
    colors: Vec<f32>,
    /// How many more numbers there may be.
    room: usize,
}

impl<'d> Reader<'d> {
    fn new(doc: &Document, dict: &Dictionary, data: &'d [u8], components: usize) -> Option<Self> {
        let bits = |key: &[u8], most: usize| {
            let bits = get_dict_entry(doc, dict, key)?.as_i64().ok()?;
            usize::try_from(bits)
                .ok()
                .filter(|bits| (1..=most).contains(bits))
        };
        let ranges = get_array(doc, get_dict_entry(doc, dict, b"Decode")?)?;
        let ranges = ranges
            .iter()
            .map(|end| resolve(doc, end).and_then(get_number));
        let ranges: Vec<f64> = ranges.take(4 + 2 * components).collect::<Option<_>>()?;
        if components == 0 || ranges.len() < 4 + 2 * components {
            return None;
        }
        Some(Self {
            data,
            at: 0,
            // Type 5 has none.
            flag_bits: bits(b"BitsPerFlag", 8).unwrap_or(0),
            point_bits: bits(b"BitsPerCoordinate", 32)?,
            color_bits: bits(b"BitsPerComponent", 16)?,
            ranges: ranges.as_chunks::<2>().0.to_vec(),
            colors: Vec::new(),
            room: MAX_NUMBERS,
        })
    }

    fn number(&mut self, bits: usize) -> u32 {
        let mut number = 0u64;
        for _ in 0..bits {
            let byte = self.data.get(self.at / 8).copied().unwrap_or(0);
            number = number << 1 | u64::from(byte >> (7 - self.at % 8) & 1);
            self.at += 1;
        }
        number as u32
    }

    /// Whether there is data for this many control points and colours after a flag. `None` if there
    /// is, but for too many numbers.
    fn has(&mut self, points: usize, colors: usize) -> Option<bool> {
        let components = self.ranges.len() - 2;
        let bits =
            self.flag_bits + 2 * points * self.point_bits + colors * components * self.color_bits;
        if self.at + bits > 8 * self.data.len() {
            return Some(false);
        }
        self.room = self.room.checked_sub(2 * points + colors * components)?;
        Some(true)
    }

    fn scaled(&mut self, bits: usize, range: usize) -> f32 {
        let [least, most] = self.ranges[range];
        let share = f64::from(self.number(bits)) / ((1u64 << bits) - 1) as f64;
        (least + share * (most - least)) as f32
    }

    fn point(&mut self) -> [f32; 2] {
        [0, 1].map(|axis| self.scaled(self.point_bits, axis))
    }

    /// Reads a colour and returns its place in `colors`.
    fn color(&mut self) -> u32 {
        let components = self.ranges.len() - 2;
        let index = self.colors.len() / components;
        for component in 0..components {
            let value = self.scaled(self.color_bits, 2 + component);
            self.colors.push(value);
        }
        index as u32
    }

    /// A corner of a triangle. Each has a whole number of bytes.
    fn corner(&mut self, points: &mut Vec<[f32; 2]>) -> u32 {
        points.push(self.point());
        let color = self.color();
        self.at = self.at.next_multiple_of(8);
        color
    }

    fn free_triangles(&mut self) -> Option<Pieces> {
        if self.flag_bits == 0 {
            return None;
        }
        let (mut points, mut corners) = (Vec::new(), Vec::<[u32; 3]>::new());
        while self.has(1, 1)? {
            let flag = self.number(self.flag_bits) & 3;
            let next = self.corner(&mut points);
            corners.push(match (flag, corners.last()) {
                (0, _) => {
                    let mut others = [0; 2];
                    for other in &mut others {
                        if !self.has(1, 1)? {
                            // The last triangle is cut off.
                            return Some(Pieces::Triangles { points, corners });
                        }
                        self.number(self.flag_bits);
                        *other = self.corner(&mut points);
                    }
                    [next, others[0], others[1]]
                }
                (1, Some(&[_, b, c])) => [b, c, next],
                (2, Some(&[a, _, c])) => [a, c, next],
                _ => return None,
            });
        }
        Some(Pieces::Triangles { points, corners })
    }

    fn lattice(&mut self, row: usize) -> Option<Pieces> {
        self.flag_bits = 0;
        let mut points = Vec::new();
        while self.has(1, 1)? {
            self.corner(&mut points);
        }
        if row < 2 {
            return None;
        }
        let mut corners = Vec::new();
        for upper in row..points.len() / row * row {
            if upper % row != 0 {
                let [a, b, c, d] =
                    [upper - row - 1, upper - row, upper - 1, upper].map(|i| i as u32);
                corners.extend([[a, b, c], [b, c, d]]);
            }
        }
        Some(Pieces::Triangles { points, corners })
    }

    /// Patches with 12 or 16 control points. The first four can be a side of the patch before.
    fn patches(&mut self, count: usize) -> Option<Pieces> {
        let mut patches: Vec<Patch> = Vec::new();
        loop {
            // The flag says how much follows.
            let start = self.at;
            let flag = self.number(self.flag_bits) & 3;
            self.at = start;
            let known = if flag == 0 { 0 } else { 4 };
            if self.flag_bits == 0 || !self.has(count - known, 4 - known / 2)? {
                break;
            }
            self.number(self.flag_bits);
            let mut patch = Patch {
                points: [[0.; 2]; 16],
                corners: [0; 4],
            };
            if flag != 0 {
                let last = patches.last()?;
                let side = flag as usize;
                patch.corners[..2].copy_from_slice(&[side, side + 1].map(|i| last.corners[i % 4]));
                for (index, point) in patch.points[..4].iter_mut().enumerate() {
                    *point = last.points[(3 * side + index) % 12];
                }
            }
            for point in &mut patch.points[known..count] {
                *point = self.point();
            }
            for corner in &mut patch.corners[known / 2..] {
                *corner = self.color();
            }
            if count == 12 {
                patch.fill();
            }
            patches.push(patch);
        }
        Some(Pieces::Patches(patches))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use lopdf::dictionary;

    /// Some numbers without any order, the same in each run.
    fn random(seed: &mut u64) -> u64 {
        *seed = seed
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1_442_695_040_888_963_407);
        *seed >> 33
    }

    fn mesh(kind: i64, data: Vec<u8>, bits: [i64; 3]) -> Option<Mesh> {
        let entries = dictionary! {
            "BitsPerFlag" => bits[0], "BitsPerCoordinate" => bits[1], "BitsPerComponent" => bits[2],
            "VerticesPerRow" => 3,
            "Decode" => [0, 100, 0, 100, 0, 1].map(lopdf::Object::from).to_vec(),
        };
        Mesh::read(&Document::new(), &Stream::new(entries, data), kind, 1)
    }

    #[test]
    fn points_are_found_on_a_curved_patch() {
        let points = [
            [0., 0.],
            [10., 30.],
            [-10., 60.],
            [0., 90.],
            [30., 120.],
            [60., 70.],
            [90., 90.],
            [120., 60.],
            [80., 30.],
            [90., 0.],
            [60., 20.],
            [30., -20.],
        ];
        let mut patch = Patch {
            points: [[0.; 2]; 16],
            corners: [0, 1, 2, 3],
        };
        patch.points[..12].copy_from_slice(&points);
        patch.fill();
        // The sides are the curves through the points on them.
        for (at, place) in [
            ([0., 0.], [0., 0.]),
            ([90., 90.], [1., 1.]),
            ([0., 45.], [0., 0.5]),
        ] {
            let found = patch.place_of(at).expect("a place");
            let is_close = found.iter().zip(place).all(|(a, b)| (a - b).abs() < 0.01);
            assert!(is_close, "{at:?} is at {found:?}");
        }
        assert_eq!(patch.place_of([-9., 45.]), None);
    }

    /// The left half of the patch lies on its right half, which comes later.
    #[test]
    fn the_last_part_of_a_folded_patch_is_on_top() {
        let mut patch = Patch {
            points: [[0.; 2]; 16],
            corners: [0, 1, 2, 3],
        };
        for (column, x) in [0., 80., 80., 0.].into_iter().enumerate() {
            for row in 0..4 {
                patch.points[Patch::GRID[column][row]] = [x, row as f32 * 30.];
            }
        }
        let [u, v] = patch.place_of([30., 45.]).expect("a place");
        assert!(u > 0.5 && (v - 0.5).abs() < 0.01, "{u} {v}");
    }

    #[test]
    fn the_last_piece_is_on_top() {
        // Two triangles over the same area with the colours 0 and 1.
        let triangle = |color: u8| [[0, 0, 0, color], [0, 255, 0, color], [0, 0, 255, color]];
        let data = [triangle(0), triangle(255)].concat().concat();
        let mesh = mesh(4, data, [8, 8, 8]).expect("a mesh");
        assert_eq!(mesh.color_at([20., 20.], &|_| true), Some(vec![1.]));
        assert_eq!(mesh.color_at([80., 80.], &|_| true), None);
        assert_eq!(mesh.color_at([20., 20.], &|_| false), None);
    }

    /// Meshes of any data can be read and searched.
    #[test]
    fn damaged_meshes_are_harmless() {
        let mut seed = 7;
        let mut meshes = 0;
        for round in 0..4000 {
            let data = (0..random(&mut seed) % 200).map(|_| random(&mut seed) as u8);
            let data: Vec<u8> = data.collect();
            let mut bits = |most| 1 + (random(&mut seed) % most) as i64;
            let bits = [bits(9), bits(33), bits(17)];
            if let Some(mesh) = mesh(4 + round % 4, data, bits) {
                meshes += 1;
                for _ in 0..9 {
                    let at = [0; 2].map(|_| (random(&mut seed) % 100) as f64);
                    let color = mesh.color_at(at, &|_| true);
                    assert!(color.is_none_or(|c| (-0.01..=1.01).contains(&c[0])));
                }
            }
        }
        assert!(meshes > 1000, "{meshes}");
    }
}
