// Copyright 2026 Matias Miranda Noriega (NullPtrError)
// SPDX-License-Identifier: MPL-2.0

//! Clean-room ISO 32000-1 sections 7.4 and 8.9 image stream decoding and sampling.

use crate::color::{parse_space, to_rgb, Space};
use crate::fasthash::FastMap;
use crate::pdf_utils::{get_array, get_bool, get_dict_entry, get_number, resolve};
use crate::walker::DocumentReading;
use flate2::{Decompress, FlushDecompress, Status};
use lopdf::filters::RowLayout;
use lopdf::{Dictionary, Document, Object, ObjectId, Stream};
use serde_json::Value;
use std::sync::{Arc, OnceLock};
use zune_jpeg::zune_core::colorspace::ColorSpace as JpegColorSpace;
use zune_jpeg::zune_core::options::DecoderOptions as JpegOptions;
use zune_jpeg::JpegDecoder;

/// Maximum pixel count decoded for a single image (guards memory on malformed/huge rasters).
pub const MAX_IMAGE_PIXELS: usize = 16_777_216;
/// Maximum byte size of the decoded samples of one image.
const MAX_DECOMPRESSED_BYTES: usize = 128 * 1024 * 1024;
/// Bytes that a filter may always hand to the next one. What it hands on is still compressed or
/// written as text, so that it can only be more if the stream itself is large.
const MAX_HANDED_ON_BYTES: usize = 16 * 1024 * 1024;
/// Filters of one image that are run at most. Files use one or two.
const MAX_FILTERS: usize = 16;
/// Work for the colours of all pixels of one image, as `Space::cost` counts it: about four seconds.
const MAX_COLOR_WORK: u64 = 1 << 30;

/// Optional explicit `/Mask` and/or `/SMask` streams evaluated lazily per sampled texel,
/// avoiding full-image RGBA expansion when contrast only queries a handful of glyph pixels.
struct AlphaMask {
    mask: Option<DecodedImage>,
    smask: Option<DecodedImage>,
    matte: Option<[f64; 3]>,
}

/// Decoded image raster ready for sampling in normalized PDF image space `[0, 1] x [0, 1]`.
pub struct DecodedImage {
    pub width: u32,
    pub height: u32,
    pub interpolate: bool,
    pixels: ImagePixels,
    alpha_mask: Option<Box<AlphaMask>>,
}

enum ImagePixels {
    /// Non-premultiplied 8-bit sRGB + alpha (`[r, g, b, a]` per pixel, row-major top-to-bottom).
    Rgba(Vec<u8>),
    /// Opaque 8-bit sRGB (`[r, g, b]` per pixel, alpha = 255, row-major top-to-bottom).
    Rgb(Vec<u8>),
    /// Opaque 8-bit sRGB grayscale (`g` per pixel, alpha = 255, row-major top-to-bottom).
    Gray(Vec<u8>),
    /// Opaque 1-bit packed monochrome (`row_bytes` per row, MSB-first) with precomputed sRGB endpoints.
    Mono1Bit {
        data: Vec<u8>,
        row_bytes: usize,
        zero_rgb: [f64; 3],
        one_rgb: [f64; 3],
    },
    /// 1-byte coverage mask for `/ImageMask true` (`255` = paint fill color, `0` = transparent).
    Stencil(Vec<u8>),
    /// 1-bit packed stencil mask for `/ImageMask true` (`row_bytes` per row, MSB-first).
    Stencil1Bit {
        data: Vec<u8>,
        row_bytes: usize,
        invert: bool,
    },
    /// Decoded raw 8-bit multi-channel samples converted lazily per sampled texel via `to_rgb`.
    RawU8 {
        data: Vec<u8>,
        src_w: usize,
        src_h: usize,
        channels: usize,
        stride: usize,
        has_alpha: bool,
        already_rgb: bool,
        space: Space,
        decode: Option<Vec<f64>>,
        color_key: Option<Vec<i64>>,
    },
    /// Large compressed Image XObject paired with a `/SMask`: base stream decoding is deferred
    /// until a sampled texel actually has non-zero soft-mask alpha.
    DeferredXObject {
        id: ObjectId,
        budget_bytes: usize,
        /// The cost of the colour space, which must not depend on whether the pixels are decoded.
        color_cost: usize,
        decoded: OnceLock<Option<Box<ImagePixels>>>,
        reading: Arc<DocumentReading>,
    },
}

impl ImagePixels {
    fn byte_size(&self) -> usize {
        match self {
            ImagePixels::Rgba(v)
            | ImagePixels::Rgb(v)
            | ImagePixels::Gray(v)
            | ImagePixels::Stencil(v) => v.len(),
            ImagePixels::Mono1Bit { data, .. }
            | ImagePixels::Stencil1Bit { data, .. }
            | ImagePixels::RawU8 { data, .. } => data.len(),
            ImagePixels::DeferredXObject { budget_bytes, .. } => *budget_bytes,
        }
    }

    #[inline]
    #[allow(clippy::too_many_arguments)]
    fn sample_pixel(
        &self,
        doc: &Document,
        width: usize,
        height: usize,
        x: usize,
        y: usize,
        idx: usize,
        fill_rgb: [f64; 3],
    ) -> ([f64; 3], f64) {
        match self {
            ImagePixels::Rgba(buf) => {
                let off = idx * 4;
                (
                    [
                        buf[off] as f64 / 255.0,
                        buf[off + 1] as f64 / 255.0,
                        buf[off + 2] as f64 / 255.0,
                    ],
                    buf[off + 3] as f64 / 255.0,
                )
            }
            ImagePixels::Rgb(buf) => {
                let off = idx * 3;
                (
                    [
                        buf[off] as f64 / 255.0,
                        buf[off + 1] as f64 / 255.0,
                        buf[off + 2] as f64 / 255.0,
                    ],
                    1.0,
                )
            }
            ImagePixels::Gray(buf) => {
                let g = buf[idx] as f64 / 255.0;
                ([g, g, g], 1.0)
            }
            ImagePixels::Mono1Bit {
                data,
                row_bytes,
                zero_rgb,
                one_rgb,
            } => {
                let bit = data
                    .get(y * *row_bytes + (x >> 3))
                    .map_or(0, |&b| (b >> (7 - (x & 7))) & 1);
                (if bit == 1 { *one_rgb } else { *zero_rgb }, 1.0)
            }
            ImagePixels::Stencil(buf) => (fill_rgb, buf[idx] as f64 / 255.0),
            ImagePixels::Stencil1Bit {
                data,
                row_bytes,
                invert,
            } => {
                let bit = data
                    .get(y * *row_bytes + (x >> 3))
                    .map_or(0, |&b| (b >> (7 - (x & 7))) & 1);
                let paint = if *invert { bit == 1 } else { bit == 0 };
                (fill_rgb, if paint { 1.0 } else { 0.0 })
            }
            ImagePixels::RawU8 {
                data,
                src_w,
                src_h,
                channels,
                stride,
                has_alpha,
                already_rgb,
                space,
                decode,
                color_key,
            } => {
                let sx = if *src_w == width {
                    x
                } else {
                    (x * *src_w / width).min(*src_w - 1)
                };
                let sy = if *src_h == height {
                    y
                } else {
                    (y * *src_h / height).min(*src_h - 1)
                };
                let src = (sy * *src_w + sx) * *stride;
                if src + *stride > data.len() {
                    return ([1.0, 1.0, 1.0], 1.0);
                }
                let mut keyed = color_key
                    .as_deref()
                    .is_some_and(|m| m.len() >= *channels * 2);
                let mut stack_comps = [0.0f64; 8];
                let mut heap_comps = if *channels > stack_comps.len() {
                    vec![0.0f64; *channels]
                } else {
                    Vec::new()
                };
                let comps: &mut [f64] = if *channels <= stack_comps.len() {
                    &mut stack_comps[..*channels]
                } else {
                    &mut heap_comps[..]
                };
                for (c, slot) in comps.iter_mut().enumerate() {
                    let raw_sample = data[src + c];
                    if let Some(m) = color_key {
                        if keyed
                            && ((raw_sample as i64) < m[2 * c]
                                || (raw_sample as i64) > m[2 * c + 1])
                        {
                            keyed = false;
                        }
                    }
                    *slot = apply_decode(raw_sample as f64, 255.0, decode.as_deref(), c, space);
                }
                let rgb = if *already_rgb && comps.len() >= 3 {
                    [comps[0], comps[1], comps[2]]
                } else {
                    to_rgb(space, comps).unwrap_or([0.0; 3])
                };
                let q = |v: f64| (v.clamp(0.0, 1.0) * 255.0).round() as u8 as f64 / 255.0;
                let alpha = if keyed {
                    0.0
                } else if *has_alpha {
                    data[src + *channels] as f64 / 255.0
                } else {
                    1.0
                };
                ([q(rgb[0]), q(rgb[1]), q(rgb[2])], alpha)
            }
            ImagePixels::DeferredXObject {
                id,
                decoded,
                reading,
                ..
            } => match decoded.get_or_init(|| decode_xobject_base_pixels(doc, *id, reading)) {
                Some(inner) => inner.sample_pixel(doc, width, height, x, y, idx, fill_rgb),
                None => ([0.0; 3], 0.0),
            },
        }
    }
}

impl DecodedImage {
    /// Whether every painted pixel in the decoded image is pure (or near-pure) white or fully
    /// transparent, indicating a blank white page scan with no visible content.
    pub fn is_all_white(&self) -> bool {
        let is_w_rgb = |rgb: &[f64; 3]| rgb[0] >= 0.985 && rgb[1] >= 0.985 && rgb[2] >= 0.985;
        match &self.pixels {
            ImagePixels::Rgba(v) => {
                !v.is_empty()
                    && v.as_chunks::<4>()
                        .0
                        .iter()
                        .all(|p| p[3] == 0 || (p[0] >= 252 && p[1] >= 252 && p[2] >= 252))
            }
            ImagePixels::Rgb(v) | ImagePixels::Gray(v) => {
                !v.is_empty() && v.iter().all(|&b| b >= 252)
            }
            ImagePixels::Mono1Bit {
                data,
                row_bytes,
                zero_rgb,
                one_rgb,
            } => {
                let (w0, w1) = (is_w_rgb(zero_rgb), is_w_rgb(one_rgb));
                if w0 && w1 {
                    return true;
                }
                if !w0 && !w1 || *row_bytes == 0 {
                    return false;
                }
                let want = if w1 { 0xFFu8 } else { 0x00u8 };
                let width = self.width as usize;
                let full = width / 8;
                let rem = width % 8;
                let mask = if rem == 0 { 0u8 } else { !0u8 << (8 - rem) };
                for y in 0..self.height as usize {
                    let Some(row) = data.get(y * *row_bytes..(y + 1) * *row_bytes) else {
                        return false;
                    };
                    if row.get(..full).is_none_or(|s| s.iter().any(|&b| b != want)) {
                        return false;
                    }
                    if rem > 0 && (row[full] & mask) != (want & mask) {
                        return false;
                    }
                }
                self.width > 0 && self.height > 0
            }
            ImagePixels::Stencil(_)
            | ImagePixels::Stencil1Bit { .. }
            | ImagePixels::RawU8 { .. }
            | ImagePixels::DeferredXObject { .. } => false,
        }
    }

    pub fn byte_size(&self) -> usize {
        let base = self.pixels.byte_size();
        let extra = self.alpha_mask.as_ref().map_or(0, |am| {
            am.mask.as_ref().map_or(0, DecodedImage::byte_size)
                + am.smask.as_ref().map_or(0, DecodedImage::byte_size)
        });
        base + extra
    }

    /// The most work that `sample` takes, as `Function::cost` counts it.
    pub fn sample_cost(&self) -> usize {
        let own = match &self.pixels {
            ImagePixels::RawU8 { space, .. } => space.cost() as usize,
            ImagePixels::DeferredXObject { color_cost, .. } => *color_cost,
            _ => 0,
        };
        let masks = self.alpha_mask.as_ref().map_or(0, |masks| {
            let masks = [&masks.mask, &masks.smask].into_iter().flatten();
            masks.map(Self::sample_cost).sum()
        });
        4 * own + masks
    }

    /// Samples the image at normalized image-space coordinates `(u, v)` (`u` left-to-right,
    /// `v` bottom-to-top per ISO 32000-1, 8.9.5). Returns non-premultiplied `(rgb, alpha)`.
    pub fn sample(&self, doc: &Document, u: f64, v: f64, fill_rgb: [f64; 3]) -> ([f64; 3], f64) {
        if !(0.0..=1.0).contains(&u) || !(0.0..=1.0).contains(&v) {
            return ([0.0; 3], 0.0);
        }
        let w = self.width as usize;
        let h = self.height as usize;
        if w == 0 || h == 0 {
            return ([0.0; 3], 0.0);
        }
        let fx = (u * w as f64).clamp(0.0, w as f64 - 1e-9);
        let fy = ((1.0 - v) * h as f64).clamp(0.0, h as f64 - 1e-9);
        if !self.interpolate || (w == 1 && h == 1) {
            let ix = (fx.floor() as usize).min(w - 1);
            let iy = (fy.floor() as usize).min(h - 1);
            return self.texel(doc, ix, iy, fill_rgb);
        }

        // Bilinear interpolation in premultiplied space over pixel centers.
        let sx = (fx - 0.5).clamp(0.0, (w - 1) as f64);
        let sy = (fy - 0.5).clamp(0.0, (h - 1) as f64);
        let x0 = sx.floor() as usize;
        let y0 = sy.floor() as usize;
        let x1 = (x0 + 1).min(w - 1);
        let y1 = (y0 + 1).min(h - 1);
        let tx = sx - x0 as f64;
        let ty = sy - y0 as f64;

        let (c00, a00) = self.texel(doc, x0, y0, fill_rgb);
        let (c10, a10) = self.texel(doc, x1, y0, fill_rgb);
        let (c01, a01) = self.texel(doc, x0, y1, fill_rgb);
        let (c11, a11) = self.texel(doc, x1, y1, fill_rgb);

        let w00 = (1.0 - tx) * (1.0 - ty);
        let w10 = tx * (1.0 - ty);
        let w01 = (1.0 - tx) * ty;
        let w11 = tx * ty;

        let a = w00 * a00 + w10 * a10 + w01 * a01 + w11 * a11;
        if a <= 1e-12 {
            return ([0.0; 3], 0.0);
        }
        let mut rgb = [0.0; 3];
        for i in 0..3 {
            let premul =
                w00 * c00[i] * a00 + w10 * c10[i] * a10 + w01 * c01[i] * a01 + w11 * c11[i] * a11;
            rgb[i] = (premul / a).clamp(0.0, 1.0);
        }
        (rgb, a.clamp(0.0, 1.0))
    }

    #[inline]
    fn texel(&self, doc: &Document, x: usize, y: usize, fill_rgb: [f64; 3]) -> ([f64; 3], f64) {
        let w = self.width as usize;
        let h = self.height as usize;
        let idx = y * w + x;
        // When base decoding is deferred behind a /SMask, evaluate the soft mask first so
        // transparent cutout margins never trigger base image decompression.
        if let ImagePixels::DeferredXObject {
            id,
            decoded,
            reading,
            ..
        } = &self.pixels
        {
            if let Some(am) = &self.alpha_mask {
                if let Some(smask_img) = &am.smask {
                    if smask_img.width == self.width
                        && smask_img.height == self.height
                        && am.matte.is_none()
                    {
                        let s_u8 = smask_img.alpha_u8_at(doc, idx);
                        if s_u8 == 0 {
                            return ([0.0; 3], 0.0);
                        }
                        let Some(inner) =
                            decoded.get_or_init(|| decode_xobject_base_pixels(doc, *id, reading))
                        else {
                            return ([0.0; 3], 0.0);
                        };
                        let (rgb, base_a) = inner.sample_pixel(doc, w, h, x, y, idx, fill_rgb);
                        let mut a_u8 = (base_a * 255.0 + 0.5).clamp(0.0, 255.0) as u8;
                        if a_u8 == 255 {
                            a_u8 = s_u8;
                        } else if s_u8 < 255 {
                            a_u8 = ((a_u8 as f64) * (s_u8 as f64 / 255.0))
                                .round()
                                .clamp(0.0, 255.0) as u8;
                        }
                        return (rgb, a_u8 as f64 / 255.0);
                    } else {
                        let u = (x as f64 + 0.5) / w as f64;
                        let v = 1.0 - (y as f64 + 0.5) / h as f64;
                        let s_alpha = smask_img.sample_alpha(doc, u, v).clamp(0.0, 1.0);
                        if (255.0 * s_alpha).round() <= 0.0 {
                            return ([0.0; 3], 0.0);
                        }
                        let Some(inner) =
                            decoded.get_or_init(|| decode_xobject_base_pixels(doc, *id, reading))
                        else {
                            return ([0.0; 3], 0.0);
                        };
                        let (mut rgb, base_a) = inner.sample_pixel(doc, w, h, x, y, idx, fill_rgb);
                        if let Some(m) = am.matte {
                            if s_alpha > 1e-6 {
                                for c in 0..3 {
                                    let unpremul =
                                        (m[c] + (rgb[c] - m[c]) / s_alpha).clamp(0.0, 1.0);
                                    rgb[c] = (unpremul * 255.0).round() as u8 as f64 / 255.0;
                                }
                            }
                        }
                        let a_u8 = ((base_a * 255.0 + 0.5).clamp(0.0, 255.0) as u8 as f64 * s_alpha)
                            .round()
                            .clamp(0.0, 255.0) as u8;
                        return (rgb, a_u8 as f64 / 255.0);
                    }
                }
            }
        }
        let (mut rgb, mut a) = self.pixels.sample_pixel(doc, w, h, x, y, idx, fill_rgb);
        if let Some(am) = &self.alpha_mask {
            let mut a_u8 = (a * 255.0 + 0.5).clamp(0.0, 255.0) as u8;
            if let Some(mask_img) = &am.mask {
                if mask_img.width == self.width && mask_img.height == self.height {
                    let m_u8 = mask_img.alpha_u8_at(doc, idx);
                    if a_u8 == 255 {
                        a_u8 = m_u8;
                    } else if m_u8 == 0 {
                        a_u8 = 0;
                    } else if m_u8 < 255 {
                        a_u8 = ((a_u8 as f64) * (m_u8 as f64 / 255.0))
                            .round()
                            .clamp(0.0, 255.0) as u8;
                    }
                } else {
                    let u = (x as f64 + 0.5) / w as f64;
                    let v = 1.0 - (y as f64 + 0.5) / h as f64;
                    let m_alpha = mask_img.sample_alpha(doc, u, v);
                    a_u8 = ((a_u8 as f64) * m_alpha).round().clamp(0.0, 255.0) as u8;
                }
            }
            if let Some(smask_img) = &am.smask {
                if smask_img.width == self.width
                    && smask_img.height == self.height
                    && am.matte.is_none()
                {
                    let s_u8 = smask_img.alpha_u8_at(doc, idx);
                    if a_u8 == 255 {
                        a_u8 = s_u8;
                    } else if s_u8 == 0 {
                        a_u8 = 0;
                    } else if s_u8 < 255 {
                        a_u8 = ((a_u8 as f64) * (s_u8 as f64 / 255.0))
                            .round()
                            .clamp(0.0, 255.0) as u8;
                    }
                } else {
                    let u = (x as f64 + 0.5) / w as f64;
                    let v = 1.0 - (y as f64 + 0.5) / h as f64;
                    let s_alpha = smask_img.sample_alpha(doc, u, v).clamp(0.0, 1.0);
                    if let Some(m) = am.matte {
                        if s_alpha > 1e-6 {
                            for c in 0..3 {
                                let unpremul = (m[c] + (rgb[c] - m[c]) / s_alpha).clamp(0.0, 1.0);
                                rgb[c] = (unpremul * 255.0).round() as u8 as f64 / 255.0;
                            }
                        }
                    }
                    a_u8 = ((a_u8 as f64) * s_alpha).round().clamp(0.0, 255.0) as u8;
                }
            }
            a = a_u8 as f64 / 255.0;
        }
        (rgb, a)
    }

    #[inline]
    fn alpha_u8_at(&self, doc: &Document, idx: usize) -> u8 {
        match &self.pixels {
            ImagePixels::Stencil(buf) | ImagePixels::Gray(buf) => buf[idx],
            ImagePixels::Rgb(buf) => buf[idx * 3],
            ImagePixels::Rgba(buf) => buf[idx * 4],
            ImagePixels::Mono1Bit {
                data,
                row_bytes,
                zero_rgb,
                one_rgb,
            } => {
                let w = self.width as usize;
                let y = idx / w;
                let x = idx - y * w;
                let bit = data
                    .get(y * *row_bytes + (x >> 3))
                    .map_or(0, |&b| (b >> (7 - (x & 7))) & 1);
                let c = if bit == 1 { one_rgb[0] } else { zero_rgb[0] };
                (c.clamp(0.0, 1.0) * 255.0 + 0.5) as u8
            }
            ImagePixels::Stencil1Bit {
                data,
                row_bytes,
                invert,
            } => {
                let w = self.width as usize;
                let y = idx / w;
                let x = idx - y * w;
                let bit = data
                    .get(y * *row_bytes + (x >> 3))
                    .map_or(0, |&b| (b >> (7 - (x & 7))) & 1);
                let paint = if *invert { bit == 1 } else { bit == 0 };
                if paint {
                    255
                } else {
                    0
                }
            }
            other => {
                let w = self.width as usize;
                let y = idx / w;
                let x = idx - y * w;
                let (rgb, _) =
                    other.sample_pixel(doc, w, self.height as usize, x, y, idx, [1.0; 3]);
                (rgb[0].clamp(0.0, 1.0) * 255.0 + 0.5) as u8
            }
        }
    }

    /// Samples grayscale alpha value (`0.0..=1.0`) for a soft mask or explicit image mask.
    fn sample_alpha(&self, doc: &Document, u: f64, v: f64) -> f64 {
        let (rgb, a) = self.sample(doc, u, v, [1.0, 1.0, 1.0]);
        match &self.pixels {
            ImagePixels::Stencil(_) | ImagePixels::Stencil1Bit { .. } => a,
            _ => rgb[0],
        }
    }
}

/// Bytes that it takes at most to decode an image and its masks, as far as its dictionary says.
fn expected_bytes(doc: &Document, dict: &Dictionary, depth: usize) -> usize {
    let number = |dict: &Dictionary, key: &[u8]| {
        let number = get_dict_entry(doc, dict, key)?.as_i64().ok()?;
        usize::try_from(number).ok()
    };
    let size = number(dict, b"Width").zip(number(dict, b"Height"));
    let pixels = size.and_then(|(width, height)| width.checked_mul(height));
    let Some(pixels) = pixels.filter(|&pixels| pixels <= MAX_IMAGE_PIXELS) else {
        return 0;
    };
    let space = get_dict_entry(doc, dict, b"ColorSpace");
    let parts = space.and_then(|space| get_array(doc, space));
    let kind = parts.map_or(space, |parts| parts.first());
    let kind = kind
        .and_then(|kind| kind.as_name().ok())
        .unwrap_or_default();
    let more = parts.and_then(|parts| resolve(doc, parts.get(1)?));
    let components = match (kind, more) {
        (b"DeviceGray" | b"G" | b"CalGray" | b"Indexed" | b"I" | b"Separation", _) => 1,
        (b"DeviceCMYK" | b"CMYK", _) => 4,
        (b"DeviceN", Some(Object::Array(names))) => names.len(),
        (b"ICCBased", Some(Object::Stream(profile))) => number(&profile.dict, b"N").unwrap_or(3),
        _ => 3,
    };
    let is_stencil = get_dict_entry(doc, dict, b"ImageMask").and_then(get_bool);
    let bits = match number(dict, b"BitsPerComponent") {
        _ if is_stencil == Some(true) => 1,
        Some(bits @ (1 | 2 | 4 | 16)) => bits.saturating_mul(components),
        _ => components.saturating_mul(8),
    };
    let samples = pixels.div_ceil(8).saturating_mul(bits);
    let samples = samples.min(MAX_DECOMPRESSED_BYTES);
    // Many images are kept with four bytes for each pixel.
    let is_kept = bits == 1 || matches!(bits, 8 | 24) && !matches!(kind, b"Indexed" | b"I");
    let kept = if is_kept {
        samples
    } else {
        samples.max(4 * pixels)
    };
    let masks = [&b"Mask"[..], b"SMask"].map(|key| match get_dict_entry(doc, dict, key) {
        Some(Object::Stream(mask)) if depth < 2 => expected_bytes(doc, &mask.dict, depth + 1),
        _ => 0,
    });
    samples + kept + masks[0] + masks[1]
}

/// Bytes that it takes at most to decode an Image XObject, as far as its dictionary says.
pub fn xobject_bytes(doc: &Document, id: ObjectId) -> usize {
    let stream = doc.get_object(id).ok().and_then(|o| o.as_stream().ok());
    stream.map_or(0, |stream| expected_bytes(doc, &stream.dict, 0))
}

/// The same for an inline image.
pub fn inline_bytes(doc: &Document, view: crate::leafcode::View<'_>) -> usize {
    let dict = view.get("dict").map(|dict| dict.to_value());
    let dict = dict.as_ref().and_then(json_to_dictionary);
    dict.map_or(0, |dict| expected_bytes(doc, &dict, 0))
}

/// Tells whether the soft masks of Image XObjects let nothing of them through. Looks at each image
/// once, and at none after `MOST_BYTES` of masks.
#[derive(Default)]
pub struct Transparent {
    known: FastMap<ObjectId, bool>,
    bytes: usize,
    reading: DocumentReading,
}

impl Transparent {
    const MOST_BYTES: usize = 1 << 27;

    pub fn is(&mut self, doc: &Document, id: ObjectId) -> bool {
        if let Some(&known) = self.known.get(&id) {
            return known;
        }
        let found = self.look(doc, id).unwrap_or(false);
        self.known.insert(id, found);
        found
    }

    fn look(&mut self, doc: &Document, id: ObjectId) -> Option<bool> {
        let image = doc.get_object(id).ok()?.as_stream().ok()?;
        let Some(Object::Stream(mask)) = get_dict_entry(doc, &image.dict, b"SMask") else {
            return None;
        };
        self.bytes = self
            .bytes
            .saturating_add(expected_bytes(doc, &mask.dict, 1));
        if self.bytes > Self::MOST_BYTES {
            return None;
        }
        let mask = decode_image_stream(doc, &self.reading, &mask.dict, &mask.content, 1, true)?;
        let pixels = mask.width as usize * mask.height as usize;
        Some((0..pixels).all(|at| mask.alpha_u8_at(doc, at) == 0))
    }
}

/// Decodes an indirect Image XObject stream referenced by `id`.
pub fn decode_xobject(
    doc: &Document,
    id: ObjectId,
    reading: &Arc<DocumentReading>,
) -> Option<DecodedImage> {
    let stream = doc.get_object(id).ok()?.as_stream().ok()?;
    let dict = &stream.dict;
    // For large compressed Image XObjects paired with a /SMask (and no /Mask), decode the
    // /SMask first and defer base-stream decompression until a non-transparent texel is sampled.
    let is_stencil = get_dict_entry(doc, dict, b"ImageMask")
        .and_then(get_bool)
        .unwrap_or(false);
    if !is_stencil && dict.has(b"Filter") && get_dict_entry(doc, dict, b"Mask").is_none() {
        if let Some(Object::Stream(smask_stream)) = get_dict_entry(doc, dict, b"SMask") {
            let width = get_dict_entry(doc, dict, b"Width")
                .and_then(|o| o.as_i64().ok())
                .filter(|&v| v > 0)
                .map(|v| v as usize);
            let height = get_dict_entry(doc, dict, b"Height")
                .and_then(|o| o.as_i64().ok())
                .filter(|&v| v > 0)
                .map(|v| v as usize);
            if let (Some(width), Some(height)) = (width, height) {
                if let Some(pixels_count) = width
                    .checked_mul(height)
                    .filter(|p| (65_536..=MAX_IMAGE_PIXELS).contains(p))
                {
                    if let Some(smask_img) = decode_image_stream(
                        doc,
                        reading,
                        &smask_stream.dict,
                        &smask_stream.content,
                        1,
                        true,
                    ) {
                        let interpolate = get_dict_entry(doc, dict, b"Interpolate")
                            .and_then(get_bool)
                            .unwrap_or(false);
                        let space = dict
                            .get(b"ColorSpace")
                            .ok()
                            .map(|cs| parse_space(doc, cs, &reading.colors))
                            .unwrap_or(Space::Rgb);
                        let matte = get_dict_entry(doc, &smask_stream.dict, b"Matte")
                            .and_then(|o| get_array(doc, o))
                            .and_then(|a| {
                                let vals: Option<Vec<f64>> = a
                                    .iter()
                                    .map(|o| resolve(doc, o).and_then(get_number))
                                    .collect();
                                to_rgb(&space, &vals?)
                            });
                        return Some(DecodedImage {
                            width: width as u32,
                            height: height as u32,
                            interpolate,
                            pixels: ImagePixels::DeferredXObject {
                                id,
                                budget_bytes: pixels_count * 3,
                                color_cost: space.cost() as usize,
                                decoded: OnceLock::new(),
                                reading: Arc::clone(reading),
                            },
                            alpha_mask: Some(Box::new(AlphaMask {
                                mask: None,
                                smask: Some(smask_img),
                                matte,
                            })),
                        });
                    }
                }
            }
        }
    }
    decode_image_stream(doc, reading, dict, &stream.content, 0, true)
}

fn decode_xobject_base_pixels(
    doc: &Document,
    id: ObjectId,
    reading: &DocumentReading,
) -> Option<Box<ImagePixels>> {
    let stream = doc.get_object(id).ok()?.as_stream().ok()?;
    let img = decode_image_stream(doc, reading, &stream.dict, &stream.content, 0, false)?;
    Some(Box::new(img.pixels))
}

/// Decodes an inline image recorded on a leaf (`inlineImage: { dict, data }`).
pub fn decode_inline(
    doc: &Document,
    inline: &Value,
    reading: &DocumentReading,
) -> Option<DecodedImage> {
    let dict_val = inline.get("dict")?;
    let hex_str = inline.get("data")?.as_str()?;
    let dict = json_to_dictionary(dict_val)?;
    let data = decode_hex_str(hex_str)?;
    decode_image_stream(doc, reading, &dict, &data, 0, true)
}

/// Decodes an inline image directly from a packed leafcode view (`inlineImage: { dict, data }`),
/// borrowing compact binary `data` (tag 11) without hex-string conversion.
pub fn decode_inline_view(
    doc: &Document,
    view: crate::leafcode::View<'_>,
    reading: &DocumentReading,
) -> Option<DecodedImage> {
    let dict_val = view.get("dict")?.to_value();
    let dict = json_to_dictionary(&dict_val)?;
    let data_view = view.get("data")?;
    if let Some(raw) = data_view.hex_bytes() {
        decode_image_stream(doc, reading, &dict, raw, 0, true)
    } else {
        let hex_str = data_view.as_str()?;
        let data = decode_hex_str(hex_str)?;
        decode_image_stream(doc, reading, &dict, &data, 0, true)
    }
}

fn decode_image_stream(
    doc: &Document,
    reading: &DocumentReading,
    dict: &Dictionary,
    raw_content: &[u8],
    depth: usize,
    load_alpha_mask: bool,
) -> Option<DecodedImage> {
    if depth > 2 {
        return None;
    }
    let width = get_dict_entry(doc, dict, b"Width")
        .and_then(|o| o.as_i64().ok())
        .filter(|&v| v > 0)? as usize;
    let height = get_dict_entry(doc, dict, b"Height")
        .and_then(|o| o.as_i64().ok())
        .filter(|&v| v > 0)? as usize;
    let pixels_count = width.checked_mul(height)?;
    if pixels_count == 0 || pixels_count > MAX_IMAGE_PIXELS {
        return None;
    }

    let is_stencil = get_dict_entry(doc, dict, b"ImageMask")
        .and_then(get_bool)
        .unwrap_or(false);
    let interpolate = get_dict_entry(doc, dict, b"Interpolate")
        .and_then(get_bool)
        .unwrap_or(false);
    let bpc = if is_stencil {
        1usize
    } else {
        get_dict_entry(doc, dict, b"BitsPerComponent")
            .and_then(|o| o.as_i64().ok())
            .filter(|&v| matches!(v, 1 | 2 | 4 | 8 | 16))
            .unwrap_or(8) as usize
    };
    let decode_arr: Option<Vec<f64>> = get_dict_entry(doc, dict, b"Decode")
        .and_then(|o| get_array(doc, o))
        .and_then(|arr| {
            arr.iter()
                .map(|o| resolve(doc, o).and_then(get_number))
                .collect()
        });

    // Parse colour space from PDF dictionary (optional for JPXDecode which embeds its own).
    let pdf_space = dict
        .get(b"ColorSpace")
        .ok()
        .filter(|_| !is_stencil)
        .map(|cs| parse_space(doc, cs, &reading.colors));
    if pdf_space.as_ref().is_some_and(|space| !space.is_readable()) {
        return None;
    }

    let components = pdf_space
        .as_ref()
        .map_or(1, |space| space.components().max(1));
    let samples = Samples {
        width,
        height,
        bpc,
        components,
    };
    let decoded = run_filter_pipeline(doc, reading, dict, raw_content, &samples)?;

    // Stencil image mask (/ImageMask true): 1 bit per pixel.
    if is_stencil {
        let invert_mask = decode_arr
            .as_deref()
            .is_some_and(|d| d.len() >= 2 && d[0] > d[1]);
        let pixels = match decoded {
            DecodedPayload::PackedBytes { data, .. } => ImagePixels::Stencil1Bit {
                data,
                row_bytes: width.div_ceil(8),
                invert: invert_mask,
            },
            DecodedPayload::BilevelU8 { data, .. }
            | DecodedPayload::Jpeg { data, .. }
            | DecodedPayload::Jpx { data, .. } => {
                let mut mask = vec![0u8; pixels_count];
                for (dst, &sample) in mask.iter_mut().zip(data.iter().take(pixels_count)) {
                    let is_one = sample >= 128;
                    let paint = if invert_mask { is_one } else { !is_one };
                    *dst = if paint { 255 } else { 0 };
                }
                ImagePixels::Stencil(mask)
            }
        };
        return Some(DecodedImage {
            width: width as u32,
            height: height as u32,
            interpolate,
            pixels,
            alpha_mask: None,
        });
    }

    // Some data says which colours it has. That counts if the image has no colour space or one for
    // another number of components.
    let space_of = |pdf_space: Option<Space>, decoded: &DecodedPayload| {
        let (count, own) = match decoded {
            DecodedPayload::Jpx {
                channels,
                is_cmyk,
                is_gray,
                ..
            } => match (is_gray, is_cmyk) {
                (true, _) => (*channels, Space::Gray),
                (_, true) => (*channels, reading.colors.cmyk()),
                _ => (*channels, Space::Rgb),
            },
            DecodedPayload::Jpeg { components, .. } => match components {
                1 => (1, Space::Gray),
                4 => (4, reading.colors.cmyk()),
                n => (*n, Space::Rgb),
            },
            DecodedPayload::PackedBytes { .. } | DecodedPayload::BilevelU8 { .. } => {
                return pdf_space.unwrap_or(Space::Gray);
            }
        };
        let fits = |space: &Space| space.components() == count;
        pdf_space.filter(fits).unwrap_or(own)
    };

    // Colour-key mask (/Mask [min_0 max_0 ...]) operates on raw integer sample values.
    let mask_entry = get_dict_entry(doc, dict, b"Mask");
    let smask_entry = get_dict_entry(doc, dict, b"SMask");
    let color_key_mask: Option<Vec<i64>> =
        mask_entry.and_then(|o| get_array(doc, o)).and_then(|a| {
            a.iter()
                .map(|item| resolve(doc, item)?.as_i64().ok())
                .collect()
        });

    let decode_alpha_mask = || -> Option<Box<AlphaMask>> {
        if !load_alpha_mask {
            return None;
        }
        let mask = match mask_entry {
            Some(Object::Stream(mask_stream)) => decode_image_stream(
                doc,
                reading,
                &mask_stream.dict,
                &mask_stream.content,
                depth + 1,
                true,
            ),
            _ => None,
        };
        let (smask, matte) = match smask_entry {
            Some(Object::Stream(smask_stream)) => {
                let img = decode_image_stream(
                    doc,
                    reading,
                    &smask_stream.dict,
                    &smask_stream.content,
                    depth + 1,
                    true,
                );
                let matte = if img.is_some() {
                    get_dict_entry(doc, &smask_stream.dict, b"Matte")
                        .and_then(|o| get_array(doc, o))
                        .and_then(|a| {
                            let vals: Option<Vec<f64>> = a
                                .iter()
                                .map(|o| resolve(doc, o).and_then(get_number))
                                .collect();
                            let vals = vals?;
                            let space = dict
                                .get(b"ColorSpace")
                                .ok()
                                .map(|cs| parse_space(doc, cs, &reading.colors))
                                .unwrap_or(Space::Rgb);
                            to_rgb(&space, &vals)
                        })
                } else {
                    None
                };
                (img, matte)
            }
            _ => (None, None),
        };
        if mask.is_some() || smask.is_some() {
            Some(Box::new(AlphaMask { mask, smask, matte }))
        } else {
            None
        }
    };

    // Zero-copy fast paths for non-colour-keyed images; explicit /Mask and /SMask streams are
    // attached lazily on `DecodedImage::alpha_mask` rather than expanding the whole image to RGBA.
    let no_color_key = color_key_mask.is_none();
    let plain_no_key = no_color_key && decode_arr.is_none();

    if no_color_key {
        let space_ref = pdf_space.as_ref().unwrap_or(&Space::Gray);
        let n_comp = space_ref.components().max(1);
        match decoded {
            DecodedPayload::PackedBytes {
                data,
                effective_bpc: 1,
            } if n_comp == 1 => {
                let d0 = apply_decode(0.0, 1.0, decode_arr.as_deref(), 0, space_ref);
                let d1 = apply_decode(1.0, 1.0, decode_arr.as_deref(), 0, space_ref);
                let q = |rgb: [f64; 3]| -> [f64; 3] {
                    [
                        ((rgb[0].clamp(0.0, 1.0) * 255.0 + 0.5) as u8) as f64 / 255.0,
                        ((rgb[1].clamp(0.0, 1.0) * 255.0 + 0.5) as u8) as f64 / 255.0,
                        ((rgb[2].clamp(0.0, 1.0) * 255.0 + 0.5) as u8) as f64 / 255.0,
                    ]
                };
                let zero_rgb = q(to_rgb(space_ref, &[d0]).unwrap_or([0.0; 3]));
                let one_rgb = q(to_rgb(space_ref, &[d1]).unwrap_or([1.0; 3]));
                return Some(DecodedImage {
                    width: width as u32,
                    height: height as u32,
                    interpolate,
                    pixels: ImagePixels::Mono1Bit {
                        data,
                        row_bytes: width.div_ceil(8),
                        zero_rgb,
                        one_rgb,
                    },
                    alpha_mask: decode_alpha_mask(),
                });
            }
            DecodedPayload::BilevelU8 { mut data, w, h }
                if w == width
                    && h == height
                    && data.len() >= pixels_count
                    && matches!(space_ref, Space::Gray) =>
            {
                let (d0, d1) = match decode_arr.as_deref() {
                    Some(arr) if arr.len() >= 2 => (arr[0], arr[1]),
                    _ => (0.0, 1.0),
                };
                let v0 = (d0.clamp(0.0, 1.0) * 255.0 + 0.5) as u8;
                let v1 = (d1.clamp(0.0, 1.0) * 255.0 + 0.5) as u8;
                data.truncate(pixels_count);
                for b in &mut data {
                    *b = if *b >= 128 { v1 } else { v0 };
                }
                return Some(DecodedImage {
                    width: width as u32,
                    height: height as u32,
                    interpolate,
                    pixels: ImagePixels::Gray(data),
                    alpha_mask: decode_alpha_mask(),
                });
            }
            DecodedPayload::Jpx {
                mut data,
                channels: 3,
                has_alpha: false,
                is_cmyk: false,
                is_gray: false,
                w,
                h,
            } if plain_no_key
                && w == width
                && h == height
                && data.len() >= pixels_count * 3
                && pdf_space.as_ref().is_none_or(|s| matches!(s, Space::Rgb)) =>
            {
                data.truncate(pixels_count * 3);
                return Some(DecodedImage {
                    width: width as u32,
                    height: height as u32,
                    interpolate,
                    pixels: ImagePixels::Rgb(data),
                    alpha_mask: decode_alpha_mask(),
                });
            }
            DecodedPayload::Jpx {
                mut data,
                channels: 1,
                has_alpha: false,
                is_cmyk: false,
                is_gray: true,
                w,
                h,
            } if plain_no_key
                && w == width
                && h == height
                && data.len() >= pixels_count
                && pdf_space.as_ref().is_none_or(|s| matches!(s, Space::Gray)) =>
            {
                data.truncate(pixels_count);
                return Some(DecodedImage {
                    width: width as u32,
                    height: height as u32,
                    interpolate,
                    pixels: ImagePixels::Gray(data),
                    alpha_mask: decode_alpha_mask(),
                });
            }
            DecodedPayload::Jpeg {
                mut data,
                components: 3,
                w,
                h,
                already_rgb: true,
            } if plain_no_key && w == width && h == height && data.len() >= pixels_count * 3 => {
                data.truncate(pixels_count * 3);
                return Some(DecodedImage {
                    width: width as u32,
                    height: height as u32,
                    interpolate,
                    pixels: ImagePixels::Rgb(data),
                    alpha_mask: decode_alpha_mask(),
                });
            }
            DecodedPayload::Jpeg {
                mut data,
                components: 1,
                w,
                h,
                ..
            } if plain_no_key
                && w == width
                && h == height
                && data.len() >= pixels_count
                && matches!(space_ref, Space::Gray) =>
            {
                data.truncate(pixels_count);
                return Some(DecodedImage {
                    width: width as u32,
                    height: height as u32,
                    interpolate,
                    pixels: ImagePixels::Gray(data),
                    alpha_mask: decode_alpha_mask(),
                });
            }
            DecodedPayload::PackedBytes {
                mut data,
                effective_bpc: 8,
            } if plain_no_key => match space_ref {
                Space::Rgb if data.len() >= pixels_count * 3 => {
                    data.truncate(pixels_count * 3);
                    return Some(DecodedImage {
                        width: width as u32,
                        height: height as u32,
                        interpolate,
                        pixels: ImagePixels::Rgb(data),
                        alpha_mask: decode_alpha_mask(),
                    });
                }
                Space::Gray if data.len() >= pixels_count => {
                    data.truncate(pixels_count);
                    return Some(DecodedImage {
                        width: width as u32,
                        height: height as u32,
                        interpolate,
                        pixels: ImagePixels::Gray(data),
                        alpha_mask: decode_alpha_mask(),
                    });
                }
                _ => {
                    return finish_rgba_image(
                        width,
                        height,
                        pixels_count,
                        interpolate,
                        pdf_space.unwrap_or(Space::Gray),
                        decode_arr,
                        color_key_mask,
                        decode_alpha_mask(),
                        DecodedPayload::PackedBytes {
                            data,
                            effective_bpc: 8,
                        },
                    );
                }
            },
            other => {
                return finish_rgba_image(
                    width,
                    height,
                    pixels_count,
                    interpolate,
                    space_of(pdf_space, &other),
                    decode_arr,
                    color_key_mask,
                    decode_alpha_mask(),
                    other,
                );
            }
        }
    }

    finish_rgba_image(
        width,
        height,
        pixels_count,
        interpolate,
        space_of(pdf_space, &decoded),
        decode_arr,
        color_key_mask,
        decode_alpha_mask(),
        decoded,
    )
}

#[allow(clippy::too_many_arguments)]
fn finish_rgba_image(
    width: usize,
    height: usize,
    pixels_count: usize,
    interpolate: bool,
    space: Space,
    decode_arr: Option<Vec<f64>>,
    color_key_mask: Option<Vec<i64>>,
    alpha_mask: Option<Box<AlphaMask>>,
    decoded: DecodedPayload,
) -> Option<DecodedImage> {
    let mut rgba = Vec::new();
    match decoded {
        DecodedPayload::Jpx {
            data,
            channels,
            has_alpha,
            w,
            h,
            ..
        } => {
            let stride = channels + usize::from(has_alpha);
            let dw = w.max(1);
            let dh = h.max(1);
            if decode_arr.is_none()
                && color_key_mask.is_none()
                && matches!(space, Space::Rgb | Space::Gray)
                && dw == width
                && dh == height
                && data.len() >= pixels_count * stride
            {
                rgba.resize(pixels_count * 4, 255);
                if matches!(space, Space::Rgb) && channels >= 3 {
                    for i in 0..pixels_count {
                        let s = i * stride;
                        let d = i * 4;
                        rgba[d] = data[s];
                        rgba[d + 1] = data[s + 1];
                        rgba[d + 2] = data[s + 2];
                        rgba[d + 3] = if has_alpha { data[s + channels] } else { 255 };
                    }
                } else if matches!(space, Space::Gray) && channels >= 1 {
                    for i in 0..pixels_count {
                        let s = i * stride;
                        let g = data[s];
                        let d = i * 4;
                        rgba[d] = g;
                        rgba[d + 1] = g;
                        rgba[d + 2] = g;
                        rgba[d + 3] = if has_alpha { data[s + channels] } else { 255 };
                    }
                }
            } else {
                return Some(DecodedImage {
                    width: width as u32,
                    height: height as u32,
                    interpolate,
                    pixels: ImagePixels::RawU8 {
                        data,
                        src_w: dw,
                        src_h: dh,
                        channels,
                        stride,
                        has_alpha,
                        already_rgb: false,
                        space,
                        decode: decode_arr,
                        color_key: color_key_mask,
                    },
                    alpha_mask,
                });
            }
        }
        DecodedPayload::Jpeg {
            data,
            components,
            w,
            h,
            already_rgb,
        } => {
            let dw = w.max(1);
            let dh = h.max(1);
            if already_rgb && decode_arr.is_none() && color_key_mask.is_none() && components >= 3 {
                rgba.resize(pixels_count * 4, 255);
                if dw == width && dh == height && data.len() >= pixels_count * components {
                    for i in 0..pixels_count {
                        let s = i * components;
                        let d = i * 4;
                        rgba[d] = data[s];
                        rgba[d + 1] = data[s + 1];
                        rgba[d + 2] = data[s + 2];
                    }
                } else {
                    for y in 0..height {
                        let sy = (y * dh / height).min(dh - 1);
                        for x in 0..width {
                            let sx = (x * dw / width).min(dw - 1);
                            let s = (sy * dw + sx) * components;
                            if s + 3 <= data.len() {
                                let d = (y * width + x) * 4;
                                rgba[d] = data[s];
                                rgba[d + 1] = data[s + 1];
                                rgba[d + 2] = data[s + 2];
                            }
                        }
                    }
                }
            } else if components == 1 {
                rgba.resize(pixels_count * 4, 255);
                let lut =
                    build_1comp_lut(&space, 8, decode_arr.as_deref(), color_key_mask.as_deref());
                for y in 0..height {
                    let sy = (y * dh / height).min(dh - 1);
                    for x in 0..width {
                        let sx = (x * dw / width).min(dw - 1);
                        if let Some(&sample) = data.get(sy * dw + sx) {
                            let d = (y * width + x) * 4;
                            rgba[d..d + 4].copy_from_slice(&lut[sample as usize]);
                        }
                    }
                }
            } else {
                return Some(DecodedImage {
                    width: width as u32,
                    height: height as u32,
                    interpolate,
                    pixels: ImagePixels::RawU8 {
                        data,
                        src_w: dw,
                        src_h: dh,
                        channels: components,
                        stride: components,
                        has_alpha: false,
                        already_rgb,
                        space,
                        decode: decode_arr,
                        color_key: color_key_mask,
                    },
                    alpha_mask,
                });
            }
        }
        DecodedPayload::BilevelU8 { data, w, h } => {
            rgba.resize(pixels_count * 4, 255);
            let dw = w.max(1);
            let dh = h.max(1);
            let lut = build_1comp_lut(&space, 1, decode_arr.as_deref(), color_key_mask.as_deref());
            if dw == width && dh == height && data.len() >= pixels_count {
                for (dst, &sample) in rgba
                    .as_chunks_mut::<4>()
                    .0
                    .iter_mut()
                    .zip(data.iter().take(pixels_count))
                {
                    let bit = usize::from(sample >= 128);
                    *dst = lut[bit];
                }
            } else {
                for y in 0..height {
                    let sy = (y * dh / height).min(dh - 1);
                    for x in 0..width {
                        let sx = (x * dw / width).min(dw - 1);
                        let bit =
                            usize::from(data.get(sy * dw + sx).copied().unwrap_or(255) >= 128);
                        let d = (y * width + x) * 4;
                        rgba[d..d + 4].copy_from_slice(&lut[bit]);
                    }
                }
            }
        }
        DecodedPayload::PackedBytes {
            data,
            effective_bpc,
        } => {
            let n_comp = space.components().max(1);
            let bits = effective_bpc;
            let row_bits = width.checked_mul(n_comp)?.checked_mul(bits)?;
            let row_bytes = row_bits.div_ceil(8);

            if bits == 8
                && n_comp == 3
                && matches!(space, Space::Rgb)
                && decode_arr.is_none()
                && color_key_mask.is_none()
            {
                rgba.resize(pixels_count * 4, 255);
                let avail = (data.len() / 3).min(pixels_count);
                for i in 0..avail {
                    let s = i * 3;
                    let d = i * 4;
                    rgba[d] = data[s];
                    rgba[d + 1] = data[s + 1];
                    rgba[d + 2] = data[s + 2];
                }
                for i in avail..pixels_count {
                    let d = i * 4;
                    rgba[d] = 0;
                    rgba[d + 1] = 0;
                    rgba[d + 2] = 0;
                }
            } else if bits <= 8 && n_comp == 1 {
                rgba.resize(pixels_count * 4, 255);
                let lut = build_1comp_lut(
                    &space,
                    bits,
                    decode_arr.as_deref(),
                    color_key_mask.as_deref(),
                );
                if bits == 8 {
                    let avail = data.len().min(pixels_count);
                    for i in 0..avail {
                        let d = i * 4;
                        rgba[d..d + 4].copy_from_slice(&lut[data[i] as usize]);
                    }
                    for i in avail..pixels_count {
                        let d = i * 4;
                        rgba[d..d + 4].copy_from_slice(&lut[0]);
                    }
                } else {
                    for y in 0..height {
                        let row_off = y * row_bytes;
                        let dst_row = y * width;
                        for x in 0..width {
                            let sample = read_bits(&data, row_off, x * bits, bits) as usize;
                            let d = (dst_row + x) * 4;
                            rgba[d..d + 4].copy_from_slice(&lut[sample]);
                        }
                    }
                }
            } else if bits == 8 && n_comp > 1 {
                return Some(DecodedImage {
                    width: width as u32,
                    height: height as u32,
                    interpolate,
                    pixels: ImagePixels::RawU8 {
                        data,
                        src_w: width,
                        src_h: height,
                        channels: n_comp,
                        stride: n_comp,
                        has_alpha: false,
                        already_rgb: false,
                        space,
                        decode: decode_arr,
                        color_key: color_key_mask,
                    },
                    alpha_mask,
                });
            } else {
                if space.cost().saturating_mul(pixels_count as u64) > MAX_COLOR_WORK {
                    return None;
                }
                rgba.resize(pixels_count * 4, 255);
                let max_sample = ((1u32 << bits) - 1) as f64;
                let mut comps = vec![0.0; n_comp];
                for y in 0..height {
                    let row_off = y * row_bytes;
                    for x in 0..width {
                        let mut keyed = color_key_mask
                            .as_deref()
                            .is_some_and(|m| m.len() >= n_comp * 2);
                        for c in 0..n_comp {
                            let bit_index = (x * n_comp + c) * bits;
                            let sample = read_bits(&data, row_off, bit_index, bits);
                            if let Some(m) = &color_key_mask {
                                if keyed
                                    && ((sample as i64) < m[2 * c]
                                        || (sample as i64) > m[2 * c + 1])
                                {
                                    keyed = false;
                                }
                            }
                            comps[c] = apply_decode(
                                sample as f64,
                                max_sample,
                                decode_arr.as_deref(),
                                c,
                                &space,
                            );
                        }
                        let rgb = to_rgb(&space, &comps).unwrap_or([0.0; 3]);
                        write_rgba(&mut rgba, y * width + x, rgb, if keyed { 0 } else { 255 });
                    }
                }
            }
        }
    }

    Some(DecodedImage {
        width: width as u32,
        height: height as u32,
        interpolate,
        pixels: ImagePixels::Rgba(rgba),
        alpha_mask,
    })
}

/// Precomputes an RGBA lookup table for 1-component image spaces (`bits` in 1, 2, 4, 8).
fn build_1comp_lut(
    space: &Space,
    bits: usize,
    decode_arr: Option<&[f64]>,
    color_key_mask: Option<&[i64]>,
) -> Vec<[u8; 4]> {
    let entries = 1usize << bits;
    let max_sample = (entries - 1) as f64;
    let mut lut = Vec::with_capacity(entries);
    for sample in 0..entries {
        let keyed = color_key_mask
            .is_some_and(|m| m.len() >= 2 && (sample as i64) >= m[0] && (sample as i64) <= m[1]);
        let c = apply_decode(sample as f64, max_sample, decode_arr, 0, space);
        let rgb = to_rgb(space, &[c]).unwrap_or([c; 3]);
        lut.push([
            (rgb[0].clamp(0.0, 1.0) * 255.0).round() as u8,
            (rgb[1].clamp(0.0, 1.0) * 255.0).round() as u8,
            (rgb[2].clamp(0.0, 1.0) * 255.0).round() as u8,
            if keyed { 0 } else { 255 },
        ]);
    }
    lut
}

#[inline]
fn write_rgba(buf: &mut [u8], pixel_idx: usize, rgb: [f64; 3], alpha: u8) {
    let off = pixel_idx * 4;
    buf[off] = (rgb[0].clamp(0.0, 1.0) * 255.0).round() as u8;
    buf[off + 1] = (rgb[1].clamp(0.0, 1.0) * 255.0).round() as u8;
    buf[off + 2] = (rgb[2].clamp(0.0, 1.0) * 255.0).round() as u8;
    buf[off + 3] = alpha;
}

#[inline]
fn apply_decode(
    sample: f64,
    max_sample: f64,
    decode: Option<&[f64]>,
    component: usize,
    space: &Space,
) -> f64 {
    if let Some(d) = decode {
        if let (Some(&d_min), Some(&d_max)) = (d.get(2 * component), d.get(2 * component + 1)) {
            if max_sample > 0.0 {
                return d_min + (sample / max_sample) * (d_max - d_min);
            }
            return d_min;
        }
    }
    // ISO 32000-1 Table 90: default /Decode ranges per colour space.
    match space {
        Space::Indexed { .. } => sample,
        Space::Lab { range, .. } => match component {
            0 => (sample / max_sample) * 100.0,
            1 => range[0] + (sample / max_sample) * (range[1] - range[0]),
            _ => range[2] + (sample / max_sample) * (range[3] - range[2]),
        },
        _ => {
            if max_sample > 0.0 {
                sample / max_sample
            } else {
                0.0
            }
        }
    }
}

#[inline]
fn read_bits(data: &[u8], row_off: usize, bit_index: usize, bits: usize) -> u32 {
    match bits {
        8 => data.get(row_off + bit_index / 8).copied().unwrap_or(0) as u32,
        16 => {
            let off = row_off + bit_index / 8;
            let hi = data.get(off).copied().unwrap_or(0) as u32;
            let lo = data.get(off + 1).copied().unwrap_or(0) as u32;
            (hi << 8) | lo
        }
        4 => {
            let b = data.get(row_off + bit_index / 8).copied().unwrap_or(0);
            if bit_index.is_multiple_of(8) {
                (b >> 4) as u32
            } else {
                (b & 0x0F) as u32
            }
        }
        2 => {
            let b = data.get(row_off + bit_index / 8).copied().unwrap_or(0);
            let shift = 6 - (bit_index % 8);
            ((b >> shift) & 0x03) as u32
        }
        1 => {
            let b = data.get(row_off + bit_index / 8).copied().unwrap_or(0);
            let shift = 7 - (bit_index % 8);
            ((b >> shift) & 0x01) as u32
        }
        _ => 0,
    }
}

enum DecodedPayload {
    PackedBytes {
        data: Vec<u8>,
        effective_bpc: usize,
    },
    BilevelU8 {
        data: Vec<u8>,
        w: usize,
        h: usize,
    },
    Jpeg {
        data: Vec<u8>,
        components: usize,
        w: usize,
        h: usize,
        already_rgb: bool,
    },
    Jpx {
        data: Vec<u8>,
        channels: usize,
        has_alpha: bool,
        is_cmyk: bool,
        is_gray: bool,
        w: usize,
        h: usize,
    },
}

fn filter_list<'a>(
    doc: &'a Document,
    dict: &'a Dictionary,
) -> Vec<(&'a [u8], Option<&'a Dictionary>)> {
    let filters: Vec<&[u8]> = match get_dict_entry(doc, dict, b"Filter") {
        Some(Object::Name(n)) => vec![n.as_slice()],
        Some(Object::Array(arr)) => arr
            .iter()
            .filter_map(|o| resolve(doc, o)?.as_name().ok())
            .collect(),
        _ => Vec::new(),
    };
    let parms: Vec<Option<&Dictionary>> = match get_dict_entry(doc, dict, b"DecodeParms") {
        Some(Object::Dictionary(d)) => vec![Some(d)],
        Some(Object::Array(arr)) => arr
            .iter()
            .map(|o| resolve(doc, o).and_then(|v| v.as_dict().ok()))
            .collect(),
        _ => Vec::new(),
    };
    filters
        .into_iter()
        .enumerate()
        .map(|(i, f)| (f, parms.get(i).copied().flatten()))
        .collect()
}

/// What the samples of an image look like once they are decoded.
struct Samples {
    width: usize,
    height: usize,
    bpc: usize,
    components: usize,
}

impl Samples {
    /// The bytes of all rows. Data after them is not part of the image.
    fn bytes(&self) -> usize {
        let row = self.width.saturating_mul(self.components);
        let row = row.saturating_mul(self.bpc).div_ceil(8);
        row.saturating_mul(self.height)
    }
}

/// How much a filter may decode.
#[derive(Clone, Copy)]
struct Room {
    bytes: usize,
    /// Whether what does not fit is not needed. Otherwise, the data is not usable without it.
    rest_is_unused: bool,
}

impl Room {
    fn is_full(self, decoded: &[u8]) -> bool {
        decoded.len() > self.bytes || self.rest_is_unused && decoded.len() == self.bytes
    }

    /// The data that fits, or nothing if it is of no use without the rest.
    fn keep(self, mut decoded: Vec<u8>) -> Option<Vec<u8>> {
        let is_usable = self.rest_is_unused || decoded.len() <= self.bytes;
        decoded.truncate(self.bytes);
        is_usable.then_some(decoded)
    }
}

fn run_filter_pipeline(
    doc: &Document,
    reading: &DocumentReading,
    dict: &Dictionary,
    raw: &[u8],
    samples: &Samples,
) -> Option<DecodedPayload> {
    let chain = filter_list(doc, dict);
    if chain.len() > MAX_FILTERS {
        return None;
    }
    let filters = chain.len();
    let &Samples {
        width, height, bpc, ..
    } = samples;
    let mut buf = std::borrow::Cow::Borrowed(raw);
    for (at, (name, parms)) in chain.into_iter().enumerate() {
        let room = if at + 1 == filters {
            let bytes = match parms {
                Some(parms) => bytes_before_predictor(doc, parms, samples.bytes()),
                None => samples.bytes(),
            };
            Room {
                bytes: bytes.min(MAX_DECOMPRESSED_BYTES),
                rest_is_unused: bytes <= MAX_DECOMPRESSED_BYTES,
            }
        } else {
            let most = raw.len().saturating_mul(4).max(MAX_HANDED_ON_BYTES);
            Room {
                bytes: most.min(MAX_DECOMPRESSED_BYTES),
                rest_is_unused: false,
            }
        };
        match name {
            b"ASCIIHexDecode" | b"AHx" => {
                buf = std::borrow::Cow::Owned(decode_ascii_hex(&buf, room)?)
            }
            b"ASCII85Decode" | b"A85" => buf = std::borrow::Cow::Owned(decode_ascii85(&buf, room)?),
            b"RunLengthDecode" | b"RL" => {
                buf = std::borrow::Cow::Owned(decode_run_length(&buf, room)?)
            }
            b"FlateDecode" | b"Fl" => {
                let mut dec = decode_flate(&buf, room)?;
                if let Some(p) = parms {
                    dec = apply_predictor(doc, p, dec)?;
                }
                buf = std::borrow::Cow::Owned(dec);
            }
            b"LZWDecode" | b"LZW" => {
                let early_change = parms
                    .and_then(|p| get_dict_entry(doc, p, b"EarlyChange"))
                    .and_then(|o| o.as_i64().ok())
                    .unwrap_or(1)
                    != 0;
                let mut dec = decode_lzw(&buf, early_change, room)?;
                if let Some(p) = parms {
                    dec = apply_predictor(doc, p, dec)?;
                }
                buf = std::borrow::Cow::Owned(dec);
            }
            b"DCTDecode" | b"DCT" => {
                return decode_jpeg(doc, reading, dict, parms, &buf);
            }
            b"JPXDecode" => {
                return decode_jpx(&buf);
            }
            b"CCITTFaxDecode" | b"CCF" => {
                return decode_ccitt(doc, parms, &buf, width, height);
            }
            b"JBIG2Decode" => {
                return decode_jbig2(doc, parms, &buf);
            }
            _ => return None,
        }
    }
    Some(DecodedPayload::PackedBytes {
        data: buf.into_owned(),
        effective_bpc: bpc,
    })
}

/// The colour transform that the marker of Adobe in a JPEG names, if there is one.
fn adobe_transform(bytes: &[u8]) -> Option<u8> {
    let mut at = 2;
    while let Some(&[0xff, code, high, low]) = bytes.get(at..)?.first_chunk() {
        if code == 0xff {
            at += 1;
            continue;
        }
        let end = at + 2 + usize::from(u16::from_be_bytes([high, low]));
        let body = bytes.get(at + 4..end)?;
        match code {
            0xee if body.starts_with(b"Adobe") => return body.get(11).copied(),
            // The image starts.
            0xda => return None,
            _ => at = end,
        }
    }
    None
}

fn decode_jpeg(
    doc: &Document,
    reading: &DocumentReading,
    dict: &Dictionary,
    parms: Option<&Dictionary>,
    bytes: &[u8],
) -> Option<DecodedPayload> {
    let mut probe = JpegDecoder::new(bytes);
    probe.decode_headers().ok()?;
    let info = probe.info()?;
    let w = info.width as usize;
    let h = info.height as usize;
    if w.checked_mul(h)
        .is_none_or(|p| p == 0 || p > MAX_IMAGE_PIXELS)
    {
        return None;
    }
    let comps = info.components as usize;
    // Whether the samples are luminance and chrominance (ISO 32000-1, Table 13). A marker in the
    // data counts more than the entry.
    let transform = adobe_transform(bytes).map(i64::from).or_else(|| {
        let entry = get_dict_entry(doc, parms?, b"ColorTransform")?;
        entry.as_i64().ok()
    });

    if comps == 1 {
        let opts = JpegOptions::default().jpeg_set_out_colorspace(JpegColorSpace::Luma);
        let mut dec = JpegDecoder::new_with_options(bytes, opts);
        let data = dec.decode().ok()?;
        return Some(DecodedPayload::Jpeg {
            data,
            components: 1,
            w,
            h,
            already_rgb: false,
        });
    }
    if comps == 3 {
        let is_pdf_rgb = dict
            .get(b"ColorSpace")
            .ok()
            .is_none_or(|cs| matches!(parse_space(doc, cs, &reading.colors), Space::Rgb));
        let data = if transform == Some(0) {
            let out_cs = probe.get_input_colorspace().unwrap_or(JpegColorSpace::RGB);
            let opts = JpegOptions::default().jpeg_set_out_colorspace(out_cs);
            let mut dec = JpegDecoder::new_with_options(bytes, opts);
            dec.decode().ok()?
        } else {
            // `probe` already parsed headers with default RGB output colorspace.
            probe.decode().ok()?
        };
        return Some(DecodedPayload::Jpeg {
            data,
            components: 3,
            w,
            h,
            already_rgb: is_pdf_rgb && transform != Some(0),
        });
    }
    if comps == 4 {
        // The colour space of the image and `/Decode` say what the samples stand for, not the
        // decoder, which takes them for the opposite of ink. YCCK has C, M and Y as the opposite of
        // RGB (Adobe Technical Note 5116).
        let input_cs = probe.get_input_colorspace().unwrap_or(JpegColorSpace::CMYK);
        let opts = JpegOptions::default().jpeg_set_out_colorspace(input_cs);
        let mut dec = JpegDecoder::new_with_options(bytes, opts);
        let mut data = dec.decode().ok()?;
        if transform.unwrap_or(0) != 0 {
            for px in data.as_chunks_mut::<4>().0 {
                let y = px[0] as f64;
                let cb = px[1] as f64 - 128.0;
                let cr = px[2] as f64 - 128.0;
                let ink = |light: f64| (255.0 - light).round().clamp(0.0, 255.0) as u8;
                px[0] = ink(y + 1.402 * cr);
                px[1] = ink(y - 0.344136 * cb - 0.714136 * cr);
                px[2] = ink(y + 1.772 * cb);
            }
        }
        return Some(DecodedPayload::Jpeg {
            data,
            components: 4,
            w,
            h,
            already_rgb: false,
        });
    }
    None
}

fn decode_jpx(bytes: &[u8]) -> Option<DecodedPayload> {
    let settings = hayro_jpeg2000::DecodeSettings {
        resolve_palette_indices: true,
        strict: false,
        target_resolution: None,
        cancel: None,
    };
    let img = hayro_jpeg2000::Image::new(bytes, &settings).ok()?;
    let w = img.width() as usize;
    let h = img.height() as usize;
    if w.checked_mul(h)
        .is_none_or(|p| p == 0 || p > MAX_IMAGE_PIXELS)
    {
        return None;
    }
    let has_alpha = img.has_alpha();
    let cs = img.color_space();
    let channels = cs.num_channels() as usize;
    let is_cmyk = matches!(cs, hayro_jpeg2000::ColorSpace::CMYK);
    let is_gray = matches!(cs, hayro_jpeg2000::ColorSpace::Gray);
    let mut ctx = hayro_jpeg2000::DecoderContext::default();
    let decoded = img.decode(&mut ctx).ok()?;
    let data = decoded.data_u8().ok()?;
    Some(DecodedPayload::Jpx {
        data,
        channels,
        has_alpha,
        is_cmyk,
        is_gray,
        w,
        h,
    })
}

fn decode_ccitt(
    doc: &Document,
    parms: Option<&Dictionary>,
    bytes: &[u8],
    default_width: usize,
    default_height: usize,
) -> Option<DecodedPayload> {
    let param_i64 = |key: &[u8], default: i64| -> i64 {
        parms
            .and_then(|p| get_dict_entry(doc, p, key))
            .and_then(|o| o.as_i64().ok())
            .unwrap_or(default)
    };
    let param_bool = |key: &[u8], default: bool| -> bool {
        parms
            .and_then(|p| get_dict_entry(doc, p, key))
            .and_then(get_bool)
            .unwrap_or(default)
    };
    let k = param_i64(b"K", 0);
    let columns = param_i64(b"Columns", default_width as i64).max(1) as u32;
    let rows = param_i64(b"Rows", default_height as i64).max(0) as u32;
    let end_of_line = param_bool(b"EndOfLine", false);
    let rows_are_byte_aligned = param_bool(b"EncodedByteAlign", false);
    let end_of_block = param_bool(b"EndOfBlock", true);
    let black_is_1 = param_bool(b"BlackIs1", false);

    let encoding = if k < 0 {
        hayro_ccitt::EncodingMode::Group4
    } else if k == 0 {
        hayro_ccitt::EncodingMode::Group3_1D
    } else {
        hayro_ccitt::EncodingMode::Group3_2D
    };
    let target_rows = if rows > 0 {
        rows as usize
    } else {
        default_height
    };
    if (columns as usize)
        .checked_mul(target_rows)
        .is_none_or(|p| p == 0 || p > MAX_IMAGE_PIXELS)
    {
        return None;
    }

    struct Sink {
        width: usize,
        max_rows: usize,
        white_val: u8,
        black_val: u8,
        out: Vec<u8>,
        rows_seen: usize,
    }
    impl hayro_ccitt::Decoder for Sink {
        fn push_row(&mut self, changes: &[u32]) {
            if self.rows_seen >= self.max_rows {
                return;
            }
            let start = self.out.len();
            self.out.resize(start + self.width, self.white_val);
            let row = &mut self.out[start..start + self.width];
            let mut is_black = false;
            let mut prev = 0usize;
            for &pos in changes {
                let end = (pos as usize).min(self.width);
                if is_black && end > prev {
                    row[prev..end].fill(self.black_val);
                }
                prev = end;
                is_black = !is_black;
            }
            if is_black && prev < self.width {
                row[prev..self.width].fill(self.black_val);
            }
            self.rows_seen += 1;
        }
    }

    // ISO 32000-1 Table 11: BlackIs1=false means 0=black, 1=white (matching DeviceGray).
    let (white_val, black_val) = if black_is_1 {
        (0u8, 255u8)
    } else {
        (255u8, 0u8)
    };
    let mut sink = Sink {
        width: columns as usize,
        max_rows: target_rows,
        white_val,
        black_val,
        out: Vec::with_capacity(columns as usize * target_rows),
        rows_seen: 0,
    };
    let settings = hayro_ccitt::DecodeSettings {
        columns,
        rows,
        end_of_block,
        end_of_line,
        rows_are_byte_aligned,
        encoding,
        strict: false,
        cancel: None,
    };
    let _ = hayro_ccitt::decode(bytes, &mut sink, &settings);
    if sink.rows_seen == 0 {
        return None;
    }
    sink.out
        .resize(columns as usize * sink.rows_seen, white_val);
    Some(DecodedPayload::BilevelU8 {
        data: sink.out,
        w: columns as usize,
        h: sink.rows_seen,
    })
}

fn decode_jbig2(
    doc: &Document,
    parms: Option<&Dictionary>,
    bytes: &[u8],
) -> Option<DecodedPayload> {
    let settings = hayro_jbig2::DecodeSettings {
        strict: false,
        memory_limit: Some(64 * 1024 * 1024),
        cancel: None,
    };
    let globals = parms
        .and_then(|p| get_dict_entry(doc, p, b"JBIG2Globals"))
        .and_then(|o| o.as_stream().ok())
        .and_then(|s| {
            let g_bytes = crate::pdf_utils::decompress_stream_or_raw(
                s,
                crate::pdf_utils::MAX_AUX_DECOMPRESSED_BYTES,
            );
            hayro_jbig2::Globals::new(&g_bytes, &settings).ok()
        });
    let page = hayro_jbig2::Page::new_embedded(bytes, globals.as_ref(), &settings).ok()?;
    let w = page.width() as usize;
    let h = page.height() as usize;
    if w.checked_mul(h)
        .is_none_or(|p| p == 0 || p > MAX_IMAGE_PIXELS)
    {
        return None;
    }
    let bitmap = page.decode().ok()?;
    let data = bitmap.data_u8().ok()?;
    Some(DecodedPayload::BilevelU8 { data, w, h })
}

fn decode_flate(input: &[u8], room: Room) -> Option<Vec<u8>> {
    thread_local! {
        static INFLATER: std::cell::RefCell<Decompress> =
            std::cell::RefCell::new(Decompress::new(true));
    }
    fn inflate_into(
        dec: &mut Decompress,
        zlib_header: bool,
        input: &[u8],
        room: Room,
        out: &mut Vec<u8>,
    ) -> Result<(), flate2::DecompressError> {
        dec.reset(zlib_header);
        let mut in_pos = 0usize;
        loop {
            if room.is_full(out) {
                return Ok(());
            }
            if out.len() == out.capacity() {
                let remaining = room.bytes + 1 - out.len();
                out.reserve_exact(remaining.min(out.len().clamp(4096, 4 << 20)));
            }
            let before_in = dec.total_in();
            let before_out = dec.total_out();
            let flush = if in_pos >= input.len() {
                FlushDecompress::Finish
            } else {
                FlushDecompress::None
            };
            match dec.decompress_vec(&input[in_pos..], out, flush) {
                Ok(Status::StreamEnd) => return Ok(()),
                Ok(Status::Ok) | Ok(Status::BufError) => {
                    in_pos += (dec.total_in() - before_in) as usize;
                    if dec.total_in() == before_in && dec.total_out() == before_out {
                        if out.len() == out.capacity() {
                            continue;
                        }
                        return Ok(());
                    }
                }
                Err(e) => return Err(e),
            }
        }
    }

    let init_cap = input
        .len()
        .saturating_mul(3)
        .clamp(1024, 4 << 20)
        .min(room.bytes + 1);
    let mut out = Vec::with_capacity(init_cap);
    if input.is_empty() {
        return Some(out);
    }
    INFLATER.with(|cell| {
        let mut dec = cell.borrow_mut();
        if inflate_into(&mut dec, true, input, room, &mut out).is_err() && out.is_empty() {
            let _ = inflate_into(&mut dec, false, input, room, &mut out);
            if out.is_empty() {
                return None;
            }
        }
        room.keep(out)
    })
}

/// PDF LZWDecode filter (ISO 32000-1, 7.4.4.2): MSB-first variable-width codes (9..12 bits).
fn decode_lzw(input: &[u8], early_change: bool, room: Room) -> Option<Vec<u8>> {
    const CLEAR: u16 = 256;
    const EOD: u16 = 257;
    let mut table: Vec<Vec<u8>> = (0..=255u8).map(|b| vec![b]).collect();
    table.push(Vec::new()); // 256
    table.push(Vec::new()); // 257

    let mut bit_pos = 0usize;
    let mut code_size = 9usize;
    let mut out = Vec::new();
    let mut prev: Option<Vec<u8>> = None;

    let read_code = |bit_pos: &mut usize, bits: usize| -> Option<u16> {
        if *bit_pos + bits > input.len() * 8 {
            return None;
        }
        let mut val = 0u32;
        for _ in 0..bits {
            let b = input[*bit_pos / 8];
            let shift = 7 - (*bit_pos % 8);
            val = (val << 1) | (((b >> shift) & 1) as u32);
            *bit_pos += 1;
        }
        Some(val as u16)
    };

    while let Some(code) = read_code(&mut bit_pos, code_size) {
        if code == EOD {
            break;
        }
        if code == CLEAR {
            table.truncate(258);
            code_size = 9;
            prev = None;
            continue;
        }
        let entry = if (code as usize) < table.len() {
            table[code as usize].clone()
        } else if (code as usize) == table.len() {
            let mut e = prev.clone()?;
            e.push(*e.first()?);
            e
        } else {
            return None;
        };
        out.extend_from_slice(&entry);
        if room.is_full(&out) {
            break;
        }
        if let Some(mut p) = prev {
            if table.len() < 4096 {
                p.push(entry[0]);
                table.push(p);
                let next_len = table.len() + usize::from(early_change);
                if next_len == 512 && code_size < 10 {
                    code_size = 10;
                } else if next_len == 1024 && code_size < 11 {
                    code_size = 11;
                } else if next_len == 2048 && code_size < 12 {
                    code_size = 12;
                }
            }
        }
        prev = Some(entry);
    }
    room.keep(out)
}

/// The bytes that a filter has to decode for `bytes` bytes after its predictor. A PNG predictor
/// has one byte more in each row.
fn bytes_before_predictor(doc: &Document, parms: &Dictionary, bytes: usize) -> usize {
    let entry = |key: &[u8]| get_dict_entry(doc, parms, key)?.as_i64().ok();
    if !matches!(entry(b"Predictor"), Some(10..=15)) {
        return bytes;
    }
    let row = RowLayout::from_params(entry).row_bytes;
    let rows = bytes.div_ceil(row);
    rows.saturating_mul(row.saturating_add(1))
}

/// PDF TIFF Predictor 2 and PNG Predictors 10-15 (ISO 32000-1, 7.4.4.4).
fn apply_predictor(doc: &Document, parms: &Dictionary, data: Vec<u8>) -> Option<Vec<u8>> {
    let predictor = get_dict_entry(doc, parms, b"Predictor")
        .and_then(|o| o.as_i64().ok())
        .unwrap_or(1);
    if predictor <= 1 {
        return Some(data);
    }
    let RowLayout {
        colors,
        bits: bpc,
        row_bytes: row_len,
        pixel_bytes: bpp,
        ..
    } = RowLayout::from_params(|key| get_dict_entry(doc, parms, key)?.as_i64().ok());

    if predictor == 2 {
        // TIFF horizontal differencing.
        let mut out = data;
        if bpc == 8 {
            for row in out.chunks_mut(row_len) {
                for i in colors..row.len() {
                    row[i] = row[i].wrapping_add(row[i - colors]);
                }
            }
        } else if bpc == 16 {
            let stride = colors.saturating_mul(2);
            for row in out.chunks_mut(row_len) {
                for i in (stride..row.len()).step_by(2) {
                    if i + 1 < row.len() {
                        let prev = u16::from_be_bytes([row[i - stride], row[i - stride + 1]]);
                        let cur = u16::from_be_bytes([row[i], row[i + 1]]);
                        let sum = prev.wrapping_add(cur).to_be_bytes();
                        row[i] = sum[0];
                        row[i + 1] = sum[1];
                    }
                }
            }
        }
        return Some(out);
    }

    if (10..=15).contains(&predictor) {
        let stride = row_len.saturating_add(1);
        let rows = data.len() / stride;
        let mut out = vec![0u8; rows * row_len];
        for r in 0..rows {
            let start = r * stride;
            let filter_type = data[start];
            let src = &data[start + 1..start + 1 + row_len];
            let dst_off = r * row_len;
            match filter_type {
                0 => {
                    out[dst_off..dst_off + row_len].copy_from_slice(src);
                }
                1 => {
                    let cur = &mut out[dst_off..dst_off + row_len];
                    let head = bpp.min(row_len);
                    cur[..head].copy_from_slice(&src[..head]);
                    for i in bpp..row_len {
                        cur[i] = src[i].wrapping_add(cur[i - bpp]);
                    }
                }
                2 => {
                    if r == 0 {
                        out[dst_off..dst_off + row_len].copy_from_slice(src);
                    } else {
                        let (before, after) = out.split_at_mut(dst_off);
                        let prev = &before[dst_off - row_len..dst_off];
                        let cur = &mut after[..row_len];
                        for i in 0..row_len {
                            cur[i] = src[i].wrapping_add(prev[i]);
                        }
                    }
                }
                3 => {
                    if r == 0 {
                        let cur = &mut out[dst_off..dst_off + row_len];
                        let head = bpp.min(row_len);
                        cur[..head].copy_from_slice(&src[..head]);
                        for i in bpp..row_len {
                            cur[i] = src[i].wrapping_add(cur[i - bpp] >> 1);
                        }
                    } else {
                        let (before, after) = out.split_at_mut(dst_off);
                        let prev = &before[dst_off - row_len..dst_off];
                        let cur = &mut after[..row_len];
                        let head = bpp.min(row_len);
                        for i in 0..head {
                            cur[i] = src[i].wrapping_add(prev[i] >> 1);
                        }
                        for i in bpp..row_len {
                            cur[i] = src[i]
                                .wrapping_add(((cur[i - bpp] as u16 + prev[i] as u16) >> 1) as u8);
                        }
                    }
                }
                4 => {
                    if r == 0 {
                        let cur = &mut out[dst_off..dst_off + row_len];
                        let head = bpp.min(row_len);
                        cur[..head].copy_from_slice(&src[..head]);
                        for i in bpp..row_len {
                            cur[i] = src[i].wrapping_add(cur[i - bpp]);
                        }
                    } else {
                        let (before, after) = out.split_at_mut(dst_off);
                        let prev = &before[dst_off - row_len..dst_off];
                        let cur = &mut after[..row_len];
                        let head = bpp.min(row_len);
                        for i in 0..head {
                            cur[i] = src[i].wrapping_add(prev[i]);
                        }
                        for i in bpp..row_len {
                            cur[i] =
                                src[i].wrapping_add(paeth(cur[i - bpp], prev[i], prev[i - bpp]));
                        }
                    }
                }
                _ => {
                    out[dst_off..dst_off + row_len].copy_from_slice(src);
                }
            }
        }
        return Some(out);
    }

    Some(data)
}

#[inline]
fn paeth(a: u8, b: u8, c: u8) -> u8 {
    let a = a as i32;
    let b = b as i32;
    let c = c as i32;
    let p = a + b - c;
    let pa = (p - a).abs();
    let pb = (p - b).abs();
    let pc = (p - c).abs();
    if pa <= pb && pa <= pc {
        a as u8
    } else if pb <= pc {
        b as u8
    } else {
        c as u8
    }
}

fn decode_ascii_hex(input: &[u8], room: Room) -> Option<Vec<u8>> {
    let mut out = Vec::with_capacity(input.len() / 2);
    let mut high: Option<u8> = None;
    for &b in input {
        if b == b'>' {
            break;
        }
        let nibble = match b {
            b'0'..=b'9' => b - b'0',
            b'a'..=b'f' => b - b'a' + 10,
            b'A'..=b'F' => b - b'A' + 10,
            b' ' | b'\t' | b'\r' | b'\n' | b'\x0c' | 0 => continue,
            _ => return None,
        };
        if let Some(h) = high.take() {
            out.push((h << 4) | nibble);
            if room.is_full(&out) {
                return room.keep(out);
            }
        } else {
            high = Some(nibble);
        }
    }
    if let Some(h) = high {
        out.push(h << 4);
    }
    room.keep(out)
}

fn decode_ascii85(input: &[u8], room: Room) -> Option<Vec<u8>> {
    let mut out = Vec::new();
    let mut group = [0u32; 5];
    let mut count = 0usize;
    let mut i = 0;
    while i < input.len() {
        let b = input[i];
        i += 1;
        if matches!(b, b' ' | b'\t' | b'\r' | b'\n' | b'\x0c' | 0) {
            continue;
        }
        if b == b'~' {
            break;
        }
        if b == b'z' && count == 0 {
            out.extend_from_slice(&[0, 0, 0, 0]);
            if room.is_full(&out) {
                return room.keep(out);
            }
            continue;
        }
        if !(b'!'..=b'u').contains(&b) {
            return None;
        }
        group[count] = (b - b'!') as u32;
        count += 1;
        if count == 5 {
            let val = group.iter().fold(0u64, |acc, &d| acc * 85 + d as u64);
            if val > u32::MAX as u64 {
                return None;
            }
            out.extend_from_slice(&(val as u32).to_be_bytes());
            if room.is_full(&out) {
                return room.keep(out);
            }
            count = 0;
        }
    }
    if count >= 2 {
        for slot in &mut group[count..5] {
            *slot = 84;
        }
        let val = group.iter().fold(0u64, |acc, &d| acc * 85 + d as u64);
        let bytes = (val.min(u32::MAX as u64) as u32).to_be_bytes();
        out.extend_from_slice(&bytes[..count - 1]);
    }
    room.keep(out)
}

fn decode_run_length(input: &[u8], room: Room) -> Option<Vec<u8>> {
    let mut out = Vec::new();
    let mut i = 0;
    while i < input.len() && !room.is_full(&out) {
        let len = input[i];
        i += 1;
        if len == 128 {
            break;
        } else if len < 128 {
            let end = (i + len as usize + 1).min(input.len());
            out.extend_from_slice(&input[i..end]);
            i = end;
        } else {
            let byte = *input.get(i)?;
            i += 1;
            out.resize(out.len() + 257 - len as usize, byte);
        }
    }
    room.keep(out)
}

fn decode_hex_str(s: &str) -> Option<Vec<u8>> {
    let room = Room {
        bytes: s.len(),
        rest_is_unused: false,
    };
    decode_ascii_hex(s.as_bytes(), room)
}

/// Reconstructs a `lopdf::Dictionary` from the walker's JSON representation of an inline image dict.
fn json_to_dictionary(val: &Value) -> Option<Dictionary> {
    let map = val.as_object()?;
    let mut dict = Dictionary::new();
    for (k, v) in map {
        if let Some(obj) = json_to_object(v) {
            dict.set(k.as_bytes().to_vec(), obj);
        }
    }
    Some(dict)
}

fn json_to_object(val: &Value) -> Option<Object> {
    match val {
        Value::Null => Some(Object::Null),
        Value::Bool(b) => Some(Object::Boolean(*b)),
        Value::Number(n) => {
            if let Some(i) = n.as_i64() {
                Some(Object::Integer(i))
            } else {
                n.as_f64().map(Object::Real)
            }
        }
        Value::String(s) => {
            if let Some(name) = s.strip_prefix('/') {
                Some(Object::Name(name.as_bytes().to_vec()))
            } else if let Some(ref_str) = s.strip_prefix("ref:") {
                let (num, gen) = ref_str.split_once(':')?;
                Some(Object::Reference((num.parse().ok()?, gen.parse().ok()?)))
            } else {
                Some(Object::String(
                    s.as_bytes().to_vec(),
                    lopdf::StringFormat::Literal,
                ))
            }
        }
        Value::Array(arr) => Some(Object::Array(
            arr.iter().filter_map(json_to_object).collect(),
        )),
        Value::Object(map) => {
            if let Some(r) = map.get("ref").and_then(|v| v.as_str()) {
                let (num, gen) = r.split_once(':')?;
                return Some(Object::Reference((num.parse().ok()?, gen.parse().ok()?)));
            }
            if let Some(name) = map.get("name").and_then(|v| v.as_str()) {
                return Some(Object::Name(name.as_bytes().to_vec()));
            }
            if let Some(bytes) = map.get("bytes").and_then(|v| v.as_array()) {
                let raw: Vec<u8> = bytes
                    .iter()
                    .filter_map(|b| b.as_u64().map(|n| n as u8))
                    .collect();
                return Some(Object::String(raw, lopdf::StringFormat::Literal));
            }
            if let Some(bytes) = map.get("hex").and_then(|v| v.as_str()) {
                return Some(Object::String(
                    decode_hex_str(bytes)?,
                    lopdf::StringFormat::Hexadecimal,
                ));
            }
            let mut d = Dictionary::new();
            for (k, v) in map {
                if let Some(obj) = json_to_object(v) {
                    d.set(k.as_bytes().to_vec(), obj);
                }
            }
            Some(Object::Dictionary(d))
        }
    }
}

/// Ensures `Stream` import is used cleanly when resolving helper functions.
#[allow(dead_code)]
fn _assert_stream(_: &Stream) {}

#[cfg(test)]
mod tests {
    use super::*;
    use lopdf::dictionary;

    /// A function that is evaluated for each pixel may be as long as a file can make it.
    #[test]
    fn colours_of_an_image_are_bounded() {
        let decode = |words: usize| {
            let mut doc = Document::with_version("1.7");
            let program = format!("{{pop dup dup {}}}", "1 add 1 sub ".repeat(words / 4));
            let limits =
                |n: usize| -> Vec<Object> { (0..2 * n).map(|i| ((i % 2) as i64).into()).collect() };
            let function = dictionary! {
                "FunctionType" => 4, "Domain" => limits(2), "Range" => limits(3)
            };
            let function = doc.add_object(Stream::new(function, program.into_bytes()));
            let space: Vec<Object> = vec![
                "DeviceN".into(),
                Object::Array(vec!["A".into(), "B".into()]),
                "DeviceRGB".into(),
                function.into(),
            ];
            let image = dictionary! {
                "Width" => 1000, "Height" => 1000, "BitsPerComponent" => 4, "ColorSpace" => space
            };
            let image = doc.add_object(Stream::new(image, vec![0x80; 1_000_000]));
            decode_xobject(&doc, image, &Arc::default())
        };
        assert!(decode(4).is_some());
        assert!(decode(16_000).is_none());
    }

    #[test]
    fn what_an_image_takes_is_known_before_it_is_decoded() {
        let check = |space: Object, bits: i64, bytes: usize| {
            let mut doc = Document::with_version("1.7");
            let mut image = dictionary! {
                "Width" => 80, "Height" => 10, "BitsPerComponent" => bits, "ColorSpace" => space
            };
            let plain = doc.add_object(Stream::new(image.clone(), vec![1; bytes]));
            let mask = dictionary! {
                "Width" => 40, "Height" => 40, "BitsPerComponent" => 8, "ColorSpace" => "DeviceGray"
            };
            image.set("SMask", doc.add_object(Stream::new(mask, vec![1; 1600])));
            let masked = doc.add_object(Stream::new(image, vec![1; bytes]));
            let [plain, masked] = [plain, masked].map(|id| {
                let decoded = decode_xobject(&doc, id, &Arc::default()).expect("an image");
                let (kept, expected) = (decoded.byte_size(), xobject_bytes(&doc, id));
                assert!(
                    expected > kept && expected <= 2 * kept,
                    "{expected} for {kept}"
                );
                expected
            });
            assert_eq!(masked, plain + 2 * 1600);
        };
        let device = |name: &str| Object::Array(vec![name.into()]);
        let palette = Object::string_literal("abcdef");
        let indexed = vec!["Indexed".into(), "DeviceRGB".into(), 1.into(), palette];
        check("DeviceGray".into(), 1, 100);
        check("DeviceGray".into(), 8, 800);
        check("DeviceGray".into(), 4, 400);
        check("DeviceRGB".into(), 8, 2400);
        check(device("DeviceRGB"), 8, 2400);
        check("DeviceCMYK".into(), 8, 3200);
        check(Object::Array(indexed.clone()), 1, 100);
        check(Object::Array(indexed), 8, 800);
    }

    #[test]
    fn decodes_raw_rgb_image_and_samples_top_down() {
        let mut doc = Document::with_version("1.7");
        // 2x2 RGB: top-left red, top-right green, bottom-left blue, bottom-right white.
        let bytes = vec![
            255, 0, 0, 0, 255, 0, // row 0 (top, v = 1.0)
            0, 0, 255, 255, 255, 255, // row 1 (bottom, v = 0.0)
        ];
        let id = doc.add_object(Stream::new(
            dictionary! {
                "Type" => "XObject",
                "Subtype" => "Image",
                "Width" => 2,
                "Height" => 2,
                "ColorSpace" => "DeviceRGB",
                "BitsPerComponent" => 8,
            },
            bytes,
        ));
        let img = decode_xobject(&doc, id, &Arc::default()).expect("decodes 2x2 RGB");
        let (tl, a) = img.sample(&doc, 0.25, 0.75, [0.0; 3]);
        assert!((tl[0] - 1.0).abs() < 1e-6 && tl[1] < 1e-6 && (a - 1.0).abs() < 1e-6);
        let (bl, _) = img.sample(&doc, 0.25, 0.25, [0.0; 3]);
        assert!((bl[2] - 1.0).abs() < 1e-6 && bl[0] < 1e-6);
    }

    /// ISO 32000-1, 7.4: no filter decodes more than it may, whatever the data ask for.
    #[test]
    fn filters_stop_at_their_bound() {
        use std::io::Write;
        let zeros = vec![0; 1000];
        let mut flate = flate2::write::ZlibEncoder::new(Vec::new(), Default::default());
        flate.write_all(&zeros).unwrap();
        let flate = flate.finish().unwrap();
        // Clear, eight zeros, end, in codes of nine bits.
        let codes = [256u32, 0, 0, 0, 0, 0, 0, 0, 0, 257];
        let bits: Vec<u8> = codes
            .iter()
            .flat_map(|code| (0..9).rev().map(move |bit| (code >> bit & 1) as u8))
            .collect();
        let byte = |bits: &[u8]| (0..8).fold(0, |b, i| b << 1 | bits.get(i).unwrap_or(&0));
        let lzw: Vec<u8> = bits.chunks(8).map(byte).collect();
        type Decode<'a> = Box<dyn Fn(Room) -> Option<Vec<u8>> + 'a>;
        let decoders: [(&str, usize, Decode); 6] = [
            ("Flate", 1000, Box::new(|room| decode_flate(&flate, room))),
            ("LZW", 8, Box::new(|room| decode_lzw(&lzw, true, room))),
            (
                "hex",
                8,
                Box::new(|room| decode_ascii_hex(b"0000000000000000>", room)),
            ),
            (
                "ASCII85",
                8,
                Box::new(|room| decode_ascii85(b"!!!!!!!!!!~>", room)),
            ),
            (
                "ASCII85 z",
                8,
                Box::new(|room| decode_ascii85(b"zz~>", room)),
            ),
            (
                "run",
                128,
                Box::new(|room| decode_run_length(&[129, 0, 128], room)),
            ),
        ];
        for (name, all, decode) in decoders {
            let decode = |bytes, rest_is_unused| {
                let room = Room {
                    bytes,
                    rest_is_unused,
                };
                decode(room).map(|decoded| decoded.len())
            };
            for rest_is_unused in [false, true] {
                assert_eq!(decode(all, rest_is_unused), Some(all), "{name}");
                assert_eq!(decode(all + 1, rest_is_unused), Some(all), "{name}");
            }
            assert_eq!(decode(all - 1, true), Some(all - 1), "{name}");
            assert_eq!(decode(all - 1, false), None, "{name}");
        }

        let decode = |filters: Vec<&str>, params: Option<Dictionary>, data: Vec<u8>| {
            let filters: Vec<Object> = filters.into_iter().map(Object::from).collect();
            let mut dict = dictionary! {
                "Width" => 2, "Height" => 2, "ColorSpace" => "DeviceRGB", "BitsPerComponent" => 8,
                "Filter" => filters,
            };
            if let Some(params) = params {
                dict.set("DecodeParms", vec![Object::from(params)]);
            }
            let mut doc = Document::with_version("1.7");
            let id = doc.add_object(Stream::new(dict, data));
            let image = decode_xobject(&doc, id, &Arc::default())?;
            Some(image.sample(&doc, 0.75, 0.25, [0.5; 3]).0)
        };
        // Data after the last pixel does not count, also behind a predictor with rows of its own.
        let bomb = vec![b'z'; 20_000_000];
        assert_eq!(
            decode(vec!["ASCII85Decode"], None, bomb.clone()),
            Some([0.0; 3])
        );
        let mut wide = vec![0u8; 1 + 100];
        wide[10..13].fill(255);
        let params = dictionary! { "Predictor" => 15, "Columns" => 100 };
        let mut flate = flate2::write::ZlibEncoder::new(Vec::new(), Default::default());
        flate.write_all(&wide).unwrap();
        let flate = flate.finish().unwrap();
        let white = decode(vec!["FlateDecode"], Some(params), flate);
        assert_eq!(white, Some([1.0; 3]));
        // What one filter hands to the next one has a bound of its own.
        let mut twice = flate2::write::ZlibEncoder::new(Vec::new(), Default::default());
        twice.write_all(&bomb).unwrap();
        let twice = twice.finish().unwrap();
        assert_eq!(
            decode(vec!["FlateDecode", "ASCII85Decode"], None, twice),
            None
        );
        // The number of filters, too.
        let runs = |n| decode(vec!["RunLengthDecode"; n], None, vec![128]);
        assert!(runs(MAX_FILTERS).is_some());
        assert!(runs(MAX_FILTERS + 1).is_none());
    }

    #[test]
    fn decodes_png_predictor_and_ascii85() {
        let encoded = b"9jqo^BlbD-BleB1DJ+*+F(f,q~>";
        let room = Room {
            bytes: 100,
            rest_is_unused: false,
        };
        let decoded = decode_ascii85(encoded, room);
        assert_eq!(decoded.unwrap(), b"Man is distinguished");
        // 2 rows of 3-byte RGB with PNG Sub filter (type 1): row0 = [10, 20, 30]
        let mut doc = Document::with_version("1.7");
        let parms = dictionary! {
            "Predictor" => 12,
            "Colors" => 1,
            "BitsPerComponent" => 8,
            "Columns" => 3,
        };
        let pred_data = vec![1, 10, 5, 2, 2, 1, 1, 1];
        let out = apply_predictor(&doc, &parms, pred_data).unwrap();
        assert_eq!(out, vec![10, 15, 17, 11, 16, 18]);
        // A declared row longer than the data never sizes an allocation or wraps to a short row.
        for (predictor, expected) in [(2, vec![1, 10, 5, 2]), (12, vec![])] {
            for bits in [1, 2, 4, 8, 16] {
                let parms = dictionary! {
                    "Predictor" => predictor,
                    "Colors" => i64::MAX,
                    "BitsPerComponent" => bits,
                    "Columns" => i64::MAX,
                };
                let out = apply_predictor(&doc, &parms, vec![1, 10, 5, 2]).unwrap();
                assert_eq!(out, expected, "predictor {predictor}, bits {bits}");
            }
        }
        let _ = &mut doc;
    }

    #[test]
    fn decodes_1bit_monochrome_and_stencil_zero_copy() {
        let mut doc = Document::with_version("1.7");
        // 2x2 1-bit Gray image: row0 = 0b10_000000 (white, black), row1 = 0b01_000000 (black, white)
        let id = doc.add_object(Stream::new(
            dictionary! {
                "Type" => "XObject",
                "Subtype" => "Image",
                "Width" => 2,
                "Height" => 2,
                "ColorSpace" => "DeviceGray",
                "BitsPerComponent" => 1,
            },
            vec![0b1000_0000, 0b0100_0000],
        ));
        let img = decode_xobject(&doc, id, &Arc::default()).expect("decodes 1-bit gray");
        assert_eq!(img.byte_size(), 2);
        let (tl, _) = img.sample(&doc, 0.25, 0.75, [0.0; 3]);
        let (tr, _) = img.sample(&doc, 0.75, 0.75, [0.0; 3]);
        assert!((tl[0] - 1.0).abs() < 1e-6 && tr[0] < 1e-6);

        // Inverted /Decode [1 0] flips black/white without expanding to RGBA.
        let inv_id = doc.add_object(Stream::new(
            dictionary! {
                "Type" => "XObject",
                "Subtype" => "Image",
                "Width" => 2,
                "Height" => 2,
                "ColorSpace" => "DeviceGray",
                "BitsPerComponent" => 1,
                "Decode" => vec![1.into(), 0.into()],
            },
            vec![0b1000_0000, 0b0100_0000],
        ));
        let inv =
            decode_xobject(&doc, inv_id, &Arc::default()).expect("decodes inverted 1-bit gray");
        assert_eq!(inv.byte_size(), 2);
        let (itl, _) = inv.sample(&doc, 0.25, 0.75, [0.0; 3]);
        let (itr, _) = inv.sample(&doc, 0.75, 0.75, [0.0; 3]);
        assert!(itl[0] < 1e-6 && (itr[0] - 1.0).abs() < 1e-6);

        // /ImageMask true stencil keeps 1-bit packed storage (bit 0 paints fill_rgb by default).
        let mask_id = doc.add_object(Stream::new(
            dictionary! {
                "Type" => "XObject",
                "Subtype" => "Image",
                "Width" => 2,
                "Height" => 2,
                "ImageMask" => true,
            },
            vec![0b1000_0000, 0b0100_0000],
        ));
        let mask = decode_xobject(&doc, mask_id, &Arc::default()).expect("decodes 1-bit stencil");
        assert_eq!(mask.byte_size(), 2);
        let (_, a_one) = mask.sample(&doc, 0.25, 0.75, [0.2, 0.4, 0.6]);
        let (c_zero, a_zero) = mask.sample(&doc, 0.75, 0.75, [0.2, 0.4, 0.6]);
        assert!(a_one < 1e-6 && (a_zero - 1.0).abs() < 1e-6 && (c_zero[2] - 0.6).abs() < 1e-6);
    }
}
