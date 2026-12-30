// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una

//! A sound's strip: [`Caps::windows`] windows of [`Caps::window_ms`] spread evenly over it, each sought to through
//! audio_core's seek tables (never decoded up to, never walked: the estimate is enough to place a window), decoded, and reduced by timeline_core's ONE peaks rule
//! (`view::peaks_of`, the editor's waveform) to one height. A 2-hour MP3 reads 1.3 MB for 40 windows; decoding it
//! whole would read 115 MB and take 12 s (MEASURE): never done. A sound that cannot seek shows its length only; one whose
//! seeks cost more than the budget has fewer windows (THUMB-SOUND-CAPS, SR1614).
//!
//! The doors are Stria's (`media_open`): the container door first (`Demuxer::open_at` over the counted door, then
//! audio_core's `container::open_demuxed`), else the bare door over the face's reader ([`crate::Host::bare_audio`]:
//! the host's ONE `file_at::Reader`), every byte through the same counted door.

use alloc::sync::Arc;
use alloc::vec;
use alloc::vec::Vec;
use core::sync::atomic::AtomicBool;

use audio_core::{AudioDecoder, Decoder};
use demux_core::at::read_exact;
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
    sound(&src, caps, cancel, host).unwrap_or_else(Thumb::Nothing)
}

/// The fewest windows a strip is worth drawing: under it the length alone.
pub const FEWEST: u64 = 4;

/// An open sound: its decoder, and its length when the file says it at once.
fn open(src: &Arc<Counted>, caps: &Caps, host: &mut dyn Host) -> Result<(Decoder, Option<u64>), Why> {
    let gone = |w: Why| src.stopped().unwrap_or(w);
    let opts = OpenOptions { head_max: caps.sound_bytes, ..OpenOptions::default() };
    let (mut dec, container_ns) = match Demuxer::open_at(src.clone(), opts) {
        Ok(d) => {
            if d.audio_track().is_none() {
                return Err(Why::NoPicture);
            }
            let ns = d.duration_ns();
            let s = audio_core::container::open_demuxed(d).map_err(|_| gone(Why::Unreadable))?;
            (Decoder::from_source(s), Some(ns).filter(|&n| n > 0))
        }
        Err(DemuxError::Read(_)) => return Err(gone(Why::Unreadable)),
        Err(_) => (<Decoder as AudioDecoder>::open(host.bare_audio(src.clone())).map_err(|_| gone(Why::Unreadable))?, None),
    };
    // A window needs WHERE, not the exact sample: MP3-FAST's walk (a sample-exact seek reads every frame header of the
    // file: 115 MB for 2 hours) is capped at nothing, so each seek is the stated TOC's or the CBR estimate (audio_core's
    // own fallback). Formats with no walk ignore the cap.
    dec.set_cap(0);
    let length_ns = container_ns.or_else(|| length(&dec));
    Ok((dec, length_ns))
}

fn length(dec: &Decoder) -> Option<u64> {
    let i = dec.info();
    i.frames.filter(|_| i.rate > 0).map(|f| (f as u128 * 1_000_000_000 / i.rate as u128) as u64)
}

/// The same file wholly in memory, when what is left of the budget holds it.
fn in_memory(src: &Arc<Counted>, caps: &Caps, cancel: &Arc<AtomicBool>) -> Option<Arc<Counted>> {
    let len = src.len();
    if len > caps.sound_bytes.saturating_sub(src.bytes()) {
        return None;
    }
    let mut all = vec![0u8; len as usize];
    read_exact(&**src, 0, &mut all).ok()?;
    Some(Counted::new(Arc::new(all), u64::MAX, cancel.clone()))
}

fn sound(src: &Arc<Counted>, caps: &Caps, cancel: &Arc<AtomicBool>, host: &mut dyn Host) -> Result<Thumb, Why> {
    host.hold(caps.sound_peak());
    let mut src = src.clone();
    let (mut dec, mut length_ns) = open(&src, caps, host)?;
    if length_ns.is_none() {
        // THUMB-SOUND-CAPS (SR1614): an Ogg (Opus, Vorbis) learns its length by seeking to its end; until then its strip
        // was given up. It seeks by reading page after page, the same ones again for each window, so one that fits the
        // budget is read once and sought in memory.
        if let Some(mem) = in_memory(&src, caps, cancel) {
            src = mem;
            dec = open(&src, caps, host)?.0;
        }
        let _ = dec.seek(u64::MAX);
        length_ns = length(&dec);
    }
    let total_ns = length_ns.ok_or(src.stopped().unwrap_or(Why::NoPicture))?;
    let info = dec.info();
    if info.rate == 0 || info.channels == 0 || info.channels > MAX_CHANNELS || caps.windows == 0 || caps.window_ms == 0 {
        return Ok(Thumb::Length(total_ns));
    }
    let mut n = caps.windows as u64;
    // SR1614: the first window says what one costs. When the budget will not buy them all, the file is read once if it
    // fits, else the strip has as many windows as it will buy (a FLAC's costs 0.4 MB to find), never none for want of a few.
    let before = src.bytes();
    let first = match window(&mut dec, &src, caps, total_ns, 0, n)? {
        Some(p) => p,
        None => return Ok(Thumb::Length(total_ns)),
    };
    let (cost, left) = ((src.bytes() - before).max(1), caps.sound_bytes.saturating_sub(src.bytes()));
    let mut peaks: Vec<u8> = Vec::with_capacity(n as usize);
    if cost * (n - 1) > left && src.bytes() <= caps.sound_bytes {
        match in_memory(&src, caps, cancel) {
            Some(mem) => {
                src = mem;
                dec = open(&src, caps, host)?.0;
            }
            // A tenth is kept back: a window's cost varies with where it lies.
            None => n = n.min(left / 10 * 9 / cost),
        }
        if n < FEWEST {
            return Ok(Thumb::Length(total_ns));
        }
    } else {
        peaks.push(first);
    }
    for i in peaks.len() as u64..n {
        match window(&mut dec, &src, caps, total_ns, i, n) {
            Ok(Some(p)) => peaks.push(p),
            // The budget ran out all the same (this window lay further than the first): the length is known.
            Ok(None) | Err(Why::OverBudget) => return Ok(Thumb::Length(total_ns)),
            Err(w) => return Err(w),
        }
    }
    let window_us = (window_frames(info.rate, caps) as u64 * 1_000_000 / info.rate as u64) as u32;
    Ok(Thumb::Strip { peaks, length_ns: Some(total_ns), window_us })
}

/// The frames of a window: its time at the sound's rate, or at [`MAX_RATE`] if that is less (LEDGER SR2077).
fn window_frames(rate: u32, caps: &Caps) -> usize {
    (rate.min(MAX_RATE) as u64 * caps.window_ms as u64 / 1000).max(1) as usize
}

/// The height of window `i` of `n` spread over the sound; None when it cannot be sought there.
fn window(dec: &mut Decoder, src: &Arc<Counted>, caps: &Caps, total_ns: u64, i: u64, n: u64) -> Result<Option<u8>, Why> {
    if src.cancelled() {
        return Err(Why::Cancelled);
    }
    let info = dec.info();
    let ch = info.channels as usize;
    let frames = window_frames(info.rate, caps);
    let mut buf = vec![0f32; frames * ch];
    let total_ms = total_ns / 1_000_000;
    match dec.seek(total_ms * i / n + total_ms / (2 * n)) {
        Ok(Some(_)) => {}
        Ok(None) => return Ok(None),
        Err(_) => return src.stopped().map_or(Ok(None), Err),
    }
    let mut got = 0usize;
    while got < frames {
        match dec.next(&mut buf[got * ch..]) {
            Ok(0) => break,
            Ok(n) => got += n,
            Err(_) => {
                if let Some(w) = src.stopped() {
                    return Err(w);
                }
                break;
            }
        }
    }
    let p = timeline_core::view::peaks_of(info.rate, info.channels, &buf[..got * ch], 1000 / caps.window_ms.min(1000));
    Ok(Some(p.buckets.iter().copied().max().unwrap_or(0)))
}
