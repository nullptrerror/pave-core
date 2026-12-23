// Copyright 2026 Matias Miranda Noriega (NullPtrError)
// SPDX-License-Identifier: MPL-2.0

//! Fill and stroke colours as sRGB triples (`0.0..=1.0`), resolved from the current PDF
//! colour space: device spaces, ICCBased (`crate::icc`, or transforms of `ColorHooks`),
//! CalGray/CalRGB, CIE L*a*b*, Indexed, and Separation/DeviceN through sampled (type 0),
//! exponential (type 2), stitching (type 3), or PostScript calculator (type 4) tint
//! transforms (ISO 32000-1, 8.6; `crate::function`). Patterns evaluate to `None`.

use crate::function::{within, Function, Functions};
use crate::hooks::{ColorHooks, ColorTransform};
use crate::icc::Profile;
use crate::pdf_utils::{decompress_stream_or_raw, ReadOnce};
use lopdf::{Dictionary, Document, Object, ObjectId};
use std::sync::Arc;

pub type Rgb = [f64; 3];

/// Colorants of a DeviceN space (ISO 32000-1, Table C.1).
const MAX_COLORANTS: usize = 32;
/// Bytes of the table of an Indexed space: 256 colours of 32 colorants need an eighth of it.
const MAX_TABLE_BYTES: usize = 64 << 10;

#[derive(Clone, Debug)]
pub enum Space {
    Gray,
    Rgb,
    /// DeviceCMYK, with a transform of `ColorHooks` if there is one.
    Cmyk(Option<Arc<dyn ColorTransform>>),
    /// ICCBased with a profile that differs from the device space of as many components.
    Icc {
        components: usize,
        transform: Arc<dyn ColorTransform>,
    },
    /// CalGray (ISO 32000-1, 8.6.5.2). Grey has no hue, so only `/Gamma` counts.
    CalGray(f64),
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
            Space::Gray | Space::CalGray(_) | Space::Indexed { .. } => 1,
            Space::Rgb | Space::CalRgb(_) | Space::Lab { .. } => 3,
            Space::Cmyk(_) => 4,
            Space::Icc { components, .. } | Space::Tint { components, .. } => *components,
            Space::Pattern(_) => 0,
            Space::Unknown(n) => *n,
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
            Space::Icc { transform, .. } | Space::Cmyk(Some(transform)) => transform.cost(),
            _ => 1,
        }
    }

    /// Whether the colours of the space can be found, as far as the space itself says it.
    pub fn is_readable(&self) -> bool {
        match self {
            Space::Unknown(_) | Space::Pattern(_) => false,
            Space::Indexed { base, .. } => base.is_readable(),
            Space::Tint {
                alternate,
                function,
                none,
                ..
            } => *none || function.is_some() && alternate.is_readable(),
            _ => true,
        }
    }

    /// Initial colour of the space (ISO 32000-1, 8.6.5): black, tint 1.0, or index 0.
    pub fn initial(&self) -> Vec<f64> {
        match self {
            Space::Cmyk(_) => vec![0., 0., 0., 1.],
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

fn device(name: &[u8], reading: &ColorReading) -> Option<Space> {
    match name {
        b"DeviceGray" | b"G" | b"CalGray" => Some(Space::Gray),
        b"DeviceRGB" | b"RGB" | b"CalRGB" => Some(Space::Rgb),
        b"DeviceCMYK" | b"CMYK" => Some(reading.cmyk()),
        b"Pattern" => Some(Space::Pattern(None)),
        b"Lab" => Some(Space::Lab {
            white: D50,
            range: [-100., 100., -100., 100.],
        }),
        _ => None,
    }
}

/// What colour spaces of a document share. Each is read once.
#[derive(Default)]
pub struct ColorReading {
    pub functions: Functions,
    profiles: ReadOnce<(ObjectId, usize), Option<Space>>,
    hooks: Option<Arc<dyn ColorHooks>>,
    cmyk: Option<Arc<dyn ColorTransform>>,
}

impl ColorReading {
    pub fn new(hooks: Option<Arc<dyn ColorHooks>>) -> Self {
        Self {
            cmyk: hooks.as_ref().and_then(|hooks| hooks.cmyk_transform()),
            hooks,
            ..Self::default()
        }
    }

    /// The space DeviceCMYK.
    pub fn cmyk(&self) -> Space {
        Space::Cmyk(self.cmyk.clone())
    }

    /// The space of an ICC profile, if it can be used.
    fn icc_space(&self, doc: &Document, stream: &Object, components: usize) -> Option<Space> {
        let key = stream.as_reference().ok().map(|id| (id, components));
        self.profiles.get(key, || {
            let stream = resolve(doc, stream).as_stream().ok()?;
            let hooks = self.hooks.as_ref();
            if let Some(transform) = hooks.and_then(|h| h.icc_transform(doc, stream, components)) {
                return Some(Space::Icc {
                    components,
                    transform,
                });
            }
            let profile = Profile::from_stream(stream, components)?;
            Some(match components {
                1 if profile.is_srgb() => Space::Gray,
                3 if profile.is_srgb() => Space::Rgb,
                _ => Space::Icc {
                    components,
                    transform: Arc::new(profile),
                },
            })
        })
    }
}

/// Resolves a colour space named by a `cs`/`CS` operand.
pub fn space_from_resource(
    doc: &Document,
    resources: &Dictionary,
    name: &[u8],
    reading: &ColorReading,
) -> Space {
    if let Some(space) = device(name, reading) {
        return space;
    }
    let entry = resources
        .get_opt(b"ColorSpace")
        .map(|o| resolve(doc, o))
        .and_then(|o| o.as_dict().ok())
        .and_then(|d| d.get(name).ok());
    entry
        .map(|e| parse_space(doc, e, reading))
        .unwrap_or(Space::Unknown(0))
}

pub fn parse_space(doc: &Document, object: &Object, reading: &ColorReading) -> Space {
    space_at(doc, object, 0, reading)
}

fn space_at(doc: &Document, object: &Object, depth: usize, reading: &ColorReading) -> Space {
    if depth > 8 {
        return Space::Unknown(0);
    }
    let space = |object: &Object| space_at(doc, object, depth + 1, reading);
    match resolve(doc, object) {
        Object::Name(name) => device(name, reading).unwrap_or(Space::Unknown(0)),
        Object::Array(items) => {
            let family = items
                .first()
                .and_then(|o| resolve(doc, o).as_name().ok())
                .unwrap_or(b"");
            match family {
                b"ICCBased" => {
                    let Some(profile) = items.get(1) else {
                        return Space::Unknown(0);
                    };
                    let stream = resolve(doc, profile).as_stream().ok();
                    let entry = |key: &[u8]| stream.and_then(|s| s.dict.get_opt(key));
                    let n = (entry(b"N").and_then(|n| resolve(doc, n).as_i64().ok())).unwrap_or(3);
                    let components = match n {
                        1 | 4 => n as usize,
                        _ => 3,
                    };
                    if let Some(space) = reading.icc_space(doc, profile, components) {
                        return space;
                    }
                    // Another space stands for a profile that cannot be used (ISO 32000-1,
                    // Table 66).
                    match entry(b"Alternate").map(space) {
                        Some(Space::Pattern(_) | Space::Unknown(_) | Space::Indexed { .. }) => None,
                        other => other.filter(|other| other.components() == components),
                    }
                    .unwrap_or(match components {
                        1 => Space::Gray,
                        4 => reading.cmyk(),
                        _ => Space::Rgb,
                    })
                }
                b"CalGray" | b"CalRGB" | b"Lab" => {
                    let entries = items.get(1).and_then(|o| resolve(doc, o).as_dict().ok());
                    let entry = |key| Some(resolve(doc, entries?.get_opt(key)?));
                    cie_space(doc, family, entry)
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
                        function: items.get(3).and_then(|f| reading.functions.read(doc, f)),
                        none,
                    }
                }
                // A space without parameters can also be an array with only its name.
                name => device(name, reading).unwrap_or(Space::Unknown(0)),
            }
        }
        _ => Space::Unknown(0),
    }
}

/// `CalGray`, `CalRGB` or `Lab` with the entries of its dictionary (ISO 32000-1, 8.6.5).
fn cie_space<'a>(
    doc: &'a Document,
    family: &[u8],
    entry: impl Fn(&'static [u8]) -> Option<&'a Object>,
) -> Space {
    fn numbers<const N: usize>(doc: &Document, list: Option<&Object>) -> Option<[f64; N]> {
        let items = list?.as_array().ok()?.iter().take(9);
        let numbers: Vec<_> = items.filter_map(|v| number(resolve(doc, v))).collect();
        numbers.get(..N)?.try_into().ok()
    }
    let white = numbers::<3>(doc, entry(b"WhitePoint"));
    match (family, white) {
        // Every one of them needs a white point.
        (b"CalGray", None) => Space::Gray,
        (b"CalRGB", None) => Space::Rgb,
        (b"CalGray", Some(_)) => match entry(b"Gamma").map_or(Some(1.), number) {
            Some(gamma) if gamma > 0. && gamma.is_finite() => Space::CalGray(gamma),
            _ => Space::Gray,
        },
        (b"CalRGB", Some(white)) => {
            let (gamma, matrix) = (entry(b"Gamma"), entry(b"Matrix"));
            Space::CalRgb(Arc::new(CalRgb::new(
                white,
                numbers(doc, gamma),
                numbers(doc, matrix),
            )))
        }
        _ => Space::Lab {
            white: white.unwrap_or(D50),
            range: numbers(doc, entry(b"Range")).unwrap_or([-100., 100., -100., 100.]),
        },
    }
}

/// Converts colour components in `space` to sRGB (`0.0..=1.0`).
pub fn to_rgb(space: &Space, components: &[f64]) -> Option<Rgb> {
    let c = |i: usize| components.get(i).copied().unwrap_or(0.).clamp(0., 1.);
    match space {
        Space::Gray => Some([c(0); 3]),
        Space::Rgb => Some([c(0), c(1), c(2)]),
        Space::Icc {
            components,
            transform,
        } => {
            let mut color = [0.; 4];
            let color = &mut color[..(*components).min(4)];
            for (i, value) in color.iter_mut().enumerate() {
                *value = c(i);
            }
            Some(transform.eval(color))
        }
        Space::CalGray(gamma) => Some([compand(c(0).powf(*gamma)); 3]),
        Space::CalRgb(cal) => Some(cal_rgb_to_srgb(cal, [c(0), c(1), c(2)])),
        Space::Cmyk(None) => Some(cmyk_to_rgb(c(0), c(1), c(2), c(3))),
        Space::Cmyk(Some(transform)) => Some(transform.eval(&[c(0), c(1), c(2), c(3)])),
        Space::Lab { white, range } => Some(lab_to_srgb(components, white, range)),
        Space::Indexed { base, high, table } => {
            let index =
                (components.first().copied().unwrap_or(0.).round().max(0.) as usize).min(*high);
            let n = base.components();
            let entry: Vec<f64> = (0..n)
                .map(|i| table.get(index * n + i).copied().unwrap_or(0) as f64 / 255.)
                .collect();
            // The bytes stand for the whole range of each component (ISO 32000-1, 8.6.6.3).
            let entry = match **base {
                Space::Lab { range: r, .. } => vec![
                    entry[0] * 100.,
                    r[0] + entry[1] * (r[1] - r[0]),
                    r[2] + entry[2] * (r[3] - r[2]),
                ],
                _ => entry,
            };
            to_rgb(base, &entry)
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
            let output = function.as_ref()?.evaluate(components)?;
            to_rgb(alternate, &output)
        }
        Space::Pattern(_) | Space::Unknown(_) => None,
    }
}

/// Converts CIE L*a*b* (ISO 32000-1, 8.6.5.4) to sRGB.
fn lab_to_srgb(components: &[f64], white: &[f64; 3], range: &[f64; 4]) -> Rgb {
    let l = components.first().copied().unwrap_or(0.).clamp(0., 100.);
    let component = |i: usize| components.get(i).copied().unwrap_or(0.);
    let a = within(component(1), [range[0], range[1]]);
    let b = within(component(2), [range[2], range[3]]);
    xyz_to_srgb(lab_to_xyz([l, a, b], white), white)
}

/// CIE XYZ of a colour in CIE L*a*b* with this white point.
pub(crate) fn lab_to_xyz([l, a, b]: [f64; 3], white: &[f64; 3]) -> [f64; 3] {
    let g = |x: f64| {
        if x >= 6. / 29. {
            x * x * x
        } else {
            (108. / 841.) * (x - 4. / 29.)
        }
    };
    let y = (l + 16.) / 116.;
    [
        white[0] * g(y + a / 500.),
        white[1] * g(y),
        white[2] * g(y - b / 200.),
    ]
}

/// The value of a channel in sRGB for its linear light (IEC 61966-2-1).
fn compand(light: f64) -> f64 {
    let light = light.clamp(0., 1.);
    if light <= 0.0031308 {
        12.92 * light
    } else {
        1.055 * light.powf(1. / 2.4) - 0.055
    }
}

/// Converts CIE XYZ with this white point to sRGB. Bradford chromatic adaptation takes the white
/// point to that of sRGB (D65).
pub(crate) fn xyz_to_srgb([x, y, z]: [f64; 3], white: &[f64; 3]) -> Rgb {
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
    let src_cone = to_cone(*white);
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
    // CIE XYZ (D65) -> linear sRGB (IEC 61966-2.1).
    let rl = 3.2404542 * xd - 1.5371385 * yd - 0.4985314 * zd;
    let gl = -0.9692660 * xd + 1.8760108 * yd + 0.0415560 * zd;
    let bl = 0.0556434 * xd - 0.2040259 * yd + 1.0572252 * zd;
    [compand(rl), compand(gl), compand(bl)]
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

pub(crate) const D50: [f64; 3] = [0.9642, 1., 0.8249];
const D65: [f64; 3] = [0.95047, 1.0, 1.08883];

/// Converts a CalRGB triplet `(A, B, C)` to sRGB per ISO 32000-1, 8.6.5.3: applies `/Gamma` and
/// `/Matrix` (to CIE XYZ).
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

    xyz_to_srgb([x, y, z], &cal.white)
}

/// CalRGB colour space parameters (`/WhitePoint`, `/Gamma`, `/Matrix`).
#[derive(Debug)]
pub struct CalRgb {
    pub white: [f64; 3],
    pub gamma: Option<[f64; 3]>,
    pub matrix: Option<[f64; 9]>,
}

impl CalRgb {
    pub fn new(white: [f64; 3], gamma: Option<[f64; 3]>, matrix: Option<[f64; 9]>) -> Self {
        CalRgb {
            white,
            gamma,
            matrix,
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
        let black = to_rgb(&Space::Cmyk(None), &[0., 0., 0., 1.]).unwrap();
        assert!(black.iter().all(|v| *v < 0.25), "{black:?}");
        assert_eq!(
            to_rgb(&Space::Cmyk(None), &[0., 0., 0., 0.]),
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

    /// The contrast ratio to white.
    fn ratio(space: &Object, color: &[f64]) -> f64 {
        let space = parse_space(&Document::new(), space, &ColorReading::default());
        let light = to_rgb(&space, color).unwrap().map(|v| {
            if v <= 0.04045 {
                v / 12.92
            } else {
                ((v + 0.055) / 1.055).powf(2.4)
            }
        });
        1.05 / (0.2126 * light[0] + 0.7152 * light[1] + 0.0722 * light[2] + 0.05)
    }

    /// Expected ratios are calculated from the formulas of ISO 32000-1, 8.6.5 and 8.6.6.3.
    #[test]
    fn cie_spaces_follow_their_dictionaries() {
        let numbers = |values: &[f32]| values.iter().map(|&v| v.into()).collect::<Vec<Object>>();
        let (d50, d65) = ([0.9642, 1., 0.8249], [0.95047, 1., 1.08883]);
        let space = |family: &str, entries| {
            Object::from(vec![
                Object::Name(family.into()),
                Object::Dictionary(entries),
            ])
        };
        let gray = |gamma: Option<f32>| {
            let mut entries = dictionary! { "WhitePoint" => numbers(&d65) };
            if let Some(gamma) = gamma {
                entries.set("Gamma", gamma);
            }
            space("CalGray", entries)
        };
        let lab = |white: &[f32], limit: f32| {
            let range = [-limit, limit, -limit, limit];
            let entries =
                dictionary! { "WhitePoint" => numbers(white), "Range" => numbers(&range) };
            space("Lab", entries)
        };
        let palette = |base: Object| {
            let table = Object::string_literal(vec![115, 224, 208]);
            Object::from(vec![
                Object::Name(b"Indexed".to_vec()),
                base,
                0.into(),
                table,
            ])
        };
        for (space, color, expected) in [
            (gray(None), &[0.45] as &[f64], 2.10),
            (gray(Some(1.)), &[0.45], 2.10),
            (gray(Some(1.8)), &[0.45], 3.65),
            // No gamma at all.
            (gray(Some(0.)), &[0.45], 4.76),
            (lab(&d50, 100.), &[55.5, 85., -95.], 4.03),
            (lab(&d65, 100.), &[55.5, 85., -95.], 4.20),
            (lab(&d65, 100.), &[100., 0., 0.], 1.),
            (palette(lab(&d50, 100.)), &[0.], 5.27),
            (palette(lab(&d50, 128.)), &[0.], 4.37),
        ] {
            let found = ratio(&space, color);
            assert!((found - expected).abs() < 0.05, "{found} for {space:?}");
        }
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
