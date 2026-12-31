#![no_std]
#![no_main]
// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
// STRIAMETAL (LEDGER SR139): `APPS/STRIA.ELF` — Stria, UnaOS's A/V handler (CODEX §2; Amendment II: Aether renders,
// Stria plays), as ONE ring-3 program on the image. Peter (2026-10-14): "which is the base handler that takes care of
// playing video? throw getting it up to speed natively into the mix."
//
// WHAT IT IS. A resizable window (SYS_WIN_CREATE2, 960x540 logical) over one media file read off the volume: `stria <path>` (argv[1]; a Quarry double-click
// passes the path the same way, video/quarry/openers.rs; one while it runs comes as a frame in this program's mailbox, polled
// every pass). The container is demuxed by demux_core (MP4, Matroska, WebM; a bare WAV/FLAC/Ogg/MP3/AAC/AIFF file goes
// straight to audio_core), the pictures decoded by vp8_core / vp9_core / av1_core / h264_core and the sound by
// audio_core — the SAME no_std cores the host Stria (handlers/stria, gneiss_pal's dsp arm) plays through (seam
// `shared-core`). STRIACUT (LEDGER SR10301): the kernel's Player and editor are gone; this program is the one editor and
// player, and their code that no core held came here.
//
// THE LOOP (mirrors handlers/stria/src/media.rs's `Player::tick` and the kernel's vplay.rs job/consumer split): drain the
// input ring and the mailbox; advance the CLOCK; feed the sound (SYS_AUDIO_WRITE until -EAGAIN, the unaccepted tail kept);
// show the picture that is due (SYS_WIN_PRESENT_ROWS); sleep until the next one is (at most 10 ms; 1 ms while behind). The
// pictures are decoded ahead on another core (ahead.rs), those of a film that leaves no room for them too: that worker draws
// into the window's own surface, lent to it for as long as one picture is drawn.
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
// five volume steps (the system's volume: volume.rs); both slide under a held button. A click on a film's picture plays/pauses. Keys: Space plays/pauses, Left/Right seek 5 s, Up/Down step the volume, `m` mutes, Esc quits.
// The pointer is the one the kernel delivers (AETHERPTR B543: INPUT_EV_MOUSE_ABS in window px) and its shape is asked
// of the compositor (CURSORSHAPE B550: the hand over a control). Pause CLOSES the sound's stream (nothing queued plays
// on); resume and seek reopen it at the clock (audio_core's own seek table, demux_core's keyframe seek, the pictures
// decoded unseen up to the target). Every act: `:: STRIA: transport how=<key|click|menu> act=<a> ms=<n> vol=<n> muted=<n> ::`.
//
// FILE ASSOCIATION. res/app.res declares the media types (video/webm, video/mp4, video/x-matroska, audio/wav,
// audio/mpeg, audio/flac, audio/ogg, audio/aac, audio/mp4, audio/aiff); APPRES publishes them at the program's sight
// and, under the kernel's `stria`, fs/assoc.rs puts STRIA.ELF first among their registrants, so a Quarry double-click
// opens the file here (the path arrives in the mailbox: `notice_path`; a file opened while one plays replaces it).
//
// HEAP. The file is read as it plays, at an offset (reader.rs: demux_core's `ReadAt`), and a picture's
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
//   the machine, not the player. film_pic_ms / film_snd_ms: the wall time a picture cost, its pictures' half (its parts are
//   film_read_us, film_dec_us, film_draw_us, film_show_us) and its sound's; whatever else the host ran in between is in them)

extern crate alloc;

mod ahead;
#[cfg(feature = "h264")]
mod avc;
mod bar;
mod budget;
mod desk;
mod edl;
mod export;
mod face;
mod input;
mod lock;
mod media;
mod playback;
mod poster;
mod reader;
mod selftest;
mod sys;
mod ui;
mod volume;

use alloc::boxed::Box;
use alloc::collections::VecDeque;
use alloc::string::String;
use alloc::vec::Vec;
use budget::words;
use ahead::{Pics, Pictures};
use demux_core::Demuxer;
use media::{Sound, VDec};
use reader::{Found, Src};
use face::keys::Took;
use ui::Surf;
use sys::{exit, now_ms, sleep_ms, sys, write};
use una_abi::{
    input_ev_payload, input_ev_type, input_ev_xy, win_info_surface_va, AUDIO_POS_PLAYED, AUDIO_POS_UNDERRUNS, AUDIO_WRITE_MAX, BUS_FRAME_MAX, BUS_HDR_LEN, BUS_KIND_REPLY,
    BUS_MAGIC, BUS_VERB_NOTICE, CURSOR_ARROW, CURSOR_HAND, EAGAIN, INPUT_EV_ACTION, INPUT_EV_BUTTON, INPUT_EV_CLOSE_REQ, INPUT_EV_KEY_DOWN, INPUT_EV_MOUSE_ABS, INPUT_EV_WIN_RESIZE, KEY_DOWN,
    KEY_ESC, KEY_LEFT, KEY_RIGHT, KEY_UP, MRECV_NOWAIT, SYS_AUDIO_CLOSE, SYS_AUDIO_OPEN, SYS_AUDIO_POS, SYS_AUDIO_WRITE, SYS_CURSOR_SHAPE,
    SYS_WIN_CREATE, SYS_WIN_CREATE2, SYS_WIN_PRESENT, SYS_WIN_PRESENT_ROWS, SYS_WIN_RESURFACE, SYS_WIN_SET_TITLE, WIN_F_RESIZABLE,
};

#[global_allocator]
static HEAP: vein_ring3::heap::Heap = vein_ring3::heap::Heap::sbrk_top(vein_ring3::heap::TOP_SHIFT); // MEMROOM (R8): the private copy (top class 32 MiB) moved to vein_ring3::heap (archived under wip/memroom/)

/// The window asked for, logical pixels (times the panel's scale).
const WIN_W: u32 = 960;
const WIN_H: u32 = 540;
/// The window on a kernel without SYS_WIN_CREATE2 (or with no room for the larger surface): the old verb's ceiling.
const SMALL: u32 = 288;
/// INPUT_EV_ACTION's cursor-line-start and cursor-line-end (una-abi's list: Home and End).
const ACTION_LINE_START: u64 = 15;
const ACTION_LINE_END: u64 = 16;
/// The largest file held whole: an EDL's text, and a media file on a kernel that cannot read at an offset (reader.rs; the
/// heap's top size class is 32 MiB).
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
/// The self-test's film (the staged sample, its card twin under a UnaFS root).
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
    /// The RO info page.
    info: *const u32,
    /// The window's row on it (words); `None`: a SYS_WIN_CREATE window, whose surface is at base + 0x5000.
    row: Option<usize>,
    surf: *mut u32,
    stride: usize,
    pub w: usize,
    pub h: usize,
    /// The panel's UI scale x 100.
    pub s100: i32,
    /// The rows between the picture and the bar: an edit's tracks.
    pub band: usize,
    /// What the bar's upper row says of the open file.
    pub label: bar::Info,
    /// The name the title bar was last given.
    titled: String,
    /// The words the window shows when nothing plays: said again after a resize.
    said: Option<(String, Vec<String>)>,
}

impl Win {
    /// The program's one window. A launch during the desktop's own start may meet a busy compositor: retry for 5 s.
    fn open() -> Win {
        let info = (landmark_base() + 0x4000) as *const u32;
        let mut tries = 0;
        let id = loop {
            let id = sys(SYS_WIN_CREATE2, WIN_W as u64, WIN_H as u64, WIN_F_RESIZABLE, 0);
            if id >= 0 {
                break id;
            }
            // no such verb, or no room for that surface: the small window
            if id == una_abi::ENOSYS || id == una_abi::ENOMEM || tries >= 50 {
                let small = sys(SYS_WIN_CREATE, SMALL as u64, SMALL as u64, 0, 0);
                if small >= 0 {
                    let surf = (landmark_base() + 0x5000) as *mut u32;
                    return Win { id: small, info, row: None, surf, stride: SMALL as usize, w: SMALL as usize, h: SMALL as usize, s100: 100, band: 0, label: bar::Info::default(), titled: String::new(), said: None };
                }
                if tries >= 50 {
                    Line::new(b":: STRIA: SYS_WIN_CREATE refused code=").dec(small).put(b" ::").wire();
                    exit(1);
                }
            }
            sleep_ms(100);
            tries += 1;
        };
        let word = |off: usize| unsafe { info.add(off / 4).read_volatile() };
        let row = (0..126).map(|r| (una_abi::WIN_INFO_ROW0 + r * una_abi::WIN_INFO_ROW_BYTES) / 4).find(|&r| word(r * 4) != 0 && word(r * 4 + 4) as i64 == id);
        let mut win = Win { id, info, row, surf: core::ptr::null_mut(), stride: 0, w: 0, h: 0, s100: 100, band: 0, label: bar::Info::default(), titled: String::new(), said: None };
        if row.is_none() || word(una_abi::WIN_INFO_MAGIC_OFF) != una_abi::WIN_INFO_MAGIC || !win.read_row() {
            Line::new(b":: STRIA: no info row for the window ::").wire();
            exit(1);
        }
        // the scale is on the page only once a window is open: a scaled panel gets its size by the first resurface
        win.s100 = (word(una_abi::WIN_INFO_SCALE_X100) as i32).clamp(100, 400);
        if win.s100 != 100 {
            win.resize(WIN_W * win.s100 as u32 / 100, WIN_H * win.s100 as u32 / 100);
        }
        win
    }

    /// The surface as the window's row names it now. `false`: the row names none.
    fn read_row(&mut self) -> bool {
        let Some(row) = self.row else { return true };
        let w = |k: usize| unsafe { self.info.add(row + k).read_volatile() };
        let (ww, hh, stride) = (w(2) as usize, w(3) as usize, w(4) as usize / 4);
        match win_info_surface_va(self.info as u64, w(7)) {
            Some(va) if w(7) != 0 && ww > 0 && hh > 0 && stride >= ww => {
                (self.surf, self.w, self.h, self.stride) = (va as *mut u32, ww, hh, stride);
                true
            }
            _ => false,
        }
    }

    /// A new surface of `w x h` (held to the largest the panel's page allows), zeroed; the old one shows until the next
    /// present. `false`: the window keeps the one it has.
    fn resize(&mut self, w: u32, h: u32) -> bool {
        if self.row.is_none() {
            return false;
        }
        let edge = |off: usize| unsafe { self.info.add(off / 4).read_volatile() }.max(1);
        let (w, h) = (w.clamp(1, edge(una_abi::WIN_INFO_EDGE_W)), h.clamp(1, edge(una_abi::WIN_INFO_EDGE_H)));
        if (w as usize, h as usize) == (self.w, self.h) {
            return false;
        }
        let r = sys(SYS_WIN_RESURFACE, self.id as u64, w as u64, h as u64, 0);
        if r < 0 {
            Line::new(b":: STRIA: resurface refused code=").dec(r).put(b" ::").wire();
            return false;
        }
        self.read_row()
    }

    /// The whole window's pixels.
    pub fn surf(&mut self) -> Surf<'_> {
        // SAFETY: the row names `h` rows of `stride` mapped pixels at `surf`, this program's own window; one thread, and
        // the borrow of `self` keeps a resurface out while they are lent.
        let px = unsafe { core::slice::from_raw_parts_mut(self.surf, self.stride * self.h) };
        Surf { px, stride: self.stride, w: self.w as i32, h: self.h as i32, s100: self.s100 }
    }
    /// The bar's place in the window.
    pub fn geo(&self) -> bar::Geo {
        bar::Geo::new(self.w as i32, self.h as i32, self.s100)
    }
    /// The picture's rows: what the bar and the band leave.
    pub fn pic_h(&self) -> usize {
        (self.geo().y0.max(0) as usize).saturating_sub(self.band)
    }
    /// The picture's rect.
    pub fn dst(&mut self) -> media::Dst<'_> {
        let h = self.pic_h();
        let s = self.surf();
        media::Dst { px: s.px, stride: s.stride, w: s.w as usize, h }
    }

    /// The picture's rect black.
    pub fn black(&mut self) {
        let h = self.pic_h();
        let mut fb = self.surf();
        let w = fb.w;
        ui::fill(&mut fb, 0, 0, w, h as i32, 0);
        self.present_rows(0, h);
    }

    /// Composite the whole window.
    pub fn present(&mut self) {
        self.title();
        sys(SYS_WIN_PRESENT, self.id as u64, 0, 0, 0);
    }
    /// Composite rows `y0..y1` when the window is visible (`SYS_WIN_PRESENT_ROWS`; on `-ENOSYS` the whole box).
    pub fn present_rows(&mut self, y0: usize, y1: usize) {
        self.title();
        let (y0, y1) = (y0.min(self.h), y1.min(self.h));
        if y0 < y1 && self.visible() && sys(SYS_WIN_PRESENT_ROWS, self.id as u64, y0 as u64, y1 as u64, 0) == una_abi::ENOSYS {
            sys(SYS_WIN_PRESENT, self.id as u64, 0, 0, 0);
        }
    }
    /// STRIATITLE: the title bar says what the bar's upper row names (the kernel writes the program's name before it).
    fn title(&mut self) {
        if self.titled != self.label.name {
            self.titled = self.label.name.clone();
            let s = self.titled.as_bytes();
            sys(SYS_WIN_SET_TITLE, self.id as u64, s.as_ptr() as u64, s.len() as u64, 0);
        }
    }
    /// The bar, painted and its own rows composited: a picture decoded and waiting above it is not shown early.
    fn bar(&mut self, pos: &bar::Pos, t: &Transport) {
        let info = core::mem::take(&mut self.label);
        bar::paint(&mut self.surf(), pos, &info, t.vol, t.muted);
        self.label = info;
        self.present_rows(self.geo().y0.max(0) as usize, self.h);
    }
    /// The bar's upper row while `path` is opened (the kernel Player's word).
    fn opening(&mut self, path: &str) {
        self.label = bar::Info { name: String::from(face::name(path)), facts: String::new() };
        let info = self.label.clone();
        bar::info(&mut self.surf(), &info, "opening...");
        self.present_rows(self.geo().y0.max(0) as usize, self.h);
    }
    /// VUGMIN: bit 1 of the info page's flags = every window hidden (a good citizen stops presenting).
    pub fn visible(&self) -> bool {
        (unsafe { self.info.add(0x20 / 4).read_volatile() } & 2) == 0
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
    Edl(Box<face::Edit>),
}

impl Cur {
    fn play(&mut self) -> &mut dyn Play {
        match self {
            Cur::Film(s) => s,
            Cur::Edl(e) => &mut **e,
        }
    }
    fn pos(&self) -> bar::Pos {
        match self {
            Cur::Film(s) => Play::pos(s),
            Cur::Edl(e) => e.pos(),
        }
    }
    fn edit(&mut self) -> Option<&mut face::Edit> {
        match self {
            Cur::Edl(e) => Some(e),
            Cur::Film(_) => None,
        }
    }
    fn stop(&mut self) {
        match self {
            Cur::Film(s) => s.audio_stop(),
            Cur::Edl(e) => e.p.audio_stop(),
        }
    }
}

impl Play for Session {
    fn pos(&self) -> bar::Pos {
        bar::Pos { media_ms: self.media_ms, dur_ms: self.dur_ms, playing: self.playing, ended: self.ended, stopped: false }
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
    pics: Option<Pictures>,
    pub frame_ms: u64,
    pub dur_ms: u64,
    pub v_codec: &'static str,
    pub a_codec: &'static str,
    pub size: (u32, u32),
    /// A seek while paused: the first picture from there is shown at once, whatever the clock says.
    still: bool,
    skip_until: u64,
    // the sound
    sound: Option<Sound>,
    share: Option<Demuxer>,
    /// The file read at an offset: its first fault fails the end line (`read-fault`), whichever half met it.
    file: Option<alloc::sync::Arc<reader::FileAt>>,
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
    // the floor: the film time of the last picture shown, the longest gap, the underruns of the streams already closed, and
    // what putting pictures on the glass and the sound took (wall ms); the rest is `ahead::Counts`
    last_shown: Option<u64>,
    gap_max: u64,
    under: i64,
    /// The live stream's underruns at the last answer: the mixer drops a stream once it has played out, and then has none.
    live_under: i64,
    show_ms: u64,
    snd_ms: u64,
    by_audio: u64,
    /// STRIASLOWWORDS: when the pictures last started or were sought, whether one came too late since, the
    /// pictures shown and dropped when that start or seek had settled, when the window said so.
    since: u64,
    behind: bool,
    base: (u64, u64),
    slow_at: Option<u64>,
    /// SR10636, SR10603: what the bar says beside the name while it is so: of the pictures (the decoder's own, which comes and goes), of
    /// the damage the demuxers passed over, and of each half that stopped; which of the first were said over the picture, each once a
    /// film; the sentence over the picture, and since when.
    damage: Option<demux_core::Damage>,
    told: [Option<&'static str>; 4],
    parts: Vec<&'static str>,
    telling: Option<(u64, &'static str)>,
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
    /// `size`: the window's picture rect.
    pub fn open(path: &str, size: (usize, usize)) -> Result<Session, Refusal> {
        let room = budget::room(); // before the read: the file is one of the parts admitted
        let unread = |e: i64| {
            if e == una_abi::E2BIG {
                refuse(alloc::format!("over-file-cap cap_kib={}", FILE_CAP / 1024), String::from(words::OPEN_LONG))
            } else {
                refuse(alloc::format!("read code={}", e), String::from(words::OPEN_READ))
            }
        };
        let found = Found::new(path).map_err(unread)?;
        if found.empty() {
            return Err(refuse(String::from("empty-file"), String::from(words::OPEN_EMPTY)));
        }
        let held = found.cost().saturating_add(budget::CURSOR); // the sound's cursor and the picture's
        let mut s = Session {
            path: String::from(path),
            pics: None,
            frame_ms: 33,
            dur_ms: 0,
            v_codec: "none",
            a_codec: "none",
            size: (0, 0),
            still: false,
            skip_until: 0,
            sound: None,
            share: None,
            file: None,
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
            gap_max: 0,
            under: 0,
            live_under: 0,
            show_ms: 0,
            snd_ms: 0,
            by_audio: 0,
            since: now_ms(),
            behind: false,
            base: (0, 0),
            slow_at: None,
            damage: None,
            told: [None; 4],
            parts: Vec::new(),
            telling: None,
            note: None,
            need: held.saturating_add(budget::SIDE),
            room,
        };
        // STRIAHOME review condition 3: THE one budget rule for EVERY open — a bare sound file and an audio-only
        // container are admitted at their cursors and SIDE too, before any decoder exists
        if let Err((need, room)) = budget::admit(s.need, room) {
            return Err(refuse(
                alloc::format!("over-room need_kib={} room_kib={}", need / 1024, room / 1024),
                String::from(words::OPEN_ROOM),
            ));
        }
        let src: Src = found.open().map_err(unread)?;
        s.file = src.file.clone();
        let head = src.head(16).map_err(|e| refuse(alloc::format!("read ({})", e), String::from(words::OPEN_READ)))?;
        if demux_core::probe(&head).is_none() {
            // A bare sound file: audio_core sniffs it (WAV, AIFF, FLAC, Ogg, MP3, ADTS).
            let dec = src.sound().map_err(|e| {
                let w = audio_core::container::why(&e);
                match src.file.as_ref().map_or(0, |f| f.fault()) {
                    0 => refuse(alloc::format!("not-media ({:?})", e), String::from(reader::say_bare(None, w))),
                    code => refuse(alloc::format!("read-fault code={}", code), String::from(words::OPEN_READ)),
                }
            })?;
            let snd = Sound::new(dec).map_err(|e| refuse(alloc::format!("sound ({})", e), String::from(reader::say_bare(src.file.as_deref(), demux_core::Why::Kind))))?;
            s.a_codec = snd.codec;
            s.dur_ms = poster::sound_ms(path, &src, &snd);
            s.sound = Some(snd);
            return Ok(s);
        }
        let cannot = |e: demux_core::Error| refuse(alloc::format!("demux ({})", e), String::from(reader::say(src.file.as_deref(), &e)));
        let mut d = src.demux(room, false).map_err(cannot)?;
        s.damage = d.damage();
        // three demuxers are held over this open (the picture's, `share`, the sound's own) and one sound
        let held = held.saturating_add(reader::table_cost(&d, 3, 1));
        s.need = held.saturating_add(budget::SIDE);
        if let Err((need, room)) = budget::admit(s.need, room) {
            return Err(refuse(
                alloc::format!("over-room need_kib={} room_kib={}", need / 1024, room / 1024),
                String::from(words::OPEN_ROOM),
            ));
        }
        media::open_colour(&mut d).map_err(cannot)?;
        s.dur_ms = d.duration_ns() / 1_000_000;
        let mut video = None;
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
                    String::from(words::OPEN_LARGE),
                ));
            }
            let dec = media::state(&v.codec, v.width, v.height);
            let need = dec.and_then(|n| budget::add(held, n)).and_then(|n| budget::add(n, budget::SIDE)).unwrap_or(usize::MAX);
            s.need = need;
            if let Err((need, room)) = budget::admit(need, room) {
                return Err(refuse(
                    alloc::format!("frame-over-heap size={}x{} need_kib={} room_kib={}", v.width, v.height, need / 1024, room / 1024),
                    String::from(words::OPEN_ROOM),
                ));
            }
            // no decoder fits: the colour bars in its place, the sound playing (the kernel Player's SWAPBACKVPLAY B956)
            let dec = VDec::open(&v).unwrap_or_else(|(dec, why)| {
                let _ = why; // on the wire (`swap stand-in`)
                s.note = Some(String::from(words::FILM_NONE));
                dec
            });
            let first = d.track_index(v.id).map_or(Ok(None), |i| d.first_pts(i));
            let vpts0 = first.map_err(cannot)?.unwrap_or(0);
            if v.sample_count > 0 && v.duration_ns > 0 {
                s.frame_ms = (v.duration_ns / v.sample_count / 1_000_000).clamp(1, 1000);
            } else if let rate @ 1.. = poster::rate(&mut d, &v) {
                s.frame_ms = (100_000 / rate).clamp(1, 1000); // a Matroska held by Cluster counts no samples
            }
            video = Some((dec, v, vpts0));
        }
        // why the sound track does not play: the wire's reason, and the words
        let mut mute: Option<(String, &'static str)> = None;
        if let Some(a) = d.audio_track().cloned() {
            s.a_codec = media::tok(&a.codec);
            if audio_core::container::plays(d.format(), &a.codec) {
                match audio_core::container::open_demuxed(d.share()).map(audio_core::Decoder::from_source) {
                    Ok(dec) => match Sound::new(dec) {
                        Ok(snd) => {
                            s.sound = Some(snd.beside(&d, video.as_ref().map(|(_, v, first)| v.to_ns(*first))));
                            s.share = Some(d.share());
                        }
                        Err(e) => mute = Some((e, words::FILM_MUTE)),
                    },
                    Err(e) => mute = Some((alloc::format!("{:?}", e), reader::say_sound(&e))),
                }
            } else {
                mute = Some((alloc::format!("no decoder for {} in {:?}", s.a_codec, d.format()), words::FILM_MUTE));
            }
        }
        if video.is_none() && s.sound.is_none() {
            let (why, say) = mute.unwrap_or_else(|| (String::from("no-tracks"), words::OPEN_NOTHING));
            return Err(refuse(alloc::format!("nothing-to-play ({})", why), String::from(reader::say_alone(src.file.as_deref(), say))));
        }
        if let Some((why, say)) = mute {
            Line::new(b":: STRIA: sound refused why=").put(ui::fit(&why, 120).as_bytes()).put(b" ::").wire();
            // beside what is missing of the picture, not in its place
            let too = s.note.take().map_or(String::new(), |n| n + " ");
            s.note = Some(too + say);
        }
        if let Some((dec, v, vpts0)) = video {
            let pics = Pictures::new(Pics::new(d, dec, v, vpts0, s.frame_ms), size, s.room.saturating_sub(s.need));
            s.pics = Some(pics.ok_or_else(|| refuse(String::from("no-thread"), String::from(words::FILM_THREAD)))?);
        }
        Ok(s)
    }

    /// Its codecs, size, sound and length, for the bar (the kernel Player's info line); then what is missing of it.
    fn facts(&self) -> String {
        let mut parts: Vec<String> = Vec::new();
        if self.size != (0, 0) {
            parts.push(alloc::format!("{} {}x{}", self.v_codec.to_ascii_uppercase(), self.size.0, self.size.1));
        }
        if let Some(snd) = &self.sound {
            parts.push(alloc::format!("{} {}", snd.codec.to_ascii_uppercase(), snd.words()));
        }
        if self.dur_ms > 0 {
            parts.push(ui::clock_text(self.dur_ms));
        }
        parts.extend(self.note.clone());
        parts.extend(self.told.iter().flatten().map(|w| String::from(*w)));
        parts.join("   ")
    }

    fn has_video(&self) -> bool {
        self.pics.is_some()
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

    /// The picture due, put into the window's picture rect. `true`: the caller presents it.
    fn show_due(&mut self, win: &mut Win) -> bool {
        let Some((t, passed)) = self.pics.as_mut().and_then(|p| p.take(self.media_ms, self.still, win.dst())) else { return false };
        self.still = false;
        self.dropped += passed;
        self.gap_max = self.gap_max.max(t.saturating_sub(self.last_shown.unwrap_or(self.skip_until)));
        self.last_shown = Some(t);
        let late = self.media_ms.saturating_sub(t);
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

    /// What decoding has come to (zeros for a sound).
    fn counts(&self) -> ahead::Counts {
        self.pics.as_ref().map(|p| p.counts()).unwrap_or_default()
    }

    /// The pictures passed over: by the decoder, and those that waited too long.
    fn passed(&self) -> u64 {
        self.dropped + self.counts().dropped
    }

    /// STRIASLOWWORDS: the pictures miss the ratio or the lateness. Damaged pictures are not the computer's slowness, so
    /// they are not counted here; nor are the pictures passed while catching up with a start or a seek. Asked every pass.
    fn too_slow(&mut self) -> bool {
        if now_ms().saturating_sub(self.since) <= SLOW_SETTLE_MS {
            self.base = (self.shown, self.passed());
            return self.behind;
        }
        let shown = self.shown - self.base.0;
        let n = shown + self.passed() - self.base.1;
        self.behind || (n >= if self.ended { 1 } else { SLOW_MIN } && shown * FLOOR_RATIO < n)
    }

    /// What is so of damage passed over, and of why the pictures or the sound stopped: whether that changed since the last ask, and what
    /// of it is new. A seek that plays on takes a stop back. What the decoder has to say comes and goes: new once a film for each reason.
    fn news(&mut self) -> Option<[Option<&'static str>; 4]> {
        let hurt = self.damage.as_ref().filter(|d| d.any()).map(|d| if d.much() { words::FILM_SKIPPED_MUCH } else { words::FILM_SKIPPED });
        let n = self.counts();
        let now = [n.say, hurt, n.said, self.sound.as_ref().and_then(|s| s.said)];
        if now == self.told {
            return None;
        }
        let was = core::mem::replace(&mut self.told, now);
        self.untell([was[2], was[3]].map(|w| w.filter(|_| !now.contains(&w))));
        let mut new = now;
        new.iter_mut().zip(was).filter(|(n, w)| **n == *w).for_each(|(n, _)| *n = None);
        if was[0] != now[0] {
            Line::new(b":: STRIA: note ").put(now[0].unwrap_or("none").as_bytes()).put(b" ::").wire();
        }
        match new[0] {
            Some(w) if self.parts.contains(&w) => new[0] = None,
            Some(w) => self.parts.push(w),
            None => {}
        }
        Some(new)
    }

    /// These sentences, of a stop or an end, are not so any more: they leave the picture before their 6 s.
    fn untell(&mut self, gone: [Option<&'static str>; 2]) {
        self.telling = self.telling.filter(|t| !gone.contains(&Some(t.1)));
    }

    /// Both halves done: the pictures shown or passed, the sound played out (or gone).
    fn done(&self, now: u64) -> bool {
        let v_done = self.pics.as_ref().is_none_or(|p| p.done());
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
        let n = self.counts();
        let fault = n.cut || self.file.as_ref().is_some_and(|f| f.fault() != 0);
        let under = self.under + under;
        let dropped = self.passed();
        let all = self.shown + dropped + n.lost;
        // the pictures decoded, or refused, after the last one shown are a gap too
        let gap = self.last_shown.map_or(self.gap_max, |t| self.gap_max.max(n.seen_ms.saturating_sub(t)));
        let (verdict, reason) = if fault {
            ("FAIL", Some("read-fault"))
        } else if self.has_video() && self.shown == 0 {
            ("FAIL", Some("no-frame"))
        } else if !self.has_video() && self.audio_frames == 0 {
            ("FAIL", Some("no-sound"))
        } else if n.errs > 0 && selftest::ARMED.load(core::sync::atomic::Ordering::Relaxed) {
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
        l.put(b" dropped=").dec(dropped as i64).put(b" errs=").dec(n.errs as i64);
        if n.lead_in > 0 {
            l.put(b" lead_in=").dec(n.lead_in as i64); // SR11083: the film begins inside a refresh; no loss
        }
        l.put(b" clock=").put(if self.by_audio > 0 && self.by_audio * 2 >= self.shown { b"audio" as &[u8] } else { b"wall" });
        let one = n.decoded.max(1);
        l.put(b" film_pic_ms=").dec(((n.read_ms + n.dec_ms + n.draw_ms + self.show_ms) / one) as i64).put(b"/").dec(self.frame_ms as i64);
        l.put(b" film_snd_ms=").dec((self.snd_ms / one) as i64);
        // the picture's four parts, microseconds each (a picture passed over is read and decoded, not drawn or shown)
        for (word, ms, of) in [(b" film_read_us=" as &[u8], n.read_ms, one), (b" film_dec_us=", n.dec_ms, one), (b" film_draw_us=", n.draw_ms, self.shown.max(1)), (b" film_show_us=", self.show_ms, self.shown.max(1))] {
            l.put(word).dec((ms * 1000 / of) as i64);
        }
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
        if let Some(p) = self.pics.as_mut() {
            p.seek(ms); // the worker says it on the wire
            self.skip_until = ms;
            self.still = !self.playing;
            self.last_shown = None;
        }
        self.untell([self.told[2], self.told[3]]);
        self.media_ms = ms;
        self.since = now_ms();
        self.ended = false;
        if self.playing {
            self.audio_restart(ms);
        } else {
            self.audio_stop();
        }
    }

    /// The window has a new surface, black: the pictures already waiting went with the old one. While the film plays the next
    /// picture fills it; a still one is decoded again.
    fn resized(&mut self, size: (usize, usize)) {
        let gone = self.pics.as_mut().map_or(0, |p| p.resized(size));
        if self.playing {
            self.dropped += gone;
        } else if self.has_video() {
            let ended = self.ended;
            self.seek(self.media_ms);
            self.ended = ended;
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
    win.band = 0;
    win.label = bar::Info::default();
    let mut fb = win.surf();
    let (w, h, x) = (fb.w, fb.h, fb.px(12));
    ui::fill(&mut fb, 0, 0, w, h, BG);
    let y = fb.px(16);
    ui::text(&mut fb, x, y, title, INK);
    let cols = ((w - 2 * x) / ui::text_w(&fb, 1)).max(4) as usize;
    let mut y = fb.px(40);
    for s in lines {
        for l in ui::wrap(s, cols) {
            ui::text(&mut fb, x, y, &l, DIM);
            y += fb.px(12);
        }
        y += fb.px(12);
    }
    win.said = Some((String::from(title), lines.iter().map(|l| String::from(*l)).collect()));
    win.present();
}

/// One sentence over the foot of the picture, broken between words; the next picture drawn takes it away.
fn caption(win: &mut Win, words: &str) {
    let foot = win.pic_h() as i32;
    let mut fb = win.surf();
    let x = fb.px(12);
    let lines = ui::wrap(words, ((fb.w - 2 * x) / ui::text_w(&fb, 1)).max(4) as usize);
    let h = fb.px(12 * lines.len() as i32 + 12);
    let w = fb.w;
    ui::fill(&mut fb, 0, foot - h, w, h, BG);
    for (i, l) in lines.iter().enumerate() {
        let y = foot - h + fb.px(8 + 12 * i as i32);
        ui::text(&mut fb, x, y, l, INK);
    }
}

/// The picture rect when the file has no pictures: what is playing.
fn paint_sound_only(win: &mut Win, s: &Session) {
    let h = win.pic_h();
    let mut fb = win.surf();
    let (w, x) = (fb.w, fb.px(12));
    ui::fill(&mut fb, 0, 0, w, h as i32, BG);
    let cols = ((w - 2 * x) / ui::text_w(&fb, 1)).max(4) as usize;
    let name = s.path.rsplit('/').next().unwrap_or(&s.path);
    let mut rows = alloc::vec![(16, String::from("Stria"), INK), (40, String::from(name), INK), (56, alloc::format!("audio: {}", s.a_codec), DIM)];
    if let Some(snd) = &s.sound {
        rows.push((72, snd.words(), DIM)); // the kernel Player's info line
    }
    if let Some(n) = &s.note {
        rows.push((88, n.clone(), DIM));
    }
    for (y, t, c) in rows {
        let y = fb.px(y);
        ui::text(&mut fb, x, y, &ui::fit(&t, cols), c);
    }
    win.present_rows(0, h);
}

/// The Player opens `path` as an edit when its name ends `.edl`, any case (vplay's `is_edl` rule).
pub fn is_edl(path: &str) -> bool {
    let n = path.len();
    n > 4 && path.is_char_boundary(n - 4) && path[n - 4..].eq_ignore_ascii_case(".edl")
}

/// STRIAHOME C4: open the edit at `path` (`room`: the room rule's override) and say so on the wire, or say the refusal
/// on the wire and the window.
pub fn open_edl(win: &mut Win, path: &str, room: Option<usize>, given: Option<reader::Given>) -> Result<edl::play::Player, Refusal> {
    match edl::play::Player::open(path, room, given, (win.w as u32, win.pic_h() as u32)) {
        Ok(p) => {
            p.open_line();
            let (w, h) = p.prog();
            win.label = bar::Info { name: alloc::format!("NLE - {}", face::stem(path)), facts: alloc::format!("{}x{}   {}", w, h, ui::clock_text(Play::pos(&p).dur_ms)) };
            clear(win);
            Ok(p)
        }
        Err(r) => {
            // a room override is the self-test's room leg only (selftest.rs), whose refusal is the leg's subject: it is said
            // `REFUSED`, so the lane's fault scan (arroyo `scan_serial_faults`, `-> FAIL`) does not read the asked-for
            // refusal as a fault; the leg's own verdict is in the end line (`edl_room=`)
            let verdict: &[u8] = if room.is_some() { b" -> REFUSED reason=" } else { b" -> FAIL reason=" };
            Line::new(b":: STRIA: open path=").put(path.as_bytes()).put(verdict).put(r.reason.as_bytes()).put(b" ::").wire();
            say(win, "Stria", &[path, &r.say]);
            Err(r)
        }
    }
}

/// An opened file's window: black, no words.
fn clear(win: &mut Win) {
    win.said = None;
    let mut fb = win.surf();
    let (w, h) = (fb.w, fb.h);
    ui::fill(&mut fb, 0, 0, w, h, 0);
    win.present();
}

/// Open `path` and say so on the wire (and on the window when it cannot).
fn open(win: &mut Win, path: &str) -> Option<Cur> {
    win.band = 0;
    win.opening(path);
    if is_edl(path) {
        return open_edl(win, path, None, None).ok().map(|p| Cur::Edl(Box::new(face::Edit::new(p))));
    }
    open_film(win, path).map(Cur::Film)
}

/// A film (`Session`).
fn open_film(win: &mut Win, path: &str) -> Option<Session> {
    match Session::open(path, (win.w, win.pic_h())) {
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
            win.label = bar::Info { name: String::from(face::name(path)), facts: s.facts() };
            clear(win);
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
            say(win, "Stria", &[path, &r.say]);
            None
        }
    }
}

/// The file named on the command line.
fn first_path() -> Option<String> {
    una_abi::args()?.get(1).and_then(|b| core::str::from_utf8(b).ok()).map(String::from)
}

/// `stria export <edl> [<folder>] [<words>]`: the edit, and the export's line.
fn export_args() -> Option<(String, String)> {
    let a = una_abi::args()?;
    let word = |i: usize| a.get(i).and_then(|b| core::str::from_utf8(b).ok());
    if word(1) != Some("export") {
        return None;
    }
    let (path, mut line, mut i) = (word(2)?, String::from("export"), 3);
    while let Some(w) = word(i) {
        line.push(' ');
        line.push_str(w);
        i += 1;
    }
    Some((String::from(path), line))
}

/// The mailbox: a Quarry open is a BUS_VERB_NOTICE frame whose body is the file's path; a second launch of the program
/// while it runs brings its argument as a BUS_VERB_OPEN_ARG frame. Either names the file to play next.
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
            una_abi::BUS_VERB_OPEN_ARG => {
                if let Some(p) = una_abi::open_arg_body(&rx[..n as usize]).and_then(|b| core::str::from_utf8(b).ok()) {
                    if p.starts_with('/') {
                        return Some(String::from(p));
                    }
                }
            }
            una_abi::BUS_VERB_PREF_CHANGED => volume::CHANGED.store(true, core::sync::atomic::Ordering::Release), // the system's volume
            _ => {} // a reply no ask waits for
        }
    }
}

#[no_mangle]
#[link_section = ".text.entry"]
pub extern "C" fn _start() -> ! {
    budget::init(); // STRIAHOME C3: the break before any allocation (budget.rs)
    selftest::T0.store(now_ms(), core::sync::atomic::Ordering::Relaxed); // STRIAHOME R4.1: the self-test's clock origin
    let _ = &APP_NOTE;
    if poster::ran() {
        exit(0);
    }
    let mut win = Win::open();
    // STRIAHOME C5 (R3.3): the self-test's trigger, read before the first open
    let armed = selftest::trigger();
    if let Some((path, line)) = export_args() {
        // `stria export <edl> …`: the export, then out
        let end = open_edl(&mut win, &path, None, None).ok().map(|p| export::run(&mut face::Edit::new(p), &mut win, &line));
        exit(match end.filter(|e| e.ok) {
            None => 1,
            Some(e) if !e.whole => 2,
            Some(_) => 0,
        });
    }
    let mut menu = playback::Menu::default();
    let mut later: VecDeque<u64> = VecDeque::new(); // events an export met and left
    let mut cur: Option<Cur> = match first_path() {
        Some(p) => open(&mut win, &p),
        None => {
            say(&mut win, "Stria", &["Open a video or a sound:", "stria <path>, or double-click it in Quarry."]);
            None
        }
    };
    let mut volume = volume::Volume::open();
    let (vol, muted) = volume.now();
    let mut t = Transport { vol, muted, system: volume.system, ptr: None, buttons: 0, sec: u64::MAX, slide: Slide::None };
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
        sys::leave_if_ended(); // the worker's panic
        let now = now_ms();
        let mut dirty = false;
        let mut size = None; // the last size asked for this pass: a drag's steps cost one surface
        // Input: the keys and the pointer drive the transport; Esc and the window's close quit.
        let mut k = 0;
        while k < 32 {
            let ev = match later.pop_front() {
                Some(ev) => ev as i64,
                None => input::next(),
            };
            if ev < 0 {
                break;
            }
            k += 1;
            let ev = ev as u64;
            let p = input_ev_payload(ev);
            match input_ev_type(ev) {
                INPUT_EV_CLOSE_REQ => exit(0),
                INPUT_EV_WIN_RESIZE => size = Some(((p >> 16) as u32 & 0xFFFF, p as u32 & 0xFFFF)),
                // an edit takes the face's keys (Space, Left and Right are the transport's), a film the transport's
                INPUT_EV_KEY_DOWN => match cur.as_mut() {
                    Some(Cur::Edl(e)) => match e.key(p as u8) {
                        Took::Quit => exit(0),
                        Took::Transport => dirty |= t.key(&mut **e, p as u8),
                        Took::Face => dirty = true,
                    },
                    _ if p as u8 == KEY_ESC => exit(0),
                    Some(c) => dirty |= t.key(c.play(), p as u8),
                    None => {}
                },
                // the menu's rows, and the media keys (playback.rs): an open text line is left as it is
                una_abi::INPUT_EV_MENU_PICK => {
                    if let (Some(c), Some(pick)) = (cur.as_mut(), playback::picked(p as u32)) {
                        match (c, pick) {
                            (c, playback::Pick::Playing(on)) => {
                                c.play().set_playing(on);
                                t.said(c.play(), b"menu", if on { b"play" } else { b"pause" });
                            }
                            (Cur::Edl(e), playback::Pick::Edge(end)) => e.word(if end { "end" } else { "home" }, false),
                            (c, playback::Pick::Edge(end)) => {
                                let to = if end { c.pos().dur_ms } else { 0 };
                                c.play().seek(to);
                                t.said(c.play(), b"menu", b"seek");
                            }
                        }
                        dirty = true;
                    }
                }
                // Home and End
                INPUT_EV_ACTION if p == ACTION_LINE_START || p == ACTION_LINE_END => match cur.as_mut() {
                    Some(Cur::Edl(e)) => {
                        e.home_end(p == ACTION_LINE_END);
                        dirty = true;
                    }
                    Some(c) => {
                        let to = if p == ACTION_LINE_END { c.pos().dur_ms } else { 0 };
                        c.play().seek(to);
                        t.said(c.play(), b"key", b"seek");
                        dirty = true;
                    }
                    None => {}
                },
                INPUT_EV_MOUSE_ABS => {
                    // AETHERPTR (B543): the system pointer in this window's px; CURSORSHAPE (B550): the hand over a
                    // control, asked of the compositor on every pointer event (the kernel compares, no ring-3 cache).
                    let (x, y) = input_ev_xy(p);
                    t.ptr = Some((x, y));
                    let over = cur.as_ref().is_some_and(|c| {
                        let film = matches!(c, Cur::Film(s) if s.has_video()) && (y as usize) < win.pic_h();
                        film || bar::over_control(&win.geo(), x, y, &c.pos())
                    });
                    let _ = sys(SYS_CURSOR_SHAPE, if over { CURSOR_HAND } else { CURSOR_ARROW }, 0, 0, 0);
                    match cur.as_mut() {
                        Some(Cur::Edl(e)) if e.f.held => e.drag(&win, x, y),
                        Some(c) => dirty |= t.moved(c.play(), &win.geo(), x),
                        None => {}
                    }
                }
                INPUT_EV_BUTTON => {
                    let (m, was) = (p as u8, t.buttons);
                    t.buttons = m;
                    if m & 1 != 0 && was & 1 == 0 {
                        if let (Some(c), Some((x, y))) = (cur.as_mut(), t.ptr) {
                            let film = matches!(c, Cur::Film(s) if s.has_video());
                            if let Some(e) = c.edit().filter(|e| e.on_band(&win, y)) {
                                e.press(&win, x, y, una_abi::input_ev_mods(p));
                            } else if film && y >= 0 && (y as usize) < win.pic_h() {
                                dirty |= t.key(c.play(), b' '); // a click on the picture plays / pauses
                            } else {
                                dirty |= t.click(c.play(), &win.geo(), x, y);
                            }
                        }
                    }
                    if m & 1 == 0 && was & 1 != 0 {
                        let (x, y) = t.ptr.unwrap_or((0, 0));
                        match cur.as_mut() {
                            Some(Cur::Edl(e)) if e.f.held => e.release(&win, x, y, una_abi::input_ev_mods(p)),
                            Some(c) => dirty |= t.released(c.play()),
                            None => {}
                        }
                    }
                }
                _ => {}
            }
        }
        if let Some((e, line)) = cur.as_mut().and_then(Cur::edit).and_then(|e| e.f.export.take().map(|l| (e, l))) {
            let end = export::run(e, &mut win, &line);
            if end.quit {
                exit(0);
            }
            later.extend(end.later);
            dirty = true;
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
        if size.is_some_and(|(w, h)| win.resize(w, h)) {
            t.sec = u64::MAX;
            match cur.as_mut() {
                None => {
                    if let Some((title, lines)) = win.said.take() {
                        say(&mut win, &title, &lines.iter().map(|l| l.as_str()).collect::<Vec<_>>());
                    }
                }
                Some(Cur::Film(s)) if s.has_video() => s.resized((win.w, win.pic_h())),
                Some(Cur::Film(s)) => paint_sound_only(&mut win, s),
                Some(Cur::Edl(e)) => {
                    e.f.dirty = true;
                    e.p.resized((win.w as u32, win.pic_h() as u32));
                }
            }
        }
        let level = volume.pass(now, (t.vol, t.muted), t.slide == Slide::Vol);
        if let Some(l) = level {
            (t.vol, t.muted) = l;
        }
        if volume.system != t.system {
            t.system = volume.system; // the bus refused: this program's own gain
            if let Some(c) = cur.as_mut() {
                c.play().set_gain(t.gain());
            }
        }
        dirty |= level.is_some();
        menu.tell(now, cur.as_ref().map(|c| c.pos().playing));
        let s = match cur.as_mut() {
            None => {
                sleep_ms(50);
                continue;
            }
            Some(Cur::Edl(e)) => {
                // STRIAHOME C4: the edit's pass (sound, clock, the picture due, the tracks), then the bar as the film's
                dirty |= e.pass(now, &mut win);
                let p = &mut e.p;
                // an edit that cannot go on says why over its last picture
                let said = p.say.take();
                if let Some(w) = &said {
                    caption(&mut win, w);
                    win.present_rows(0, win.pic_h());
                }
                dirty |= said.is_some();
                let pos = t.pos(p.pos());
                let sec = pos.mark();
                if dirty || sec != t.sec {
                    t.sec = sec;
                    win.bar(&pos, &t);
                }
                sleep_ms(if pos.playing || e.p.busy() { 5 } else { 10 });
                continue;
            }
            Some(Cur::Film(s)) => s,
        };
        s.clock(now);
        let t0 = now_ms();
        s.feed_audio();
        let t1 = now_ms();
        if let Some(p) = &s.pics {
            p.tell(s.media_ms);
        }
        s.snd_ms += t1.saturating_sub(t0);
        let t2 = now_ms();
        let shown = s.show_due(&mut win);
        let mut picture = shown;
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
            picture = true;
            Line::new(b":: STRIA: slow frames=").dec(s.shown as i64).put(b"/").dec((s.shown + s.passed()) as i64).put(b" late_max_ms=").dec(s.late_max as i64).put(b" ::").wire();
        }
        // SR10636, SR10603: what is not whole, in words: over the picture for a while, and beside the name while it is so
        if let Some(new) = if win.visible() && armed.is_none() { s.news() } else { None } {
            for w in new.into_iter().flatten() {
                Line::new(b":: STRIA: said ").put(w.as_bytes()).put(b" ::").wire();
                s.telling = Some((now, w));
            }
            win.label.facts = s.facts();
            dirty = true;
            if s.has_video() {
                picture |= new.iter().any(|w| w.is_some());
            } else {
                paint_sound_only(&mut win, s);
            }
        }
        if let Some((_, w)) = s.telling.filter(|t| picture && now.saturating_sub(t.0) < SLOW_SAY_MS) {
            caption(&mut win, w);
        } else if picture && s.slow_at.is_some_and(|t| now.saturating_sub(t) < SLOW_SAY_MS) {
            caption(&mut win, SLOW_WORDS);
        }
        if picture {
            win.present_rows(0, win.pic_h());
            s.show_ms += now_ms().saturating_sub(t2);
        }
        // The bar: when its clock or its knob moves, and on every transport act.
        let pos = t.pos(Play::pos(s));
        let sec = pos.mark();
        if dirty || sec != t.sec {
            t.sec = sec;
            win.bar(&pos, &t);
        }
        let wait = match s.pics.as_ref().map(|p| (p.next(), p.done())) {
            Some((Some(n), _)) if s.playing => n.saturating_sub(s.media_ms).clamp(1, 10),
            Some((None, false)) if s.playing || s.still => 1, // behind: the time goes to the decoder
            _ => 10,
        };
        sleep_ms(wait);
    }
}

/// What a held button slides on the bar.
#[derive(Clone, Copy, PartialEq)]
enum Slide {
    None,
    /// The track: where the pointer asks to be; the seek is the release's (the kernel Player's `scrub_release`).
    Seek(u64),
    Vol,
}

/// The transport's own state: the volume (0 ..= bar::VOL_MAX), mute, the pointer, the buttons held, the bar's last
/// painted `Pos::mark`.
struct Transport {
    vol: i32,
    muted: bool,
    /// The level is the system's (volume.rs): the mixer's master carries it, and the stream is written at unity.
    system: bool,
    ptr: Option<(i32, i32)>,
    buttons: u8,
    sec: u64,
    slide: Slide,
}

impl Transport {
    /// The sound's gain (Q8): unity while the bar's level is the system's, else the level, 0 when muted. A new gain reaches the blocks decoded from now on (the
    /// stream already holds about a ring of the old one).
    fn gain(&self) -> i32 {
        if self.system { 256 } else if self.muted { 0 } else { self.vol * 256 / bar::VOL_MAX }
    }

    /// The wire line of every transport act: `:: STRIA: transport how=<key|click|menu> act=<a> ms=<clock> vol=<v> muted=<0|1> ::`.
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
    fn click(&mut self, s: &mut dyn Play, g: &bar::Geo, x: i32, y: i32) -> bool {
        match bar::hit(g, x, y, &s.pos()) {
            bar::Hit::Play => {
                let on = !s.pos().playing;
                s.set_playing(on);
                self.said(s, b"click", if on { b"play" } else { b"pause" });
            }
            bar::Hit::Seek(ms) => self.slide = Slide::Seek(ms), // the release seeks
            bar::Hit::Mute => {
                self.muted = !self.muted;
                s.set_gain(self.gain());
                self.said(s, b"click", b"mute");
            }
            bar::Hit::Vol(v) => {
                self.vol = v.clamp(0, bar::VOL_MAX);
                self.muted = false;
                s.set_gain(self.gain());
                self.slide = Slide::Vol;
                self.said(s, b"click", b"vol");
            }
            bar::Hit::Nothing => return false,
        }
        true
    }

    /// The pointer moved to `x` while a slider is held (moved from the kernel's player.rs `scrub_motion` / `vol_motion`).
    /// `true` = repaint.
    fn moved(&mut self, s: &mut dyn Play, g: &bar::Geo, x: i32) -> bool {
        match self.slide {
            Slide::None => false,
            Slide::Seek(was) => {
                let ms = g.seek_at(x, s.pos().dur_ms);
                self.slide = Slide::Seek(ms);
                ms != was
            }
            Slide::Vol => {
                let v = g.vol_at(x);
                let new = v != self.vol || self.muted;
                if new {
                    (self.vol, self.muted) = (v, false);
                    s.set_gain(self.gain());
                }
                new
            }
        }
    }

    /// The left button came up: a held track seeks. `true` = repaint.
    fn released(&mut self, s: &mut dyn Play) -> bool {
        match core::mem::replace(&mut self.slide, Slide::None) {
            Slide::Seek(ms) => {
                s.seek(ms);
                self.said(s, b"click", b"seek");
                true
            }
            _ => false,
        }
    }

    /// What the bar shows: the clock, or the place a held track asks for.
    fn pos(&self, p: bar::Pos) -> bar::Pos {
        match self.slide {
            Slide::Seek(media_ms) => bar::Pos { media_ms, ..p },
            _ => p,
        }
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
    // STRIAHOME review condition 1: under the self-test a panic still ends the line, so the kernel does not wait its whole wall
    if selftest::ARMED.load(core::sync::atomic::Ordering::Relaxed) {
        write(if oom { b":: STRIA: end -> FAIL edl=FAIL edl_reason=oom ::\n" as &[u8] } else { b":: STRIA: end -> FAIL edl=FAIL edl_reason=panic ::\n" });
    }
    exit(status)
}

/// EXECNAME (B322, R82): the launch declaration — it opens a window, so a bare `stria` detaches like
/// `bg`. Kept by the link scripts under a PT_NOTE header; read by `midden_core::app_note_flags`.
#[used]
#[link_section = ".note.unaos.app"]
static APP_NOTE: una_abi::AppNote = una_abi::AppNote::new(una_abi::APP_FLAG_WINDOWED);
