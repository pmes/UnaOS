// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
// STRIAHOME C4 (LEDGER SR10270; DESIGN-CUT0-CUT1.md R2.2): the render core's `Source` in ring 3 — the reels behind an EDL,
// read at an offset (reader.rs) and demuxed ONCE each (demux_core; a run takes a `Demuxer::share`, one parse), the
// pictures decoded by the app's ONE codec match (`media::VDec::decode_pic`), the sound by audio_core's container door
// (`container::open_demuxed` + its own seek, which primes the decoder itself), the title cards drawn by font_core over
// DejaVu off the volume (the font8x8 grid when none is staged). The image sequences are seq.rs's. The arithmetic of the index is the host's (handlers/stria nle.rs `Sources`) and the kernel
// Player's (vplay.rs `Reels`): whole ticks with 1 µs of slack; a keyframe before `origin + t`.

use alloc::boxed::Box;
use alloc::string::String;
use alloc::sync::Arc;
use alloc::vec::Vec;
use core::sync::atomic::{AtomicBool, AtomicU64, Ordering::Relaxed};

use demux_core::{Damage, Demuxer, Track};
use timeline_core::render::{NOT_YET, AudioFacts, AudioRun, Error, Event, Facts, Picture, Source, VideoFacts, VideoRun};
use timeline_core::{Kind, SourceId, SourceIndex, Timebase, Timeline, TitleStyle};

use crate::budget::words::{self, LeftOut, Cause};
use crate::media::{self, Planes, VDec, Waiting};
use crate::reader::{seek, table_cost, FileAt, Found, Given};
use super::seq::{Decoded, File, Seq};
use crate::desk::{Desk, Got, Seat, Work};
use crate::Line;

/// A picture the core holds: the planes behind one `Rc`, so `peeked` / `last` clones never copy them, and the time it is
/// shown at (its own, or a damaged packet's it stands for).
#[derive(Clone)]
pub struct Pic {
    planes: Arc<Planes>,
    pts_ns: i64,
}

/// STRIAEDLBADPKT: the damaged packets the runs met and went on from, counted across every run; the first three are said.
/// SR10635: and how many of them were not damaged but refused for what they would take.
#[derive(Clone, Default)]
pub struct Damaged {
    all: Arc<AtomicU64>,
    large: Arc<AtomicU64>,
    /// Of a kind no decoder here has, or for a reason that is not known.
    other: Arc<AtomicU64>,
    /// The clips no decoder here takes, a run each.
    grey: Arc<AtomicU64>,
    /// The clips whose sound was given up as damaged before its end.
    cut: Arc<AtomicU64>,
    /// A run went past damage that its demuxer passed over (SR10603): how much of the edit that was, nobody knows.
    skipped: Arc<AtomicBool>,
}

impl Damaged {
    pub fn count(&self) -> u64 {
        self.all.load(Relaxed)
    }
    /// What a person is told of them (budget.rs `words`).
    fn left(&self) -> LeftOut {
        let (n, large, other) = (self.count(), self.large.load(Relaxed), self.other.load(Relaxed));
        let why = match (large, other) {
            (0, 0) => Cause::Damaged,
            (_, 0) if large == n => Cause::Large,
            _ => Cause::Mixed,
        };
        LeftOut { n, why, grey: self.grey.load(Relaxed) > 0, cut: self.cut.load(Relaxed) > 0, skipped: self.skipped.load(Relaxed) }
    }
    /// `way`: the damage record of a run's own reader, asked after each thing it read.
    fn went(&self, way: &Option<Damage>) {
        if way.as_ref().is_some_and(Damage::here) {
            self.skipped.store(true, Relaxed);
        }
    }
    /// A sequence's file that did not decode: why is only in words.
    fn file(&self) {
        self.other.fetch_add(1, Relaxed);
        self.all.fetch_add(1, Relaxed);
    }
    fn refused(&self, pts_ns: Option<i64>, e: &media::Refused) {
        self.large.fetch_add(e.large as u64, Relaxed);
        self.other.fetch_add((e.unsupported && !e.large) as u64, Relaxed);
        self.note(b"picture", pts_ns, &e.why);
    }
    /// Sound that is silent since it was given up, by the block.
    fn silent(&self, blocks: usize) {
        self.all.fetch_add(blocks as u64, Relaxed);
    }
    fn note(&self, half: &[u8], pts_ns: Option<i64>, why: &str) {
        let n = self.all.fetch_add(1, Relaxed) + 1;
        if n <= 3 {
            let mut l = Line::new(b":: STRIA: edl decode error half=");
            l.put(half).put(b" src_ms=");
            match pts_ns {
                Some(p) => l.dec(p / 1_000_000),
                None => l.put(b"-"),
            };
            l.put(b" ").put(crate::ui::fit(why, 80).as_bytes()).put(b" ::");
            l.wire();
        }
    }
}

impl Picture for Pic {
    fn pts_ns(&self) -> i64 {
        self.pts_ns
    }
    fn size(&self) -> (u32, u32) {
        (self.planes.w, self.planes.h)
    }
    /// The class cost of its planes plus the `Arc` box: a picture held twice is counted twice (over, never under).
    fn bytes(&self) -> usize {
        self.planes.bytes()
    }
    fn rgba_into(&self, out: &mut [u8]) {
        self.planes.rgba_into(out)
    }
}

/// A reel's video stream: its track index, the track, its origin (min pts, ns) and one picture's cost.
pub struct VInfo {
    pub i: usize,
    pub track: Track,
    pub origin: i64,
    pub pic_bytes: usize,
}

/// A reel's audio stream: its track index, origin (ns), rate, channels, pre-roll (frames at `rate`) and whether
/// audio_core plays its codec in this container.
pub struct AInfo {
    pub i: usize,
    pub origin: i64,
    pub rate: u32,
    pub channels: u16,
    pub preroll: u32,
    pub plays: bool,
}

/// One movie reel: its file, opened and demuxed once, read as it plays (reader.rs).
pub struct Reel {
    pub id: SourceId,
    pub name: String,
    /// The file the reel resolved to (`<dir>/<reel>.MP4|.WEBM|.MKV|.WAV`, the first that exists).
    pub path: String,
    /// What it takes before any picture is decoded: `Found::cost` and its own sample table (0 for a shared reel; the runs' are `Player::open`'s).
    pub cost: usize,
    pub demux: Demuxer,
    pub video: Option<VInfo>,
    pub audio: Option<AInfo>,
    said_stand_in: Arc<AtomicBool>,
    /// The file read at an offset (`None`: held whole): its first fault.
    file: Option<Arc<FileAt>>,
}

/// The reels behind one EDL: the source the renderer reads.
pub struct Reels {
    pub tb: Timebase,
    pub reels: Vec<Reel>,
    pub seqs: Vec<Seq>,
    pub titles: Option<Titles>,
    /// Since the edit was last started ([`Reels::anew`]).
    pub damaged: Damaged,
    /// What the editor's small pictures met: on the wire, and in nobody's sentence.
    aside: Damaged,
    /// Where the pictures are decoded, once the edit is admitted ([`Reels::staff`]).
    desk: Option<Desk<Task>>,
    /// The sequence files asked for.
    files: Vec<(SourceId, u64, Seat<Task>)>,
}

/// The most sequence files asked for at once: a clip's, the one's it dissolves from, two layers', and one to spare.
const FILES: usize = 5;

/// Why a reel did not open (the open line's `reason=` and the window's words).
pub struct OpenErr {
    pub reason: String,
    pub say: String,
}

pub(super) fn err(reason: String, say: String) -> OpenErr {
    OpenErr { reason, say }
}

/// The track's earliest presentation time (ns); a table that would not read is the refusal, never 0.
fn origin(d: &Demuxer, i: usize) -> Result<i64, demux_core::Error> {
    Ok(d.first_pts(i)?.map_or(0, |p| d.tracks()[i].timebase.to_ns(p)))
}

/// A file of the edit that failed: a lack of memory is not the file's fault (DEMUXSIZE SR10603).
fn failed(why: demux_core::Why, text: String) -> Error {
    match why {
        demux_core::Why::Memory => Error::Room { what: "file", need: 0, free: 0 },
        _ => Error::Demux(text),
    }
}

fn sound_failed(e: audio_core::Error) -> Error {
    match audio_core::container::why(&e) {
        w @ (demux_core::Why::Memory | demux_core::Why::Unread) => failed(w, alloc::format!("{}", e)),
        _ => Error::Decode(alloc::format!("{:?}", e)),
    }
}

/// Nanoseconds of `k` frames at `rate` (floor).
fn ns_of(k: u64, rate: u32) -> i64 {
    (k as i128 * 1_000_000_000 / rate.max(1) as i128) as i64
}

/// The codec's worst-case pre-roll in frames at its own rate (DESIGN R2.2's table; CONTRACT-ONLY, R3.7: audio_core's
/// seeks prime themselves, so no sample the renderer asks for depends on it).
fn preroll(d: &Demuxer, t: &Track) -> u32 {
    use demux_core::Codec;
    match t.codec {
        Codec::Vorbis => audio_core::container::xiph_split(&t.config).and_then(|h| h.first().and_then(|id| id.get(28).copied())).map_or(0, |b| (1u32 << (b >> 4)) / 2),
        Codec::Opus => audio_core::opus::OpusHead::parse(&t.config).map_or(0, |h| ((3840 + h.pre_skip as u64) * t.sample_rate.max(1) as u64 / 48_000) as u32),
        Codec::Aac => audio_core::aac::Asc::parse(&t.config).map_or(1024, |a| if a.sbr { 2048 } else { 1024 }),
        Codec::Mp3 => {
            let i = d.track_index(t.id);
            let first = i.and_then(|i| d.sample(i, 0).ok().flatten()).and_then(|s| {
                let mut b = Vec::new();
                d.read_sample(&s, &mut b).ok().map(|_| b)
            });
            first
                .filter(|b| b.len() >= 4)
                .and_then(|b| audio_core::mp3::Header::parse(u32::from_be_bytes([b[0], b[1], b[2], b[3]])))
                .map_or(2 * 1152, |h| 2 * h.samples() as u32)
        }
        _ => 0,
    }
}

impl Reels {
    /// The reels of `tl`, beside the EDL at `dir`; `given` is a reel file already read and demuxed by the caller
    /// (`reader::Given`: the self-test's one read of its reel), shared rather than read twice.
    /// `room`: the open's room (budget.rs). STRIAHOME review condition 4: what each reel takes (`Found::cost`: a cursor and the kept blocks;
    /// its class too where the kernel makes it be held whole) is admitted against it, summed, BEFORE the reel is read, so a multi-reel EDL is refused by name (`over-room`) rather than met
    /// by x86's APPFAULT kill or an oom. A stated size is the core's to judge (RENDERGUARD SR1400, `play::guard_probe`);
    /// `media::pic_cost` here is checked (an overflow is `usize::MAX`, over any room).
    pub fn load(tl: &Timeline, dir: &str, given: Option<Given>, room: usize) -> Result<Reels, OpenErr> {
        let mut reels = Reels { tb: tl.tb, reels: Vec::new(), seqs: Vec::new(), titles: None, damaged: Damaged::default(), aside: Damaged::default(), desk: None, files: Vec::new() };
        let mut files = 0usize; // the reels opened so far, by cost
        for s in &tl.sources {
            if s.title.is_some() {
                continue; // a title is no file: `title` draws it
            }
            if s.seq_path.is_some() {
                reels.seqs.extend(Seq::open(s, dir, tl.tb)?);
                continue;
            }
            let mut codes = alloc::string::String::new(); // each probe's refusal, for the reason line
            let found = [".MP4", ".WEBM", ".MKV", ".WAV"].iter().map(|x| alloc::format!("{}/{}{}", dir, s.reel, x)).find(|p| match crate::sys::stat_size(p.as_bytes()) {
                Ok(_) => true,
                Err(e) => { codes.push_str(&alloc::format!("{}{}", if codes.is_empty() { "" } else { "," }, e)); false }
            });
            let Some(path) = found else {
                if let Some(q) = Seq::open(s, dir, tl.tb)? {
                    reels.seqs.push(q);
                    continue;
                }
                return Err(err(alloc::format!("reel-missing reel={} codes={}", s.reel, codes), alloc::format!("There is no file for reel {} beside this edit.", s.reel)));
            };
            let (demux, cost, file) = match given.filter(|g| g.0 == path) {
                Some((_, d, f)) => (d.share(), 0, f.cloned()),
                None => {
                    // condition 4: this reel's cost against the room, with the reels already open, before reading it
                    let over = |need: usize| err(
                        alloc::format!("over-room reel={} need_kib={} room_kib={}", s.reel, need / 1024, room / 1024),
                        String::from(words::EDIT_ROOM),
                    );
                    let unread = |e: i64| if e == una_abi::E2BIG {
                        // the film's words for the same cap (main.rs `Session::open`)
                        err(alloc::format!("over-file-cap reel={} cap_kib={}", s.reel, crate::FILE_CAP / 1024), alloc::format!("{}: {}", path, words::OPEN_LONG))
                    } else {
                        err(alloc::format!("reel-read reel={} code={}", s.reel, e), alloc::format!("{}: {}", path, words::OPEN_READ))
                    };
                    let found = Found::new(&path).map_err(unread)?;
                    let cost = found.cost();
                    let need = files.saturating_add(cost);
                    if need > room {
                        return Err(over(need));
                    }
                    let src = found.open().map_err(unread)?;
                    let file = src.file.clone();
                    let bad = |e: demux_core::Error| err(alloc::format!("reel-demux reel={} ({})", s.reel, e), alloc::format!("{}: {}", path, crate::reader::say(file.as_deref(), &e)));
                    let mut d = src.demux(room, true).map_err(bad)?;
                    media::open_colour(&mut d).map_err(bad)?;
                    // the reel's own table stays; the audio probe below opens (and drops) one share and one sound
                    let probed = files.saturating_add(cost).saturating_add(table_cost(&d, 2, 1));
                    if probed > room {
                        return Err(over(probed));
                    }
                    let cost = cost.saturating_add(table_cost(&d, 1, 0));
                    files = files.saturating_add(cost);
                    (d, cost, src.file)
                }
            };
            let table = |e: demux_core::Error| err(alloc::format!("reel-table reel={} ({})", s.reel, e), alloc::format!("{}: {}", path, crate::reader::say(file.as_deref(), &e)));
            let video = match demux.video_track().and_then(|t| demux.track_index(t.id).map(|i| (i, t.clone()))) {
                Some((i, t)) => {
                    let o = origin(&demux, i).map_err(table)?;
                    Some(VInfo { pic_bytes: media::pic_cost(&t.codec, &t.config, t.width, t.height), i, track: t, origin: o })
                }
                None => None,
            };
            let audio = match demux.audio_track().and_then(|t| demux.track_index(t.id).map(|i| (i, t.clone()))) {
                Some((i, t)) => {
                    let plays = audio_core::container::plays(demux.format(), &t.codec);
                    // rate and channels from audio_core's own view of the stream (one probe open, dropped), else the container's: but
                    // where the probe had no memory those may be half the real ones, and the reel is refused for that
                    let (rate, channels) = match plays.then(|| audio_core::container::open_demuxed(demux.share())) {
                        Some(Ok(src)) => (src.info().rate, src.info().channels),
                        Some(Err(e)) if audio_core::container::why(&e) == demux_core::Why::Memory => {
                            return Err(err(alloc::format!("reel-sound reel={} ({})", s.reel, e), String::from(words::EDIT_ROOM)));
                        }
                        _ => (t.sample_rate, t.channels),
                    };
                    Some(AInfo { i, origin: origin(&demux, i).map_err(table)?, rate, channels, preroll: preroll(&demux, &t), plays })
                }
                None => None,
            };
            let mut l = Line::new(b":: STRIA: edl reel ");
            l.put(s.reel.as_bytes()).put(b" path=").put(path.as_bytes()).put(b" v=").put(video.as_ref().map_or("none", |v| media::tok(&v.track.codec)).as_bytes());
            l.put(b" a=").put(demux.audio_track().map_or("none", |t| media::tok(&t.codec)).as_bytes()).put(b" ::");
            l.wire();
            reels.reels.push(Reel { id: s.id, name: s.reel.clone(), path, cost, demux, video, audio, said_stand_in: Arc::default(), file });
        }
        // the probes above answer a failed read with the container's figures (an SBR stream's rate is then half the real
        // one, and `open_audio` keeps it): any fault met while loading refuses the reel by name
        for r in &reels.reels {
            let code = r.file.as_ref().map_or(0, |f| f.fault());
            if code != 0 {
                return Err(err(alloc::format!("reel-read reel={} code={}", r.name, code), alloc::format!("{}: {}", r.path, words::OPEN_READ)));
            }
        }
        Ok(reels)
    }

    /// The edit is admitted: its worker. `false`: there is no thread for it.
    pub fn staff(&mut self) -> bool {
        self.desk = Desk::new();
        self.desk.is_some()
    }
    /// The edit starts, or starts from another place: what is left out is counted from here. A run given up counts on by itself.
    /// A sequence's file known bad is tried again, and counted again.
    pub fn anew(&mut self) {
        self.damaged = Damaged::default();
        self.seqs.iter_mut().for_each(Seq::forget);
    }
    /// A pass of the window's loop begins (desk.rs).
    pub fn pass(&self) {
        self.desk.iter().for_each(Desk::pass);
    }
    /// Whoever asks for a picture waits for it, until the next [`Self::pass`].
    pub fn offline(&self) {
        self.desk.iter().for_each(Desk::offline);
    }
    /// Until the decoders given up are gone.
    pub fn settle(&mut self) {
        self.files.clear();
        self.desk.iter().for_each(Desk::settle);
    }
    /// The step on screen is whole: a file asked for and not shown is not wanted any more.
    pub fn stepped(&mut self) {
        self.files.clear();
    }

    /// A run of `src` from the keyframe at `key_ns`. `low`: after everything the player asks for.
    pub fn clip(&self, src: SourceId, key_ns: i64, low: bool) -> Result<VRun, Error> {
        let desk = self.desk.as_ref().ok_or(Error::NoSource(src))?;
        let r = self.get(src).ok_or(Error::NoSource(src))?;
        let v = r.video.as_ref().ok_or(Error::NoStream(src, Kind::Video))?;
        let none = Arc::new(AtomicBool::new(false));
        let (size, origin) = ((v.track.width, v.track.height), v.origin);
        let dmx = r.demux.share();
        let film = Film {
            way: dmx.damage(),
            dmx,
            track: v.track.clone(),
            name: r.name.clone(),
            from: Some((v.i, v.origin.saturating_add(key_ns))),
            dec: None,
            none: none.clone(),
            said: r.said_stand_in.clone(),
            origin,
            drained: false,
            held: None,
            told_to: i64::MIN,
            shown_to: i64::MIN,
            damaged: if low { self.aside.clone() } else { self.damaged.clone() },
        };
        Ok(VRun { seat: desk.seat(Task::Film(film), low), src, size, origin, none })
    }

    /// Sequence `src`'s file `n`, at a seat of its own.
    pub fn file(&self, src: SourceId, n: u64, low: bool) -> Result<Seat<Task>, Error> {
        let desk = self.desk.as_ref().ok_or(Error::NoSource(src))?;
        Ok(desk.seat(Task::File(self.seq(src).ok_or(Error::NoSource(src))?.file(n)), low))
    }

    /// What the edit was played without since [`Self::anew`]: what its decoders left out, and what its runs' demuxers passed over.
    pub fn left(&self) -> LeftOut {
        self.damaged.left()
    }

    /// Reel `id`'s film ends before its file does: a recording of another kind begins there. Known once a reader met it.
    pub fn ends_early(&self, id: SourceId) -> bool {
        self.get(id).and_then(|r| r.demux.damage()).is_some_and(|d| d.other_kind())
    }

    /// The program's glyphs, read on the first ask.
    pub fn titles(&mut self) -> &mut Titles {
        self.titles.get_or_insert_with(Titles::load)
    }

    pub fn get(&self, id: SourceId) -> Option<&Reel> {
        self.reels.iter().find(|r| r.id == id)
    }
    pub fn seq(&self, id: SourceId) -> Option<&Seq> {
        self.seqs.iter().find(|q| q.id == id)
    }
    fn seq_mut(&mut self, id: SourceId) -> Option<&mut Seq> {
        self.seqs.iter_mut().find(|q| q.id == id)
    }
    /// The model's rates and hole policies, and the bytes `spare` the sequences' kept pictures share.
    pub fn sync(&mut self, tl: &Timeline, spare: usize) {
        let each = (spare / self.seqs.len().max(1)).min(super::seq::KEPT_BYTES);
        for q in &mut self.seqs {
            if let Some(s) = tl.source(q.id) {
                q.sync(s, tl.tb);
            }
            q.cap(each);
        }
    }
    /// The picture reels, as the admission counts them: `(w, h, bytes a pixel its decoder holds, one picture)`. A sequence's
    /// decoder is a file read whole and its picture made.
    pub fn pictures(&self) -> Vec<(u32, u32, usize, usize)> {
        let films = self.reels.iter().filter_map(|r| r.video.as_ref()).map(|v| (v.track.width, v.track.height, media::bytes_per_px(&v.track.codec), v.pic_bytes));
        films.chain(self.seqs.iter().map(|q| (q.w, q.h, 8, crate::budget::class(q.w as usize * q.h as usize * 4)))).collect()
    }
    /// Reel `id`'s picture size.
    pub fn size(&self, id: SourceId) -> Option<(u32, u32)> {
        self.seq(id).map(|q| (q.w, q.h)).or_else(|| self.get(id)?.video.as_ref().map(|v| (v.track.width, v.track.height)))
    }
}

// SOURCEINDEX-ONE (LEDGER SR1401): demux_core's ONE answer over a demuxed reel (`key`), which the host's `Sources` calls
// too; the face keeps its stream map and origins. (STRIAHOME's kept copy of this arithmetic is deleted.)
impl SourceIndex for Reels {
    fn duration(&self, src: SourceId) -> Option<i64> {
        if let Some(q) = self.seq(src) {
            return Some(q.ticks());
        }
        let r = self.get(src)?;
        let tracks: Vec<usize> = [r.video.as_ref().map(|v| v.i), r.audio.as_ref().map(|a| a.i)].into_iter().flatten().collect();
        Some(demux_core::key::whole_ticks(self.tb, demux_core::key::duration_ns(&r.demux, &tracks)?))
    }
    fn keyframe_ns(&self, src: SourceId, kind: Kind, t_ns: i64) -> Option<i64> {
        let r = self.get(src)?;
        let (i, o) = match kind {
            Kind::Video => r.video.as_ref().map(|v| (v.i, v.origin))?,
            Kind::Audio => r.audio.as_ref().map(|a| (a.i, a.origin))?,
        };
        demux_core::key::keyframe_ns(&r.demux, i, o + t_ns).map(|p| p - o)
    }
}

/// CODECSIZE (SR10639): what the edit's worker does (desk.rs).
pub enum Task {
    Film(Film),
    File(File),
}

/// And what comes of it: a run's next picture, or a file's picture and the stamp it had.
pub enum Made {
    Film(Result<Option<Pic>, Error>),
    File(Result<Decoded, Error>),
}

impl Work for Task {
    type Out = Made;
    fn next(&mut self) -> Made {
        match self {
            Task::Film(f) => Made::Film(f.pull()),
            Task::File(f) => Made::File(f.read()),
        }
    }
}

/// The core's "not yet" for reel `src` (timeline_core render.rs `NOT_YET`): the step waits, and the next pass asks again.
fn not_yet(src: SourceId) -> Error {
    Error::Growing { src, what: NOT_YET }
}

/// What a person ended while it waited for a picture (an export): the caller asks the events why.
fn left() -> Error {
    Error::Decode(String::from("stopped"))
}

/// One video decode run from a keyframe: the window's end of it. Dropped, its decoder stops and goes.
pub struct VRun {
    seat: Seat<Task>,
    src: SourceId,
    size: (u32, u32),
    origin: i64,
    /// No decoder here takes the track: it is grey.
    none: Arc<AtomicBool>,
}

impl VideoRun for VRun {
    type Pic = Pic;
    fn pull(&mut self) -> Result<Option<Pic>, Error> {
        match self.seat.next() {
            Got::Ready(Made::Film(r)) => r,
            Got::Ready(Made::File(_)) | Got::Left => Err(left()),
            Got::Wait => Err(not_yet(self.src)),
        }
    }
    fn track_size(&self) -> (u32, u32) {
        self.size
    }
    fn origin_ns(&self) -> i64 {
        self.origin
    }
    fn stood_in(&self) -> bool {
        self.none.load(Relaxed)
    }
}

/// The worker's end: the reel's cursor and the decoder, opened at the first picture asked for (by then the decoder given up
/// before it is gone).
pub struct Film {
    dmx: Demuxer,
    way: Option<Damage>,
    track: Track,
    name: String,
    /// The stream to go to and the time there, until it is there.
    from: Option<(usize, i64)>,
    dec: Option<VDec>,
    none: Arc<AtomicBool>,
    said: Arc<AtomicBool>,
    origin: i64,
    drained: bool,
    /// The last picture handed out: what a damaged packet shows again (`play::sums` counts it).
    held: Option<Arc<Planes>>,
    /// SR10967: the greatest time a packet had, and the last one handed out: a film may end in a sample with no picture.
    told_to: i64,
    shown_to: i64,
    damaged: Damaged,
}

impl Film {
    /// At the keyframe, with its decoder.
    fn open(&mut self) -> Result<(), Error> {
        let Some((i, at)) = self.from else { return Ok(()) };
        seek(&mut self.dmx, i, at).map_err(|e| failed(e.why(), alloc::format!("{}", e)))?;
        self.from = None;
        match VDec::new(&self.track) {
            Ok(mut d) => {
                d.hold();
                self.dec = Some(d);
            }
            Err(why) => {
                self.none.store(true, Relaxed);
                self.damaged.grey.fetch_add(1, Relaxed); // the whole clip
                if !self.said.swap(true, Relaxed) {
                    Line::new(b":: STRIA: edl standin reel=").put(self.name.as_bytes()).put(b" why=").put(crate::ui::fit(&why, 80).as_bytes()).put(b" ::").wire();
                }
            }
        }
        Ok(())
    }
    fn hand(&mut self, p: Planes) -> Pic {
        let pts_ns = p.pts_ns;
        let planes = Arc::new(p);
        self.held = Some(planes.clone());
        self.shown_to = self.shown_to.max(pts_ns);
        Pic { planes, pts_ns }
    }
    /// STRIAEDLBADPKT: a packet at `pts` that did not decode is the last picture again, at its time, so the edit holds it
    /// and goes on, to the reel's end if need be; mid-grey when the run has shown none yet.
    fn hold(&mut self, pts: i64) -> Pic {
        match &self.held {
            Some(p) => {
                self.shown_to = self.shown_to.max(pts);
                Pic { planes: p.clone(), pts_ns: pts }
            }
            None => self.hand(Planes::grey(self.track.width.max(1), self.track.height.max(1), pts)),
        }
    }
    fn pull(&mut self) -> Result<Option<Pic>, Error> {
        self.open()?;
        loop {
            // what H.264 has ready, and its lost pictures' times, in order
            match self.dec.as_mut().map_or(Ok(None), |d| d.waiting(self.drained)) {
                Ok(Some(Waiting::Picture(p))) => return Ok(Some(self.hand(p))),
                Ok(Some(Waiting::Held(at))) => return Ok(Some(self.hold(at))),
                // its last sample has no picture: the last one stands to the film's end
                Ok(None) if self.drained && self.held.is_some() && self.shown_to < self.told_to => return Ok(Some(self.hold(self.told_to))),
                Ok(None) if self.drained => return Ok(None),
                Ok(None) => {}
                Err(e) => {
                    self.damaged.refused(None, &e); // no memory for that one
                    continue;
                }
            }
            // a read fault is the run's error (`edl stop`), never its end
            let p = self.dmx.try_next_packet().map_err(|e| failed(e.why(), alloc::format!("{}", e)))?;
            self.damaged.went(&self.way);
            let Some(p) = p else {
                // the track's end: one empty call has a reordering decoder give out the pictures it holds (H.264)
                self.drained = true;
                if let Some(dec) = self.dec.as_mut() {
                    match dec.decode_pic(&[], 0) {
                        Ok(Some(pl)) => return Ok(Some(self.hand(pl))),
                        Ok(None) => {}
                        Err(e) if e.stopped => {}
                        Err(e) => self.damaged.refused(None, &e),
                    }
                    if let Some(why) = dec.take_loss() {
                        self.damaged.note(b"picture", None, &why);
                    }
                }
                continue;
            };
            if p.track != self.track.id {
                continue;
            }
            let pts = self.track.to_ns(p.pts);
            self.told_to = self.told_to.max(pts);
            // `next_packet` hands the payload with the track's `frame_prefix` already in front (demux_core packet_at)
            let Some(dec) = self.dec.as_mut() else { return Ok(Some(self.hold(pts))) };
            dec.packet(p.keyframe);
            let r = dec.decode_pic(&p.data, pts);
            // the film goes on over it (H.264), and this is what it cost
            if let Some(why) = dec.take_loss() {
                self.damaged.note(b"picture", Some(pts - self.origin), &why);
            }
            match r {
                Ok(Some(pl)) => return Ok(Some(self.hand(pl))),
                Ok(None) => {}
                // stopped: the clip was given up, so nobody sees this, and nothing is damaged
                Err(e) if e.stopped => return Ok(Some(self.hold(pts))),
                Err(e) => {
                    self.damaged.refused(Some(pts - self.origin), &e);
                    if !dec.owe(pts) {
                        return Ok(Some(self.hold(pts)));
                    }
                }
            }
        }
    }
}

/// One audio decode run from a sync point: audio_core's blocks as interleaved `f32`, a block cut to fit the core's
/// buffer continuing with no pts. A stand-in (no decoder for the codec) plays silence from the origin.
pub struct ARun {
    src: Option<Box<dyn audio_core::Source>>,
    way: Option<Damage>,
    pcm: audio_core::Pcm,
    origin: i64,
    rate: u32,
    ch: usize,
    first: Option<i64>,
    rest: Vec<f32>,
    damaged: Damaged,
    /// The last good block's frames: what a damaged one is silent for; the damaged ones in a row.
    block: usize,
    bad: u32,
    /// The frames of silence since it was given up that are not a whole block yet.
    silent: usize,
}

/// The damaged blocks in a row after which a clip's sound is silent to its end: a PCM unit that cannot be cut out is not
/// moved past, so trying on would never end.
const BAD_MAX: u32 = 8;

impl AudioRun for ARun {
    fn rate(&self) -> u32 {
        self.rate
    }
    fn origin_ns(&self) -> i64 {
        self.origin
    }
    fn channels(&self) -> u16 {
        self.ch.max(1) as u16 // the count `read` hands, the decoder's WAVE order
    }
    fn read(&mut self, out: &mut [f32]) -> Result<Option<(Option<i64>, usize)>, Error> {
        let ch = self.ch.max(1);
        if !self.rest.is_empty() {
            let k = (out.len() / ch).min(self.rest.len() / ch);
            out[..k * ch].copy_from_slice(&self.rest[..k * ch]);
            self.rest.drain(..k * ch);
            return Ok(Some((None, k)));
        }
        loop {
            let Some(src) = self.src.as_mut() else {
                // the stand-in, or sound that stopped decoding: silence, a first block at
                // the run's first time
                let k = out.len() / ch;
                out[..k * ch].fill(0.0);
                if self.bad >= BAD_MAX {
                    // each block of it is left out as the ones before were (C67)
                    self.silent += k;
                    self.damaged.silent(self.silent / self.block.max(1));
                    self.silent %= self.block.max(1);
                }
                return Ok(Some((self.first.take(), k)));
            };
            let mut n = 0;
            let r = src.block(&mut self.pcm);
            self.damaged.went(&self.way);
            match r {
                Ok(false) => return Ok(None),
                Ok(true) if self.pcm.frames == 0 => continue,
                Ok(true) => n = self.pcm.frames,
                // the file, or the memory for it, not a packet
                Err(e) if !matches!(audio_core::container::why(&e), demux_core::Why::Damaged | demux_core::Why::Kind) => return Err(failed(audio_core::container::why(&e), alloc::format!("{}", e))),
                // STRIAEDLBADPKT: past audio_core's own concealing, a block that does not decode is silence for as long as
                // the last good one, and the next is tried
                Err(e) => {
                    self.damaged.note(b"sound", None, &alloc::format!("{}", e));
                    self.bad += 1;
                    if self.bad >= BAD_MAX {
                        self.src = None;
                        self.damaged.cut.fetch_add(1, Relaxed);
                        continue;
                    }
                }
            }
            let good = n > 0;
            if good {
                (self.block, self.bad) = (n, 0);
            } else {
                n = self.block;
            }
            // STRIAHOME-PCMF32 (review condition 6(a); QUEUE STRIAPCMF32): a copy of audio_core's `Pcm::get_f32` (audio_core
            // lib.rs:181, private: float as is, integer over 2^(bits-1)) — it already differs (`bits.max(1)`); delete
            // when audio_core makes its own public. Its fields are public.
            let p = &self.pcm;
            let scale = if p.float { 1.0 } else { (1u64 << (p.bits.clamp(1, 32) - 1)) as f32 };
            let mut all = Vec::with_capacity(n * ch);
            if !good {
                all.resize(n * ch, 0.0);
            }
            let mut short = false;
            for i in 0..if good { n } else { 0 } {
                for c in 0..ch {
                    // review condition 5: a block with fewer channels (or frames) than the run was opened with is
                    // damaged sound, handed with zeros where a sample is missing, never an index panic
                    let x = if p.float { p.flt.get(c).and_then(|v| v.get(i)).copied() } else { p.int.get(c).and_then(|v| v.get(i)).map(|&x| x as f32 / scale) };
                    short |= x.is_none();
                    all.push(x.unwrap_or(0.0));
                }
            }
            if short {
                self.damaged.note(b"sound", None, &alloc::format!("block channels/frames short: want {}x{}", ch, n));
            }
            let k = (out.len() / ch).min(n);
            out[..k * ch].copy_from_slice(&all[..k * ch]);
            self.rest = all.split_off(k * ch);
            return Ok(Some((self.first.take(), k)));
        }
    }
    fn stood_in(&self) -> bool {
        self.src.is_none() && self.bad < BAD_MAX // sound given up as damaged is not of a kind Stria cannot play
    }
}

impl Source for Reels {
    type V = VRun;
    type A = ARun;
    fn facts(&self, _tl: &Timeline, src: SourceId) -> Option<Facts> {
        if let Some(q) = self.seq(src) {
            return Some(Facts { video: None, audio: None, seq: Some(q.facts()) });
        }
        let r = self.get(src)?;
        let video = r.video.as_ref().map(|v| VideoFacts { w: v.track.width, h: v.track.height, origin_ns: v.origin, pic_bytes: v.pic_bytes });
        let audio = r.audio.as_ref().map(|a| AudioFacts { rate: a.rate, channels: a.channels, origin_ns: a.origin, preroll: a.preroll });
        Some(Facts { video, audio, seq: None })
    }
    fn open_video(&mut self, src: SourceId, key_ns: i64, _proxy: bool) -> Result<VRun, Error> {
        self.clip(src, key_ns, false)
    }
    fn open_audio(&mut self, src: SourceId, key_ns: i64, _channels: u16) -> Result<ARun, Error> {
        // STRIA-CHANNEL-MAP (SR1393): `_channels` is the project's count, a hint only — the render core maps the reel's
        // own count (mono / stereo / 5.1) itself, so no refusal on it here
        let r = self.get(src).ok_or(Error::NoSource(src))?;
        let a = r.audio.as_ref().ok_or(Error::NoStream(src, Kind::Audio))?;
        let (origin, rate, mut ch) = (a.origin, a.rate, a.channels as usize);
        if !a.plays {
            return Ok(ARun { src: None, way: None, pcm: audio_core::Pcm::default(), origin, rate, ch, first: Some(origin), rest: Vec::new(), damaged: self.damaged.clone(), block: 1024, bad: 0, silent: 0 });
        }
        let d = r.demux.share();
        let way = d.damage();
        let mut s = audio_core::container::open_demuxed(d).map_err(sound_failed)?;
        ch = (s.info().channels as usize).max(1); // what the decoder delivers (`channels()`), not what the container said
        // audio_core's own seek (it primes the decoder itself); never `Decoder::seek`, which drops to a ms target: the core
        // places samples by pts and discards what lies before the frame it wants
        let first = match s.seek(timeline_core::render::samples(key_ns, rate).max(0) as u64) {
            Ok(Some(p)) => origin + ns_of(p.sample, rate),
            Ok(None) => origin,
            Err(e) => return Err(sound_failed(e)),
        };
        Ok(ARun { src: Some(s), way, pcm: audio_core::Pcm::default(), origin, rate, ch, first: Some(first), rest: Vec::new(), damaged: self.damaged.clone(), block: 1024, bad: 0, silent: 0 })
    }
    fn title(&mut self, text: &str, style: &TitleStyle, w: u32, h: u32) -> timeline_core::view::Still {
        self.titles().card(text, style, w, h)
    }
    fn seq_usable(&self, src: SourceId, n: u64) -> bool {
        self.seq(src).is_some_and(|q| !q.skipped(n) && q.exists(n))
    }
    fn seq_exists(&self, src: SourceId, n: u64) -> bool {
        self.seq(src).is_some_and(|q| q.exists(n))
    }
    fn seq_skipped(&self, src: SourceId, n: u64) -> bool {
        self.seq(src).is_some_and(|q| q.skipped(n))
    }
    fn seq_skip(&mut self, src: SourceId, n: u64, e: &Error) -> bool {
        let new = self.seq_mut(src).is_some_and(|q| q.skip(n, e));
        if new {
            self.damaged.file();
        }
        new
    }
    fn seq_kept(&mut self, src: SourceId, n: u64, _: usize) -> Option<(u32, u32, Vec<u8>)> {
        self.seq_mut(src)?.kept(n)
    }
    fn seq_read(&mut self, src: SourceId, n: u64, _: usize) -> Result<(u32, u32, Vec<u8>), Error> {
        let i = match self.files.iter().position(|f| (f.0, f.1) == (src, n)) {
            Some(i) => i,
            None => {
                if self.files.len() == FILES {
                    self.files.remove(0);
                }
                let seat = self.file(src, n, false)?;
                self.files.push((src, n, seat));
                self.files.len() - 1
            }
        };
        let r = match self.files[i].2.next() {
            Got::Wait => return Err(not_yet(src)),
            Got::Ready(Made::File(r)) => r,
            Got::Ready(Made::Film(_)) | Got::Left => Err(left()),
        };
        self.files.remove(i);
        let d = r?;
        self.seq_mut(src).ok_or(Error::NoSource(src))?.keep(n, &d);
        Ok((d.w, d.h, d.rgba))
    }
    fn event(&mut self, e: Event) {
        match e {
            Event::StandIn(_) => {} // named once per reel at the run's open (`open_video`)
            Event::Size { src, from, to, fit, adopted, switch } => {
                let name = self.get(src).map_or("?", |r| r.name.as_str());
                let mut l = Line::new(b":: STRIA: edl size reel=");
                l.put(name.as_bytes()).put(b" ").dec(from.0 as i64).put(b"x").dec(from.1 as i64).put(b"->").dec(to.0 as i64).put(b"x").dec(to.1 as i64);
                l.put(b" fit=").put(if adopted { b"adopted" as &[u8] } else { fit.name().as_bytes() }).put(b" switch=").dec(switch as i64).put(b" ::");
                l.wire();
            }
        }
    }
}

// ---- title cards ------------------------------------------------------------------------------------------------

/// Where the builder stages the faces (user-lumen txt.rs's dirs) and the face a card is drawn with.
const FONT_DIRS: [&str; 2] = ["/system/fonts/", "/boot/system/fonts/"];
const FACE: &str = "DejaVuSans.ttf";
/// A face larger than this is refused (DejaVu Sans is 760 KB).
const FACE_MAX: usize = 4 << 20;
/// The glyph cache bound.
const CACHE: usize = 256 * 1024;

/// The title cards' glyphs and the editor's (face/band.rs): font_core over DejaVu, read on the first use, else the font8x8 grid.
pub struct Titles {
    eng: Option<font_core::ui::Engine<'static>>,
}

impl Titles {
    /// The width of `s` at `p` px.
    pub fn width(&mut self, s: &str, p: f32) -> f32 {
        match self.eng.as_mut() {
            Some(e) => e.measure(s.as_bytes(), font_core::ui::Style::new(font_core::ui::Role::Sans, false, p)),
            None => s.chars().count() as f32 * 8.0,
        }
    }

    /// `s` at `p` px with its pen at `(x, base)`: `put(x, y, coverage)` for each covered pixel.
    pub fn ink(&mut self, s: &str, p: f32, x: f32, base: f32, rgb: u32, put: &mut dyn FnMut(i32, i32, u8)) {
        if let Some(e) = self.eng.as_mut() {
            e.draw_with(s.as_bytes(), font_core::ui::Style::new(font_core::ui::Role::Sans, false, p), x, base, None, None, rgb, put);
            return;
        }
        for (i, ch) in s.chars().enumerate() {
            let g = if (' '..='~').contains(&ch) { ch as usize } else { b'?' as usize };
            for (ry, row) in font8x8::legacy::BASIC_LEGACY[g].iter().enumerate() {
                for cx in (0..8).filter(|cx| row & (1 << cx) != 0) {
                    put(x as i32 + i as i32 * 8 + cx, base as i32 - 7 + ry as i32, 255);
                }
            }
        }
    }

    fn load() -> Titles {
        let mut why = String::from("absent");
        for d in FONT_DIRS {
            let p = alloc::format!("{}{}", d, FACE);
            match crate::sys::read_file(p.as_bytes(), FACE_MAX) {
                Ok(v) if !v.is_empty() => {
                    let data: &'static [u8] = Box::leak(v.into_boxed_slice());
                    match font_core::Font::parse(data) {
                        Ok(f) => {
                            let mut eng = font_core::ui::Engine::new(CACHE);
                            eng.add_face("dejavu-sans", font_core::ui::Role::Sans, false, f);
                            Line::new(b":: STRIA: edl title_font=dejavu-sans ::").wire();
                            return Titles { eng: Some(eng) };
                        }
                        Err(_) => why = String::from("parse"),
                    }
                }
                Ok(_) => {}
                Err(e) => why = alloc::format!("code={}", e),
            }
        }
        Line::new(b":: STRIA: edl title_font=font8x8 why=").put(why.as_bytes()).put(b" ::").wire();
        Titles { eng: None }
    }

    /// `text` as a `w x h` opaque card: timeline_core's ONE placement (`view::title_fit_styled`), the ink blended over black.
    fn card(&mut self, text: &str, style: &TitleStyle, w: u32, h: u32) -> timeline_core::view::Still {
        let mut px = [0u8, 0, 0, 255].repeat(w as usize * h as usize);
        let align = match style.align {
            timeline_core::TitleAlign::Left => -1,
            timeline_core::TitleAlign::Centre => 0,
            timeline_core::TitleAlign::Right => 1,
        };
        let ink = style.ink;
        let mut put = |x: i32, y: i32, a: u8| {
            if x >= 0 && y >= 0 && (x as u32) < w && (y as u32) < h {
                let o = (y as usize * w as usize + x as usize) * 4;
                for c in 0..3 {
                    px[o + c] = ((ink[c] as u32 * a as u32 + 127) / 255) as u8;
                }
            }
        };
        let line = text.lines().next().unwrap_or("");
        match self.eng.as_mut() {
            Some(eng) => {
                let st = |p: f32| font_core::ui::Style::new(font_core::ui::Role::Sans, false, p);
                let (size, x, base) = timeline_core::view::title_fit_styled(w, h, style.size, align, &mut |p| {
                    let (a, d, _) = eng.line_metrics(font_core::ui::Role::Sans, p).unwrap_or((p * 0.8, p * 0.2, 0.0));
                    (eng.measure(line.as_bytes(), st(p)), a, d)
                });
                let rgb = (ink[0] as u32) << 16 | (ink[1] as u32) << 8 | ink[2] as u32;
                eng.draw_with(line.as_bytes(), st(size), x, base, None, None, rgb, &mut put);
            }
            None => {
                // the font8x8 grid, scaled by whole pixels to the fitted size
                let n = line.chars().count() as f32;
                let (size, x, base) = timeline_core::view::title_fit_styled(w, h, style.size, align, &mut |p| {
                    let k = ((p / 8.0) as i32).max(1) as f32; // whole pixels (floor of a positive)
                    (n * 8.0 * k, 8.0 * k, 0.0)
                });
                let k = ((size / 8.0).max(1.0)) as i32;
                let top = base as i32 - 8 * k;
                for (ci, ch) in line.chars().enumerate() {
                    let g = if (' '..='~').contains(&ch) { ch as usize } else { b'?' as usize };
                    for (ry, row) in font8x8::legacy::BASIC_LEGACY[g].iter().enumerate() {
                        for cx in 0..8 {
                            if row & (1 << cx) != 0 {
                                for dy in 0..k {
                                    for dx in 0..k {
                                        put(x as i32 + (ci as i32 * 8 + cx) * k + dx, top + ry as i32 * k + dy, 255);
                                    }
                                }
                            }
                        }
                    }
                }
            }
        }
        timeline_core::view::Still { width: w, height: h, rgba: px }
    }
}
