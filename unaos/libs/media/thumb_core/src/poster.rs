// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una

//! A film's poster. [`rule`] is the kernel Player's (unaos/crates/kernel/src/video/vplay.rs `poster_task`, Quick Look's
//! poster) lifted here whole: the first picture any of the first [`SAMPLES`] samples of the first video track
//! decodes to, a decode error ending the search, no flush. Until the kernel calls this (owed: THUMB-POSTER-KERNEL) the
//! two are two copies of one rule, named in the ledger (R104). Stria's `MediaPoster` is not a third: it opens a paused
//! Player whose first presented frame stays live for play (owed: THUMB-POSTER-STRIA).
//!
//! The film is opened through the spans reader (`Demuxer::open_at`) over the counted door: its index and those samples
//! are read, never the file. A film whose first keyframe is at minute 50 reads 8 samples and shows no picture.

use alloc::sync::Arc;
use core::sync::atomic::AtomicBool;

use demux_core::{Demuxer, OpenOptions, ReadAt};

use crate::read::Counted;
use crate::{Caps, FirstPicture, Host, Rgba, Thumb, Why, scale};

/// How many of the video track's first samples the rule tries.
pub const SAMPLES: usize = 8;

/// THE poster rule over an open film: the first picture of the first [`SAMPLES`] samples (None: none decoded).
pub fn rule(d: &Demuxer, pic: &mut dyn FirstPicture) -> Result<Option<Rgba>, Why> {
    let Some(vt) = d.video_track() else { return Ok(None) };
    // TABLE-CALLERS (LEDGER SR1508): the table read whole on every open kind through demux_core's fallible twin (on a paged
    // open `track_samples` is EMPTY and would read as "no picture"); a read fault or a table's lie is Unreadable, as the
    // payload's own fault below
    for s in d.try_track_samples(d.track_index(vt.id).unwrap_or(0)).take(SAMPLES) {
        let s = s.map_err(|_| Why::Unreadable)?;
        let pk = d.try_packet_at(&s).map_err(|_| Why::Unreadable)?;
        match pic.decode(&pk) {
            Ok(Some(p)) => return Ok(Some(p)),
            Ok(None) => {}
            Err(()) => return Ok(None),
        }
    }
    Ok(None)
}

/// The poster `src` shows, within `caps`, and the film's length.
pub fn make(src: Arc<dyn ReadAt>, caps: &Caps, cancel: &Arc<AtomicBool>, host: &mut dyn Host) -> Thumb {
    let src = Counted::new(src, caps.film_bytes, cancel.clone());
    film(&src, caps, host)
}

fn film(src: &Arc<Counted>, caps: &Caps, host: &mut dyn Host) -> Thumb {
    let opts = OpenOptions { head_max: caps.film_head, ..OpenOptions::default() };
    let d = match Demuxer::open_at(src.clone(), opts) {
        Ok(d) => d,
        Err(_) => return Thumb::Nothing(src.stopped().unwrap_or(Why::Unreadable)),
    };
    let Some(vt) = d.video_track() else { return Thumb::Nothing(Why::NoPicture) };
    if vt.width as u64 * vt.height as u64 > caps.max_pixels {
        return Thumb::Nothing(Why::TooLarge);
    }
    let Some(mut pic) = host.video(vt) else { return Thumb::Nothing(Why::NoPicture) };
    let length_ns = Some(d.duration_ns()).filter(|&n| n > 0);
    match rule(&d, &mut *pic) {
        Ok(Some(p)) => {
            if src.cancelled() {
                return Thumb::Nothing(Why::Cancelled);
            }
            match scale::into_box(p.w, p.h, &p.rgba, caps.box_w, caps.box_h) {
                Some(pic) => Thumb::Still { pic, length_ns },
                None => Thumb::Nothing(Why::Unreadable),
            }
        }
        Ok(None) => Thumb::Nothing(src.stopped().unwrap_or(Why::NoPicture)),
        Err(w) => Thumb::Nothing(src.stopped().unwrap_or(w)),
    }
}
