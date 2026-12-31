// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
// STRIAHOME C5 (LEDGER SR10270; DESIGN-CUT0-CUT1.md R2.6, R2.7, R3.1, R3.3, R3.6, R3.8, R4.1, R4.3, R5.1): the EDL legs
// that ride `tests stria`. The kernel spawns `["STRIA.ELF", <TEST.WEBM>]` and waits for ONE `:: STRIA: end` line; the
// app runs these legs only when argv[0] is exactly `STRIA.ELF`, argv[1] is one of its own sample paths, and the
// builder's manifest `<dir>/STRIA.SELFTEST` says `film TEST.WEBM`. After the film leg (the main loop, unchanged), and
// with the film's session dropped:
//   ref     — STRIAREL.WEBM read ONCE; its VP8 track decoded from packet 0 by the app's own `VDec::decode_pic`, the
//             picture each fixture step must show hashed (FNV-1a 64 of `Planes::rgba_into`), the dissolve's 4 steps
//             built by `vmix::mix_step` of the two reference pictures at (j+1)/5; its Vorbis track decoded from the top
//             by audio_core and each sample `to_i16`'d. Neither goes through `edl::source`.
//   offline — the fixture EDL through the render core's step API: 20 pictures and 2 audio runs, compared exactly.
//   live    — the same EDL through `edl::play::Player::tick` (the main loop's), with the real window and sound sinks.
//   room    — the room rule's override (4096 B): refused `over-room` before any decoder, the refusal on the window.
// One end line carries the film's fields first (the kernel reads `frames=` and `drift_ms=` by first occurrence), then
// the EDL's. A slow lane ends `UNSHOWN` before the kernel's wait (R4.1), never PASS.

use alloc::string::String;
use alloc::vec::Vec;
use core::sync::atomic::{AtomicBool, AtomicU64, Ordering};

use demux_core::Demuxer;
use timeline_core::render::{self, Next};
use timeline_core::schedule::Frac;
use timeline_core::view::fnv1a;
use timeline_core::{Timebase, TransitionKind};
use una_abi::{input_ev_payload, input_ev_type, INPUT_EV_CLOSE_REQ, INPUT_EV_KEY_DOWN, KEY_ESC, SYS_SBRK};

use crate::edl::play::Tap;
use crate::media::VDec;
use crate::reader::Found;
use crate::sys::{exit, now_ms, sleep_ms, sys};
use crate::{budget, Line, Win, DIM, TESTF};

/// Set where the trigger matches: the panic handler's oom end then names the EDL (R4.2).
pub static ARMED: AtomicBool = AtomicBool::new(false);
/// `_start`'s second statement: the self-test's clock origin (R4.1).
pub static T0: AtomicU64 = AtomicU64::new(0);

/// The app's own wall for the self-test. COPIED from the kernel's `WAIT_MS` (120 s, kernel striaapp.rs:41), less 5 s
/// for the spawn, the film open and the serial write. If that number changes, this one changes with it.
const SELFTEST_DEADLINE_MS: u64 = 115_000;
/// What the sound leg is given (ms): eight clips of a few seconds, decoded one and a half times.
const SOUND_MS: u64 = 4_000;
/// What the face leg is given (ms): two files copied, about ten saves, twenty pictures exported.
const FACE_MS: u64 = 8_000;

/// The fixture's fixed names, beside argv[1] (R3.1, R3.3).
const MANIFEST: &str = "STRIA.SELFTEST";
const FILM: &str = "TEST.WEBM";
const EDL: &str = "STRIAEDL.EDL";
const REEL: &str = "STRIAREL.WEBM";

/// The fixture's shape (R2.7, R4.3): 25 fps; event 001 shows source ticks 12.. at out 0..10, event 002 source ticks
/// 30.. at out 10..20 with a 4-step dissolve from 001's handle (source ticks 22..26); the sound is two unity runs cut at
/// out tick `A_CUT`: source ticks 12.. at out 0..14 and 34.. at out 14..20.
///
/// DESIGN vs CODE (R4.3 put the sound cut at out 10, under the dissolve): timeline_core `Timeline::crossfade_of`
/// (lib.rs, NLE3b/STRIAXFADEPAIRTOP) makes an audio cut that sits at a video dissolve between the same sources an
/// audio CROSSFADE of the dissolve's length, so R4.3's sound was three runs, the middle one two layers (measured:
/// `:: STRIA: unfit-layer run=1 out_t=10 len=4 layers=2 …`, runs-cut1.txt x86 run 12). The code wins: the sound cut
/// moves to the dissolve's end, where no transition pairs it, and both runs stay unity.
/// HAND-KEPT PAIR (review condition 7): these constants and the builder's generated `STRIAEDL.EDL` rows
/// (unaos/builder/src/main.rs, the `"STRIAEDL.EDL"` arm; its test `testf_generated_rows_stage` asserts rows 003/004)
/// say the same edit; change both.
const STEPS: usize = 20;
const CUT_SRC: i64 = 12;
const IN_SRC: i64 = 30;
const OUT_SRC: i64 = 22;
const DISSOLVE: i64 = 4;
const RUN_TICKS: i64 = 10;
/// The sound's cut (out tick) and each run's (source start tick, length in ticks).
const A_CUT: i64 = RUN_TICKS + DISSOLVE;
const A_RUNS: [(i64, i64); 2] = [(CUT_SRC, A_CUT), (IN_SRC + DISSOLVE, STEPS as i64 - A_CUT)];
/// The sound mutation's shift (1 ms at 44.1 kHz): each reference span must differ from itself shifted by it (R2.7).
const SHIFT: usize = 44;
/// The room leg's override (review B4): over the reel's cost (its cursor and kept blocks, 320 KiB, and its table), under the edit's need (~6.5 MiB measured).
const ROOM_EDIT: usize = 1 << 20;
/// The reel leg's override: under the reel's cursor, so `Reels::load` refuses it by name before reading it.
const ROOM_REEL: usize = 4096;
/// The sentinel the live and room legs paint before they run (R2.7).
const SENTINEL: u32 = 0x00FF00;

/// The self-test's trigger (R3.3). `Some(dir)` when armed; `manifest_ok` false when its edl/reel rows differ.
pub struct Armed {
    pub dir: String,
    pub manifest_ok: bool,
}

pub fn trigger() -> Option<Armed> {
    let a = una_abi::args()?;
    if a.get(0)? != b"STRIA.ELF" {
        return None;
    }
    let p = core::str::from_utf8(a.get(1)?).ok()?;
    if !TESTF.contains(&p) {
        return None;
    }
    let dir = &p[..p.rfind('/')?];
    let text = crate::sys::read_file(alloc::format!("{}/{}", dir, MANIFEST).as_bytes(), 4096).ok()?;
    let text = core::str::from_utf8(&text).ok()?;
    let row = |k: &str| text.lines().map(str::trim).filter(|l| !l.starts_with('#')).find_map(|l| l.strip_prefix(k).map(str::trim));
    if row("film ") != Some(FILM) {
        return None;
    }
    let manifest_ok = row("edl ") == Some(EDL) && row("reel ") == Some(REEL);
    ARMED.store(true, Ordering::Relaxed);
    Some(Armed { dir: String::from(dir), manifest_ok })
}

/// The film leg's verdict and fields (main.rs `Session::end_fields`).
pub struct FilmFields {
    /// PASS or FAIL.
    pub verdict: &'static str,
    pub reason: Option<&'static str>,
    /// How long one picture lasts: what the ref leg's own cost is held against (`end`).
    pub frame_ms: u64,
    /// `frames=.. audio=.. drift_ms=.. film_gap_ms=.. film_underruns=.. film_shown=../.. ..` (main.rs WIRE)
    pub text: String,
}

fn fold(h: &mut u64, pcm: &[i16]) {
    for x in pcm {
        for b in x.to_le_bytes() {
            *h = (*h ^ b as u64).wrapping_mul(0x0000_0100_0000_01b3);
        }
    }
}

fn elapsed() -> u64 {
    now_ms().saturating_sub(T0.load(Ordering::Relaxed))
}

/// The break and the live bytes now, KiB (R5.1(c)).
fn heap_kib() -> (usize, usize) {
    let brk = (sys(SYS_SBRK, 0, 0, 0, 0).max(0) as usize).saturating_sub(budget::brk0());
    (brk / 1024, crate::HEAP.usage().0 / 1024)
}

/// Esc and the window's close still quit while a leg runs.
fn drain_input() {
    for _ in 0..32 {
        let ev = crate::input::next();
        if ev < 0 {
            return;
        }
        let ev = ev as u64;
        match input_ev_type(ev) {
            INPUT_EV_CLOSE_REQ => exit(0),
            INPUT_EV_KEY_DOWN if input_ev_payload(ev) as u8 == KEY_ESC => exit(0),
            _ => {}
        }
    }
}

/// The picture the render core's show rule gives at source time `t` (ns from the origin) for a run opened at frame
/// `key` (render/video.rs `show`: the first frame with `rel >= t - tol`, taken when `rel <= t + tol`, else the last).
fn pick(rel: &[i64], key: usize, t: i64, tol: i64) -> usize {
    let mut last = None;
    for (k, &r) in rel.iter().enumerate().skip(key) {
        if r < t - tol {
            last = Some(k);
            continue;
        }
        if r <= t + tol {
            return k;
        }
        return last.unwrap_or(k);
    }
    last.unwrap_or(key)
}

/// STRIAHOME review B1's go-red, a pure leg (no file): a reel stating 2^31 x 3*2^30, of a codec Stria has no decoder
/// for (bytes_per_px 8, so it stands in grey), in an edit with a dissolve (runs = 4), files at 1 MiB.
/// (1) The arithmetic the cut shipped at 01e6ca631 (plain `*` / `+` / `next_power_of_two`, release wraps) is redone
///     with wrapping ops and its need reported (`old_need_kib`: it wraps to a figure an 8 MiB room admits).
/// (2) The app's checked `sums` must answer `None` (a wrap), never a figure.
/// (3) The open's size verdict is the CORE's (RENDERGUARD SR1400): `play::guard_probe` over a one-clip edit of a stub
///     source stating that size must be refused `size-unsupported` (the core's `Error::Size`).
/// `(all three, old need in KiB)`.
fn dims_leg() -> (bool, usize) {
    use crate::edl::play::{guard_probe, sums};
    let (w, h, bpp, runs, files) = (1u32 << 31, 3u32 << 30, 8usize, 4usize, 1usize << 20);
    let codec = demux_core::Codec::Other(String::from("crafted"));
    // (1) the shipped arithmetic, wrapping as a release build does
    let wclass = |n: usize| n.max(16).checked_next_power_of_two().unwrap_or(0);
    let (wu, hu) = (w as usize, h as usize);
    let (cw, chh) = ((wu + 1) >> 1, (hu + 1) >> 1);
    let old_pic = wclass(wu.wrapping_mul(hu)).wrapping_add(2usize.wrapping_mul(wclass(cw.wrapping_mul(chh)))).wrapping_add(wclass(core::mem::size_of::<crate::media::Planes>() + 2 * core::mem::size_of::<usize>()));
    let dec_state = wu.wrapping_mul(hu).wrapping_mul(bpp);
    let c = wclass(4usize.wrapping_mul(wu).wrapping_mul(hu));
    let core = 2usize.wrapping_mul(runs).wrapping_mul(old_pic).wrapping_add(4usize.wrapping_mul(c));
    let old_need = files.wrapping_add(runs.wrapping_mul(dec_state)).wrapping_add(budget::SIDE).wrapping_add(core);
    // (2) the checked arithmetic
    let pic = crate::media::pic_cost(&codec, &[], w, h);
    let wrapped = sums(files, &[(w, h, bpp, pic)], runs, (w, h), None).is_none();
    // (3) the core's guard through the open's own probe
    let edl = "TITLE: CRAFTED\nFCM: NON-DROP FRAME\n* UNA FPS 25\n* UNA SOURCE CRAFTREL 00:00:01:00\n\n\
001  CRAFTREL V     C        00:00:00:00 00:00:00:10 00:00:00:00 00:00:00:10\n";
    let guarded = match timeline_core::editor::EditorState::open(edl, 25) {
        Ok(st) => match guard_probe(&st.timeline, st.timeline.end_playing(), &Crafted { w, h }) {
            Err(r) => r.reason.starts_with("size-unsupported "),
            Ok(()) => false,
        },
        Err(_) => false,
    };
    (wrapped && guarded, old_need / 1024)
}

/// The dims leg's source: every reel states `w x h` and opens nothing (the core's guard must refuse before any open).
struct Crafted {
    w: u32,
    h: u32,
}

impl timeline_core::SourceIndex for Crafted {
    fn duration(&self, _: timeline_core::SourceId) -> Option<i64> {
        Some(25)
    }
    fn keyframe_ns(&self, _: timeline_core::SourceId, _: timeline_core::Kind, _: i64) -> Option<i64> {
        Some(0)
    }
}

impl render::Source for Crafted {
    type V = crate::edl::source::VRun;
    type A = crate::edl::source::ARun;
    fn facts(&self, _: &timeline_core::Timeline, _: timeline_core::SourceId) -> Option<render::Facts> {
        Some(render::Facts { video: Some(render::VideoFacts { w: self.w, h: self.h, origin_ns: 0, pic_bytes: usize::MAX }), audio: None, seq: None })
    }
    fn open_video(&mut self, src: timeline_core::SourceId, _: i64, _: bool) -> Result<Self::V, render::Error> {
        Err(render::Error::NoSource(src))
    }
    fn open_audio(&mut self, src: timeline_core::SourceId, _: i64, _: u16) -> Result<Self::A, render::Error> {
        Err(render::Error::NoSource(src))
    }
    fn title(&mut self, _: &str, _: &timeline_core::TitleStyle, _: u32, _: u32) -> timeline_core::view::Still {
        timeline_core::view::Still { width: 1, height: 1, rgba: alloc::vec![0; 4] }
    }
    fn seq_usable(&self, _: timeline_core::SourceId, _: u64) -> bool {
        false
    }
    fn seq_exists(&self, _: timeline_core::SourceId, _: u64) -> bool {
        false
    }
    fn seq_skipped(&self, _: timeline_core::SourceId, _: u64) -> bool {
        false
    }
    fn seq_skip(&mut self, _: timeline_core::SourceId, _: u64, _: &render::Error) -> bool {
        false
    }
    fn seq_kept(&mut self, _: timeline_core::SourceId, _: u64, _: usize) -> Option<(u32, u32, Vec<u8>)> {
        None
    }
    fn seq_read(&mut self, src: timeline_core::SourceId, _: u64, _: usize) -> Result<(u32, u32, Vec<u8>), render::Error> {
        Err(render::Error::NoSource(src))
    }
}

/// The sound leg (the kernel's `tests play`, whose decoder is gone): every TEST.<EXT> the folder holds, decoded to its end,
/// then once more from its middle. `(files that did both, files found)`; the format that failed is on the wire.
fn sound_leg(dir: &str) -> (usize, usize) {
    let (mut good, mut n) = (0, 0);
    for ext in ["WAV", "FLAC", "OPUS", "OGG", "MP3", "AAC", "M4A", "AIF"] {
        let path = alloc::format!("{}/TEST.{}", dir, ext);
        if crate::sys::stat_size(path.as_bytes()).is_err() {
            continue;
        }
        n += 1;
        let got = sound_file(&path);
        good += got.is_some_and(|(all, rest)| all > 0 && rest > 0 && rest < all) as usize;
        let (all, rest) = got.unwrap_or((0, 0));
        Line::new(b":: STRIA: sound leg ").put(ext.as_bytes()).put(b" frames=").dec(all as i64).put(b" from_middle=").dec(rest as i64).put(b" ::").wire();
    }
    (good, n)
}

/// Frames of `path` from its start, and from half its length.
fn sound_file(path: &str) -> Option<(usize, usize)> {
    let open = || {
        let src = Found::new(path).ok()?.open().ok()?;
        if demux_core::probe(&src.head(16).ok()?).is_none() {
            return src.sound().ok();
        }
        let d = src.demux(budget::room(), false).ok()?;
        Some(audio_core::Decoder::from_source(audio_core::container::open_demuxed(d).ok()?))
    };
    let mut s = crate::media::Sound::new(open()?).ok()?;
    let mut pend = Vec::new();
    let mut run = |s: &mut crate::media::Sound| {
        let mut all = 0;
        while !s.eos {
            pend.clear();
            all += s.block(&mut pend, 256);
        }
        all
    };
    let all = run(&mut s);
    s.seek(all as u64 * 500 / s.out_rate.max(1) as u64, &open);
    Some((all, run(&mut s)))
}

/// What the legs found (each `None` until its leg runs: the end line prints `-`).
#[derive(Default)]
struct Res {
    reason: Option<&'static str>,
    pics: Option<(usize, usize)>,
    pcm: Option<(usize, usize)>,
    pcm_n: Option<usize>,
    live: Option<(usize, usize)>,
    live_pcm: Option<u64>,
    live_hash: Option<bool>,
    /// Review condition 9 (REPORTED, not judged): each shown picture's lateness against the first one's, ms —
    /// `(at_i - at_0) - (t_i - t_0) * 40` — as (min, max). A clock running fast or slow shows here.
    live_late: Option<(i64, i64)>,
    dims: Option<bool>,
    room_reel: Option<bool>,
    surface: Option<bool>,
    room: Option<bool>,
    sound: Option<(usize, usize)>,
    face: Option<crate::face::selftest::Found>,
    clock: Option<&'static str>,
    unshown: Option<(&'static str, u64, u64)>,
    brk: [Option<usize>; 5],
    live_kib: [Option<usize>; 5],
}

impl Res {
    fn fail(&mut self, why: &'static str) {
        if self.reason.is_none() {
            self.reason = Some(why);
        }
    }
    fn sample(&mut self, slot: usize) {
        let (b, l) = heap_kib();
        self.brk[slot] = Some(b);
        self.live_kib[slot] = Some(l);
    }
}

/// The reference (R2.7, R4.3, R5.1(b)): the hash each step must show, the two sound spans (with `SHIFT` frames before
/// each), and the facts the fitness checks read.
struct Ref {
    expect: [u64; STEPS],
    spans: [Vec<i16>; 2],
    /// Each run's length in sample frames (`A_RUNS`).
    ns: [usize; 2],
    /// Both runs together.
    n: usize,
    ch: usize,
}

/// The ref leg. `Err(reason)` names an unfit fixture or a refusal.
fn reference(reel: &Demuxer, tb: Timebase) -> Result<Ref, &'static str> {
    let tol = tb.to_ns(1) / 2;
    // the video: pts in presentation order, origin subtracted
    let vt = reel.video_track().cloned().ok_or("ref-no-video")?;
    let vi = reel.track_index(vt.id).ok_or("ref-no-video")?;
    let (mut pts, mut walk) = (Vec::new(), reel.share());
    while let Some(s) = walk.try_next_of(vi).map_err(|_| "ref-read")? {
        pts.push(vt.to_ns(s.pts));
    }
    pts.sort_unstable();
    let origin = *pts.first().ok_or("ref-no-video")?;
    let rel: Vec<i64> = pts.iter().map(|p| p - origin).collect();
    let key_of = |t_ns: i64| -> Result<usize, &'static str> {
        let k = reel.share().key_time(vi, origin + t_ns).map_err(|_| "ref-read")?.ok_or("ref-no-key")?;
        rel.iter().position(|&r| r == k - origin).ok_or("ref-no-key")
    };
    let k1 = key_of(tb.to_ns(CUT_SRC))?;
    let k2 = key_of(tb.to_ns(IN_SRC))?;
    // the expected pick of every step, and the dissolve's outgoing picks
    let mut want = [0usize; STEPS];
    for (i, w) in want.iter_mut().enumerate() {
        let i = i as i64;
        *w = if i < RUN_TICKS { pick(&rel, k1, tb.to_ns(CUT_SRC + i), tol) } else { pick(&rel, k2, tb.to_ns(IN_SRC + i - RUN_TICKS), tol) };
    }
    let outgoing: Vec<usize> = (0..DISSOLVE).map(|j| pick(&rel, k1, tb.to_ns(OUT_SRC + j), tol)).collect();
    // fitness: the pts step is at most 2 tol over the frames read, and every picked frame differs from its neighbours
    let top = want.iter().chain(outgoing.iter()).copied().max().unwrap_or(0) + 1;
    if rel.windows(2).take(top + 1).any(|w| w[1] - w[0] > 2 * tol) {
        return Err("unfit-video");
    }
    let mut needed: Vec<usize> = Vec::new();
    for &k in want.iter().chain(outgoing.iter()) {
        for x in [k.saturating_sub(1), k, k + 1] {
            if !needed.contains(&x) {
                needed.push(x);
            }
        }
    }
    let (w, h) = (vt.width as usize, vt.height as usize);
    let mut rgba = alloc::vec![0u8; w * h * 4];
    let mut hash: Vec<Option<u64>> = alloc::vec![None; top + 1];
    let mut kept: Vec<(usize, Vec<u8>)> = Vec::new();
    let mut expect = [0u64; STEPS];
    let mut dec = VDec::new(&vt).map_err(|_| "ref-no-decoder")?;
    let mut d = reel.share();
    let mut k = 0usize;
    while k <= top {
        let Some(p) = d.try_next_packet().map_err(|_| "ref-read")? else { break };
        if p.track != vt.id {
            continue;
        }
        dec.packet(p.keyframe);
        let Some(pl) = dec.decode_pic(&p.data, vt.to_ns(p.pts)).map_err(|_| "ref-decode")? else { continue };
        if (pl.w as usize, pl.h as usize) != (w, h) {
            return Err("unfit-video");
        }
        if needed.contains(&k) {
            pl.rgba_into(&mut rgba);
            hash[k] = Some(fnv1a(&rgba));
            if let Some(j) = outgoing.iter().position(|&o| o == k) {
                kept.push((j, rgba.clone()));
            }
            // an incoming dissolve pick: blended with its outgoing at (j+1)/5, hashed as step 10+j, the outgoing freed
            for j in 0..DISSOLVE as usize {
                let step = RUN_TICKS as usize + j;
                if want[step] == k {
                    let Some(at) = kept.iter().position(|x| x.0 == j) else { return Err("unfit-video") };
                    let (_, mut out) = kept.swap_remove(at);
                    timeline_core::vmix::mix_step(TransitionKind::Dissolve, Frac { num: j as i64 + 1, den: DISSOLVE + 1 }, &mut out, &rgba, w as u32, h as u32);
                    expect[step] = fnv1a(&out);
                }
            }
        }
        k += 1;
    }
    drop(kept);
    // every picked frame (cut, incoming, outgoing) differs from its neighbours, so a one-frame shift shows
    for &k in want.iter().chain(outgoing.iter()) {
        let Some(hk) = hash[k] else { return Err("unfit-video") };
        let prev = if k > 0 { hash[k - 1] } else { None };
        let next = hash.get(k + 1).copied().flatten();
        if next.is_none() || prev == Some(hk) || next == Some(hk) || (k > 0 && prev.is_none()) {
            return Err("unfit-video");
        }
    }
    for (i, e) in expect.iter_mut().enumerate() {
        if !(RUN_TICKS..RUN_TICKS + DISSOLVE).contains(&(i as i64)) {
            *e = hash[want[i]].unwrap_or(0);
        }
    }
    // the sound: the Vorbis track from the top, each sample to_i16'd; frames [start - SHIFT, start + n) kept per run
    let at = reel.audio_track().cloned().ok_or("unfit-sound")?;
    let src = audio_core::container::open_demuxed(reel.share()).map_err(|_| "unfit-sound")?;
    let inf = src.info();
    let (rate, ch) = (inf.rate, inf.channels as usize);
    let _ = at;
    let ns = A_RUNS.map(|(_, len)| render::samples(tb.to_ns(len), rate) as usize);
    let starts = A_RUNS.map(|(src, _)| render::samples(tb.to_ns(src), rate) as usize);
    let mut spans = [Vec::with_capacity((ns[0] + SHIFT) * ch), Vec::with_capacity((ns[1] + SHIFT) * ch)];
    let mut dec = audio_core::Decoder::from_source(src);
    let mut buf = alloc::vec![0f32; 4096 * ch];
    let mut f0 = 0usize;
    let end = starts[1] + ns[1];
    while f0 < end {
        let got = audio_core::AudioDecoder::next(&mut dec, &mut buf).map_err(|_| "unfit-sound")?;
        if got == 0 {
            break;
        }
        for i in 0..got {
            let f = f0 + i;
            for ((s, &st), &n) in spans.iter_mut().zip(starts.iter()).zip(ns.iter()) {
                if f + SHIFT >= st && f < st + n {
                    for c in 0..ch {
                        s.push(timeline_core::render::to_i16(buf[i * ch + c]) as i16);
                    }
                }
            }
        }
        f0 += got;
    }
    for (s, &n) in spans.iter().zip(ns.iter()) {
        if s.len() != (n + SHIFT) * ch || s[SHIFT * ch..] == s[..n * ch] {
            return Err("unfit-sound");
        }
    }
    Ok(Ref { expect, spans, ns, n: ns[0] + ns[1], ch })
}

/// After the film leg (its session dropped): legs ref, offline, live, room, then the ONE end line.
pub fn after_film(win: &mut Win, armed: &Armed, film: FilmFields) {
    let mut res = Res::default();
    res.sample(0);
    let film_ms = elapsed();
    if !armed.manifest_ok {
        res.fail("manifest");
    }
    let c_film = film_ms / 82;
    let reel_path = alloc::format!("{}/{}", armed.dir, REEL);
    let edl_path = alloc::format!("{}/{}", armed.dir, EDL);
    let tb = Timebase { num: 1, den: 25 };
    // ---- ref
    if elapsed() + 97 * c_film > SELFTEST_DEADLINE_MS {
        res.unshown = Some(("ref", c_film, elapsed()));
        return end(win, &film, &res, None);
    }
    let t_ref = now_ms();
    let (reel, reel_file) = match Found::new(&reel_path).ok().and_then(|f| f.open().ok()).and_then(|s| Some((s.demux(budget::room(), true).ok()?, s.file))) {
        Some(r) => r,
        None => {
            res.fail("reel-path");
            return end(win, &film, &res, None);
        }
    };
    let rf = reference(&reel, tb);
    let c = now_ms().saturating_sub(t_ref) / 97;
    let rf = match rf {
        Ok(r) => r,
        Err(why) => {
            res.fail(why);
            res.sample(1);
            return end(win, &film, &res, Some(c));
        }
    };
    res.sample(1);
    // ---- offline (R2.7 leg 1)
    if elapsed() + 67 * c > SELFTEST_DEADLINE_MS {
        res.unshown = Some(("offline", c, elapsed()));
        return end(win, &film, &res, Some(c));
    }
    let mut p = match crate::open_edl(win, &edl_path, None, Some((reel_path.as_str(), &reel, reel_file.as_ref()))) {
        Ok(p) => p,
        Err(_) => {
            res.fail("open");
            return end(win, &film, &res, Some(c));
        }
    };
    if p.reels.reels.len() != 1 || p.reels.reels[0].path != reel_path {
        res.fail("reel-path");
    }
    // measurer's condition 3: the fixture is admitted at the programme raster because the window's picture is not smaller
    if p.adm.raster.is_some() || p.opt.raster.is_some() {
        res.fail("unfit-raster");
    }
    let mut off_hash: u64 = 0xcbf2_9ce4_8422_2325;
    p.reels.offline();
    {
        let (mut pics, mut pics_n, mut runs_eq, mut runs_n, mut pcm_n) = (0usize, 0usize, 0usize, 0usize, 0usize);
        match p.renderer(0..p.end()) {
            Ok(mut r) => {
                while let Some(nx) = r.next_step() {
                    match nx {
                        Next::Video(s) => {
                            pics_n += 1;
                            match r.frame(&mut p.reels, &s) {
                                Ok((w, h, rgba)) if (w, h) == (320, 240) && (s.out_t as usize) < STEPS && fnv1a(&rgba) == rf.expect[s.out_t as usize] => pics += 1,
                                Ok(_) => {}
                                Err(_) => res.fail("offline"),
                            }
                        }
                        Next::Audio(_, ri) => {
                            runs_n += 1;
                            let unity = r.audio_run(ri).is_some_and(|a| {
                                a.layers.len() == 1 && a.layers.iter().all(|l| l.gain_cdb == 0 && l.pan_cq8 == 0 && l.pan_to == 0 && l.env == [0x1_0000; 2])
                            });
                            if !unity {
                                res.fail("unfit-layer");
                                // which layer property is off, said once per refused run (the measurer reads it)
                                if let Some(a) = r.audio_run(ri) {
                                    let mut l = crate::Line::new(b":: STRIA: unfit-layer run=");
                                    l.put(alloc::format!("{} out_t={} len={} layers={}", ri, a.out_t, a.len, a.layers.len()).as_bytes());
                                    for y in a.layers.iter() {
                                        l.put(alloc::format!(" [trk={} src_t={} gain_cdb={} pan={}/{} env={}/{}]", y.track, y.src_t, y.gain_cdb, y.pan_cq8, y.pan_to, y.env[0], y.env[1]).as_bytes());
                                    }
                                    l.put(b" ::");
                                    l.wire();
                                }
                            }
                            match r.run_pcm(&mut p.reels, ri, false) {
                                Ok(Some((n, pcm, None))) => {
                                    pcm_n += pcm.len() / rf.ch;
                                    fold(&mut off_hash, &pcm);
                                    if rf.ns.get(ri).is_some_and(|&rn| n as usize == rn && pcm.len() == rn * rf.ch) && rf.spans.get(ri).is_some_and(|sp| pcm[..] == sp[SHIFT * rf.ch..]) {
                                        runs_eq += 1;
                                    }
                                }
                                Ok(_) => {}
                                Err(_) => res.fail("offline"),
                            }
                        }
                    }
                }
            }
            Err(_) => res.fail("offline"),
        }
        if p.reels.damaged.count() > 0 {
            res.fail("decode"); // the staged reel has no damage; said before the pictures it spoils
        }
        if pics != STEPS || pics_n != STEPS {
            res.fail("pics");
        }
        if runs_eq != 2 || runs_n != 2 || pcm_n != rf.n {
            res.fail("pcm");
        }
        res.pics = Some((pics, STEPS));
        res.pcm = Some((runs_eq, 2));
        res.pcm_n = Some(pcm_n);
    } // the offline renderer, its runs and buffers are freed here (R5.1(b))
    res.sample(2);
    // ---- live (R2.7 leg 2; bound R3.6/R4.1: 800 ms + 87 c)
    if elapsed() + 800 + 87 * c > SELFTEST_DEADLINE_MS {
        res.unshown = Some(("live", c, elapsed()));
        drop(p);
        return end(win, &film, &res, Some(c));
    }
    sentinel(win);
    p.tap = Some(Tap::new());
    let bound = 800 + 87 * c;
    let t_live = now_ms();
    let mut timeout = false;
    while !p.ended && p.stopped.is_none() {
        if now_ms().saturating_sub(t_live) > bound {
            timeout = true;
            break;
        }
        drain_input();
        p.tick(now_ms(), win);
        sleep_ms(2);
    }
    p.audio_stop();
    if p.reels.damaged.count() > 0 {
        res.fail("decode");
    }
    let tap = p.tap.take().unwrap_or_else(Tap::new);
    let shown = tap.frames.len();
    let eq = tap.frames.iter().filter(|(t, h)| (*t as usize) < STEPS && rf.expect[*t as usize] == *h).count();
    res.live = Some((eq, shown));
    res.live_pcm = Some(tap.pcm_taken);
    res.live_hash = Some(tap.pcm_hash == off_hash);
    if let (Some(&(t0, _)), Some(&a0)) = (tap.frames.first(), tap.at_ms.first()) {
        let tick_ms = 1000 * tb.num as i64 / tb.den.max(1) as i64;
        let lates = tap.frames.iter().zip(tap.at_ms.iter()).map(|(&(t, _), &a)| (a as i64 - a0 as i64) - (t - t0) * tick_ms);
        res.live_late = lates.fold(None, |m: Option<(i64, i64)>, x| Some(m.map_or((x, x), |(lo, hi)| (lo.min(x), hi.max(x)))));
    }
    res.clock = Some(p.clock_word());
    if p.stopped.is_some() || eq != shown || (shown == 0 && !timeout) {
        res.fail("live");
    }
    if tap.pcm_taken != rf.n as u64 || tap.pcm_hash != off_hash {
        if !timeout {
            res.fail("live-pcm");
        }
    }
    // the surface: the pictures and their bars covered the whole picture rect, so no sentinel remains
    let d = win.dst();
    let ok = shown > 0 && (0..d.h).all(|y| d.px[y * d.stride..y * d.stride + d.w].iter().all(|&p| p != crate::ui::OPAQUE | SENTINEL));
    res.surface = Some(ok);
    if !ok && shown > 0 {
        res.fail("surface");
    }
    if timeout {
        res.fail("live-timeout");
    }
    drop(tap);
    drop(p);
    drop((reel, reel_file));
    res.sample(3);
    // ---- dims (review B1's go-red): the reviewer's worked case through the admission arithmetic
    let (dims_ok, old_kib) = dims_leg();
    res.dims = Some(dims_ok);
    if !dims_ok {
        res.fail("dims");
    }
    Line::new(b":: STRIA: edl dims size=2147483648x3221225472 runs=4 old_need_kib=").dec((old_kib) as i64).put(b" -> ").put(if dims_ok { b"refused" as &[u8] } else { b"ADMITTED" }).put(b" ::").wire();
    // ---- room (R2.7 leg 3)
    sentinel(win);
    // review B4: the room sits BETWEEN the reel's cost and the edit's need (~6.5 MiB), so the reel is
    // admitted at load and the refusal must come from Player::open's own sum: its reason carries no `reel=`
    let refused = match crate::open_edl(win, &edl_path, Some(ROOM_EDIT), None) {
        Ok(_) => false,
        Err(r) => r.reason.starts_with("over-room") && !r.reason.contains("reel="),
    };
    let dim = win.surf().px.contains(&(crate::ui::OPAQUE | DIM));
    res.room = Some(refused && dim);
    if !(refused && dim) {
        res.fail("room");
    }
    // review B4's second leg: under the reel's own cost the per-reel admission (condition 4) refuses first, naming it
    let reel_named = match crate::open_edl(win, &edl_path, Some(ROOM_REEL), None) {
        Ok(_) => false,
        Err(r) => r.reason.starts_with("over-room reel=STRIAREL "),
    };
    res.room_reel = Some(reel_named);
    if !reel_named {
        res.fail("room-reel");
    }
    res.sample(4);
    // ---- sound (the kernel's `tests play` samples)
    if elapsed() + SOUND_MS > SELFTEST_DEADLINE_MS {
        res.unshown = Some(("sound", c, elapsed()));
        return end(win, &film, &res, Some(c));
    }
    let sound = sound_leg(&armed.dir);
    if sound.0 != sound.1 || sound.1 == 0 {
        res.fail("sound");
    }
    res.sound = Some(sound);
    // ---- face (face/selftest.rs): the edit's keys, presses, save and export on a copy in the person's home
    if elapsed() + FACE_MS > SELFTEST_DEADLINE_MS {
        res.unshown = Some(("face", c, elapsed()));
        return end(win, &film, &res, Some(c));
    }
    match crate::face::selftest::leg(win, &armed.dir) {
        Err(why) if why == crate::face::selftest::NO_FOLDER => res.unshown = Some((why, c, elapsed())),
        Err(why) => res.fail(why),
        Ok(f) => {
            if f.passed != f.of || f.of == 0 {
                res.fail("face");
            } else if !f.save {
                res.fail("save");
            } else if !f.export {
                res.fail("export");
            }
            res.face = Some(f);
        }
    }
    end(win, &film, &res, Some(c))
}

/// The whole window in the sentinel's colour, presented.
fn sentinel(win: &mut Win) {
    let mut fb = win.surf();
    let (w, h) = (fb.w, fb.h);
    crate::ui::fill(&mut fb, 0, 0, w, h, SENTINEL);
    win.present();
}

/// The ONE end line (R2.7, R4.1, R5.1(c)).
fn end(win: &Win, film: &FilmFields, res: &Res, c: Option<u64>) {
    let edl = if res.reason.is_some() {
        "FAIL"
    } else if res.unshown.is_some() {
        "UNSHOWN"
    } else {
        "PASS"
    };
    // UNSHOWN only when the decoder alone (the ref leg, same codec and size) misses the film's frame time: a slow player
    // over a decoder that keeps up is a FAIL, and so is a film with no ref leg to hold it against
    let slow = matches!(film.reason, Some("pace" | "late")) && c.is_some_and(|c| c > film.frame_ms);
    let film_word = if slow { "UNSHOWN" } else { film.verdict };
    let first = if film_word == "FAIL" || edl == "FAIL" {
        "FAIL"
    } else if edl == "UNSHOWN" || film_word == "UNSHOWN" {
        "UNSHOWN"
    } else {
        "PASS"
    };
    let mut l = Line::new(b":: STRIA: end -> ");
    l.put(first.as_bytes()).put(b" film=").put(film_word.as_bytes()).put(b" edl=").put(edl.as_bytes());
    if let Some(r) = res.reason {
        l.put(b" edl_reason=").put(r.as_bytes());
    } else if let Some((leg, ..)) = res.unshown {
        l.put(b" edl_reason=").put(if leg == crate::face::selftest::NO_FOLDER { leg.as_bytes() } else { b"deadline" });
    }
    if let Some(r) = film.reason {
        l.put(b" film_reason=").put(r.as_bytes());
    }
    l.put(b" ").put(film.text.as_bytes());
    let pair = |l: &mut Line, k: &[u8], v: Option<(usize, usize)>| {
        l.put(k);
        match v {
            Some((a, b)) => l.dec(a as i64).put(b"/").dec(b as i64),
            None => l.put(b"-"),
        };
    };
    pair(&mut l, b" edl_pics=", res.pics);
    pair(&mut l, b" edl_pcm=", res.pcm);
    pair(&mut l, b" pcm_n=", res.pcm_n.map(|n| (n, 35_280)));
    pair(&mut l, b" edl_live=", res.live);
    pair(&mut l, b" live_pcm=", res.live_pcm.map(|n| (n as usize, 35_280)));
    let word = |l: &mut Line, k: &[u8], v: Option<bool>, yes: &[u8], no: &[u8]| {
        l.put(k).put(match v {
            Some(true) => yes,
            Some(false) => no,
            None => b"-",
        });
    };
    word(&mut l, b" live_hash=", res.live_hash, b"same", b"differs");
    l.put(b" live_late_ms=");
    match res.live_late {
        Some((lo, hi)) => l.dec(lo).put(b"/").dec(hi),
        None => l.put(b"-"),
    };
    word(&mut l, b" edl_surface=", res.surface, b"ok", b"stale");
    word(&mut l, b" edl_room=", res.room, b"shown", b"missing");
    word(&mut l, b" edl_room_reel=", res.room_reel, b"named", b"missing");
    word(&mut l, b" edl_dims=", res.dims, b"refused", b"ADMITTED");
    pair(&mut l, b" sound=", res.sound);
    pair(&mut l, b" face=", res.face.as_ref().map(|f| (f.passed, f.of)));
    word(&mut l, b" save=", res.face.as_ref().map(|f| f.save), b"ok", b"bad");
    word(&mut l, b" export=", res.face.as_ref().map(|f| f.export), b"ok", b"bad");
    l.put(b" edl_clock=").put(res.clock.unwrap_or("-").as_bytes());
    l.put(b" window=").dec(win.w as i64).put(b"x").dec(win.h as i64);
    l.put(b" edl_heap_peak_kib=").dec((crate::HEAP.usage().1 / 1024) as i64);
    let list = |l: &mut Line, k: &[u8], v: &[Option<usize>; 5]| {
        l.put(k);
        for (i, x) in v.iter().enumerate() {
            if i > 0 {
                l.put(b"/");
            }
            match x {
                Some(n) => l.dec(*n as i64),
                None => l.put(b"-"),
            };
        }
    };
    list(&mut l, b" brk_kib=", &res.brk);
    list(&mut l, b" live_kib=", &res.live_kib);
    if let Some((leg, cu, e)) = res.unshown {
        l.put(b" leg=").put(leg.as_bytes()).put(b" c_ms=").dec(cu as i64).put(b" elapsed_ms=").dec(e as i64);
    } else if let Some(c) = c {
        l.put(b" c_ms=").dec(c as i64);
    }
    l.put(b" ::");
    l.wire();
}
