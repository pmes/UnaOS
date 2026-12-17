// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! SOURCEINDEX-ONE (LEDGER SR1401): the ONE answer of a demuxed reel to the render schedule's `SourceIndex` (its length,
//! the keyframe at or before a time), which every face's impl calls: Stria's host (`handlers/stria/src/nle.rs`
//! `Sources`), the UnaOS ring-3 app's source, and (once the bench retires its copy) the kernel's `vplay::Reels`. Before,
//! the same lines lived in four places and differed: only the host read the span of an INDEXED reel (`open_indexed`)
//! holding the time before asking for its keyframe; the others answered from whatever window was loaded (no answer, or
//! an earlier key than the true one). The face keeps what is its own: its stream map, origins, sequences and titles.

use crate::{Demuxer, Timebase};

/// The reel's length in ns: the longest of `tracks` (its video and audio streams). `None`: no track named.
pub fn duration_ns(d: &Demuxer, tracks: &[usize]) -> Option<u64> {
    tracks.iter().filter_map(|&i| d.tracks().get(i)).map(|t| t.duration_ns).max()
}

/// The pts (ns, the stream's own clock) of the last keyframe of `track` presented at or before `t_ns` (the first
/// keyframe when `t_ns` precedes them all): an indexed reel first reads the span holding `t_ns` into a share of the
/// demuxer (no byte copy; the caller's cursor and window untouched). `None`: no such track, or the span would not load.
pub fn keyframe_ns(d: &Demuxer, track: usize, t_ns: i64) -> Option<i64> {
    if d.paged() {
        return d.keyframe_at_or_before(track, t_ns).ok().flatten().map(|(_, p)| p); // DEMUX-READ-TABLE (SR1477): whole, from memory
    }
    let key = if d.indexed() {
        let mut c = d.share();
        c.load_at(track, t_ns).ok()?;
        c.keyframe_before(track, t_ns)
    } else {
        d.keyframe_before(track, t_ns)
    };
    key.map(|(_, p)| p)
}

/// `ns` as whole ticks of `tb`, with 1 us of slack for a time base's rounding (the schedule's rule: a stream that ends
/// a hair before a tick boundary still lasts that tick). In `i128`, the product checked (2^64 x 2^64 does not fit) and the
/// ticks saturating into `i64`; the divisor (< 2^64 x 2^30) always fits.
pub fn whole_ticks(tb: Timebase, ns: u64) -> i64 {
    let div = tb.num.max(1) as i128 * 1_000_000_000;
    let t = (ns as i128 + 1_000).checked_mul(tb.den as i128).map_or(i128::MAX, |p| p / div);
    t.min(i64::MAX as i128) as i64
}
