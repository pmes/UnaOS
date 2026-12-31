// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! CHARTER: Stria (A/V) — seam `shared-core` (hevc_core's SEI reader: the decoded picture hash, nothing else).
//!
//! HEVCCONF (LEDGER SR321): the decoded picture hash SEI message (7.3.5 sei_message, D.2.19 decoded_picture_hash,
//! payloadType 132 in a SUFFIX_SEI_NUT) and its check (D.3.19) against the decoded sample arrays after the in-loop
//! filters, the full pic_width x pic_height picture (not the conformance-window crop). The CRC and checksum variants are
//! computed here; HEVCLEVELLINE (SR368, HEVCSEI-MD5): so is MD5, through crypto_core's digest ([`plane_md5`], the
//! `Md5Unchecked` verdict deleted). SEI is non-normative: a malformed message never
//! fails a decode (the decoder drops it). HEVCSCCTAIL (SR365, HEVCREXT-MONOHASH): a 4:0:0 picture's hash carries one
//! component ([`picture_hash_n`]) and is checked over its one sample array.

use crate::picture::Plane;
use crate::{Error, Result};
use PictureHash::{Checksum, Crc, Md5};

/// The decoded_picture_hash of one picture, per colour component (cIdx 0, 1, 2).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PictureHash {
    /// hash_type 0: picture_md5.
    Md5([[u8; 16]; 3]),
    /// hash_type 1: picture_crc.
    Crc([u16; 3]),
    /// hash_type 2: picture_checksum.
    Checksum([u32; 3]),
}

/// The verdict of [`check`] for one picture.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum HashCheck {
    /// Every component matches.
    Match,
    /// SR1090: bit c set for each component (cIdx) whose hash differs (0b001 Y, 0b010 Cb, 0b100 Cr).
    Mismatch(u8),
}

/// The decoded_picture_hash (payloadType 132) of a SEI RBSP (7.3.2.4 sei_rbsp: sei_message()s until the trailing bits),
/// `None` when the RBSP carries none or a reserved hash_type. Three components ([`picture_hash_n`] with 3).
pub fn picture_hash(rbsp: &[u8]) -> Result<Option<PictureHash>> {
    picture_hash_n(rbsp, 3)
}

/// HEVCSCCTAIL (SR365): [`picture_hash`] of a picture with `components` colour components (D.2.19: 1 at
/// chroma_format_idc 0, else 3); the components it does not carry are 0.
pub fn picture_hash_n(rbsp: &[u8], components: usize) -> Result<Option<PictureHash>> {
    message(rbsp, 132)?.map_or(Ok(None), |p| decoded_picture_hash(p, components.clamp(1, 3)))
}

/// D.2.8 recovery_point( payloadSize ): recovery_poc_cnt.
pub fn recovery_point(rbsp: &[u8]) -> Result<Option<i32>> {
    Ok(message(rbsp, 6)?.map(|p| h264_core::bits::BitReader::new(p).se()))
}

/// The payload of the first message of type `ty` (7.3.5).
fn message(rbsp: &[u8], ty: usize) -> Result<Option<&[u8]>> {
    let mut i = 0;
    // more_rbsp_data(): stop at the rbsp_stop_one_bit byte followed only by zeros.
    while i < rbsp.len() && !(rbsp[i] == 0x80 && rbsp[i + 1..].iter().all(|&b| b == 0)) {
        let ff = |i: &mut usize| -> Result<usize> {
            let mut v = 0;
            loop {
                let b = *rbsp.get(*i).ok_or(Error::Truncated)?;
                *i += 1;
                v += b as usize;
                if b != 0xFF {
                    return Ok(v);
                }
            }
        };
        let payload_type = ff(&mut i)?;
        let payload_size = ff(&mut i)?;
        let payload = rbsp.get(i..i + payload_size).ok_or(Error::Truncated)?;
        i += payload_size;
        if payload_type == ty {
            return Ok(Some(payload));
        }
    }
    Ok(None)
}

/// D.2.19 decoded_picture_hash( payloadSize ).
fn decoded_picture_hash(p: &[u8], comps: usize) -> Result<Option<PictureHash>> {
    let (&hash_type, rest) = p.split_first().ok_or(Error::Truncated)?;
    let n = match hash_type {
        0 => 16,
        1 => 2,
        2 => 4,
        _ => return Ok(None),
    };
    if rest.len() < comps * n {
        return Err(Error::Truncated);
    }
    let zero = [0u8; 16];
    let c = |k: usize| if k < comps { &rest[k * n..(k + 1) * n] } else { &zero[..n] };
    Ok(Some(match hash_type {
        0 => Md5([0, 1, 2].map(|k| c(k).try_into().unwrap())),
        1 => Crc([0, 1, 2].map(|k| u16::from_be_bytes(c(k).try_into().unwrap()))),
        _ => Checksum([0, 1, 2].map(|k| u32::from_be_bytes(c(k).try_into().unwrap()))),
    }))
}

/// D.3.19 pictureData: one byte per sample at bitDepth 8, two (low byte first) above.
fn for_each_byte(p: &Plane, bit_depth: u32, mut f: impl FnMut(u8)) {
    for &v in &p.data {
        f(v as u8);
        if bit_depth > 8 {
            f((v >> 8) as u8);
        }
    }
}

/// D.3.19 picture_crc of one component: the bitwise CRC (polynomial 0x1021, initial 0xFFFF) of pictureData followed
/// by two zero bytes (the CRC-16/AUG-CCITT form: "123456789" gives 0xE5CC).
pub fn plane_crc(p: &Plane, bit_depth: u32) -> u16 {
    fn feed(crc: &mut u16, byte: u8) {
        for k in 0..8 {
            let msb = (*crc >> 15) & 1;
            let bit = ((byte >> (7 - k)) & 1) as u16;
            *crc = ((*crc << 1) | bit) ^ (msb * 0x1021);
        }
    }
    let mut crc = 0xFFFFu16;
    for_each_byte(p, bit_depth, |b| feed(&mut crc, b));
    feed(&mut crc, 0);
    feed(&mut crc, 0);
    crc
}

/// D.3.19 picture_checksum of one component: the sum of every sample byte XORed with
/// xorMask = (x & 0xFF) ^ (y & 0xFF) ^ (x >> 8) ^ (y >> 8), modulo 2^32.
pub fn plane_checksum(p: &Plane, bit_depth: u32) -> u32 {
    let mut sum = 0u32;
    for y in 0..p.h {
        for x in 0..p.w {
            let mask = ((x & 0xFF) ^ (y & 0xFF) ^ (x >> 8) ^ (y >> 8)) as u32;
            let v = p.data[y * p.w + x] as u32;
            sum = sum.wrapping_add((v & 0xFF) ^ mask);
            if bit_depth > 8 {
                sum = sum.wrapping_add((v >> 8) ^ mask);
            }
        }
    }
    sum
}

/// HEVCLEVELLINE (SR368, HEVCSEI-MD5): D.3.19 picture_md5 of one component: the MD5 (crypto_core, RFC 1321) of
/// pictureData, the same bytes [`plane_crc`] reads.
pub fn plane_md5(p: &Plane, bit_depth: u32) -> [u8; 16] {
    let mut md5 = crypto_core::md5::Md5::new();
    let (mut buf, mut n) = ([0u8; 64], 0);
    for_each_byte(p, bit_depth, |b| {
        buf[n] = b;
        n += 1;
        if n == buf.len() {
            md5.update(&buf);
            n = 0;
        }
    });
    md5.update(&buf[..n]);
    md5.finalize()
}

/// Check a picture's decoded sample arrays (after deblocking and SAO) against its decoded_picture_hash. HEVCREXT
/// (SR334): D.3.19's bitDepth is per component — BitDepthY for plane 0, BitDepthC (`bit_depth_c`) for planes 1 and 2.
/// HEVCSCCTAIL (SR365): a 4:0:0 picture (0x0 chroma planes) is checked over its one component.
pub fn check(planes: &[Plane; 3], bit_depth: u32, bit_depth_c: u32, h: &PictureHash) -> HashCheck {
    let comps = if planes[1].data.is_empty() && planes[2].data.is_empty() { 1 } else { 3 }; let mut bad = 0u8;
    for c in 0..comps {
        let bd = if c == 0 { bit_depth } else { bit_depth_c };
        let ok = match h {
            Md5(want) => plane_md5(&planes[c], bd) == want[c],
            Crc(want) => plane_crc(&planes[c], bd) == want[c],
            Checksum(want) => plane_checksum(&planes[c], bd) == want[c],
        };
        if !ok {
            bad |= 1 << c;
        }
    }
    if bad == 0 { HashCheck::Match } else { HashCheck::Mismatch(bad) }
}

// ---- HEVCSEIALLCIDX (LEDGER SR1090): the cIdx-mask verdict's helper and print (named tail block) ----

impl HashCheck {
    /// SR1090: whether component `c` (cIdx 0 Y, 1 Cb, 2 Cr) is among the mismatching ones.
    pub fn component(&self, c: usize) -> bool {
        match *self {
            HashCheck::Match => false,
            HashCheck::Mismatch(m) => c < 8 && m >> c & 1 == 1,
        }
    }
}

/// SR1090: `Match`, or `Mismatch(` the failing planes joined by `+` `)`, e.g. `Mismatch(Y+Cb)`.
impl core::fmt::Debug for HashCheck {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        let HashCheck::Mismatch(m) = *self else { return f.write_str("Match") };
        f.write_str("Mismatch(")?;
        let mut sep = "";
        for (c, name) in ["Y", "Cb", "Cr"].iter().enumerate() {
            if m >> c & 1 == 1 {
                write!(f, "{sep}{name}")?;
                sep = "+";
            }
        }
        f.write_str(")")
    }
}

#[cfg(test)]
mod hevcseiallcidx_tests {
    use super::{check, plane_checksum, HashCheck, PictureHash};
    use crate::picture::Plane;
    use alloc::{format, vec};

    fn pic() -> [Plane; 3] {
        [Plane { w: 2, h: 2, data: vec![1, 2, 3, 4] }, Plane { w: 1, h: 1, data: vec![5] }, Plane { w: 1, h: 1, data: vec![6] }]
    }

    /// The picture's true checksums, with 1 added to the word of every cIdx whose bit is set in `off`.
    fn sums(p: &[Plane; 3], off: u8) -> PictureHash {
        PictureHash::Checksum(core::array::from_fn(|c| plane_checksum(&p[c], 8).wrapping_add(u32::from(off >> c & 1))))
    }

    #[test]
    fn hash_check_all_cidx_luma_and_cb() {
        let p = pic();
        let v = check(&p, 8, 8, &sums(&p, 0b011));
        assert_eq!(v, HashCheck::Mismatch(0b011));
        assert_eq!(format!("{v:?}"), "Mismatch(Y+Cb)");
    }

    #[test]
    fn hash_check_all_cidx_cr_only_and_all_three() {
        let p = pic();
        assert_eq!(check(&p, 8, 8, &sums(&p, 0)), HashCheck::Match);
        assert_eq!(format!("{:?}", HashCheck::Match), "Match");
        let cr = check(&p, 8, 8, &sums(&p, 0b100));
        assert_eq!(cr, HashCheck::Mismatch(0b100));
        assert_eq!(format!("{cr:?}"), "Mismatch(Cr)");
        let all = check(&p, 8, 8, &sums(&p, 0b111));
        assert_eq!(all, HashCheck::Mismatch(0b111));
        assert_eq!(format!("{all:?}"), "Mismatch(Y+Cb+Cr)");
    }

    #[test]
    fn hash_check_all_cidx_monochrome() {
        let p = pic();
        let mono = [p[0].clone(), Plane { w: 0, h: 0, data: vec![] }, Plane { w: 0, h: 0, data: vec![] }];
        let h = PictureHash::Checksum([plane_checksum(&p[0], 8) + 1, 7, 7]);
        let v = check(&mono, 8, 8, &h);
        assert_eq!(v, HashCheck::Mismatch(0b001));
        assert_eq!(format!("{v:?}"), "Mismatch(Y)");
    }

    #[test]
    fn hash_check_all_cidx_component_and_print() {
        assert!(HashCheck::Mismatch(0b010).component(1));
        assert!(HashCheck::Mismatch(0b011).component(1));
        assert!(!HashCheck::Mismatch(0b001).component(1));
        assert!(!HashCheck::Match.component(0));
        // tests/conformance.rs `check_vector`'s `{bad:?}` print of its (POC, verdict) list.
        assert_eq!(format!("{:?}", vec![&(2, HashCheck::Mismatch(0b011))]), "[(2, Mismatch(Y+Cb))]");
    }
}
