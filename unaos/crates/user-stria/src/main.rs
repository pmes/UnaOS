#![no_std]
#![no_main]
// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
// STRIAMETAL (LEDGER SR139): `APPS/STRIA.ELF` — Stria, UnaOS's A/V handler (CODEX §2; Amendment II: Aether renders,
// Stria plays), as ONE ring-3 program on the image. Peter (2026-10-14): "which is the base handler that takes care of
// playing video? throw getting it up to speed natively into the mix."
//
// WHAT IT IS. A window over one media file read off the volume: `stria <path>` (argv[1]; a Quarry double-click
// delivers the path as a BUS_VERB_NOTICE frame in this program's mailbox, video/quarry/openers.rs, polled every
// pass). The container is demuxed by demux_core (MP4, Matroska, WebM; a bare WAV/FLAC/Ogg/MP3/AAC/AIFF file goes
// straight to audio_core), the pictures decoded by vp8_core / vp9_core / av1_core / h264_core and the sound by
// audio_core — the SAME no_std cores the host Stria (handlers/stria, gneiss_pal's dsp arm) and the kernel's Player
// (video/vplay.rs) play through (seam `shared-core`).
//
// THE LOOP (one thread; mirrors handlers/stria/src/media.rs's `Player::tick` and the kernel's vplay.rs job/consumer
// split, folded into one pass): drain the input ring and the mailbox; advance the CLOCK; feed the sound
// (SYS_AUDIO_WRITE until -EAGAIN, the unaccepted tail kept); decode video packets until one picture is converted and
// waiting (for at most about one picture's time per pass, so the sound is fed between slow packets); present it once the
// clock reaches its time (SYS_WIN_PRESENT); sleep until the next picture is due (at most 10 ms; 1 ms while behind).
//
// THE CLOCK. Master = the sound (handlers/stria media.rs:18 "master clock = audio when an audio track decodes and an
// output exists, else wall"): `base_ms + SYS_AUDIO_POS(PLAYED) * 1000 / rate` — frames the HDA ring has PLAYED, capped
// by the kernel at the frames written, so an underrun holds the pictures with the sound. Until the stream runs the
// picture holds its first frame (at most AUDIO_WAIT_MS, vplay.rs AUDIO_WAIT_MS's shape); a stream that never runs, is
// refused (aarch64: `refused=no-aarch64-sink`), or dies, hands the clock to the wall (SYS_GETINFO ms), pause-aware.
// When the sound has played out and the pictures continue, the wall carries on from where the sound stopped.
//
// DROPS. A picture is converted only while it can still be shown: once the clock has passed its slot
// (pts + frame_ms <= clock) it is decoded (references) and counted dropped, never drawn — the kernel Player's rule
// (vplay.rs `present`: the newest due frame wins, the older ones are drops). The clock is read again before every packet,
// and at least one picture in STALE_MS of film is drawn even when it is late: a decoder at about real time, judged
// against the clock its pass began with, dropped everything (x86 runs 17 to 19: 2 to 5 pictures of 82).
//
// TRANSPORT (bar.rs). Under the picture: play/pause, the time, the track (a click seeks there), the speaker (mute) and
// five volume steps. Keys: Space plays/pauses, Left/Right seek 5 s, Up/Down step the volume, `m` mutes, Esc quits.
// The pointer is the one the kernel delivers (AETHERPTR B543: INPUT_EV_MOUSE_ABS in window px) and its shape is asked
// of the compositor (CURSORSHAPE B550: the hand over a control). Pause CLOSES the sound's stream (nothing queued plays
// on); resume and seek reopen it at the clock (audio_core's own seek table, demux_core's keyframe seek, the pictures
// decoded unseen up to the target). Every act: `:: STRIA: transport how=<key|click> act=<a> ms=<n> vol=<n> muted=<n> ::`.
//
// FILE ASSOCIATION. res/app.res declares the media types (video/webm, video/mp4, video/x-matroska, audio/wav,
// audio/mpeg, audio/flac, audio/ogg, audio/aac, audio/mp4, audio/aiff); APPRES publishes them at the program's sight
// and, under the kernel's `stria`, fs/assoc.rs puts STRIA.ELF first among their registrants, so a Quarry double-click
// opens the file here (the path arrives in the mailbox: `notice_path`).
//
// HEAP. The file is read as it plays, at an offset (reader.rs: demux_core's `ReadAt`; at most FILE_CAP), and a picture's
// decoder state is budgeted per codec (media.rs `bytes_per_px`): cursors + sample table + frames + budget::SIDE over budget::room() (STRIAHOME
// C3: THE one budget rule, budget.rs; the room is the capacity less the heap's live bytes) is refused BY NAME on the
// window and the wire before any decoder exists.
//
// WIRE (read by the kernel's `tests stria`, striaapp.rs):
//   `:: STRIA: open path=<p> tracks=v:<codec|none> a:<codec|none> dur_ms=<n> size=<w>x<h> bytes=<n> need_kib=<n> room_kib=<n> ::`
//   `:: STRIA: open path=<p> -> FAIL reason=<r> ::` (and the window says why)
//   `:: STRIA: audio handle=<h> rate=<r> underruns=<u> state=<open|refused|end> ::` (h < 0 = the open's errno)
//   `:: STRIA: slow frames=<shown>/<decoded> late_max_ms=<n> ::` once a film, never under the self-test: the window says
//   SLOW_WORDS (STRIASLOWWORDS)
//   `:: STRIA: frame n=<n> pts_ms=<p> late_ms=<l> ::` every 30th picture shown
//   `:: STRIA: end -> PASS|FAIL|UNSHOWN frames=<n> audio=<ok|gaps|none> drift_ms=<n> film_gap_ms=<n> film_underruns=<n> film_shown=<shown>/<pictures> late_max_ms=<n> dropped=<n> errs=<n> clock=<audio|wall> film_pic_ms=<n>/<frame> film_snd_ms=<n> ::`
//   (the first 120 bytes after `-> ` are what the kernel's reader keeps: the three judged numbers come before the rest;
//   <pictures> counts those that did not decode, `errs` too; under the self-test any of them is a FAIL, reason `decode`;
//   `audio=gaps`: the sound ran with more underruns than the floor allows; UNSHOWN, said by the self-test alone: only the ratio
//   or the lateness missed, and its ref leg, a decoder with no player around it, took longer per picture than one lasts:
//   the machine, not the player. film_pic_ms / film_snd_ms: the wall time a picture cost, its pictures' half (read,
//   decode, scale) and its sound's; whatever else the host ran in between is in them)

extern crate alloc;

mod bar;
mod budget;
mod edl;
mod media;
mod reader;
mod selftest;
mod sys;
mod ui;

use alloc::string::String;
use alloc::vec::Vec;
use demux_core::Demuxer;
use media::{Out, Sound, VDec};
use reader::{Found, Src};
use sys::{exit, now_ms, sleep_ms, sys, write};
use una_abi::{
    input_ev_payload, input_ev_type, input_ev_xy, AUDIO_POS_PLAYED, AUDIO_POS_UNDERRUNS, AUDIO_WRITE_MAX, BUS_FRAME_MAX, BUS_HDR_LEN, BUS_KIND_REPLY,
    BUS_MAGIC, BUS_VERB_NOTICE, CURSOR_ARROW, CURSOR_HAND, EAGAIN, INPUT_EV_BUTTON, INPUT_EV_CLOSE_REQ, INPUT_EV_KEY_DOWN, INPUT_EV_MOUSE_ABS, KEY_DOWN,
    KEY_ESC, KEY_LEFT, KEY_RIGHT, KEY_UP, MRECV_NOWAIT, SYS_AUDIO_CLOSE, SYS_AUDIO_OPEN, SYS_AUDIO_POS, SYS_AUDIO_WRITE, SYS_CURSOR_SHAPE, SYS_INPUT_POLL,
    SYS_WIN_CREATE, SYS_WIN_PRESENT, SYS_WIN_PRESENT_ROWS,
};

#[global_allocator]
static HEAP: vein_ring3::heap::Heap = vein_ring3::heap::Heap::sbrk_top(vein_ring3::heap::TOP_SHIFT); // MEMROOM (R8): the private copy (top class 32 MiB) moved to vein_ring3::heap (archived under wip/memroom/)

/// The compositor's window ceiling (FB_WIN_MAX_W/H on every arch): the surface is always this stride.
pub const MAX_W: i32 = 288;
pub const MAX_H: i32 = 288;
/// The transport bar under the picture.
pub const BAR_H: i32 = 28;
/// The video rect.
pub const VID_W: usize = MAX_W as usize;
pub const VID_H: usize = (MAX_H - BAR_H) as usize;
/// The largest file opened. It bounds a whole read (the heap's top size class is 32 MiB) and, for a media file read at an
/// offset, the walk and the sample table of an open that expands one (Matroska, a fragmented MP4): QUEUE STRIAFILECAP.
pub const FILE_CAP: usize = 24 << 20;
/// How long the picture holds for the sound's stream to run.
const AUDIO_WAIT_MS: u64 = 2_000;
/// The most film time that passes without a picture drawn, however late.
const STALE_MS: u64 = 250;
/// The sound decoded per pass (the window stays live while a slow decoder catches up).
const BLOCKS_PER_TICK: usize = 6;
/// THE FILM'S FLOOR (review of ed8ec9601, B1): what a play must reach to end PASS. The longest film time between two
/// shown pictures, the sound's underruns (10 ms each), one picture shown of every FLOOR_RATIO decoded, and the most a
/// picture may come after its time.
const FLOOR_GAP_MS: u64 = 500;
const FLOOR_UNDERRUNS: i64 = 10;
const FLOOR_RATIO: u64 = 4;
const FLOOR_LATE_MS: u64 = 500;
/// STRIASLOWWORDS: what the window says, once a film, when an ordinary play misses the ratio or the lateness; for how long
/// while pictures still come (the last picture keeps it); how many pictures the ratio is judged over while playing; and
/// how long after a start or a seek what is late or passed is the seek's own (the pictures are decoded up to it).
const SLOW_WORDS: &str = "This computer is too slow to show every picture of this film.";
const SLOW_SAY_MS: u64 = 6_000;
const SLOW_MIN: u64 = 60;
const SLOW_SETTLE_MS: u64 = 2_000;
/// A written end of stream that has not played out by then is taken as played.
const DRAIN_MS: u64 = 4_000;
/// The default file when none is named (the staged sample, its card twin under a UnaFS root).
const TESTF: [&str; 2] = ["/system/test-f/TEST.WEBM", "/boot/system/test-f/TEST.WEBM"];

pub const BG: u32 = 0x10_1014;
pub const INK: u32 = 0xE8_E8EC;
pub const DIM: u32 = 0x8C_8C96;
pub const ACCENT: u32 = 0x4F_9DFF;

// ---- console lines --------------------------------------------------------------------------------------------
/// The self-test's end line is the longest (about 600 bytes).
const LINE_MAX: usize = 1024;
pub struct Line {
    b: [u8; LINE_MAX],
    n: usize,
}
impl Line {
    pub fn new(s: &[u8]) -> Line {
        let mut l = Line { b: [0; LINE_MAX], n: 0 };
        l.put(s);
        l
    }
    pub fn put(&mut self, s: &[u8]) -> &mut Self {
        for &c in s {
            if self.n < self.b.len() - 1 {
                self.b[self.n] = c;
                self.n += 1;
            }
        }
        self
    }
    pub fn dec(&mut self, v: i64) -> &mut Self {
        if v < 0 {
            self.put(b"-");
        }
        let mut v = v.unsigned_abs();
        let mut d = [0u8; 20];
        let mut i = d.len();
        loop {
            i -= 1;
            d[i] = b'0' + (v % 10) as u8;
            v /= 10;
            if v == 0 {
                break;
            }
        }
        self.put(&d[i..])
    }
    pub fn wire(&mut self) {
        self.b[self.n] = b'\n';
        write(&self.b[..self.n + 1]);
    }
}

/// STRIAHOME R4.2: a no-alloc line for the panic handler (nothing may allocate there): a fixed buffer and a length;
/// `s` appends bytes, `u` a decimal; it truncates at `N`, never panics.
pub struct StackLine<const N: usize> {
    b: [u8; N],
    n: usize,
}
impl<const N: usize> StackLine<N> {
    pub const fn new() -> Self {
        StackLine { b: [0; N], n: 0 }
    }
    pub fn s(&mut self, t: &str) -> &mut Self {
        for &c in t.as_bytes() {
            if self.n < N {
                self.b[self.n] = c;
                self.n += 1;
            }
        }
        self
    }
    pub fn u(&mut self, mut v: usize) -> &mut Self {
        let mut d = [0u8; 20];
        let mut i = d.len();
        loop {
            i -= 1;
            d[i] = b'0' + (v % 10) as u8;
            v /= 10;
            if v == 0 || i == 0 {
                break;
            }
        }
        for &c in &d[i..] {
            if self.n < N {
                self.b[self.n] = c;
                self.n += 1;
            }
        }
        self
    }
    pub fn bytes(&self) -> &[u8] {
        &self.b[..self.n]
    }
}
impl<const N: usize> core::fmt::Write for StackLine<N> {
    fn write_str(&mut self, t: &str) -> core::fmt::Result {
        self.s(t);
        Ok(())
    }
}

// ---- the window -------------------------------------------------------------------------------------------------

/// The window landmarks: the RO info page at base + 0x4000, surface slot 0 at base + 0x5000 — an elf-model program
/// finds them at the FIXED slot base (RING3WIN), as LUMEN.ELF and AETHER.ELF do.
#[cfg(target_arch = "x86_64")]
fn landmark_base() -> u64 {
    una_abi::USER_BASE_X86
}
#[cfg(not(target_arch = "x86_64"))]
fn landmark_base() -> u64 {
    match una_abi::args() {
        Some(a) if a.window_base() != 0 => a.window_base(),
        _ => {
            Line::new(b":: STRIA: no args page (window base unknown) ::").wire();
            exit(1)
        }
    }
}

pub struct Win {
    id: i64,
    surf: *mut u32,
    flags: *const u32,
    pub fb: Vec<u32>,
}

impl Win {
    /// Copy the back buffer to the surface (alpha opaque) and composite.
    pub fn present(&mut self) {
        for (i, &c) in self.fb.iter().enumerate() {
            unsafe { self.surf.add(i).write_volatile(0xFF00_0000 | c) };
        }
        sys(SYS_WIN_PRESENT, self.id as u64, 0, 0, 0);
    }
    /// STRIAHOME C4 (R2.3): copy rows `y0..y1` of the back buffer to the surface (alpha opaque) — whether or not the
    /// window is visible — then, only when it is, composite just those rows (`SYS_WIN_PRESENT_ROWS`; on `-ENOSYS` the
    /// whole-box `SYS_WIN_PRESENT`, user-vug's rule).
    pub fn present_rows(&mut self, y0: usize, y1: usize) {
        let (y0, y1) = (y0.min(ui::H), y1.min(ui::H));
        for i in y0 * ui::W..y1 * ui::W {
            unsafe { self.surf.add(i).write_volatile(0xFF00_0000 | self.fb[i]) };
        }
        if self.visible() && sys(SYS_WIN_PRESENT_ROWS, self.id as u64, y0 as u64, y1 as u64, 0) == una_abi::ENOSYS {
            sys(SYS_WIN_PRESENT, self.id as u64, 0, 0, 0);
        }
    }
    /// VUGMIN: bit 1 of the info page's flags = every window hidden (a good citizen stops presenting).
    pub fn visible(&self) -> bool {
        (unsafe { self.flags.read_volatile() } & 2) == 0
    }
}

// ---- what plays -------------------------------------------------------------------------------------------------

/// STRIAHOME C4 (R2.4): what the transport and the bar drive — a film (`Session`) or an edit (`edl::Player`).
pub trait Play {
    fn pos(&self) -> bar::Pos;
    fn set_playing(&mut self, on: bool);
    fn seek(&mut self, ms: u64);
    fn set_gain(&mut self, g: i32);
}

/// What is open.
enum Cur {
    Film(Session),
    Edl(edl::play::Player),
}

impl Cur {
    fn play(&mut self) -> &mut dyn Play {
        match self {
            Cur::Film(s) => s,
            Cur::Edl(p) => p,
        }
    }
    fn pos(&self) -> bar::Pos {
        match self {
            Cur::Film(s) => Play::pos(s),
            Cur::Edl(p) => p.pos(),
        }
    }
    fn stop(&mut self) {
        match self {
            Cur::Film(s) => s.audio_stop(),
            Cur::Edl(p) => p.audio_stop(),
        }
    }
}

impl Play for Session {
    fn pos(&self) -> bar::Pos {
        bar::Pos { media_ms: self.media_ms, dur_ms: self.dur_ms, playing: self.playing }
    }
    fn set_playing(&mut self, on: bool) {
        Session::set_playing(self, on)
    }
    fn seek(&mut self, ms: u64) {
        Session::seek(self, ms)
    }
    fn set_gain(&mut self, g: i32) {
        self.gain = g;
    }
}

// ---- the session ------------------------------------------------------------------------------------------------

/// One open file: its demuxer and picture decoder, its sound and the stream it plays through, the clock, the counts.
pub struct Session {
    pub path: String,
    demux: Option<Demuxer>,
    vid: Option<demux_core::Track>,
    vdec: Option<VDec>,
    vpts0: i64,
    pub frame_ms: u64,
    pub dur_ms: u64,
    pub v_codec: &'static str,
    pub a_codec: &'static str,
    pub size: (u32, u32),
    v_eos: bool,
    /// The converted picture waiting for its time, in `pend`.
    next: Option<u64>,
    pend: Vec<u32>,
    skip_until: u64,
    // the sound
    sound: Option<Sound>,
    share: Option<Demuxer>,
    /// The file read at an offset: its first fault fails the end line (`read-fault`), whichever half met it.
    file: Option<alloc::sync::Arc<reader::FileAt>>,
    /// The picture's packets stopped on an error, not at the end.
    cut: bool,
    pub handle: i64,
    stream_ms: u64,
    base_ms: u64,
    pcm: Vec<u8>,
    pcm_at: usize,
    fed: u64,
    finished: Option<u64>,
    pub audio_ok: bool,
    audio_dead: bool,
    audio_frames: u64,
    pub gain: i32,
    // the clock
    pub media_ms: u64,
    last_ms: u64,
    pub playing: bool,
    pub ended: bool,
    on_audio: bool,
    // the counts
    pub shown: u64,
    pub dropped: u64,
    sync_sum: u64,
    pub late_max: u64,
    // the floor: the film time of the last picture shown and of the last decoded, the longest gap, the underruns of the
    // streams already closed, and what the pictures and the sound took (wall ms, over `decoded` pictures)
    last_shown: Option<u64>,
    seen_ms: u64,
    gap_max: u64,
    under: i64,
    /// The live stream's underruns at the last answer: the mixer drops a stream once it has played out, and then has none.
    live_under: i64,
    pic_ms: u64,
    snd_ms: u64,
    decoded: u64,
    by_audio: u64,
    /// STRIASLOWWORDS: when the pictures last started or were sought, whether one came too late since, the
    /// pictures shown and dropped when that start or seek had settled, when the window said so.
    since: u64,
    behind: bool,
    base: (u64, u64),
    slow_at: Option<u64>,
    /// Packets the decoder refused, and those of them from `skip_until` on: pictures the film owed.
    errs: u64,
    lost: u64,
    pub note: Option<String>,
    /// STRIAHOME C3: the open's admission, `need` against `room` (bytes; the open line's `need_kib=` / `room_kib=`).
    pub need: usize,
    pub room: usize,
}

/// Why a file did not open: the wire's reason and the window's words.
pub struct Refusal {
    pub reason: String,
    pub say: String,
}

fn refuse(reason: String, say: String) -> Refusal {
    Refusal { reason, say }
}

impl Session {
    /// Read, budget, demux and open the decoders of `path`.
    pub fn open(path: &str) -> Result<Session, Refusal> {
        let room = budget::room(); // before the read: the file is one of the parts admitted
        let unread = |e: i64| {
            if e == una_abi::E2BIG {
                refuse(alloc::format!("over-file-cap cap_kib={}", FILE_CAP / 1024), alloc::format!("Over the {} MiB file cap.", FILE_CAP >> 20))
            } else {
                refuse(alloc::format!("read code={}", e), alloc::format!("Could not read it (code {}).", e))
            }
        };
        let found = Found::new(path).map_err(unread)?;
        if found.empty() {
            return Err(refuse(String::from("empty-file"), String::from("The file is empty.")));
        }
        let held = found.cost().saturating_add(budget::CURSOR); // the sound's cursor and the picture's
        let mut s = Session {
            path: String::from(path),
            demux: None,
            vid: None,
            vdec: None,
            vpts0: 0,
            frame_ms: 33,
            dur_ms: 0,
            v_codec: "none",
            a_codec: "none",
            size: (0, 0),
            v_eos: true,
            next: None,
            pend: alloc::vec![0; VID_W * VID_H],
            skip_until: 0,
            sound: None,
            share: None,
            file: None,
            cut: false,
            handle: 0,
            stream_ms: 0,
            base_ms: 0,
            pcm: Vec::new(),
            pcm_at: 0,
            fed: 0,
            finished: None,
            audio_ok: false,
            audio_dead: false,
            audio_frames: 0,
            gain: 256,
            media_ms: 0,
            last_ms: now_ms(),
            playing: true,
            ended: false,
            on_audio: false,
            shown: 0,
            dropped: 0,
            sync_sum: 0,
            late_max: 0,
            last_shown: None,
            seen_ms: 0,
            gap_max: 0,
            under: 0,
            live_under: 0,
            pic_ms: 0,
            snd_ms: 0,
            decoded: 0,
            by_audio: 0,
            since: now_ms(),
            behind: false,
            base: (0, 0),
            slow_at: None,
            errs: 0,
            lost: 0,
            note: None,
            need: held.saturating_add(budget::SIDE),
            room,
        };
        // STRIAHOME review condition 3: THE one budget rule for EVERY open — a bare sound file and an audio-only
        // container are admitted at their cursors and SIDE too, before any decoder exists
        if let Err((need, room)) = budget::admit(s.need, room) {
            return Err(refuse(
                alloc::format!("over-room need_kib={} room_kib={}", need / 1024, room / 1024),
                alloc::format!("It needs {} KiB; the room is {} KiB.", need / 1024, room / 1024),
            ));
        }
        let src: Src = found.open().map_err(unread)?;
        s.file = src.file.clone();
        let head = src.head(16).map_err(|e| refuse(alloc::format!("read ({})", e), e))?;
        if demux_core::probe(&head).is_none() {
            // A bare sound file: audio_core sniffs it (WAV, AIFF, FLAC, Ogg, MP3, ADTS).
            let dec = src.sound().map_err(|e| match src.file.as_ref().map_or(0, |f| f.fault()) {
                0 => refuse(alloc::format!("not-media ({:?})", e), String::from("Not a format Stria plays.")),
                code => refuse(alloc::format!("read-fault code={}", code), String::from("The file could not be read.")),
            })?;
            let snd = Sound::new(dec).map_err(|e| refuse(e.clone(), e))?;
            s.a_codec = snd.codec;
            s.dur_ms = audio_core::AudioDecoder::info(&snd.dec).frames.map_or(0, |f| f * 1000 / snd.rate.max(1) as u64);
            s.sound = Some(snd);
            return Ok(s);
        }
        let d = src.demux(room, false).map_err(|e| refuse(alloc::format!("demux ({})", e), alloc::format!("{}", e)))?;
        // three demuxers are held over this open (the picture's, `share`, the sound's own) and one sound
        let held = held.saturating_add(reader::table_cost(&d, 3, 1));
        s.need = held.saturating_add(budget::SIDE);
        if let Err((need, room)) = budget::admit(s.need, room) {
            return Err(refuse(
                alloc::format!("over-room need_kib={} room_kib={}", need / 1024, room / 1024),
                alloc::format!("Its sample tables need {} KiB; the room is {} KiB.", need / 1024, room / 1024),
            ));
        }
        s.dur_ms = d.duration_ns() / 1_000_000;
        if let Some(v) = d.video_track().cloned() {
            s.v_codec = media::tok(&v.codec);
            s.size = (v.width, v.height);
            // STRIAHOME C3: THE one budget rule (budget.rs): the cursors and the sample table, the decoder state (raw), SIDE.
            // Review B1, RENDERGUARD (SR1400): a side the film states over the core's `render::MAX_SOURCE_SIDE` (the one
            // limit any decoder in the tree can state) is refused by name; the sum is checked (an overflow
            // saturates, over any room). The film road has no renderer, so the core's limit is read, not its guard.
            let max = timeline_core::render::MAX_SOURCE_SIDE;
            if v.width > max || v.height > max {
                return Err(refuse(
                    alloc::format!("size-unsupported size={}x{} max={}", v.width, v.height, max),
                    alloc::format!("{}x{} is larger than {} a side: not played.", v.width, v.height, max),
                ));
            }
            let dec = budget::mul(v.width as usize, v.height as usize).and_then(|n| budget::mul(n, media::bytes_per_px(&v.codec)));
            let need = dec.and_then(|n| budget::add(held, n)).and_then(|n| budget::add(n, budget::SIDE)).unwrap_or(usize::MAX);
            s.need = need;
            if let Err((need, room)) = budget::admit(need, room) {
                return Err(refuse(
                    alloc::format!("frame-over-heap size={}x{} need_kib={} room_kib={}", v.width, v.height, need / 1024, room / 1024),
                    alloc::format!("{}x{} needs {} MiB; the room is {} MiB.", v.width, v.height, need >> 20, room >> 20),
                ));
            }
            match VDec::new(&v) {
                Ok(dec) => {
                    let first = d.track_index(v.id).map_or(Ok(None), |i| d.first_pts(i));
                    s.vpts0 = first.map_err(|e| refuse(alloc::format!("demux ({})", e), alloc::format!("{}", e)))?.unwrap_or(0);
                    if v.sample_count > 0 && v.duration_ns > 0 {
                        s.frame_ms = (v.duration_ns / v.sample_count / 1_000_000).clamp(1, 1000);
                    }
                    s.vdec = Some(dec);
                    s.v_eos = false;
                }
                Err(e) => s.note = Some(e),
            }
            s.vid = Some(v);
        }
        if let Some(a) = d.audio_track().cloned() {
            s.a_codec = media::tok(&a.codec);
            if audio_core::container::plays(d.format(), &a.codec) {
                match audio_core::container::open_demuxed(d.share()).map(audio_core::Decoder::from_source) {
                    Ok(dec) => match Sound::new(dec) {
                        Ok(snd) => {
                            s.sound = Some(snd);
                            s.share = Some(d.share());
                        }
                        Err(e) => s.note = Some(e),
                    },
                    Err(e) => s.note = Some(alloc::format!("audio: {:?}", e)),
                }
            } else {
                s.note = Some(alloc::format!("no sound decoder for {} in {:?}", s.a_codec, d.format()));
            }
        }
        if s.vdec.is_none() && s.sound.is_none() {
            let why = s.note.clone().unwrap_or_else(|| String::from("no-tracks"));
            return Err(refuse(alloc::format!("nothing-to-play ({})", why), why));
        }
        s.demux = Some(d);
        Ok(s)
    }

    fn has_video(&self) -> bool {
        self.vdec.is_some()
    }

    /// Open the sound's stream with its frame 0 at `at_ms` on the media timeline.
    fn audio_start(&mut self, at_ms: u64) {
        self.audio_stop();
        let Some(snd) = self.sound.as_ref() else { return };
        if self.audio_dead {
            return;
        }
        let (rate, ch) = (snd.out_rate, snd.out_ch);
        let h = sys(SYS_AUDIO_OPEN, rate as u64, ch as u64, 16, 0);
        self.handle = h;
        self.base_ms = at_ms;
        self.stream_ms = now_ms();
        self.fed = 0;
        self.live_under = 0;
        self.pcm.clear();
        self.pcm_at = 0;
        self.finished = None;
        if h <= 0 {
            self.audio_dead = true;
        }
        let mut l = Line::new(b":: STRIA: audio handle=");
        l.dec(h).put(b" rate=").dec(rate as i64).put(b" underruns=0 state=").put(if h > 0 { b"open" as &[u8] } else { b"refused" }).put(b" ::");
        l.wire();
    }

    /// Close the stream now (what is queued does not play).
    fn audio_stop(&mut self) {
        self.under += self.underruns();
        self.live_under = 0;
        if self.handle > 0 {
            sys(SYS_AUDIO_CLOSE, self.handle as u64, 0, 0, 0);
        }
        self.handle = 0;
        self.on_audio = false;
    }

    /// The stream died (-EIO) or never ran: the wall has the clock from here.
    fn audio_fail(&mut self) {
        self.audio_stop();
        self.audio_dead = true;
    }

    /// The live stream's underruns: its own count, or the last one it gave (a stream played out answers -EBADF).
    fn underruns(&mut self) -> i64 {
        if self.handle > 0 {
            let u = sys(SYS_AUDIO_POS, self.handle as u64, AUDIO_POS_UNDERRUNS, 0, 0);
            if u >= 0 {
                self.live_under = u;
            }
        }
        self.live_under
    }

    /// Advance the clock to `now`.
    fn clock(&mut self, now: u64) {
        let dt = now.saturating_sub(self.last_ms);
        self.last_ms = now;
        if !self.playing {
            return;
        }
        if self.handle > 0 {
            self.underruns(); // kept while the stream lives
            let p = sys(SYS_AUDIO_POS, self.handle as u64, AUDIO_POS_PLAYED, 0, 0);
            let rate = self.sound.as_ref().map_or(48_000, |s| s.out_rate).max(1) as u64;
            if p < 0 {
                self.audio_fail();
            } else if p > 0 {
                self.audio_ok = true;
                let drained = self.finished.is_some() && p as u64 >= self.fed;
                if !drained {
                    let a = self.base_ms + p as u64 * 1000 / rate;
                    self.media_ms = a.max(self.media_ms.saturating_sub(40)); // a re-read's jitter never runs the picture back
                    self.on_audio = true;
                    return;
                }
                // played out: the wall carries on from the sound's end
            } else if now.saturating_sub(self.stream_ms) < AUDIO_WAIT_MS {
                return; // the ring is arming: the picture holds
            } else {
                Line::new(b":: STRIA: audio handle=").dec(self.handle).put(b" rate=").dec(rate as i64).put(b" underruns=0 state=never-ran ::").wire();
                self.audio_fail();
            }
        }
        self.on_audio = false;
        self.media_ms += dt;
    }

    /// Feed the stream until it is full (or the per-pass bound): decoded blocks, gained, written.
    fn feed_audio(&mut self) {
        if self.handle <= 0 || self.finished.is_some() {
            return;
        }
        let h = self.handle as u64;
        let mut blocks = 0usize;
        let mut fail = false;
        if let Some(snd) = self.sound.as_mut() {
            let fsz = 2 * snd.out_ch;
            loop {
                if self.pcm_at >= self.pcm.len() {
                    self.pcm.clear();
                    self.pcm_at = 0;
                    if snd.eos {
                        if sys(SYS_AUDIO_WRITE, h, 0, 0, 0) == 0 {
                            self.finished = Some(now_ms());
                        }
                        break;
                    }
                    if blocks >= BLOCKS_PER_TICK {
                        break;
                    }
                    self.audio_frames += snd.block(&mut self.pcm, self.gain) as u64;
                    blocks += 1;
                    continue;
                }
                let end = (self.pcm_at + AUDIO_WRITE_MAX).min(self.pcm.len());
                let r = sys(SYS_AUDIO_WRITE, h, self.pcm[self.pcm_at..].as_ptr() as u64, (end - self.pcm_at) as u64, 0);
                if r > 0 {
                    self.pcm_at += r as usize;
                    self.fed += r as u64 / fsz as u64;
                } else if r == EAGAIN {
                    break;
                } else {
                    fail = true;
                    break;
                }
            }
        }
        if fail {
            self.audio_fail();
        }
    }

    /// Decode until one picture is converted and waiting, or about one picture's time has gone: the clock read again
    /// after every packet, so each picture is judged against the time it is ready at.
    fn pull_video(&mut self) {
        let t0 = now_ms();
        while self.next.is_none() && self.pull_packet() {
            let now = now_ms();
            self.clock(now);
            if now.saturating_sub(t0) >= self.frame_ms {
                break;
            }
        }
    }

    /// One packet decoded (`false`: none left, or no pictures).
    fn pull_packet(&mut self) -> bool {
        let (Some(d), Some(vdec), Some(vt)) = (self.demux.as_mut(), self.vdec.as_mut(), self.vid.as_ref()) else { return false };
        if self.v_eos && !vdec.pending() {
            return false;
        }
        let z = vt.to_ns(self.vpts0);
        let to_ms = move |ns: i64| (ns - z).max(0) as u64 / 1_000_000;
        let (skip, fms, media) = (self.skip_until, self.frame_ms, self.media_ms);
        let stale = self.last_shown.map_or(0, |t| t + STALE_MS); // none shown yet: the first is drawn, however late
        let want = move |pts: u64| pts >= skip && (pts + fms > media || pts >= stale);
        let pkt = loop {
            match d.try_next_packet() {
                Ok(Some(p)) if p.track == vt.id => break Some(p),
                Ok(Some(_)) => continue,
                Ok(None) => break None,
                Err(e) => {
                    // the pictures stop here and the end line says so: never a shorter film that passes
                    if !self.cut {
                        Line::new(b":: STRIA: packet error ").put(ui::fit(&alloc::format!("{}", e), 120).as_bytes()).put(b" ::").wire();
                    }
                    self.cut = true;
                    break None;
                }
            }
        };
        let (data, pts_ns): (&[u8], i64) = match &pkt {
            // the payload whole: demux_core has put a header-stripped track's `frame_prefix` in front (tests/stripped.rs)
            Some(p) => (p.data.as_slice(), vt.to_ns(p.pts)),
            None => {
                self.v_eos = true;
                (&[] as &[u8], 0)
            }
        };
        let pts_ms = to_ms(pts_ns);
        match vdec.decode(data, pts_ms, pts_ns, &to_ms, &want, &mut self.pend, VID_W, VID_H) {
            Ok(Out::Shown(t)) => {
                self.decoded += 1;
                self.seen_ms = self.seen_ms.max(t);
                self.next = Some(t);
            }
            Ok(Out::Dropped(t)) => {
                self.decoded += 1;
                if t >= skip {
                    self.seen_ms = self.seen_ms.max(t);
                    self.dropped += 1;
                }
            }
            Ok(Out::None) => {}
            Err(e) => {
                self.errs += 1;
                if pts_ms >= skip {
                    self.seen_ms = self.seen_ms.max(pts_ms); // its film time went by with no picture
                    self.lost += 1;
                }
                if self.errs <= 3 {
                    Line::new(b":: STRIA: decode error pts_ms=").dec(pts_ms as i64).put(b" ").put(ui::fit(&e, 80).as_bytes()).put(b" ::").wire();
                }
            }
        }
        true
    }

    /// Show the waiting picture if its time has come: into the back buffer's video rect. `true` = shown.
    fn show_due(&mut self, fb: &mut [u32]) -> bool {
        let Some(t) = self.next else { return false };
        if t > self.media_ms {
            return false;
        }
        for r in 0..VID_H {
            fb[r * ui::W..r * ui::W + VID_W].copy_from_slice(&self.pend[r * VID_W..r * VID_W + VID_W]);
        }
        self.next = None;
        self.gap_max = self.gap_max.max(t.saturating_sub(self.last_shown.unwrap_or(self.skip_until)));
        self.last_shown = Some(t);
        let late = self.media_ms - t;
        self.shown += 1;
        self.sync_sum += late;
        self.late_max = self.late_max.max(late);
        self.behind |= late > FLOOR_LATE_MS && now_ms().saturating_sub(self.since) > SLOW_SETTLE_MS;
        if self.on_audio {
            self.by_audio += 1;
        }
        if self.shown % 30 == 0 {
            Line::new(b":: STRIA: frame n=").dec(self.shown as i64).put(b" pts_ms=").dec(t as i64).put(b" late_ms=").dec(late as i64).put(b" ::").wire();
        }
        true
    }

    /// STRIASLOWWORDS: the pictures miss the ratio or the lateness. Damaged pictures are not the computer's slowness, so
    /// they are not counted here; nor are the pictures passed while catching up with a start or a seek. Asked every pass.
    fn too_slow(&mut self) -> bool {
        if now_ms().saturating_sub(self.since) <= SLOW_SETTLE_MS {
            self.base = (self.shown, self.dropped);
            return self.behind;
        }
        let shown = self.shown - self.base.0;
        let n = shown + self.dropped - self.base.1;
        self.behind || (n >= if self.ended { 1 } else { SLOW_MIN } && shown * FLOOR_RATIO < n)
    }

    /// Both halves done: the pictures shown or passed, the sound played out (or gone).
    fn done(&self, now: u64) -> bool {
        let v_done = !self.has_video() || (self.v_eos && self.next.is_none() && !self.vdec.as_ref().is_some_and(|v| v.pending()));
        let a_done = match (&self.sound, self.handle > 0) {
            (None, _) => true,
            (Some(s), false) => s.eos || self.audio_dead || self.has_video(),
            (Some(_), true) => match self.finished {
                None => false,
                Some(at) => {
                    let p = sys(SYS_AUDIO_POS, self.handle as u64, AUDIO_POS_PLAYED, 0, 0);
                    p < 0 || p as u64 >= self.fed || now.saturating_sub(at) > DRAIN_MS
                }
            },
        };
        // a video whose sound could not play ends with its pictures; an audio-only file whose sound could not play
        // ends when its decode has run out (the wall clock has nothing else to wait for)
        let a_done = a_done || (self.audio_dead && self.sound.as_ref().map_or(true, |s| s.eos || self.has_video()));
        v_done && a_done
    }

    /// The wire's end line (once).
    fn end_line(&mut self) {
        let f = self.end_fields();
        let mut l = Line::new(b":: STRIA: end -> ");
        l.put(f.verdict.as_bytes());
        if let Some(r) = f.reason {
            l.put(b" reason=").put(r.as_bytes());
        }
        l.put(b" ").put(f.text.as_bytes());
        l.wire();
    }

    /// STRIAHOME C5 (R3.8): the end line's verdict and fields (the audio end line said here), returned so the
    /// self-test prints them first on its ONE end line.
    fn end_fields(&mut self) -> selftest::FilmFields {
        let under = self.underruns();
        if self.sound.is_some() && self.handle > 0 {
            let rate = self.sound.as_ref().map_or(0, |s| s.out_rate);
            Line::new(b":: STRIA: audio handle=").dec(self.handle).put(b" rate=").dec(rate as i64).put(b" underruns=").dec(under).put(b" state=end ::").wire();
        }
        let fault = self.cut || self.file.as_ref().is_some_and(|f| f.fault() != 0);
        let under = self.under + under;
        let all = self.shown + self.dropped + self.lost;
        // the pictures decoded, or refused, after the last one shown are a gap too
        let gap = self.last_shown.map_or(self.gap_max, |t| self.gap_max.max(self.seen_ms.saturating_sub(t)));
        let (verdict, reason) = if fault {
            ("FAIL", Some("read-fault"))
        } else if self.has_video() && self.shown == 0 {
            ("FAIL", Some("no-frame"))
        } else if !self.has_video() && self.audio_frames == 0 {
            ("FAIL", Some("no-sound"))
        } else if self.errs > 0 && selftest::ARMED.load(core::sync::atomic::Ordering::Relaxed) {
            // the staged film has no damage; a person's film may, and is judged by its gaps and its count
            ("FAIL", Some("decode"))
        } else if gap > FLOOR_GAP_MS {
            ("FAIL", Some("gap"))
        } else if under > FLOOR_UNDERRUNS {
            ("FAIL", Some("underruns"))
        } else if self.shown * FLOOR_RATIO < all {
            ("FAIL", Some("pace")) // `pace` and `late`: selftest.rs `end` may say UNSHOWN
        } else if self.late_max > FLOOR_LATE_MS {
            ("FAIL", Some("late"))
        } else {
            ("PASS", None)
        };
        let mut l = Line::new(b"");
        l.put(b"frames=").dec(self.shown as i64);
        l.put(b" audio=").put(if !self.audio_ok { b"none" as &[u8] } else if under > FLOOR_UNDERRUNS { b"gaps" } else { b"ok" });
        l.put(b" drift_ms=").dec((self.sync_sum / self.shown.max(1)) as i64);
        l.put(b" film_gap_ms=").dec(gap as i64).put(b" film_underruns=").dec(under);
        l.put(b" film_shown=").dec(self.shown as i64).put(b"/").dec(all as i64);
        l.put(b" late_max_ms=").dec(self.late_max as i64);
        l.put(b" dropped=").dec(self.dropped as i64).put(b" errs=").dec(self.errs as i64);
        l.put(b" clock=").put(if self.by_audio > 0 && self.by_audio * 2 >= self.shown { b"audio" as &[u8] } else { b"wall" });
        let n = self.decoded.max(1);
        l.put(b" film_pic_ms=").dec((self.pic_ms / n) as i64).put(b"/").dec(self.frame_ms as i64);
        l.put(b" film_snd_ms=").dec((self.snd_ms / n) as i64);
        l.put(b" ::");
        let text = String::from(core::str::from_utf8(&l.b[..l.n - 3]).unwrap_or(""));
        selftest::FilmFields { verdict, reason, frame_ms: self.frame_ms, text }
    }

    /// Restart the sound at `at_ms` (a seek, a resume): the decoder repositioned by its own table (else from the
    /// top, dropped up to `at_ms`), a fresh stream.
    fn audio_restart(&mut self, at_ms: u64) {
        if self.audio_dead {
            return;
        }
        let share = self.share.as_ref().map(|d| d.share());
        if let Some(snd) = self.sound.as_mut() {
            let rebuild = move || share.as_ref().and_then(|d| audio_core::container::open_demuxed(d.share()).ok().map(audio_core::Decoder::from_source));
            snd.seek(at_ms, &rebuild);
        }
        self.audio_start(at_ms);
    }

    /// Seek both halves to `ms` (the transport bar, the arrows): the picture from the keyframe at or before it,
    /// decoded unseen up to `ms`; the sound repositioned and its stream reopened; the clock set.
    pub fn seek(&mut self, ms: u64) {
        let ms = if self.dur_ms > 0 { ms.min(self.dur_ms.saturating_sub(1)) } else { ms };
        if let (Some(d), Some(vt), Some(vdec)) = (self.demux.as_mut(), self.vid.as_ref(), self.vdec.as_mut()) {
            let target = vt.to_ns(self.vpts0) + ms as i64 * 1_000_000;
            let key = d.track_index(vt.id).map_or(Ok(None), |i| reader::seek(d, i, target));
            vdec.reset();
            // a seek whose table would not read leaves the cursor where it was: no picture from there is shown as `ms`
            self.v_eos = key.is_err();
            self.cut |= key.is_err();
            let key = key.ok().flatten();
            self.next = None;
            self.skip_until = ms;
            (self.last_shown, self.seen_ms) = (None, ms);
            let mut l = Line::new(b":: STRIA: seek to_ms=");
            l.dec(ms as i64).put(b" key_ms=").dec(key.map_or(-1, |k| (k - target + ms as i64 * 1_000_000) / 1_000_000)).put(b" ::");
            l.wire();
        }
        self.media_ms = ms;
        self.since = now_ms();
        self.ended = false;
        if self.playing {
            self.audio_restart(ms);
        } else {
            self.audio_stop();
        }
    }

    /// Pause (the stream closes: nothing queued plays on) or resume (the sound restarts where the clock stands).
    pub fn set_playing(&mut self, on: bool) {
        if on == self.playing {
            return;
        }
        self.last_ms = now_ms();
        self.since = self.last_ms;
        if on {
            if self.ended {
                self.playing = true;
                self.seek(0);
                return;
            }
            self.playing = true;
            let at = self.media_ms;
            self.audio_restart(at);
        } else {
            self.playing = false;
            self.audio_stop();
        }
    }
}

// ---- the program ------------------------------------------------------------------------------------------------

/// The window's words when nothing plays (a refusal, or no file yet).
fn say(win: &mut Win, title: &str, lines: &[&str]) {
    ui::fill(&mut win.fb, 0, 0, MAX_W, MAX_H, BG);
    ui::text(&mut win.fb, 12, 16, title, INK);
    for (i, s) in lines.iter().enumerate() {
        let mut y = 40 + i as i32 * 24;
        for chunk in ui::fit(s, 33 * 3).as_bytes().chunks(33) {
            ui::text(&mut win.fb, 12, y, core::str::from_utf8(chunk).unwrap_or("?"), DIM);
            y += 10;
        }
    }
    win.present();
}

/// One sentence over the foot of the picture, broken between words; the next picture drawn takes it away.
fn caption(fb: &mut [u32], words: &str) {
    let mut lines: Vec<String> = alloc::vec![String::new()];
    for w in words.split(' ') {
        let l = lines.last_mut().expect("never empty");
        if !l.is_empty() && l.len() + 1 + w.len() > 33 {
            lines.push(String::from(w));
        } else {
            if !l.is_empty() {
                l.push(' ');
            }
            l.push_str(w);
        }
    }
    let h = 12 * lines.len() as i32 + 12;
    let y = VID_H as i32 - h;
    ui::fill(fb, 0, y, MAX_W, h, BG);
    for (i, l) in lines.iter().enumerate() {
        ui::text(fb, 12, y + 8 + 12 * i as i32, l, INK);
    }
}

/// The picture rect when the file has no pictures: what is playing.
fn paint_sound_only(win: &mut Win, s: &Session) {
    ui::fill(&mut win.fb, 0, 0, MAX_W, VID_H as i32, BG);
    ui::text(&mut win.fb, 12, 16, "Stria", INK);
    let name = s.path.rsplit('/').next().unwrap_or(&s.path);
    ui::text(&mut win.fb, 12, 40, &ui::fit(name, 33), INK);
    ui::text(&mut win.fb, 12, 56, &alloc::format!("audio: {}", s.a_codec), DIM);
    if let Some(n) = &s.note {
        ui::text(&mut win.fb, 12, 72, &ui::fit(n, 33), DIM);
    }
}

/// The Player opens `path` as an edit when its name ends `.edl`, any case (vplay's `is_edl` rule).
fn is_edl(path: &str) -> bool {
    let n = path.len();
    n > 4 && path.is_char_boundary(n - 4) && path[n - 4..].eq_ignore_ascii_case(".edl")
}

/// STRIAHOME C4: open the edit at `path` (`room`: the room rule's override) and say so on the wire, or say the refusal
/// on the wire and the window.
pub fn open_edl(win: &mut Win, path: &str, room: Option<usize>, given: Option<reader::Given>) -> Result<edl::play::Player, Refusal> {
    match edl::play::Player::open(path, room, given) {
        Ok(p) => {
            p.open_line();
            ui::fill(&mut win.fb, 0, 0, MAX_W, MAX_H, 0);
            Ok(p)
        }
        Err(r) => {
            // a room override is the self-test's room leg only (selftest.rs), whose refusal is the leg's subject: it is said
            // `REFUSED`, so the lane's fault scan (arroyo `scan_serial_faults`, `-> FAIL`) does not read the asked-for
            // refusal as a fault; the leg's own verdict is in the end line (`edl_room=`)
            let verdict: &[u8] = if room.is_some() { b" -> REFUSED reason=" } else { b" -> FAIL reason=" };
            Line::new(b":: STRIA: open path=").put(path.as_bytes()).put(verdict).put(r.reason.as_bytes()).put(b" ::").wire();
            say(win, "Stria", &[&ui::fit(path, 99), &r.say]);
            Err(r)
        }
    }
}

/// Open `path` and say so on the wire (and on the window when it cannot).
fn open(win: &mut Win, path: &str) -> Option<Cur> {
    if is_edl(path) {
        return open_edl(win, path, None, None).ok().map(Cur::Edl);
    }
    open_film(win, path).map(Cur::Film)
}

/// A film (`Session`).
fn open_film(win: &mut Win, path: &str) -> Option<Session> {
    match Session::open(path) {
        Ok(mut s) => {
            let mut l = Line::new(b":: STRIA: open path=");
            l.put(path.as_bytes()).put(b" tracks=v:").put(s.v_codec.as_bytes()).put(b" a:").put(s.a_codec.as_bytes());
            l.put(b" dur_ms=").dec(s.dur_ms as i64).put(b" size=").dec(s.size.0 as i64).put(b"x").dec(s.size.1 as i64);
            l.put(b" bytes=").dec(sys::stat_size(path.as_bytes()).unwrap_or(0) as i64);
            l.put(b" need_kib=").dec((s.need / 1024) as i64).put(b" room_kib=").dec((s.room / 1024) as i64).put(b" ::");
            l.wire();
            if let Some(n) = &s.note {
                Line::new(b":: STRIA: note ").put(ui::fit(n, 120).as_bytes()).put(b" ::").wire();
            }
            ui::fill(&mut win.fb, 0, 0, MAX_W, MAX_H, 0);
            if !s.has_video() {
                paint_sound_only(win, &s);
            }
            s.audio_start(0);
            Some(s)
        }
        Err(r) => {
            Line::new(b":: STRIA: open path=").put(path.as_bytes()).put(b" -> FAIL reason=").put(r.reason.as_bytes()).put(b" ::").wire();
            if !selftest::ARMED.load(core::sync::atomic::Ordering::Relaxed) {
                // STRIAHOME C5: in self-test mode the ONE end line is `selftest::after_film`'s (film=FAIL there)
                Line::new(b":: STRIA: end -> FAIL reason=open frames=0 audio=none drift_ms=0 late_max_ms=0 dropped=0 clock=wall ::").wire();
            }
            say(win, "Stria", &[&ui::fit(path, 99), &r.say]);
            None
        }
    }
}

/// A file named on the command line, else the staged sample.
fn first_path() -> Option<String> {
    if let Some(a) = una_abi::args() {
        if let Some(p) = a.get(1).and_then(|b| core::str::from_utf8(b).ok()) {
            return Some(String::from(p));
        }
    }
    TESTF.iter().find(|p| sys::stat_size(p.as_bytes()).is_ok()).map(|p| String::from(*p))
}

/// The mailbox: a Quarry open is a BUS_VERB_NOTICE frame whose body is the file's path.
fn notice_path() -> Option<String> {
    static mut RX: [u8; BUS_FRAME_MAX] = [0; BUS_FRAME_MAX];
    // SAFETY: one thread; nothing else borrows RX.
    let rx = unsafe { &mut *core::ptr::addr_of_mut!(RX) };
    loop { // BUSKEEPCRATE (LEDGER SR186; BP-ring3-19): the program's ONE reader, KEEPREADERS' shape — drained every pass
        let n = una_abi::mbox_recv(rx, MRECV_NOWAIT, vein_ring3::bus::keep(), sys); // the program's kept frames first, then the mailbox
        if n < BUS_HDR_LEN as i64 {
            return None; // -EAGAIN: the mailbox is empty
        }
        if rx[0..4] != BUS_MAGIC || rx[5] != BUS_KIND_REPLY {
            continue; // not a kernel delivery: nothing of this program reads it
        }
        match rx[6] {
            BUS_VERB_NOTICE => {
                let blen = u32::from_le_bytes([rx[48], rx[49], rx[50], rx[51]]) as usize;
                let body = &rx[BUS_HDR_LEN..(BUS_HDR_LEN + blen).min(n as usize)];
                if let Ok(p) = core::str::from_utf8(body) {
                    if p.starts_with('/') {
                        return Some(String::from(p)); // a Quarry open: the file's absolute path
                    }
                }
            }
            una_abi::BUS_VERB_OPEN_ARG => {} // a running instance's launch argument: not read yet (owed, LEDGER SR186's proposal)
            una_abi::BUS_VERB_PREF_CHANGED => {} // Stria subscribes to no key
            _ => {} // a reply no ask waits for (Stria asks nothing through `bus_ask` today)
        }
    }
}

#[no_mangle]
#[link_section = ".text.entry"]
pub extern "C" fn _start() -> ! {
    budget::init(); // STRIAHOME C3: the break before any allocation (budget.rs)
    selftest::T0.store(now_ms(), core::sync::atomic::Ordering::Relaxed); // STRIAHOME R4.1: the self-test's clock origin
    let _ = &APP_NOTE;
    let base = landmark_base();
    // The window first (a launch during the desktop's own start may meet a busy compositor: retry for 5 s).
    let mut id = sys(SYS_WIN_CREATE, MAX_W as u64, MAX_H as u64, 0, 0);
    let mut tries = 0;
    while id < 0 && tries < 50 {
        sleep_ms(100);
        id = sys(SYS_WIN_CREATE, MAX_W as u64, MAX_H as u64, 0, 0);
        tries += 1;
    }
    if id < 0 {
        Line::new(b":: STRIA: SYS_WIN_CREATE refused code=").dec(id).put(b" ::").wire();
        exit(1);
    }
    let mut win = Win { id, surf: (base + 0x5000) as *mut u32, flags: unsafe { ((base + 0x4000) as *const u32).add(0x20 / 4) }, fb: alloc::vec![BG; ui::W * ui::H] };
    // STRIAHOME C5 (R3.3): the self-test's trigger, read before the first open
    let armed = selftest::trigger();
    let mut cur: Option<Cur> = match first_path() {
        Some(p) => open(&mut win, &p),
        None => {
            say(&mut win, "Stria", &["Open a video or a sound:", "stria <path>, or double-click it in Quarry."]);
            None
        }
    };
    let mut t = Transport { vol: bar::VOL_MAX, muted: false, ptr: None, buttons: 0, sec: u64::MAX };
    // the film leg's fields, waiting for the session to be dropped (R5.1(b)); a film that did not open is film=FAIL
    let mut pending: Option<selftest::FilmFields> = match (&armed, &cur) {
        (Some(_), None) => Some(selftest::FilmFields { verdict: "FAIL", reason: Some("open"), frame_ms: 0, text: String::from("frames=0 audio=none drift_ms=0 late_max_ms=0 dropped=0 clock=wall") }),
        _ => None,
    };
    loop {
        if let (Some(f), Some(a)) = (pending.take(), armed.as_ref()) {
            cur = None; // the film's session is freed BEFORE the EDL legs
            selftest::after_film(&mut win, a, f);
        }
        let now = now_ms();
        let mut dirty = false;
        // Input: the keys and the pointer drive the transport; Esc and the window's close quit.
        let mut k = 0;
        while k < 32 {
            let ev = sys(SYS_INPUT_POLL, 0, 0, 0, 0);
            if ev < 0 {
                break;
            }
            k += 1;
            let ev = ev as u64;
            let p = input_ev_payload(ev);
            match input_ev_type(ev) {
                INPUT_EV_CLOSE_REQ => exit(0),
                INPUT_EV_KEY_DOWN if p as u8 == KEY_ESC => exit(0),
                INPUT_EV_KEY_DOWN => {
                    if let Some(c) = cur.as_mut() {
                        dirty |= t.key(c.play(), p as u8);
                    }
                }
                INPUT_EV_MOUSE_ABS => {
                    // AETHERPTR (B543): the system pointer in this window's px; CURSORSHAPE (B550): the hand over a
                    // control, asked of the compositor on every pointer event (the kernel compares, no ring-3 cache).
                    let (x, y) = input_ev_xy(p);
                    t.ptr = Some((x, y));
                    let over = cur.as_ref().is_some_and(|c| bar::over_control(x, y, &c.pos()));
                    let _ = sys(SYS_CURSOR_SHAPE, if over { CURSOR_HAND } else { CURSOR_ARROW }, 0, 0, 0);
                }
                INPUT_EV_BUTTON => {
                    let (m, was) = (p as u8, t.buttons);
                    t.buttons = m;
                    if m & 1 != 0 && was & 1 == 0 {
                        if let (Some(c), Some((x, y))) = (cur.as_mut(), t.ptr) {
                            dirty |= t.click(c.play(), x, y);
                        }
                    }
                }
                _ => {}
            }
        }
        if let Some(p) = notice_path() {
            if let Some(mut c) = cur.take() {
                c.stop();
            }
            cur = open(&mut win, &p);
            if let Some(c) = cur.as_mut() {
                c.play().set_gain(t.gain());
            }
            t.sec = u64::MAX;
        }
        let s = match cur.as_mut() {
            None => {
                sleep_ms(50);
                continue;
            }
            Some(Cur::Edl(p)) => {
                // STRIAHOME C4: the edit's pass (sound, clock, the picture due), then the bar as the film's
                dirty |= p.tick(now, &mut win);
                // an edit that cannot go on says why over its last picture
                let said = p.say.take();
                if let Some(w) = &said {
                    caption(&mut win.fb, w);
                }
                dirty |= said.is_some();
                let pos = p.pos();
                let sec = pos.media_ms / 1000 + if pos.playing { 0 } else { 1 << 40 };
                if dirty || sec != t.sec {
                    t.sec = sec;
                    bar::paint(&mut win.fb, &pos, t.vol, t.muted);
                    if win.visible() || said.is_some() {
                        win.present();
                    }
                }
                sleep_ms(if pos.playing { 5 } else { 10 });
                continue;
            }
            Some(Cur::Film(s)) => s,
        };
        s.clock(now);
        let t0 = now_ms();
        s.feed_audio();
        let t1 = now_ms();
        s.pull_video();
        s.snd_ms += t1.saturating_sub(t0);
        s.pic_ms += now_ms().saturating_sub(t1);
        dirty |= s.show_due(&mut win.fb);
        if !s.ended && s.playing && s.done(now) {
            s.ended = true;
            s.playing = false;
            if armed.is_some() {
                pending = Some(s.end_fields()); // the self-test prints the ONE end line after its legs
            } else {
                s.end_line();
            }
            s.audio_stop();
            dirty = true;
        }
        // STRIASLOWWORDS: said once a film, while the window can be seen, drawn into each picture before it is presented (so it does not flash)
        let slow = s.too_slow();
        if slow && armed.is_none() && win.visible() && s.slow_at.is_none() {
            s.slow_at = Some(now);
            dirty = true;
            Line::new(b":: STRIA: slow frames=").dec(s.shown as i64).put(b"/").dec((s.shown + s.dropped) as i64).put(b" late_max_ms=").dec(s.late_max as i64).put(b" ::").wire();
        }
        if dirty && s.slow_at.is_some_and(|t| now.saturating_sub(t) < SLOW_SAY_MS) {
            caption(&mut win.fb, SLOW_WORDS);
        }
        // The bar: on every picture, every second of the clock, and every transport act.
        let sec = s.media_ms / 1000 + if s.playing { 0 } else { 1 << 40 };
        if dirty || sec != t.sec {
            t.sec = sec;
            bar::paint(&mut win.fb, &Play::pos(s), t.vol, t.muted);
            if win.visible() {
                win.present();
            }
        }
        let wait = match s.next {
            Some(n) if s.playing => n.saturating_sub(s.media_ms).clamp(1, 10),
            None if s.playing && s.has_video() && !s.v_eos => 1, // behind: the time goes to the decoder
            _ => 10,
        };
        sleep_ms(wait);
    }
}

/// The transport's own state: the volume (0 ..= bar::VOL_MAX), mute, the pointer, the buttons held, the bar's last
/// painted second.
struct Transport {
    vol: i32,
    muted: bool,
    ptr: Option<(i32, i32)>,
    buttons: u8,
    sec: u64,
}

impl Transport {
    /// The sound's gain (Q8): the volume step, 0 when muted. A new gain reaches the blocks decoded from now on (the
    /// stream already holds about a ring of the old one).
    fn gain(&self) -> i32 {
        if self.muted { 0 } else { self.vol * 256 / bar::VOL_MAX }
    }

    /// The wire line of every transport act: `:: STRIA: transport how=<key|click> act=<a> ms=<clock> vol=<v> muted=<0|1> ::`.
    fn said(&self, s: &dyn Play, how: &[u8], act: &[u8]) {
        let mut l = Line::new(b":: STRIA: transport how=");
        l.put(how).put(b" act=").put(act).put(b" ms=").dec(s.pos().media_ms as i64).put(b" vol=").dec(self.vol as i64);
        l.put(b" muted=").dec(self.muted as i64).put(b" ::");
        l.wire();
    }

    /// Space plays/pauses, Left/Right seek 5 s, Up/Down step the volume, `m` mutes. `true` = repaint.
    fn key(&mut self, s: &mut dyn Play, c: u8) -> bool {
        match c {
            b' ' => {
                let on = !s.pos().playing;
                s.set_playing(on);
                self.said(s, b"key", if on { b"play" } else { b"pause" });
            }
            KEY_LEFT => {
                s.seek(s.pos().media_ms.saturating_sub(5_000));
                self.said(s, b"key", b"seek");
            }
            KEY_RIGHT => {
                s.seek(s.pos().media_ms + 5_000);
                self.said(s, b"key", b"seek");
            }
            KEY_UP | KEY_DOWN => {
                self.vol = (self.vol + if c == KEY_UP { 1 } else { -1 }).clamp(0, bar::VOL_MAX);
                self.muted = false;
                s.set_gain(self.gain());
                self.said(s, b"key", b"vol");
            }
            b'm' | b'M' => {
                self.muted = !self.muted;
                s.set_gain(self.gain());
                self.said(s, b"key", b"mute");
            }
            _ => return false,
        }
        true
    }

    /// A left press at `(x, y)` (window px): the bar's control under it. `true` = repaint.
    fn click(&mut self, s: &mut dyn Play, x: i32, y: i32) -> bool {
        match bar::hit(x, y, &s.pos()) {
            bar::Hit::Play => {
                let on = !s.pos().playing;
                s.set_playing(on);
                self.said(s, b"click", if on { b"play" } else { b"pause" });
            }
            bar::Hit::Seek(ms) => {
                s.seek(ms);
                self.said(s, b"click", b"seek");
            }
            bar::Hit::Mute => {
                self.muted = !self.muted;
                s.set_gain(self.gain());
                self.said(s, b"click", b"mute");
            }
            bar::Hit::Vol(v) => {
                self.vol = v.clamp(0, bar::VOL_MAX);
                self.muted = false;
                s.set_gain(self.gain());
                self.said(s, b"click", b"vol");
            }
            bar::Hit::Nothing => return false,
        }
        true
    }
}

#[panic_handler]
fn panic(info: &core::panic::PanicInfo) -> ! {
    // STRIAHOME R4.2 over MEMROOM (SBRKCEIL S5): an allocation the heap could not serve ends here with EXIT_OOM, named by
    // the allocator's own message ("memory allocation of <n> bytes failed"); no allocation from here on.
    let status = vein_ring3::heap::exit_status(3);
    let oom = status == una_abi::EXIT_OOM;
    let mut l = StackLine::<200>::new();
    if oom {
        l.s(":: STRIA: oom used=").u(HEAP.usage().0).s(" what=");
    } else {
        l.s(":: STRIA: panic what=");
    }
    let _ = core::fmt::write(&mut l, format_args!("{}", info.message()));
    l.s(" ");
    write(l.bytes());
    write(b"::\n");
    // STRIAHOME review condition 1: under the self-test a panic still ends the line, so the kernel does not wait 45 s
    if selftest::ARMED.load(core::sync::atomic::Ordering::Relaxed) {
        write(if oom { b":: STRIA: end -> FAIL edl=FAIL edl_reason=oom ::\n" as &[u8] } else { b":: STRIA: end -> FAIL edl=FAIL edl_reason=panic ::\n" });
    }
    exit(status)
}

/// EXECNAME (B322, R82): the launch declaration — it opens a window (SYS_WIN_CREATE), so a bare `stria` detaches like
/// `bg`. Kept by the link scripts under a PT_NOTE header; read by `midden_core::app_note_flags`.
#[used]
#[link_section = ".note.unaos.app"]
static APP_NOTE: una_abi::AppNote = una_abi::AppNote::new(una_abi::APP_FLAG_WINDOWED);
