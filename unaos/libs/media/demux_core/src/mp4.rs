// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! ISOBMFF / MP4 demuxing (ISO/IEC 14496-12), progressive and fragmented.
//!
//! Section map: box header §4.2 (32-bit size, `size == 1` → 64-bit largesize, `size == 0` → to the
//! end of the enclosing container, `uuid` extended type); `mvhd` §8.2.2; `tkhd` §8.3.2; `elst`
//! §8.6.6; `mdhd` §8.4.2; `hdlr` §8.4.3; `stsd` §8.5.2 with VisualSampleEntry/AudioSampleEntry
//! §12.1.3/§12.2.3; `stts` §8.6.1.2; `ctts` §8.6.1.3; `stss` §8.6.2; `stsz`/`stz2` §8.7.3;
//! `stsc` §8.7.4; `stco`/`co64` §8.7.5; `mehd` §8.8.2; `trex` §8.8.3; `tfhd` §8.8.7; `trun`
//! §8.8.8; `tfdt` §8.8.12; sample flags §8.8.3.1.
//!
//! Timing: `dts` accumulates `stts` deltas (or a fragment's `tfdt` + `trun` durations); `pts =
//! dts + ctts − shift`, where `shift` comes from the edit list: the first non-empty edit's
//! `media_time` is subtracted and any leading empty edits (`media_time == −1`) add their
//! duration, converted from the movie timescale to the media timescale. Only that common
//! "one optional empty edit + one media edit" shape shifts the pts; DEMUXSEEK (SR200) keeps EVERY
//! entry, dwells (rate 0) and rates included, as the track's [`crate::EditSegment`] list.
//!
//! DEMUXSEEK (SR200): `sdtp` §8.6.4 and the sample_flags dependency bits (§8.8.3.1) reach
//! [`crate::Sample::depends`]; `sidx` §8.16.3 and `mfra` / `tfra` / `mfro` §8.8.9-8.8.11 are the index
//! [`parse_index`] opens a fragmented file by.

use alloc::string::String;
use alloc::vec::Vec;

use crate::at::Fetch;
use crate::runs::RunList;
use crate::read::Reader;
use crate::{Codec, Edit, EditSegment, Error, Format, IndexPoint, IndexedOpen, Parsed, Sample, Room, SpanReader, Timebase, Track, TrackKind};

/// One box: its type and where its payload lies in the file.
#[derive(Debug, Clone, Copy)]
pub struct BoxHeader {
    pub kind: [u8; 4],
    pub start: usize,
    pub body: usize,
    pub end: usize,
}

/// Iterate the boxes laid end to end in `data[from..to]`.
pub fn boxes(data: &[u8], from: usize, to: usize) -> Result<Vec<BoxHeader>, Error> {
    let mut out = Vec::new();
    each(data, from, to, |b| crate::put(&mut out, b))?;
    Ok(out)
}

/// DEMUXSIZE (SR10602): [`boxes`]' walk with no list held: `see` is given each box in turn.
pub(crate) fn each(data: &[u8], from: usize, to: usize, mut see: impl FnMut(BoxHeader) -> Result<(), Error>) -> Result<(), Error> {
    let mut p = from;
    while p < to {
        if to - p < 8 {
            // Trailing padding shorter than a header is tolerated at top level only.
            break;
        }
        let b = box_at(data, p, to)?;
        p = b.end;
        see(b)?;
    }
    Ok(())
}

/// DEMUXSIZE (SR10602): the first `kind` among `b`'s children, `None` too when they do not all parse.
pub(crate) fn first(data: &[u8], b: &BoxHeader, kind: &[u8; 4]) -> Option<BoxHeader> {
    let mut found = None;
    each(data, b.body, b.end, |x| {
        if found.is_none() && &x.kind == kind {
            found = Some(x);
        }
        Ok(())
    })
    .ok()?;
    found
}

/// The one box whose header starts at `p` inside `data[..to]`.
fn box_at(data: &[u8], p: usize, to: usize) -> Result<BoxHeader, Error> {
    box_head(&data[p..to.min(p.saturating_add(32))], p, to)
}

/// DEMUX-READ-SPANS (SR1423): THE box-header decoder, for a region walk ([`box_at`]) and a file walk ([`head_at`]):
/// `b` holds the bytes from `p` (what the header needs, at most 32), `to` is the parent's end.
pub(crate) fn box_head(b: &[u8], p: usize, to: usize) -> Result<BoxHeader, Error> {
    let mut r = Reader::new(b);
    let size32 = r.u32()?;
    let kind = r.fourcc()?;
    let (size, mut hdr) = match size32 {
        0 => ((to - p) as u64, 8usize),
        1 => (r.u64()?, 16usize),
        n => (n as u64, 8usize),
    };
    if &kind == b"uuid" {
        r.skip(16)?;
        hdr += 16;
    }
    if size < hdr as u64 || size > (to - p) as u64 {
        return Err(Error::Invalid("box size outside its parent"));
    }
    Ok(BoxHeader { kind, start: p, body: p + hdr, end: p + size as usize })
}

pub(crate) fn child<'a>(list: &'a [BoxHeader], kind: &[u8; 4]) -> Option<&'a BoxHeader> {
    list.iter().find(|b| &b.kind == kind)
}

pub(crate) fn children(data: &[u8], b: &BoxHeader) -> Result<Vec<BoxHeader>, Error> {
    boxes(data, b.body, b.end)
}

pub(crate) fn body<'a>(data: &'a [u8], b: &BoxHeader) -> Reader<'a> {
    Reader::new(&data[b.body..b.end])
}

/// Full box: version byte + 24-bit flags.
pub(crate) fn full(r: &mut Reader) -> Result<(u8, u32), Error> {
    let v = r.u8()?;
    let f = r.u24()?;
    Ok((v, f))
}

#[derive(Default, Clone, Copy)]
pub(crate) struct Trex {
    pub(crate) track_id: u32,
    sdi: u32,
    pub(crate) duration: u32,
    pub(crate) size: u32,
    pub(crate) flags: u32,
}

struct TrakState {
    track: Track,
    /// pts shift in media timescale (subtracted).
    shift: i64,
    samples: Vec<Sample>,
    /// DEMUXSIZE (SR10602): `Some`: the samples are held as runs here, and `samples` stays empty.
    runs: Option<RunList>,
    /// Next decode time for a fragment with no `tfdt`.
    next_dts: i64,
    /// DEMUXSEEK (SR200): every `elst` entry.
    edits: Vec<EditSegment>,
}

pub(crate) const NON_SYNC: u32 = 0x0001_0000;

/// MP4ONE (rmbp B464): the top level of a file cut short — the last box clamped to the end of the data.
fn boxes_partial(f: &mut Fetch) -> Result<Vec<BoxHeader>, Error> {
    boxes_partial_to(f, None)
}

/// [`boxes_partial`], stopping after the first box of kind `stop` (CHAPTERS-AT-SCAN SR1546: the chapters' walk to the `moov`).
fn boxes_partial_to(f: &mut Fetch, stop: Option<&[u8; 4]>) -> Result<Vec<BoxHeader>, Error> {
    let mut out = Vec::new();
    let mut p = 0usize;
    while let Some(b) = head_partial(f, p)? {
        crate::put(&mut out, b)?;
        if stop == Some(&b.kind) {
            break;
        }
        p = b.end;
    }
    Ok(out)
}

/// The box at `p` of the top level of a file cut short, its end clamped to the file's; `None`: no more boxes.
fn head_partial(f: &mut Fetch, p: usize) -> Result<Option<BoxHeader>, Error> {
    let len = f.len();
    if len - p < 8 {
        return Ok(None);
    }
    let mut r = Reader::new(f.get(p, (len - p).min(32))?); // DEMUX-READ-SPANS (SR1423): the header through the window
    let (Ok(size32), Ok(kind)) = (r.u32(), r.fourcc()) else { return Ok(None) };
    let (size, hdr) = match size32 {
        0 => ((len - p) as u64, 8usize),
        1 => match r.u64() {
            Ok(s) => (s, 16usize),
            Err(_) => return Ok(None),
        },
        n => (n as u64, 8usize),
    };
    let hdr = if &kind == b"uuid" { hdr + 16 } else { hdr };
    if size < hdr as u64 || hdr > len - p {
        return Ok(None);
    }
    Ok(Some(BoxHeader { kind, start: p, body: p + hdr, end: p + (size.min((len - p) as u64) as usize) }))
}

/// DEMUXSIZE (SR10602): what an open keeps of the top level: the `moov`, and where the `moof`s are. A live recording has hundreds of
/// boxes a second: they are walked again, never listed.
#[derive(Default)]
struct Top {
    moov: Option<BoxHeader>,
    /// The file offsets of the first `moof` and the last.
    moofs: Option<(usize, usize)>,
    /// Where the file stops being whole.
    whole: usize,
    /// The boxes are read as [`head_partial`] reads them.
    partial: bool,
}

impl Top {
    fn see(&mut self, b: &BoxHeader) {
        match &b.kind {
            b"moov" if self.moov.is_none() => self.moov = Some(*b),
            b"moof" => self.moofs = Some((self.moofs.map_or(b.start, |m| m.0), b.start)),
            _ => {}
        }
    }
    fn partial(f: &mut Fetch) -> Result<Top, Error> {
        let mut t = Top { whole: f.len(), partial: true, ..Default::default() };
        let mut p = 0;
        while let Some(b) = head_partial(f, p)? {
            t.see(&b);
            p = b.end;
        }
        Ok(t)
    }
    /// The first `moof` at or after `p`, and whether it is the last.
    fn moof(&self, f: &mut Fetch, p: usize) -> Result<Option<(BoxHeader, bool)>, Error> {
        let Some((first, last)) = self.moofs else { return Ok(None) };
        let mut p = p.max(first);
        while p <= last {
            let b = if self.partial { head_partial(f, p)?.ok_or(Error::Truncated)? } else { head_at(f, p, f.len())? };
            if &b.kind == b"moof" {
                return Ok(Some((b, b.start == last)));
            }
            p = b.end;
        }
        Ok(None)
    }
}

/// DEMUX-TORN-MOOF (SR1405): the top level and where the file stops being whole. After the `moov`, a fragment's box that
/// runs past the end (`moof`, `mdat`, `mfra`, `sidx`, `free`, `skip`), a header cut short, or zeros from a box boundary to the end
/// are the tear of a file cut while it was written: the boxes before it, and its offset. A `moov` cut short and a
/// zero-filled hole with bytes after it are refused by name; any other box past the end is refused as before.
fn top_whole(f: &mut Fetch) -> Result<Top, Error> {
    let (len, mut out, mut p) = (f.len(), Top::default(), 0usize);
    while p < len {
        if f.get(p, (len - p).min(8))?.iter().all(|&x| x == 0) {
            if f.all_zero(p)? {
                break;
            }
            return Err(Error::Invalid("a zero-filled hole inside the file"));
        }
        if len - p < 8 {
            break; // trailing bytes shorter than a header, tolerated at the top level as before
        }
        match head_at(f, p, len) {
            Ok(b) => {
                p = b.end;
                out.see(&b);
            }
            Err(e @ Error::Read(_)) => return Err(e), // DEMUX-READ-SPANS (SR1423): a fault is never a tear
            Err(e) => {
                let kind: [u8; 4] = f.get(p + 4, 4)?.try_into().map_err(|_| Error::Truncated)?;
                let kind = &kind[..];
                if kind == b"moov" {
                    return Err(Error::Invalid("the moov is cut short"));
                }
                if out.moov.is_some() && [b"moof", b"mdat", b"mfra", b"sidx", b"free", b"skip"].iter().any(|k| kind == &k[..]) {
                    break;
                }
                return Err(e);
            }
        }
    }
    out.whole = p;
    Ok(out)
}

/// What `moov` says: the movie timescale and duration, `trex` defaults, `mehd`, and every `trak` with its progressive table.
struct Moov {
    movie_ts: u32,
    movie_dur: u64,
    trex: Vec<Trex>,
    fragment_dur: Option<u64>,
    traks: Vec<TrakState>,
}

/// DEMUX-READ-TABLE (SR1476): `paged` (the open's source and page cap, [`crate::OpenOptions::paged_table`]) reads a
/// progressive file's tables where they lie ([`crate::table_at`]); a file with fragments opens whole as before.
pub(crate) fn parse(f: &mut Fetch, partial: bool, paged: Option<&dyn crate::ReadAt>) -> Result<(Parsed, Option<Vec<crate::table_at::TableAt>>), Error> {
    let top = match top_whole(f) {
        Ok(t) => t,
        Err(e @ Error::Read(_)) => return Err(e),
        Err(e @ Error::Invalid("the moov is cut short" | "a zero-filled hole inside the file")) => return Err(e),
        Err(_) if partial => Top::partial(f)?,
        Err(e) => return Err(e),
    };
    let moov = top.moov.ok_or(Error::Invalid("no moov box"))?;
    if let Some(src) = paged.filter(|_| top.moofs.is_none()) {
        return parse_paged(f, &moov, src); // DEMUX-READ-TABLE (SR1476)
    }
    if paged.is_some() {
        // DEMUXSIZE (SR10602): a short film's samples are made at once, a long one's a fragment at a time
        match parse_whole(f, partial, &top, &moov, false, true) {
            Err(e) if crate::spills(&e) => if let Some(r) = parse_frags(f, &top, &moov)? { return Ok(r) },
            r => return r,
        }
    }
    match parse_whole(f, partial, &top, &moov, false, false) {
        // DEMUXSIZE (SR10602): fragments that state more samples than are expanded: read again, held as runs
        Err(e) if crate::spills(&e) && top.moofs.is_some() => parse_whole(f, partial, &top, &moov, true, false),
        r => r,
    }
}

/// The whole file's tracks and samples: expanded, or (`runs`) as tables of runs.
fn parse_whole(f: &mut Fetch, partial: bool, top: &Top, moov: &BoxHeader, runs: bool, every: bool) -> Result<(Parsed, Option<Vec<crate::table_at::TableAt>>), Error> {
    let mv = f.region(moov.start, moov.end - moov.start, "moov")?; // DEMUX-READ-SPANS (SR1423): the moov, one region
    let moov_rel = rel(moov);
    let mut room = Room::new(f, partial); // DEMUXSIZE (SR10602): one room over every track and fragment
    room.every = every;
    let Moov { movie_ts, movie_dur, trex, fragment_dur, mut traks } = parse_moov(&mv, &moov_rel, &mut room)?;
    if runs {
        for t in traks.iter_mut() {
            t.held_as_runs()?;
        }
    }

    // Fragments, in file order. DEMUX-TORN-MOOF (SR1405): the LAST one is dropped whole when its samples run past the
    // whole file (the tear cut its mdat, or came right after its moof); an earlier one past the end refuses as before.
    let whole = top.whole;
    let mut before: Vec<(usize, u64)> = Vec::new();
    let mut p = 0;
    while let Some((m, last)) = top.moof(f, p)? {
        p = m.end;
        if every && m.end - m.start > MOOF_WHOLE {
            return Err(crate::SPILL);
        }
        if last {
            before = traks.iter().map(|t| t.runs.as_ref().map_or((t.samples.len(), 0), |l| l.mark())).collect();
        }
        let mf = f.region(m.start, m.end - m.start, "moof")?;
        parse_moof(&mf, &rel(&m), &mut traks, &trex, m.start, &mut room)?;
    }
    let torn = |t: &TrakState, m: (usize, u64)| match &t.runs {
        Some(l) => l.past(m, whole as u64),
        None => t.samples[m.0..].iter().any(|s| s.offset.saturating_add(s.size as u64) > whole as u64),
    };
    if traks.iter().zip(&before).any(|(t, &m)| torn(t, m)) {
        for (t, &m) in traks.iter_mut().zip(&before) {
            match t.runs.as_mut() {
                Some(l) => l.back(m),
                None => t.samples.truncate(m.0),
            }
        }
    }

    let declared = declared_ns(movie_ts, movie_dur, fragment_dur);
    apply_smpb(&mv, &moov_rel, &mut traks, None);

    let mut tracks = Vec::new();
    let mut samples = Vec::new();
    let mut edits = Vec::new();
    let tables = if runs { Some(run_tables(&mut traks, f.len(), partial)?) } else { None };
    for (i, mut t) in traks.into_iter().enumerate() {
        for s in &mut t.samples {
            s.track_index = i;
        }
        tracks.push(t.track);
        samples.push(t.samples);
        edits.push(t.edits);
    }
    Ok((Parsed { format: Format::Mp4, tracks, samples, declared_duration_ns: declared, edits }, tables))
}

/// DEMUXSIZE (SR10602): a longer `moof` than this is never read whole over a source: the film is read by block.
const MOOF_WHOLE: usize = 1 << 20;

/// DEMUXSIZE (SR10602): a fragmented file's tracks by block ([`crate::frags`]): every `moof` read once through the window, none kept.
/// `None`: the `moov` has samples of its own beside the fragments.
fn parse_frags(f: &mut Fetch, top: &Top, moov: &BoxHeader) -> Result<Option<(Parsed, Option<Vec<crate::table_at::TableAt>>)>, Error> {
    let mv = f.region(moov.start, moov.end - moov.start, "moov")?;
    let moov_rel = rel(moov);
    let mut room = Room::new(f, false);
    let Moov { movie_ts, movie_dur, trex, fragment_dur, mut traks } = parse_moov(&mv, &moov_rel, &mut room)?;
    if traks.iter().any(|t| !t.samples.is_empty()) {
        return Ok(None);
    }
    let opts = crate::OpenOptions { head_max: f.head_max(), run_max: f.run_max(), ..Default::default() };
    let sp = alloc::sync::Arc::new(Spans { trex, tracks: traks.iter().map(|t| (t.track.bare(), t.shift)).collect() });
    let mut frags: Vec<crate::frags::Frags> = (0..traks.len()).map(|i| crate::frags::Frags::new(i, sp.clone(), opts)).collect();
    let mut w = crate::moof_at::Walk { only: None, sums: false, next: alloc::vec![0; traks.len()], room };
    let past = |r: &crate::moof_at::Row| r.n.checked_mul(r.s.size as u64).and_then(|b| b.checked_add(r.s.offset)).is_none_or(|e| e > top.whole as u64);
    let (mut p, mut no) = (0, 0);
    while let Some((m, last)) = top.moof(f, p)? {
        if last && !crate::moof_at::rows(f, &m, &sp, &mut w.clone(), None, &mut |_, r| Ok(!past(&r)))? {
            break; // DEMUX-TORN-MOOF (SR1405): the last one is dropped whole
        }
        crate::moof_at::rows(f, &m, &sp, &mut w, None, &mut |ti, r| {
            if past(&r) {
                return Err(Error::Truncated);
            }
            frags[ti].take(&r, &m, no).map(|()| true)
        })?;
        (p, no) = (m.end, no + 1);
    }
    frags.iter_mut().for_each(|l| l.taken());
    let declared = declared_ns(movie_ts, movie_dur, fragment_dur);
    apply_smpb(&mv, &moov_rel, &mut traks, None);
    let samples = alloc::vec![Vec::new(); traks.len()];
    let (tracks, edits) = traks.into_iter().map(|t| (t.track, t.edits)).unzip();
    let tables = frags.into_iter().map(crate::table_at::TableAt::of_frags).collect();
    Ok(Some((Parsed { format: Format::Mp4, tracks, samples, declared_duration_ns: declared, edits }, Some(tables))))
}

impl TrakState {
    /// DEMUXSIZE (SR10602): from here on the samples are runs; those already made are the first.
    fn held_as_runs(&mut self) -> Result<(), Error> {
        let mut l = RunList::default();
        for s in core::mem::take(&mut self.samples) {
            l.push(s, 1)?;
        }
        self.runs = Some(l);
        Ok(())
    }
}

/// Each track's runs as its table, every sample inside the file (`cut`: only those that are).
fn run_tables(traks: &mut [TrakState], len: usize, cut: bool) -> Result<Vec<crate::table_at::TableAt>, Error> {
    let mut out = Vec::with_capacity(traks.len());
    for t in traks {
        let mut l = t.runs.take().unwrap_or_default();
        if cut {
            l.inside(len as u64);
        } else if l.past((0, 0), len as u64) {
            return Err(Error::Truncated);
        }
        out.push(crate::table_at::TableAt::of_runs(l));
    }
    Ok(out)
}

/// `moov`: `mvhd`, `mvex` (`trex`, `mehd`) and every `trak` — read once, by the full open and the index open alike.
fn parse_moov(data: &[u8], moov: &BoxHeader, room: &mut Room) -> Result<Moov, Error> {
    parse_moov_with(data, moov, Some(room))
}

/// `table`: the sample tables' room; `None` for a paged open's skeleton (DEMUX-READ-TABLE SR1476): every trak read but its sample table.
fn parse_moov_with(data: &[u8], moov: &BoxHeader, mut table: Option<&mut Room>) -> Result<Moov, Error> {
    let moov_kids = children(data, moov)?;

    let mvhd = child(&moov_kids, b"mvhd").ok_or(Error::Invalid("no mvhd box"))?;
    let mut r = body(data, mvhd);
    let (v, _) = full(&mut r)?;
    let (movie_ts, movie_dur) = if v == 1 {
        r.skip(16)?;
        (r.u32()?, r.u64()?)
    } else {
        r.skip(8)?;
        (r.u32()?, r.u32()? as u64)
    };
    if movie_ts == 0 {
        return Err(Error::Invalid("mvhd timescale is zero"));
    }

    let mut trex: Vec<Trex> = Vec::new();
    let mut fragment_dur: Option<u64> = None;
    if let Some(mvex) = child(&moov_kids, b"mvex") {
        for b in children(data, mvex)? {
            let mut r = body(data, &b);
            match &b.kind {
                b"trex" => {
                    full(&mut r)?;
                    crate::track_room(trex.len())?; // DEMUXSIZE (SR10602)
                    trex.push(Trex {
                        track_id: r.u32()?,
                        sdi: r.u32()?,
                        duration: r.u32()?,
                        size: r.u32()?,
                        flags: r.u32()?,
                    });
                }
                b"mehd" => {
                    let (v, _) = full(&mut r)?;
                    fragment_dur = Some(if v == 1 { r.u64()? } else { r.u32()? as u64 });
                }
                _ => {}
            }
        }
    }

    let mut traks: Vec<TrakState> = Vec::new();
    for b in moov_kids.iter().filter(|b| &b.kind == b"trak") {
        crate::track_room(traks.len())?; // DEMUXSIZE (SR10602)
        traks.push(parse_trak(data, b, movie_ts, table.as_deref_mut())?);
    }
    Ok(Moov { movie_ts, movie_dur, trex, fragment_dur, traks })
}

/// The declared duration in ns: `mehd`, else `mvhd`'s when it is a real value.
fn declared_ns(movie_ts: u32, movie_dur: u64, fragment_dur: Option<u64>) -> Option<u64> {
    match fragment_dur {
        Some(d) if d > 0 => Some(d),
        _ if movie_dur > 0 && movie_dur != u32::MAX as u64 && movie_dur != u64::MAX => Some(movie_dur),
        _ => None,
    }
    .map(|d| Timebase { num: 1, den: movie_ts as u64 }.to_ns(d as i64) as u64)
}

/// AUDIOTRACK (SR45) / MP4ONE (B464): the iTunSMPB facts on the audio tracks.
/// `firsts`: each track's min pts when its samples are not held (DEMUX-READ-TABLE SR1476: a paged table's, found at open).
fn apply_smpb(data: &[u8], moov: &BoxHeader, traks: &mut [TrakState], firsts: Option<&[i64]>) {
    // AUDIOTRACK (SR45): Apple's gapless tag (`moov/udta/meta/ilst/----` "iTunSMPB") for audio
    // tracks no edit list already trimmed: priming to drop and the presented sample count.
    if let Some((pri, total)) = itunsmpb(&data[moov.body..moov.end]) {
        for t in traks.iter_mut().filter(|t| t.track.kind == TrackKind::Audio) {
            t.track.smpb = Some((pri, total)); // MP4ONE (B464): the raw tag, for a decoder's own sample units
        }
        for (i, t) in traks.iter_mut().enumerate() {
            let first = match firsts {
                Some(f) => f.get(i).copied().unwrap_or(0),
                None => t.samples.iter().map(|s| s.pts).min().unwrap_or(0),
            };
            if t.track.kind == TrackKind::Audio && t.track.sample_rate > 0 && first >= 0 && t.track.play_ns.is_none() {
                let ns = |n: u64| (n as u128 * 1_000_000_000 / t.track.sample_rate as u128) as u64;
                t.track.trim_start_ns = ns(pri);
                if total > 0 {
                    t.track.play_ns = Some(ns(total));
                }
            }
        }
    }
}

fn parse_trak(data: &[u8], trak: &BoxHeader, movie_ts: u32, table: Option<&mut Room>) -> Result<TrakState, Error> {
    let kids = children(data, trak)?;
    let tkhd = child(&kids, b"tkhd").ok_or(Error::Invalid("trak without tkhd"))?;
    let mut r = body(data, tkhd);
    let (v, _) = full(&mut r)?;
    r.skip(if v == 1 { 16 } else { 8 })?;
    let track_id = r.u32()?;

    let mdia = child(&kids, b"mdia").ok_or(Error::Invalid("trak without mdia"))?;
    let mdia_kids = children(data, mdia)?;
    let mdhd = child(&mdia_kids, b"mdhd").ok_or(Error::Invalid("mdia without mdhd"))?;
    let mut r = body(data, mdhd);
    let (v, _) = full(&mut r)?;
    r.skip(if v == 1 { 16 } else { 8 })?;
    let timescale = r.u32()?;
    if timescale == 0 {
        return Err(Error::Invalid("mdhd timescale is zero"));
    }

    let kind = match child(&mdia_kids, b"hdlr") {
        Some(h) => {
            let mut r = body(data, h);
            full(&mut r)?;
            r.skip(4)?;
            match &r.fourcc()? {
                b"vide" => TrackKind::Video,
                b"soun" => TrackKind::Audio,
                _ => TrackKind::Other,
            }
        }
        None => TrackKind::Other,
    };

    // Edit list → presentation shift (media timescale).
    let mut shift = 0i64;
    // AUDIOTRACK (SR45): the media edit's segment duration is the presented length (gapless end).
    let mut play_ns: Option<u64> = None;
    let mut edit: Option<Edit> = None;
    let mut raw_edits: Vec<(i64, i64, i32)> = Vec::new();
    if let Some(edts) = child(&kids, b"edts") {
        if let Some(elst) = child(&children(data, edts)?, b"elst") {
            let mut r = body(data, elst);
            let (v, _) = full(&mut r)?;
            let n = r.u32()?;
            let mut empty_movie = 0i64;
            for _ in 0..n {
                if edit.is_some() && r.remaining() < if v == 1 { 20 } else { 12 } {
                    break; // past the first media edit a short elst ends the list, as the shift never needed it
                }
                let (dur, media_time) =
                    if v == 1 { (r.u64()? as i64, r.i64()?) } else { (r.u32()? as i64, r.i32()? as i64) };
                let rate = r.i32()?; // media_rate_integer + fraction, 16.16
                crate::put(&mut raw_edits, (dur, media_time, rate))?; // DEMUXSEEK (SR200): every entry
                if edit.is_some() {
                    // the first media edit set the shift; later entries are the segment list's only
                } else if media_time == -1 {
                    empty_movie = empty_movie.checked_add(dur).ok_or(Error::Invalid(OVER_EDIT))?; // DEMUX-LYING (SR1422)
                } else {
                    let empty_media = Timebase { num: 1, den: movie_ts as u64 }
                        .to_ns(empty_movie);
                    let empty_media = Timebase { num: 1, den: timescale as u64 }.from_ns(empty_media);
                    shift = media_time.checked_sub(empty_media).ok_or(Error::Invalid(OVER_EDIT))?; // DEMUX-LYING (SR1422)
                    edit = Some(Edit { media_time, segment: dur as u64, movie_timescale: movie_ts });
                    if dur > 0 {
                        play_ns = Some(Timebase { num: 1, den: movie_ts as u64 }.to_ns(dur) as u64);
                    }
                }
            }
        }
    }

    let mut track = Track {
        id: track_id,
        kind,
        codec: Codec::Other(String::new()),
        codec_name: String::new(),
        config: Vec::new(),
        timebase: Timebase { num: 1, den: timescale as u64 },
        width: 0,
        height: 0,
        sample_rate: 0,
        channels: 0,
        codec_delay_ns: 0,
        sample_count: 0,
        duration_ns: 0,
        frame_prefix: Vec::new(),
        trim_start_ns: 0,
        play_ns,
        edit,
        smpb: None, colour: None, btrt: None,
    };

    let minf = child(&mdia_kids, b"minf").ok_or(Error::Invalid("mdia without minf"))?;
    let stbl_box = *child(&children(data, minf)?, b"stbl").ok_or(Error::Invalid("minf without stbl"))?;
    let stbl = children(data, &stbl_box)?;

    if let Some(stsd) = child(&stbl, b"stsd") {
        parse_stsd(data, stsd, &mut track)?;
    }

    let samples = match table.filter(|room| room.only.is_none_or(|id| id == track.id)) { Some(room) => build_table(data, &stbl, shift, room)?, None => Vec::new() }; // DEMUX-READ-TABLE (SR1476)
    let next_dts = match samples.last() {
        Some(s) => s.dts.checked_add(s.duration as i64).ok_or(Error::Invalid(OVER_TIME))?, // DEMUX-LYING (SR1422)
        None => 0,
    };
    let edits = edit_segments(&raw_edits, movie_ts, shift)?;
    Ok(TrakState { track, shift, samples, runs: None, next_dts, edits })
}

fn parse_stsd(data: &[u8], stsd: &BoxHeader, track: &mut Track) -> Result<(), Error> {
    let mut r = body(data, stsd);
    full(&mut r)?;
    let count = r.u32()?;
    if count == 0 {
        return Ok(());
    }
    // The first sample entry describes the stream (multiple entries are the ceiling).
    let entries = boxes(data, stsd.body + 8, stsd.end)?;
    let e = entries.first().ok_or(Error::Invalid("stsd entry missing"))?;
    let fourcc = e.kind;
    track.codec_name = String::from_utf8_lossy_fourcc(&fourcc);
    let mut r = body(data, e);
    r.skip(6)?; // reserved
    r.skip(2)?; // data_reference_index
    let child_start;
    let mut sample_size = 16u16;
    match &fourcc {
        b"av01" | b"avc1" | b"avc3" | b"hvc1" | b"hev1" | b"vp08" | b"vp09" | b"utp1" | b"encv" => {
            r.skip(16)?; // pre_defined, reserved, pre_defined[3]
            track.width = r.u16()? as u32;
            track.height = r.u16()? as u32;
            // horiz/vert resolution 8, reserved 4, frame_count 2, compressorname 32, depth 2,
            // pre_defined 2  → VisualSampleEntry is 78 bytes after the box header.
            child_start = e.body + 78;
        }
        b"mp4a" | b".mp3" | b"Opus" | b"fLaC" | b"enca" | b"ac-3" | b"ec-3" | b"sowt" | b"twos" | b"ipcm" | b"fpcm" => {
            let version = r.u16()?;
            r.skip(6)?; // revision, vendor
            track.channels = r.u16()?;
            sample_size = r.u16()?;
            r.skip(4)?; // pre_defined, reserved
            track.sample_rate = r.u32()? >> 16;
            // QuickTime sound description v1/v2 extensions.
            child_start = e.body.saturating_add(28) + match version { 1 => 16, 2 => 36, _ => 0 };
        }
        _ => child_start = e.end,
    }
    let kids = if child_start < e.end { boxes(data, child_start, e.end)? } else { Vec::new() };
    let cfg = |k: &[u8; 4]| child(&kids, k).map(|b| data[b.body..b.end].to_vec()); track.colour = colour_boxes(data, &kids); track.btrt = btrt_box(data, &kids);
    track.codec = match &fourcc {
        b"av01" => {
            track.config = cfg(b"av1C").unwrap_or_default();
            Codec::Av1
        }
        b"avc1" | b"avc3" => {
            track.config = cfg(b"avcC").unwrap_or_default();
            Codec::Avc
        }
        b"hvc1" | b"hev1" => {
            track.config = cfg(b"hvcC").unwrap_or_default();
            Codec::Hevc
        }
        b"vp09" => {
            track.config = cfg(b"vpcC").unwrap_or_default();
            Codec::Vp9
        }
        b"vp08" => {
            track.config = cfg(b"vpcC").unwrap_or_default();
            Codec::Vp8
        }
        b"utp1" => {
            track.config = cfg(b"utpC").unwrap_or_default();
            Codec::TestPattern
        }
        b"Opus" => {
            let c = cfg(b"dOps").unwrap_or_default();
            // dOps: Version(1) OutputChannelCount(1) PreSkip(2) InputSampleRate(4) ...; pre-skip
            // is in 48 kHz samples.
            if c.len() >= 4 {
                let pre = u16::from_be_bytes([c[2], c[3]]) as u64;
                track.codec_delay_ns = pre * 1_000_000_000 / 48_000;
            }
            track.config = c;
            Codec::Opus
        }
        b"fLaC" => {
            track.config = cfg(b"dfLa").unwrap_or_default();
            Codec::Flac
        }
        // QuickTime uncompressed: `sowt` little-endian, `twos` big-endian (8-bit is signed),
        // bit depth from the AudioSampleEntry samplesize.
        b"sowt" => Codec::Pcm { bits: sample_size, float: false, big_endian: false },
        b"twos" => Codec::Pcm { bits: sample_size, float: false, big_endian: true },
        // ISO/IEC 23003-5: `pcmC` = FullBox { format_flags(8) bit 0 little-endian,
        // PCM_sample_size(8) }.
        b"ipcm" | b"fpcm" => {
            let c = cfg(b"pcmC").unwrap_or_default();
            let (le, bits) = if c.len() >= 6 { (c[4] & 1 != 0, c[5] as u16) } else { (false, sample_size) };
            track.config = c;
            Codec::Pcm { bits, float: &fourcc == b"fpcm", big_endian: !le }
        }
        // MP4ONE (B464): QuickTime wraps the `esds` in a `wave` box (the retired audio_core reader read both).
        b"mp4a" => match child(&kids, b"esds").copied().or_else(|| {
            let w = child(&kids, b"wave")?;
            child(&boxes(data, w.body, w.end).ok()?, b"esds").copied()
        }) {
            Some(b) => {
                let (oti, dsi, rates) = parse_esds(&data[b.body..b.end])?; track.btrt = track.btrt.or(Some(rates).filter(|&(_, max, avg)| max > 0 || avg > 0)); // STRIAINFOAUDIOBITRATE (SR742): no btrt child -> the DCD's same three
                track.config = dsi;
                match oti {
                    0x40 | 0x66 | 0x67 | 0x68 => Codec::Aac,
                    0xDD => Codec::Vorbis,
                    0xAD => Codec::Opus,
                    0x69 | 0x6B => Codec::Mp3,
                    _ => Codec::Other(String::from("mp4a")),
                }
            }
            None => Codec::Other(String::from("mp4a")),
        },
        b".mp3" => Codec::Mp3,
        _ => Codec::Other(track.codec_name.clone()),
    };
    Ok(())
}

/// `iTunSMPB`: " 00000000 PPPPPPPP QQQQQQQQ TTTTTTTTTTTTTTTT ..." (hex words) → (priming,
/// total samples). The tag's `data` atom follows its name inside the `----` item.
fn itunsmpb(m: &[u8]) -> Option<(u64, u64)> {
    let k = m.windows(8).position(|w| w == b"iTunSMPB")?;
    let rest = &m[k + 8..];
    let j = rest.windows(4).position(|w| w == b"data")?;
    let txt = rest.get(j + 12..)?;
    let mut f: Vec<u64> = Vec::new();
    let mut cur: Option<u64> = None;
    for &c in txt.iter().take(120) {
        match (c as char).to_digit(16) {
            Some(x) => cur = Some(cur.unwrap_or(0).wrapping_mul(16).wrapping_add(x as u64)),
            None => {
                if let Some(x) = cur.take() {
                    f.push(x);
                }
                if c != b' ' {
                    break;
                }
            }
        }
    }
    if let Some(x) = cur {
        f.push(x);
    }
    (f.len() >= 4).then(|| (f[1], f[3]))
}

trait FourccString {
    fn from_utf8_lossy_fourcc(f: &[u8; 4]) -> String;
}
impl FourccString for String {
    fn from_utf8_lossy_fourcc(f: &[u8; 4]) -> String {
        f.iter().map(|&c| if c.is_ascii_graphic() || c == b' ' { c as char } else { '?' }).collect()
    }
}

/// ES_Descriptor (ISO/IEC 14496-1 §7.2.6.5) → (objectTypeIndication, DecoderSpecificInfo bytes, the DecoderConfigDescriptor's (bufferSizeDB, maxBitrate, avgBitrate) in btrt's order; STRIAINFOAUDIOBITRATE SR742).
pub(crate) fn parse_esds(b: &[u8]) -> Result<(u8, Vec<u8>, (u32, u32, u32)), Error> {
    let mut r = Reader::new(b);
    full(&mut r)?;
    fn desc(r: &mut Reader) -> Result<(u8, usize), Error> {
        let tag = r.u8()?;
        let mut len = 0usize;
        for _ in 0..4 {
            let c = r.u8()?;
            len = (len << 7) | (c & 0x7F) as usize;
            if c & 0x80 == 0 {
                break;
            }
        }
        Ok((tag, len))
    }
    let (tag, _) = desc(&mut r)?;
    if tag != 0x03 {
        return Err(Error::Invalid("esds without ES_Descriptor"));
    }
    r.skip(2)?; // ES_ID
    let fl = r.u8()?;
    if fl & 0x80 != 0 {
        r.skip(2)?;
    }
    if fl & 0x40 != 0 {
        let n = r.u8()? as usize;
        r.skip(n)?;
    }
    if fl & 0x20 != 0 {
        r.skip(2)?;
    }
    let (tag, _) = desc(&mut r)?;
    if tag != 0x04 {
        return Err(Error::Invalid("esds without DecoderConfigDescriptor"));
    }
    let oti = r.u8()?;
    r.skip(1)?; let rates = (r.u24()?, r.u32()?, r.u32()?); // streamType.., then bufferSizeDB, maxBitrate, avgBitrate
    let mut dsi = Vec::new();
    if !r.is_empty() {
        let (tag, len) = desc(&mut r)?;
        if tag == 0x05 {
            dsi = r.bytes(len.min(r.remaining()))?.to_vec();
        }
    }
    Ok((oti, dsi, rates))
}

/// DEMUXSIZE (SR10602): a table's entry count, held against the bytes its box still has at `size` an entry.
pub(crate) fn entries(r: &mut Reader, size: usize) -> Result<u32, Error> {
    let c = r.u32()?;
    if c as usize > r.remaining() / size { Err(Error::Truncated) } else { Ok(c) }
}

/// Expand stts/ctts/stsc/stsz/stco/stss into a decode-order sample table.
fn build_table(data: &[u8], stbl: &[BoxHeader], shift: i64, room: &mut Room) -> Result<Vec<Sample>, Error> {
    // Sizes: one for every sample (`fixed`, its count backed by no bytes) or one each.
    let mut sizes: Vec<u32> = Vec::new();
    let mut fixed_n: Option<(u32, usize)> = None;
    if let Some(b) = child(stbl, b"stsz") {
        let mut r = body(data, b);
        full(&mut r)?;
        let fixed = r.u32()?;
        let n = r.u32()? as usize;
        if fixed != 0 {
            fixed_n = Some((fixed, n)); // DEMUXSIZE (SR10602): no vector of one number; counted against the chunks below
        } else {
            if n > r.remaining() / 4 {
                return Err(Error::Truncated);
            }
            crate::grow(&mut sizes, n)?;
            for _ in 0..n {
                sizes.push(r.u32()?);
            }
        }
    } else if let Some(b) = child(stbl, b"stz2") {
        let mut r = body(data, b);
        full(&mut r)?;
        r.skip(3)?;
        let field = r.u8()?;
        let n = r.u32()? as usize;
        if u64::from(field).saturating_mul(n as u64).div_ceil(8) > r.remaining() as u64 {
            return Err(if matches!(field, 4 | 8 | 16) { Error::Truncated } else { Error::Invalid("stz2 field size") });
        }
        crate::grow(&mut sizes, n)?; // DEMUXSIZE (SR10602): backed by the box's bytes
        match field {
            4 => {
                let mut i = 0;
                while i < n {
                    let byte = r.u8()?;
                    sizes.push((byte >> 4) as u32);
                    if i + 1 < n {
                        sizes.push((byte & 0xF) as u32);
                    }
                    i += 2;
                }
            }
            8 => {
                for _ in 0..n {
                    sizes.push(r.u8()? as u32);
                }
            }
            16 => {
                for _ in 0..n {
                    sizes.push(r.u16()? as u32);
                }
            }
            _ => return Err(Error::Invalid("stz2 field size")),
        }
    }
    let mut n = fixed_n.map_or(sizes.len(), |(_, n)| n);
    if n == 0 {
        return Ok(Vec::new());
    }

    // Chunk offsets.
    let mut chunks: Vec<u64> = Vec::new();
    if let Some(b) = child(stbl, b"stco") {
        let mut r = body(data, b);
        full(&mut r)?;
        let c = r.u32()? as usize;
        if c > r.remaining() / 4 {
            return Err(Error::Truncated);
        }
        crate::grow(&mut chunks, c)?;
        for _ in 0..c {
            chunks.push(r.u32()? as u64);
        }
    } else if let Some(b) = child(stbl, b"co64") {
        let mut r = body(data, b);
        full(&mut r)?;
        let c = r.u32()? as usize;
        if c > r.remaining() / 8 {
            return Err(Error::Truncated);
        }
        crate::grow(&mut chunks, c)?;
        for _ in 0..c {
            chunks.push(r.u64()?);
        }
    } else {
        return Err(Error::Invalid("stbl without stco/co64"));
    }

    // Sample-to-chunk runs.
    let mut stsc: Vec<(u32, u32)> = Vec::new();
    if let Some(b) = child(stbl, b"stsc") {
        let mut r = body(data, b);
        full(&mut r)?;
        let c = entries(&mut r, 12)?;
        for _ in 0..c {
            let first = r.u32()?;
            let per = r.u32()?;
            r.skip(4)?;
            crate::put(&mut stsc, (first, per))?;
        }
    }
    if stsc.is_empty() {
        return Err(Error::Invalid("stbl without stsc entries"));
    }

    // DEMUXSIZE (SR10603): the run of a chunk is the LAST entry whose first_chunk is at or before it; as chunk numbers rise
    // that entry only moves forward, so with each first_chunk lowered to the least after it one cursor walks the entries once.
    let mut least = u32::MAX;
    for e in stsc.iter_mut().rev() {
        least = least.min(e.0);
        e.0 = least;
    }
    let runs = || {
        let (mut next, mut per) = (0usize, 0u32);
        let stsc = &stsc;
        chunks.iter().enumerate().map(move |(ci, &off)| {
            let chunk_no = u32::try_from(ci + 1).unwrap_or(u32::MAX);
            while let Some(e) = stsc.get(next).filter(|e| e.0 <= chunk_no) {
                per = e.1;
                next += 1;
            }
            (off, per)
        })
    };

    // DEMUXSIZE (SR10602): a count with one size for every sample is held against the chunks before anything is allocated:
    // the samples up to the last one the file holds. A whole file that states more is cut short; a partial open keeps those.
    if let Some((fixed, stated)) = fixed_n {
        crate::table_room(0, stated)?; // DEMUX-LYING (SR1422)
        let (mut si, mut keep) = (0usize, 0usize);
        for (off, run) in runs() {
            let run = (run as usize).min(stated - si);
            (run as u64).checked_mul(fixed as u64).and_then(|b| off.checked_add(b)).ok_or(Error::Invalid("chunk offset overflows"))?;
            let inside = (room.len as u64).saturating_sub(off) / fixed as u64;
            if inside > 0 && run > 0 {
                keep = si + (run as u64).min(inside) as usize;
            }
            si += run;
            if si >= stated {
                break;
            }
        }
        if si < stated {
            return Err(Error::Invalid("stsc/stco describe fewer samples than stsz"));
        }
        if keep < stated && !room.cut {
            return Err(Error::Truncated);
        }
        n = keep;
    }
    match fixed_n {
        Some((size, _)) => room.constant(n, size)?,
        None => {}
    }
    room.expanded(n)?;
    let size_of = |i: usize| fixed_n.map_or_else(|| sizes[i], |(f, _)| f);

    let mut out: Vec<Sample> = Vec::new();
    out.try_reserve_exact(n).map_err(|_| crate::NO_ROOM)?;
    let mut si = 0usize;
    'chunks: for (off, run) in runs() {
        let mut o = off;
        for _ in 0..run {
            if si >= n {
                break 'chunks;
            }
            out.push(Sample {
                track_index: 0,
                offset: o,
                size: size_of(si),
                pts: 0,
                dts: 0,
                duration: 0,
                keyframe: true,
                discard_ns: 0,
                depends: 0,
            });
            o = o.checked_add(size_of(si) as u64).ok_or(Error::Invalid("chunk offset overflows"))?; // DEMUX-LYING (SR1422)
            si += 1;
        }
    }
    if out.len() != n {
        return Err(Error::Invalid("stsc/stco describe fewer samples than stsz"));
    }

    // Decode times.
    let stts = child(stbl, b"stts").ok_or(Error::Invalid("stbl without stts"))?;
    let mut r = body(data, stts);
    full(&mut r)?;
    let c = entries(&mut r, 8)?;
    let mut i = 0usize;
    let mut dts = 0i64;
    for _ in 0..c {
        let count = r.u32()?;
        let delta = r.u32()?;
        for _ in 0..count {
            if i >= n {
                break;
            }
            out[i].dts = dts;
            out[i].duration = delta as u64;
            dts = dts.checked_add(delta as i64).ok_or(Error::Invalid(OVER_TIME))?; // DEMUX-LYING (SR1422)
            i += 1;
        }
    }
    while i < n {
        // stts shorter than stsz: repeat the last delta (lenient, as players are).
        let d = if i > 0 { out[i - 1].duration } else { 0 };
        out[i].dts = dts;
        out[i].duration = d;
        dts = dts.checked_add(d as i64).ok_or(Error::Invalid(OVER_TIME))?; // DEMUX-LYING (SR1422)
        i += 1;
    }

    // Composition offsets.
    let mut i = 0usize; // DEMUXSIZE (SR10602): each offset applied as it is read, no second table
    if let Some(b) = child(stbl, b"ctts") {
        let mut r = body(data, b);
        let (v, _) = full(&mut r)?;
        let c = entries(&mut r, 8)?;
        for _ in 0..c {
            let count = r.u32()?;
            let raw = r.u32()?;
            let off = if v == 1 { raw as i32 as i64 } else { raw as i64 };
            for _ in 0..count {
                if i >= n {
                    break; // DEMUX-LYING (SR1422): a count past the table does nothing, so it is not walked
                }
                out[i].pts = pts_of(out[i].dts, off, shift)?; // DEMUX-LYING (SR1422)
                i += 1;
            }
        }
    }
    for s in &mut out[i..] {
        s.pts = pts_of(s.dts, 0, shift)?; // DEMUX-LYING (SR1422)
    }

    // DEMUXSEEK (SR200): sample dependency flags (§8.6.4), one byte per sample.
    if let Some(b) = child(stbl, b"sdtp") {
        let mut r = body(data, b);
        full(&mut r)?;
        for s in out.iter_mut() {
            if r.remaining() == 0 {
                break;
            }
            s.depends = r.u8()?;
        }
    }

    // Sync samples.
    if let Some(b) = child(stbl, b"stss") {
        for s in out.iter_mut() {
            s.keyframe = false;
        }
        let mut r = body(data, b);
        full(&mut r)?;
        let c = entries(&mut r, 4)?;
        for _ in 0..c {
            let k = r.u32()? as usize;
            if k >= 1 && k <= n {
                out[k - 1].keyframe = true;
            }
        }
    }
    Ok(out)
}

/// `at`: the moof's offset in the file (DEMUX-READ-SPANS SR1423: `moof` is a region's, positions relative to it).
fn parse_moof(data: &[u8], moof: &BoxHeader, traks: &mut [TrakState], trex: &[Trex], at: usize, room: &mut Room) -> Result<(), Error> {
    let kids = children(data, moof)?;
    let mut prev_traf_end: Option<u64> = None;
    for traf in kids.iter().filter(|b| &b.kind == b"traf") {
        let tk = children(data, traf)?;
        let tfhd = child(&tk, b"tfhd").ok_or(Error::Invalid("traf without tfhd"))?;
        let mut r = body(data, tfhd);
        let (_, fl) = full(&mut r)?;
        let track_id = r.u32()?;
        let base_data_offset = if fl & 0x1 != 0 { Some(r.u64()?) } else { None };
        let ex = trex.iter().find(|t| t.track_id == track_id).copied().unwrap_or_default();
        let _sdi = if fl & 0x2 != 0 { r.u32()? } else { ex.sdi };
        let def_dur = if fl & 0x8 != 0 { r.u32()? } else { ex.duration };
        let def_size = if fl & 0x10 != 0 { r.u32()? } else { ex.size };
        let def_flags = if fl & 0x20 != 0 { r.u32()? } else { ex.flags };
        let default_base_is_moof = fl & 0x2_0000 != 0;

        let Some(ti) = traks.iter().position(|t| t.track.id == track_id) else {
            continue; // a traf for a track moov does not declare: skip it
        };
        let base = match base_data_offset {
            Some(b) => b,
            None if default_base_is_moof => at as u64,
            None => prev_traf_end.unwrap_or(at as u64),
        };

        let mut dts = traks[ti].next_dts;
        if let Some(t) = child(&tk, b"tfdt") {
            let mut r = body(data, t);
            let (v, _) = full(&mut r)?;
            dts = if v == 1 { r.u64()? as i64 } else { r.u32()? as i64 };
        }

        let is_video = traks[ti].track.kind == TrackKind::Video;
        let shift = traks[ti].shift;
        let skipped = room.only.is_some_and(|id| id != track_id);
        let mut cursor = base;
        for trun in tk.iter().filter(|b| &b.kind == b"trun") {
            let mut r = body(data, trun);
            let (v, tf) = full(&mut r)?;
            let count = r.u32()?;
            if tf & 0x1 != 0 {
                let off = r.i32()? as i64;
                cursor = (base as i64).checked_add(off).ok_or(Error::Invalid("trun data offset overflows"))?.max(0) as u64; // DEMUX-LYING (SR1422)
            }
            let first_flags = if tf & 0x4 != 0 { Some(r.u32()?) } else { None };
            let per = [0x100, 0x200, 0x400, 0x800].iter().filter(|&&b| tf & b != 0).count();
            if (count as usize).saturating_mul(per * 4) > r.remaining() {
                return Err(Error::Truncated);
            }
            // DEMUXSIZE (SR10602): with any field of its own a sample is stated by the box's bytes; without one it is payload, or
            // a run of nothing
            if skipped {
                // its samples are not asked for: only where the next `traf` may begin
                for _ in 0..if per > 0 { count } else { count.min(1) } {
                    let times = if per > 0 { 1 } else { count as u64 };
                    if tf & 0x100 != 0 { r.u32()?; }
                    let size = if tf & 0x200 != 0 { r.u32()? } else { def_size };
                    r.skip(4 * [0x400, 0x800].iter().filter(|&&b| tf & b != 0).count())?;
                    cursor = (size as u64).checked_mul(times).and_then(|n| cursor.checked_add(n)).ok_or(Error::Invalid("chunk offset overflows"))?;
                }
                continue;
            }
            if per == 0 { room.constant(count as usize, def_size)? }
            if let (0, Some(l)) = (per, traks[ti].runs.as_mut()) {
                // one size, one duration: the first sample (its flags may be its own), then the rest
                let one = |flags: u32, at: u64, dts: i64| Ok::<_, Error>(Sample { track_index: 0, offset: at, size: def_size, pts: pts_of(dts, 0, shift)?, dts, duration: def_dur as u64, keyframe: !is_video || flags & NON_SYNC == 0, discard_ns: 0, depends: (flags >> 20) as u8 });
                let n = count as u64;
                let end = (def_size as u64).checked_mul(n).and_then(|b| cursor.checked_add(b)).ok_or(Error::Invalid("chunk offset overflows"))?;
                let after = (def_dur as i64).checked_mul(n as i64).and_then(|t| dts.checked_add(t)).ok_or(Error::Invalid(OVER_TIME))?;
                if n > 0 {
                    l.push(one(first_flags.unwrap_or(def_flags), cursor, dts)?, 1)?;
                }
                if n > 1 {
                    // the whole trun's end fits, so the second sample's place does
                    l.push(one(def_flags, cursor + def_size as u64, dts + def_dur as i64)?, n - 1)?;
                }
                (cursor, dts) = (end, after);
                continue;
            }
            if traks[ti].runs.is_none() {
                if per == 0 || room.every { room.expand(count as usize)? }
                crate::table_room(traks[ti].samples.len(), count as usize)?;
                crate::grow(&mut traks[ti].samples, count as usize)?; // DEMUX-LYING (SR1422): a trun with no per-sample field is backed by no bytes
            }
            for k in 0..count {
                let dur = if tf & 0x100 != 0 { r.u32()? } else { def_dur };
                let size = if tf & 0x200 != 0 { r.u32()? } else { def_size };
                let flags = if tf & 0x400 != 0 {
                    r.u32()?
                } else if k == 0 {
                    first_flags.unwrap_or(def_flags)
                } else {
                    def_flags
                };
                let cto = if tf & 0x800 != 0 {
                    let raw = r.u32()?;
                    if v == 1 { raw as i32 as i64 } else { raw as i64 }
                } else {
                    0
                };
                let s = Sample {
                    track_index: 0,
                    offset: cursor,
                    size,
                    pts: pts_of(dts, cto, shift)?, // DEMUX-LYING (SR1422)
                    dts,
                    duration: dur as u64,
                    keyframe: !is_video || flags & NON_SYNC == 0,
                    discard_ns: 0,
                    depends: (flags >> 20) as u8, // DEMUXSEEK (SR200): is_leading .. has_redundancy, bits 27..20
                };
                match traks[ti].runs.as_mut() {
                    Some(l) => l.push(s, 1)?,
                    None => traks[ti].samples.push(s),
                }
                cursor = cursor.checked_add(size as u64).ok_or(Error::Invalid("chunk offset overflows"))?; // DEMUX-LYING (SR1422)
                dts = dts.checked_add(dur as i64).ok_or(Error::Invalid(OVER_TIME))?;
            }
        }
        traks[ti].next_dts = dts;
        prev_traf_end = Some(cursor);
    }
    Ok(())
}

// ---------------------------------------------------------------------------------------------------
// DEMUXSEEK (LEDGER SR200): the edit list kept whole, and the open by `sidx` / `mfra`.
// ---------------------------------------------------------------------------------------------------

/// Every `elst` entry (segment_duration in movie ticks, media_time in media ticks, media_rate 16.16) as an
/// [`EditSegment`] list: movie-timeline starts summed in ns, media times on the pts axis (less the first media edit's shift).
fn edit_segments(raw: &[(i64, i64, i32)], movie_ts: u32, shift: i64) -> Result<Vec<EditSegment>, Error> {
    let mtb = Timebase { num: 1, den: movie_ts as u64 };
    let mut start = 0i64;
    let mut out = Vec::new();
    crate::grow(&mut out, raw.len())?;
    for &(dur, media_time, rate) in raw {
        let duration_ns = mtb.to_ns(dur).max(0) as u64;
        let media_pts = match media_time {
            -1 => None,
            t => Some(t.checked_sub(shift).ok_or(Error::Invalid(OVER_EDIT))?), // DEMUX-LYING (SR1422)
        };
        out.push(EditSegment { start_ns: mtb.to_ns(start), duration_ns, media_pts, rate });
        start = start.saturating_add(dur);
    }
    Ok(out)
}

/// DEMUXSEEK (SR200): what a span load needs of `moov`.
#[derive(Clone)]
pub(crate) struct Spans {
    pub(crate) trex: Vec<Trex>,
    pub(crate) tracks: Vec<(Track, i64)>,
}

/// DEMUXSEEK (SR200): the open by a fragmented file's index. The top level is read only up to the first `moof`; the index
/// is the `sidx` boxes there (each type-0 reference that starts with a SAP: positions from the box's end plus `first_offset`,
/// times from `earliest_presentation_time` plus the subsegment durations; a type-1 reference — a hierarchical index — means
/// none), else
/// the `mfra` the trailing `mfro` points at (each `tfra` entry's time and `moof_offset`). Every position must begin a `moof`,
/// and the first `moof` must give every `traf` a `tfdt`. `None` for a progressive file or one without a usable index.
pub(crate) fn parse_index(f: &mut Fetch) -> Result<Option<IndexedOpen>, Error> {
    let len = f.len();
    // DEMUX-READ-SPANS (SR1423): over bytes in hand every check is eager, as before; over a face's source (`lazy`) the
    // open reads no header per fragment: the whole-file walk and the per-position moof check move to each span's load.
    let lazy = !f.is_mem();
    if !lazy {
        match top_whole(f) {
            Ok(t) if t.whole >= len => {}
            Err(e @ Error::Read(_)) => return Err(e),
            _ => return Ok(None), // DEMUX-TORN-MOOF (SR1405): a file cut short (or refused) opens whole, not by an index it lost
        }
    }
    let mut top: Vec<BoxHeader> = Vec::new();
    let mut first_moof: Option<usize> = None;
    let mut p = 0usize;
    while len - p >= 8 {
        let b = head_at(f, p, len)?;
        if &b.kind == b"moof" {
            first_moof = Some(p);
            break;
        }
        p = b.end;
        crate::put(&mut top, b)?;
    }
    let Some(first_moof) = first_moof else { return Ok(None) };
    let Some(moov) = child(&top, b"moov").copied() else { return Ok(None) };
    let mv = f.region(moov.start, moov.end - moov.start, "moov")?;
    let moov_rel = rel(&moov);
    let Moov { movie_ts, movie_dur, trex, fragment_dur, mut traks } = parse_moov(&mv, &moov_rel, &mut Room::new(f, false))?;
    if traks.iter().any(|t| !t.samples.is_empty()) {
        return Ok(None);
    }
    let ti_of = |id: u32| traks.iter().position(|t| t.track.id == id);

    let mut index: Vec<IndexPoint> = Vec::new();
    for sx in top.iter().filter(|b| &b.kind == b"sidx") {
        let sb = f.region(sx.start, sx.end - sx.start, "sidx")?;
        let mut r = body(&sb, &rel(sx));
        let (v, _) = full(&mut r)?;
        let ref_id = r.u32()?;
        let timescale = r.u32()?.max(1);
        let (ept, first_offset) = if v == 0 { (r.u32()? as i64, r.u32()? as u64) } else { (r.u64()? as i64, r.u64()?) };
        r.skip(2)?;
        let count = r.u16()?;
        let tb = Timebase { num: 1, den: timescale as u64 };
        let ti = ti_of(ref_id).unwrap_or(0);
        let mut pos = (sx.end as u64).saturating_add(first_offset);
        let mut t = ept;
        for _ in 0..count {
            let w = r.u32()?;
            let dur = r.u32()?;
            let sap = r.u32()?; // starts_with_SAP, SAP_type, SAP_delta_time
            if w & 0x8000_0000 != 0 {
                return Ok(None);
            }
            if sap & 0x8000_0000 != 0 {
                // a subsegment that starts with a stream access point: a sync sample a decode may begin at
                crate::put(&mut index, IndexPoint { track_index: ti, pts_ns: tb.to_ns(t), pos })?;
            }
            pos = pos.saturating_add((w & 0x7FFF_FFFF) as u64);
            t = t.saturating_add(dur as i64);
        }
        if pos > len as u64 {
            return Ok(None); // DEMUX-TORN-MOOF (SR1405): the sidx indexes more than the file holds: cut short, opened whole
        }
    }
    if index.is_empty() && len >= 16 {
        let mfro = match head_at(f, len - 16, len) {
            Ok(m) => Some(m),
            Err(e @ Error::Read(_)) => return Err(e),
            Err(_) => None,
        };
        if let Some(mfro) = mfro.filter(|m| &m.kind == b"mfro") {
            let mb = f.region(mfro.start, mfro.end - mfro.start, "mfro")?;
            let mut r = body(&mb, &rel(&mfro));
            full(&mut r)?;
            let size = r.u32()? as usize;
            if size >= 8 && size <= len {
                let mfra = head_at(f, len - size, len)?;
                if &mfra.kind == b"mfra" {
                    let ra = f.region(mfra.start, mfra.end - mfra.start, "mfra")?;
                    for tf in children(&ra, &rel(&mfra))?.iter().filter(|b| &b.kind == b"tfra") {
                        let mut r = body(&ra, tf);
                        let (v, _) = full(&mut r)?;
                        let id = r.u32()?;
                        let sizes = r.u32()?;
                        let (lt, lr, ls) = (((sizes >> 4) & 3) as usize + 1, ((sizes >> 2) & 3) as usize + 1, (sizes & 3) as usize + 1);
                        let n = r.u32()?;
                        let Some(ti) = ti_of(id) else { continue };
                        let tb = traks[ti].track.timebase;
                        for _ in 0..n {
                            let (time, off) = if v == 1 { (r.u64()? as i64, r.u64()?) } else { (r.u32()? as i64, r.u32()? as u64) };
                            r.skip(lt + lr + ls)?;
                            crate::put(&mut index, IndexPoint { track_index: ti, pts_ns: tb.to_ns(time), pos: off })?;
                        }
                    }
                }
            }
        }
    }
    if index.is_empty() {
        return Ok(None);
    }
    let in_file = |at: u64| at >= first_moof as u64 && at < len as u64 && len as u64 - at >= 8;
    if lazy {
        // DEMUX-READ-SPANS (SR1423), the lazy index rule: every position inside the file, the first and the last one a
        // moof now; every other position is checked by the load of its span (`load_span`), which refuses it by name.
        let (lo, hi) = index.iter().fold((u64::MAX, 0u64), |(lo, hi), x| (lo.min(x.pos), hi.max(x.pos)));
        if !index.iter().all(|x| in_file(x.pos)) {
            return Ok(None);
        }
        for at in [lo, hi] {
            if &head_at(f, at as usize, len)?.kind != b"moof" {
                return Ok(None);
            }
        }
    } else {
        for x in &index {
            let at = x.pos as usize;
            if !in_file(x.pos) || &head_at(f, at, len)?.kind != b"moof" {
                return Ok(None);
            }
        }
    }
    let m0 = head_at(f, first_moof, len)?;
    let m0r = f.region(m0.start, m0.end - m0.start, "moof")?;
    if !crate::fragment::moof_has_tfdt(&m0r)? {
        return Ok(None);
    }

    let mut starts: Vec<u64> = index.iter().map(|x| x.pos).collect();
    starts.sort_unstable();
    starts.dedup();
    if starts[0] > first_moof as u64 {
        starts.insert(0, first_moof as u64);
    }
    let spans: Vec<(u64, u64)> = starts.iter().enumerate().map(|(i, &a)| (a, starts.get(i + 1).copied().unwrap_or(len as u64))).collect();

    let declared = declared_ns(movie_ts, movie_dur, fragment_dur);
    apply_smpb(&mv, &moov_rel, &mut traks, None);
    let sp = Spans { trex, tracks: traks.iter().map(|t| (t.track.bare(), t.shift)).collect() };
    let n = traks.len();
    let mut tracks = Vec::with_capacity(n);
    let mut edits = Vec::with_capacity(n);
    for t in traks {
        tracks.push(t.track);
        edits.push(t.edits);
    }
    let parsed = Parsed { format: Format::Mp4, tracks, samples: alloc::vec![Vec::new(); n], declared_duration_ns: declared, edits };
    Ok(Some(IndexedOpen { parsed, index, spans, reader: SpanReader::Mp4(sp), visits: Vec::new(), scanned_ns: None }))
}

/// DEMUXSIZE (SR10602): one span of an indexed open, expanded; as runs when it states more samples than are expanded.
pub(crate) fn load_span(f: &mut Fetch, sp: &Spans, from: usize, to: usize, room: &mut Room) -> Result<crate::Loaded, Error> {
    let kept = room.clone();
    room.expand_afresh();
    match span_traks(f, sp, from, to, room, false) {
        Err(e) if crate::spills(&e) => {
            *room = kept; // the bytes and samples of the first try are the same ones
            let mut traks = span_traks(f, sp, from, to, room, true)?;
            Ok(crate::Loaded::Runs(run_tables(&mut traks, f.len(), false)?))
        }
        r => {
            let mut out = Vec::new();
            for (i, mut t) in r?.into_iter().enumerate() {
                for s in t.samples.iter_mut() {
                    s.track_index = i;
                }
                out.push(t.samples);
            }
            Ok(crate::Loaded::Samples(out))
        }
    }
}

/// DEMUXSEEK (SR200): one span `[from, to)` of an indexed open — each `moof` through [`parse_moof`] (a `moof` without a
/// `tfdt` in every `traf` is refused: its decode times would depend on the fragments not read), other boxes skipped.
/// DEMUX-READ-SPANS (SR1423): the span must begin a `moof` (the lazy index rule's check), else [`NOT_A_MOOF`].
fn span_traks(f: &mut Fetch, sp: &Spans, from: usize, to: usize, room: &mut Room, runs: bool) -> Result<Vec<TrakState>, Error> {
    let len = f.len();
    let mut traks: Vec<TrakState> = sp
        .tracks
        .iter()
        .map(|(t, shift)| TrakState { track: t.clone(), shift: *shift, samples: Vec::new(), runs: runs.then(RunList::default), next_dts: 0, edits: Vec::new() })
        .collect();
    let starts_moof = match (from < len && len - from >= 8).then(|| head_at(f, from, len)) {
        Some(Ok(b)) => &b.kind == b"moof",
        Some(Err(e @ Error::Read(_))) => return Err(e),
        _ => false,
    };
    if !starts_moof {
        return Err(Error::Invalid(NOT_A_MOOF));
    }
    let mut p = from;
    while p < to.min(len) && len - p >= 8 {
        let b = head_at(f, p, len)?;
        if &b.kind == b"moof" {
            let r = f.region(b.start, b.end - b.start, "moof")?;
            if !crate::fragment::moof_has_tfdt(&r)? {
                return Err(Error::Unsupported("a fragment without tfdt cannot be read by the index"));
            }
            room.read(b.end - b.start)?; // DEMUXSIZE (SR10608)
            parse_moof(&r, &rel(&b), &mut traks, &sp.trex, b.start, room)?;
        }
        p = b.end;
    }
    Ok(traks)
}

/// NLEPROBEHDR (SR226): the colour a visual sample entry states, from the children [`parse_stsd`] already walked:
/// `colr` (ISO/IEC 14496-12 §12.1.5: `nclx` = colour_primaries, transfer_characteristics, matrix_coefficients as u16 and
/// full_range_flag in the top bit of the next byte; QuickTime `nclc` = the three u16 and no range; an ICC `rICC` / `prof`
/// is not read), `mdcv` (ISO/IEC 23001-8 / ST 2086: display_primaries G, B, R as u16 x, y pairs, the white point, then
/// max / min luminance u32; reordered here to R, G, B) and `clli` (max_content_light_level, max_pic_average_light_level,
/// u16). `None` when none of the three is present; a short or unknown box is left out, never an error.
fn colour_boxes(data: &[u8], kids: &[BoxHeader]) -> Option<crate::colour::Colour> {
    use crate::colour::{Colour, Light, Mastering};
    let code = |v: u16| u8::try_from(v).unwrap_or(2);
    let colr = child(kids, b"colr").and_then(|b| {
        let mut r = body(data, b);
        let kind = r.fourcc().ok()?;
        if &kind != b"nclx" && &kind != b"nclc" {
            return None;
        }
        let (p, t, m) = (r.u16().ok()?, r.u16().ok()?, r.u16().ok()?);
        let full = if &kind == b"nclx" { Some(r.u8().ok()? & 0x80 != 0) } else { None };
        Some((code(p), code(t), code(m), full))
    });
    let mastering = child(kids, b"mdcv").and_then(|b| {
        let mut r = body(data, b);
        let mut gbr = [[0u16; 2]; 3];
        for p in gbr.iter_mut() {
            *p = [r.u16().ok()?, r.u16().ok()?];
        }
        let white = [r.u16().ok()?, r.u16().ok()?];
        let (max_lum, min_lum) = (r.u32().ok()?, r.u32().ok()?);
        Some(Mastering { primaries: [gbr[2], gbr[0], gbr[1]], white, max_lum, min_lum })
    });
    let light = child(kids, b"clli").and_then(|b| {
        let mut r = body(data, b);
        Some(Light { max_cll: r.u16().ok()?, max_fall: r.u16().ok()? })
    });
    if colr.is_none() && mastering.is_none() && light.is_none() {
        return None;
    }
    let (primaries, transfer, matrix, full_range) = colr.unwrap_or((2, 2, 2, None));
    Some(Colour { primaries, transfer, matrix, full_range, mastering, light })
}

// ---- H264ENCHRDMP4 (LEDGER SR720): the sample entry's btrt (named tail block) ----
/// H264ENCHRDMP4 (SR720): the MPEG4BitRateBox among the sample entry's children [`parse_stsd`] already walked (ISO/IEC 14496-12
/// §8.5.2.2: bufferSizeDB, maxBitrate, avgBitrate as u32). `None` when absent; a short box is left out, never an error.
fn btrt_box(data: &[u8], kids: &[BoxHeader]) -> Option<(u32, u32, u32)> {
    let b = child(kids, b"btrt")?;
    let mut r = body(data, b);
    Some((r.u32().ok()?, r.u32().ok()?, r.u32().ok()?))
}

// ---- STRIACHAPTERSMKV (LEDGER SR9096): the Nero chapters read back (named tail block) ----
// NLE-CHAPTERS-PROBE: `moov/udta/chpl` as SR9076 writes it (and ffmpeg's movenc): a FullBox (version 1 adds a u32), a
// u8 count, per chapter a u64 start in 100 ns units, a u8 title length, the title bytes (UTF-8, lossy). A short read keeps
// the chapters read so far; a file cut short is walked as `Demuxer::open_partial` walks it.

/// The `chpl` entries of a moov held as `data` (its header `moov`, file offsets).
fn chpl_of(data: &[u8], moov: &BoxHeader) -> Vec<(i64, String, Option<i64>)> {
    let mut out = Vec::new();
    let moov = rel(moov);
    let Some(udta) = children(data, &moov).ok().and_then(|k| child(&k, b"udta").copied()) else { return out };
    let Some(chpl) = children(data, &udta).ok().and_then(|k| child(&k, b"chpl").copied()) else { return out };
    let mut r = body(data, &chpl);
    let Ok((version, _)) = full(&mut r) else { return out };
    if version == 1 && r.skip(4).is_err() {
        return out;
    }
    let Ok(n) = r.u8() else { return out };
    for _ in 0..n {
        let (Ok(start), Ok(len)) = (r.u64(), r.u8()) else { break };
        let Ok(title) = r.bytes(len as usize) else { break };
        out.push((start.saturating_mul(100).min(i64::MAX as u64) as i64, String::from_utf8_lossy(title).into_owned(), None)); // STRIACHAPTERSRANGE (SR9121): chpl has no end
    }
    out
}

// ---- STRIACHAPTERSQTPROBE (LEDGER SR10149): a QuickTime chapter track read back (named tail block) ----
// NLE-CHAPTERS-QT-PROBE: a trak's `tref/chap` names the chapter track; that track's samples (read by the demuxer's own
// `parse_moov` / `build_table`) are QuickTime text / tx3g samples: a u16 BE length, then the title bytes (decoded by `chap_title`, STRIACHAPTERSQTMORE SR10184).
// Each sample gives (start ns, title, Some(end ns)) from its pts and duration. `chpl` wins when the file has one, so every
// file read before reads the same. STRIACHAPTERSQTMORE (SR10184): samples in `moof` read through `parse_moof`; UTF-16 (BOM, or `encd` UTF-16BE / LE) titles decoded.

/// STRIACHAPTERSMKV (SR9096) / STRIACHAPTERSQTPROBE (SR10149): the file's chapters as (start ns, title, end ns): its
/// `chpl`, else its QuickTime chapter track; empty when it has neither.
pub fn chapters(data: &[u8]) -> Vec<(i64, String, Option<i64>)> {
    chapters_in(&mut Fetch::slice(data)).unwrap_or_default() // DEMUX-READ-SPANS (SR1423): the one walk, over the bytes in hand (never a fault)
}

/// NLE-FROM-MEDIA-AT (LEDGER SR1529): [`chapters`]' one walk through the window (bytes or a source); a read fault is the
/// answer, never "no chapters".
pub(crate) fn chapters_in(f: &mut Fetch) -> Result<Vec<(i64, String, Option<i64>)>, Error> {
    // CHAPTERS-AT-SCAN (SR1546): the top level walked to the `moov` only, the moov read once for both halves
    let out = Vec::new();
    let top = match boxes_partial_to(f, Some(b"moov")) { Ok(t) => t, Err(e @ Error::Read(_)) => return Err(e), Err(_) => return Ok(out) }; // DEMUX-READ-SPANS (SR1423): the walk through the window
    let Some(moov) = child(&top, b"moov").copied() else { return Ok(out) };
    let data = match f.region(moov.start, moov.end - moov.start, "moov") { Ok(d) => d, Err(e @ Error::Read(_)) => return Err(e), Err(_) => return Ok(out) };
    let nero = chpl_of(&data, &moov);
    if !nero.is_empty() {
        return Ok(nero);
    }
    qt_chapters(f, &data, &moov)
}

/// STRIACHAPTERSQTPROBE (SR10149): the chapter track a `tref/chap` names, one triple per sample, in file order. A sample
/// cut short or outside the file keeps the chapters read so far; a moov `parse_moov` refuses gives none. The movie's `moof`s are walked too (STRIACHAPTERSQTMORE SR10184).
/// CHAPTERS-AT-SCAN (SR1546): the moov held as `data` (`moov` its header, file offsets); the top level past the moov (its
/// `moof`s) is walked only when the moov names a chapter track.
fn qt_chapters(f: &mut Fetch, data: &[u8], moov: &BoxHeader) -> Result<Vec<(i64, String, Option<i64>)>, Error> {
    let mut out = Vec::new();
    let moov = rel(moov);
    let Ok(kids) = children(data, &moov) else { return Ok(out) };
    let Some(id) = kids.iter().filter(|b| &b.kind == b"trak").find_map(|t| chap_ref(data, t)) else { return Ok(out) };
    let mut room = Room::new(f, true); // DEMUXSIZE (SR10602): a file cut short keeps the chapters it holds
    room.only = Some(id); // the film's own tracks beside it are not expanded for its titles
    let Ok(mut m) = parse_moov(data, &moov, &mut room) else { return Ok(out) };
    let top = match boxes_partial(f) { Ok(t) => t, Err(e @ Error::Read(_)) => return Err(e), Err(_) => return Ok(out) }; // NLE-FROM-MEDIA-AT (SR1529): a read fault is the answer
    qt_moofs(f, &top, &mut m, &mut room)?; // STRIACHAPTERSQTMORE (SR10184): chapter samples a moof carries
    let Some(t) = m.traks.iter().find(|t| t.track.id == id) else { return Ok(out) };
    // DEMUXSIZE (SR10602): each title is its own bytes of the file: samples that name the same bytes again and again end the
    // list where they pass the file's length.
    let mut left = f.len();
    for s in &t.samples {
        let Some(l) = left.checked_sub(s.size as usize) else { break };
        left = l;
        let bytes = match f.region(s.offset as usize, s.size as usize, "chapter sample") { Ok(b) => b, Err(e @ Error::Read(_)) => return Err(e), Err(_) => break };
        let bytes = &bytes[..];
        let mut r = Reader::new(bytes);
        let Ok(len) = r.u16() else { break };
        let Ok(title) = r.bytes(len as usize) else { break };
        let start = t.track.timebase.to_ns(s.pts);
        let end = t.track.timebase.to_ns(s.pts.saturating_add(s.duration.min(i64::MAX as u64) as i64));
        out.push((start, chap_title(bytes, title), Some(end)));
    }
    Ok(out)
}

/// STRIACHAPTERSQTPROBE (SR10149): the first track id a trak's `tref/chap` names.
fn chap_ref(data: &[u8], trak: &BoxHeader) -> Option<u32> {
    let kids = children(data, trak).ok()?;
    let tref = child(&kids, b"tref")?;
    let refs = children(data, tref).ok()?;
    let chap = child(&refs, b"chap")?;
    body(data, chap).u32().ok()
}

// ---- STRIACHAPTERSQTMORE (LEDGER SR10184): chapter samples in moof, UTF-16 and encd titles (named tail block) ----
// NLE-CHAPTERS-QT-PROBE-MORE: the chapter track's samples a `moof` carries reach `qt_chapters` through the demuxer's own
// `parse_moof`; a title starting with a BOM (FE FF big-endian, FF FE little-endian) reads as UTF-16; with no BOM, an `encd`
// atom after the title naming the CFString constants UTF-16BE (0x10000100) or UTF-16LE (0x14000100) reads as UTF-16 too.
// Every other `encd` value (ffmpeg's 0x100 included) and no `encd` read as UTF-8, lossy, as before. A moof `parse_moof`
// refuses ends the walk with nothing said: the samples read so far stay (owed NLE-CHAPTERS-QT-MOOF-REFUSED).

/// STRIACHAPTERSQTMORE (SR10184): every top-level `moof` through [`parse_moof`], in file order, onto the moov's traks.
fn qt_moofs(f: &mut Fetch, top: &[BoxHeader], m: &mut Moov, room: &mut Room) -> Result<(), Error> {
    for b in top.iter().filter(|b| &b.kind == b"moof") {
        let r = match f.region(b.start, b.end - b.start, "moof") { Ok(r) => r, Err(e @ Error::Read(_)) => return Err(e), Err(_) => break }; // NLE-FROM-MEDIA-AT (SR1529)
        if parse_moof(&r, &rel(b), &mut m.traks, &m.trex, b.start, room).is_err() {
            break;
        }
    }
    Ok(())
}

/// STRIACHAPTERSQTMORE (SR10184): one chapter sample's title: the BOM first, then the `encd` atom after the title.
fn chap_title(sample: &[u8], title: &[u8]) -> String {
    let atoms = boxes(sample, 2 + title.len(), sample.len()).unwrap_or_default();
    let encd = child(&atoms, b"encd").and_then(|e| body(sample, e).u32().ok());
    match (title, encd) {
        ([0xFE, 0xFF, rest @ ..], _) => utf16(rest, true),
        ([0xFF, 0xFE, rest @ ..], _) => utf16(rest, false),
        (_, Some(0x1000_0100)) => utf16(title, true),
        (_, Some(0x1400_0100)) => utf16(title, false),
        _ => String::from_utf8_lossy(title).into_owned(),
    }
}

/// STRIACHAPTERSQTMORE (SR10184): UTF-16 bytes as a string; a bad unit or an odd trailing byte becomes U+FFFD.
fn utf16(b: &[u8], be: bool) -> String {
    let units = b.chunks_exact(2).map(|c| if be { u16::from_be_bytes([c[0], c[1]]) } else { u16::from_le_bytes([c[0], c[1]]) });
    let mut s: String = core::char::decode_utf16(units).map(|r| r.unwrap_or(core::char::REPLACEMENT_CHARACTER)).collect();
    if b.len() % 2 == 1 {
        s.push(core::char::REPLACEMENT_CHARACTER);
    }
    s
}

// ---- DEMUX-LYING (LEDGER SR1422): the times a lying file can overflow (named tail block) ----
// Every time the tables add up is checked: a file whose numbers do not fit an i64 is refused by name, never wrapped
// (release) or panicked on (debug). A file whose numbers fit reads exactly as before.

/// An edit list whose durations or media times do not fit.
const OVER_EDIT: &str = "edit list times overflow";
/// Decode times (stts / tfdt + trun durations) that do not fit.
pub(crate) const OVER_TIME: &str = "decode times overflow";

/// `dts + cto - shift`, checked: the presentation time of a sample.
pub(crate) fn pts_of(dts: i64, cto: i64, shift: i64) -> Result<i64, Error> {
    dts.checked_add(cto).and_then(|t| t.checked_sub(shift)).ok_or(Error::Invalid("presentation times overflow"))
}

// ---- DEMUX-READ-SPANS (LEDGER SR1423): the file walk through the window (named tail block) ----

/// The box whose header starts at `p` of the file (inside `[.., to)`), its header read through the window.
pub(crate) fn head_at(f: &mut Fetch, p: usize, to: usize) -> Result<BoxHeader, Error> {
    box_head(f.get(p, (to - p).min(32))?, p, to)
}

/// `b` as the header of its own region (the box read whole: positions from its first byte).
fn rel(b: &BoxHeader) -> BoxHeader {
    BoxHeader { kind: b.kind, start: 0, body: b.body - b.start, end: b.end - b.start }
}

/// The lazy index rule's refusal: a span the index names does not begin a `moof`.
pub(crate) const NOT_A_MOOF: &str = "the index names a position that holds no moof";

// ---- DEMUX-READ-TABLE (LEDGER SR1476): the progressive open over a paged table (named tail block) ----

/// The moov read box by box ([`crate::table_at::skeleton`]), parsed by the same `parse_moov` with no sample table, then
/// each track's [`crate::table_at::TableAt`]; the iTunSMPB facts from each table's min pts.
fn parse_paged(f: &mut Fetch, moov: &BoxHeader, src: &dyn crate::ReadAt) -> Result<(Parsed, Option<Vec<crate::table_at::TableAt>>), Error> {
    let (sk, refs) = crate::table_at::skeleton(f, moov, f.head_max())?;
    let sk_moov = BoxHeader { kind: *b"moov", start: 0, body: 8, end: sk.len() };
    let Moov { movie_ts, movie_dur, fragment_dur, mut traks, .. } = parse_moov_with(&sk, &sk_moov, None)?;
    let shifts: Vec<i64> = traks.iter().map(|t| t.shift).collect();
    let tables = crate::table_at::tables(&sk, &sk_moov, &refs, &shifts, src, f.run_max())?;
    let firsts: Vec<i64> = tables.iter().map(|t| if t.n == 0 { 0 } else { t.min_pts }).collect();
    apply_smpb(&sk, &sk_moov, &mut traks, Some(&firsts));
    let n = traks.len();
    let mut tracks = Vec::with_capacity(n);
    let mut edits = Vec::with_capacity(n);
    for t in traks {
        tracks.push(t.track);
        edits.push(t.edits);
    }
    let parsed = Parsed { format: Format::Mp4, tracks, samples: alloc::vec![Vec::new(); n], declared_duration_ns: declared_ns(movie_ts, movie_dur, fragment_dur), edits };
    Ok((parsed, Some(tables)))
}
