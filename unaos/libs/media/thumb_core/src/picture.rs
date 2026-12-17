// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una

//! A picture's thumbnail. The head first: pixel_core's ONE header reader (`facts_of`) answers the size from at most
//! [`Caps::head`] bytes, and a picture over [`Caps::max_pixels`] (or a file over [`Caps::max_file`]) is refused BEFORE
//! its body is read (a 60000 x 60000 PNG header costs its head). Then the file whole, through the counted door, pixel_core's
//! first-frame decode (an animation's first picture: the Quarry rule, `decode_first_frame`), and [`crate::scale`].
//! The cancel flag is read between every stage; a decode that has started runs to its end, bounded by the pixel cap.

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
    if len > caps.max_file {
        return Thumb::Nothing(Why::TooLarge);
    }
    let src = Counted::new(src, caps.head.saturating_add(caps.max_file), cancel.clone());
    picture(&src, len, caps)
}

fn picture(src: &Arc<Counted>, len: u64, caps: &Caps) -> Thumb {
    let mut head = vec![0u8; len.min(caps.head) as usize];
    if read_exact(&**src, 0, &mut head).is_err() {
        return Thumb::Nothing(src.stopped().unwrap_or(Why::Unreadable));
    }
    let Some(f) = pixel_core::facts_of(&head) else { return Thumb::Nothing(Why::Unreadable) };
    if f.width == 0 || f.height == 0 {
        return Thumb::Nothing(Why::Unreadable);
    }
    if f.width as u64 * f.height as u64 > caps.max_pixels {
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
    let img = match pixel_core::decode_first_frame(&bytes) {
        Ok(i) => i,
        Err(pixel_core::Error::TooLarge) => return Thumb::Nothing(Why::TooLarge),
        Err(_) => return Thumb::Nothing(Why::Unreadable),
    };
    drop(bytes);
    if src.cancelled() {
        return Thumb::Nothing(Why::Cancelled);
    }
    match scale::into_box(img.width, img.height, &img.rgba, caps.box_w, caps.box_h) {
        Some(pic) => Thumb::Still { pic, length_ns: None },
        None => Thumb::Nothing(Why::Unreadable),
    }
}
