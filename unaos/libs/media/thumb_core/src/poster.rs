// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una

//! A film's poster. [`rule`] is the kernel Player's (unaos/crates/kernel/src/video/vplay.rs `poster_task`, Quick Look's
//! poster) lifted here whole: the first picture any of the first [`SAMPLES`] samples of the first video track
//! decodes to, a decode error ending the search. THUMB-HEVC-SPEED (SR1684): a decoder that reorders gives its first
//! picture only once it has decoded two or three more (a phone's HEVC, any film with B pictures), so after a first sample
//! that is a keyframe it is asked for the picture it holds ([`FirstPicture::held`]): one picture decoded for one shown. It
//! is the film's first keyframe; the old rule's was the same one unless pictures shown before it follow it in the file.
//! Until the kernel calls this (owed: THUMB-POSTER-KERNEL) the
//! two are two copies of one rule, named in the ledger (R104). Stria's `MediaPoster` is not a third: it opens a paused
//! Player whose first presented frame stays live for play (owed: THUMB-POSTER-STRIA).
//!
//! The film is opened through the spans reader (`Demuxer::open_at`, a Matroska by its head: `open_indexed_at` with
//! `cueless_lazy`, SR1527) over the counted door: its index and those samples are read, never the file. A film whose first
//! keyframe is at minute 50 reads 8 samples and shows no picture.
//!
//! **A film that begins dark** (FILMS, LEDGER SR1860). If nothing can be seen in the first picture (fewer than 1 in 100 of the thumbnail's
//! pixels lighter than [`DARK`]), the film shows the first of these in which something can: the keyframe at or before 1/10, 1/4 and 1/2 of
//! its length. If there is none, the first stays: a black film is black, and so is one that fades in and has no other keyframe there
//! (the pictures between cost up to half a film's each; owed: FILM-DARK-ONE-KEY). A film that does not begin dark reads and decodes what it did before.

use alloc::sync::Arc;
use alloc::vec::Vec;
use core::sync::atomic::AtomicBool;

use demux_core::{Demuxer, Format, OpenOptions, Packet, ReadAt, Sample, Track};

use crate::read::Counted;
use crate::{Caps, FirstPicture, Host, Rgba, Thumb, Why, scale};

/// How many of the video track's first samples the rule tries.
pub const SAMPLES: usize = 8;

/// FILMS (LEDGER SR1860): a pixel no lighter than this, of 255, cannot be told from black in a small picture.
pub const DARK: u32 = 32;
/// Where a film that begins dark is looked at again: the keyframe at or before these parts of its length, up to the first in which
/// something can be seen. Each is one more picture decoded: a film dark at all of them costs 4.5 times a light one at most, one that
/// fades in at its start about twice (measured: handlers/matrix/tests/film_cost.rs).
pub const PLACES: [(u64, u64); 3] = [(1, 10), (1, 4), (1, 2)];

/// THE poster rule over an open film: the first picture of the first [`SAMPLES`] samples (None: none decoded). A table
/// open reads them from its table; an index open (a Matroska opened by its head, SR1527) reads the same samples, the
/// video track's first in decode order, by its first Cluster's block headers and no further (`Demuxer::lead`, SR1644).
pub fn rule(d: &mut Demuxer, pic: &mut dyn FirstPicture) -> Result<Option<Rgba>, Why> {
    let Some(vt) = d.video_track() else { return Ok(None) };
    let ti = d.track_index(vt.id).unwrap_or(0);
    if d.indexed() {
        // THUMB-MKV-READ (SR1644): one, then all of them: the first sample is a picture in nearly every film, and finding
        // the eighth reads a block header more for each block before it.
        let mut tried = 0;
        for n in [1, SAMPLES] {
            for s in d.lead(ti, n).map_err(|_| Why::Unreadable)?.into_iter().skip(tried) {
                tried += 1;
                let pk = d.try_packet_at(&s).map_err(|_| Why::Unreadable)?;
                if let Some(r) = step(pic, &pk, tried == 1) {
                    return r;
                }
            }
        }
        return Ok(None);
    }
    // TABLE-CALLERS (LEDGER SR1508): the table read whole on every open kind through demux_core's fallible twin (on a paged
    // open `track_samples` is EMPTY and would read as "no picture"); a read fault or a table's lie is Unreadable, as the
    // payload's own fault below
    for (i, s) in d.try_track_samples(ti).take(SAMPLES).enumerate() {
        let s = s.map_err(|_| Why::Unreadable)?;
        let pk = d.try_packet_at(&s).map_err(|_| Why::Unreadable)?;
        if let Some(r) = step(pic, &pk, i == 0) {
            return r;
        }
    }
    Ok(None)
}

/// One sample through the decoder: a picture ends the search, a decode error ends it with none, else the next.
fn step(pic: &mut dyn FirstPicture, pk: &Packet, first: bool) -> Option<Result<Option<Rgba>, Why>> {
    match pic.decode(pk) {
        Ok(Some(p)) => Some(Ok(Some(p))),
        Ok(None) if first && pk.keyframe => pic.held().map(|p| Ok(Some(p))),
        Ok(None) => None,
        Err(()) => Some(Ok(None)),
    }
}

/// The poster `src` shows, within `caps`, and the film's length.
pub fn make(src: Arc<dyn ReadAt>, caps: &Caps, cancel: &Arc<AtomicBool>, host: &mut dyn Host) -> Thumb {
    let src = Counted::new(src, caps.film_bytes, cancel.clone());
    film(&src, caps, host)
}

fn film(src: &Arc<Counted>, caps: &Caps, host: &mut dyn Host) -> Thumb {
    host.hold(caps.film_bytes);
    let opts = OpenOptions { head_max: caps.film_head, ..OpenOptions::default() };
    // NOCUES-CALLERS (LEDGER SR1527): a Matroska head (demux_core's `probe` on the first 8 bytes) opens by its head,
    // `cueless_lazy`: a WebM without Cues is never walked whole for its poster. An MP4 stays a paged `open_at`.
    let mut head = [0u8; 8];
    let n = match src.read_at(0, &mut head) {
        Ok(n) => n,
        Err(_) => return Thumb::Nothing(src.stopped().unwrap_or(Why::Unreadable)),
    };
    let opened = match demux_core::probe(&head[..n]) {
        Some(Format::Matroska) => Demuxer::open_indexed_at(src.clone(), OpenOptions { cueless_lazy: true, ..opts }),
        _ => Demuxer::open_at(src.clone(), opts),
    };
    let mut d = match opened {
        Ok(d) => d,
        Err(_) => return Thumb::Nothing(src.stopped().unwrap_or(Why::Unreadable)),
    };
    let Some(vt) = d.video_track() else { return Thumb::Nothing(Why::NoPicture) };
    if vt.width as u64 * vt.height as u64 > caps.max_pixels {
        return Thumb::Nothing(Why::TooLarge);
    }
    // The bytes read and the decoder's pictures: 24 B a pixel holds the most measured (HEVC 4K, 22; H.264 9; AV1 16).
    host.hold(caps.film_bytes.saturating_add(vt.width as u64 * vt.height as u64 * 24));
    let vt = vt.clone();
    let Some(mut pic) = host.video(&vt) else { return Thumb::Nothing(Why::NoPicture) };
    let length_ns = Some(d.duration_ns()).filter(|&n| n > 0);
    match rule(&mut d, &mut *pic) {
        Ok(Some(p)) => {
            if src.cancelled() {
                return Thumb::Nothing(Why::Cancelled);
            }
            drop(pic);
            let of = Some((p.w, p.h));
            let small = |p: Rgba| scale::into_box(p.w, p.h, &p.rgba, caps.box_w, caps.box_h);
            let Some(mut pic) = small(p) else { return Thumb::Nothing(Why::Unreadable) };
            if !visible(&pic) {
                let mut later = Later { d: &mut d, vt: &vt, host, src, small: &small };
                pic = later.find(length_ns).unwrap_or(pic);
            }
            Thumb::Still { pic, length_ns, of }
        }
        Ok(None) => Thumb::Nothing(src.stopped().unwrap_or(Why::NoPicture)),
        Err(w) => Thumb::Nothing(src.stopped().unwrap_or(w)),
    }
}

/// Something can be seen in `pic`: 1 in 100 of its pixels or more are lighter than [`DARK`].
fn visible(pic: &Rgba) -> bool {
    let light = |p: &[u8; 4]| (p[0] as u32 * 54 + p[1] as u32 * 183 + p[2] as u32 * 19) >> 8;
    let px = pic.rgba.as_chunks::<4>().0;
    px.iter().filter(|p| light(p) > DARK).count() * 100 >= px.len()
}

/// The look for a later picture of a film that begins dark. It reads through the film's one counted door, so the bytes, the time
/// and the flag that end it are those of the whole thumbnail; whatever ends it, the first picture is still there.
struct Later<'a> {
    d: &'a mut Demuxer,
    vt: &'a Track,
    host: &'a mut dyn Host,
    src: &'a Arc<Counted>,
    small: &'a dyn Fn(Rgba) -> Option<Rgba>,
}

impl Later<'_> {
    fn find(&mut self, length_ns: Option<u64>) -> Option<Rgba> {
        let ti = self.d.track_index(self.vt.id).unwrap_or(0);
        let first = self.first(ti)?;
        let mut tried = alloc::vec![first.offset];
        for (n, of) in PLACES {
            let Some(at) = length_ns.map(|l| (l / of * n) as i64) else { break };
            let Some(key) = self.key(ti, at).filter(|k| !tried.contains(&k.offset)) else { continue };
            tried.push(key.offset);
            if self.src.cancelled() {
                return None;
            }
            let pk = self.d.try_packet_at(&key).ok()?;
            let mut pic = self.host.video(self.vt)?;
            let p = match pic.decode(&pk) {
                Ok(p) => p.or_else(|| pic.held()),
                Err(()) => None,
            };
            if let Some(p) = p.and_then(self.small).filter(visible) {
                return Some(p);
            }
        }
        None
    }

    /// The film's first sample.
    fn first(&self, ti: usize) -> Option<Sample> {
        if self.d.indexed() { self.d.lead(ti, 1).ok()?.first().copied() } else { self.d.try_track_samples(ti).next()?.ok() }
    }
    /// The keyframe at or before `at`.
    fn key(&mut self, ti: usize, at: i64) -> Option<Sample> {
        if self.d.indexed() {
            self.d.load_at(ti, at).ok()?;
            // These two are EMPTY on any open but an indexed one: the kind is named beside each call (demux_core's
            // `paged_is_the_default_and_no_caller_outside_reads_an_empty_accessor`).
            let (k, _) = self.d.keyframe_before(ti, at).filter(|_| self.d.indexed())?;
            return self.d.samples().get(k).filter(|_| self.d.indexed()).copied();
        }
        Some(self.d.try_samples_from(ti, at).next()?.ok()?.sample).filter(|s| s.keyframe)
    }
}
