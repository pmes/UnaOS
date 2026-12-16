// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! STREAM-FMP4 (LEDGER SR1404): a fragmented MP4 written as it is made, through SR1403's ONE fragment emitter
//! ([`super::frag`]).
//! - [`Fmp4Stream::begin`] writes the `ftyp`.
//! - [`Fmp4Stream::push`] HOLDS the current fragment's units and its `trun` entries. When the fragment is cut it writes
//!   the fragment WHOLE at the end of the file: the `moov` first, at the first cut; then the fragment's `moof`, its
//!   `mdat` header and its units.
//! - [`Fmp4Stream::finish`] writes the last fragment and the `mfra`.
//!
//! **Append-only.** Every write is at the file's end. Each box is measured before it is written (`Measure`, then
//! `Exact`), so no size is written back. The mvhd / tkhd / mdhd durations are 0 and there is no `mehd`: the length is
//! not known when the moov goes out, and the reader takes it from the fragments. A sink may therefore refuse any write
//! below its end.
//!
//! **THE RULE ([`FragRule`]).** The clock track is the first video track, or the first track when there is none. A
//! fragment is cut before a clock sample that is a keyframe once the held clock samples span `target_ns` (1 s). It is
//! cut before any clock sample once they span `cap_ns` (10 s) or the held units reach `cap_bytes` (16 MiB): such a
//! fragment opens on a non-sync sample, and its flags say so.
//!
//! **What is held:** one fragment's units and entries (Vecs reused across fragments), and, with `mfra`, 16 B per
//! fragment for its index (time, moof offset, sample number).
//!
//! **Tracks and extras:** they are declared, and [`Fmp4Stream::extras`] set, before the first fragment is cut. After
//! that the moov is out, and a late track, respec or extras change is refused by name.

use super::frag::{self, Entry, Fields, Traf, NON_SYNC, SYNC};
use super::moov::{self, Out, SinkOut};
use super::table::{Blocks, RUN_BLOCK};
use super::{Mp4Extras, Mp4Options, SampleSpec, Sink, TrackSpec};
use crate::TrackKind;
use alloc::string::String;
use alloc::vec::Vec;

/// When [`Fmp4Stream`] cuts a fragment, and whether it writes the `mfra` (the module's rule).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FragRule {
    /// Cut at a clock keyframe once the fragment spans this much (ns).
    pub target_ns: u64,
    /// Cut at the next clock sample once the fragment spans this much (ns), keyframe or not.
    pub cap_ns: u64,
    /// ... or once its held units reach this many bytes.
    pub cap_bytes: u64,
    /// An `mfra` at the end: a `tfra` for the clock track, one entry per fragment that holds a sync sample.
    pub mfra: bool,
}

impl Default for FragRule {
    fn default() -> Self {
        FragRule { target_ns: 1_000_000_000, cap_ns: 10_000_000_000, cap_bytes: 16 << 20, mfra: true }
    }
}

/// Pass 1: each box's (offset from the start, size), from the size writes a pass makes; nothing kept.
struct Measure {
    at: u64,
    sizes: Vec<(u64, u32)>,
}

impl Out for Measure {
    type E = core::convert::Infallible;
    fn put(&mut self, b: &[u8]) -> Result<(), Self::E> {
        self.at += b.len() as u64;
        Ok(())
    }
    fn at(&self) -> u64 {
        self.at
    }
    fn patch(&mut self, at: u64, b: [u8; 4]) -> Result<(), Self::E> {
        self.sizes.push((at, u32::from_be_bytes(b)));
        Ok(())
    }
}

/// Pass 2: the same bytes, each box's size put in its header as the header goes out (no write back).
struct Exact<'a, O: Out> {
    out: &'a mut O,
    base: u64,
    sizes: Vec<(u64, u32)>,
    next: usize,
}

impl<'a, O: Out> Exact<'a, O> {
    fn new(out: &'a mut O, mut m: Measure) -> Self {
        m.sizes.sort_unstable();
        let base = out.at();
        Exact { out, base, sizes: m.sizes, next: 0 }
    }
}

impl<O: Out> Out for Exact<'_, O> {
    type E = O::E;
    fn put(&mut self, b: &[u8]) -> Result<(), Self::E> {
        let rel = self.out.at() - self.base;
        match self.sizes.get(self.next) {
            Some(&(at, n)) if at == rel && b.len() == 8 => {
                self.next += 1;
                let mut h = [0u8; 8];
                h.copy_from_slice(b);
                h[..4].copy_from_slice(&n.to_be_bytes());
                self.out.put(&h)
            }
            _ => self.out.put(b),
        }
    }
    fn at(&self) -> u64 {
        self.out.at()
    }
    fn patch(&mut self, _: u64, _: [u8; 4]) -> Result<(), Self::E> {
        Ok(())
    }
}

/// One held track.
struct Held {
    spec: TrackSpec,
    entries: Vec<Entry>,
    units: Vec<Vec<u8>>,
    dts: Option<i64>,
    ticks: u64,
    /// `mfra` rows of the clock track: (time, moof offset | sample number << 48).
    rows: Blocks<(u64, u64), RUN_BLOCK>,
}

/// STREAM-FMP4 (SR1404): the streamed fragmented MP4 (the module).
pub struct Fmp4Stream<S: Sink> {
    sink: S,
    end: u64,
    video_bytes: u64,
    rule: FragRule,
    x: Mp4Extras,
    tracks: Vec<Held>,
    moov: bool,
    seq: u32,
    held_bytes: u64,
    fragments: u64,
    /// The clock track's ticks in the fragments written.
    written: u64,
}

impl<S: Sink> Fmp4Stream<S> {
    /// Start the file at offset 0 of `sink`: the `ftyp` the one-shot writes.
    pub fn begin(mut sink: S, rule: FragRule) -> Result<Self, S::Error> {
        let one = super::mp4(&[], &Mp4Options::default());
        let n = u32::from_be_bytes([one[0], one[1], one[2], one[3]]) as usize;
        sink.write_at(0, &one[..n])?;
        Ok(Fmp4Stream { sink, end: n as u64, video_bytes: 0, rule, x: Mp4Extras::default(), tracks: Vec::new(), moov: false, seq: 0, held_bytes: 0, fragments: 0, written: 0 })
    }

    fn late(&self, what: &str) -> Result<(), String> {
        if self.moov { Err(alloc::format!("fragmented: {} after the first fragment (the moov is written)", what)) } else { Ok(()) }
    }

    /// Add a track (before the first fragment); its index for [`Fmp4Stream::push`].
    pub fn track(&mut self, spec: TrackSpec) -> Result<usize, String> {
        self.late(&alloc::format!("track {} declared", spec.id))?;
        self.tracks.push(Held { spec, entries: Vec::new(), units: Vec::new(), dts: None, ticks: 0, rows: Blocks::new() });
        Ok(self.tracks.len() - 1)
    }

    /// Restate track `track`'s sample entry (before the first fragment).
    pub fn respec(&mut self, track: usize, spec: TrackSpec) -> Result<(), String> {
        self.late(&alloc::format!("track {} restated", spec.id))?;
        self.tracks[track].spec = spec;
        Ok(())
    }

    /// What the moov carries beyond the tracks ([`Mp4Extras`]: edit lists, colour, btrt, chapters), before the first
    /// fragment. `sidx` and `sdtp` are refused (a streamed `sidx` would precede what it indexes; no sample's `sdtp` is
    /// known when the moov goes out); `mfra` is the rule's.
    pub fn extras(&mut self, x: &Mp4Extras) -> Result<(), String> {
        self.late("the extras set")?;
        if x.sidx || !x.sdtp.is_empty() {
            return Err(String::from("fragmented: no sidx and no sdtp on the streamed road"));
        }
        self.x = x.clone();
        Ok(())
    }

    /// The extras the moov carries.
    pub fn extras_set(&self) -> &Mp4Extras {
        &self.x
    }

    fn clock(&self) -> usize {
        self.tracks.iter().position(|t| t.spec.kind == TrackKind::Video).unwrap_or(0)
    }

    /// Hold sample `s` of track `track`, first cutting the fragment when the rule says so.
    pub fn push(&mut self, track: usize, s: SampleSpec) -> Result<(), S::Error> {
        let c = self.clock();
        if track == c && !self.tracks[c].entries.is_empty() {
            let t = &self.tracks[c];
            let ns = (t.ticks as u128 * 1_000_000_000 / t.spec.timescale.max(1) as u128) as u64;
            if (s.keyframe && ns >= self.rule.target_ns) || ns >= self.rule.cap_ns || self.held_bytes >= self.rule.cap_bytes {
                self.cut()?;
            }
        }
        let t = &mut self.tracks[track];
        let n = s.data.len() as u64;
        t.entries.push(Entry { duration: s.duration, size: n as u32, flags: if s.keyframe { SYNC } else { NON_SYNC }, cto: (s.pts - s.dts) as i32 });
        t.dts.get_or_insert(s.dts);
        t.ticks += s.duration as u64;
        t.units.push(s.data);
        if t.spec.kind == TrackKind::Video {
            self.video_bytes += n;
        }
        self.held_bytes += n;
        Ok(())
    }

    fn write_moov(&mut self) -> Result<(), S::Error> {
        let specs: Vec<&TrackSpec> = self.tracks.iter().map(|t| &t.spec).collect();
        let (o, x) = (Mp4Options::default(), &self.x);
        let mut m = Measure { at: 0, sizes: Vec::new() };
        moov::ok(frag::init_moov(&mut m, &specs, &o, x, 1000, 0, None));
        let mut out = SinkOut::new(&mut self.sink, self.end);
        frag::init_moov(&mut Exact::new(&mut out, m), &specs, &o, x, 1000, 0, None)?;
        out.flush()?;
        self.end = Out::at(&out);
        self.moov = true;
        Ok(())
    }

    /// Write the held fragment whole (the moov first, once), then hold nothing.
    fn cut(&mut self) -> Result<(), S::Error> {
        if self.tracks.iter().all(|t| t.entries.is_empty()) {
            return Ok(());
        }
        if !self.moov {
            self.write_moov()?;
        }
        self.seq += 1;
        let at = self.end;
        let trafs: Vec<Traf<'_>> =
            self.tracks.iter().filter(|t| !t.entries.is_empty()).map(|t| Traf { track_id: t.spec.id, dts: t.dts.unwrap_or(0) as u64, entries: &t.entries }).collect();
        let mut m = Measure { at: 0, sizes: Vec::new() };
        moov::ok(frag::moof(&mut m, self.seq, &trafs, Fields::Varying));
        let mut out = SinkOut::new(&mut self.sink, at);
        frag::moof(&mut Exact::new(&mut out, m), self.seq, &trafs, Fields::Varying)?;
        let data: u64 = self.held_bytes;
        out.put(&((data + 8) as u32).to_be_bytes())?;
        out.put(b"mdat")?;
        for t in &self.tracks {
            for u in &t.units {
                out.put(u)?;
            }
        }
        out.flush()?;
        self.end = Out::at(&out);
        drop(trafs);
        let c = self.clock();
        self.written += self.tracks[c].ticks;
        if self.rule.mfra {
            // The fragment's first sync sample of the clock track: its pts and its 1-based number.
            let t = &mut self.tracks[c];
            let mut dts = t.dts.unwrap_or(0);
            for (k, e) in t.entries.iter().enumerate() {
                if e.flags == SYNC {
                    t.rows.push(((dts + e.cto as i64).max(0) as u64, at | ((k as u64 + 1) << 48)));
                    break;
                }
                dts += e.duration as i64;
            }
        }
        for t in &mut self.tracks {
            t.entries.clear();
            t.units.clear();
            t.dts = None;
            t.ticks = 0;
        }
        self.held_bytes = 0;
        self.fragments += 1;
        Ok(())
    }

    /// The bytes written so far (the held fragment not counted).
    pub fn len(&self) -> u64 {
        self.end
    }

    /// The video tracks' sample bytes pushed so far.
    pub fn video_bytes(&self) -> u64 {
        self.video_bytes
    }

    /// The fragments written whole so far: from the first one the file is whole, up to its last.
    pub fn fragments(&self) -> u64 {
        self.fragments
    }

    /// The time the written fragments hold (ns, the clock track's): what a file cut now plays.
    pub fn written_ns(&self) -> u64 {
        self.tracks.get(self.clock()).map_or(0, |t| (self.written as u128 * 1_000_000_000 / t.spec.timescale.max(1) as u128) as u64)
    }

    /// Write the held fragment, the moov when no fragment was ever cut, then the `mfra` (the rule's); the sink and the
    /// file's length.
    pub fn finish(mut self) -> Result<(S, u64), S::Error> {
        self.cut()?;
        if !self.moov {
            self.write_moov()?;
        }
        if self.rule.mfra && !self.tracks.is_empty() {
            let c = self.clock();
            let t = &self.tracks[c];
            let rows = || core::iter::once((t.spec.id, 0x3u32, t.rows.len(), t.rows.iter().map(|(time, p)| (time, p & ((1 << 48) - 1), (p >> 48) as u32))));
            let mut m = Measure { at: 0, sizes: Vec::new() };
            moov::ok(frag::mfra(&mut m, rows()));
            let mut out = SinkOut::new(&mut self.sink, self.end);
            frag::mfra(&mut Exact::new(&mut out, m), rows())?;
            out.flush()?;
            self.end = Out::at(&out);
        }
        Ok((self.sink, self.end))
    }
}
