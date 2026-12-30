// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una

//! A picture's thumbnail. The head first: pixel_core's ONE header reader (`facts_of`) answers the size from at most
//! [`Caps::head`] bytes, and a picture over [`Caps::max_pixels`] (or a file over [`Caps::max_file`]) is refused BEFORE
//! its body is read (a 60000 x 60000 PNG header costs its head). Then the file whole, through the counted door, pixel_core's
//! first-frame decode (an animation's first picture: the Quarry rule, `decode_first_frame`), and [`crate::scale`].
//! The cancel flag is read between every stage; a decode that has started runs to its end, bounded by the pixel cap.
//! A JPEG (JPEG-DCT-SCALE SR1490) takes its own road: pixel_core's `decode_scaled` at the box's fitted size, so a
//! photo far over the pixel cap still gets its picture; its caps are [`Caps::jpeg_file`], [`Caps::coef_bytes`] and
//! [`Caps::jpeg_out_pixels`] (a progressive file keeps every coefficient: one over the cap is words only).
//! THUMB-ORIENTATION (SR1496): the picture is shown upright: an EXIF orientation (JPEG, a camera RAW's preview) turns
//! the small picture through pixel_core's ONE `orient_rgba`, the fit computed from the turned size.

use alloc::sync::Arc;
use alloc::vec;
use core::sync::atomic::AtomicBool;

use demux_core::ReadAt;
use demux_core::at::read_exact;

use crate::read::Counted;
use crate::{Caps, Thumb, Why, scale};

/// The picture `src` shows, within `caps`.
pub fn make(src: Arc<dyn ReadAt>, caps: &Caps, cancel: &Arc<AtomicBool>) -> Thumb {
    let len = src.len();
    let any_file = caps.max_file.max(caps.jpeg_file);
    if len > any_file {
        return Thumb::Nothing(Why::TooLarge);
    }
    let src = Counted::new(src, caps.head.saturating_add(any_file), cancel.clone());
    picture(&src, len, caps)
}

fn picture(src: &Arc<Counted>, len: u64, caps: &Caps) -> Thumb {
    let mut head = vec![0u8; len.min(caps.head) as usize];
    if read_exact(&**src, 0, &mut head).is_err() {
        return Thumb::Nothing(src.stopped().unwrap_or(Why::Unreadable));
    }
    // JPEG-DCT-SCALE (SR1490): a JPEG has its own road and its own caps.
    let jpeg = pixel_core::sniff(&head) == Some(pixel_core::Format::Jpeg);
    if len > if jpeg { caps.jpeg_file } else { caps.max_file } {
        return Thumb::Nothing(Why::TooLarge);
    }
    let Some(f) = pixel_core::facts_of(&head) else { return Thumb::Nothing(Why::Unreadable) };
    if f.width == 0 || f.height == 0 {
        return Thumb::Nothing(Why::Unreadable);
    }
    if !jpeg && f.width as u64 * f.height as u64 > caps.max_pixels {
        return Thumb::Nothing(Why::TooLarge);
    }
    let bytes = if head.len() as u64 == len {
        head
    } else {
        drop(head);
        let mut all = vec![0u8; len as usize];
        if read_exact(&**src, 0, &mut all).is_err() {
            return Thumb::Nothing(src.stopped().unwrap_or(Why::Unreadable));
        }
        all
    };
    if src.cancelled() {
        return Thumb::Nothing(Why::Cancelled);
    }
    let img = if jpeg {
        // The smallest 1/s that still covers the box's fitted size; the guards are on what is made.
        // Covering either way the picture may stand (its orientation is known only once it is decoded): the larger of
        // the upright fit and the turned one, in the stored orientation.
        let (a, b) = (scale::fitted(f.width, f.height, caps.box_w, caps.box_h), scale::fitted(f.height, f.width, caps.box_w, caps.box_h));
        let at_least = (a.0.max(b.1), a.1.max(b.0));
        let limits = pixel_core::jpeg::ScaleLimits { max_coef_bytes: caps.coef_bytes, max_out_pixels: caps.jpeg_out_pixels };
        match pixel_core::jpeg::decode_scaled(&bytes, at_least, limits) {
            Ok(s) => s.image,
            Err(e) if e.is_too_large() => return Thumb::Nothing(Why::TooLarge),
            Err(_) => return Thumb::Nothing(Why::Unreadable),
        }
    } else {
        match pixel_core::decode_first_frame_within(&bytes, &pixel_core::Budget::for_host()) {
            Ok(i) => i,
            Err(e) if e.is_too_large() => return Thumb::Nothing(Why::TooLarge),
            Err(_) => return Thumb::Nothing(Why::Unreadable),
        }
    };
    drop(bytes);
    if src.cancelled() {
        return Thumb::Nothing(Why::Cancelled);
    }
    // The size the FULL picture fits the box at as it is SHOWN (a JPEG decoded at 1/s is made at it exactly; SR1490),
    // made in the stored orientation and then turned by pixel_core's ONE mapping (THUMB-ORIENTATION SR1496): a
    // portrait photo fills the box as portrait.
    let o = img.orientation;
    let turned = (5..=8).contains(&o);
    let (sw, sh) = if turned { (f.height, f.width) } else { (f.width, f.height) };
    let (fw, fh) = scale::fitted(sw, sh, caps.box_w, caps.box_h);
    let (dw, dh) = if turned { (fh, fw) } else { (fw, fh) };
    let (dw, dh) = (dw.min(img.width), dh.min(img.height));
    match scale::into_size(img.width, img.height, &img.rgba, dw, dh) {
        Some(pic) => {
            let (w, h, rgba) = pixel_core::orient_rgba(pic.w, pic.h, &pic.rgba, o);
            Thumb::Still { pic: crate::Rgba { w, h, rgba }, length_ns: None }
        }
        None => Thumb::Nothing(Why::Unreadable),
    }
}
