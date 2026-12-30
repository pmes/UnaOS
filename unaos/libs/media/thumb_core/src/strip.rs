// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una

//! A sound's strip: [`Caps::windows`] windows of [`Caps::window_ms`] spread evenly over it, each sought to through
//! audio_core's seek tables (never decoded up to, never walked: the estimate is enough to place a window), decoded, and reduced by timeline_core's ONE peaks rule
//! (`view::peaks_of`, the editor's waveform) to one height. A 2-hour MP3 reads 1.3 MB for 40 windows; decoding it
//! whole would read 115 MB and take 12 s (MEASURE): never done. A sound that cannot seek shows its length only.
//!
//! The doors are Stria's (`media_open`): the container door first (`Demuxer::open_at` over the counted door, then
//! audio_core's `container::open_demuxed`), else the bare door over the face's reader ([`crate::Host::bare_audio`]:
//! the host's ONE `file_at::Reader`), every byte through the same counted door.

use alloc::sync::Arc;
use alloc::vec;
use alloc::vec::Vec;
use core::sync::atomic::AtomicBool;

use audio_core::{AudioDecoder, Decoder};
use demux_core::{Demuxer, Error as DemuxError, OpenOptions, ReadAt};

use crate::read::Counted;
use crate::{Caps, Host, Thumb, Why};

/// The most channels a window is decoded at (the peak bound [`Caps::peak_bytes`] states).
pub const MAX_CHANNELS: u16 = 8;
/// The rate a window's buffer is sized for at most, in frames a second (LEDGER SR2077): Stria's `BARE_RATES` ends here, four times
/// the fastest a studio records at. The rate is the FILE's word: a faster sound is drawn of shorter windows, never of a larger buffer.
pub const MAX_RATE: u32 = 768_000;

/// The strip `src` shows, within `caps`, and the sound's length.
pub fn make(src: Arc<dyn ReadAt>, caps: &Caps, cancel: &Arc<AtomicBool>, host: &mut dyn Host) -> Thumb {
    let src = Counted::new(src, caps.sound_bytes, cancel.clone());
    sound(&src, caps, host)
}

fn sound(src: &Arc<Counted>, caps: &Caps, host: &mut dyn Host) -> Thumb {
    let opts = OpenOptions { head_max: caps.sound_bytes, ..OpenOptions::default() };
    let (mut dec, container_ns) = match Demuxer::open_at(src.clone(), opts) {
        Ok(d) => {
            if d.audio_track().is_none() {
                return Thumb::Nothing(Why::NoPicture);
            }
            let ns = d.duration_ns();
            match audio_core::container::open_demuxed(d) {
                Ok(s) => (Decoder::from_source(s), Some(ns).filter(|&n| n > 0)),
                Err(_) => return Thumb::Nothing(src.stopped().unwrap_or(Why::Unreadable)),
            }
        }
        Err(DemuxError::Read(_)) => return Thumb::Nothing(src.stopped().unwrap_or(Why::Unreadable)),
        Err(_) => match <Decoder as AudioDecoder>::open(host.bare_audio(src.clone())) {
            Ok(d) => (d, None),
            Err(_) => return Thumb::Nothing(src.stopped().unwrap_or(Why::Unreadable)),
        },
    };
    // A window needs WHERE, not the exact sample: MP3-FAST's walk (a sample-exact seek reads every frame header of the
    // file: 115 MB for 2 hours) is capped at nothing, so each seek is the stated TOC's or the CBR estimate (audio_core's
    // own fallback). Formats with no walk ignore the cap.
    dec.set_cap(0);
    let info = dec.info();
    let length_ns = container_ns.or_else(|| info.frames.filter(|_| info.rate > 0).map(|f| (f as u128 * 1_000_000_000 / info.rate as u128) as u64));
    let Some(total_ns) = length_ns else { return Thumb::Nothing(Why::NoPicture) };
    if info.rate == 0 || info.channels == 0 || info.channels > MAX_CHANNELS || caps.windows == 0 || caps.window_ms == 0 {
        return Thumb::Length(total_ns);
    }
    let ch = info.channels as usize;
    let frames = window_frames(info.rate, caps);
    let mut buf = vec![0f32; frames * ch];
    let total_ms = total_ns / 1_000_000;
    let k = caps.windows as u64;
    let mut peaks: Vec<u8> = Vec::with_capacity(caps.windows as usize);
    for i in 0..k {
        if src.cancelled() {
            return Thumb::Nothing(Why::Cancelled);
        }
        let at = total_ms * i / k + total_ms / (2 * k);
        match dec.seek(at) {
            Ok(Some(_)) => {}
            Ok(None) => return Thumb::Length(total_ns),
            Err(_) => return src.stopped().map(Thumb::Nothing).unwrap_or(Thumb::Length(total_ns)),
        }
        let mut got = 0usize;
        while got < frames {
            match dec.next(&mut buf[got * ch..]) {
                Ok(0) => break,
                Ok(n) => got += n,
                Err(_) => {
                    if let Some(w) = src.stopped() {
                        return Thumb::Nothing(w);
                    }
                    break;
                }
            }
        }
        let p = timeline_core::view::peaks_of(info.rate, info.channels, &buf[..got * ch], 1000 / caps.window_ms.min(1000));
        peaks.push(p.buckets.iter().copied().max().unwrap_or(0));
    }
    let window_us = (frames as u64 * 1_000_000 / info.rate as u64) as u32;
    Thumb::Strip { peaks, length_ns: Some(total_ns), window_us }
}

/// The frames of a window: its time at the sound's rate, or at [`MAX_RATE`] if that is less (LEDGER SR2077).
fn window_frames(rate: u32, caps: &Caps) -> usize {
    (rate.min(MAX_RATE) as u64 * caps.window_ms as u64 / 1000).max(1) as usize
}
