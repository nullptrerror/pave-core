// Copyright 2026 Matias Miranda Noriega (NullPtrError)
// SPDX-License-Identifier: MPL-2.0

//! Fill and stroke colours as sRGB triples (`0.0..=1.0`), resolved from the current PDF
//! colour space: device spaces, ICCBased (via optional `ScanHooks::build_icc_transform`),
//! CalGray/CalRGB, CIE L*a*b*, Indexed, and Separation/DeviceN through sampled (type 0),
//! exponential (type 2), stitching (type 3), or PostScript calculator (type 4) tint
//! transforms (ISO 32000-1, 8.6; `crate::function`). Patterns evaluate to `None`.

use crate::function::{within, Function, Functions, Kind};
use crate::hooks::{ColorTransform, DefaultHooks, ScanHooks};
use crate::pdf_utils::decompress_stream_or_raw;
use lopdf::{Dictionary, Document, Object};
use std::sync::Arc;

static DEFAULT_HOOKS: DefaultHooks = DefaultHooks;

pub type Rgb = [f64; 3];

/// Colorants of a DeviceN space (ISO 32000-1, Table C.1).
const MAX_COLORANTS: usize = 32;
/// Bytes of the table of an Indexed space: 256 colours of 32 colorants need an eighth of it.
const MAX_TABLE_BYTES: usize = 64 << 10;

#[derive(Clone, Debug)]
pub enum Space {
    Gray,
    Rgb,
    /// DeviceCMYK.
    Cmyk,
    /// Four-component ICCBased space with optional external ICC colour transform.
    IccCmyk(Option<Arc<dyn ColorTransform>>),
    /// Three-component ICCBased space with external ICC colour transform.
    IccRgb(Arc<dyn ColorTransform>),
    /// One-component ICCBased space with external ICC colour transform.
    IccGray(Arc<dyn ColorTransform>),
    /// CalRGB (ISO 32000-1, 8.6.5.3).
    CalRgb(Arc<CalRgb>),
    /// CIE L*a*b* with `/WhitePoint` and `/Range` (`[a_min, a_max, b_min, b_max]`).
    Lab {
        white: [f64; 3],
        range: [f64; 4],
    },
    Indexed {
        base: Box<Space>,
        high: usize,
        table: Vec<u8>,
    },
    /// Separation or DeviceN: alternate space and tint transform.
    Tint {
        components: usize,
        alternate: Box<Space>,
        function: Option<Arc<Function>>,
        none: bool,
    },
    /// Pattern, with the base space of an uncoloured pattern's colour (`[/Pattern base]`).
    Pattern(Option<Box<Space>>),
    Unknown(usize),
}

impl Space {
    pub fn components(&self) -> usize {
        match self {
            Space::Gray | Space::IccGray(_) | Space::Indexed { .. } => 1,
            Space::Rgb | Space::IccRgb(_) | Space::CalRgb(_) | Space::Lab { .. } => 3,
            Space::Cmyk | Space::IccCmyk(_) => 4,
            Space::Tint { components, .. } => *components,
            Space::Pattern(_) => 0,
            Space::Unknown(n) => *n,
        }
    }

    /// Replaces `CalRGB` with `DeviceRGB` recursively.
    pub fn without_cal(self) -> Space {
        match self {
            Space::CalRgb(_) => Space::Rgb,
            Space::Indexed { base, high, table } => Space::Indexed {
                base: Box::new(base.without_cal()),
                high,
                table,
            },
            Space::Tint {
                components,
                alternate,
                function,
                none,
            } => Space::Tint {
                components,
                alternate: Box::new(alternate.without_cal()),
                function,
                none,
            },
            Space::Pattern(base) => Space::Pattern(base.map(|b| Box::new(b.without_cal()))),
            other => other,
        }
    }

    /// The most work that one conversion to RGB takes, as `Function::cost` counts it.
    pub fn cost(&self) -> u64 {
        match self {
            Space::Indexed { base, .. } => 1 + base.cost(),
            Space::Tint {
                alternate,
                function,
                ..
            } => alternate.cost() + function.as_ref().map_or(1, |f| f.cost()),
            _ => 1,
        }
    }

    /// Initial colour of the space (ISO 32000-1, 8.6.5): black, tint 1.0, or index 0.
    pub fn initial(&self) -> Vec<f64> {
        match self {
            Space::Cmyk | Space::IccCmyk(_) => vec![0., 0., 0., 1.],
            Space::Tint { components, .. } => vec![1.; *components],
            Space::Lab { .. } => vec![0., 0., 0.],
            other => vec![0.; other.components()],
        }
    }
}

fn resolve<'a>(doc: &'a Document, object: &'a Object) -> &'a Object {
    match object {
        Object::Reference(id) => doc.get_object(*id).unwrap_or(object),
        other => other,
    }
}

fn number(object: &Object) -> Option<f64> {
    object.as_float().ok()
}

pub fn device(name: &[u8]) -> Option<Space> {
    match name {
        b"DeviceGray" | b"G" | b"CalGray" => Some(Space::Gray),
        b"DeviceRGB" | b"RGB" | b"CalRGB" => Some(Space::Rgb),
        b"DeviceCMYK" | b"CMYK" => Some(Space::Cmyk),
        b"Pattern" => Some(Space::Pattern(None)),
        b"Lab" => Some(Space::Lab {
            white: D50,
            range: [-100., 100., -100., 100.],
        }),
        _ => None,
    }
}

/// Resolves a colour space named by a `cs`/`CS` operand.
pub fn space_from_resource(
    doc: &Document,
    resources: &Dictionary,
    name: &[u8],
    functions: &Functions,
    hooks: &dyn ScanHooks,
) -> Space {
    if let Some(space) = device(name) {
        return space;
    }
    let entry = resources
        .get_opt(b"ColorSpace")
        .map(|o| resolve(doc, o))
        .and_then(|o| o.as_dict().ok())
        .and_then(|d| d.get(name).ok());
    entry
        .map(|e| parse_space_with_hooks(doc, e, functions, hooks))
        .unwrap_or(Space::Unknown(0))
}

pub fn parse_space(doc: &Document, object: &Object, functions: &Functions) -> Space {
    parse_space_with_hooks(doc, object, functions, &DEFAULT_HOOKS)
}

pub fn parse_space_with_hooks(
    doc: &Document,
    object: &Object,
    functions: &Functions,
    hooks: &dyn ScanHooks,
) -> Space {
    space_at(doc, object, 0, functions, hooks)
}

fn space_at(
    doc: &Document,
    object: &Object,
    depth: usize,
    functions: &Functions,
    hooks: &dyn ScanHooks,
) -> Space {
    if depth > 8 {
        return Space::Unknown(0);
    }
    let space = |object: &Object| space_at(doc, object, depth + 1, functions, hooks);
    match resolve(doc, object) {
        Object::Name(name) => device(name).unwrap_or(Space::Unknown(0)),
        Object::Array(items) => {
            let family = items
                .first()
                .and_then(|o| resolve(doc, o).as_name().ok())
                .unwrap_or(b"");
            match family {
                b"ICCBased" => {
                    let stream = items
                        .get(1)
                        .map(|o| resolve(doc, o))
                        .and_then(|o| o.as_stream().ok());
                    let n = stream
                        .and_then(|s| s.dict.get_opt(b"N"))
                        .and_then(|n| n.as_i64().ok())
                        .unwrap_or(3);
                    let transform = stream.and_then(|s| hooks.build_icc_transform(doc, s, n));
                    match (n, transform) {
                        (1, Some(t)) => Space::IccGray(t),
                        (1, None) => Space::Gray,
                        (4, t) => Space::IccCmyk(t),
                        (_, Some(t)) => Space::IccRgb(t),
                        (_, None) => Space::Rgb,
                    }
                }
                b"CalGray" => Space::Gray,
                b"CalRGB" => {
                    let entry = items
                        .get(1)
                        .map(|o| resolve(doc, o))
                        .and_then(|o| o.as_dict().ok());
                    let numbers = |key: &[u8], n: usize| {
                        entry
                            .and_then(|d| d.get(key).ok())
                            .map(|o| resolve(doc, o))
                            .and_then(|o| o.as_array().ok())
                            .map(|a| {
                                a.iter()
                                    .take(9)
                                    .filter_map(|v| number(resolve(doc, v)))
                                    .collect::<Vec<_>>()
                            })
                            .filter(|v| v.len() >= n)
                    };
                    let white = numbers(b"WhitePoint", 3).map(|w| [w[0], w[1], w[2]]);
                    let gamma = numbers(b"Gamma", 3).map(|g| [g[0], g[1], g[2]]);
                    let matrix = numbers(b"Matrix", 9).map(|m| std::array::from_fn(|i| m[i]));
                    match white {
                        None => Space::Rgb,
                        Some(white) => Space::CalRgb(Arc::new(CalRgb::new_with_hooks(
                            white, gamma, matrix, hooks,
                        ))),
                    }
                }
                b"Lab" => {
                    let entry = items
                        .get(1)
                        .map(|o| resolve(doc, o))
                        .and_then(|o| o.as_dict().ok());
                    let numbers = |key: &[u8]| {
                        entry
                            .and_then(|d| d.get(key).ok())
                            .map(|o| resolve(doc, o))
                            .and_then(|o| o.as_array().ok())
                            .map(|a| {
                                a.iter()
                                    .take(9)
                                    .filter_map(|v| number(resolve(doc, v)))
                                    .collect::<Vec<_>>()
                            })
                    };
                    let white = numbers(b"WhitePoint")
                        .and_then(|w| <[f64; 3]>::try_from(w.get(..3)?).ok())
                        .unwrap_or(D50);
                    let range = numbers(b"Range")
                        .and_then(|r| <[f64; 4]>::try_from(r.get(..4)?).ok())
                        .unwrap_or([-100., 100., -100., 100.]);
                    Space::Lab { white, range }
                }
                b"Pattern" => Space::Pattern(items.get(1).map(|b| Box::new(space(b)))),
                b"Indexed" | b"I" => {
                    let base = items.get(1).map(space).unwrap_or(Space::Unknown(0));
                    let high = items
                        .get(2)
                        .and_then(|h| resolve(doc, h).as_i64().ok())
                        .unwrap_or(0)
                        .max(0) as usize;
                    let table = match items.get(3).map(|t| resolve(doc, t)) {
                        Some(Object::String(bytes, _)) if bytes.len() <= MAX_TABLE_BYTES => {
                            bytes.clone()
                        }
                        Some(Object::Stream(stream)) => {
                            decompress_stream_or_raw(stream, MAX_TABLE_BYTES)
                        }
                        _ => Vec::new(),
                    };
                    // Missing, damaged or far too long.
                    if table.is_empty() {
                        return Space::Unknown(1);
                    }
                    Space::Indexed {
                        base: Box::new(base),
                        high,
                        table,
                    }
                }
                b"Separation" | b"DeviceN" => {
                    let components = if family == b"Separation" {
                        1
                    } else {
                        items
                            .get(1)
                            .and_then(|n| resolve(doc, n).as_array().ok())
                            .map_or(1, |a| a.len().max(1))
                    };
                    if components > MAX_COLORANTS {
                        return Space::Unknown(0);
                    }
                    let none = family == b"Separation"
                        && items.get(1).and_then(|n| resolve(doc, n).as_name().ok())
                            == Some(b"None");
                    let alternate = items.get(2).map(space).unwrap_or(Space::Unknown(0));
                    Space::Tint {
                        components,
                        alternate: Box::new(alternate),
                        function: items.get(3).and_then(|f| functions.read(doc, f)),
                        none,
                    }
                }
                _ => Space::Unknown(0),
            }
        }
        _ => Space::Unknown(0),
    }
}

/// Returns whether a colour space is a Separation or DeviceN space with a sampled (type 0)
/// tint transform.
pub fn is_sampled_tint(space: &Space) -> bool {
    matches!(space, Space::Tint { function: Some(f), .. } if matches!(f.kind, Kind::Sampled(_)))
}

/// Returns whether a colour space converts from CMYK print components.
pub fn is_cmyk_based(space: &Space) -> bool {
    match space {
        Space::Cmyk | Space::IccCmyk(_) => true,
        Space::Indexed { base, .. } => is_cmyk_based(base),
        Space::Tint { alternate, .. } => is_cmyk_based(alternate),
        _ => false,
    }
}

/// Converts colour components in `space` to sRGB (`0.0..=1.0`) using default hooks.
pub fn to_rgb(space: &Space, components: &[f64]) -> Option<Rgb> {
    to_rgb_with_hooks(space, components, &DEFAULT_HOOKS)
}

/// Converts colour components in `space` to sRGB (`0.0..=1.0`), delegating ICC, CMYK, CalRGB,
/// and Lab overrides to `hooks` when present.
pub fn to_rgb_with_hooks(space: &Space, components: &[f64], hooks: &dyn ScanHooks) -> Option<Rgb> {
    let c = |i: usize| components.get(i).copied().unwrap_or(0.).clamp(0., 1.);
    let quantize_byte = |v: f64| {
        let v = v as f32 * 255f32 + 0.5f32;
        if v >= 255. {
            255
        } else if v > 0. {
            v as u8
        } else {
            0
        }
    };
    match space {
        Space::Gray => Some([c(0); 3]),
        Space::Rgb => Some([c(0), c(1), c(2)]),
        Space::IccRgb(t) | Space::IccGray(t) | Space::IccCmyk(Some(t)) => {
            let bytes: Vec<u8> = (0..space.components())
                .map(|k| quantize_byte(c(k)))
                .collect();
            Some(t.eval8(&bytes).map(|v| v as f64 / 255.))
        }
        Space::CalRgb(cal) => match &cal.transform {
            Some(t) => Some(
                t.eval8(&[
                    quantize_byte(c(0)),
                    quantize_byte(c(1)),
                    quantize_byte(c(2)),
                ])
                .map(|v| v as f64 / 255.),
            ),
            None => Some(cal_rgb_to_srgb(cal, [c(0), c(1), c(2)])),
        },
        Space::Cmyk => Some(
            hooks
                .convert_cmyk(c(0), c(1), c(2), c(3))
                .unwrap_or_else(|| cmyk_to_rgb(c(0), c(1), c(2), c(3))),
        ),
        Space::IccCmyk(None) => Some(cmyk_to_rgb(c(0), c(1), c(2), c(3))),
        Space::Lab { white, range } => {
            if let Some(t) = hooks.lab_transform() {
                let v = |i: usize, limits| within(components.get(i).copied().unwrap_or(0.), limits);
                let bytes = [
                    v(0, [0., 100.]) * 2.55,
                    v(1, [range[0], range[1]]) + 128.,
                    v(2, [range[2], range[3]]) + 128.,
                ]
                .map(|v| v.clamp(0., 255.) as u8);
                Some(t.eval8(&bytes).map(|v| v as f64 / 255.))
            } else {
                Some(lab_to_srgb(components, white, range))
            }
        }
        Space::Indexed { base, high, table } => {
            let index =
                (components.first().copied().unwrap_or(0.).round().max(0.) as usize).min(*high);
            let n = base.components();
            let entry: Vec<f64> = (0..n)
                .map(|i| table.get(index * n + i).copied().unwrap_or(0) as f64 / 255.)
                .collect();
            let entry = if matches!(**base, Space::Lab { .. }) {
                vec![
                    entry[0] * 100.,
                    entry[1] * 255. - 128.,
                    entry[2] * 255. - 128.,
                ]
            } else {
                entry
            };
            to_rgb_with_hooks(base, &entry, hooks)
        }
        Space::Tint {
            alternate,
            function,
            none,
            ..
        } => {
            if *none {
                return None;
            }
            let quantized: Vec<f64>;
            let input = if hooks.walker_policy().quantize_tint_inputs {
                quantized = components
                    .iter()
                    .map(|t| (t.clamp(0., 1.) * 255.).round_ties_even() / 255.)
                    .collect();
                &quantized
            } else {
                components
            };
            let output = function.as_ref()?.evaluate(input)?;
            to_rgb_with_hooks(alternate, &output, hooks)
        }
        Space::Pattern(_) | Space::Unknown(_) => None,
    }
}

/// Converts CIE L*a*b* (ISO 32000-1, 8.6.5.4) to sRGB via CIE XYZ and Bradford D50->D65
/// chromatic adaptation.
fn lab_to_srgb(components: &[f64], white: &[f64; 3], range: &[f64; 4]) -> Rgb {
    let l = components.first().copied().unwrap_or(0.).clamp(0., 100.);
    let component = |i: usize| components.get(i).copied().unwrap_or(0.);
    let a = within(component(1), [range[0], range[1]]);
    let b = within(component(2), [range[2], range[3]]);
    let g = |x: f64| {
        if x >= 6. / 29. {
            x * x * x
        } else {
            (108. / 841.) * (x - 4. / 29.)
        }
    };
    let fy = (l + 16.) / 116.;
    let x = white[0] * g(fy + a / 500.);
    let y = white[1] * g(fy);
    let z = white[2] * g(fy - b / 200.);
    // Bradford D50 -> D65 -> linear sRGB combined matrix.
    let rl = 3.1338561 * x - 1.6168667 * y - 0.4906146 * z;
    let gl = -0.9787684 * x + 1.9161415 * y + 0.0334540 * z;
    let bl = 0.0719453 * x - 0.2289914 * y + 1.4052427 * z;
    let gamma = |u: f64| {
        let u = u.clamp(0., 1.);
        if u <= 0.0031308 {
            12.92 * u
        } else {
            1.055 * u.powf(1. / 2.4) - 0.055
        }
    };
    [gamma(rl), gamma(gl), gamma(bl)]
}

/// DeviceCMYK to RGB using the Apache-2.0 PDF.js polynomial SWOP CMYK approximation.
pub fn cmyk_to_rgb(c: f64, m: f64, y: f64, k: f64) -> Rgb {
    let r = 255.
        + c * (-4.387332384609988 * c
            + 54.48615194189176 * m
            + 18.82290502165302 * y
            + 212.25662451639585 * k
            + -285.2331026137004)
        + m * (1.7149763477362134 * m - 5.6096736904047315 * y + -17.873870861415444 * k
            - 5.497006427196366)
        + y * (-2.5217340131683033 * y - 21.248923337353073 * k + 17.5119270841813)
        + k * (-21.86122147463605 * k - 189.48180835922747);
    let g = 255.
        + c * (8.841041422036149 * c
            + 60.118027045597366 * m
            + 6.871425592049007 * y
            + 31.159100130055922 * k
            + -79.2970844816548)
        + m * (-15.310361306967817 * m + 17.575251261109482 * y + 131.35250912493976 * k
            - 190.9453302588951)
        + y * (4.444339102852739 * y + 9.8632861493405 * k - 24.86741582555878)
        + k * (-20.737325471181034 * k - 187.80453709719578);
    let b = 255.
        + c * (0.8842522430003296 * c + 8.078677503112928 * m + 30.89978309703729 * y
            - 0.23883238689178934 * k
            + -14.183576799673286)
        + m * (10.49593273432072 * m + 63.02378494754052 * y + 50.606957656360734 * k
            - 112.23884253719248)
        + y * (0.03296041114873217 * y + 115.60384449646641 * k + -193.58209356861505)
        + k * (-22.33816807309886 * k - 180.12613974708367);
    [
        (r / 255.).clamp(0., 1.),
        (g / 255.).clamp(0., 1.),
        (b / 255.).clamp(0., 1.),
    ]
}

const D50: [f64; 3] = [0.9642, 1., 0.8249];
const D65: [f64; 3] = [0.95047, 1.0, 1.08883];

/// Converts a CalRGB triplet `(A, B, C)` to sRGB per ISO 32000-1, 8.6.5.3:
/// applies `/Gamma`, `/Matrix` (to CIE XYZ), Bradford chromatic adaptation from
/// `/WhitePoint` to D65, and IEC 61966-2-1 XYZ-to-sRGB companding.
fn cal_rgb_to_srgb(cal: &CalRgb, abc: [f64; 3]) -> Rgb {
    let g = cal.gamma.unwrap_or([1.0, 1.0, 1.0]);
    let m = cal
        .matrix
        .unwrap_or([1.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0]);
    let pow_pos = |v: f64, exp: f64| {
        let v = v.clamp(0.0, 1.0);
        if exp > 0.0 && exp.is_finite() {
            v.powf(exp)
        } else {
            v
        }
    };
    let a = pow_pos(abc[0], g[0]);
    let b = pow_pos(abc[1], g[1]);
    let c = pow_pos(abc[2], g[2]);

    // ISO 32000-1, 8.6.5.3: Matrix is [XA YA ZA XB YB ZB XC YC ZC].
    let x = m[0] * a + m[3] * b + m[6] * c;
    let y = m[1] * a + m[4] * b + m[7] * c;
    let z = m[2] * a + m[5] * b + m[8] * c;

    // Bradford cone-response matrix (M_B) and its inverse (M_B^-1).
    let to_cone = |v: [f64; 3]| {
        [
            0.8951000 * v[0] + 0.2664000 * v[1] - 0.1614000 * v[2],
            -0.7502000 * v[0] + 1.7135000 * v[1] + 0.0367000 * v[2],
            0.0389000 * v[0] - 0.0685000 * v[1] + 1.0296000 * v[2],
        ]
    };
    let from_cone = |v: [f64; 3]| {
        [
            0.9869929 * v[0] - 0.1470543 * v[1] + 0.1599627 * v[2],
            0.4323053 * v[0] + 0.5183603 * v[1] + 0.0492912 * v[2],
            -0.0085287 * v[0] + 0.0400428 * v[1] + 0.9684867 * v[2],
        ]
    };
    let src_cone = to_cone(cal.white);
    let [xd, yd, zd] =
        if src_cone[0].abs() > 1e-9 && src_cone[1].abs() > 1e-9 && src_cone[2].abs() > 1e-9 {
            let dst_cone = to_cone(D65);
            let xyz_cone = to_cone([x, y, z]);
            from_cone([
                xyz_cone[0] * (dst_cone[0] / src_cone[0]),
                xyz_cone[1] * (dst_cone[1] / src_cone[1]),
                xyz_cone[2] * (dst_cone[2] / src_cone[2]),
            ])
        } else {
            [x, y, z]
        };

    // CIE XYZ (D65) -> linear sRGB (IEC 61966-2-1).
    let rl = 3.2404542 * xd - 1.5371385 * yd - 0.4985314 * zd;
    let gl = -0.9692660 * xd + 1.8760108 * yd + 0.0415560 * zd;
    let bl = 0.0556434 * xd - 0.2040259 * yd + 1.0572252 * zd;
    let compand = |u: f64| {
        let u = u.clamp(0.0, 1.0);
        if u <= 0.0031308 {
            12.92 * u
        } else {
            1.055 * u.powf(1.0 / 2.4) - 0.055
        }
    };
    [compand(rl), compand(gl), compand(bl)]
}

/// CalRGB colour space parameters (`/WhitePoint`, `/Gamma`, `/Matrix`) and optional
/// transform supplied by `ScanHooks::build_cal_rgb_transform`.
#[derive(Debug)]
pub struct CalRgb {
    pub white: [f64; 3],
    pub gamma: Option<[f64; 3]>,
    pub matrix: Option<[f64; 9]>,
    pub transform: Option<Arc<dyn ColorTransform>>,
}

impl CalRgb {
    pub fn new(white: [f64; 3], gamma: Option<[f64; 3]>, matrix: Option<[f64; 9]>) -> Self {
        Self::new_with_hooks(white, gamma, matrix, &DEFAULT_HOOKS)
    }

    pub fn new_with_hooks(
        white: [f64; 3],
        gamma: Option<[f64; 3]>,
        matrix: Option<[f64; 9]>,
        hooks: &dyn ScanHooks,
    ) -> Self {
        let transform = hooks.build_cal_rgb_transform(
            white,
            gamma.unwrap_or([1.; 3]),
            matrix.unwrap_or([1., 0., 0., 0., 1., 0., 0., 0., 1.]),
        );
        CalRgb {
            white,
            gamma,
            matrix,
            transform,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use lopdf::dictionary;

    #[test]
    fn device_and_separation_colors() {
        let doc = Document::with_version("1.7");
        let black = to_rgb(&Space::Cmyk, &[0., 0., 0., 1.]).unwrap();
        assert!(black.iter().all(|v| *v < 0.25), "{black:?}");
        assert_eq!(to_rgb(&Space::Cmyk, &[0., 0., 0., 0.]), Some([1., 1., 1.]));
        let function = Object::Dictionary(dictionary! {
            "FunctionType" => 2,
            "Domain" => vec![0.into(), 1.into()],
            "C0" => vec![1.into(), 1.into(), 1.into()],
            "C1" => vec![0.into(), 0.into(), 1.into()],
            "N" => 1
        });
        let space = Space::Tint {
            components: 1,
            alternate: Box::new(Space::Rgb),
            function: Functions::default().read(&doc, &function),
            none: false,
        };
        assert_eq!(to_rgb(&space, &[1.]), Some([0., 0., 1.]));
        assert_eq!(to_rgb(&space, &[0.]), Some([1., 1., 1.]));
    }

    #[test]
    fn lab_converts_to_unit_srgb() {
        let lab = Space::Lab {
            white: [0.9642, 1., 0.8249],
            range: [-128., 127., -128., 127.],
        };
        let rgb = to_rgb(&lab, &[53.726, -64., 31.]).unwrap();
        assert!(rgb.iter().all(|&v| (0. ..=1.).contains(&v)), "{rgb:?}");
        // Lab limits the wrong way round.
        let range = [100., -100., 100., -100.];
        let lab = lab_to_srgb(&[50., 0., 0.], &[0.9505, 1., 1.089], &range);
        assert!(lab.iter().all(|v| v.is_finite()), "{lab:?}");
    }

    #[test]
    fn calrgb_converts_gamma_matrix_and_bradford_whitepoint() {
        let srgb_d65 = Space::CalRgb(Arc::new(CalRgb::new(
            [0.95047, 1.0, 1.08883],
            Some([1.0, 1.0, 1.0]),
            Some([
                0.4124564, 0.2126729, 0.0193339, 0.3575761, 0.7151522, 0.1191920, 0.1804375,
                0.0721750, 0.9503041,
            ]),
        )));
        let mid = to_rgb(&srgb_d65, &[0.5, 0.5, 0.5]).unwrap();
        // Linear 0.5 luminance -> sRGB companded ~0.7354.
        for ch in mid {
            assert!((ch - 0.7354).abs() < 0.005, "expected ~0.7354, got {mid:?}");
        }
        let white = to_rgb(&srgb_d65, &[1.0, 1.0, 1.0]).unwrap();
        for ch in white {
            assert!((ch - 1.0).abs() < 0.005, "expected white, got {white:?}");
        }
        // D50-adapted sRGB primaries map pure red [1, 0, 0] back to sRGB red [1, 0, 0].
        let srgb_d50 = Space::CalRgb(Arc::new(CalRgb::new(
            D50,
            Some([2.2, 2.2, 2.2]),
            Some([
                0.4360747, 0.2225045, 0.0139322, 0.3850649, 0.7168786, 0.0971045, 0.1430804,
                0.0606169, 0.7141733,
            ]),
        )));
        let red = to_rgb(&srgb_d50, &[1.0, 0.0, 0.0]).unwrap();
        assert!(
            red[0] > 0.98 && red[1] < 0.03 && red[2] < 0.03,
            "expected sRGB red, got {red:?}"
        );
    }
}
