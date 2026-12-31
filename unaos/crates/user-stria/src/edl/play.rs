// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
// STRIAHOME C4 (LEDGER SR10270; DESIGN-CUT0-CUT1.md R2.3, R2.4, R2.5, R4.3, R5.1, R5.3): the EDL player. It owns the
// edit, its reels and ONE `timeline_core::render::Renderer`, and drives it from the program's loop: the sound first
// (`Renderer::sound` into the stream, or into a wall-paced counter where there is none), then the picture due on the
// clock (`Renderer::video`), fitted into the window's picture rect by yuv_core's ONE letterbox and scaler
// (`media::Dst::place_rgba`), straight into the window's surface.
// Every seek, resume and restart builds a fresh renderer from that tick; a renderer opens its decoders itself.
//
// Wire lines: `:: STRIA: open path=<p> edl=1 tracks=v<n>a<m> reels=<k> dur_ms=<d> size=<w>x<h> rate=<r|none>
// need_kib=<n> room_kib=<r> ::` (or `-> FAIL reason=<r>`), `:: STRIA: edl refusal …`, `:: STRIA: edl stop …` and
// `:: STRIA: edl end …` — never `:: STRIA: end`, so the kernel's `tests stria` watch never latches an EDL play.

use alloc::string::String;
use alloc::vec::Vec;

use timeline_core::editor::EditorState;
use timeline_core::render::{self, Budget, FrameSink, Options, PcmSink, Renderer, Sound, Video};
use timeline_core::view::fnv1a;
use timeline_core::{Kind, SizePolicy, Timebase, Timeline};
use una_abi::{AUDIO_POS_PLAYED, AUDIO_RATE_MAX, AUDIO_RATE_MIN, AUDIO_WRITE_MAX, EAGAIN, SYS_AUDIO_CLOSE, SYS_AUDIO_OPEN, SYS_AUDIO_POS, SYS_AUDIO_WRITE};

use super::source::Reels;
use crate::sys::{now_ms, sys};
use crate::face::meters::Meters;
use super::pace::{want, Pace, Queue, Second, Store, Turn};
use crate::{bar, budget, media, ui, Line, Refusal, Win, AUDIO_WAIT_MS, DRAIN_MS};

/// The most decode runs the core holds at once: `live`, `mix` and `STACK_UNDER` (2) stack slots
/// (timeline_core render/video.rs `Runs`).
const RUNS_MAX: usize = 4;

/// How long (ms) a pass makes pictures ahead, beside what it waits for one (desk.rs).
const MAKE_MS: u64 = 8;

/// What the self-test reads of a live play (R2.3's taps): every picture presented `(out_t, fnv1a of its RGBA)` before
/// the fit, the frames the sound sink took and an FNV-1a 64 over the bytes it took.
pub struct Tap {
    pub frames: Vec<(i64, u64)>,
    /// Review condition 9: the wall time (ms) each picture in `frames` was presented.
    pub at_ms: Vec<u64>,
    pub pcm_taken: u64,
    pub pcm_hash: u64,
}

impl Tap {
    pub fn new() -> Tap {
        Tap { frames: Vec::new(), at_ms: Vec::new(), pcm_taken: 0, pcm_hash: 0xcbf2_9ce4_8422_2325 }
    }
    fn fold(&mut self, bytes: &[u8]) {
        for &b in bytes {
            self.pcm_hash = (self.pcm_hash ^ b as u64).wrapping_mul(0x0000_0100_0000_01b3);
        }
    }
}

/// Ticks of `tb` in `ns` nanoseconds, floored (never `Timebase::from_ns`, which rounds to nearest).
fn ticks(ns: u128, tb: Timebase) -> i64 {
    (ns * tb.den as u128 / (1_000_000_000u128 * tb.num.max(1) as u128)) as i64
}

fn ms_of(t: i64, tb: Timebase) -> u64 {
    (t.max(0) as u128 * 1000 * tb.num as u128 / tb.den.max(1) as u128) as u64
}

/// R5.3: the raster Stria asks of the core — the window's picture area `pic` when it is below the programme's size in both
/// dimensions, at every programme size (STRIACUT: a 1080p edit in a 960 x 512 picture does not hold four full rasters);
/// else `None`, the programme's own size.
pub fn raster_for(prog: (u32, u32), pic: (u32, u32)) -> Option<(u32, u32)> {
    (pic.0 > 0 && pic.1 > 0 && pic.0 < prog.0 && pic.1 < prog.1).then_some(pic)
}

/// Does a clip of `tl` ask for its reel's own size?
fn adopts(tl: &Timeline) -> bool {
    let own = |c: &timeline_core::Clip| tl.source(c.src).is_some_and(|s| s.size_policy == SizePolicy::Adopt);
    tl.tracks.iter().filter(|t| t.kind == Kind::Video).any(|t| t.clips.iter().any(own))
}

/// The raster an edit is played at and its admission sums. The core fits every reel into a caller's raster, `Adopt` as
/// Letterbox, so an edit with a reel shown at its own size is played at the programme's when `room` holds that; when it does
/// not, that reel is letterboxed, and the wire says so.
fn fitted(tl: &Timeline, p: &Parts, runs: usize, pic: (u32, u32), room: usize) -> (Option<(u32, u32)>, Option<Sums>) {
    let raster = raster_for(p.prog, pic);
    if raster.is_some() && adopts(tl) {
        let own = sums(p.files, &p.vids, runs, p.prog, None);
        let need = own.as_ref().map_or(usize::MAX, |s| s.need);
        if budget::admit(need, room).is_ok() {
            return (None, own);
        }
        Line::new(b":: STRIA: edl adopt shown=letterbox need_kib=").dec((need / 1024) as i64).put(b" room_kib=").dec((room / 1024) as i64).put(b" ::").wire();
    }
    (raster, sums(p.files, &p.vids, runs, p.prog, raster))
}

/// What the admission counts of `tl` over its open reels: the decode runs at once (R4.3: 4 whenever a mix or a stack is
/// scheduled, else the video tracks, at most 4), the bytes outside the core (every reel's cost, what the runs hold of the
/// largest table, the face's own share and the worker's stack; `None` on overflow), and the steps.
fn weigh(tl: &Timeline, end: i64, reels: &Reels) -> Result<(Vec<timeline_core::schedule::Step>, usize, Option<usize>), timeline_core::schedule::ScheduleError> {
    let steps = timeline_core::schedule::schedule(&tl.playing(), 0..end, reels)?;
    let mixed = steps.iter().any(|s| s.kind == Kind::Video && (s.vmix.is_some() || s.stack != timeline_core::schedule::NO_STACK));
    let vtracks = tl.tracks.iter().filter(|t| t.kind == Kind::Video).count();
    let runs = if mixed { RUNS_MAX } else { vtracks.clamp(1, RUNS_MAX) };
    // every run is a share of its reel's demuxer (the largest counted), and the core opens at most two sounds a track (a
    // layer and a crossfade's under layer, render.rs `SoundState`)
    let sounds = 2 * tl.tracks.iter().filter(|t| t.kind == Kind::Audio).count();
    let held = reels.reels.iter().map(|r| crate::reader::table_cost(&r.demux, runs + sounds, sounds)).max().unwrap_or(0);
    let files = reels.reels.iter().try_fold(budget::add(held, budget::FACE + crate::sys::THREAD_STACK).unwrap_or(usize::MAX), |t, r| t.checked_add(r.cost));
    Ok((steps, runs, files))
}

/// `tl` with what no picture or sound comes from taken out: two edits equal here play the same.
fn played(tl: &Timeline) -> Timeline {
    let mut t = tl.clone();
    t.markers.clear();
    t.export_presets.clear();
    (t.marks, t.source_mon, t.through_marks) = ((None, None), None, false);
    t
}

/// What [`sums`] is asked with, kept so a resize can ask again.
struct Parts {
    files: usize,
    vids: Vec<(u32, u32, usize, usize)>,
    prog: (u32, u32),
    /// The window's picture area.
    pic: (u32, u32),
}

/// The open's admission (R2.5, R4.3, R5.1, R5.3 with the measurer's condition 4): what it named and what it found.
pub struct Admission {
    pub need: usize,
    pub room: usize,
    pub budget_b: usize,
    pub runs: usize,
    pub raster: Option<(u32, u32)>,
}

/// The parts the admission counts (R2.5, R4.3, R5.1, condition 4): `need`, the `slack` the core's raw counting leaves
/// out of the class figures, and the bytes outside the core's budget (`files + runs * (dec_state + CURSOR) + SIDE`, and a source picture a run under a fitted raster).
#[derive(Debug, PartialEq, Eq)]
pub struct Sums {
    pub need: usize,
    pub slack: usize,
    pub outside: usize,
}

/// STRIAHOME review B1: THE edit's admission arithmetic, checked throughout (release builds wrap: overflow-checks
/// off). `vids`: each reel's video `(w, h, bytes_per_px, pic_bytes)`; `files`: the reels' cost (`Reel::cost`) and the tables their runs hold; `prog`: the
/// programme size; `raster`: the caller's fitted raster. `None` on any overflow: refused by name, never admitted with a
/// wrapped figure. SIZES are not judged here: RENDERGUARD (SR1400) is the core's — `Player::open` asks
/// `Renderer::new` first, which refuses a stated side over `render::MAX_SOURCE_SIDE` as `Error::Size` (the app's own
/// 16384 cap and its STRIAHOME-RENDERGUARD note are deleted).
pub fn sums(files: usize, vids: &[(u32, u32, usize, usize)], runs: usize, prog: (u32, u32), raster: Option<(u32, u32)>) -> Option<Sums> {
    use budget::{add, class_checked as class, mul};
    let mut dec_state = 0usize;
    let mut pic = 0usize;
    for &(w, h, bpp, pb) in vids {
        dec_state = dec_state.max(mul(mul(w as usize, h as usize)?, bpp)?);
        pic = pic.max(pb);
    }
    let (pw, ph) = (prog.0 as usize, prog.1 as usize);
    let prog4 = mul(mul(4, pw)?, ph)?;
    let (core, slack) = match raster {
        // the programme raster: 2 pictures a run, three working rasters and the black one (the core counts its rasters
        // raw, so the class slack of the three is taken off what it is handed)
        None => {
            let c = class(prog4)?;
            (add(mul(mul(2, runs)?, pic)?, mul(4, c)?)?, add(c, mul(3, c - prog4)?)?)
        }
        // condition 4 (the measurer's): the core holds FITTED pictures, 2 a run at class(4wh), plus per pull one
        // transient at the source size and one Canvas at the raster, and its rasters at the raster size
        Some((w, h)) => {
            let r4 = mul(mul(4, w as usize)?, h as usize)?;
            let c = class(r4)?;
            let core = add(add(add(mul(mul(2, runs)?, c)?, class(prog4)?)?, c)?, mul(4, c)?)?;
            (core, add(c, mul(3, c - r4)?)?)
        }
    };
    // STRIAEDLBADPKT: a run keeps the last picture it handed out; with fitted pictures the core no longer holds it itself
    let held = if raster.is_some() { mul(runs, pic)? } else { 0 };
    let outside = add(add(add(files, mul(runs, add(dec_state, budget::CURSOR)?)?)?, held)?, budget::SIDE)?;
    let need = add(outside, core)?;
    Some(Sums { need, slack, outside })
}

/// The core's size and count verdict on `tl`'s reels (RENDERGUARD SR1400): `Renderer::new` at a 1 x 1 raster and a zero
/// budget, dropped at once. `Error::Size` / `Error::Count` become the open's named refusals; any other error is
/// `render-refused`, as the real open says it.
pub fn guard_probe<S: render::Source>(tl: &Timeline, end: i64, src: &S) -> Result<(), Refusal> {
    let opt = Options { rate: None, proxy: false, raster: Some((1, 1)), channels: Some(OUT_CH as u16), ..Options::default() };
    Renderer::new(tl, 0..end, src, src, Budget::bytes(0), opt).map(drop).map_err(render_refusal)
}

/// A render core error as the open's refusal: RENDERGUARD's two by name, the rest `render-refused (..)`; each in the words that
/// are true of it.
pub fn render_refusal(e: render::Error) -> Refusal {
    use budget::words as w;
    use render::Error as E;
    let (say, reason) = match &e {
        E::Size { src, w: x, h: y, max } => (if *x == 0 || *y == 0 { w::EDIT_CLIP } else { w::EDIT_SIZE }, alloc::format!("size-unsupported src={:?} size={}x{} max={}", src, x, y, max)),
        E::Count { src, what, said, room } => (w::EDIT_CLIP, alloc::format!("count-refused src={:?} what={} said={} room={}", src, what, said, room)),
        E::Schedule(s) => (schedule_words(s), alloc::format!("render-refused ({:?})", e)),
        E::Room { .. } => (w::EDIT_ROOM, alloc::format!("render-refused ({:?})", e)),
        E::Demux(_) => (w::EDIT_FILE, alloc::format!("render-refused ({:?})", e)),
        E::Short(_) => (w::EDIT_SHORT, alloc::format!("render-refused ({:?})", e)),
        E::NoSource(_) | E::NoStream(..) | E::Decode(_) => (w::EDIT_CLIP, alloc::format!("render-refused ({:?})", e)),
        _ => (w::EDIT_WAY, alloc::format!("render-refused ({:?})", e)),
    };
    refuse(reason, String::from(say))
}

/// [`render_refusal`] over these reels: a clip that asks for more than its film has, where the file goes on as a recording of another
/// kind, is told so (R5 of the review of 5ee63d501).
pub fn refusal(reels: &Reels, e: render::Error) -> Refusal {
    use render::Error as E;
    let short = match &e {
        E::Short(s) | E::Schedule(timeline_core::schedule::ScheduleError::OutOfSource(s)) => reels.ends_early(*s),
        _ => false,
    };
    let r = render_refusal(e);
    if short { Refusal { say: String::from(budget::words::EDIT_OTHER_KIND), ..r } } else { r }
}

/// Why the scheduler does not take an edit.
fn schedule_words(e: &timeline_core::schedule::ScheduleError) -> &'static str {
    match e {
        timeline_core::schedule::ScheduleError::OutOfSource { .. } => budget::words::EDIT_SHORT,
        timeline_core::schedule::ScheduleError::NoKeyframe(_) => budget::words::EDIT_CLIP, // no picture, or no sound, in it
        _ => budget::words::EDIT_WAY,
    }
}

/// STRIAEDLBADPKT: why an edit could not go on, for the person at the window (the wire has the error itself).
fn stop_words(reels: &Reels, e: &render::Error) -> String {
    alloc::format!("This edit stopped. {}", refusal(reels, e.clone()).say)
}

pub struct Player {
    pub path: String,
    pub st: EditorState,
    pub reels: Reels,
    pub r: Renderer<Reels>,
    pub opt: Options,
    pub adm: Admission,
    tb: Timebase,
    end: i64,
    t0: i64,
    now_t: i64,
    pub playing: bool,
    pub ended: bool,
    wall0: u64,
    // the stream
    handle: i64,
    dead: bool,
    opened: bool,
    open_ms: u64,
    first_at: Option<u64>,
    fed: u64,
    taken: u64,
    finished: Option<u64>,
    sound_end: bool,
    /// Whether the clock and the sound stand for a picture, and the sound the stream has not played (pace.rs).
    pace: Pace,
    queue: Queue,
    /// The programme's frames counted when the clock last went on, where no stream takes them.
    counted: u64,
    /// The pictures made ahead, once the clock has stood in the middle of play, and whether a second of them has room.
    store: Store<budget_core::Held>,
    roomy: bool,
    /// The tick of the last picture made, and where in the renderer's steps the next is looked for.
    made: (Option<i64>, usize),
    /// What the window says over the picture, and until when (ms). That the edit had to pause, and that its pictures are shown
    /// softer, it says once an edit each.
    note: (u64, &'static str),
    slow_said: bool,
    soft_said: bool,
    pub gain: i32,
    parts: Parts,
    /// The size policy the last picture was drawn by, as the wire last said it.
    fit_said: SizePolicy,
    /// The export's budget ([`Player::lend`]).
    lent_b: usize,
    /// One picture is owed while paused: a seek, a resize or an edit changed what stands under the playhead.
    still: bool,
    /// Its renderer is under way.
    drawing: Option<Drawing>,
    /// The last pass's picture was not there yet.
    owed: bool,
    /// The shuttle's rate (1, or 2 / 4 / 8 forward, which has no sound).
    pub rate: i64,
    /// The timeline the renderers are built over, as [`played`] reads it.
    built: Timeline,
    /// The editor's meters: each audio track's own sum, as it is mixed. `None`: no editor.
    pub meters: Option<Meters>,
    refusals_said: usize,
    // the counts
    pub shown: u64,
    pub dropped: u64,
    by_audio: u64,
    pub audio_ok: bool,
    pub tap: Option<Tap>,
    pub stopped: Option<String>,
    /// Said over the still picture until it is left: the band's line has one row, and cuts a long sentence off.
    pub over: Option<String>,
    /// Why it stopped, or that parts were damaged, in words for the window: main.rs takes it once.
    pub say: Option<String>,
}

/// A still picture being made: the tick its renderer goes to, and since when (wall ms) another one is asked for.
#[derive(Clone, Copy)]
struct Drawing {
    t: i64,
    turned: Option<u64>,
}

/// A still that is under way is left for another place after this long (ms), so that what a person did last is on its way within
/// 100 ms; a place up to `ON_MS` further on is reached by the same renderer.
const TURN_MS: u64 = 80;
const ON_MS: u64 = 1_000;

/// The open's refusal: its reason (the wire) and its words (the window).
fn refuse(reason: String, say: String) -> Refusal {
    Refusal { reason, say }
}

impl Player {
    /// Read the EDL at `path`, load its reels, admit it against the room (`room`: an override of [`budget::room`], the
    /// self-test's room leg) and build the renderer over the whole playing range. `given`: a reel the caller already
    /// read and demuxed (`reader::Given`), shared, not read again and not counted again. `pic`: the window's picture area.
    pub fn open(path: &str, room: Option<usize>, given: Option<crate::reader::Given>, pic: (u32, u32)) -> Result<Player, Refusal> {
        let room = room.unwrap_or_else(budget::room);
        let text = crate::sys::read_file(path.as_bytes(), crate::FILE_CAP).map_err(|e| refuse(alloc::format!("read code={}", e), String::from(budget::words::OPEN_READ)))?;
        let text = core::str::from_utf8(&text).map_err(|_| refuse(String::from("edl-not-utf8"), String::from(budget::words::EDIT_TEXT)))?;
        let st = EditorState::open(text, 25).map_err(|e| refuse(alloc::format!("edl-refused ({:?})", e), budget::words::edl(&e)))?;
        let tl: &Timeline = &st.timeline;
        let dir = path.rfind('/').map(|i| &path[..i]).unwrap_or("");
        let mut reels = Reels::load(tl, dir, given, room).map_err(|e| refuse(e.reason, e.say))?;
        let end = tl.end_playing();
        let (steps, runs, files) = weigh(tl, end, &reels).map_err(|e| refuse(alloc::format!("schedule-refused ({:?})", e), refusal(&reels, render::Error::Schedule(e)).say))?;
        // the programme size: the first scheduled video reel's (the core's rule, render.rs `Renderer::new`)
        let prog = steps
            .iter()
            .filter(|s| s.kind == Kind::Video)
            .filter_map(|s| s.src)
            .find_map(|id| reels.size(id))
            .filter(|&(w, h)| w > 0 && h > 0)
            .unwrap_or(pic);
        // RENDERGUARD (SR1400): the sizes and counts the reels state are the CORE's to judge. `guard_probe` builds the
        // renderer at a 1 x 1 raster with no budget (its `admit` reads every scheduled reel's facts before any buffer;
        // the black frame is 4 bytes), so a crafted size is refused by the core's `Error::Size` before the app's sums.
        guard_probe(tl, end, &reels)?;
        let vids: Vec<(u32, u32, usize, usize)> = reels.pictures();
        // review B1: checked sums; a sum that would wrap is refused by name
        let parts = Parts { files: files.unwrap_or(usize::MAX), vids, prog, pic };
        let (raster, sm) = fitted(tl, &parts, runs, pic, room);
        let Some(sm) = sm else {
            return Err(refuse(
                alloc::format!("over-room need_kib=overflow room_kib={}", room / 1024),
                String::from(budget::words::EDIT_ROOM),
            ));
        };
        let need = sm.need;
        if let Err((need, room)) = budget::admit(need, room) {
            return Err(refuse(
                alloc::format!("over-room need_kib={} room_kib={}", need / 1024, room / 1024),
                String::from(budget::words::EDIT_ROOM),
            ));
        }
        // need <= room, and need = outside + core with core >= slack (slack is c + 3(c - raw) <= 4c <= core): no underflow
        let budget_b = room.saturating_sub(sm.outside).saturating_sub(sm.slack);
        // review B3: the RENDER CORE maps every reel into the device's count (mono both sides, stereo as is, 5.1 by
        // ITU-R BS.775, STRIA-CHANNEL-MAP SR1393); `None` would keep a 5.1-only range at 6 channels. This one value
        // reaches `renderer()`, every restart and the self-test's offline leg.
        let mut opt = Options { rate: None, proxy: false, raster, channels: Some(OUT_CH as u16), ..Options::default() };
        let mut r = Renderer::new(tl, 0..end, &reels, &reels, Budget::bytes(budget_b), opt).map_err(|e| refusal(&reels, e))?;
        if let Some((rate, _)) = r.format() {
            if !(AUDIO_RATE_MIN..=AUDIO_RATE_MAX).contains(&rate) {
                opt.rate = Some(rate.clamp(AUDIO_RATE_MIN, AUDIO_RATE_MAX));
                r = Renderer::new(tl, 0..end, &reels, &reels, Budget::bytes(budget_b), opt).map_err(|e| refusal(&reels, e))?;
            }
        }
        reels.sync(tl, room.saturating_sub(need));
        if !reels.staff() {
            return Err(refuse(String::from("thread"), String::from(budget::words::EDIT_THREAD)));
        }
        let tb = tl.tb;
        let built = played(tl);
        let adm = Admission { need, room, budget_b, runs, raster };
        Ok(Player {
            path: String::from(path),
            st,
            reels,
            r,
            opt,
            adm,
            tb,
            end,
            t0: 0,
            now_t: 0,
            playing: true,
            ended: false,
            wall0: now_ms(),
            handle: 0,
            dead: false,
            opened: false,
            open_ms: 0,
            first_at: None,
            fed: 0,
            taken: 0,
            finished: None,
            sound_end: false,
            pace: Pace::start(now_ms(), 1),
            queue: Queue::default(),
            counted: 0,
            store: Store::new(),
            roomy: true,
            made: (None, 0),
            note: (0, ""),
            slow_said: false,
            soft_said: false,
            gain: 256,
            parts,
            fit_said: SizePolicy::Letterbox,
            lent_b: 0,
            still: false,
            drawing: None,
            owed: false,
            rate: 1,
            built,
            meters: None,
            refusals_said: 0,
            shown: 0,
            dropped: 0,
            by_audio: 0,
            audio_ok: false,
            tap: None,
            stopped: None,
            over: None,
            say: None,
        })
    }

    /// The open line (`:: STRIA: open path=<p> edl=1 …`).
    pub fn open_line(&self) {
        let tl = &self.st.timeline;
        let v = tl.tracks.iter().filter(|t| t.kind == Kind::Video).count();
        let a = tl.tracks.iter().filter(|t| t.kind == Kind::Audio).count();
        let (w, h) = self.r.size();
        let mut l = Line::new(b":: STRIA: open path=");
        l.put(self.path.as_bytes()).put(b" edl=1 tracks=v").dec(v as i64).put(b"a").dec(a as i64).put(b" reels=").dec(self.reels.reels.len() as i64);
        l.put(b" dur_ms=").dec(ms_of(self.end, self.tb) as i64).put(b" size=").dec(w as i64).put(b"x").dec(h as i64).put(b" rate=");
        match self.r.format() {
            Some((rate, _)) => l.dec(rate as i64),
            None => l.put(b"none"),
        };
        l.put(b" need_kib=").dec((self.adm.need / 1024) as i64).put(b" room_kib=").dec((self.adm.room / 1024) as i64).put(b" ::");
        l.wire();
    }

    /// The playing range's end (ticks).
    pub fn end(&self) -> i64 {
        self.end
    }

    /// A fresh renderer over `range` at the open's budget and options (a seek's, or the self-test's offline leg's).
    pub fn renderer(&self, range: core::ops::Range<i64>) -> Result<Renderer<Reels>, render::Error> {
        Renderer::new(&self.st.timeline, range, &self.reels, &self.reels, Budget::bytes(self.adm.budget_b), self.opt)
    }

    /// The window's picture area is `pic` now: the raster follows it when the room admits the change (else the pictures are
    /// scaled as they were), and a still picture is drawn again.
    pub fn resized(&mut self, pic: (u32, u32)) {
        self.parts.pic = pic;
        self.still = true; // one under way at this raster goes on: it is drawn for the window as it is then
        let (raster, sm) = fitted(&self.st.timeline, &self.parts, self.adm.runs, pic, self.adm.room);
        if raster == self.opt.raster {
            return;
        }
        let Some(sm) = sm else { return };
        if budget::admit(sm.need, self.adm.room).is_err() {
            return;
        }
        (self.opt.raster, self.adm.raster, self.adm.need) = (raster, raster, sm.need);
        self.adm.budget_b = self.adm.room.saturating_sub(sm.outside).saturating_sub(sm.slack);
        self.drawing = None;
        if self.playing {
            self.restart(self.now_t, now_ms());
        }
    }

    /// The programme's size (the open's first scheduled picture).
    pub fn prog(&self) -> (u32, u32) {
        self.parts.prog
    }

    /// The timeline (`st`) was edited: what the admission counts is counted again (a budget the edit no longer leaves is 0
    /// and the core names what it leaves out), then the playhead's picture is owed, or play goes on from it. An edit that
    /// changes no picture and no sound (a marker, a mark) touches nothing.
    pub fn edited(&mut self) {
        let now = played(&self.st.timeline);
        if now == self.built {
            return self.go(self.st.playhead);
        }
        self.built = now;
        self.reels.sync(&self.st.timeline, self.adm.room.saturating_sub(self.adm.need));
        self.end = self.st.timeline.end_playing();
        if let Ok((_, runs, Some(files))) = weigh(&self.st.timeline, self.end, &self.reels) {
            (self.adm.runs, self.parts.files) = (runs, files);
            if let (raster, Some(sm)) = fitted(&self.st.timeline, &self.parts, runs, self.parts.pic, self.adm.room) {
                (self.opt.raster, self.adm.raster, self.adm.need) = (raster, raster, sm.need);
                self.adm.budget_b = self.adm.room.saturating_sub(sm.outside).saturating_sub(sm.slack);
            }
        }
        (self.stopped, self.still, self.drawing, self.over) = (None, true, None, None);
        let t = self.st.playhead;
        if self.playing {
            self.restart(t, now_ms());
        } else {
            (self.now_t, self.ended) = (t.clamp(0, self.end), false);
        }
    }

    /// The playhead goes to tick `t`: its picture while paused, play from there while playing. Where it already is: nothing.
    pub fn go(&mut self, t: i64) {
        self.st.seek(t);
        if t == self.now_t && !self.ended {
            return;
        }
        if self.playing {
            self.restart(t, now_ms());
        } else {
            (self.now_t, self.ended, self.still, self.over) = (t.clamp(0, self.end), false, true, None);
        }
    }

    /// Play forward at `rate` (the shuttle). Between two rates above 1 only the clock changes: the sound is already off.
    pub fn run(&mut self, rate: i64) {
        let was = core::mem::replace(&mut self.rate, rate.max(1));
        if self.playing && was > 1 && self.rate > 1 {
            (self.t0, self.wall0) = (self.now_t, now_ms());
            return;
        }
        if self.playing && was == self.rate {
            return;
        }
        let t = if self.ended { 0 } else { self.now_t };
        self.playing = true;
        self.restart(t, now_ms());
    }

    /// The memory the pictures under the playhead take, lent to an export (export.rs) whose encoder holds `per_px` bytes a
    /// pixel: the renderer goes, and the export's own is admitted at the programme's size. Refused in words.
    pub fn lend(&mut self, per_px: usize) -> Result<(), String> {
        let small = Options { raster: Some((1, 1)), ..self.opt };
        self.r = Renderer::new(&self.st.timeline, 0..self.end, &self.reels, &self.reels, Budget::bytes(0), small).map_err(|e| refusal(&self.reels, e).say)?;
        self.drawing = None;
        self.reels.settle();
        self.reels.offline();
        self.reels.sync(&self.st.timeline, 0);
        let (w, h) = self.parts.prog;
        let enc = budget::mul(budget::mul(w as usize, h as usize).unwrap_or(usize::MAX), per_px);
        let sm = sums(self.parts.files, &self.parts.vids, self.adm.runs, self.parts.prog, None);
        let need = enc.zip(sm.as_ref()).and_then(|(e, s)| budget::add(e, s.need)).unwrap_or(usize::MAX);
        if budget::admit(need, self.adm.room).is_err() {
            return Err(String::from(budget::words::EXPORT_ROOM));
        }
        let sm = sm.expect("need is a sum of it");
        self.lent_b = self.adm.room.saturating_sub(sm.outside).saturating_sub(sm.slack).saturating_sub(enc.unwrap_or(0));
        Ok(())
    }

    /// A renderer for the export over `range`, at the programme's size, on what [`lend`](Self::lend) admitted.
    pub fn lent(&self, range: core::ops::Range<i64>) -> Result<Renderer<Reels>, String> {
        let opt = Options { raster: None, ..self.opt };
        Renderer::new(&self.st.timeline, range, &self.reels, &self.reels, Budget::bytes(self.lent_b), opt).map_err(|e| refusal(&self.reels, e).say)
    }

    /// The export is over: the playhead's picture is owed again.
    pub fn lent_back(&mut self) {
        self.reels.sync(&self.st.timeline, self.adm.room.saturating_sub(self.adm.need));
        (self.still, self.stopped, self.ended) = (true, None, false);
        self.reels.pass();
    }

    /// A picture is due on this pass or the next: the editor's scans wait.
    pub fn busy(&self) -> bool {
        self.still || self.playing
    }

    /// The picture under a playhead that stands still, by a renderer of its own. `true` = the window's picture changed.
    /// While its picture is being decoded it stays owed, and the next pass goes on with it.
    fn draw_still(&mut self, now: u64, win: &mut Win) -> bool {
        self.still = false;
        if self.end <= 0 {
            self.drawing = None;
            win.black(); // every clip is gone
            return true;
        }
        let want = self.now_t.clamp(0, (self.end - 1).max(0));
        let (t, turned) = match self.drawing {
            Some(d) if d.t == want || (d.t < want && ms_of(want - d.t, self.tb) <= ON_MS) => (want, None),
            Some(d) if now.saturating_sub(d.turned.unwrap_or(now)) < TURN_MS => (d.t, d.turned.or(Some(now))),
            _ => {
                match self.renderer(want..self.end) {
                    Ok(r) => self.r = r, // the one before stops here
                    Err(e) => {
                        self.stop_on(want, &e);
                        return true;
                    }
                }
                (want, None)
            }
        };
        self.drawing = Some(Drawing { t, turned });
        let mut sink = WinOut { win, tl: &self.st.timeline, said: &mut self.fit_said, tap: None, shown: false, note: self.over.as_deref() };
        let v = self.r.video(&mut self.reels, Some(t), &mut sink);
        let shown = sink.shown;
        match v {
            Ok(Video::Waiting { .. }) => self.still = true,
            Ok(_) => {
                self.reels.stepped();
                self.drawing = None;
                self.still = t != want;
            }
            Err(e) => {
                self.drawing = None;
                self.stop_on(t, &e);
                return true;
            }
        }
        shown
    }

    /// Close the stream (what is queued does not play).
    pub fn audio_stop(&mut self) {
        if self.handle > 0 {
            sys(SYS_AUDIO_CLOSE, self.handle as u64, 0, 0, 0);
        }
        self.handle = 0;
    }

    /// Restart from tick `t` (clamped to the range): a NEW renderer, the stream closed (it reopens next pass).
    fn restart(&mut self, t: i64, now: u64) {
        self.audio_stop();
        self.reels.anew();
        let t = t.clamp(0, self.end);
        match self.renderer(t..self.end) {
            Ok(r) => self.r = r,
            Err(e) => self.stop_on(t, &e),
        }
        (self.t0, self.now_t, self.wall0) = (t, t, now);
        (self.first_at, self.fed, self.taken, self.finished, self.sound_end, self.opened) = (None, 0, 0, None, self.rate != 1, false);
        (self.pace, self.queue, self.counted) = (Pace::start(now, self.rate), Queue::default(), 0);
        self.store.clear();
        self.made = (None, 0);
        self.over = None;
        if let Some(m) = self.meters.as_mut() {
            m.open();
        }
        self.refusals_said = 0;
        (self.ended, self.drawing, self.owed) = (false, None, false);
    }

    fn stop_on(&mut self, out_t: i64, e: &render::Error) {
        let words = alloc::format!("{:?}", e);
        Line::new(b":: STRIA: edl stop out_t=").dec(out_t).put(b" error=").put(ui::fit(&words, 160).as_bytes()).put(b" ::").wire();
        self.stopped = Some(words);
        self.say = Some(stop_words(&self.reels, e));
        self.playing = false;
        self.store.clear();
        self.audio_stop();
    }

    /// The clock in ticks (R2.4): the stream's played frames when it runs, the held first picture while it arms, else
    /// the wall since this renderer started. Never runs back.
    fn clock(&mut self, now: u64) -> i64 {
        if self.pace.stands() {
            return self.now_t.max(self.t0);
        }
        if self.handle > 0 {
            let p = sys(SYS_AUDIO_POS, self.handle as u64, AUDIO_POS_PLAYED, 0, 0);
            if p < 0 {
                self.audio_stop();
                self.dead = true;
            } else if p > 0 {
                self.audio_ok = true;
                self.queue.played(self.first_at.unwrap_or(0) + p as u64);
                let drained = self.finished.is_some() && p as u64 >= self.fed;
                if let (false, Some((rate, _)), Some(at)) = (drained, self.r.format(), self.first_at) {
                    let t = ((at + p as u64) as u128 * self.tb.den as u128 / (rate.max(1) as u128 * self.tb.num.max(1) as u128)) as i64;
                    self.by_audio += 1;
                    return t.max(self.now_t);
                }
            } else if now.saturating_sub(self.open_ms) < AUDIO_WAIT_MS {
                return self.now_t.max(self.t0); // the ring is arming: the picture holds
            } else {
                // the stream never ran (Session::clock's `never-ran` rule): the wall takes the clock, the counter the sound
                Line::new(b":: STRIA: edl audio handle=").dec(self.handle).put(b" state=never-ran ::").wire();
                self.audio_stop();
                self.dead = true;
            }
        }
        (self.t0 + ticks(now.saturating_sub(self.wall0) as u128 * self.rate.max(1) as u128 * 1_000_000, self.tb)).max(self.now_t)
    }

    /// The clock and the sound stand until the picture is there: the stream goes, what it has not played is kept.
    fn stand(&mut self) {
        if self.handle > 0 {
            let p = sys(SYS_AUDIO_POS, self.handle as u64, AUDIO_POS_PLAYED, 0, 0);
            self.queue.played(self.first_at.unwrap_or(0) + p.max(0) as u64);
        }
        self.audio_stop();
        self.queue.closed();
        (self.first_at, self.fed, self.finished, self.opened) = (None, 0, None, false);
    }

    /// A second, in ticks.
    fn second(&self) -> i64 {
        ticks(1_000_000_000, self.tb).max(1)
    }

    /// The next picture the renderer has not made: its tick.
    fn next_step(&mut self) -> Option<i64> {
        let (made, from) = self.made;
        let steps = self.r.steps();
        let i = (from..steps.len()).find(|&i| steps[i].kind == Kind::Video && made.is_none_or(|m| steps[i].out_t > m));
        self.made.1 = i.unwrap_or(steps.len());
        i.map(|i| steps[i].out_t)
    }

    /// The clock has stood in the middle of play: room for a second's pictures, out of what the admission left over (what the
    /// sequences keep is theirs), and no more than the heap has now. The self-test compares pictures, so its are kept at their
    /// own size.
    fn make_room(&mut self) {
        let spare = self.adm.room.saturating_sub(self.adm.need).saturating_sub(self.reels.seqs.len().saturating_mul(super::seq::KEPT_BYTES)).min(budget::room().saturating_sub(budget::SIDE));
        let (now, to) = (self.now_t, self.now_t.saturating_add(self.second()));
        let n = self.r.steps().iter().filter(|s| s.kind == Kind::Video && s.out_t > now && s.out_t <= to).count();
        self.roomy = self.store.open(spare, n + 1, self.r.size(), self.tap.is_some());
        let mut l = Line::new(b":: STRIA: edl ahead out_t=");
        l.dec(now).put(b" pictures=").dec(n as i64).put(b" room_kib=").dec((spare / 1024) as i64).put(b" shrink=");
        if self.roomy { l.dec(self.store.shrink() as i64) } else { l.put(b"none") };
        l.put(b" ::").wire();
    }

    /// The pass's picture out of those made ahead, and more of them made. What [`Renderer::video`] would say of the clock's
    /// tick, whether the window changed, and how the next second is.
    fn from_store(&mut self, win: &mut Win, note: Option<&'static str>) -> Result<(Video, bool, Second), render::Error> {
        let (t0, now, second) = (now_ms(), self.now_t, self.second());
        let (mut state, mut shown) = (Second::Making, false);
        loop {
            let next = self.next_step();
            // without the room only the picture under the clock is made
            let Some(t) = want(next, now, if self.roomy { second } else { 0 }) else {
                state = if self.roomy { Second::Made } else { Second::NoRoom };
                break;
            };
            let mut kept = true;
            let v = if t <= now {
                // due already: straight to the window
                let mut sink = WinOut { win: &mut *win, tl: &self.st.timeline, said: &mut self.fit_said, tap: self.tap.as_mut(), shown: false, note };
                let v = self.r.video(&mut self.reels, Some(t), &mut sink)?;
                shown |= sink.shown;
                if matches!(v, Video::Shown(_)) {
                    // and what is kept from before it is passed over; while it is waited for, that is shown (C70)
                    self.dropped += self.store.due(now).map_or(0, |d| d.3 + 1);
                }
                v
            } else {
                let mut sink = Keep { store: &mut self.store, kept: true };
                let v = self.r.video(&mut self.reels, Some(t), &mut sink)?;
                kept = sink.kept;
                v
            };
            match v {
                Video::Shown(at) | Video::Skipped(at) => {
                    self.made.0 = Some(at);
                    self.reels.stepped();
                }
                Video::Waiting { .. } => break,
                Video::NotDue | Video::End => {
                    self.made.0 = Some(t);
                    continue;
                }
            }
            if !kept {
                // another program took the memory, and a quarter of the sides does not fit either: this picture is passed over,
                // and from here only the clock's is made, so when that one is late the clock and the sound stand (C62)
                self.dropped += 1;
                self.roomy = false;
                break;
            }
            if now_ms().saturating_sub(t0) >= MAKE_MS {
                break;
            }
        }
        let mut sink = WinOut { win, tl: &self.st.timeline, said: &mut self.fit_said, tap: self.tap.as_mut(), shown: false, note };
        if let Some((at, (w, h), px, passed)) = self.store.due(now) {
            sink.present(at, w, h, px);
            self.dropped += passed;
        }
        shown |= sink.shown;
        let v = match self.next_step() {
            Some(at) if at <= now => Video::Waiting { at },
            None if self.store.is_empty() => Video::End,
            _ => Video::NotDue,
        };
        Ok((v, shown, state))
    }

    /// One pass of the program's loop. `true` = the window's picture changed.
    pub fn tick(&mut self, now: u64, win: &mut Win) -> bool {
        if !self.playing || self.ended {
            self.reels.pass();
            return self.still && self.draw_still(now, win);
        }
        self.reels.pass();
        self.still = false;
        // 1. the stream, once per renderer
        if let Some((rate, ch)) = self.r.format() {
            let some = !self.sound_end || !self.queue.is_empty();
            if self.rate == 1 && !self.pace.stands() && some && !self.opened && !self.dead && self.handle <= 0 {
                self.opened = true;
                // the device is opened stereo always (`OUT_CH`); the core hands 1 or 2 (Options.channels). Any other
                // count is refused by name (review B3), never written with channels dropped.
                let h = if (1..=OUT_CH as u16).contains(&ch) { sys(SYS_AUDIO_OPEN, rate as u64, OUT_CH as u64, 16, 0) } else { una_abi::EINVAL };
                if h == una_abi::EINVAL && !(1..=OUT_CH as u16).contains(&ch) {
                    Line::new(b":: STRIA: edl audio refused reason=channels channels=").dec(ch as i64).put(b" ::").wire();
                }
                self.open_ms = now;
                if h > 0 {
                    self.handle = h;
                } else {
                    self.dead = true;
                }
                let mut l = Line::new(b":: STRIA: edl audio handle=");
                l.dec(h).put(b" rate=").dec(rate as i64).put(b" state=").put(if h > 0 { b"open" as &[u8] } else { b"refused" }).put(b" ::");
                l.wire();
            }
        }
        // 2. the sound, as far as the sink takes: first what a stream before this one did not play
        if self.handle > 0 && !self.queue.given() {
            let (h, at) = (self.handle as u64, self.queue.from());
            let mut r = 0;
            let n = self.queue.give(AUDIO_WRITE_MAX, |b| {
                r = sys(SYS_AUDIO_WRITE, h, b.as_ptr() as u64, b.len() as u64, 0);
                r.max(0) as usize
            });
            if n > 0 {
                self.first_at.get_or_insert(at);
                self.fed += n;
            }
            if r < 0 && r != EAGAIN {
                self.audio_stop();
                self.dead = true;
            }
        }
        if !self.sound_end && !self.pace.stands() && (self.handle <= 0 || self.queue.given()) {
            let ch = self.r.format().map_or(2, |f| f.1.max(1) as usize);
            let rate = self.r.format().map_or(48_000, |f| f.0);
            loop {
                let res = if self.handle > 0 {
                    let mut out = AudioOut { h: self.handle, gain: self.gain, ch, first_at: &mut self.first_at, fed: &mut self.fed, queue: &mut self.queue, taken: &mut self.taken, dead: false, tap: self.tap.as_mut(), rate, meters: self.meters.as_mut() };
                    let r = self.r.sound(&mut self.reels, &mut out);
                    if out.dead {
                        self.audio_stop();
                        self.dead = true;
                    }
                    r
                } else {
                    let due = self.counted + render::samples(now.saturating_sub(self.wall0) as i64 * 1_000_000, rate).max(0) as u64;
                    let mut out = CountOut { gain: self.gain, ch, due, taken: &mut self.taken, tap: self.tap.as_mut(), rate, meters: self.meters.as_mut() };
                    self.r.sound(&mut self.reels, &mut out)
                };
                match res {
                    Ok(Sound::Wrote(_)) => continue,
                    // LIVEGROW (SR1431): no reel here grows (`Source::growth` is the default Fixed), so Waiting is not met
                    Ok(Sound::Full) | Ok(Sound::Waiting { .. }) => break,
                    Ok(Sound::End) => {
                        self.sound_end = true;
                        break;
                    }
                    Err(e) => {
                        let t = self.now_t;
                        self.stop_on(t, &e);
                        return true;
                    }
                }
            }
        }
        if self.sound_end && self.queue.given() && self.handle > 0 && self.finished.is_none() && sys(SYS_AUDIO_WRITE, self.handle as u64, 0, 0, 0) == 0 {
            self.finished = Some(now);
        }
        // 3. the clock, 4. the picture due
        self.now_t = self.clock(now);
        self.st.seek(self.now_t);
        let before = self.r.report().dropped;
        let note = (now < self.note.0).then_some(self.note.1);
        let (mut second, mut shown) = (Second::Made, false);
        let v = if self.pace.ahead() {
            self.from_store(win, note).map(|(v, s, m)| {
                (shown, second) = (s, m);
                v
            })
        } else {
            let mut sink = WinOut { win, tl: &self.st.timeline, said: &mut self.fit_said, tap: self.tap.as_mut(), shown: false, note };
            let v = self.r.video(&mut self.reels, Some(self.now_t), &mut sink);
            shown = sink.shown;
            if let Ok(Video::Shown(at) | Video::Skipped(at)) = v {
                self.made.0 = Some(at);
            }
            v
        };
        self.dropped += self.r.report().dropped - before;
        let v = match v {
            Ok(v) => v,
            Err(e) => {
                let t = self.now_t;
                self.stop_on(t, &e);
                return true;
            }
        };
        if shown {
            self.shown += 1;
        }
        self.owed = matches!(v, Video::Waiting { .. });
        if !self.owed {
            self.reels.stepped();
        }
        let was = self.pace.ahead();
        match self.pace.seen(now, self.owed, second, self.rate) {
            Turn::On => {}
            Turn::Stand => {
                self.stand();
                if !was || !self.roomy {
                    self.make_room();
                }
            }
            Turn::Go => (self.t0, self.wall0, self.counted) = (self.now_t, now, self.taken),
            Turn::Pause => {
                self.playing = false;
                self.audio_stop();
                self.store.clear();
                self.say = Some(String::from(budget::words::EDIT_STILL));
                self.over = self.say.clone(); // a resize draws the picture again
                Line::new(b":: STRIA: edl paused out_t=").dec(self.now_t).put(b" why=room ::").wire();
                return true;
            }
        }
        if !self.soft_said && !self.pace.stands() && self.store.shrink() > 1 && now >= self.note.0 {
            self.soft_said = true;
            self.note = (now + crate::SLOW_SAY_MS, budget::words::EDIT_SOFT);
            self.say = Some(String::from(budget::words::EDIT_SOFT));
        }
        if !self.slow_said && (self.roomy || !self.pace.soon()) && self.pace.slow(now) {
            self.slow_said = true;
            self.note = (now + crate::SLOW_SAY_MS, budget::words::EDIT_SLOW);
            self.say = Some(String::from(budget::words::EDIT_SLOW)); // over the picture that stands
            Line::new(b":: STRIA: edl slow out_t=").dec(self.now_t).put(b" shown=").dec(self.shown as i64).put(b" ::").wire();
        }
        // 5. the budget's refusals, named once each
        let all = self.r.refusals();
        let fresh: Vec<render::Refusal> = all[self.refusals_said.min(all.len())..].to_vec();
        for f in fresh {
            let mut l = Line::new(b":: STRIA: edl refusal out_t=");
            l.dec(f.out_t).put(b" what=").put(f.what.as_bytes()).put(b" need=").dec(f.need as i64).put(b" free=").dec(f.free as i64).put(b" ::");
            l.wire();
            self.refusals_said += 1;
        }
        // 6. the end: the last picture and the sound played out (or no stream)
        if v == Video::End && self.sound_end {
            // sound kept from a stand still has its stream to come
            let kept = self.rate == 1 && !self.dead && !self.queue.given();
            let drained = !kept && self.handle <= 0
                || self.finished.is_some_and(|at| {
                    let p = sys(SYS_AUDIO_POS, self.handle as u64, AUDIO_POS_PLAYED, 0, 0);
                    p < 0 || p as u64 >= self.fed || now.saturating_sub(at) > DRAIN_MS
                });
            if drained {
                self.ended = true;
                self.playing = false;
                self.rate = 1;
                self.audio_stop();
                self.now_t = self.end;
                self.say = self.reels.left().played().map(String::from);
                let mut l = Line::new(b":: STRIA: edl end shown=");
                l.dec(self.shown as i64).put(b" dropped=").dec(self.dropped as i64).put(b" refusals=").dec(self.refusals_said as i64);
                l.put(b" damaged=").dec(self.reels.damaged.count() as i64);
                l.put(b" clock=").put(self.clock_word().as_bytes()).put(b" ::");
                l.wire();
            }
        }
        shown
    }

    /// Which clock moved the pictures: the stream's when it timed at least half of them.
    pub fn clock_word(&self) -> &'static str {
        if self.by_audio > 0 && self.by_audio * 2 >= self.shown { "audio" } else { "wall" }
    }
}

impl crate::Play for Player {
    fn pos(&self) -> bar::Pos {
        bar::Pos { media_ms: ms_of(self.now_t, self.tb), dur_ms: ms_of(self.end, self.tb), playing: self.playing, ended: self.ended, stopped: self.stopped.is_some() }
    }
    fn set_playing(&mut self, on: bool) {
        if on == self.playing {
            return;
        }
        self.rate = 1;
        if on {
            let t = if self.ended || self.now_t >= self.end { 0 } else { self.now_t };
            self.playing = true;
            self.restart(t, now_ms());
        } else {
            self.playing = false;
            self.audio_stop();
            self.store.clear();
            self.still |= core::mem::take(&mut self.owed); // the picture it stopped before
        }
    }
    fn seek(&mut self, ms: u64) {
        self.go(ticks(ms as u128 * 1_000_000, self.tb).min(self.end));
    }
    fn set_gain(&mut self, g: i32) {
        self.gain = g;
    }
}

/// The sink of the pictures made ahead.
struct Keep<'a> {
    store: &'a mut Store<budget_core::Held>,
    kept: bool,
}

impl FrameSink for Keep<'_> {
    fn present(&mut self, out_t: i64, w: u32, h: u32, rgba: &[u8]) {
        self.kept = self.store.fit(out_t, (w, h), rgba, budget::held);
    }
}

/// The window's sink: the picture fitted into the window's picture rect, its rows presented.
struct WinOut<'a> {
    win: &'a mut Win,
    tl: &'a Timeline,
    said: &'a mut SizePolicy,
    tap: Option<&'a mut Tap>,
    shown: bool,
    /// Said over the picture.
    note: Option<&'a str>,
}

impl WinOut<'_> {
    /// The reel tick `at` shows and its size policy: the clip on the highest video track the schedule shows (moved from the
    /// kernel's vplay.rs `present_policy`, NLESIZEPOLICY).
    fn policy(&self, at: i64) -> Option<(&str, SizePolicy)> {
        let (t, c) = timeline_core::schedule::top(self.tl, Kind::Video, at)?;
        let s = self.tl.source(self.tl.tracks[t].clips[c].src)?;
        Some((&s.reel, s.size_policy))
    }
}

impl FrameSink for WinOut<'_> {
    fn present(&mut self, out_t: i64, w: u32, h: u32, rgba: &[u8]) {
        if let Some(t) = self.tap.as_mut() {
            t.frames.push((out_t, fnv1a(rgba)));
            t.at_ms.push(crate::sys::now_ms());
        }
        // a reel shown at its own size is not scaled; Fill and Stretch are the core's, into the programme's picture
        let (reel, fit) = self.policy(out_t).map_or((String::new(), SizePolicy::Letterbox), |(r, f)| (String::from(r), f));
        let (w, h, mut dst) = (w as usize, h as usize, self.win.dst());
        let bx = (dst.w, dst.h);
        let own = if fit == SizePolicy::Adopt { dst.adopt_rgba(rgba, w, h) } else { None };
        if own.is_none() {
            dst.place_rgba(rgba, w, h);
        }
        if core::mem::replace(self.said, fit) != fit {
            let (dw, dh) = own.unwrap_or_else(|| {
                let r = yuv_core::scale::fit(w.max(1), h.max(1), bx.0.max(1), bx.1.max(1));
                (r.w, r.h)
            });
            let mut l = Line::new(b":: STRIA: edl present fit=");
            l.put(fit.name().as_bytes()).put(b" reel=").put(reel.as_bytes());
            for (word, (a, b)) in [(b" frame=" as &[u8], (w, h)), (b" box=", bx), (b" drawn=", (dw, dh))] {
                l.put(word).dec(a as i64).put(b"x").dec(b as i64);
            }
            l.put(b" ::").wire();
        }
        if let Some(w) = self.note {
            crate::caption(self.win, w);
        }
        self.win.present_rows(0, self.win.pic_h());
        self.shown = true;
    }
}

/// The stream's sink: whole frames, at most `AUDIO_WRITE_MAX` bytes a write, through the one Q8 gain stage.
/// The device's channel count: stereo always (STRIA-CHANNEL-MAP).
const OUT_CH: usize = 2;

struct AudioOut<'a> {
    h: i64,
    gain: i32,
    ch: usize,
    first_at: &'a mut Option<u64>,
    fed: &'a mut u64,
    queue: &'a mut Queue,
    taken: &'a mut u64,
    dead: bool,
    tap: Option<&'a mut Tap>,
    rate: u32,
    meters: Option<&'a mut Meters>,
}

impl PcmSink for AudioOut<'_> {
    fn taps(&self) -> bool {
        self.meters.is_some()
    }
    fn track(&mut self, _at: u64, track: usize, pcm: &[i16]) {
        if let Some(m) = self.meters.as_mut() {
            m.push(track, self.rate, self.ch, pcm);
        }
    }
    fn write(&mut self, at: u64, pcm: &[i16]) -> usize {
        if self.dead {
            return 0;
        }
        // the device is ALWAYS stereo (STRIA-CHANNEL-MAP: a seek between a mono and a stereo stretch must not reopen
        // it): a mono programme is duplicated L = R, a stereo one written as is. Any other count is a refusal (review
        // B3: the downmix is the core's, `Options.channels`), never a silent drop of channels 3+.
        let ch = self.ch.max(1);
        if ch > OUT_CH {
            Line::new(b":: STRIA: edl audio refused reason=channels channels=").dec(ch as i64).put(b" ::").wire();
            self.dead = true;
            return 0;
        }
        let fsz = 2 * OUT_CH;
        let frames = (pcm.len() / ch).min(AUDIO_WRITE_MAX / fsz);
        if frames == 0 {
            return 0;
        }
        let mut b: Vec<u8> = Vec::with_capacity(frames * fsz);
        for f in pcm[..frames * ch].chunks_exact(ch) {
            let (l, r) = (f[0], if ch == 1 { f[0] } else { f[1] });
            b.extend_from_slice(&media::gained(l as i64, self.gain).to_le_bytes());
            b.extend_from_slice(&media::gained(r as i64, self.gain).to_le_bytes());
        }
        let r = sys(SYS_AUDIO_WRITE, self.h as u64, b.as_ptr() as u64, b.len() as u64, 0);
        if r > 0 {
            let k = r as usize / fsz;
            if self.first_at.is_none() {
                *self.first_at = Some(at);
            }
            self.queue.took(at, &b[..k * fsz]);
            *self.fed += k as u64;
            *self.taken += k as u64;
            if let Some(t) = self.tap.as_mut() {
                t.pcm_taken += k as u64;
                // the tap hashes the programme's frames as the renderer gave them (its channel count), as CountOut does
                let mut src_b: Vec<u8> = Vec::with_capacity(k * 2 * ch);
                for &x in &pcm[..k * ch] {
                    src_b.extend_from_slice(&media::gained(x as i64, self.gain).to_le_bytes());
                }
                t.fold(&src_b);
            }
            k
        } else if r == EAGAIN {
            0
        } else {
            self.dead = true;
            0
        }
    }
}

/// No stream (aarch64's `refused`, x86 with no sink, a dead stream): the frames are taken at the wall's pace, counted,
/// hashed as `AudioOut` hashes them, and discarded.
struct CountOut<'a> {
    gain: i32,
    ch: usize,
    due: u64,
    taken: &'a mut u64,
    tap: Option<&'a mut Tap>,
    rate: u32,
    meters: Option<&'a mut Meters>,
}

impl PcmSink for CountOut<'_> {
    fn taps(&self) -> bool {
        self.meters.is_some()
    }
    fn track(&mut self, _at: u64, track: usize, pcm: &[i16]) {
        if let Some(m) = self.meters.as_mut() {
            m.push(track, self.rate, self.ch, pcm);
        }
    }
    fn write(&mut self, _at: u64, pcm: &[i16]) -> usize {
        let k = ((pcm.len() / self.ch) as u64).min(self.due.saturating_sub(*self.taken)) as usize;
        if k == 0 {
            return 0;
        }
        if let Some(t) = self.tap.as_mut() {
            let mut b: Vec<u8> = Vec::with_capacity(k * self.ch * 2);
            for &x in &pcm[..k * self.ch] {
                b.extend_from_slice(&media::gained(x as i64, self.gain).to_le_bytes());
            }
            t.pcm_taken += k as u64;
            t.fold(&b);
        }
        *self.taken += k as u64;
        k
    }
}
