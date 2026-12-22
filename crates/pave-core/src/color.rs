// Copyright 2026 Matias Miranda Noriega (NullPtrError)
// SPDX-License-Identifier: MPL-2.0

//! Fill and stroke colours as sRGB triples (`0.0..=1.0`), resolved from the current PDF
//! colour space: device spaces, ICCBased (via optional `ScanHooks::build_icc_transform`),
//! CalGray/CalRGB, CIE L*a*b*, Indexed, and Separation/DeviceN through sampled (type 0),
//! exponential (type 2), stitching (type 3), or PostScript calculator (type 4) tint
//! transforms (ISO 32000-1, 8.6 & 7.10). Patterns evaluate to `None`.

use crate::hooks::{ColorTransform, DefaultHooks, ScanHooks};
use lopdf::{Dictionary, Document, Object};
use std::sync::Arc;

static DEFAULT_HOOKS: DefaultHooks = DefaultHooks;

pub type Rgb = [f64; 3];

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
        function: Option<Object>,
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

thread_local! {
    /// Sampled functions' decoded sample bytes and calculator functions' parsed programs,
    /// keyed by `decoded_key`. Cleared at the start of every scan (`clear_caches`).
    static SAMPLES: std::cell::RefCell<std::collections::HashMap<u64, std::rc::Rc<Vec<u8>>>> = Default::default();
    static PROGRAMS: std::cell::RefCell<std::collections::HashMap<u64, Option<std::rc::Rc<Vec<Ps>>>>> = Default::default();
}

/// Clears decoded function caches on this thread so consecutive scans stay isolated.
pub fn clear_caches() {
    SAMPLES.with(|c| c.borrow_mut().clear());
    PROGRAMS.with(|c| c.borrow_mut().clear());
}

/// Content-based FNV-1a hash key for a stream's encoded bytes, `/Filter`, and `/DecodeParms`.
pub fn decoded_key(stream: &lopdf::Stream) -> u64 {
    fn eat(h: &mut u64, bytes: &[u8]) {
        for &b in bytes {
            *h = (*h ^ b as u64).wrapping_mul(0x100000001b3);
        }
    }
    fn eat_object(h: &mut u64, object: &Object) {
        match object {
            Object::Null => eat(h, b"n"),
            Object::Boolean(b) => eat(h, if *b { b"t" } else { b"f" }),
            Object::Integer(i) => {
                eat(h, b"i");
                eat(h, &i.to_le_bytes());
            }
            Object::Real(r) => {
                eat(h, b"r");
                eat(h, &r.to_le_bytes());
            }
            Object::Name(n) => {
                eat(h, b"/");
                eat(h, &(n.len() as u64).to_le_bytes());
                eat(h, n);
            }
            Object::String(s, _) => {
                eat(h, b"(");
                eat(h, &(s.len() as u64).to_le_bytes());
                eat(h, s);
            }
            Object::Array(items) => {
                eat(h, b"[");
                eat(h, &(items.len() as u64).to_le_bytes());
                for item in items {
                    eat_object(h, item);
                }
            }
            Object::Dictionary(d) => {
                eat(h, b"<");
                eat(h, &(d.len() as u64).to_le_bytes());
                for (k, v) in d.iter() {
                    eat(h, &(k.len() as u64).to_le_bytes());
                    eat(h, k);
                    eat_object(h, v);
                }
            }
            Object::Stream(_) => eat(h, b"s"),
            Object::Reference((n, g)) => {
                eat(h, b"R");
                eat(h, &n.to_le_bytes());
                eat(h, &g.to_le_bytes());
            }
        }
    }
    let mut h = 0xcbf29ce484222325u64;
    eat(&mut h, &stream.content);
    let mut params = 0xcbf29ce484222325u64;
    for key in [&b"Filter"[..], b"DecodeParms"] {
        match stream.dict.get(key) {
            Ok(object) => eat_object(&mut params, object),
            Err(_) => eat(&mut params, b"-"),
        }
    }
    h ^ stream.content.len() as u64 ^ params.rotate_left(29)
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

/// Resolves a colour space named by a `cs`/`CS` operand using default hooks.
pub fn space_from_resource(doc: &Document, resources: &Dictionary, name: &[u8]) -> Space {
    space_from_resource_with_hooks(doc, resources, name, &DEFAULT_HOOKS)
}

/// Resolves a colour space named by a `cs`/`CS` operand using `hooks`.
pub fn space_from_resource_with_hooks(
    doc: &Document,
    resources: &Dictionary,
    name: &[u8],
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
        .map(|e| parse_space_with_hooks(doc, e, 0, hooks))
        .unwrap_or(Space::Unknown(0))
}

pub fn parse_space(doc: &Document, object: &Object, depth: usize) -> Space {
    parse_space_with_hooks(doc, object, depth, &DEFAULT_HOOKS)
}

pub fn parse_space_with_hooks(
    doc: &Document,
    object: &Object,
    depth: usize,
    hooks: &dyn ScanHooks,
) -> Space {
    if depth > 8 {
        return Space::Unknown(0);
    }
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
                b"Pattern" => Space::Pattern(
                    items
                        .get(1)
                        .map(|b| Box::new(parse_space_with_hooks(doc, b, depth + 1, hooks))),
                ),
                b"Indexed" | b"I" => {
                    let base = items
                        .get(1)
                        .map(|b| parse_space_with_hooks(doc, b, depth + 1, hooks))
                        .unwrap_or(Space::Unknown(0));
                    let high = items
                        .get(2)
                        .and_then(|h| resolve(doc, h).as_i64().ok())
                        .unwrap_or(0)
                        .max(0) as usize;
                    let table = match items.get(3).map(|t| resolve(doc, t)) {
                        Some(Object::String(bytes, _)) => bytes.clone(),
                        Some(Object::Stream(stream)) => crate::pdf_utils::decompress_stream_or_raw(
                            stream,
                            crate::pdf_utils::MAX_AUX_DECOMPRESSED_BYTES,
                        ),
                        _ => Vec::new(),
                    };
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
                    let none = family == b"Separation"
                        && items.get(1).and_then(|n| resolve(doc, n).as_name().ok())
                            == Some(b"None");
                    let alternate = items
                        .get(2)
                        .map(|a| parse_space_with_hooks(doc, a, depth + 1, hooks))
                        .unwrap_or(Space::Unknown(0));
                    Space::Tint {
                        components,
                        alternate: Box::new(alternate),
                        function: items.get(3).cloned(),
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
pub fn is_sampled_tint(doc: &Document, space: &Space) -> bool {
    let Space::Tint {
        function: Some(function),
        ..
    } = space
    else {
        return false;
    };
    let dict = match resolve(doc, function) {
        Object::Stream(s) => &s.dict,
        Object::Dictionary(d) => d,
        _ => return false,
    };
    dict.get_opt(b"FunctionType").and_then(|t| t.as_i64().ok()) == Some(0)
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
pub fn to_rgb(doc: &Document, space: &Space, components: &[f64]) -> Option<Rgb> {
    to_rgb_with_hooks(doc, space, components, &DEFAULT_HOOKS)
}

/// Converts colour components in `space` to sRGB (`0.0..=1.0`), delegating ICC, CMYK, CalRGB,
/// and Lab overrides to `hooks` when present.
pub fn to_rgb_with_hooks(
    doc: &Document,
    space: &Space,
    components: &[f64],
    hooks: &dyn ScanHooks,
) -> Option<Rgb> {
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
                let v = |i: usize, lo: f64, hi: f64| {
                    within(components.get(i).copied().unwrap_or(0.), lo, hi)
                };
                let bytes = [
                    v(0, 0., 100.) * 2.55,
                    v(1, range[0], range[1]) + 128.,
                    v(2, range[2], range[3]) + 128.,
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
            to_rgb_with_hooks(doc, base, &entry, hooks)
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
            let output = evaluate(doc, function.as_ref()?, input, 0)?;
            to_rgb_with_hooks(doc, alternate, &output, hooks)
        }
        Space::Pattern(_) | Space::Unknown(_) => None,
    }
}

/// Limits `value` to the interval between two numbers from the file, given in either order.
fn within(value: f64, a: f64, b: f64) -> f64 {
    value.max(a.min(b)).min(a.max(b))
}

/// Converts CIE L*a*b* (ISO 32000-1, 8.6.5.4) to sRGB via CIE XYZ and Bradford D50->D65
/// chromatic adaptation.
fn lab_to_srgb(components: &[f64], white: &[f64; 3], range: &[f64; 4]) -> Rgb {
    let l = components.first().copied().unwrap_or(0.).clamp(0., 100.);
    let component = |i: usize| components.get(i).copied().unwrap_or(0.);
    let a = within(component(1), range[0], range[1]);
    let b = within(component(2), range[2], range[3]);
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

/// The most outputs a function may have. A color space has up to 32 colorants (ISO 32000-1,
/// Table C.1).
const MAX_OUTPUTS: usize = 32;

/// The most values on the stack of a calculator function. ISO 32000-1, 7.10.5.1 asks readers for
/// 100.
const MAX_PS_STACK: usize = 1000;

/// Evaluates a PDF function of type 0 (sampled), 2 (exponential), 3 (stitching), or 4
/// (PostScript calculator), or an array of functions (concatenating outputs), per ISO 32000-1, 7.10.
pub fn evaluate(
    doc: &Document,
    function: &Object,
    input: &[f64],
    depth: usize,
) -> Option<Vec<f64>> {
    if depth > 8 {
        return None;
    }
    let function = resolve(doc, function);
    if let Object::Array(items) = function {
        // Only a caller's own list is a list of functions. One inside a function could hold
        // itself, at a cost that grows with every level.
        if depth > 0 || items.len() > MAX_OUTPUTS {
            return None;
        }
        let mut out = Vec::new();
        for item in items {
            out.extend(evaluate(doc, item, input, depth + 1)?);
        }
        return Some(out);
    }
    let dict = match function {
        Object::Dictionary(d) => d,
        Object::Stream(s) => &s.dict,
        _ => return None,
    };
    let array = |key: &[u8]| -> Option<Vec<f64>> {
        dict.get(key)
            .ok()
            .map(|o| resolve(doc, o))
            .and_then(|o| o.as_array().ok())
            .map(|a| a.iter().filter_map(|v| number(resolve(doc, v))).collect())
    };
    let x = input.first().copied().unwrap_or(0.);
    let domain = array(b"Domain").unwrap_or(vec![0., 1.]);
    let first = domain.first().copied().unwrap_or(0.);
    let last = domain.get(1).copied().unwrap_or(1.);
    let x = within(x, first, last);
    let interpolate = |x: f64, x0: f64, x1: f64, y0: f64, y1: f64| {
        if x1 != x0 {
            y0 + (x - x0) * (y1 - y0) / (x1 - x0)
        } else {
            y0
        }
    };
    match dict
        .get_opt(b"FunctionType")
        .and_then(|t| t.as_i64().ok())?
    {
        // Sampled function (ISO 32000-1, 7.10.2).
        0 => {
            let Object::Stream(stream) = function else {
                return None;
            };
            let data = SAMPLES.with(|cache| {
                cache
                    .borrow_mut()
                    .entry(decoded_key(stream))
                    .or_insert_with(|| {
                        std::rc::Rc::new(crate::pdf_utils::decompress_stream_or_raw(
                            stream,
                            crate::pdf_utils::MAX_AUX_DECOMPRESSED_BYTES,
                        ))
                    })
                    .clone()
            });
            let size: Vec<usize> = array(b"Size")?
                .iter()
                .map(|&s| s.max(1.) as usize)
                .collect();
            let range = array(b"Range")?;
            let (m, n) = (size.len(), range.len() / 2);
            let bits = dict
                .get_opt(b"BitsPerSample")
                .and_then(|b| b.as_i64().ok())
                .filter(|b| matches!(b, 1 | 2 | 4 | 8 | 12 | 16 | 24 | 32))?
                as usize;
            if m == 0 || n == 0 || m > 8 || n > MAX_OUTPUTS || domain.len() < 2 * m {
                return None;
            }
            let encode = array(b"Encode")
                .filter(|e| e.len() >= 2 * m)
                .unwrap_or_else(|| size.iter().flat_map(|&s| [0., (s - 1) as f64]).collect());
            let decode = array(b"Decode")
                .filter(|d| d.len() >= 2 * n)
                .unwrap_or_else(|| range.clone());
            let e: Vec<f64> = (0..m)
                .map(|i| {
                    let (d0, d1) = (domain[2 * i], domain[2 * i + 1]);
                    let x = within(input.get(i).copied().unwrap_or(0.), d0, d1);
                    interpolate(x, d0, d1, encode[2 * i], encode[2 * i + 1])
                        .clamp(0., (size[i] - 1) as f64)
                })
                .collect();
            let sample = |index: usize, j: usize| -> Option<f64> {
                let start = index.checked_mul(n)?.checked_add(j)?.checked_mul(bits)?;
                let mut value = 0u64;
                for bit in start..start.checked_add(bits)? {
                    value = value << 1 | ((*data.get(bit / 8)? >> (7 - bit % 8)) & 1) as u64;
                }
                Some(value as f64)
            };
            let mut out = vec![0.; n];
            for corner in 0..1usize << m {
                let (mut weight, mut index, mut stride) = (1., 0usize, 1usize);
                for i in 0..m {
                    let low = e[i].floor() as usize;
                    let frac = e[i] - low as f64;
                    let high = corner >> i & 1 == 1;
                    weight *= if high { frac } else { 1. - frac };
                    let step = if high { low + 1 } else { low }.min(size[i] - 1);
                    index = index.checked_add(step.checked_mul(stride)?)?;
                    // Too large a stride only matters when a later input needs it.
                    stride = stride.saturating_mul(size[i]);
                }
                if weight == 0. {
                    continue;
                }
                for (j, o) in out.iter_mut().enumerate() {
                    *o += weight * sample(index, j)?;
                }
            }
            let max = ((1u64 << bits) - 1) as f64;
            Some(
                out.iter()
                    .enumerate()
                    .map(|(j, &v)| {
                        let value = interpolate(v, 0., max, decode[2 * j], decode[2 * j + 1]);
                        within(value, range[2 * j], range[2 * j + 1])
                    })
                    .collect(),
            )
        }
        2 => {
            let c0 = array(b"C0").unwrap_or(vec![0.]);
            let c1 = array(b"C1").unwrap_or(vec![1.]);
            let n = dict.get_opt(b"N").and_then(number).unwrap_or(1.);
            Some(
                c0.iter()
                    .zip(c1.iter())
                    .map(|(a, b)| a + x.powf(n) * (b - a))
                    .collect(),
            )
        }
        3 => {
            let functions = dict
                .get_opt(b"Functions")
                .map(|o| resolve(doc, o))
                .and_then(|o| o.as_array().ok())?;
            let bounds = array(b"Bounds").unwrap_or_default();
            let encode = array(b"Encode").unwrap_or_default();
            let k = bounds
                .iter()
                .take_while(|&&b| x >= b)
                .count()
                .min(functions.len().saturating_sub(1));
            let low = if k == 0 { first } else { bounds[k - 1] };
            let high = bounds.get(k).copied().unwrap_or(last);
            let (e0, e1) = (
                encode.get(2 * k).copied().unwrap_or(0.),
                encode.get(2 * k + 1).copied().unwrap_or(1.),
            );
            let t = if high > low {
                e0 + (x - low) * (e1 - e0) / (high - low)
            } else {
                e0
            };
            evaluate(doc, &functions[k], &[t], depth + 1)
        }
        4 => {
            let Object::Stream(stream) = function else {
                return None;
            };
            let program = PROGRAMS.with(|cache| {
                cache
                    .borrow_mut()
                    .entry(decoded_key(stream))
                    .or_insert_with(|| {
                        let text = crate::pdf_utils::decompress_stream_or_raw(
                            stream,
                            crate::pdf_utils::MAX_AUX_DECOMPRESSED_BYTES,
                        );
                        ps_parse(&text).map(std::rc::Rc::new)
                    })
                    .clone()
            })?;
            let outputs = array(b"Range")?.len() / 2;
            let mut stack: Vec<PsValue> = input.iter().map(|&v| PsValue::Real(v)).collect();
            ps_run(&program, &mut stack, 0)?;
            if stack.len() < outputs {
                return None;
            }
            stack[stack.len() - outputs..]
                .iter()
                .map(|v| v.number())
                .collect()
        }
        _ => None,
    }
}

/// Operand of a PostScript calculator (type 4) function (ISO 32000-1, 7.10.5).
#[derive(Clone, Copy, Debug, PartialEq)]
enum PsValue {
    Int(i64),
    Real(f64),
    Bool(bool),
}

impl PsValue {
    fn number(self) -> Option<f64> {
        match self {
            PsValue::Int(i) => Some(i as f64),
            PsValue::Real(r) => Some(r),
            PsValue::Bool(_) => None,
        }
    }
}

#[derive(Debug)]
enum Ps {
    Push(PsValue),
    Op(String),
    Proc(Vec<Ps>),
    If(Vec<Ps>),
    IfElse(Vec<Ps>, Vec<Ps>),
}

fn ps_parse(text: &[u8]) -> Option<Vec<Ps>> {
    const MAX_PS_DEPTH: usize = 32;
    const MAX_PS_TOKENS: usize = 65_536;
    let text = String::from_utf8_lossy(text);
    let mut tokens: Vec<String> = Vec::new();
    let mut word = String::new();
    for ch in text.chars() {
        match ch {
            '{' | '}' => {
                if !word.is_empty() {
                    tokens.push(std::mem::take(&mut word));
                }
                tokens.push(ch.to_string());
            }
            c if c.is_whitespace() || c == '\0' => {
                if !word.is_empty() {
                    tokens.push(std::mem::take(&mut word));
                }
            }
            c => word.push(c),
        }
        if tokens.len() >= MAX_PS_TOKENS {
            return None;
        }
    }
    if !word.is_empty() {
        tokens.push(word);
    }
    let mut at = 0;
    if tokens.first().map(String::as_str) != Some("{") {
        return None;
    }
    at += 1;
    fn block(tokens: &[String], at: &mut usize, depth: usize) -> Option<Vec<Ps>> {
        if depth > MAX_PS_DEPTH {
            return None;
        }
        let mut out = Vec::new();
        while *at < tokens.len() {
            let t = &tokens[*at];
            *at += 1;
            match t.as_str() {
                "}" => return Some(out),
                "{" => out.push(Ps::Proc(block(tokens, at, depth + 1)?)),
                "if" => match out.pop() {
                    Some(Ps::Proc(b)) => out.push(Ps::If(b)),
                    _ => return None,
                },
                "ifelse" => match (out.pop(), out.pop()) {
                    (Some(Ps::Proc(f)), Some(Ps::Proc(t))) => out.push(Ps::IfElse(t, f)),
                    _ => return None,
                },
                "true" => out.push(Ps::Push(PsValue::Bool(true))),
                "false" => out.push(Ps::Push(PsValue::Bool(false))),
                t => match t.parse::<i64>() {
                    Ok(i) => out.push(Ps::Push(PsValue::Int(i))),
                    Err(_) => match t.parse::<f64>() {
                        Ok(r) if r.is_finite() => out.push(Ps::Push(PsValue::Real(r))),
                        _ => out.push(Ps::Op(t.to_string())),
                    },
                },
            }
        }
        None
    }
    let body = block(&tokens, &mut at, 0)?;
    fn check(b: &[Ps], depth: usize) -> bool {
        if depth > MAX_PS_DEPTH {
            return false;
        }
        b.iter().all(|p| match p {
            Ps::Proc(_) => false,
            Ps::If(b) => check(b, depth + 1),
            Ps::IfElse(t, f) => check(t, depth + 1) && check(f, depth + 1),
            _ => true,
        })
    }
    check(&body, 0).then_some(body)
}

/// Evaluates a parsed PostScript calculator program on `stack` in IEEE-754 double precision.
fn ps_run(program: &[Ps], stack: &mut Vec<PsValue>, depth: usize) -> Option<()> {
    use PsValue::*;
    if depth > 32 {
        return None;
    }
    for p in program {
        if stack.len() > MAX_PS_STACK {
            return None;
        }
        match p {
            Ps::Push(v) => stack.push(*v),
            Ps::Proc(_) => return None,
            Ps::If(body) => {
                if let Some(Bool(c)) = stack.pop() {
                    if c {
                        ps_run(body, stack, depth + 1)?;
                    }
                } else {
                    return None;
                }
            }
            Ps::IfElse(t, f) => match stack.pop() {
                Some(Bool(c)) => ps_run(if c { t } else { f }, stack, depth + 1)?,
                _ => return None,
            },
            Ps::Op(op) => {
                let pop = |s: &mut Vec<PsValue>| s.pop();
                let num = |s: &mut Vec<PsValue>| s.pop().and_then(PsValue::number);
                let int = |s: &mut Vec<PsValue>| match s.pop() {
                    Some(Int(i)) => Some(i),
                    _ => None,
                };
                match op.as_str() {
                    "add" | "sub" | "mul" => {
                        let (b, a) = (pop(stack)?, pop(stack)?);
                        stack.push(match (a, b) {
                            (Int(x), Int(y)) => match op.as_str() {
                                "add" => x.checked_add(y).map_or(Real(x as f64 + y as f64), Int),
                                "sub" => x.checked_sub(y).map_or(Real(x as f64 - y as f64), Int),
                                _ => x.checked_mul(y).map_or(Real(x as f64 * y as f64), Int),
                            },
                            _ => {
                                let (x, y) = (a.number()?, b.number()?);
                                Real(match op.as_str() {
                                    "add" => x + y,
                                    "sub" => x - y,
                                    _ => x * y,
                                })
                            }
                        });
                    }
                    "div" => {
                        let (b, a) = (num(stack)?, num(stack)?);
                        stack.push(Real(a / b));
                    }
                    "idiv" => {
                        let (b, a) = (int(stack)?, int(stack)?);
                        stack.push(Int(a.checked_div(b)?));
                    }
                    "mod" => {
                        let (b, a) = (int(stack)?, int(stack)?);
                        stack.push(Int(a.checked_rem(b)?));
                    }
                    "neg" => {
                        let a = pop(stack)?;
                        stack.push(match a {
                            Int(i) => i.checked_neg().map_or(Real(-(i as f64)), Int),
                            v => Real(-v.number()?),
                        });
                    }
                    "abs" => {
                        let a = pop(stack)?;
                        stack.push(match a {
                            Int(i) => i.checked_abs().map_or(Real((i as f64).abs()), Int),
                            v => Real(v.number()?.abs()),
                        });
                    }
                    "ceiling" | "floor" | "round" | "truncate" => {
                        let a = pop(stack)?;
                        stack.push(match a {
                            Int(i) => Int(i),
                            v => {
                                let x = v.number()?;
                                Real(match op.as_str() {
                                    "ceiling" => x.ceil(),
                                    "floor" => x.floor(),
                                    "round" => (x + 0.5).floor(),
                                    _ => x.trunc(),
                                })
                            }
                        });
                    }
                    "sqrt" => {
                        let a = num(stack)?;
                        stack.push(Real(a.sqrt()));
                    }
                    "sin" => {
                        let a = num(stack)?;
                        stack.push(Real(a.to_radians().sin()));
                    }
                    "cos" => {
                        let a = num(stack)?;
                        stack.push(Real(a.to_radians().cos()));
                    }
                    "atan" => {
                        let (b, a) = (num(stack)?, num(stack)?);
                        let d = a.atan2(b).to_degrees();
                        stack.push(Real(if d < 0. { d + 360. } else { d }));
                    }
                    "exp" => {
                        let (b, a) = (num(stack)?, num(stack)?);
                        stack.push(Real(a.powf(b)));
                    }
                    "ln" => {
                        let a = num(stack)?;
                        stack.push(Real(a.ln()));
                    }
                    "log" => {
                        let a = num(stack)?;
                        stack.push(Real(a.log10()));
                    }
                    "cvi" => {
                        let a = num(stack)?;
                        stack.push(Int(a.trunc() as i64));
                    }
                    "cvr" => {
                        let a = num(stack)?;
                        stack.push(Real(a));
                    }
                    "eq" | "ne" | "gt" | "ge" | "lt" | "le" => {
                        let (b, a) = (pop(stack)?, pop(stack)?);
                        let r = match (a, b) {
                            (Bool(x), Bool(y)) => match op.as_str() {
                                "eq" => x == y,
                                "ne" => x != y,
                                _ => return None,
                            },
                            _ => {
                                let (x, y) = (a.number()?, b.number()?);
                                match op.as_str() {
                                    "eq" => x == y,
                                    "ne" => x != y,
                                    "gt" => x > y,
                                    "ge" => x >= y,
                                    "lt" => x < y,
                                    _ => x <= y,
                                }
                            }
                        };
                        stack.push(Bool(r));
                    }
                    "and" | "or" | "xor" => {
                        let (b, a) = (pop(stack)?, pop(stack)?);
                        stack.push(match (a, b) {
                            (Bool(x), Bool(y)) => Bool(match op.as_str() {
                                "and" => x && y,
                                "or" => x || y,
                                _ => x ^ y,
                            }),
                            (Int(x), Int(y)) => Int(match op.as_str() {
                                "and" => x & y,
                                "or" => x | y,
                                _ => x ^ y,
                            }),
                            _ => return None,
                        });
                    }
                    "not" => {
                        let a = pop(stack)?;
                        stack.push(match a {
                            Bool(b) => Bool(!b),
                            Int(i) => Int(!i),
                            _ => return None,
                        });
                    }
                    "bitshift" => {
                        let (s, a) = (int(stack)?, int(stack)?);
                        stack.push(Int(if s >= 0 {
                            u32::try_from(s)
                                .ok()
                                .and_then(|s| a.checked_shl(s))
                                .unwrap_or(0)
                        } else {
                            a >> s.unsigned_abs().min(63)
                        }));
                    }
                    "pop" => {
                        pop(stack)?;
                    }
                    "exch" => {
                        let n = stack.len();
                        if n < 2 {
                            return None;
                        }
                        stack.swap(n - 1, n - 2);
                    }
                    "dup" => {
                        let a = *stack.last()?;
                        stack.push(a);
                    }
                    "copy" => {
                        let n = usize::try_from(int(stack)?).ok()?;
                        let s = stack.len().checked_sub(n)?;
                        stack.extend_from_within(s..);
                    }
                    "index" => {
                        let n = usize::try_from(int(stack)?).ok()?;
                        let v = *stack.iter().rev().nth(n)?;
                        stack.push(v);
                    }
                    "roll" => {
                        let (j, n) = (int(stack)?, int(stack)?);
                        let s = stack.len().checked_sub(usize::try_from(n).ok()?)?;
                        if n > 0 {
                            let k = j.rem_euclid(n) as usize;
                            stack[s..].rotate_right(k);
                        }
                    }
                    _ => return None,
                }
            }
        }
    }
    Some(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use lopdf::dictionary;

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
        assert_eq!(evaluate(&doc, &reversed, &[0.5], 0), Some(vec![0.5]));
        assert_eq!(evaluate(&doc, &ramp(vec![]), &[0.5], 0), Some(vec![0.5]));
        let stitched = Object::Dictionary(dictionary! {
            "FunctionType" => 3, "Domain" => Vec::<Object>::new(), "Bounds" => Vec::<Object>::new(),
            "Encode" => vec![0.into(), 1.into()], "Functions" => vec![ramp(vec![0.into(), 1.into()])]
        });
        assert_eq!(evaluate(&doc, &stitched, &[0.5], 0), Some(vec![0.5]));

        // A list of functions that holds itself 100 times would take 100^8 steps.
        let id = doc.new_object_id();
        doc.set_object(id, vec![Object::Reference(id); 100]);
        let list = Object::Reference(id);
        assert_eq!(evaluate(&doc, &list, &[0.5], 0), None);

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
        assert_eq!(evaluate(&doc, &sampled, &[1., 1.], 0), None);

        let calculator = |program: &str| {
            let dict = dictionary! {
                "FunctionType" => 4, "Domain" => vec![0.into(), 1.into()], "Range" => vec![0.into(), 1.into()]
            };
            let stream = lopdf::Stream::new(dict, program.as_bytes().to_vec());
            evaluate(&doc, &Object::from(stream), &[0.5], 0)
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
        // These are words in the language, not numbers.
        assert_eq!(calculator("{nan}"), None);
        assert_eq!(calculator("{infinity}"), None);
        // Each step doubles the stack. Without a limit, 40 steps need terabytes.
        let doubling: String = (0..40).map(|n| format!("{} copy ", 1u64 << n)).collect();
        assert_eq!(calculator(&format!("{{{doubling}}}")), None);

        // Lab limits the wrong way round.
        let range = [100., -100., 100., -100.];
        let lab = lab_to_srgb(&[50., 0., 0.], &[0.9505, 1., 1.089], &range);
        assert!(lab.iter().all(|v| v.is_finite()), "{lab:?}");
    }

    #[test]
    fn device_and_separation_colors() {
        let doc = Document::with_version("1.7");
        let black = to_rgb(&doc, &Space::Cmyk, &[0., 0., 0., 1.]).unwrap();
        assert!(black.iter().all(|v| *v < 0.25), "{black:?}");
        assert_eq!(
            to_rgb(&doc, &Space::Cmyk, &[0., 0., 0., 0.]),
            Some([1., 1., 1.])
        );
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
            function: Some(function),
            none: false,
        };
        assert_eq!(to_rgb(&doc, &space, &[1.]), Some([0., 0., 1.]));
        assert_eq!(to_rgb(&doc, &space, &[0.]), Some([1., 1., 1.]));
    }

    #[test]
    fn decoded_samples_are_told_apart_by_filter() {
        let doc = Document::with_version("1.7");
        let dict = dictionary! {
            "FunctionType" => 0,
            "Domain" => vec![0.into(), 1.into()],
            "Range" => vec![0.into(), 1.into(), 0.into(), 1.into(), 0.into(), 1.into()],
            "Size" => vec![200.into()],
            "BitsPerSample" => 8
        };
        let mut flate = lopdf::Stream::new(dict.clone(), [10u8, 20, 30].repeat(200));
        flate.compress().unwrap();
        assert!(flate.dict.has(b"Filter") && flate.content.len() < 600);
        let raw = Object::from(lopdf::Stream::new(dict, flate.content.clone()));
        let flate = Object::from(flate);
        let first = |f: &Object| {
            evaluate(&doc, f, &[0.], 0).map(|out| {
                out.iter()
                    .map(|v| (v * 255.).round() as i64)
                    .collect::<Vec<_>>()
            })
        };
        let header = match &raw {
            Object::Stream(s) => s.content[..3].iter().map(|&b| b as i64).collect::<Vec<_>>(),
            _ => unreachable!(),
        };
        for flate_first in [false, true] {
            if flate_first {
                assert_eq!(first(&flate), Some(vec![10, 20, 30]));
            }
            assert_eq!(first(&raw), Some(header.clone()));
            assert_eq!(first(&flate), Some(vec![10, 20, 30]));
            clear_caches();
            assert!(SAMPLES.with(|c| c.borrow().is_empty()));
        }
    }

    #[test]
    fn lab_converts_to_unit_srgb() {
        let doc = Document::with_version("1.7");
        let lab = Space::Lab {
            white: [0.9642, 1., 0.8249],
            range: [-128., 127., -128., 127.],
        };
        let rgb = to_rgb(&doc, &lab, &[53.726, -64., 31.]).unwrap();
        assert!(rgb.iter().all(|&v| (0. ..=1.).contains(&v)), "{rgb:?}");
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
            evaluate(&doc, &f("{0 0}", 4), &[0.25, 0.5], 0),
            Some(vec![0.25, 0.5, 0., 0.])
        );
        assert_eq!(
            evaluate(&doc, &f("{exch 0 0 4 1 roll}", 4), &[0.25, 0.5], 0),
            Some(vec![0., 0.5, 0.25, 0.])
        );
        let branch = f("{pop dup 0.5 gt {1 sub neg} {2 mul} ifelse}", 1);
        assert_eq!(evaluate(&doc, &branch, &[0.75, 0.], 0), Some(vec![0.25]));
        assert_eq!(evaluate(&doc, &branch, &[0.25, 0.], 0), Some(vec![0.5]));
        assert_eq!(evaluate(&doc, &f("{add 3 index}", 1), &[1., 2.], 0), None);
        assert_eq!(evaluate(&doc, &f("{add {pop} if}", 1), &[0., 0.], 0), None);
    }

    #[test]
    fn ps_parse_rejects_deeply_nested_braces_without_stack_overflow() {
        let mut deep = Vec::with_capacity(8000);
        deep.resize(4000, b'{');
        deep.resize(8000, b'}');
        assert!(ps_parse(&deep).is_none());
    }

    #[test]
    fn calrgb_converts_gamma_matrix_and_bradford_whitepoint() {
        let doc = Document::with_version("1.7");
        let srgb_d65 = Space::CalRgb(Arc::new(CalRgb::new(
            [0.95047, 1.0, 1.08883],
            Some([1.0, 1.0, 1.0]),
            Some([
                0.4124564, 0.2126729, 0.0193339, 0.3575761, 0.7151522, 0.1191920, 0.1804375,
                0.0721750, 0.9503041,
            ]),
        )));
        let mid = to_rgb(&doc, &srgb_d65, &[0.5, 0.5, 0.5]).unwrap();
        // Linear 0.5 luminance -> sRGB companded ~0.7354.
        for ch in mid {
            assert!((ch - 0.7354).abs() < 0.005, "expected ~0.7354, got {mid:?}");
        }
        let white = to_rgb(&doc, &srgb_d65, &[1.0, 1.0, 1.0]).unwrap();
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
        let red = to_rgb(&doc, &srgb_d50, &[1.0, 0.0, 0.0]).unwrap();
        assert!(
            red[0] > 0.98 && red[1] < 0.03 && red[2] < 0.03,
            "expected sRGB red, got {red:?}"
        );
    }
}
