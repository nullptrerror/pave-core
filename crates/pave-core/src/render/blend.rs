// Copyright 2026 Matias Miranda Noriega (NullPtrError)
// SPDX-License-Identifier: MPL-2.0

//! ISO 32000-1 section 11.3 blend modes (Tables 136 and 137) and transparency compositing.

/// Standard PDF blend modes (ISO 32000-1, 11.3.5).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum BlendMode {
    #[default]
    Normal,
    Multiply,
    Screen,
    Overlay,
    Darken,
    Lighten,
    ColorDodge,
    ColorBurn,
    HardLight,
    SoftLight,
    Difference,
    Exclusion,
    Hue,
    Saturation,
    Color,
    Luminosity,
}

impl BlendMode {
    pub fn from_name(name: Option<&str>) -> Self {
        match name {
            None | Some("Normal") | Some("Compatible") => Self::Normal,
            Some("Multiply") => Self::Multiply,
            Some("Screen") => Self::Screen,
            Some("Overlay") => Self::Overlay,
            Some("Darken") => Self::Darken,
            Some("Lighten") => Self::Lighten,
            Some("ColorDodge") => Self::ColorDodge,
            Some("ColorBurn") => Self::ColorBurn,
            Some("HardLight") => Self::HardLight,
            Some("SoftLight") => Self::SoftLight,
            Some("Difference") => Self::Difference,
            Some("Exclusion") => Self::Exclusion,
            Some("Hue") => Self::Hue,
            Some("Saturation") => Self::Saturation,
            Some("Color") => Self::Color,
            Some("Luminosity") => Self::Luminosity,
            _ => Self::Normal,
        }
    }

    pub fn is_normal(self) -> bool {
        matches!(self, Self::Normal)
    }
}

/// Evaluates blend function `B(cb, cs)` in sRGB (`0.0..=1.0`) per ISO 32000-1 Tables 136-137.
pub fn blend_rgb(mode: BlendMode, cb: [f64; 3], cs: [f64; 3]) -> [f64; 3] {
    match mode {
        BlendMode::Normal => cs,
        BlendMode::Multiply => [cb[0] * cs[0], cb[1] * cs[1], cb[2] * cs[2]],
        BlendMode::Screen => [
            screen(cb[0], cs[0]),
            screen(cb[1], cs[1]),
            screen(cb[2], cs[2]),
        ],
        BlendMode::Overlay => [
            hard_light(cs[0], cb[0]),
            hard_light(cs[1], cb[1]),
            hard_light(cs[2], cb[2]),
        ],
        BlendMode::Darken => [cb[0].min(cs[0]), cb[1].min(cs[1]), cb[2].min(cs[2])],
        BlendMode::Lighten => [cb[0].max(cs[0]), cb[1].max(cs[1]), cb[2].max(cs[2])],
        BlendMode::ColorDodge => [
            color_dodge(cb[0], cs[0]),
            color_dodge(cb[1], cs[1]),
            color_dodge(cb[2], cs[2]),
        ],
        BlendMode::ColorBurn => [
            color_burn(cb[0], cs[0]),
            color_burn(cb[1], cs[1]),
            color_burn(cb[2], cs[2]),
        ],
        BlendMode::HardLight => [
            hard_light(cb[0], cs[0]),
            hard_light(cb[1], cs[1]),
            hard_light(cb[2], cs[2]),
        ],
        BlendMode::SoftLight => [
            soft_light(cb[0], cs[0]),
            soft_light(cb[1], cs[1]),
            soft_light(cb[2], cs[2]),
        ],
        BlendMode::Difference => [
            (cb[0] - cs[0]).abs(),
            (cb[1] - cs[1]).abs(),
            (cb[2] - cs[2]).abs(),
        ],
        BlendMode::Exclusion => [
            cb[0] + cs[0] - 2.0 * cb[0] * cs[0],
            cb[1] + cs[1] - 2.0 * cb[1] * cs[1],
            cb[2] + cs[2] - 2.0 * cb[2] * cs[2],
        ],
        // Non-separable blend modes (ISO 32000-1, 11.3.5 Table 137).
        BlendMode::Hue => set_lum(set_sat(cs, sat(cb)), lum(cb)),
        BlendMode::Saturation => set_lum(set_sat(cb, sat(cs)), lum(cb)),
        BlendMode::Color => set_lum(cs, lum(cb)),
        BlendMode::Luminosity => set_lum(cb, lum(cs)),
    }
}

#[inline]
fn screen(b: f64, s: f64) -> f64 {
    b + s - b * s
}

#[inline]
fn color_dodge(b: f64, s: f64) -> f64 {
    if b <= 0.0 {
        0.0
    } else if s >= 1.0 {
        1.0
    } else {
        (b / (1.0 - s)).min(1.0)
    }
}

#[inline]
fn color_burn(b: f64, s: f64) -> f64 {
    if b >= 1.0 {
        1.0
    } else if s <= 0.0 {
        0.0
    } else {
        1.0 - ((1.0 - b) / s).min(1.0)
    }
}

#[inline]
fn hard_light(b: f64, s: f64) -> f64 {
    if s <= 0.5 {
        b * (2.0 * s)
    } else {
        screen(b, 2.0 * s - 1.0)
    }
}

#[inline]
fn soft_light(b: f64, s: f64) -> f64 {
    if s <= 0.5 {
        b - (1.0 - 2.0 * s) * b * (1.0 - b)
    } else {
        let d = if b <= 0.25 {
            ((16.0 * b - 12.0) * b + 4.0) * b
        } else {
            b.sqrt()
        };
        b + (2.0 * s - 1.0) * (d - b)
    }
}

/// ISO 32000-1 section 11.3.5 auxiliary luminosity function for RGB.
#[inline]
pub fn lum(c: [f64; 3]) -> f64 {
    0.3 * c[0] + 0.59 * c[1] + 0.11 * c[2]
}

#[inline]
fn sat(c: [f64; 3]) -> f64 {
    c[0].max(c[1]).max(c[2]) - c[0].min(c[1]).min(c[2])
}

fn clip_color(mut c: [f64; 3]) -> [f64; 3] {
    let l = lum(c);
    let n = c[0].min(c[1]).min(c[2]);
    let x = c[0].max(c[1]).max(c[2]);
    if n < 0.0 {
        let denom = l - n;
        if denom > 1e-12 {
            for ch in &mut c {
                *ch = l + ((*ch - l) * l) / denom;
            }
        }
    }
    if x > 1.0 {
        let denom = x - l;
        if denom > 1e-12 {
            for ch in &mut c {
                *ch = l + ((*ch - l) * (1.0 - l)) / denom;
            }
        }
    }
    [
        c[0].clamp(0.0, 1.0),
        c[1].clamp(0.0, 1.0),
        c[2].clamp(0.0, 1.0),
    ]
}

fn set_lum(c: [f64; 3], l: f64) -> [f64; 3] {
    let d = l - lum(c);
    clip_color([c[0] + d, c[1] + d, c[2] + d])
}

fn set_sat(c: [f64; 3], s: f64) -> [f64; 3] {
    let mut idx = [0usize, 1, 2];
    if c[idx[0]] > c[idx[1]] {
        idx.swap(0, 1);
    }
    if c[idx[1]] > c[idx[2]] {
        idx.swap(1, 2);
    }
    if c[idx[0]] > c[idx[1]] {
        idx.swap(0, 1);
    }
    let [lo, mid, hi] = idx;
    let mut out = [0.0; 3];
    if c[hi] > c[lo] {
        out[mid] = ((c[mid] - c[lo]) * s) / (c[hi] - c[lo]);
        out[hi] = s;
    }
    out[lo] = 0.0;
    out
}

/// Basic PDF compositing equation (ISO 32000-1, 11.3.3): composites non-premultiplied
/// source `(cs, alpha_s)` onto backdrop `(cb, alpha_b)` with blend mode `mode`.
pub fn composite(
    cb: [f64; 3],
    alpha_b: f64,
    cs: [f64; 3],
    alpha_s: f64,
    mode: BlendMode,
) -> ([f64; 3], f64) {
    let alpha_s = alpha_s.clamp(0.0, 1.0);
    let alpha_b = alpha_b.clamp(0.0, 1.0);
    if alpha_s <= 0.0 {
        return (cb, alpha_b);
    }
    if alpha_b <= 0.0 {
        return (cs, alpha_s);
    }
    let blended = blend_rgb(mode, cb, cs);
    let alpha_r = alpha_b + alpha_s - alpha_b * alpha_s;
    if alpha_r <= 1e-12 {
        return ([0.0; 3], 0.0);
    }
    let inv_s = 1.0 - alpha_s;
    let inv_b = 1.0 - alpha_b;
    let w_b = inv_s * alpha_b;
    let w_s = inv_b * alpha_s;
    let w_bs = alpha_b * alpha_s;
    let out = [
        ((w_b * cb[0] + w_s * cs[0] + w_bs * blended[0]) / alpha_r).clamp(0.0, 1.0),
        ((w_b * cb[1] + w_s * cs[1] + w_bs * blended[1]) / alpha_r).clamp(0.0, 1.0),
        ((w_b * cb[2] + w_s * cs[2] + w_bs * blended[2]) / alpha_r).clamp(0.0, 1.0),
    ];
    (out, alpha_r)
}

/// Composites source `(cs, alpha_s)` over an opaque backdrop `cb` (`alpha_b = 1.0`).
#[inline]
pub fn composite_over_opaque(
    cb: [f64; 3],
    cs: [f64; 3],
    alpha_s: f64,
    mode: BlendMode,
) -> [f64; 3] {
    let alpha_s = alpha_s.clamp(0.0, 1.0);
    if alpha_s <= 0.0 {
        return cb;
    }
    let blended = blend_rgb(mode, cb, cs);
    if alpha_s >= 1.0 {
        return [
            blended[0].clamp(0.0, 1.0),
            blended[1].clamp(0.0, 1.0),
            blended[2].clamp(0.0, 1.0),
        ];
    }
    let inv = 1.0 - alpha_s;
    [
        (inv * cb[0] + alpha_s * blended[0]).clamp(0.0, 1.0),
        (inv * cb[1] + alpha_s * blended[1]).clamp(0.0, 1.0),
        (inv * cb[2] + alpha_s * blended[2]).clamp(0.0, 1.0),
    ]
}

/// Non-isolated transparency group backdrop removal (ISO 32000-1, 11.4.4):
/// given the group's final composited colour `c_n` (which included initial backdrop `c_0`),
/// and accumulated group alpha `alpha_g`, computes the intrinsic group colour `c_g`.
pub fn remove_initial_backdrop(c_n: [f64; 3], c_0: [f64; 3], alpha_g: f64) -> [f64; 3] {
    if alpha_g <= 1e-12 {
        return [0.0; 3];
    }
    let k = (1.0 - alpha_g) / alpha_g;
    [
        (c_n[0] + (c_n[0] - c_0[0]) * k).clamp(0.0, 1.0),
        (c_n[1] + (c_n[1] - c_0[1]) * k).clamp(0.0, 1.0),
        (c_n[2] + (c_n[2] - c_0[2]) * k).clamp(0.0, 1.0),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn separable_blend_modes_match_spec() {
        let b = [0.6, 0.4, 0.2];
        let s = [0.5, 0.8, 0.25];
        assert_eq!(blend_rgb(BlendMode::Normal, b, s), s);
        let mul = blend_rgb(BlendMode::Multiply, b, s);
        assert!((mul[0] - 0.3).abs() < 1e-12);
        assert!((mul[1] - 0.32).abs() < 1e-12);
        assert!((mul[2] - 0.05).abs() < 1e-12);

        let scr = blend_rgb(BlendMode::Screen, b, s);
        assert!((scr[0] - (0.6 + 0.5 - 0.3)).abs() < 1e-12);

        let diff = blend_rgb(BlendMode::Difference, b, s);
        assert!((diff[0] - 0.1).abs() < 1e-12);
        assert!((diff[1] - 0.4).abs() < 1e-12);
    }

    #[test]
    fn composite_semi_transparent_over_white() {
        let out = composite_over_opaque([1.0, 1.0, 1.0], [0.0, 0.0, 0.0], 0.5, BlendMode::Normal);
        for c in out {
            assert!((c - 0.5).abs() < 1e-12);
        }
    }

    #[test]
    fn non_isolated_backdrop_removal_recovers_source() {
        let c0 = [1.0, 1.0, 1.0];
        let cs = [0.2, 0.4, 0.6];
        let alpha = 0.5;
        let cn = composite_over_opaque(c0, cs, alpha, BlendMode::Normal);
        let recovered = remove_initial_backdrop(cn, c0, alpha);
        for i in 0..3 {
            assert!((recovered[i] - cs[i]).abs() < 1e-9);
        }
    }
}
