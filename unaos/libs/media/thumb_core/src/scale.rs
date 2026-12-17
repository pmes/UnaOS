// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una

//! A picture made small: yuv_core's ONE `fit` (the letterbox rule) chooses the size, THE box scaler (`box_rows`, the
//! exact area average) makes it. Never enlarged and never stretched: a picture already inside the box keeps its size
//! (the card centres it). Anything `box_rows` refuses (a side past 65536) is None: no picture, never a nearest-pixel one.

use alloc::vec;
use alloc::vec::Vec;

use yuv_core::scale::{Rect, box_rows, fit};

use crate::Rgba;

/// The size `w x h` is shown at inside `bw x bh`: itself when it fits, else the largest same-shaped size that does.
pub fn fitted(w: u32, h: u32, bw: u32, bh: u32) -> (u32, u32) {
    if w == 0 || h == 0 || bw == 0 || bh == 0 {
        return (0, 0);
    }
    if w <= bw && h <= bh {
        return (w, h);
    }
    let r = fit(w as usize, h as usize, bw as usize, bh as usize);
    (r.w as u32, r.h as u32)
}

/// `rgba` (`w x h`, straight RGBA) box-averaged into `bw x bh` at [`fitted`]'s size. None for a malformed picture.
pub fn into_box(w: u32, h: u32, rgba: &[u8], bw: u32, bh: u32) -> Option<Rgba> {
    let (dw, dh) = fitted(w, h, bw, bh);
    into_size(w, h, rgba, dw, dh)
}

/// `rgba` (`w x h`) box-averaged to exactly `dw x dh` (never larger than `w x h`). JPEG-DCT-SCALE (SR1490): a picture
/// decoded at 1/s is made at the size the FULL picture fits the box at, so the card's picture has the full road's size
/// (1/s rounds the picture's sides up, which would move the fit by a pixel).
pub fn into_size(w: u32, h: u32, rgba: &[u8], dw: u32, dh: u32) -> Option<Rgba> {
    if dw == 0 || dh == 0 || dw > w || dh > h || rgba.len() != w as usize * h as usize * 4 {
        return None;
    }
    let (px, _) = rgba.as_chunks::<4>();
    let (dwu, dhu) = (dw as usize, dh as usize);
    let (mut hs, mut acc, mut row) = (vec![0u32; (dwu + 1) * 4], vec![0u64; 2 * dwu * 4], vec![[0u8; 4]; dwu]);
    let mut out: Vec<u8> = Vec::with_capacity(dwu * dhu * 4);
    let whole = Rect { w: w as usize, h: h as usize, x: 0, y: 0 };
    let ok = box_rows(px, w as usize, whole, dwu, dhu, &mut hs, &mut acc, &mut row, |_, line| {
        for p in line {
            out.extend_from_slice(p);
        }
    });
    (ok && out.len() == dwu * dhu * 4).then_some(Rgba { w: dw, h: dh, rgba: out })
}
