// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! Stria's editor render: the Player's road, its live (MSE) source, the reads of a table in hand (STRIA-FILE-CAP SR1530: moved whole from nle.rs).

use super::*;

// ---- PLAYERFACE (LEDGER SR1454's road; SR1465's profile): the Player's renderer (named tail block) ----

/// PLAYERFACE (SR1454): the Player's one-clip timeline and Sources, OWNED (the Player holds its road), lending the editor's
/// [`Host`] for each call; every answer is `Host`'s.
pub(crate) struct OwnedHost {
    parts: (Timeline, Sources),
    /// PLAYERFACE (SR1454): a reel whose track states no size and that the test-pattern stand-in draws: the stand-in's
    /// own size (`TestPattern`: the track's sides, at least 64 x 48), what its pictures are (the old Player showed them).
    stand_in_size: Vec<(SourceId, (u32, u32))>,
    /// PLAYERFACE (SR1454): which decoder made the picture last presented (0 none yet, 1 real, 2 stand-in).
    shown: Arc<std::sync::atomic::AtomicU8>,
    /// PLAYERFACE (SR1455): where the sound's real samples end (ns after the stream's origin; `i64::MAX`: not yet known).
    sound_end: Arc<std::sync::atomic::AtomicI64>,
    /// AUDIO-SWAP-NAME-ROAD (SR1537): which decoder made the last sound block (0 none yet, 1 real, 2 stand-in).
    sound_shown: Arc<std::sync::atomic::AtomicU8>,
}

impl OwnedHost {
    fn host(&self) -> Host<'_> {
        Host { s: &self.parts.1, tl: &self.parts.0 }
    }
}

impl SourceIndex for OwnedHost {
    fn duration(&self, src: SourceId) -> Option<i64> {
        self.host().duration(src)
    }
    fn keyframe_ns(&self, src: SourceId, kind: Kind, t_ns: i64) -> Option<i64> {
        self.host().keyframe_ns(src, kind, t_ns)
    }
    fn picture_times(&self, src: SourceId, from_ns: i64, to_ns: i64) -> Option<Vec<i64>> {
        self.host().picture_times(src, from_ns, to_ns)
    }    /// PLAYERFACE (SR1457): a live source's buffered end at `at_ns` (its clock: ns after each stream's origin), the
    /// MINIMUM over its tracks; `None` in a gap or past the end (LIVEPLAY's contract).
    fn buffered(&self, src: SourceId, at_ns: i64) -> Option<i64> {
        match self.parts.1.get(src).ok().and_then(|m| m.live.as_ref()) {
            Some(l) => l.buffered_end(at_ns),
            None => Some(i64::MAX),
        }
    }
}

impl timeline_core::render::Source for OwnedHost {
    type V = Vid;
    type A = HostAud;
    fn facts(&self, tl: &Timeline, src: SourceId) -> Option<timeline_core::render::Facts> {
        let mut f = self.host().facts(tl, src)?;
        if let (Some(v), Some(&(_, (w, h)))) = (f.video.as_mut(), self.stand_in_size.iter().find(|(id, _)| *id == src)) {
            (v.w, v.h, v.pic_bytes) = (w, h, w as usize * h as usize * 4);
        }
        // PLAYERFACE (SR1455; STRIARENDER-PREROLL-HOST for the Player): a container's audio track opens 100 ms before the
        // frame it needs and discards them, as the old Player's seek did (a reset Opus / AAC decoder re-converges); a bare
        // file restarts at the sample (its own exact seek, as before)
        if let (Some(a), Ok(m)) = (f.audio.as_mut(), self.parts.1.get(src)) {
            if m.bare.is_none() {
                a.preroll = (PLAYER_AUDIO_PREROLL_NS as u64 * a.rate as u64 / 1_000_000_000) as u32;
            }
        }
        Some(f)
    }
    fn open_video(&mut self, src: SourceId, key_ns: i64, proxy: bool) -> Result<Vid, timeline_core::render::Error> {
        let mut v = self.host().open_video(src, key_ns, proxy)?;
        v.planes = true; // RENDER-PLANES-HOST (SR1454): the Player's runs offer planes
        v.shown = Some(self.shown.clone()); // PLAYERFACE (SR1454): its presented pictures say which decoder made them
        v.busy_waits = true; // PLAYERFACE (SR1454, C6): a transient Busy is "not yet", never the stop
        Ok(v)
    }
    fn open_audio(&mut self, src: SourceId, key_ns: i64, channels: u16) -> Result<HostAud, timeline_core::render::Error> {
        let mut a = self.host().open_audio(src, key_ns, channels)?;
        a.busy_waits = true; // PLAYERFACE (SR1455, C6): a transient Busy is "not yet", never the stop
        a.soft_end = true; // PLAYERFACE (SR1455): past its last sample, silence to the clip's stated end
        a.end_at = Some(self.sound_end.clone()); // ... and the Player told where the real samples ended
        a.shown = Some(self.sound_shown.clone()); // SR1537: and which decoder made its sound
        Ok(a)
    }
    fn title(&mut self, text: &str, style: &timeline_core::TitleStyle, w: u32, h: u32) -> timeline_core::view::Still {
        self.host().title(text, style, w, h)
    }
    fn seq_usable(&self, src: SourceId, n: u64) -> bool {
        self.host().seq_usable(src, n)
    }
    fn seq_exists(&self, src: SourceId, n: u64) -> bool {
        self.host().seq_exists(src, n)
    }
    fn seq_skipped(&self, src: SourceId, n: u64) -> bool {
        self.host().seq_skipped(src, n)
    }
    fn seq_skip(&mut self, src: SourceId, n: u64, e: &timeline_core::render::Error) -> bool {
        self.host().seq_skip(src, n, e)
    }
    fn seq_kept(&mut self, src: SourceId, n: u64, i: usize) -> Option<(u32, u32, Vec<u8>)> {
        self.host().seq_kept(src, n, i)
    }
    fn seq_read(&mut self, src: SourceId, n: u64, i: usize) -> Result<(u32, u32, Vec<u8>), timeline_core::render::Error> {
        self.host().seq_read(src, n, i)
    }
    fn event(&mut self, e: timeline_core::render::Event) {
        self.host().event(e)
    }
    /// PLAYERFACE (SR1457): a live source grows until endOfStream, then is Ended; a file is Fixed.
    fn growth(&self, src: SourceId) -> timeline_core::render::Growth {
        use timeline_core::render::Growth;
        match self.parts.1.get(src).ok().and_then(|m| m.live.as_ref()) {
            Some(l) if l.ended.load(std::sync::atomic::Ordering::Relaxed) => Growth::Ended,
            Some(_) => Growth::Growing,
            None => Growth::Fixed,
        }
    }
}

/// PLAYERFACE: the Player's renderer over its one-clip timeline ([`Sources::from_opened`]): source cadence (the source's
/// own picture times), windowed (LONGPLAY: a 2 s horizon, 1 s kept behind), from `from` (ns) to the end. A seek is a new
/// road from the target over the same parts (LONGPLAY-SEEK: no in-renderer seek; [`PlayerRoad::into_parts`]).
/// PLAYERFACE (SR1454, the coordinator's ruling): where source cadence refuses the file's edit list (a clip at another
/// speed or reversed: `CadenceRefusal::Speed` / `Reverse`), the road falls back to GRID cadence for that file, on the same
/// list re-laid at the stream's own frame rate ([`regrid`]), rather than refusing a playable file.
pub struct PlayerRoad {
    src: OwnedHost,
    r: timeline_core::render::Renderer<OwnedHost>,
    /// The video track's clips and the timeline's tick (a shown step's source time: `Clip::src_at`).
    clips: Vec<timeline_core::Clip>,
    tb: Timebase,
    cadence: timeline_core::render::Cadence,
}

/// PLAYERFACE (SR1455): a container audio track's pre-roll on the Player's road (the old Player's `AUDIO_PREROLL_NS`).
pub const PLAYER_AUDIO_PREROLL_NS: i64 = 100_000_000;

/// PLAYERFACE: the road's horizon and keep-back (ns).
pub const PLAYER_WINDOW_NS: i64 = 2_000_000_000;
pub const PLAYER_KEEP_BACK_NS: i64 = 1_000_000_000;

/// PLAYERFACE (SR1454): the Player's one-clip timeline re-laid at the video stream's own frame rate (its sample count over
/// its duration, rounded, 1..=240; an NTSC cadence adopted as `from_media` adopts it): GRID cadence's tick.
fn regrid(parts: (Timeline, Sources)) -> Result<(Timeline, Sources), RenderError> {
    let (_, mut s) = parts;
    let id = SourceId(0);
    let fps = {
        let m = s.get(id)?;
        let (i, _) = m.stream(Kind::Video).ok_or(RenderError::NoStream(id, Kind::Video))?;
        let t = &m.demux.tracks()[i];
        let (n, d) = (t.sample_count as u128, t.duration_ns as u128);
        if n > 0 && d > 0 { ((n * 1_000_000_000 + d / 2) / d).clamp(1, 240) as u32 } else { 25 }
    };
    let mut tl = Timeline::new(fps);
    s.tb = tl.tb;
    s.applied.clear();
    s.ntsc_adopt(id, &mut tl);
    let tl = s.lay_whole(tl, "P", id)?;
    Ok((tl.link_av(), s))
}

impl PlayerRoad {
    /// The road over `parts` from `from` (ns); refused by name, the parts handed back with the refusal.
    pub fn open(parts: (Timeline, Sources), from: i64) -> Result<PlayerRoad, ((Timeline, Sources), RenderError)> {
        use timeline_core::render::{Cadence, Error as E};
        use timeline_core::schedule::{CadenceRefusal as R, ScheduleError as S};
        match Self::open_at(parts, from, Cadence::Source) {
            Err((parts, E::Schedule(S::Cadence(R::Speed(_) | R::Reverse(_))))) => match regrid(parts) {
                Ok(grid) => Self::open_at(grid, from, Cadence::Grid).map_err(|(p, e)| (p, from_core(e))),
                Err(e) => Err(((Timeline::new(25), Sources::new(&Timeline::new(25))), e)),
            },
            r => r.map_err(|(p, e)| (p, from_core(e))),
        }
    }
    fn open_at(mut parts: (Timeline, Sources), from: i64, cadence: timeline_core::render::Cadence) -> Result<PlayerRoad, ((Timeline, Sources), timeline_core::render::Error)> {
        use timeline_core::render::{Budget, Options, Renderer};
        // RENDER-SIZE-FOLLOW (SR1464) for the Player: its one reel ADOPTS each picture's own size (a stream that changes
        // size mid-way is shown at the new size, as the old Player showed it), never fitted into the first
        for x in parts.0.sources.iter_mut() {
            x.size_policy = SizePolicy::Adopt;
        }
        parts.1.player_said = true; // SR1455: the Player's open said its audio stand-in line
        let tb = parts.0.tb;
        let clips = parts.0.tracks.iter().find(|t| t.kind == Kind::Video).map(|t| t.clips.clone()).unwrap_or_default();
        let stand_in_size = parts.0.sources.iter().filter_map(|x| {
            let m = parts.1.get(x.id).ok()?;
            let t = &m.demux.tracks()[m.video?];
            (t.width == 0 || t.height == 0).then_some(())?;
            decoder_for(t).is_err().then_some((x.id, (t.width.max(64), t.height.max(48))))
        }).collect();
        let src = OwnedHost { parts, stand_in_size, shown: Default::default(), sound_end: Arc::new(std::sync::atomic::AtomicI64::new(i64::MAX)), sound_shown: Default::default() };
        // the Player hears stereo (SR1455: its device stage, meters and stretch are two-channel), at the source's own rate
        let opt = Options { cadence, channels: Some(2), window: Some(tb.from_ns(PLAYER_WINDOW_NS).max(1)), keep_back: Some(tb.from_ns(PLAYER_KEEP_BACK_NS)), ..Default::default() };
        let tl = &src.parts.0;
        // the tick at or before `from`; at or past the end, the last tick (a seek past the last picture shows it, as the old
        // Player did)
        let start = { let k = tb.from_ns(from); if tb.to_ns(k) > from { k - 1 } else { k } }.clamp(0, (tl.end_playing() - 1).max(0));
        match Renderer::new(tl, start..tl.end_playing(), &src, &SeqRated(&src.parts.1, tl), Budget::UNBOUNDED, opt) {
            Ok(r) => Ok(PlayerRoad { src, r, clips, tb, cadence }),
            Err(e) => Err((src.parts, e)),
        }
    }
    /// PLAYERFACE (SR1455): where the sound's real samples end, ns of programme (a one-segment reel: its stream's time),
    /// once a run has met it; the road hands silence past it to the clip's stated end.
    pub fn sound_end(&self) -> Option<i64> {
        Some(self.src.sound_end.load(std::sync::atomic::Ordering::Relaxed)).filter(|&e| e != i64::MAX)
    }
    /// The steps the road has dropped (a late refresh's earlier pictures, never presented).
    pub fn dropped(&self) -> u64 {
        self.r.report().dropped
    }
    /// SR11083: the pictures of the film that a start inside a refresh kept from being shown so far, each once.
    pub fn lead_in(&self) -> u64 {
        self.src.parts.1.lead_in_pictures(SourceId(0))
    }
    /// SR10963: the pictures of the film found lost so far, each once: a seek's new road goes on with the same count.
    pub fn lost(&self) -> u64 {
        self.src.parts.1.lost_pictures(SourceId(0))
    }
    /// The cadence the road steps at (Source, or Grid where the file's edit list refused it).
    pub fn cadence(&self) -> timeline_core::render::Cadence {
        self.cadence
    }
    /// The timeline's tick and the video track's clips (what a shown step's source time is read from).
    pub fn programme(&self) -> (Timebase, &[timeline_core::Clip]) {
        (self.tb, &self.clips)
    }
    /// The one-clip timeline and the Sources it plays.
    pub fn parts(&self) -> &(Timeline, Sources) {
        &self.src.parts
    }
    /// The parts back (a seek opens a new road over them).
    pub fn into_parts(self) -> (Timeline, Sources) {
        self.src.parts
    }
    /// The picture due at `now` (ns; `None`: the next, never dropped) to `sink` (its times in the timeline's ticks).
    pub fn video(&mut self, now: Option<i64>, sink: &mut dyn timeline_core::render::FrameSink) -> Result<timeline_core::render::Video, RenderError> {
        let tb = self.tb;
        let now = now.map(|t| { let k = tb.from_ns(t); if tb.to_ns(k) > t { k - 1 } else { k } }); // the tick at or before `now` (`from_ns` rounds)
        self.src.shown.store(0, std::sync::atomic::Ordering::Relaxed);
        self.r.video(&mut self.src, now, sink).map_err(from_core)
    }
    /// PLAYERFACE (SR1454): whether the real decoder (true) or the stand-in (false) made the picture the last `video` call
    /// presented (`None`: it presented none).
    pub fn sound_real(&self) -> Option<bool> {
        match self.src.sound_shown.load(std::sync::atomic::Ordering::Relaxed) {
            1 => Some(true),
            2 => Some(false),
            _ => None,
        }
    }
    /// PLAYERFACE (SR1454): whether the real video decoder (true) or the stand-in (false) made the last picture.
    pub fn shown_real(&self) -> Option<bool> {
        match self.src.shown.load(std::sync::atomic::Ordering::Relaxed) {
            1 => Some(true),
            2 => Some(false),
            _ => None,
        }
    }
    /// The live sound from the next unsent frame, as far as `pcm` takes.
    pub fn sound(&mut self, pcm: &mut dyn timeline_core::render::PcmSink) -> Result<timeline_core::render::Sound, RenderError> {
        self.r.sound(&mut self.src, pcm).map_err(from_core)
    }
    /// The sound format (rate, channels), when the timeline has sound.
    pub fn format(&self) -> Option<(u32, u16)> {
        self.r.format()
    }
}

// ---- PLAYERFACE (LEDGER SR1457): the live (MSE) source on the Player's road (named tail block) ----

/// PLAYERFACE (SR1457): a live source: the current rebuilt demuxer (every buffered frame), its generation (each refresh
/// one more), each stream's buffered ranges (ns after the stream's origin) and endOfStream.
pub(crate) struct LiveSlot {
    demux: std::sync::Mutex<Demuxer>,
    generation: std::sync::atomic::AtomicU64,
    ended: std::sync::atomic::AtomicBool,
    ranges: std::sync::Mutex<Vec<Vec<(i64, i64)>>>,
}

impl LiveSlot {
    fn new(d: &Demuxer, ended: bool) -> LiveSlot {
        LiveSlot { ranges: std::sync::Mutex::new(live_ranges(d)), demux: std::sync::Mutex::new(d.share()), generation: Default::default(), ended: std::sync::atomic::AtomicBool::new(ended) }
    }
    fn set(&self, d: &Demuxer, ended: bool) {
        *self.ranges.lock().expect("ranges") = live_ranges(d);
        *self.demux.lock().expect("demux") = d.share();
        self.ended.store(ended, std::sync::atomic::Ordering::Relaxed);
        self.generation.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    }
    /// The end of the buffered stretch holding `at_ns` (exclusive), the minimum over the streams; `None`: not buffered.
    fn buffered_end(&self, at_ns: i64) -> Option<i64> {
        let r = self.ranges.lock().expect("ranges");
        r.iter().map(|t| t.iter().find(|&&(a, b)| a <= at_ns && at_ns < b).map(|&(_, b)| b)).try_fold(i64::MAX, |m, e| e.map(|e| m.min(e)))
    }
}

/// Each stream's buffered ranges (video, then audio; ns after its own first pts): a sample's [pts, pts + duration),
/// joined to the next when the gap is no wider than the frame's own duration (1 ms at least), as the MSE track buffer
/// joins them.
fn live_ranges(d: &Demuxer) -> Vec<Vec<(i64, i64)>> {
    let mut out = Vec::new();
    for kind in [TrackKind::Video, TrackKind::Audio] {
        let Some(i) = d.tracks().iter().position(|t| t.kind == kind) else { continue };
        let t = &d.tracks()[i];
        let mut v: Vec<(i64, i64)> = held_track(d, i).map(|s| (t.to_ns(s.pts), t.to_ns(s.pts + s.duration as i64))).collect(); // TABLE-CALLERS (SR1508): a live source is in memory
        v.sort_unstable();
        let o = v.first().map_or(0, |x| x.0);
        let mut r: Vec<(i64, i64)> = Vec::new();
        for (a, b) in v {
            let tol = (b - a).max(1_000_000);
            match r.last_mut() {
                Some(l) if a - o <= l.1 + tol => l.1 = l.1.max(b - o),
                _ => r.push((a - o, b - o)),
            }
        }
        out.push(r);
    }
    out
}

/// PLAYERFACE (SR1457): a run of a live source: where it continues when its cursor runs out.
pub(crate) struct LiveRun {
    slot: Arc<LiveSlot>,
    generation: u64,
    track_index: usize,
    /// The run's open target (absolute ns) while nothing was delivered.
    key: i64,
    /// The last delivered packet's dts.
    pub(super) last_dts: Option<i64>,
}

/// What a live run's cursor does at its end.
pub(crate) enum LiveEnd {
    /// A newer demuxer: the cursor now reads it, after the last delivered packet.
    Continue,
    /// Nothing newer and the stream grows: not yet.
    NotYet,
    /// endOfStream and nothing newer: the run's end.
    Ended,
}

impl LiveRun {
    pub(super) fn new(slot: Arc<LiveSlot>, track_index: usize, key: i64) -> LiveRun {
        let generation = slot.generation.load(std::sync::atomic::Ordering::Relaxed);
        LiveRun { slot, generation, track_index, key, last_dts: None }
    }
    pub(super) fn resume(&mut self, cursor: &mut Demuxer) -> LiveEnd {
        let g = self.slot.generation.load(std::sync::atomic::Ordering::Relaxed);
        if g == self.generation {
            return if self.slot.ended.load(std::sync::atomic::Ordering::Relaxed) { LiveEnd::Ended } else { LiveEnd::NotYet };
        }
        self.generation = g;
        let mut d = self.slot.demux.lock().expect("demux").share();
        match self.last_dts {
            Some(t) => {
                let ti = self.track_index;
                let pos = held(&d).iter().position(|s| s.track_index == ti && s.dts > t).unwrap_or(held(&d).len()); // TABLE-CALLERS (SR1508): a live source is in memory
                d.set_position(pos);
            }
            None => {
                d.seek_track(self.track_index, self.key);
            }
        }
        *cursor = d;
        LiveEnd::Continue
    }
}

impl Sources {
    /// PLAYERFACE (SR1457): source `id` is live: its runs continue in each refreshed demuxer.
    pub(crate) fn make_live(&mut self, id: SourceId, ended: bool) {
        if let Some((_, m)) = self.media.iter_mut().find(|(x, _)| *x == id) {
            m.live = Some(Arc::new(LiveSlot::new(&m.demux, ended)));
        }
    }
    /// PLAYERFACE (SR1457): the live source `id`'s refreshed demuxer (every buffered frame) and endOfStream: the media the
    /// schedule reads is rebuilt over it, the runs continue in it.
    pub(crate) fn refresh_live(&mut self, id: SourceId, demux: Demuxer, ended: bool) -> Result<(), RenderError> {
        let Some(i) = self.media.iter().position(|(x, _)| *x == id) else { return Err(RenderError::NoSource(id)) };
        let slot = self.media[i].1.live.clone();
        let mut m = Media::from_demux(demux)?;
        if let Some(l) = slot {
            l.set(&m.demux, ended);
            m.live = Some(l);
        }
        self.media[i].1 = m;
        Ok(())
    }
}

impl PlayerRoad {
    /// PLAYERFACE (SR1457): the live session's appended data (`demux`, every buffered frame) and endOfStream: the road's
    /// source refreshed and its clip extended to the source's new length (`Renderer::grow`, while it grew).
    pub fn refresh_live(&mut self, demux: Demuxer, ended: bool) -> Result<(), RenderError> {
        let id = SourceId(0);
        let was_growing = timeline_core::render::Source::growth(&self.src, id) == timeline_core::render::Growth::Growing;
        // grow while the source still says Growing (the last append and endOfStream may come together)
        self.src.parts.1.refresh_live(id, demux.share(), false)?;
        if was_growing {
            let idx = SeqRated(&self.src.parts.1, &self.src.parts.0);
            if self.r.grow(&self.src, &idx, id, timeline_core::schedule::MAX_SOURCE_STEPS).map_err(from_core)? {
                self.src.parts.0 = self.r.timeline().clone();
                self.clips = self.src.parts.0.tracks.iter().find(|t| t.kind == Kind::Video).map(|t| t.clips.clone()).unwrap_or_default();
            }
        }
        if ended {
            self.src.parts.1.refresh_live(id, demux, true)?;
        }
        Ok(())
    }
}

impl Sources {
    /// PLAYERFACE (SR1457): the Player's parts made LIVE: the source grows until endOfStream and its one-clip ns timeline is
    /// laid again at its exact buffered length (a live source carries no whole-tick slack: `SourceIndex::duration`).
    pub(crate) fn into_live(parts: (Timeline, Sources)) -> Result<(Timeline, Sources), RenderError> {
        let (_, mut s) = parts;
        let id = SourceId(0);
        s.make_live(id, false);
        let mut tl = Timeline::new(25);
        tl.tb = Timebase::NANOS;
        s.applied.clear();
        let tl = s.lay_whole(tl, "P", id)?;
        Ok((tl.link_av(), s))
    }
}

// ---- TABLE-CALLERS (LEDGER SR1508): the reads of a table in hand, and the editor's first-pts (named tail block) ----

/// TABLE-CALLERS (SR1508): track `ti`'s samples this open HOLDS: an index open's loaded window, or a memory open's whole
/// table. On any other open (a source's table, paged by default: demux_core `OpenOptions::paged_table`) it answers nothing;
/// its readers take demux_core's fallible twins (`try_track_samples`, `first_pts`, `track_bytes`, `sample`).
pub(crate) fn held_track(d: &Demuxer, ti: usize) -> impl Iterator<Item = &gneiss_pal::dsp::demux::Sample> + '_ {
    d.track_samples(ti).filter(move |_| d.indexed() || d.in_memory())
}

/// TABLE-CALLERS (SR1508): [`held_track`] over every track, in decode order (an index open's window, a memory open's table).
pub(crate) fn held(d: &Demuxer) -> &[gneiss_pal::dsp::demux::Sample] {
    if d.indexed() || d.in_memory() { d.samples() } else { &[] }
}

/// TABLE-CALLERS (SR1508): track `i`'s first presented time in ns: demux_core's `first_pts` (memory on a whole or paged
/// table; SR1486), an index open the min over its loaded window as before; `None` without a sample.
pub(crate) fn first_ns(d: &Demuxer, i: usize) -> Option<i64> {
    let tb = d.tracks().get(i)?.timebase;
    if d.indexed() {
        return held_track(d, i).map(|s| tb.to_ns(s.pts)).min();
    }
    d.first_pts(i).ok().flatten().map(|p| tb.to_ns(p))
}

/// TABLE-CALLERS (SR1508): the reel's set index, built once ([`crate::decode_swap::SetIndex::of`]); a read fault refuses
/// the run by its words and keeps nothing, so the next run asks again.
pub(super) fn set_index(m: &Media, track: &Track) -> Result<Arc<crate::decode_swap::SetIndex>, RenderError> {
    if let Some(i) = m.sets.get() {
        return Ok(i.clone());
    }
    if let Some(r) = super::walk::set_index(m, track) {
        return r; // NOCUES-PLAYER (SR1535): a cue-less reel's index over its walked keyframes (cached once whole)
    }
    let i = Arc::new(busy_again(|| crate::decode_swap::SetIndex::of(track, &m.demux)).map_err(|e| RenderError::Demux(e.to_string()))?);
    Ok(m.sets.get_or_init(|| i).clone())
}

/// TABLE-CALLERS (SR1508): a table read asked again while its source answers Busy (DEMUX-READ-SPANS-PLAYER's rule,
/// SR1435: Busy is "ask again"), at most [`crate::file_at::BUSY_RETRIES`] more times; then, or on any other fault, the
/// refusal itself.
pub fn busy_again<T>(mut read: impl FnMut() -> Result<T, gneiss_pal::dsp::demux::Error>) -> Result<T, gneiss_pal::dsp::demux::Error> {
    let mut again = 0;
    loop {
        match read() {
            Err(gneiss_pal::dsp::demux::Error::Read(gneiss_pal::dsp::demux::ReadFault::Busy(_))) if again < crate::file_at::BUSY_RETRIES => again += 1,
            r => return r,
        }
    }
}
