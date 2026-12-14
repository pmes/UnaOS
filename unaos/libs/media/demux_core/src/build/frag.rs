// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! STREAM-FMP4 (LEDGER SR1403): the ONE fragmented-MP4 emitter. The one-shot `mp4_fragmented` ([`super::mp4_with`] with
//! `Mp4Options::fragment`) and the streamed [`super::Fmp4Stream`] write their initial `moov` (with `mvex`), every `moof`
//! (`mfhd`, a `traf` per track: `tfhd`, `tfdt`, `trun`) and the `mfra` through it, into a [`super::moov::Out`]. The one-shot
//! writes every `trun` field per sample ([`Fields::All`], its bytes as before: `tests/moov_bytes.rs`, pinned before the
//! move); the stream writes only what varies in the `traf` ([`Fields::Varying`]: a constant duration or flags go to the
//! `tfhd` defaults, the first sample's flags to `first_sample_flags`, composition offsets only when one is non-zero).

use super::moov::{self, close, open, open_full, u32s, Count, Out};
use super::table::Table;
use super::{bx, fbx, MediaTrack, Mp4Extras, Mp4Options, Put, TrackSpec};
use alloc::vec::Vec;

/// One sample of a `trun`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Entry {
    pub duration: u32,
    pub size: u32,
    /// ISO/IEC 14496-12 §8.8.3.1 sample_flags.
    pub flags: u32,
    /// pts - dts.
    pub cto: i32,
}

/// Sync sample flags (sample_depends_on 2).
pub(crate) const SYNC: u32 = 0x0200_0000;
/// Non-sync sample flags (sample_depends_on 1, sample_is_non_sync_sample).
pub(crate) const NON_SYNC: u32 = 0x0101_0000;

/// One track's samples in a fragment.
pub(crate) struct Traf<'a> {
    pub track_id: u32,
    /// The first sample's decode time (`tfdt`, version 1).
    pub dts: u64,
    pub entries: &'a [Entry],
}

/// Which `trun` fields a `traf` carries.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Fields {
    /// Duration, size, flags and composition offset per sample; `trun` version 1 (the one-shot's bytes).
    All,
    /// What varies (see the module).
    #[allow(dead_code)] // the streamed writer's (SR1404)
    Varying,
}

fn traf<O: Out>(o: &mut O, t: &Traf<'_>, fields: Fields, data_offset: u32) -> Result<(), O::E> {
    let e = t.entries;
    let (mut tf, mut tr) = (0x2_0000u32, 0x1u32); // default-base-is-moof; data_offset present
    let (mut ddur, mut dflags, mut first) = (None, None, None);
    match fields {
        Fields::All => tr |= 0x100 | 0x200 | 0x400 | 0x800,
        Fields::Varying => {
            match e.first() {
                Some(f) if e.iter().all(|x| x.duration == f.duration) => {
                    ddur = Some(f.duration);
                    tf |= 0x8;
                }
                _ => tr |= 0x100,
            }
            tr |= 0x200;
            match (e.first(), e.get(1)) {
                (Some(f), _) if e.iter().all(|x| x.flags == f.flags) => {
                    dflags = Some(f.flags);
                    tf |= 0x20;
                }
                (Some(f), Some(s)) if e[1..].iter().all(|x| x.flags == s.flags) => {
                    dflags = Some(s.flags);
                    tf |= 0x20;
                    first = Some(f.flags);
                    tr |= 0x4;
                }
                _ => tr |= 0x400,
            }
            if e.iter().any(|x| x.cto != 0) {
                tr |= 0x800;
            }
        }
    }
    let at = open(o, b"traf")?;
    let h = open_full(o, b"tfhd", 0, tf)?;
    u32s(o, &[t.track_id])?;
    if let Some(d) = ddur {
        u32s(o, &[d])?;
    }
    if let Some(f) = dflags {
        u32s(o, &[f])?;
    }
    close(o, h)?;
    let h = open_full(o, b"tfdt", 1, 0)?;
    o.put(&t.dts.to_be_bytes())?;
    close(o, h)?;
    let v = if fields == Fields::All || tr & 0x800 != 0 { 1 } else { 0 };
    let h = open_full(o, b"trun", v, tr)?;
    u32s(o, &[e.len() as u32, data_offset])?;
    if let Some(f) = first {
        u32s(o, &[f])?;
    }
    for x in e {
        if tr & 0x100 != 0 {
            u32s(o, &[x.duration])?;
        }
        u32s(o, &[x.size])?;
        if tr & 0x400 != 0 {
            u32s(o, &[x.flags])?;
        }
        if tr & 0x800 != 0 {
            u32s(o, &[x.cto as u32])?;
        }
    }
    close(o, h)?;
    close(o, at)
}

fn moof_at<O: Out>(o: &mut O, seq: u32, trafs: &[Traf<'_>], fields: Fields, moof_len: u64) -> Result<(), O::E> {
    let at = open(o, b"moof")?;
    o.put(&fbx(b"mfhd", 0, 0, &seq.to_be_bytes()))?;
    let mut data = 0u64;
    for t in trafs {
        traf(o, t, fields, (moof_len + 8 + data) as u32)?;
        data += t.entries.iter().map(|x| x.size as u64).sum::<u64>();
    }
    close(o, at)
}

/// The `moof` of fragment `seq` (1-based) over `trafs`, each traf's data following the previous one's in the `mdat` that
/// follows the moof (an 8-byte header); the moof's length.
pub(crate) fn moof<O: Out>(o: &mut O, seq: u32, trafs: &[Traf<'_>], fields: Fields) -> Result<u64, O::E> {
    let mut c = Count(0);
    moov::ok(moof_at(&mut c, seq, trafs, fields, 0));
    moof_at(o, seq, trafs, fields, c.0)?;
    Ok(c.0)
}

/// The fragmented file's `moov`: mvhd (duration `movie_dur`), a `trak` per spec with no samples, `mvex` (a `mehd` of
/// `mehd` when Some; a `trex` per track), the chapters' `udta`.
pub(crate) fn init_moov<O: Out>(o: &mut O, specs: &[&TrackSpec], opts: &Mp4Options, x: &Mp4Extras, movie_ts: u32, movie_dur: u64, mehd: Option<u64>) -> Result<(), O::E> {
    let next_id = specs.iter().map(|s| s.id).max().unwrap_or(0) + 1;
    let at = open(o, b"moov")?;
    o.put(&moov::mvhd(movie_ts, movie_dur, next_id))?;
    let empty = Table::new();
    for s in specs {
        moov::trak(o, s, &empty, opts, x, movie_ts, 0, false)?;
    }
    let mv = open(o, b"mvex")?;
    if let Some(d) = mehd {
        o.put(&fbx(b"mehd", 0, 0, &(d as u32).to_be_bytes()))?;
    }
    for s in specs {
        let h = open_full(o, b"trex", 0, 0)?;
        u32s(o, &[s.id, 1, 0, 0])?;
        u32s(o, &[NON_SYNC])?; // default: depends on others, non-sync
        close(o, h)?;
    }
    close(o, mv)?;
    o.put(&moov::udta_chpl(&x.chapters))?; // STRIACHAPTERSMP4 (SR9076): the chapters, none when empty
    close(o, at)
}

/// `mfra` (§8.8.9): a `tfra` (version 1) per (track id, `sizes`, entries (time, moof offset, traf / trun / sample
/// numbers)), then the `mfro` giving the `mfra`'s size. `sizes` is the tfra's length_size word (0: one byte each).
pub(crate) fn mfra<O: Out, I: Iterator<Item = (u64, u64, u32)>>(o: &mut O, tracks: impl Iterator<Item = (u32, u32, usize, I)>) -> Result<(), O::E> {
    let at = open(o, b"mfra")?;
    for (id, sizes, n, entries) in tracks {
        let h = open_full(o, b"tfra", 1, 0)?;
        u32s(o, &[id, sizes, n as u32])?;
        let (lt, lr, ls) = (((sizes >> 4) & 3) as usize + 1, ((sizes >> 2) & 3) as usize + 1, (sizes & 3) as usize + 1);
        for (time, off, sample) in entries {
            o.put(&time.to_be_bytes())?;
            o.put(&off.to_be_bytes())?;
            o.put(&1u32.to_be_bytes()[4 - lt..])?;
            o.put(&1u32.to_be_bytes()[4 - lr..])?;
            o.put(&sample.to_be_bytes()[4 - ls..])?;
        }
        close(o, h)?;
    }
    let size = (o.at() - at) as u32 + 16;
    o.put(&fbx(b"mfro", 0, 0, &size.to_be_bytes()))?;
    close(o, at)
}

/// DEMUXSEEK (SR200): a `sidx` (§8.16.3, version 1) over every fragment, the first track as the reference stream: one
/// type-0 reference per moof+mdat, its duration the track's durations in that fragment, starts_with_SAP when its first
/// sample is a sync sample, `first_offset` 0 (the fragments follow the box). The one-shot's only (a streamed writer
/// cannot put it before the fragments it indexes without a write below the end).
pub(crate) fn sidx_box(t: &MediaTrack, per: usize, frag_at: &[usize], frags_len: usize) -> Vec<u8> {
    let mut b = Vec::new();
    b.u32b(t.spec.id);
    b.u32b(t.spec.timescale);
    b.u64b(t.samples.iter().map(|s| s.pts).min().unwrap_or(0).max(0) as u64);
    b.u64b(0);
    b.u16b(0);
    b.u16b(frag_at.len() as u16);
    for (f, &at) in frag_at.iter().enumerate() {
        let end = frag_at.get(f + 1).copied().unwrap_or(frags_len);
        let dur: u64 = t.samples.iter().skip(f * per).take(per).map(|s| s.duration as u64).sum();
        b.u32b((end - at) as u32 & 0x7FFF_FFFF);
        b.u32b(dur as u32);
        let sap = t.samples.get(f * per).is_some_and(|s| s.keyframe);
        b.u32b(if sap { 0x9000_0000 } else { 0 }); // starts_with_SAP + SAP_type 1 when the fragment opens on a sync sample
    }
    fbx(b"sidx", 1, 0, &b)
}

/// The one-shot's fragmented file (`Mp4Options::fragment` samples of each track per fragment): `ftyp`, the moov (`mehd`
/// = the movie's duration), each moof + mdat, then the `sidx` after the moov and the `mfra` at the end when `x` asks.
pub(crate) fn one_shot(tracks: &[MediaTrack], opts: &Mp4Options, x: &Mp4Extras, movie_ts: u32, ftyp: Vec<u8>) -> Vec<u8> {
    let movie_dur = tracks.iter().map(|t| super::track_duration(t) * movie_ts as u64 / t.spec.timescale.max(1) as u64).max().unwrap_or(0);
    let specs: Vec<&TrackSpec> = tracks.iter().map(|t| &t.spec).collect();
    let mut head = ftyp;
    moov::ok(init_moov(&mut head, &specs, opts, x, movie_ts, 0, Some(movie_dur)));
    let mut out: Vec<u8> = Vec::new(); // the fragments, offsets relative to their first byte
    let mut frag_at: Vec<usize> = Vec::new();
    let dep = |t: &MediaTrack, i: usize| -> u32 { x.sdtp.iter().find(|e| e.0 == t.spec.id).and_then(|(_, b)| b.get(i)).map_or(0, |&d| (d as u32) << 20) };
    let per = opts.fragment;
    let nfrag = tracks.iter().map(|t| t.samples.len().div_ceil(per)).max().unwrap_or(0);
    for f in 0..nfrag {
        let mut entries: Vec<(u32, u64, Vec<Entry>)> = Vec::new();
        let mut data = Vec::new();
        for t in tracks {
            let chunk = &t.samples[(f * per).min(t.samples.len())..((f + 1) * per).min(t.samples.len())];
            if chunk.is_empty() {
                continue;
            }
            let e = chunk
                .iter()
                .enumerate()
                .map(|(k, s)| {
                    let sync = if s.keyframe { SYNC } else { NON_SYNC };
                    data.extend_from_slice(&s.data);
                    Entry { duration: s.duration, size: s.data.len() as u32, flags: if x.sdtp.is_empty() { sync } else { (sync & !0x0FF0_0000) | dep(t, f * per + k) }, cto: (s.pts - s.dts) as i32 }
                })
                .collect();
            entries.push((t.spec.id, chunk[0].dts as u64, e));
        }
        let trafs: Vec<Traf<'_>> = entries.iter().map(|(id, dts, e)| Traf { track_id: *id, dts: *dts, entries: e }).collect();
        frag_at.push(out.len());
        moov::ok(moof(&mut out, f as u32 + 1, &trafs, Fields::All));
        out.extend_from_slice(&bx(b"mdat", &data));
    }
    let sidx = if x.sidx && !tracks.is_empty() { sidx_box(&tracks[0], per, &frag_at, out.len()) } else { Vec::new() };
    let base = head.len() + sidx.len();
    let mut file = super::cat(&[&head, &sidx, &out]);
    if x.mfra {
        // One entry per fragment that holds a sync sample: its time, the moof's position, one-byte traf / trun / sample
        // numbers (traf 1 and trun 1 as written before).
        let rows: Vec<(u32, Vec<(u64, u64, u32)>)> = tracks
            .iter()
            .map(|t| {
                let e = frag_at
                    .iter()
                    .enumerate()
                    .filter_map(|(f, &at)| {
                        t.samples.iter().skip(f * per).take(per).enumerate().find(|(_, s)| s.keyframe).map(|(k, s)| (s.pts.max(0) as u64, (base + at) as u64, (k as u8 + 1) as u32))
                    })
                    .collect();
                (t.spec.id, e)
            })
            .collect();
        moov::ok(mfra(&mut file, rows.iter().map(|(id, e)| (*id, 0u32, e.len(), e.iter().copied()))));
    }
    file
}
