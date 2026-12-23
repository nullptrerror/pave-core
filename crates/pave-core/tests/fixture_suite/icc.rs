// Copyright 2026 Matias Miranda Noriega (NullPtrError)
// SPDX-License-Identifier: MPL-2.0

//! Small ICC profiles, written from ICC.1:2010.

/// A tag of a profile: its name and its data.
pub type Tag = (&'static [u8; 4], Vec<u8>);

/// The white point of the profile connection space.
pub const D50: [f64; 3] = [0.9642, 1., 0.8249];

/// A profile for colours in `space` (`GRAY`, `RGB `, `CMYK`) that lead to `connection` (`XYZ `,
/// `Lab `).
pub fn profile(space: &[u8; 4], connection: &[u8; 4], tags: &[Tag]) -> Vec<u8> {
    let mut data = vec![0; 128];
    data[8] = 4;
    data[12..16].copy_from_slice(b"mntr");
    data[16..20].copy_from_slice(space);
    data[20..24].copy_from_slice(connection);
    data[36..40].copy_from_slice(b"acsp");
    data[68..80].copy_from_slice(&fixed(&D50));
    data.extend((tags.len() as u32).to_be_bytes());
    let mut start = data.len() + 12 * tags.len();
    for (name, tag) in tags {
        data.extend_from_slice(*name);
        data.extend((start as u32).to_be_bytes());
        data.extend((tag.len() as u32).to_be_bytes());
        start += tag.len().next_multiple_of(4);
    }
    for (_, tag) in tags {
        data.extend(tag);
        data.resize(data.len().next_multiple_of(4), 0);
    }
    let size = data.len() as u32;
    data[..4].copy_from_slice(&size.to_be_bytes());
    data
}

fn fixed(numbers: &[f64]) -> Vec<u8> {
    let numbers = numbers.iter().map(|v| (v * 65536.).round() as i32);
    numbers.flat_map(i32::to_be_bytes).collect()
}

fn typed(name: &[u8; 4], rest: &[u8]) -> Vec<u8> {
    [name, &[0; 4], rest].concat()
}

fn wide(values: &[u16]) -> Vec<u8> {
    values.iter().flat_map(|v| v.to_be_bytes()).collect()
}

pub fn xyz(color: [f64; 3]) -> Vec<u8> {
    typed(b"XYZ ", &fixed(&color))
}

/// A `curveType` that is only a power.
pub fn power(gamma: f64) -> Vec<u8> {
    let gamma = (gamma * 256.).round() as u16;
    typed(
        b"curv",
        &[&1u32.to_be_bytes()[..], &gamma.to_be_bytes()].concat(),
    )
}

/// A `curveType` with these points.
pub fn curve(points: &[u16]) -> Vec<u8> {
    let count = (points.len() as u32).to_be_bytes();
    typed(b"curv", &[&count[..], &wide(points)].concat())
}

/// A `parametricCurveType`.
pub fn formula(kind: u8, parameters: &[f64]) -> Vec<u8> {
    typed(
        b"para",
        &[&[0, kind, 0, 0][..], &fixed(parameters)].concat(),
    )
}

/// A profile with one curve for grey.
pub fn gray(curve: Vec<u8>) -> Vec<u8> {
    profile(b"GRAY", b"XYZ ", &[(b"kTRC", curve)])
}

/// A profile with the same curve for each component and these primaries.
pub fn rgb(curve: Vec<u8>, [r, g, b]: [[f64; 3]; 3]) -> Vec<u8> {
    let tags = [
        (b"rXYZ", xyz(r)),
        (b"gXYZ", xyz(g)),
        (b"bXYZ", xyz(b)),
        (b"rTRC", curve.clone()),
        (b"gTRC", curve.clone()),
        (b"bTRC", curve),
    ];
    profile(b"RGB ", b"XYZ ", &tags)
}

/// The primaries of Rec. ITU-R BT.2020 for the white point D50.
pub const WIDE_GAMUT: [[f64; 3]; 3] = [
    [0.6734, 0.2790, -0.0019],
    [0.1656, 0.6753, 0.0299],
    [0.1251, 0.0456, 0.7969],
];

/// CIELAB of each combination of full inks, the black one last. Much like coated paper.
pub fn ink([c, m, y, k]: [bool; 4]) -> [f64; 3] {
    let [l, a, b] = match (c, m, y) {
        (false, false, false) => [100., 0., 0.],
        (true, false, false) => [58., -38., -50.],
        (false, true, false) => [51., 75., -4.],
        (false, false, true) => [90., -5., 92.],
        (true, true, false) => [27., 20., -47.],
        (true, false, true) => [53., -68., 27.],
        (false, true, true) => [50., 68., 47.],
        (true, true, true) => [25., 0., 0.],
    };
    if k {
        [l * 0.16, a * 0.1, b * 0.1]
    } else {
        [l, a, b]
    }
}

/// The 16 combinations of full inks as a table: cyan varies slowest.
fn inks() -> impl Iterator<Item = [f64; 3]> {
    (0..16).map(|i| ink([i & 8, i & 4, i & 2, i & 1].map(|bit| bit != 0)))
}

/// `A2B0` of a CMYK profile as `lut16Type`, with its own way to write CIELAB.
pub fn ink_table_16() -> Vec<u8> {
    let mut data = vec![4, 3, 2, 0];
    data.extend(fixed(&[1., 0., 0., 0., 1., 0., 0., 0., 1.]));
    data.extend(wide(&[2, 2]));
    data.extend(wide(&[0, 65535].repeat(4)));
    let write = |v: f64| (v * 256.).round() as u16;
    let points = inks().flat_map(|[l, a, b]| [write(l * 2.55), write(a + 128.), write(b + 128.)]);
    data.extend(wide(&points.collect::<Vec<_>>()));
    data.extend(wide(&[0, 65535].repeat(3)));
    typed(b"mft2", &data)
}

/// The same as `lut8Type`.
pub fn ink_table_8() -> Vec<u8> {
    let line: Vec<u8> = (0..=255).collect();
    let mut data = vec![4, 3, 2, 0];
    data.extend(fixed(&[1., 0., 0., 0., 1., 0., 0., 0., 1.]));
    data.extend(line.repeat(4));
    let write = |v: f64| v.round() as u8;
    data.extend(inks().flat_map(|[l, a, b]| [write(l * 2.55), write(a + 128.), write(b + 128.)]));
    data.extend(line.repeat(3));
    typed(b"mft1", &data)
}

/// The same as `lutAToBType`.
pub fn ink_table_curves() -> Vec<u8> {
    let line = curve(&[]);
    let (outputs, inputs) = (line.repeat(3), line.repeat(4));
    let mut table = [[2; 4].as_slice(), &[0; 12], &[2, 0, 0, 0]].concat();
    let write = |v: f64| (v * 257.).round() as u16;
    let points = inks().flat_map(|[l, a, b]| [write(l * 2.55), write(a + 128.), write(b + 128.)]);
    table.extend(wide(&points.collect::<Vec<_>>()));
    let start = 32;
    let table_at = start + outputs.len();
    let inputs_at = table_at + table.len();
    let mut data = vec![4, 3, 0, 0];
    for offset in [start, 0, 0, table_at, inputs_at] {
        data.extend((offset as u32).to_be_bytes());
    }
    typed(b"mAB ", &[data, outputs, table, inputs].concat())
}

pub fn cmyk(table: Vec<u8>) -> Vec<u8> {
    profile(b"CMYK", b"Lab ", &[(b"A2B0", table)])
}
