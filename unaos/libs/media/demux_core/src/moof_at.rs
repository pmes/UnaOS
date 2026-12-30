// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! DEMUXSIZE (LEDGER SR10602): one `moof` read where it lies. A `trun` is a table in the file: its rows are read through the parse's
//! window and handed on one at a time, so a film written as ONE fragment costs what its reader keeps, never its `moof`. The rules
//! are `mp4::parse_moof`'s (tests/by_fragment.rs holds the two to one answer); a reader may begin in the middle of a `trun`, at a
//! [`Point`] the open noted.

use alloc::vec::Vec;

use crate::at::{Fetch, READ_AHEAD};
use crate::mp4::{BoxHeader, NON_SYNC, OVER_TIME, Spans, full, head_at, pts_of};
use crate::read::Reader;
use crate::{Error, Room, Sample, TrackKind};

const OVER: Error = Error::Invalid("chunk offset overflows");

/// Where a row begins inside its `moof`: its `traf` and `trun`, the row's number there, the `traf`'s base and the row's first byte.
#[derive(Clone, Copy)]
pub(crate) struct Point {
    traf: u64,
    trun: u64,
    i: u32,
    base: u64,
    cur: u64,
}

/// `n` samples from `s` on, stated by one row (more than one: by the `trun`'s defaults).
pub(crate) struct Row {
    pub(crate) s: Sample,
    pub(crate) n: u64,
    pub(crate) at: Point,
    /// Its `traf` begins where the one before it ended (neither a base of its own nor the `moof`'s start).
    pub(crate) chained: bool,
}

/// A walk's state from one `moof` to the next.
#[derive(Clone)]
pub(crate) struct Walk {
    /// Only this track's rows are read.
    pub(crate) only: Option<usize>,
    /// The bytes of the tracks passed over are summed, for the `traf`s that begin where they end.
    pub(crate) sums: bool,
    /// Each track's next decode time (a fragment with no `tfdt`).
    pub(crate) next: Vec<i64>,
    pub(crate) room: Room,
}

/// A `traf`'s own numbers.
struct Head {
    ti: usize,
    base: Option<u64>,
    dur: u32,
    size: u32,
    flags: u32,
    dts: Option<i64>,
}

/// `tfhd` and `tfdt`; `None`: a track the `moov` does not declare.
fn head(f: &mut Fetch, traf: &BoxHeader, sp: &Spans, moof: u64) -> Result<Option<Head>, Error> {
    let (mut hd, mut dt) = (None, None);
    let mut p = traf.body;
    while traf.end - p >= 8 && (hd.is_none() || dt.is_none()) {
        let b = head_at(f, p, traf.end)?;
        match &b.kind {
            b"tfhd" if hd.is_none() => hd = Some(b),
            b"tfdt" if dt.is_none() => dt = Some(b),
            _ => {}
        }
        p = b.end;
    }
    let hd = hd.ok_or(Error::Invalid("traf without tfhd"))?;
    let mut r = Reader::new(f.get(hd.body, (hd.end - hd.body).min(40))?);
    let (_, fl) = full(&mut r)?;
    let id = r.u32()?;
    let base = if fl & 0x1 != 0 { Some(r.u64()?) } else { None };
    let ex = sp.trex.iter().find(|t| t.track_id == id).copied().unwrap_or_default();
    if fl & 0x2 != 0 {
        r.u32()?;
    }
    let dur = if fl & 0x8 != 0 { r.u32()? } else { ex.duration };
    let size = if fl & 0x10 != 0 { r.u32()? } else { ex.size };
    let flags = if fl & 0x20 != 0 { r.u32()? } else { ex.flags };
    let Some(ti) = sp.tracks.iter().position(|t| t.0.id == id) else { return Ok(None) };
    let dts = match dt {
        Some(t) => {
            let mut r = Reader::new(f.get(t.body, (t.end - t.body).min(12))?);
            let (v, _) = full(&mut r)?;
            Some(if v == 1 { r.u64()? as i64 } else { r.u32()? as i64 })
        }
        None => None,
    };
    let base = base.or((fl & 0x2_0000 != 0).then_some(moof));
    Ok(Some(Head { ti, base, dur, size, flags, dts }))
}

/// The rows of the `moof` `m`, in file order, from `from` on (a point of the track the walk is for), until `see` says no more
/// (`false`: it did).
pub(crate) fn rows(f: &mut Fetch, m: &BoxHeader, sp: &Spans, w: &mut Walk, mut from: Option<Point>, see: &mut dyn FnMut(usize, Row) -> Result<bool, Error>) -> Result<bool, Error> {
    let moof = m.start as u64;
    let mut prev: Option<u64> = None;
    let mut p = from.map_or(m.body, |x| x.traf as usize);
    while m.end.saturating_sub(p) >= 8 {
        let b = head_at(f, p, m.end)?;
        p = b.end;
        if &b.kind != b"traf" {
            continue;
        }
        let Some(h) = head(f, &b, sp, moof)? else { continue };
        let mine = w.only.is_none_or(|t| t == h.ti);
        if !mine && !w.sums {
            continue;
        }
        let pt = from.take();
        let chained = h.base.is_none() && prev.is_some();
        let base = pt.map_or(h.base.or(prev).unwrap_or(moof), |x| x.base);
        let mut t = Traf { at: b.start as u64, base, chained, cur: pt.map_or(base, |x| x.cur), dts: h.dts.filter(|_| pt.is_none()).unwrap_or(w.next.get(h.ti).copied().unwrap_or(0)), h };
        let mut q = pt.map_or(b.body, |x| x.trun as usize);
        let mut i = pt.map_or(0, |x| x.i);
        while b.end.saturating_sub(q) >= 8 {
            let tr = head_at(f, q, b.end)?;
            q = tr.end;
            if &tr.kind == b"trun" && !trun(f, &tr, sp, &mut w.room, &mut t, core::mem::take(&mut i), mine, see)? {
                return Ok(false);
            }
        }
        if let Some(n) = w.next.get_mut(t.h.ti) {
            *n = t.dts;
        }
        prev = Some(t.cur);
    }
    Ok(true)
}

/// A `traf` being walked: the next sample's byte and decode time.
struct Traf {
    h: Head,
    at: u64,
    base: u64,
    chained: bool,
    cur: u64,
    dts: i64,
}

/// One `trun` from its row `i` on (`i > 0`: a [`Point`]'s, the cursor already there).
#[allow(clippy::too_many_arguments)]
fn trun(f: &mut Fetch, b: &BoxHeader, sp: &Spans, room: &mut Room, t: &mut Traf, i: u32, mine: bool, see: &mut dyn FnMut(usize, Row) -> Result<bool, Error>) -> Result<bool, Error> {
    let mut r = Reader::new(f.get(b.body, (b.end - b.body).min(16))?);
    let (v, tf) = full(&mut r)?;
    let count = r.u32()?;
    if tf & 0x1 != 0 {
        let off = r.i32()? as i64;
        if i == 0 {
            t.cur = (t.base as i64).checked_add(off).ok_or(Error::Invalid("trun data offset overflows"))?.max(0) as u64;
        }
    }
    let first = if tf & 0x4 != 0 { Some(r.u32()?) } else { None };
    let rows = b.body + r.pos();
    let per = 4 * [0x100, 0x200, 0x400, 0x800].iter().filter(|&&x| tf & x != 0).count();
    if (count as usize).saturating_mul(per) > b.end - rows {
        return Err(Error::Truncated);
    }
    let (track, shift) = &sp.tracks[t.h.ti];
    let is_video = track.kind == TrackKind::Video;
    let one = |t: &Traf, (dur, size, flags, cto): (u32, u32, u32, i64)| {
        Ok::<_, Error>(Sample { track_index: 0, offset: t.cur, size, pts: pts_of(t.dts, cto, *shift)?, dts: t.dts, duration: dur as u64, keyframe: !is_video || flags & NON_SYNC == 0, discard_ns: 0, depends: (flags >> 20) as u8 })
    };
    let on = |t: &mut Traf, n: u64, dur: u32, size: u32| {
        t.cur = n.checked_mul(size as u64).and_then(|x| t.cur.checked_add(x)).ok_or(OVER)?;
        t.dts = (dur as i64).checked_mul(n as i64).and_then(|x| t.dts.checked_add(x)).ok_or(Error::Invalid(OVER_TIME))?;
        Ok::<_, Error>(())
    };
    let (h_dur, h_size, h_flags) = (t.h.dur, t.h.size, t.h.flags);
    if per == 0 || !mine && tf & 0x200 == 0 {
        // one size, one duration: the first sample (its flags may be its own), then the rest
        let left = count.saturating_sub(i) as u64;
        if !mine {
            t.cur = left.checked_mul(h_size as u64).and_then(|x| t.cur.checked_add(x)).ok_or(OVER)?;
            return Ok(true);
        }
        room.constant(left as usize, h_size)?;
        let head = if i == 0 { left.min(1) } else { 0 };
        for (n, k, flags) in [(head, 0, first.unwrap_or(h_flags)), (left - head, i.max(1), h_flags)] {
            if n > 0 {
                let row = Row { s: one(t, (h_dur, h_size, flags, 0))?, n, at: Point { traf: t.at, trun: b.start as u64, i: k, base: t.base, cur: t.cur }, chained: t.chained };
                on(t, n, h_dur, h_size)?;
                if !see(t.h.ti, row)? {
                    return Ok(false);
                }
            }
        }
        return Ok(true);
    }
    let mut k = i;
    while k < count {
        let n = (count - k).min((READ_AHEAD / per) as u32);
        let mut r = Reader::new(f.get(rows + k as usize * per, n as usize * per)?);
        for k in k..k + n {
            let dur = if tf & 0x100 != 0 { r.u32()? } else { h_dur };
            let size = if tf & 0x200 != 0 { r.u32()? } else { h_size };
            let flags = if tf & 0x400 != 0 { r.u32()? } else if k == 0 { first.unwrap_or(h_flags) } else { h_flags };
            let raw = if tf & 0x800 != 0 { r.u32()? } else { 0 };
            if !mine {
                t.cur = t.cur.checked_add(size as u64).ok_or(OVER)?;
                continue;
            }
            let cto = if v == 1 { raw as i32 as i64 } else { raw as i64 };
            let row = Row { s: one(t, (dur, size, flags, cto))?, n: 1, at: Point { traf: t.at, trun: b.start as u64, i: k, base: t.base, cur: t.cur }, chained: t.chained };
            on(t, 1, dur, size)?;
            if !see(t.h.ti, row)? {
                return Ok(false);
            }
        }
        k += n;
    }
    Ok(true)
}
