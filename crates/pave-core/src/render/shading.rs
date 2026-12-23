// Copyright 2026 Matias Miranda Noriega (NullPtrError)
// SPDX-License-Identifier: MPL-2.0

//! Clean-room ISO 32000-1 section 8.7.4 shading evaluation (Type 1 Function-based,
//! Type 2 Axial, and Type 3 Radial shadings).

use crate::color::{parse_space, to_rgb, ColorReading, Space};
use crate::content_model::invert;
use crate::function::Function;
use crate::pdf_utils::{get_array, get_bool, get_dict, get_dict_entry, get_number, resolve};
use lopdf::{Dictionary, Document, ObjectId};
use std::sync::Arc;

/// Parsed shading dictionary ready for point sampling in shading coordinate space.
#[derive(Debug)]
pub struct Shading {
    space: Space,
    bbox: Option<[f64; 4]>,
    function: Arc<Function>,
    kind: ShadingKind,
}

#[derive(Debug)]
enum ShadingKind {
    /// Type 1: Function-based shading (ISO 32000-1, 8.7.4.5.2).
    Function {
        inv_matrix: [f64; 6],
        domain: [f64; 4],
    },
    /// Type 2: Axial shading (ISO 32000-1, 8.7.4.5.3).
    Axial {
        x0: f64,
        y0: f64,
        dx: f64,
        dy: f64,
        len_sq: f64,
        t0: f64,
        t1: f64,
        extend: [bool; 2],
    },
    /// Type 3: Radial shading (ISO 32000-1, 8.7.4.5.4).
    Radial {
        x0: f64,
        y0: f64,
        r0: f64,
        dx: f64,
        dy: f64,
        dr: f64,
        t0: f64,
        t1: f64,
        extend: [bool; 2],
    },
}

fn nums(doc: &Document, dict: &Dictionary, key: &[u8]) -> Option<Vec<f64>> {
    let arr = get_dict_entry(doc, dict, key).and_then(|o| get_array(doc, o))?;
    arr.iter()
        .map(|item| resolve(doc, item).and_then(get_number))
        .collect()
}

fn extend_flags(doc: &Document, dict: &Dictionary) -> [bool; 2] {
    get_dict_entry(doc, dict, b"Extend")
        .and_then(|o| get_array(doc, o))
        .map(|a| {
            [
                a.first()
                    .and_then(|o| resolve(doc, o))
                    .and_then(get_bool)
                    .unwrap_or(false),
                a.get(1)
                    .and_then(|o| resolve(doc, o))
                    .and_then(get_bool)
                    .unwrap_or(false),
            ]
        })
        .unwrap_or([false, false])
}

impl Shading {
    /// Parses a shading dictionary referenced by `id`. Returns `None` for unsupported
    /// shading types (e.g., mesh types 4-7) or incomplete dictionaries.
    pub fn parse(doc: &Document, id: ObjectId, reading: &ColorReading) -> Option<Self> {
        let obj = doc.get_object(id).ok()?;
        let dict = get_dict(doc, obj)?;
        Self::parse_dict(doc, dict, reading)
    }

    pub fn parse_dict(doc: &Document, dict: &Dictionary, reading: &ColorReading) -> Option<Self> {
        let shading_type = get_dict_entry(doc, dict, b"ShadingType")?.as_i64().ok()?;
        let cs_obj = dict.get(b"ColorSpace").ok()?;
        let space = parse_space(doc, cs_obj, reading);
        let bbox = nums(doc, dict, b"BBox").filter(|v| v.len() >= 4).map(|v| {
            [
                v[0].min(v[2]),
                v[1].min(v[3]),
                v[0].max(v[2]),
                v[1].max(v[3]),
            ]
        });
        let function = reading.functions.read(doc, dict.get(b"Function").ok()?)?;

        let kind = match shading_type {
            1 => {
                let matrix = nums(doc, dict, b"Matrix")
                    .filter(|v| v.len() >= 6)
                    .map(|v| [v[0], v[1], v[2], v[3], v[4], v[5]])
                    .unwrap_or([1.0, 0.0, 0.0, 1.0, 0.0, 0.0]);
                let inv_matrix = invert(matrix)?;
                let domain = nums(doc, dict, b"Domain")
                    .filter(|v| v.len() >= 4)
                    .map(|v| [v[0], v[1], v[2], v[3]])
                    .unwrap_or([0.0, 1.0, 0.0, 1.0]);
                ShadingKind::Function { inv_matrix, domain }
            }
            2 => {
                let coords = nums(doc, dict, b"Coords").filter(|v| v.len() >= 4)?;
                let (x0, y0, x1, y1) = (coords[0], coords[1], coords[2], coords[3]);
                let (dx, dy) = (x1 - x0, y1 - y0);
                let len_sq = dx * dx + dy * dy;
                if len_sq <= 1e-18 {
                    return None;
                }
                let domain = nums(doc, dict, b"Domain")
                    .filter(|v| v.len() >= 2)
                    .map(|v| [v[0], v[1]])
                    .unwrap_or([0.0, 1.0]);
                let extend = extend_flags(doc, dict);
                ShadingKind::Axial {
                    x0,
                    y0,
                    dx,
                    dy,
                    len_sq,
                    t0: domain[0],
                    t1: domain[1],
                    extend,
                }
            }
            3 => {
                let coords = nums(doc, dict, b"Coords").filter(|v| v.len() >= 6)?;
                let (x0, y0, r0, x1, y1, r1) = (
                    coords[0], coords[1], coords[2], coords[3], coords[4], coords[5],
                );
                let domain = nums(doc, dict, b"Domain")
                    .filter(|v| v.len() >= 2)
                    .map(|v| [v[0], v[1]])
                    .unwrap_or([0.0, 1.0]);
                let extend = extend_flags(doc, dict);
                ShadingKind::Radial {
                    x0,
                    y0,
                    r0,
                    dx: x1 - x0,
                    dy: y1 - y0,
                    dr: r1 - r0,
                    t0: domain[0],
                    t1: domain[1],
                    extend,
                }
            }
            _ => return None,
        };

        Some(Self {
            space,
            bbox,
            function,
            kind,
        })
    }

    /// The most work that `sample` takes, as `Function::cost` counts it.
    pub fn cost(&self) -> usize {
        (self.function.cost() + self.space.cost()) as usize
    }

    /// Evaluates the shading at point `(sx, sy)` in shading coordinate space.
    /// Returns `None` if `(sx, sy)` falls outside `/BBox` or the painted shading domain.
    pub fn sample(&self, sx: f64, sy: f64) -> Option<[f64; 3]> {
        if let Some([x0, y0, x1, y1]) = self.bbox {
            if sx < x0 || sx > x1 || sy < y0 || sy > y1 {
                return None;
            }
        }
        let values = match &self.kind {
            ShadingKind::Function { inv_matrix, domain } => {
                let u = inv_matrix[0] * sx + inv_matrix[2] * sy + inv_matrix[4];
                let v = inv_matrix[1] * sx + inv_matrix[3] * sy + inv_matrix[5];
                if u < domain[0] || u > domain[1] || v < domain[2] || v > domain[3] {
                    return None;
                }
                self.function.evaluate(&[u, v])?
            }
            ShadingKind::Axial {
                x0,
                y0,
                dx,
                dy,
                len_sq,
                t0,
                t1,
                extend,
            } => {
                let s = ((sx - *x0) * *dx + (sy - *y0) * *dy) / *len_sq;
                let s = if s < 0.0 {
                    if extend[0] {
                        0.0
                    } else {
                        return None;
                    }
                } else if s > 1.0 {
                    if extend[1] {
                        1.0
                    } else {
                        return None;
                    }
                } else {
                    s
                };
                let t = *t0 + (*t1 - *t0) * s;
                self.function.evaluate(&[t])?
            }
            ShadingKind::Radial {
                x0,
                y0,
                r0,
                dx,
                dy,
                dr,
                t0,
                t1,
                extend,
            } => {
                let px = sx - *x0;
                let py = sy - *y0;
                // Solve ||(px - s*dx, py - s*dy)||^2 = (r0 + s*dr)^2:
                // (dx^2 + dy^2 - dr^2)*s^2 - 2*(px*dx + py*dy + r0*dr)*s + (px^2 + py^2 - r0^2) = 0
                let a = dx * dx + dy * dy - dr * dr;
                let b_half = -(px * dx + py * dy + r0 * dr);
                let c = px * px + py * py - r0 * r0;
                let valid = |s: f64| -> bool {
                    if r0 + s * dr < -1e-9 {
                        return false;
                    }
                    if s < 0.0 && !extend[0] {
                        return false;
                    }
                    if s > 1.0 && !extend[1] {
                        return false;
                    }
                    true
                };
                let chosen = if a.abs() <= 1e-15 {
                    if b_half.abs() <= 1e-15 {
                        return None;
                    }
                    let s = -c / (2.0 * b_half);
                    valid(s).then_some(s)?
                } else {
                    let disc = b_half * b_half - a * c;
                    if disc < 0.0 {
                        return None;
                    }
                    let root = disc.sqrt();
                    let s1 = (-b_half + root) / a;
                    let s2 = (-b_half - root) / a;
                    let (hi, lo) = if s1 >= s2 { (s1, s2) } else { (s2, s1) };
                    if valid(hi) {
                        hi
                    } else if valid(lo) {
                        lo
                    } else {
                        return None;
                    }
                };
                let s = chosen.clamp(0.0, 1.0);
                let t = *t0 + (*t1 - *t0) * s;
                self.function.evaluate(&[t])?
            }
        };
        to_rgb(&self.space, &values)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use lopdf::dictionary;

    #[test]
    fn axial_shading_interpolates_linearly() {
        let mut doc = Document::with_version("1.7");
        let fn_dict = dictionary! {
            "FunctionType" => 2,
            "Domain" => vec![0.into(), 1.into()],
            "C0" => vec![0.0.into(), 0.0.into(), 0.0.into()],
            "C1" => vec![1.0.into(), 1.0.into(), 1.0.into()],
            "N" => 1.0,
        };
        let sh_id = doc.add_object(dictionary! {
            "ShadingType" => 2,
            "ColorSpace" => "DeviceRGB",
            "Coords" => vec![0.into(), 0.into(), 100.into(), 0.into()],
            "Function" => fn_dict,
            "Extend" => vec![true.into(), false.into()],
        });
        let sh =
            Shading::parse(&doc, sh_id, &ColorReading::default()).expect("valid axial shading");
        let mid = sh.sample(50.0, 20.0).expect("midpoint");
        assert!((mid[0] - 0.5).abs() < 1e-9);
        let left = sh.sample(-10.0, 0.0).expect("extended start");
        assert!(left[0].abs() < 1e-9);
        assert!(sh.sample(110.0, 0.0).is_none());
    }
}
