// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
// CHARTER: Facet (CODEX §2 Images), seam shared-core — the ONE ICC colour engine Facet's open, Aether's <img> and pdf_core convert through.
//! `icc_core` — ICC.1:2010 (v2 / v4) source profiles to sRGB (PDFICC, LEDGER SR358).
//!
//! [`Profile::parse`] reads the header, the tag table and the matrix/TRC (`XYZ `, `curv`, `para`) or A2B (`mft1`
//! lut8, `mft2` lut16, `mAB ` lutAToB with a multilinear CLUT) model of a GRAY, RGB or CMYK profile;
//! [`Transform::to_srgb`] runs it into the PCS (XYZ D50, or Lab D50) and out through ONE matrix,
//! `inv(M_sRGB_D65) . bradford(D50, D65)`, and the sRGB OETF, with 8-bit caches for the matrix/TRC and GRAY paths.
//! [`SRGB`] is the built-in sRGB profile and [`Profile::is_srgb`] the short-circuit (by content, as Chromium's skcms
//! does): a tagged sRGB image is left byte-identical.
//!
//! pixel_core SURFACES a decoded image's embedded profile (`pixel_core::Image::icc`: PNG iCCP, JPEG APP2, WebP ICCP) and
//! never links this crate; the callers run [`apply_icc_to_srgb`] (Facet's open, Aether's `<img>`) or a [`Transform`]
//! (pdf_core's /ICCBased colour space and JPX `colr` profiles). Refused by name ([`Refusal`]): named-colour,
//! device-link, abstract and multiProcessElements profiles, iccMAX. Owed: output-side mBA / B2A, CMYK printing intents;
//! display profiles: matrix/TRC built ([`display`], KERNEL-DISPLAY-ICC SR372), LUT-based owed.
//!
//! A matrix/TRC source runs over RGBA in integers (KERNEL-ICC-INT, SR376: DisplayTransform's Q14 shape), an RGB LUT
//! source too, and RGBA16 through [`Transform::apply_rgba16`] (KERNEL-ICC-INT-LUT / KERNEL-PNG16-ICC, SR380); a caller opening
//! many files keeps one built transform per profile in a [`TransformCache`] (KERNEL-ICC-CACHE, SR376).
//!
//! `#![no_std]` + `alloc`, `#![forbid(unsafe_code)]`; the one dependency is math_core (`powf`, `cbrtf`).
#![no_std]
#![forbid(unsafe_code)]

extern crate alloc;

use alloc::vec::Vec;

pub mod display;
pub mod profile;
pub mod transform;

pub use profile::{Clut, Curve, Lut, LutKind, Model, Pcs, Profile, Refusal, SRGB, SRGB_TRC, Space, kat};
pub use transform::{Transform, bradford, oetf, pcs_to_linear_srgb};
pub use display::{DisplayTransform, EdidColour, edid_colour};

/// What [`apply_icc_to_srgb`] did.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Applied {
    /// The profile is sRGB: the pixels were left untouched.
    Srgb,
    /// The pixels were converted to sRGB.
    Converted,
}

/// THE entry for decoded images: convert straight RGBA8 (`rgba`, alpha untouched) tagged with the profile `icc` to
/// sRGB in place. An sRGB profile changes nothing; a GRAY profile reads the red channel; a CMYK profile is refused
/// (the decoder already turned CMYK samples into RGB: JPEG-CMYK-ICC owed). A refusal leaves `rgba` as decoded.
pub fn apply_icc_to_srgb(icc: &[u8], rgba: &mut [u8]) -> Result<Applied, Refusal> {
    match Transform::for_rgba(icc)? {
        None => Ok(Applied::Srgb),
        Some(xf) => {
            xf.apply_rgba(rgba);
            Ok(Applied::Converted)
        }
    }
}

/// H.273's colour primaries as (x, y) of red, green, blue and white; None: not read.
fn chroma_of(primaries: u16) -> Option<[[f32; 2]; 4]> {
    const D65_XY: [f32; 2] = [0.3127, 0.3290];
    const C_XY: [f32; 2] = [0.310, 0.316];
    Some(match primaries {
        1 => display::SRGB_XY,
        4 => [[0.67, 0.33], [0.21, 0.71], [0.14, 0.08], C_XY],
        5 => [[0.64, 0.33], [0.29, 0.60], [0.15, 0.06], D65_XY],
        6 | 7 => [[0.630, 0.340], [0.310, 0.595], [0.155, 0.070], D65_XY],
        8 => [[0.681, 0.319], [0.243, 0.692], [0.145, 0.049], C_XY],
        9 => [[0.708, 0.292], [0.170, 0.797], [0.131, 0.046], D65_XY],
        11 => [[0.680, 0.320], [0.265, 0.690], [0.150, 0.060], [0.314, 0.351]],
        12 => [[0.680, 0.320], [0.265, 0.690], [0.150, 0.060], D65_XY],
        22 => [[0.630, 0.340], [0.295, 0.605], [0.155, 0.077], D65_XY],
        _ => return None,
    })
}

/// HEIF-NCLX-WIDE (LEDGER SR1788): the transform to sRGB of a picture that states its colours by H.273 code points and
/// carries no profile (an HEIF's `colr` nclx). None: they are sRGB's, or nothing this converts, and the pixels stay as
/// they are. BT.709's transfer and its kin (1, 6, 14, 15) and an unstated one read as sRGB's curve, as Chromium reads
/// them. Not converted: PQ (16) and HLG (18), which are [`hdr_to_srgb`]'s; 7, 9 to 12 and 17; primaries 2, 3 and 10.
pub fn code_points_to_srgb(primaries: u16, transfer: u16) -> Option<Transform> {
    let chroma = chroma_of(primaries)?;
    let curve = match transfer {
        1 | 2 | 6 | 13 | 14 | 15 => SRGB_TRC,
        4 => Curve::Gamma(2.2),
        5 => Curve::Gamma(2.8),
        8 => Curve::Gamma(1.0),
        _ => return None,
    };
    if primaries == 1 && curve == SRGB_TRC {
        return None;
    }
    let m = display::colorants(&chroma).ok()?;
    Transform::to_srgb(&Profile { model: Model::MatrixTrc { m, trc: [curve.clone(), curve.clone(), curve] }, ..SRGB }).ok()
}

/// HEIF-HDR-TONE (LEDGER SR1830): straight RGBA8 in PQ (`transfer` 16) or HLG (18) to sRGB in place, its light brought into
/// a screen's range as Chromium 158 brings it (measured: tests/hdr_chromium.txt; the curve is the reference white tone
/// map). False, and nothing touched, for any other transfer or primaries this does not read; unstated ones (2) are BT.709's.
///
/// Light is counted in 203 nits, the white of a page. HLG takes its 1.2 system gamma at 1000 nits. The largest channel in
/// BT.2020 picks one gain for all three: up to 1 a straight line to `y`; from there to the photo's peak a curve to full,
/// eight points of a parabola joined in the logarithm of the gain; over it, full. The peak is `max_cll` nits (a `clli`'s
/// MaxCLL), 1000 where there is none; `y` is a half at 1000 and more, and nearer 1 the less there is to bring in. A peak
/// of 203 or less is only cut.
pub fn hdr_to_srgb(primaries: u16, transfer: u16, max_cll: Option<u16>, rgba: &mut [u8]) -> bool {
    use math_core::{expf, log2f, powf, sqrtf};
    const NITS: f32 = 203.0;
    /// The steps of the tables, each over the square root of what it is of: fine where the eye is.
    const STEPS: usize = 4096;
    let Some(chroma) = chroma_of(if primaries == 2 { 1 } else { primaries }) else { return false };
    let (Ok(own), Ok(wide), Ok(out)) = (display::colorants(&chroma), display::colorants(&chroma_of(9).unwrap_or(chroma)), display::colorants(&display::SRGB_XY)) else {
        return false;
    };
    // A code value's light: PQ's own in 203 nits, HLG's of the scene.
    let light: [f32; 256] = core::array::from_fn(|i| {
        let v = i as f32 / 255.0;
        if transfer == 16 {
            let p = powf(v, 32.0 / 2523.0);
            powf((p - 0.8359375).max(0.0) / (18.8515625 - 18.6875 * p), 16384.0 / 2610.0) * 10000.0 / NITS
        } else if v <= 0.5 {
            v * v / 3.0
        } else {
            (expf((v - 0.559_910_7) / 0.178_832_77) + 0.284_668_92) / 12.0
        }
    });
    let most = match transfer {
        16 => light[255],
        18 => 1000.0 / NITS,
        _ => return false,
    };
    // The system gamma's part of the gain, by the scene's luminance (the picture's own weights, at its own white).
    let [x, y] = chroma[3];
    let own_white = transform::mul(&bradford(transform::D50, [x / y, 1.0, (1.0 - x - y) / y]), &own);
    let system: Vec<f32> = (0..=STEPS).map(|i| powf(i as f32 / STEPS as f32, 0.4) * most).collect();
    // The gain by the largest channel.
    let peak = f32::from(max_cll.filter(|&c| c > 0).unwrap_or(1000)) / NITS;
    let knee = 1.0 - 0.5 * (log2f(peak) / log2f(1000.0 / NITS)).min(1.0);
    let (mx, my) = (0.35 + 0.65 / knee, 0.35 * knee + 0.65);
    let points: [[f32; 3]; 8] = core::array::from_fn(|i| {
        let t = i as f32 / 7.0;
        let u = 1.0 - t;
        let (x, y) = (u * u + 2.0 * u * t * mx + t * t * peak, u * u * knee + 2.0 * u * t * my + t * t);
        let slope = (u * (my - knee) + t * (1.0 - my)) / (u * (mx - 1.0) + t * (peak - mx));
        [x, log2f(y / x), (x * slope - y) * core::f32::consts::LOG2_E / (x * y)]
    });
    let gain: Vec<f32> = (0..=STEPS)
        .map(|i| {
            let x = i as f32 / STEPS as f32 * (i as f32 / STEPS as f32) * most;
            if peak <= 1.0 {
                1.0
            } else if x <= 1.0 {
                knee
            } else if x >= peak {
                1.0 / x
            } else {
                let k = points.iter().rposition(|p| p[0] <= x).unwrap_or(0).min(6);
                let ([xa, ga, ma], [xb, gb, mb]) = (points[k], points[k + 1]);
                let (h, u) = (xb - xa, (x - xa) / (xb - xa));
                let (u2, u3) = (u * u, u * u * u);
                math_core::exp2f((2.0 * u3 - 3.0 * u2 + 1.0) * ga + (u3 - 2.0 * u2 + u) * h * ma + (3.0 * u2 - 2.0 * u3) * gb + (u3 - u2) * h * mb)
            }
        })
        .collect();
    let code: Vec<u8> = (0..=STEPS).map(|i| (oetf(i as f32 / STEPS as f32 * (i as f32 / STEPS as f32)) * 255.0 + 0.5) as u8).collect();
    let at = |t: &[f32], v: f32| {
        let v = sqrtf(v.clamp(0.0, 1.0)) * STEPS as f32;
        let i = (v as usize).min(STEPS - 1);
        t[i] + (t[i + 1] - t[i]) * (v - i as f32)
    };
    let (to_wide, to_out) = (transform::mul(&transform::inverse(&wide), &own), transform::mul(&transform::inverse(&out), &own));
    for px in rgba.chunks_exact_mut(4) {
        let own = [light[px[0] as usize], light[px[1] as usize], light[px[2] as usize]];
        let w = transform::apply(&to_wide, own);
        let largest = w[0].max(w[1]).max(w[2]);
        let system = if transfer == 18 { at(&system, own_white[1][0] * own[0] + own_white[1][1] * own[1] + own_white[1][2] * own[2]) } else { 1.0 };
        let gain = system * at(&gain, largest * system / most);
        for (c, v) in px.iter_mut().zip(transform::apply(&to_out, own)) {
            *c = code[(sqrtf((v * gain).clamp(0.0, 1.0)) * STEPS as f32 + 0.5) as usize];
        }
    }
    true
}

// ── KERNEL-ICC-CACHE (LEDGER SR376): one built transform per profile, kept across opens ──

/// The 64-bit FNV-1a hash of `b` (the [`TransformCache`] key, with the length).
pub fn fnv1a64(b: &[u8]) -> u64 {
    b.iter().fold(0xcbf2_9ce4_8422_2325u64, |h, &x| (h ^ x as u64).wrapping_mul(0x0000_0100_0000_01b3))
}

/// The slots a [`TransformCache`] keeps.
pub const TRANSFORM_CACHE_SLOTS: usize = 4;

/// [`Transform::for_rgba`]'s answers for the last [`TRANSFORM_CACHE_SLOTS`] profiles (least recently used evicted),
/// keyed by [`fnv1a64`] and the length of the bytes; an sRGB answer (`Ok(None)`) and a refusal are kept too. The
/// caller owns the lock (the kernel Facet's one `Mutex`).
pub struct TransformCache {
    /// Most recent first.
    slots: alloc::vec::Vec<(u64, usize, Result<Option<Transform>, Refusal>)>,
    builds: u32,
}

impl TransformCache {
    /// An empty cache (a `static`'s initialiser).
    pub const fn new() -> TransformCache {
        TransformCache { slots: alloc::vec::Vec::new(), builds: 0 }
    }

    /// [`Transform::for_rgba`] of `icc`, built once per profile while it stays among the recent ones (a clone of the
    /// kept transform).
    pub fn for_rgba(&mut self, icc: &[u8]) -> Result<Option<Transform>, Refusal> {
        let key = (fnv1a64(icc), icc.len());
        if let Some(i) = self.slots.iter().position(|s| (s.0, s.1) == key) {
            let hit = self.slots.remove(i);
            self.slots.insert(0, hit);
        } else {
            self.builds = self.builds.wrapping_add(1);
            self.slots.insert(0, (key.0, key.1, Transform::for_rgba(icc)));
            self.slots.truncate(TRANSFORM_CACHE_SLOTS);
        }
        self.slots[0].2.clone()
    }

    /// How many profiles were parsed and built (misses).
    pub fn builds(&self) -> u32 {
        self.builds
    }
}

impl Default for TransformCache {
    fn default() -> TransformCache {
        TransformCache::new()
    }
}
