// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! CHARTER: Stria — fulfiller
//!
//! VIDEOPLAYER (rmbp-ledger B434, MACPARITY row 30). CODEX §2: moving pictures are Stria's. R79: the kernel plays
//! a video as Stria's FULFILLER over the shared cores — `demux_core` (MP4 / Matroska / WebM), `vp8_core` and
//! `av1_core` (the pictures), `audio_core` (the sound, `container::open_demuxed`) — never a second decoder and never a store of
//! its own. This file is the job, the queue, the clock and two adapters; the window is PLAYER's (`video/player.rs`).
//!
//! * THE JOB (the DECJOB shape, DECJOBHANG B386): `play-vdec`, its own task on a worker core (never cpu 0 — the
//!   clock core — never the caller's), a [`STACK`]-byte stack whose high-water is on the wire at exit. It reads the
//!   file, demuxes it, decodes every picture in decode order (VP8 and AV1 keep references: no packet is skipped)
//!   keeping each picture's planes (KERNELSCALECONVERT B971: converted where used, [`Px`]), and parks the frames in a queue of [`QUEUE`]. It never presents.
//! * THE CONSUMER (the Player's pass — one per vblank): [`present`] reads the clock, takes the NEWEST queued frame
//!   whose time has come, counts every older one it passed over as a drop, and blits it nearest-scaled and
//!   letterboxed into the window's video rect, converting only the shown rows ([`Frame::rows`]). At most one present per pass.
//! * THE CLOCK: the audio ring's position while the container's sound plays (a/v sync by the audio clock); a
//!   pause-aware wall clock without sound (TEST.MP4 is AV1 alone) or after it ends. Until the ring arms (≤ 1.5 s)
//!   the picture waits at its first frame.
//! * SOUND (VPLAYAUDIO B475): the job keeps a `Demuxer::share` of the file it opened; `play-dec` (hda_play.rs) asks
//!   [`shared_audio`] FIRST (no I/O) and takes `audio_core::container::open_demuxed` over that share — one read, one
//!   parse, the bytes shared — for MP4 (AAC, MP3) and Matroska/WebM (Opus, Vorbis) alike, through audio_core's one
//!   `Decoder` (its seek is the container's table: `table=mp4|matroska`). [`container_audio`] is the same door for a
//!   Matroska file opened with no picture job. No decoder adapter lives here (R79).
//! * SEEK (VPLAYAUDIO B475): [`start_at`] — the job keyframe-seeks (`Demuxer::seek`), decodes up to the target
//!   unseen, and the clock starts there; the Player seeks the sound through the same door (player.rs `vid::seek`).
//! * QUICK LOOK: [`poster`] — the first frame and the facts, decoded on a `vposter` job (never on the 32 KiB render
//!   task); Quick Look's pass re-renders when it lands ([`poster_fresh`]).
//!
//! * THE EDL MODE (NLE6, LEDGER SR207): a `.edl` path plays an edit — timeline_core's editor state and schedule over one
//!   open per reel, each run's keyframe seek and unseen run-up on this job, the cut's frames through this queue and clock
//!   (the section at the tail; NLE6MIX rmbp-ledger B899: a transition mixes a second run through timeline_core's one
//!   `vmix::mix_step`; no sound yet).
//!
//! Wire: `[vplay] job spawn|run|exit …`, `[vplay] colour matrix=<n> range=<limited|full> src=<container|bitstream|default>` (KERNELCOLOUR rmbp-ledger B952, the tail), `[player] video codec=<vp8|av1> size=<w>x<h> fps=<n> …` (player.rs),
//! `:: VIDEOPLAYER: open=ok frames=<n> dropped=<n> fps=<n> av_sync_ms=<n> clock=<audio|wall> -> PASS ::`
//! (`tests videoplayer`, R80: typed). Not here: video seek (SEEKTABLE B433), hardware decode.
//! Design: docs/dev/evidence/rmbp-1005/videoplayer.md.

use alloc::boxed::Box;
use alloc::collections::VecDeque;
use alloc::string::String;
use alloc::vec::Vec;
use core::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};

use crate::fs::pathauth::Actor;
use demux_core::{colour::Colour, Codec, Demuxer};
use timeline_core::face::perform::Plan; // STRIAUNITEDK (SR10259): what a face performs after an answer, the core's

/// `play-vdec`'s stack. The chains are heap-backed (vp8_core's `Decoder` is 1320 B, av1_core's `StreamDecoder`
/// 280 B, host-measured); the decode frames are the cores' own. 256 KiB = AV1's tile/transform frames plus the
/// VFS read chain with margin; `[vplay] job exit … stack high=` re-derives it on metal.
pub const STACK: usize = 256 * 1024;
/// Frames decoded ahead of the clock.
const QUEUE: usize = vplay_queue(option_env!("UNAOS_VPLAY_QUEUE")); // KERNELSCALECOLS (rmbp-ledger B978): the build knob, default 3 (file tail)
/// The largest file the job reads whole (the demuxer takes the bytes).
const FILE_CAP: u64 = 96 << 20;
/// The ring has this long to arm before the picture runs on the wall clock.
const AUDIO_WAIT_MS: u64 = 1_500;
/// A job whose queue nobody drained for this long (and not paused) ends itself.
const ORPHAN_MS: u64 = 30_000;

/// One decoded picture at its coded size (its planes or 0RGB, [`Px`]); `pts_ms` from the track's first packet.
pub struct Frame {
    pub pts_ms: u64,
    pub w: usize,
    pub h: usize,
    pub px: Px,
    /// NLE6 (SR207): a utp1 picture's `(output tick, frame ordinal)` in the EDL mode — the presented frame counter the
    /// witness compares with the schedule (the kernel has no utp1 renderer: the pixels are a flat field).
    pub ord: Option<(i64, u32)>,
}

/// What the container says (and the job measured).
#[derive(Clone)]
pub struct Facts {
    pub codec: &'static str,
    pub w: u32,
    pub h: u32,
    /// Frames per 100 s (`2997` = 29.97 fps).
    pub fps_x100: u32,
    pub dur_ms: u64,
    pub frames: u64,
    /// The sound track's codec token, `none` without one.
    pub audio: &'static str,
    /// The sound can be played here: whatever `audio_core::container::plays` (VPLAYAUDIO B475: the one predicate).
    pub audio_ok: bool,
}

impl Facts {
    pub fn fps(&self) -> u32 {
        (self.fps_x100 + 50) / 100
    }
}

fn tok(c: &Codec) -> &'static str {
    match c {
        Codec::Vp8 => "vp8",
        Codec::Av1 => "av1",
        Codec::Vp9 => "vp9",
        Codec::Avc => "avc",
        Codec::Hevc => "hevc",
        Codec::Vorbis => "vorbis",
        Codec::Opus => "opus",
        Codec::Aac => "aac",
        Codec::Mp3 => "mp3",
        Codec::Flac => "flac",
        Codec::Pcm { .. } => "pcm",
        Codec::TestPattern => "utp1",
        Codec::Other(_) => "other",
    }
}

fn facts_of(d: &Demuxer) -> Option<Facts> {
    let v = d.video_track()?;
    let a = d.audio_track();
    let dur_ns = if v.duration_ns > 0 { v.duration_ns } else { d.duration_ns() };
    let fps_x100 = if dur_ns > 0 { (v.sample_count as u128 * 100_000_000_000 / dur_ns as u128) as u32 } else { 0 };
    let audio_ok = a.is_some_and(|t| audio_core::container::plays(d.format(), &t.codec)); // VPLAYAUDIO (B475): the Decoder's own predicate
    Some(Facts {
        codec: tok(&v.codec),
        w: v.width,
        h: v.height,
        fps_x100,
        dur_ms: d.duration_ns() / 1_000_000,
        frames: v.sample_count,
        audio: a.map(|t| tok(&t.codec)).unwrap_or("none"),
        audio_ok,
    })
}

/// The whole file (the demuxer takes the bytes). I/O: a job's, never the router's.
pub(crate) fn read_all(path: &str) -> Result<Vec<u8>, String> {
    read_all_as(&Actor::kernel(), path) // the machine's own fixtures (`player.rs`); every road a person starts passes its handle
}

/// [`read_all`] as `mt`'s principal (QUARRYPRINCIPAL C4, SR10298).
pub(crate) fn read_all_as(mt: &Actor, path: &str) -> Result<Vec<u8>, String> {
    let st = mt.stat(path).map_err(|e| String::from(mt.why(path, &e)))?;
    if st.size > FILE_CAP {
        return Err(alloc::format!("file {} bytes over the {} cap", st.size, FILE_CAP));
    }
    let mut out: Vec<u8> = Vec::new();
    out.try_reserve_exact(st.size as usize).map_err(|_| String::from("out of memory"))?;
    while (out.len() as u64) < st.size {
        let want = ((st.size - out.len() as u64) as usize).min(256 * 1024);
        let got = mt.read(path, out.len() as u64, want).map_err(|e| String::from(mt.why(path, &e)))?;
        if got.is_empty() {
            break;
        }
        out.extend_from_slice(&got);
    }
    Ok(out)
}

// ── the picture decoders (the shared cores, behind one enum) ────────────────────────────────────────────────

enum Pic {
    Vp8(Box<vp8_core::Decoder>, Option<Colour>), // KERNELCOLOUR (B952): the track's colour (`open_colour`), converted per picture
    Av1(Box<av1_core::image::StreamDecoder>, Option<Colour>),
    /// NLE6 (SR207): demux_core's `utp1` test stream — its packet carries its ordinal (`build::TestPatternPacket`).
    Utp1,
    /// SWAPBACKVPLAY (rmbp-ledger B956): the labelled stand-in (see [`StandIn`]).
    StandIn(Box<StandIn>),
}

/// SWAPBACKVPLAY (rmbp-ledger B956; handlers.md §5 SWAPBACK-VPLAY): the kernel Player's ONE swap state, the rule of Stria's
/// `handlers/stria/src/decode_swap.rs` `DecodeSwap::decode` over the no_std cores. The stand-in paints demux_core's ONE painter
/// (`build::test_pattern_rgba`, the pixels gneiss_pal's `TestPattern::stand_in` paints: bars + `round(pts / frame)`), at the
/// track's size (at least 64x48). `parked` is the real decoder a core's `Unsupported` refused MID-STREAM, reset: each later
/// keyframe is offered to it once ([`Pic::decode_swap`]); an open-time stand-in (no decoder fits: [`Pic::open`]) parks nothing and
/// is never probed. No core frame buffer to drain (the kernel's decoders show each picture as it decodes). Every run open builds
/// a fresh [`Pic::open`] from the container's track, so no parked decoder crosses a seek (SR353's reseed, the kernel's shape).
/// Owned by the job task (`job_task`'s local, `EdlRun.pic`): no lock. Wire: `[vplay] swap: stand-in <why> at <ns>`,
/// `[vplay] swap: back at <ns>` (source ns).
struct StandIn {
    w: u32,
    h: u32,
    tb: demux_core::Timebase,
    frame_ns: i64,
    parked: Option<Pic>,
}

/// SWAPBACKVPLAY (B956): which way a decode swapped (stria::decode_swap's `Swap`).
#[derive(Clone, Copy, PartialEq, Eq)]
enum Swap {
    ToStandIn,
    Back,
}

impl Pic {
    fn new(t: &demux_core::Track) -> Result<Pic, String> {
        match t.codec {
            Codec::Vp8 => Ok(Pic::Vp8(Box::new(vp8_core::Decoder::new()), t.colour)),
            Codec::Av1 => av1_core::image::StreamDecoder::new(&t.config).map(|d| Pic::Av1(Box::new(d), t.colour)).map_err(|e| alloc::format!("av1: {:?}", e)),
            Codec::TestPattern => Ok(Pic::Utp1),
            ref c => Err(alloc::format!("no decoder for {} in this tree (vp8, av1, utp1)", tok(c))),
        }
    }

    /// SWAPBACKVPLAY (B956): the decoder for `t`, else the open-time stand-in (Stria's Player: no decoder fits, the labelled
    /// stand-in plays) with its `[vplay] swap: stand-in <why> at <at_ns>` line.
    fn open(t: &demux_core::Track, at_ns: i64) -> Pic {
        match Pic::new(t) {
            Ok(p) => p,
            Err(why) => {
                serial_println!("[vplay] swap: stand-in {} at {}", why, at_ns);
                Pic::stand_in(t, None)
            }
        }
    }

    /// SWAPBACKVPLAY (B956): the stand-in for `t` (gneiss_pal `TestPattern::new`'s size and frame through demux_core's rule).
    fn stand_in(t: &demux_core::Track, parked: Option<Pic>) -> Pic {
        Pic::StandIn(Box::new(StandIn { w: t.width.max(64), h: t.height.max(48), tb: t.timebase, frame_ns: demux_core::build::stand_in_frame_ns(t), parked }))
    }

    /// SWAPBACKVPLAY (B956): true while the stand-in draws.
    fn on_stand_in(&self) -> bool {
        matches!(self, Pic::StandIn(_))
    }

    /// SWAPBACKVPLAY (B956): forget the pictures, keep the parameter sets (the parked decoder's reset).
    fn reset(&mut self) {
        match self {
            Pic::Vp8(d, _) => d.reset(),
            Pic::Av1(d, _) => d.reset(),
            Pic::Utp1 | Pic::StandIn(_) => {}
        }
    }

    /// SWAPBACKVPLAY (B956): decode `data` (a packet of `t` at `pts`, `key` the demuxer's keyframe flag) swapping to the stand-in
    /// or back by [`StandIn`]'s rule — `DecodeSwap::decode`'s: a parked decoder is offered a keyframe once (a decode = it plays
    /// again, `Swap::Back`; a refusal = reset and parked again); a REAL decoder's core `Unsupported` parks it (reset), the
    /// stand-in paints the refused packet (`Swap::ToStandIn`); any other error is the caller's.
    fn decode_swap(&mut self, t: &demux_core::Track, data: &[u8], pts: i64, key: bool) -> Result<(Option<(usize, usize, Px)>, Option<Swap>), String> {
        let parked = match self {
            Pic::StandIn(s) if key => s.parked.take(),
            _ => None,
        };
        if let Some(mut real) = parked {
            match real.decode_raw(data, pts) {
                Ok(f) => {
                    *self = real;
                    serial_println!("[vplay] swap: back at {}", t.to_ns(pts));
                    return Ok((f, Some(Swap::Back)));
                }
                Err(_) => {
                    real.reset();
                    if let Pic::StandIn(s) = self {
                        s.parked = Some(real);
                    }
                }
            }
        }
        match self.decode_raw(data, pts) {
            Ok(f) => Ok((f, None)),
            Err((true, why)) if !self.on_stand_in() => {
                let mut real = core::mem::replace(self, Pic::stand_in(t, None));
                real.reset();
                if let Pic::StandIn(s) = self {
                    s.parked = Some(real);
                }
                serial_println!("[vplay] swap: stand-in {} at {}", why, t.to_ns(pts));
                Ok((self.decode_raw(data, pts).ok().flatten(), Some(Swap::ToStandIn)))
            }
            Err((_, why)) => Err(why),
        }
    }

    /// One packet → the picture it shows (`None`: an alt-ref / dropped frame that shows nothing); the String error of
    /// [`Pic::decode_raw`] (the poster's door).
    fn decode(&mut self, data: &[u8]) -> Result<Option<(usize, usize, Px)>, String> {
        self.decode_raw(data, 0).map_err(|e| e.1)
    }

    /// SWAPBACKVPLAY (B956): the decode arms; `Err((unsupported, why))`, `unsupported` = the core's own `Unsupported` (the
    /// swap's one trigger: av1_core's; vp8_core and utp1 have none). `pts` (track ticks) clocks the stand-in's counter.
    fn decode_raw(&mut self, data: &[u8], pts: i64) -> Result<Option<(usize, usize, Px)>, (bool, String)> {
        match self {
            Pic::Vp8(d, c) => {
                if data.is_empty() {
                    return Ok(None);
                }
                let pic = match d.decode(data) {
                    Ok(Some(p)) => p,
                    Ok(None) => return Ok(None),
                    Err(e) => return Err((false, alloc::format!("vp8: {:?}", e))),
                };
                let y = vp8_core::Yuv420::from_picture(&pic);
                Ok(Some((y.width as usize, y.height as usize, Px::planes(Src::Vp8(y, *c))))) // KERNELSCALECONVERT (B971): the planes, converted where used
            }
            Pic::Av1(d, c) => {
                let planes = d.decode_temporal_unit(data).map_err(|e| (matches!(e, av1_core::Error::Unsupported(_)), alloc::format!("av1: {:?}", e)))?; inband_size(d, &planes, pts); // AV1INBANDSIZE (SR379): the size line, av1_core's ONE rule (file tail)
                Ok(Some((planes.width as usize, planes.height as usize, Px::planes(Src::Av1(Box::new(planes), inband_colour(d, *c, pts)))))) // KERNELSCALECONVERT (B971); AV1INBANDSWITCH (SR373): the frame's colour, decided at the decode
            }
            Pic::Utp1 => {
                // the stream's own decoder: the packet names its frame; the picture is a flat field whose level steps
                // with the ordinal (the host's pattern renderer is gneiss_pal's; NLE6-UTP1 owes its move to a core)
                let t = demux_core::build::TestPatternPacket::decode(data).ok_or_else(|| (false, String::from("utp1: not a UTP1 packet")))?;
                let (w, h) = ((t.width as usize).max(1), (t.height as usize).max(1));
                let l = 28 + t.frame % 200;
                Ok(Some((w, h, alloc::vec![(l << 16) | (l << 8) | l; w * h].into())))
            }
            Pic::StandIn(s) => {
                let n = demux_core::build::stand_in_counter(s.tb.to_ns(pts), s.frame_ns);
                Ok(Some((s.w as usize, s.h as usize, pack(&demux_core::build::test_pattern_rgba(s.w, s.h, n)).into())))
            }
        }
    }

    /// NLE6 (SR207): the frame ordinal a utp1 packet carries (`None` for a coded picture).
    fn ordinal(&self, data: &[u8]) -> Option<u32> {
        match self {
            Pic::Utp1 => demux_core::build::TestPatternPacket::decode(data).map(|t| t.frame),
            _ => None,
        }
    }
}

fn pack(rgba: &[u8]) -> Vec<u32> {
    rgba.chunks_exact(4).map(|p| ((p[0] as u32) << 16) | ((p[1] as u32) << 8) | p[2] as u32).collect()
}

/// Nearest-scale `f` into the `bw x bh` rect at `(x, y)` of a `stride`-wide surface, aspect kept, the bars
/// `bar`. Returns the picture's drawn size. KERNELSCALEONE (rmbp-ledger B965): the letterbox and the samples are yuv_core's
/// ONE resampler (`yuv_core::scale::fit` / `nearest_rows`, user-stria's too). KERNELSCALECONVERT (rmbp-ledger B971): only the
/// shown rows convert ([`Frame::rows`]).
pub fn blit_fit(dst: &mut [u32], stride: usize, x: usize, y: usize, bw: usize, bh: usize, f: &Frame, bar: Option<u32>) -> (usize, usize) {
    blit_place(dst, stride, x, y, bw, bh, f, bar, timeline_core::SizePolicy::Letterbox)
}

/// KERNELPRESENTROWS (rmbp-ledger B1002): [`blit_fit`] by any `fit`: the drawn rect and the source rows are
/// `SizePolicy::place`'s (Letterbox's is `yuv_core::scale::fit`, byte for byte), only `place(..).src`'s rows converted
/// ([`Frame::rows_in`]); the box outside the drawn rect is `bar`.
fn blit_place(dst: &mut [u32], stride: usize, x: usize, y: usize, bw: usize, bh: usize, f: &Frame, bar: Option<u32>, fit: timeline_core::SizePolicy) -> (usize, usize) {
    if f.w == 0 || f.h == 0 || bw == 0 || bh == 0 || !f.fits() {
        return (0, 0);
    }
    let p = fit.place(f.w, f.h, bw, bh);
    let (fr, src) = (p.dst, if fit == timeline_core::SizePolicy::Letterbox { None } else { Some(p.src) });
    let (dw, dh, ox, oy) = (fr.w, fr.h, x + fr.x, y + fr.y);
    for r in 0..bh {
        let row = (y + r) * stride;
        if row + x + bw > dst.len() {
            break;
        }
        let Some(c) = bar else { continue };
        if r + y >= oy && r + y < oy + dh {
            dst[row + x..row + ox].fill(c);
            dst[row + ox + dw..row + x + bw].fill(c);
        } else {
            dst[row + x..row + x + bw].fill(c);
        }
    }
    f.rows_in(src, dw, dh, |i, s| {
        let row = (oy + i) * stride;
        if row + x + bw <= dst.len() {
            dst[row + ox..row + ox + dw].copy_from_slice(&s[..dw]);
        }
    });
    (dw, dh)
}

// ── the job ─────────────────────────────────────────────────────────────────────────────────────────────────

struct Job {
    jid: u32,
    /// Who plays (QUARRYPRINCIPAL C4, SR10298): every read of the job is this principal's. `Err`: nobody was at the glass.
    who: Result<Actor, String>,
    path: String,
    facts: Option<Facts>,
    queue: VecDeque<Frame>,
    decoded: u64,
    err: Option<String>,
    eos: bool,
    /// VPLAYAUDIO (B475): the opened file's share for the sound (`shared_audio`), and where the picture starts.
    sound: Option<Demuxer>,
    seek_ms: u64, sched: JobSched, // STRIAKSTACKJOB (SR9207): the job's typed verdict on its schedule (file tail)
}

static JOB: crate::sync::Mutex<Option<Job>> = crate::sync::Mutex::new(None);
static GEN: AtomicU32 = AtomicU32::new(0);
static LIVE: AtomicBool = AtomicBool::new(false);
static SPAWN_MS: AtomicU64 = AtomicU64::new(0);
static DRAIN_MS: AtomicU64 = AtomicU64::new(0);
static PAUSED: AtomicBool = AtomicBool::new(false);

/// The consumer's counters and clock (one player).
struct Play {
    presented: u64,
    dropped: u64,
    sync_sum: u64,
    sync_n: u64,
    sync_max: u64,
    /// Presents timed by the audio ring / by the wall.
    by_audio: u64,
    by_wall: u64,
    media_ms: u64,
    wall_ms: u64,
    open_ms: u64,
    audio_expected: bool,
    audio_seen: bool,
    /// NLE6 (SR207): `(output tick, ordinal)` of each presented frame that carries one (at most [`SHOWN_CAP`]).
    shown: Vec<(i64, u32)>,
    /// KERNELSCALECOLS (B978): the presents' blit cycles, summed, and the largest one (`present_us`, file tail).
    present_cyc: u64,
    present_max: u64,
}

static PLAY: crate::sync::Mutex<Play> = crate::sync::Mutex::new(Play::new());

impl Play {
    const fn new() -> Play {
        Play { presented: 0, dropped: 0, sync_sum: 0, sync_n: 0, sync_max: 0, by_audio: 0, by_wall: 0, media_ms: 0, wall_ms: 0, open_ms: 0, audio_expected: false, audio_seen: false, shown: Vec::new(), present_cyc: 0, present_max: 0 }
    }
}

fn now() -> u64 {
    crate::arch::ms()
}

/// `play-vdec`'s core: the LAST worker-pool core that is neither the caller's nor cpu 0 (`play-dec` takes the
/// first); `CPU_AUTO` (named `on=auto`) only when the pool has none.
fn job_cpu() -> (usize, &'static str) {
    let here = crate::arch::percpu::this_cpu().cpu_index as usize;
    let mut pick = None;
    for n in 0..crate::arch::gdt::MAX_CPUS {
        match crate::arch::smp::worker_cpu(n) {
            Some(c) if c != here && c != 0 => pick = Some(c),
            Some(_) => continue,
            None => break,
        }
    }
    match pick {
        Some(c) => (c, "worker"),
        None => (crate::arch::sched::CPU_AUTO, "auto"),
    }
}

fn spawn(name: &'static str, entry: fn(usize), jid: u32, path: &str) {
    let (cpu, on) = job_cpu();
    serial_println!(
        "[vplay] job spawn task={} jid={} path={} stack={} cpu={} on={}",
        name, jid, path, STACK, if cpu == crate::arch::sched::CPU_AUTO { -1 } else { cpu as i64 }, on
    );
    crate::arch::sched::spawn_stack(name, entry, jid as usize, cpu, crate::arch::sched::PRIO_NORMAL, STACK);
}

/// **Start playing `path`'s pictures** (replaces any job). The window's pass calls [`present`] from here on.
pub fn start(path: &str) -> u32 {
    start_at(path, 0)
}

/// [`start`] as `a`'s principal (the export's own handle).
pub fn start_as(a: &Actor, path: &str) -> u32 {
    start_who(Ok(a.again()), path, 0)
}

/// The live job's handle: the principal its file was opened as.
pub(crate) fn job_actor() -> Result<Actor, String> {
    match JOB.lock().as_ref() {
        Some(j) => j.who.as_ref().map(Actor::again).map_err(|e| e.clone()),
        None => Actor::at_glass(),
    }
}

/// VPLAYAUDIO (B475): **start playing `path`'s pictures at `ms`** — the job seeks to the last keyframe at or before
/// it (`Demuxer::seek`, the container's own table), decodes the frames before `ms` without queueing them, and the
/// clock starts at `ms`.
pub fn start_at(path: &str, ms: u64) -> u32 {
    start_who(Actor::at_glass(), path, ms)
}

fn start_who(who: Result<Actor, String>, path: &str, ms: u64) -> u32 {
    stop();
    let jid = GEN.fetch_add(1, Ordering::AcqRel).wrapping_add(1);
    *JOB.lock() = Some(Job { jid, who, path: String::from(path), facts: None, queue: VecDeque::new(), decoded: 0, err: None, eos: false, sound: None, seek_ms: ms, sched: JobSched::Pending });
    let t = now();
    *PLAY.lock() = Play { open_ms: t, wall_ms: t, media_ms: ms, ..Play::new() }; knobs_latch(); shuttle_latch(path); // STRIAKSHUTTLE (SR9061): the shuttle rate this job plays at (file tail). KERNELSCALEONEARM (rmbp-ledger B980): the `vid` queue depth and filter apply from this job start (file tail)
    PAUSED.store(false, Ordering::Release);
    SPAWN_MS.store(t, Ordering::Release);
    DRAIN_MS.store(t, Ordering::Release);
    LIVE.store(true, Ordering::Release);
    if is_edl(path) { spawn("play-vedl", edl_task, jid, path) } else { spawn("play-vdec", job_task, jid, path) } // NLE6 (SR207): an EDL plays through the same job, queue and clock
    jid
}

/// End the job (the window closed, a replace, F9). A job mid-decode sees it at its next packet.
pub fn stop() {
    GEN.fetch_add(1, Ordering::AcqRel);
    if let Some(j) = JOB.lock().as_mut() {
        j.queue.clear();
    }
}

pub fn facts() -> Option<Facts> {
    JOB.lock().as_ref().and_then(|j| j.facts.clone())
}

pub fn err() -> Option<String> {
    JOB.lock().as_ref().and_then(|j| j.err.clone())
}

/// The job is done and every frame it made has been presented or dropped.
pub fn finished() -> bool {
    let g = JOB.lock();
    match g.as_ref() {
        Some(j) => (j.eos || j.err.is_some()) && j.queue.is_empty() && !LIVE.load(Ordering::Acquire),
        None => true,
    }
}

/// The picture's clock is paused (the Player's pause): the wall clock stops, a queue at rest is not an orphan.
pub fn pause(on: bool) {
    PAUSED.store(on, Ordering::Release);
    PLAY.lock().wall_ms = now();
}

/// The Player opened the container's sound (or could not): the clock waits for the ring when it did.
pub fn audio_expected(on: bool) {
    let mut p = PLAY.lock();
    p.audio_expected = on;
    p.open_ms = now();
}

/// `(decoded, presented, dropped, av_sync_ms mean, av_sync_ms max, clock)` — the witness's numbers.
pub fn stats() -> (u64, u64, u64, u64, u64, &'static str) {
    let decoded = JOB.lock().as_ref().map(|j| j.decoded).unwrap_or(0);
    let p = PLAY.lock();
    let clock = if p.by_audio > 0 && p.by_audio >= p.by_wall { "audio" } else if p.by_audio > 0 { "audio+wall" } else { "wall" };
    (decoded, p.presented, p.dropped, p.sync_sum / p.sync_n.max(1), p.sync_max, clock)
}

/// The Player's pass (one per vblank): advance the clock (`audio_ms` = the ring's position while the
/// container's sound runs), present at most ONE frame into `dst`'s `w x vh` video rect, count the frames passed
/// over. Returns `(presented this pass, the clock in ms)`.
pub fn present(dst: &mut [u32], w: usize, vh: usize, audio_ms: Option<u64>, playing: bool) -> (bool, u64) {
    scrub_pass(); // STRIAUNITEDK (SR10259): a posted scrub step restarts the EDL job at its tick first (vplay.rs tail)
    let t = now();
    let media = {
        let mut p = PLAY.lock();
        let dt = t.saturating_sub(p.wall_ms);
        p.wall_ms = t;
        if playing {
            if let Some(a) = audio_ms {
                p.audio_seen = true;
                p.media_ms = a.max(p.media_ms.saturating_sub(40)); // the ring's position; a 40 ms re-read jitter never runs the picture back
            } else if p.audio_expected && !p.audio_seen && t.saturating_sub(p.open_ms) < AUDIO_WAIT_MS {
                // the ring is arming: the picture holds its first frame
            } else {
                p.media_ms += dt * shuttle_mul(); // STRIAKSHUTTLE (SR9061): an EDL restarted by L runs its wall clock at 2x / 4x (file tail)
            }
        }
        p.media_ms
    };
    if !playing {
        DRAIN_MS.store(t, Ordering::Release);
    }
    let frame = {
        let Some(mut g) = JOB.try_lock() else { return (false, media) };
        let Some(j) = g.as_mut() else { return (false, media) };
        let mut take: Option<Frame> = None;
        let mut passed = 0u64;
        while j.queue.front().map(|f| f.pts_ms <= media).unwrap_or(false) {
            if take.is_some() {
                passed += 1;
            }
            take = j.queue.pop_front();
        }
        if take.is_some() {
            DRAIN_MS.store(t, Ordering::Release);
        }
        let mut p = PLAY.lock();
        p.dropped += passed;
        take
    };
    let Some(f) = frame else { return (false, media) };
    let skew = media.abs_diff(f.pts_ms);
    {
        let mut p = PLAY.lock();
        p.presented += 1;
        p.sync_sum += skew;
        p.sync_n += 1;
        p.sync_max = p.sync_max.max(skew);
        if audio_ms.is_some() { p.by_audio += 1 } else { p.by_wall += 1 }
        if let Some(o) = f.ord.filter(|_| p.shown.len() < SHOWN_CAP) {
            p.shown.push(o); // NLE6 (SR207): the presented frame counter
        }
    }
    let vh = view_band(dst, w, vh, Some(f.pts_ms)); let c0 = crate::arch::now_cycles(); present_fit(dst, w, vh, &f); present_cost(c0); // NLE6KEYS (rmbp-ledger B961): the EDL's track view in the picture rect's lower band (file tail). KERNELPRESENTPOLICY (rmbp-ledger B997): the blit by the shown clip's reel's size policy (file tail)
    (true, media)
}

/// The first frame for the window (before the clock runs), when the job has one queued.
pub fn first_frame_into(dst: &mut [u32], w: usize, vh: usize) -> bool {
    let g = JOB.lock();
    let Some(f) = g.as_ref().and_then(|j| j.queue.front()) else { return false };
    blit_fit(dst, w, 0, 0, w, vh, f, Some(0));
    true
}

fn job_task(arg: usize) {
    let jid = arg as u32;
    let paint = stack_paint();
    let (path, seek_ms, who) = match JOB.lock().as_ref() {
        Some(j) if j.jid == jid => (j.path.clone(), j.seek_ms, j.who.as_ref().map(Actor::again).map_err(|e| e.clone())),
        _ => return job_exit(jid, paint, "superseded", 0, 0),
    };
    serial_println!("[vplay] job run jid={} cpu={} wait_ms={}", jid, crate::arch::percpu::this_cpu().cpu_index, now().saturating_sub(SPAWN_MS.load(Ordering::Acquire)));
    let fail = |e: String| {
        if let Some(j) = JOB.lock().as_mut().filter(|j| j.jid == jid) {
            j.err = Some(e);
        }
    };
    let bytes = match who.and_then(|a| read_all_as(&a, &path)) {
        Ok(b) => b,
        Err(e) => {
            fail(e);
            return job_exit(jid, paint, "read-refused", 0, 0);
        }
    };
    let mut d = match Demuxer::open(bytes) {
        Ok(d) => d,
        Err(e) => {
            fail(alloc::format!("{}", e));
            return job_exit(jid, paint, "demux-refused", 0, 0);
        }
    };
    open_colour(&mut d, true); let Some(vt) = d.video_track().cloned() else {
        fail(String::from("no video track"));
        return job_exit(jid, paint, "no-video", 0, 0);
    };
    let f = facts_of(&d);
    let sound = f.as_ref().filter(|f| f.audio_ok).map(|_| d.share()); // VPLAYAUDIO (B475): the sound's door, same bytes
    if let Some(j) = JOB.lock().as_mut().filter(|j| j.jid == jid) {
        j.facts = f;
        j.sound = sound;
    }
    // the clock's zero: the picture track's first presentation time (a seek keeps it)
    let vpts0 = d.track_index(vt.id).and_then(|i| d.track_samples(i).map(|s| s.pts).min());
    if seek_ms > 0 {
        let key = d.seek((seek_ms as i64).saturating_mul(1_000_000)).map(|k| k.saturating_sub(vt.to_ns(vpts0.unwrap_or(0))).max(0) as u64 / 1_000_000);
        serial_println!("[vplay] seek jid={} to_ms={} key_ms={} table=container", jid, seek_ms, key.map(|k| k as i64).unwrap_or(-1));
    }
    let mut pic = Pic::open(&vt, (seek_ms as i64).saturating_mul(1_000_000)); // SWAPBACKVPLAY (rmbp-ledger B956): no decoder fits = the labelled stand-in (Stria's Player), never codec-refused
    let t0 = now();
    let (mut decoded, mut errs) = (0u64, 0u64);
    let mut first_pts: Option<i64> = vpts0;
    let mut prefixed: Vec<u8> = Vec::new();
    while let Some(p) = d.next_packet() {
        if p.track != vt.id {
            continue;
        }
        let data: &[u8] = if vt.frame_prefix.is_empty() {
            &p.data
        } else {
            prefixed.clear();
            prefixed.extend_from_slice(&vt.frame_prefix);
            prefixed.extend_from_slice(&p.data);
            &prefixed
        };
        // the bounded queue: decode no further ahead than QUEUE frames
        if let Err(why) = room(jid) {
            return job_exit(jid, paint, why, decoded, errs);
        }
        let out = pic.decode_swap(&vt, data, p.pts, p.keyframe).map(|r| r.0); // SWAPBACKVPLAY (rmbp-ledger B956): Stria's swap rule
        let fp = *first_pts.get_or_insert(p.pts);
        let pts_ms = (vt.to_ns(p.pts - fp).max(0) as u64) / 1_000_000;
        match out {
            Ok(Some(_)) if pts_ms < seek_ms => decoded += 1, // VPLAYAUDIO: a seek's run-up from the keyframe, unseen
            Ok(Some((w, h, px))) => {
                decoded += 1;
                let mut g = JOB.lock();
                let Some(j) = g.as_mut().filter(|j| j.jid == jid) else { drop(g); return job_exit(jid, paint, "superseded", decoded, errs) };
                j.decoded = decoded;
                j.queue.push_back(Frame { pts_ms, w, h, px, ord: None });
            }
            Ok(None) => {}
            Err(e) => {
                errs += 1;
                if errs <= 3 {
                    serial_println!("[vplay] decode error jid={} pts_ms={} {}", jid, pts_ms, e);
                }
            }
        }
        crate::arch::sched::yield_now();
    }
    if let Some(j) = JOB.lock().as_mut().filter(|j| j.jid == jid) {
        j.eos = true;
        if errs > 0 && decoded == 0 {
            j.err = Some(alloc::format!("{} decode errors, no picture", errs));
        }
    }
    serial_println!("[vplay] job decode jid={} frames={} err={} ms={}", jid, decoded, errs, now().saturating_sub(t0));
    job_exit(jid, paint, "eos", decoded, errs)
}

/// The bounded queue: wait until job `jid` may queue one more frame (at most [`QUEUE`] ahead of the clock). `Err` ends
/// the job: `aborted` (superseded) or `consumer-gone` (nobody drained the queue for [`ORPHAN_MS`], not paused). Shared
/// by [`job_task`] and the EDL mode's [`edl_task`] (NLE6).
fn room(jid: u32) -> Result<(), &'static str> {
    loop {
        if GEN.load(Ordering::Acquire) != jid {
            return Err("aborted");
        }
        let q = JOB.lock().as_ref().map(|j| j.queue.len()).unwrap_or(0);
        if q < QUEUE_LIVE.load(Ordering::Acquire) as usize {
            return Ok(());
        }
        if now().saturating_sub(DRAIN_MS.load(Ordering::Acquire)) > ORPHAN_MS && !PAUSED.load(Ordering::Acquire) {
            return Err("consumer-gone");
        }
        snd::tick(jid); crate::arch::sched::sleep_ms(2); // NLE6MIXAUDIO (rmbp-ledger B953): the EDL's sound is written while the job waits (file tail; no-op outside the EDL mode)
    }
}

fn job_exit(jid: u32, paint: Option<(u64, u64)>, why: &str, decoded: u64, errs: u64) {
    let high = stack_high(paint);
    serial_println!("[vplay] job exit jid={} why={} decoded={} err={} stack high={} of {}", jid, why, decoded, errs, high, STACK);
    if GEN.load(Ordering::Acquire) == jid {
        LIVE.store(false, Ordering::Release); // a straggler of an older jid never releases the current one
    }
}

const PAINT: u8 = 0xA7;

/// Paint this task's unused stack below the live frame, so [`stack_high`] reads the deepest point reached (the
/// DECJOB measurement, `hda_play::dec_stack_paint`'s arithmetic).
fn stack_paint() -> Option<(u64, u64)> {
    let (low, top) = crate::arch::sched::current_stack_bounds()?;
    let marker = 0u8;
    let here = &marker as *const u8 as u64;
    if here <= low + 2048 || here > top {
        return None;
    }
    let end = here - 1024;
    let mut a = low;
    while a < end {
        // SAFETY: [low, here - 1 KiB) is this task's own stack below its live frame (the scheduler's bounds for
        // the running task); nothing lives there yet, and a later interrupt frame overwriting the paint is what the
        // reading counts.
        unsafe { core::ptr::write_volatile(a as *mut u8, PAINT) };
        a += 1;
    }
    Some((low, top))
}

fn stack_high(paint: Option<(u64, u64)>) -> u64 {
    let Some((low, top)) = paint else { return 0 };
    let mut a = low;
    // SAFETY: the span `stack_paint` wrote, on this task's own stack, read below the live frame.
    while a < top && unsafe { core::ptr::read_volatile(a as *const u8) } == PAINT {
        a += 1;
    }
    top - a
}

// ── the container's sound (VPLAYAUDIO B475): audio_core's one door over the job's Demuxer ─────────────────────

/// `[vplay] sound …` and the `Source` — `audio_core::container::open_demuxed` (MP4 AAC/MP3, Matroska Opus/Vorbis).
fn sound_of(d: Demuxer, parse: &str) -> Option<Box<dyn audio_core::Source>> {
    let t = d.audio_track()?.clone();
    let container = if d.format() == demux_core::Format::Mp4 { "mp4" } else { "matroska" };
    match audio_core::container::open_demuxed(d) {
        Ok(s) => {
            let i = s.info();
            serial_println!(
                "[vplay] sound container={} codec={} rate={} ch={} packets={} delay_ns={} parse={} -> play-dec",
                container, tok(&t.codec), i.rate, i.channels, t.sample_count, t.codec_delay_ns, parse
            );
            Some(s)
        }
        Err(e) => {
            serial_println!("[vplay] sound container={} codec={} -> none ({:?})", container, tok(&t.codec), e);
            None
        }
    }
}

/// `play-dec`'s FIRST door (hda_play.rs): the live picture job's share of `path` (no I/O, no second parse). `None`
/// when no job plays `path` or its sound is not one audio_core plays.
/// A seek mints the picture job and the sound job together: the sound waits (on its own task, ≤ [`SHARE_WAIT_MS`])
/// while the picture job is still reading and parsing.
pub fn shared_audio(path: &str) -> Option<Box<dyn audio_core::Source>> {
    let t0 = now();
    let d = loop {
        {
            let g = JOB.lock();
            let j = g.as_ref().filter(|j| j.path == path && j.jid == GEN.load(Ordering::Acquire))?;
            if let Some(d) = j.sound.as_ref() {
                break d.share();
            }
            if j.facts.is_some() || j.err.is_some() || !LIVE.load(Ordering::Acquire) {
                return None;
            }
        }
        if now().saturating_sub(t0) > SHARE_WAIT_MS {
            return None;
        }
        crate::arch::sched::sleep_ms(5);
    };
    sound_of(d, "shared")
}

/// How long `play-dec` waits for a just-minted picture job's parse before reading the file itself.
const SHARE_WAIT_MS: u64 = 3_000;

/// `play-dec`'s last door: a Matroska/WebM file `audio_core` does not sniff, opened with no picture job — one read,
/// the same `open_demuxed`. `None` for anything else (the play is refused by audio_core's own reason).
pub fn container_audio(a: &Actor, path: &str) -> Option<Box<dyn audio_core::Source>> {
    let bytes = read_all_as(a, path).ok()?;
    if demux_core::probe(&bytes) != Some(demux_core::Format::Matroska) {
        return None;
    }
    sound_of(Demuxer::open(bytes).ok()?, "own")
}

// ── Quick Look's poster: the first frame and the facts, on a job ─────────────────────────────────────────────

struct Poster {
    jid: u32,
    who: Result<Actor, String>,
    path: String,
    facts: Option<Facts>,
    frame: Option<Frame>,
    err: Option<String>,
    done: bool,
}

static POSTER: crate::sync::Mutex<Option<Poster>> = crate::sync::Mutex::new(None);
static POSTER_GEN: AtomicU32 = AtomicU32::new(0);
static POSTER_FRESH: AtomicBool = AtomicBool::new(false);

/// What Quick Look shows for `path`: `Some((facts, err, frame-drawn))` once the poster job is done (the frame is
/// drawn into `dst`'s `(x, y, bw, bh)` rect), `None` while it runs — the first call starts it.
pub fn poster(path: &str, dst: &mut [u32], stride: usize, x: usize, y: usize, bw: usize, bh: usize) -> Option<(Option<Facts>, Option<String>, bool)> {
    {
        let g = POSTER.lock();
        if let Some(p) = g.as_ref().filter(|p| p.path == path && p.who.as_ref().is_ok_and(|a| !a.ended())) { // QUARRYPRINCIPAL C4 (SR10298): the next person asks again

            if !p.done {
                return None;
            }
            let drawn = p.frame.as_ref().map(|f| blit_fit(dst, stride, x, y, bw, bh, f, None).0 > 0).unwrap_or(false);
            return Some((p.facts.clone(), p.err.clone(), drawn));
        }
    }
    let jid = POSTER_GEN.fetch_add(1, Ordering::AcqRel).wrapping_add(1);
    *POSTER.lock() = Some(Poster { jid, who: Actor::at_glass(), path: String::from(path), facts: None, frame: None, err: None, done: false });
    spawn("vposter", poster_task, jid, path);
    None
}

/// A poster landed since the last ask (Quick Look's pass re-renders once).
pub fn poster_fresh() -> bool {
    POSTER_FRESH.swap(false, Ordering::AcqRel)
}

fn poster_task(arg: usize) {
    let jid = arg as u32;
    let paint = stack_paint();
    let Some((path, who)) = POSTER.lock().as_ref().filter(|p| p.jid == jid).map(|p| (p.path.clone(), p.who.as_ref().map(Actor::again).map_err(|e| e.clone()))) else { return };
    let t0 = now();
    let r: Result<(Option<Facts>, Option<Frame>), String> = (|| {
        let mut d = Demuxer::open(read_all_as(&who?, &path)?).map_err(|e| alloc::format!("{}", e))?;
        open_colour(&mut d, false); let vt = d.video_track().cloned().ok_or_else(|| String::from("no video track"))?;
        let f = facts_of(&d);
        let mut pic = Pic::new(&vt)?;
        for s in d.track_samples(d.track_index(vt.id).unwrap_or(0)).take(8) {
            let pk = d.packet_at(s);
            if let Some((w, h, px)) = pic.decode(&pk.data)? {
                let _ = px.rgb(); // KERNELSCALECONVERT (B971): the poster converts on its own job; the render task blits the cached 0RGB
                return Ok((f, Some(Frame { pts_ms: 0, w, h, px, ord: None })));
            }
        }
        Ok((f, None))
    })();
    let high = stack_high(paint);
    let mut g = POSTER.lock();
    let Some(p) = g.as_mut().filter(|p| p.jid == jid) else { return };
    match r {
        Ok((f, fr)) => {
            serial_println!(
                "[vplay] poster path={} codec={} frame={} ms={} stack high={} of {}",
                path, f.as_ref().map(|f| f.codec).unwrap_or("-"), fr.as_ref().map(|f| alloc::format!("{}x{}", f.w, f.h)).unwrap_or_else(|| String::from("none")),
                now().saturating_sub(t0), high, STACK
            );
            p.facts = f;
            p.frame = fr;
        }
        Err(e) => {
            serial_println!("[vplay] poster path={} refused ({})", path, e);
            p.err = Some(e);
        }
    }
    p.done = true;
    POSTER_FRESH.store(true, Ordering::Release);
}

/// Quick Look's fact lines for a poster's facts.
pub fn fact_lines(f: &Facts) -> [String; 2] {
    [
        alloc::format!("Video: {}  {}x{}  {} fps", f.codec.to_ascii_uppercase(), f.w, f.h, f.fps()),
        alloc::format!("{}.{} s, sound: {}", f.dur_ms / 1000, (f.dur_ms % 1000) / 100, if f.audio == "none" { "none" } else { f.audio }),
    ]
}

// ── NLE6 (LEDGER SR207): the EDL mode — Stria's editor played through this job, queue, clock and sink ──────────────
//
// The Player opens a `.edl` path like a video: [`start_at`] hands it to [`edl_task`] on the same JOB / GEN / LIVE.
// The EDL is opened as timeline_core's ONE editor state (`editor::EditorState::open`, the model the host face edits),
// each reel's file is read and demuxed ONCE (`<the EDL's dir>/<REEL>.MP4|.WEBM|.MKV`), and THE schedule
// (`timeline_core::schedule::schedule`) is walked: a video step that carries `seek` (or cuts to another reel) opens a
// run at the keyframe (`Demuxer::samples_from`, demux_core's one `key_at_or_before`) on a fresh [`Pic`]; the run-up
// (`preroll`) is decoded unseen; each step's picture is queued at its output tick through [`room`], a gap as black.
// [`present`] shows them on the Player's clock. NLE6MIX (rmbp-ledger B899): a step inside a transition (`Step.vmix`) mixes
// the outgoing source's frame (a second run, `mix`: the live run it continues via timeline_core's `vmix::take_outgoing`,
// else opened at its keyframe; dropped at the first step without `vmix`) with its own picture (or the to-black's black)
// through timeline_core's ONE `vmix::mix_step` (the fn Stria's render calls); a slot the heap or the registry cannot give
// is refused by name and the incoming shows. NLE6MIXAUDIO (rmbp-ledger B953): the audio runs play through the mixer,
// a crossfade on a second source (the section at the file tail, `snd`). Wire: `[nle] reel …`, `[nle] open edl=<path> reels=<n> clips=<n> steps=<n>`, `[nle] job exit
// frames=<n> seeks=<n> runup=<n> gaps=<n> mixed=<n> mix_seeks=<n> refused=<n> mix_us_max=<n>`, `[vplay] transition:
// second decoder slot refused (<why>)`; SWAPBACKVPLAY (rmbp-ledger B956): a reel no decoder fits plays the labelled stand-in
// (`Pic::open`, `[vplay] swap: …`, `swaps=<n> standin=<n>` on the exit line); the witness is player.rs `tests nle` (`:: NLE: … ::`).

/// The `NLE` report's plan cap (output ticks remembered for the witness) and the presented-counter cap.
const SHOWN_CAP: usize = 4096;

/// The Player opens `path` in the EDL mode (a `.edl` name, any case).
pub fn is_edl(path: &str) -> bool {
    let n = path.len();
    n > 4 && path.is_char_boundary(n - 4) && path[n - 4..].eq_ignore_ascii_case(".edl")
}

/// One reel: its file opened once (the demuxer holds the bytes) and its streams as `(track index, origin ns)`; source
/// time 0 is a stream's first presentation time (vplay's rule, stria::nle's too).
struct Reel {
    id: timeline_core::SourceId,
    d: Demuxer,
    v: Option<(usize, demux_core::Track, i64)>,
    a: Option<(usize, i64)>,
}

fn origin(d: &Demuxer, i: usize) -> i64 {
    let tb = d.tracks()[i].timebase;
    d.track_samples(i).map(|s| tb.to_ns(s.pts)).min().unwrap_or(0)
}

/// The schedule's `SourceIndex` over the reels: the kernel's counterpart of `stria::nle::Sources`, answered by
/// demux_core's pure keyframe read (`Demuxer::keyframe_before`).
struct Reels {
    tb: timeline_core::Timebase,
    reels: Vec<Reel>, seqs: Vec<SeqReel>, // STRIAKSEQ (LEDGER SR9065): the image-sequence reels (file tail)
    titles: Vec<(timeline_core::SourceId, String, (u8, i8, [u8; 3]))>, // STRIAKTITLE (LEDGER SR9009): the generated title sources (no file), drawn by `title_card`; STRIAKTITLESTYLE (LEDGER SR9100): each with its look from `view::title_look`
}

impl Reels {
    fn get(&self, id: timeline_core::SourceId) -> Option<&Reel> {
        self.reels.iter().find(|r| r.id == id)
    }
}

impl timeline_core::SourceIndex for Reels {
    fn duration(&self, src: timeline_core::SourceId) -> Option<i64> {
        if let Some(q) = self.seq(src) { return Some(q.ticks()); } let r = self.get(src)?; // STRIAKSEQRATE (LEDGER SR9125): its ticks at the reel's rate; STRIAKSEQ (LEDGER SR9065): a sequence lasts one tick a file (file tail)
        let ns = [r.v.as_ref().map(|v| v.0), r.a.map(|a| a.0)].into_iter().flatten().map(|i| r.d.tracks()[i].duration_ns).max()?;
        // whole ticks only (1 µs of slack for a time base's rounding), stria::nle::Sources' arithmetic
        Some(((ns as i128 + 1_000) * self.tb.den as i128 / (self.tb.num.max(1) as i128 * 1_000_000_000)) as i64)
    }
    fn keyframe_ns(&self, src: timeline_core::SourceId, kind: timeline_core::Kind, t_ns: i64) -> Option<i64> {
        if self.seq(src).is_some() { return Some(t_ns); } let r = self.get(src)?; // STRIAKSEQ (LEDGER SR9065): every file of a sequence is a keyframe (file tail)
        let (i, o) = match kind {
            timeline_core::Kind::Video => r.v.as_ref().map(|v| (v.0, v.2))?,
            timeline_core::Kind::Audio => r.a?,
        };
        r.d.keyframe_before(i, o + t_ns).map(|(_, p)| p - o)
    }
}

/// What the EDL job did (the witness reads it after [`finished`]).
#[derive(Clone, Default)]
pub struct EdlReport {
    pub reels: usize,
    pub clips: usize,
    /// Schedule steps, every kind.
    pub steps: usize,
    /// Frames queued (pictures and gaps).
    pub frames: u64,
    /// Runs opened at a keyframe.
    pub seeks: u64,
    /// Pictures decoded unseen (the run-up from a keyframe).
    pub runup: u64,
    pub gaps: u64,
    /// KERNELCOLOUR (B952): `(output tick, FNV-1a 64 of the RGBA)` of the first [`CODED_CAP`] coded pictures (no utp1 ordinal).
    pub coded: Vec<(i64, u64)>,
    /// Per video step: `(output tick, (source, source tick), carries a seek)`; at most [`SHOWN_CAP`].
    pub plan: Vec<(i64, Option<(u32, i64)>, bool)>,
    /// NLE6MIX (B899): frames mixed inside a transition, outgoing runs opened at a keyframe, refused second slots, the
    /// slowest mix (µs), and per mixed frame `(output tick, FNV-1a 64 of the mixed RGBA)` (at most [`SHOWN_CAP`]).
    pub mixed: u64,
    pub mix_seeks: u64,
    pub mix_refused: u64,
    pub mix_us_max: u64,
    /// SWAPBACKVPLAY (rmbp-ledger B956): runs that went to the stand-in (an open no decoder fits, or a mid-stream refusal) and
    /// the stand-in pictures shown.
    pub swaps: u64,
    pub stand_in_frames: u64,
    /// STRIAOPACITYNEXT (SR993): what the current step mixes for (`opacity` / `transition`), named by a refused second slot.
    pub mix_what: &'static str,
    /// STRIASTACK (SR9066): video steps whose stack (layers under the mixed one) the two decoder slots cannot carry.
    pub stack_refused: u64,
    /// STRIASTACKKERNEL (SR9092): video steps whose stack was decoded and composited (the third and fourth slots).
    pub stacked: u64,
    pub mixes: Vec<(i64, u64)>, pub snd_runs: u64, pub xfades: u64, pub snd_refused: u64, pub snd_underruns: u64, pub snd_frames: u64, // NLE6MIXAUDIO (rmbp-ledger B953): the sound's runs, second sources opened and refused, underruns, frames played
    pub mix_fitted: u64, // STRIAHANDLEFIT (SR9117): mixed frames whose outgoing / lower layer was fitted to the incoming's size (file tail)
    pub layer: Option<u8>, pub layer_mixed: u64, pub layer_refused: u64, // STRIAKOPACITY (SR9013): this step's layer opacity (`schedule::step_opacity`), opacity ticks mixed and refused (file tail)
}

static NLE: crate::sync::Mutex<Option<EdlReport>> = crate::sync::Mutex::new(None);

/// The last EDL job's report (`None` before one ran to its end).
pub fn edl_report() -> Option<EdlReport> {
    NLE.lock().clone()
}

/// `(output tick, ordinal)` of the frames presented since the last start (utp1 pictures only).
pub fn shown() -> Vec<(i64, u32)> {
    PLAY.lock().shown.clone()
}

fn edl_task(arg: usize) {
    let jid = arg as u32;
    let paint = stack_paint();
    let (path, seek_ms, who) = match JOB.lock().as_ref() {
        Some(j) if j.jid == jid => (j.path.clone(), j.seek_ms, j.who.as_ref().map(Actor::again).map_err(|e| e.clone())),
        _ => return job_exit(jid, paint, "superseded", 0, 0),
    };
    serial_println!("[vplay] job run jid={} cpu={} wait_ms={} mode=edl", jid, crate::arch::percpu::this_cpu().cpu_index, now().saturating_sub(SPAWN_MS.load(Ordering::Acquire)));
    *NLE.lock() = None;
    let mut rep = EdlReport::default();
    let r = who.map_err(|e| ("read-refused", Some(e))).and_then(|a| edl_run(&a, jid, &path, seek_ms, &mut rep)); snd::close(&mut rep); let r = super::export::finish(jid, r); // NLE6EXPORT (rmbp-ledger B959): an Encode job's MP4 muxed and written once its sound closed (video/export.rs). NLE6MIXAUDIO (rmbp-ledger B953): every source closed, on every path (file tail)
    serial_println!(
        "[nle] job exit frames={} seeks={} runup={} gaps={} mixed={} mix_seeks={} refused={} mix_us_max={} swaps={} standin={}",
        rep.frames, rep.seeks, rep.runup, rep.gaps, rep.mixed, rep.mix_seeks, rep.mix_refused, rep.mix_us_max, rep.swaps, rep.stand_in_frames
    );
    let frames = rep.frames; layer_exit(&rep); fit_exit(&rep); // STRIAKOPACITY (SR9013): the opacity ticks' counts, only when nonzero (file tail); STRIAHANDLEFIT (SR9117): the fitted mix frames, only when nonzero (file tail)
    *NLE.lock() = Some(rep);
    let why = match r {
        Ok(()) => {
            if let Some(j) = JOB.lock().as_mut().filter(|j| j.jid == jid) {
                j.eos = true;
            }
            "eos"
        }
        Err((why, e)) => {
            if let (Some(e), Some(j)) = (e, JOB.lock().as_mut().filter(|j| j.jid == jid)) {
                serial_println!("[nle] refused edl={} why={} ({})", path, why, e);
                j.err = Some(e);
            }
            why
        }
    };
    job_exit(jid, paint, why, frames, 0)
}

/// The EDL job's body (see the section head). `Err((why, reason))`: `reason` is the Player's info line, `None` when the
/// job was superseded.
fn edl_run(mt: &Actor, jid: u32, path: &str, seek_ms: u64, rep: &mut EdlReport) -> Result<(), (&'static str, Option<String>)> {
    use timeline_core::Kind;
    let bytes = read_all_as(mt, path).map_err(|e| ("read-refused", Some(e)))?;
    let text = core::str::from_utf8(&bytes).map_err(|_| ("edl-refused", Some(String::from("the EDL is not UTF-8 text"))))?;
    let st = timeline_core::editor::EditorState::open(text, 25).map_err(|e| ("edl-refused", Some(alloc::format!("edl: {}", e))))?; let st = edit_seed(jid, path, st); // NLE6KEYS (rmbp-ledger B961): the Player's one editor state survives the job's restarts (file tail)
    let tl = &st.timeline;
    let dir = path.rfind('/').map(|i| &path[..i]).unwrap_or("");
    speed_note(tl); let mut reels = Reels { tb: tl.tb, reels: Vec::new(), titles: Vec::new(), seqs: Vec::new() }; // STRIAKSPEED (SR9012): a rated clip plays (video through src_at, audio at the effective rate); the SR829 refusal is gone, and with it STRIAKFREEZE's (SR9008) narrowed `rated_unheld` refusal // STRIAKTITLE (LEDGER SR9009): the titles beside the reels // STRIAKSEQ (LEDGER SR9065): none opened yet (file tail)
    for s in &tl.sources {
        if let Some(t) = &s.title { reels.titles.push((s.id, t.clone(), timeline_core::view::title_look(tl, s.id))); continue; } let Some(rp) = [".MP4", ".WEBM", ".MKV", ".WAV"].iter().map(|x| alloc::format!("{}/{}{}", dir, s.reel, x)).find(|p| mt.stat(p).is_ok()) else { // STRIAKTITLE (LEDGER SR9009): a title is no file: drawn by `title_card` (file tail)
            if seq_open(mt, &mut reels, dir, s)? { continue; } return Err(("reel-missing", Some(alloc::format!("no file for reel {} beside the EDL ({}/{}.MP4|.WEBM|.MKV|.WAV)", s.reel, dir, s.reel)))); // STRIAKSEQ (LEDGER SR9065): no movie file, a reel directory of numbered frames (file tail)
        };
        let mut d = { let b = read_all_as(mt, &rp).map_err(|e| ("read-refused", Some(e)))?; if demux_core::wav::is_wav(&b) { Demuxer::open_wav(b) } else { Demuxer::open(b) } }.map_err(|e| ("demux-refused", Some(alloc::format!("{}: {}", rp, e))))?; // STRIAWAVVALIDBITSNEXT (SR982): a WAV reel by its own door, the host editor's Media::open rule (Demuxer::open stays WAV-blind); snd plays its PCM track
        open_colour(&mut d, true); let v = d.video_track().and_then(|t| d.track_index(t.id).map(|i| (i, t.clone()))).map(|(i, t)| (i, t, origin(&d, i)));
        let a = d.audio_track().and_then(|t| d.track_index(t.id)).map(|i| (i, origin(&d, i)));
        serial_println!(
            "[nle] reel {} path={} codec={} frames={}",
            s.reel, rp, v.as_ref().map(|v| tok(&v.1.codec)).unwrap_or("none"), v.as_ref().map(|v| v.1.sample_count).unwrap_or(0)
        );
        reels.reels.push(Reel { id: s.id, d, v, a });
    }
    // NLE-GRADE-KERNEL BUILT by STRIAGRADENEXT (SR992): each step graded below, the outgoing side of a mix in edl_mix (edl_grade / edl_graded, file tail)
    let steps = timeline_core::schedule::schedule(tl, 0..tl.end_playing(), &reels); job_sched(jid, &steps); let steps = steps.map_err(|e| ("schedule-refused", Some(alloc::format!("schedule: {}", e))))?; // STRIAKTITLE (LEDGER SR9009): a titled source is scheduled (every frame its own key) and drawn by `title_card` (file tail) // STRIAKSTACKJOB (SR9207): the job keeps a typed verdict of its schedule, the band reads it (file tail) // STRIACLIPOFFMORE (SR9219): the programme's end
    rep.reels = reels.reels.len(); super::export::set_reels(jid, tl.reels_colour(|id| reels.get(id).and_then(|r| r.v.as_ref()).and_then(|v| v.1.colour))); super::export::set_extras(jid, demux_core::build::Mp4Extras { chapters: tl.chapter_starts(0..tl.end()), ..Default::default() }); // STRIAEXPORTCHAPTERSCLI (SR9136): the range's markers as the export file's chapters, handed whole (video/export.rs tail); EXPORTCOLOURPRIM (rmbp-ledger B979): the reels' one primaries / transfer pair, the export file's (video/export.rs)
    rep.clips = tl.tracks.iter().map(|t| t.clips.len()).sum();
    rep.steps = steps.len();
    serial_println!("[nle] open edl={} reels={} clips={} steps={}", path, rep.reels, rep.clips, rep.steps);
    let audio = steps.iter().filter(|s| s.kind == Kind::Audio).count();
    if audio > 0 && shuttle_sound(jid) { // STRIAKSHUTTLE (SR9061): Nx sound refused by name, the snd has no stretch (file tail)
        super::export::arm_audio(jid); snd::open(&reels, tl, seek_ms); // NLE6EXPORT (rmbp-ledger B959): an Encode job's sound into the export's offline capture (video/export.rs). NLE6MIXAUDIO (rmbp-ledger B953): the EDL's sound, one mixer source per audio track, the crossfade's second (file tail)
    }
    // the facts: the first scheduled video reel sizes the picture (and the gaps); the EDL's rate is the clock's
    let first = steps.iter().filter(|s| s.kind == Kind::Video).filter_map(|s| s.src).find(|id| reels.titles.iter().all(|t| t.0 != *id)).and_then(|id| reels.get(id)).and_then(|r| r.v.as_ref()); // STRIAKTITLE (LEDGER SR9009): a title sizes no frame
    let Some((fw, fh, codec)) = first.map(|v| (v.1.width, v.1.height, tok(&v.1.codec))).or_else(|| timeline_core::view::title_size(tl, &steps, |id| reels.get(id).and_then(|r| r.v.as_ref()).map(|v| (v.1.width, v.1.height)).filter(|&(w, h)| w > 0 && h > 0)).map(|(w, h)| (w, h, "title"))) .or_else(|| seq_facts(&steps, &reels)) else { // STRIAKTITLE (LEDGER SR9009): a title-only EDL sizes by timeline_core's `view::title_size` // STRIAKSEQ (LEDGER SR9065): a sequence reel sizes the picture too (file tail)
        return Err(("no-video", Some(String::from("the EDL cuts no video"))));
    };
    let out_ms = |t: i64| timeline_core::face::perform::out_ms(tl.tb, t); // STRIAUNITEDK (SR10259): the ONE stamp the seek door and the keys read back
    let vcount = steps.iter().filter(|s| s.kind == Kind::Video).count() as u64;
    let facts = Facts { codec, w: fw, h: fh, fps_x100: (tl.tb.den * 100 / tl.tb.num.max(1)) as u32, dur_ms: out_ms(tl.end_playing()), frames: vcount, audio: "none", audio_ok: false }; // STRIACLIPOFFMORE (SR9219): the programme's end
    match JOB.lock().as_mut().filter(|j| j.jid == jid) {
        Some(j) => j.facts = Some(facts),
        None => return Err(("superseded", None)),
    }
    let mut run: Option<EdlRun> = None;
    let mut stack: [Option<EdlRun>; timeline_core::schedule::STACK_UNDER] = Default::default(); let mut mix: Option<EdlRun> = None; let holds = timeline_core::held_ticks(&steps); let mut held: Option<EdlHeld> = None; let mut seen = timeline_core::Crop::NONE; // STRIAKCROP (SR9010): the crop last named on the wire. STRIASTACKKERNEL (SR9092): the third and fourth decoder slots, one per stack layer. NLE6MIX (B899): a transition's outgoing run, the second decoder slot. STRIAKFREEZE (SR9008): the steps whose picture the next repeats (file tail)
    for s in steps.iter().filter(|s| s.kind == Kind::Video) {
        let pts_ms = out_ms(s.out_t);
        if rep.plan.len() < SHOWN_CAP {
            rep.plan.push((s.out_t, s.src.map(|id| (id.0, s.src_t)), s.seek.is_some()));
        }
        timeline_core::vmix::hand_stack(s, &mut run, &mut mix, &mut stack, |x| x.src); rep.mix_what = mix_what(tl, s); rep.layer = timeline_core::schedule::step_opacity(tl, s); let refused = edl_take(s, &mut run, &mut mix, fw as usize, fh as usize).err(); // STRIASTACKKERNEL (SR9092): a layer that changes slot keeps its run (timeline_core's one run handoff); STRIASTACK (SR9066). STRIAOPACITYNEXT (SR993): an opacity tick's refusal names opacity (file tail) // STRIAKOPACITY (SR9013): the step's layer opacity names its mix on the wire (file tail)
        let mut frame = match s.src {
            None => {
                if s.vmix.is_none() {
                    rep.gaps += 1; // a to-black step's black is mixed below (NLE6MIX)
                }
                Frame { pts_ms, w: fw as usize, h: fh as usize, px: alloc::vec![0; fw as usize * fh as usize].into(), ord: None }
            }
            Some(id) if seq_skip(&reels, id, pts_ms, seek_ms, &mut run) => Frame { pts_ms, w: fw as usize, h: fh as usize, px: alloc::vec![0; fw as usize * fh as usize].into(), ord: None }, Some(id) => { // STRIAKSEQSOUND (LEDGER SR9103): a sequence step before the seek is not read or decoded, it is never shown (file tail)
                let live = run.as_ref().map(|x| x.src); let (w, h, px, ord) = match title_card(&reels, id, fw as usize, fh as usize, &mut run) { Some(c) => c, None => match edl_held(&held, live, s, id) { Some(f) => f, None => edl_keep(&mut held, &holds, s, id, edl_rated(&reels, tl, &mut run, s, id, rep)?) } }; // STRIAKFREEZE (SR9008): a hold's repeat shows the held picture, no decode (file tail); STRIAKSPEED (SR9012): held or decoded forward to the step's source tick through THE edl_frame (file tail); STRIAKTITLE (LEDGER SR9009): a title's frame is its card (file tail)
                coded(rep, s.out_t, ord, &px); let px = edl_grade(tl.grade_at(s.track, s.out_t, false), px); Frame { pts_ms, w, h, px, ord: ord.map(|n| (s.out_t, n)) } // STRIAGRADENEXT (SR992): the clip's grade after the coded witness (file tail)
            }
        };
        crop_own(&reels, tl, s, &mut frame, &mut seen); match (s.vmix, refused) {
            (Some(_), Some(why)) => edl_refuse(rep, &why),
            (Some(m), None) => edl_mix(&reels, tl.tb, s.out_t, m, tl.grade_at(s.track, s.out_t, true), edl_out_slow(tl, s, m), &mut frame, &mut mix, (s, &mut stack), rep, (tl, s), out_crop(tl, s, &m) , m.src.map_or(timeline_core::SizePolicy::Letterbox, |o| tl.reel_fit(o, false)))?, // STRIAGRADENEXT (SR992): the outgoing clip's grade (file tail) // STRIAKXFORM (LEDGER SR9011): the step, for its placement // STRIASTACKKERNEL (SR9092): the stack under the mixed layer // STRIAHANDLEFIT (SR9117): the outgoing reel's fit, by the rule lifted from the host // STRIAKRATED (SR9179): whether the outgoing holds (a clip slower than 1x, file tail)
            (None, _) => {}
        }
        if pts_ms < seek_ms {
            continue; // a Player seek: the steps before it decoded unseen (job_task's rule)
        }
        if let super::export::Sink::Encode = super::export::sink(jid) { export_frame(jid, tl.tb, vcount, &frame, s.src.and_then(|id| tl.source(id)).map_or(timeline_core::SizePolicy::Letterbox, |r| r.size_policy)).map_err(|e| ("encode-refused", Some(e)))?; rep.frames += 1; snd::tick(jid); crate::arch::sched::yield_now(); continue; } face_preview(seek_ms, rep, s.out_t, &frame); thumbs_wait(jid, path, &reels, tl, fw, fh); room(jid).map_err(|why| (why, None))?; // STRIAKTHUMBS (LEDGER SR9019): a full queue's idle time decodes the band's wanted stills (file tail). NLE6EXPORT (rmbp-ledger B959): the Encode sink — the step's frame to the exporter, not the queue (video/export.rs). NLE6MIXFACE (rmbp-ledger B957): the first frame a Player seek shows (file tail)
        {
            let mut g = JOB.lock();
            let Some(j) = g.as_mut().filter(|j| j.jid == jid) else { return Err(("superseded", None)) };
            j.queue.push_back(frame);
            rep.frames += 1;
            j.decoded = rep.frames;
        }
        snd::tick(jid); crate::arch::sched::yield_now(); // NLE6MIXAUDIO (rmbp-ledger B953): the sound, once per step (file tail)
    }
    super::export::sound_tail(jid); snd::drain(jid); Ok(()) // NLE6EXPORTSTREAMPCM (rmbp-ledger B976): an Encode job's capture window lifted after its last picture (video/export.rs). NLE6MIXAUDIO (rmbp-ledger B953): the sound plays out after the last picture, bounded (file tail)
}

// ── NLE6MIX (rmbp-ledger B899): the transition mix on the EDL job — the second run, the ONE mix fn, the refusal ─────────

/// One decode run of the EDL job: a reel's video samples from a keyframe on, and the decoder reading them.
struct EdlRun {
    src: timeline_core::SourceId,
    reads: Vec<demux_core::SampleRead>,
    pos: usize,
    pic: Pic,
    at: i64, // STRIAKSPEED (SR9012): the source tick of the last picture this run returned (`edl_rated`, file tail)
    last: Option<(usize, usize, Vec<u32>, Option<u32>)>, // STRIAKSPEED (SR9012): that picture, kept only under a clip slower than 1x (the hold)
    /// STRIAKREVERSE (SR9095): a BACKWARD run's last pictures (timeline_core's `BACK_CACHE`), served newest first ([`edl_back`]).
    back: VecDeque<BackPic>,
    /// STRIAKREVERSE (SR9095): the source tick this run served last.
    last_t: i64,
}

/// The ONE open-or-continue fn (Stria's `vid_frame` shape), for a step's own source and a transition's outgoing alike:
/// a `seek`, or a run on another source (or none), opens `slot` at the keyframe (`Demuxer::samples_from`; the run-up is
/// decoded unseen); otherwise the run decodes on. Returns the picture `(w, h, 0RGB, utp1 ordinal)`.
#[allow(clippy::too_many_arguments)]
fn edl_frame(
    reels: &Reels,
    tb: timeline_core::Timebase,
    slot: &mut Option<EdlRun>,
    id: timeline_core::SourceId,
    src_t: i64,
    seek: bool,
    rep: &mut EdlReport,
    outgoing: bool,
) -> Result<(usize, usize, Px, Option<u32>), (&'static str, Option<String>)> {
    if let Some(f) = seq_frame(reels, id, src_t, slot) { return f; } if let Some(p) = edl_back(reels, tb, slot, id, src_t, seek, rep)? { return Ok(p); } let r = reels.get(id).ok_or_else(|| ("reel-missing", Some(alloc::format!("no reel for source {}", id.0))))?; // STRIAKSEQ (LEDGER SR9065): a sequence step reads and decodes its one file (file tail) // STRIAKREVERSE (SR9095): a run stepping backwards is served from its back cache (file tail)
    let (ti, vt, o) = r.v.as_ref().ok_or_else(|| ("no-video", Some(alloc::format!("reel {} has no video stream", id.0))))?;
    if seek || slot.as_ref().map(|x| x.src) != Some(id) {
        let reads: Vec<demux_core::SampleRead> = r.d.samples_from(*ti, o + tb.to_ns(src_t)).collect();
        let pic = Pic::open(vt, tb.to_ns(src_t)); rep.swaps += pic.on_stand_in() as u64; // SWAPBACKVPLAY (rmbp-ledger B956): a fresh decoder per run (the kernel's reseed), else the open-time stand-in
        *slot = Some(EdlRun { src: id, reads, pos: 0, pic, at: src_t - 1, last: None, back: VecDeque::new(), last_t: src_t }); // STRIAKSPEED (SR9012): the run's first picture is source tick src_t
        if outgoing {
            rep.mix_seeks += 1;
        } else {
            rep.seeks += 1;
        }
    }
    let Some(x) = slot.as_mut() else { return Err(("superseded", None)) };
    loop {
        let Some(rd) = x.reads.get(x.pos).copied() else {
            return Err(("reel-short", Some(alloc::format!("reel {} ran out at source tick {}", id.0, src_t))));
        };
        x.pos += 1;
        if rd.skip {
            continue; // LEADSKIP: a leading picture the run's keyframe cannot decode
        }
        let pk = r.d.packet_at(&rd.sample);
        let ord = x.pic.ordinal(&pk.data);
        let out = x.pic.decode_swap(vt, &pk.data, rd.sample.pts, rd.sample.keyframe); rep.swaps += matches!(out, Ok((_, Some(Swap::ToStandIn)))) as u64; // SWAPBACKVPLAY (rmbp-ledger B956): Stria's swap rule
        match out.map(|r| r.0) {
            Ok(Some(_)) if rd.preroll => rep.runup += 1,
            Ok(Some((w, h, px))) => {
                rep.stand_in_frames += x.pic.on_stand_in() as u64;
                x.at += 1; return Ok((w, h, px, ord)); // STRIAKSPEED (SR9012): one picture = one source tick (`edl_rated`, file tail)
            }
            Ok(None) => {}
            Err(e) => return Err(("decode-refused", Some(e))),
        }
    }
}

/// timeline_core's ONE outgoing-run rule (`vmix::take_outgoing`, Stria's too) over the job's two runs; when the live run
/// becomes the outgoing (two decoders now coexist) the heap is asked first, and a refusal drops it (`Err(why)`).
fn edl_take(s: &timeline_core::schedule::Step, run: &mut Option<EdlRun>, mix: &mut Option<EdlRun>, w: usize, h: usize) -> Result<(), String> {
    if edl_hand_on(s, run, mix) | timeline_core::vmix::take_outgoing(s, run, mix, |x| x.src) { // STRIAKSTACKJOB (SR9207): the runs moved through the one hand-on rule first; room asked when either put a different run in the mix slot (file tail)
        if let Err(why) = slot_room(w, h) {
            *mix = None;
            return Err(why);
        }
    }
    Ok(())
}

/// Mix `frame` (the step's own picture, or the to-black's black) with the outgoing source's frame at `m.src_t` (opaque
/// black for a transition from black) through timeline_core's ONE `vmix::mix_step`; the mixed RGBA's FNV-1a 64 is kept
/// for the witness. A slot the heap or the decoder registry cannot give, or a size the mix cannot pair, is refused by
/// name (the incoming shows); any other error ends the job as the step's own would.
#[allow(clippy::too_many_arguments)]
fn edl_mix(
    reels: &Reels,
    tb: timeline_core::Timebase,
    out_t: i64,
    m: timeline_core::schedule::VideoMix, og: timeline_core::Grade, slow: bool, // STRIAGRADENEXT (SR992): the outgoing clip's grade (file tail) // STRIAKRATED (SR9179): the outgoing is a clip slower than 1x (its picture holds)
    frame: &mut Frame,
    mix: &mut Option<EdlRun>,
    stack: (&timeline_core::schedule::Step, &mut [Option<EdlRun>; timeline_core::schedule::STACK_UNDER]), // STRIASTACKKERNEL (SR9092): the step and its stack slots
    rep: &mut EdlReport, at: (&timeline_core::Timeline, &timeline_core::schedule::Step), // STRIAKXFORM (LEDGER SR9011): the step, for its placement (timeline_core `Timeline::place_step`)
    oc: (timeline_core::Crop, timeline_core::SizePolicy),
    fit: timeline_core::SizePolicy, // STRIAHANDLEFIT (SR9117): the outgoing reel's policy the mix fits it by (file tail)
) -> Result<(), (&'static str, Option<String>)> {
    let t0 = crate::hidstall::now_us();
    let (w, h) = (frame.w, frame.h);
    let mut a = match m.src {
        None => [0u8, 0, 0, 255].repeat(w * h), // NLE3c: from black, the outgoing is opaque black
        Some(o) => {
            if m.seek.is_some() || mix.as_ref().map(|x| x.src) != Some(o) {
                if let Err(why) = slot_room_out(reels, o, w, h) { // STRIAHANDLEFIT (SR9117): a larger outgoing sized by itself (file tail)
                    edl_refuse(rep, &why);
                    return Ok(());
                }
            }
            match title_card(reels, o, w, h, mix).map(Ok).unwrap_or_else(|| edl_tick(reels, tb, mix, o, m.src_t, m.seek.is_some(), slow, true, rep)) { // STRIAKTITLE (LEDGER SR9009): a title as the outgoing is its card (file tail) // STRIAKRATED (SR9179): the outgoing's handle at its rate, held or decoded forward through THE edl_frame (file tail)
                Ok((ow, oh, px, _)) if (ow, oh) == (w, h) => { let g = edl_grade(og, px); unpack(crop_rgb(g.rgb(), w, h, oc.0, oc.1).as_deref().unwrap_or(g.rgb())) } // STRIAGRADENEXT (SR992): the outgoing frame graded, from-black stays black (file tail) // STRIAKCROP (SR9010): the outgoing through its clip's crop (file tail); keeper fold SR10233: graded THEN cropped, the incoming's and the host's order, so a crop's bars stay black through the dissolve
                Ok((ow, oh, px, _)) if ow * oh > 0 && px.rgb().len() == ow * oh => mix_fit(rep, o, &px, ow, oh, w, h, fit), // STRIAHANDLEFIT (SR9117): another size fitted, not refused (file tail)
                Ok((ow, oh, _, _)) => {
                    *mix = None;
                    edl_refuse(rep, &alloc::format!("size {}x{} != {}x{}", ow, oh, w, h));
                    return Ok(());
                }
                Err(("codec-refused", e)) => {
                    *mix = None;
                    edl_refuse(rep, &alloc::format!("codec: {}", e.unwrap_or_default()));
                    return Ok(());
                }
                Err(e) => return Err(e),
            }
        }
    };
    edl_stack(reels, tb, stack.0, stack.1, &mut a, w, h, rep)?; let b = unpack(frame.px.rgb()); // STRIASTACKKERNEL (SR9092): the outgoing composited over the stack under it (file tail)
    let placed = at.0.place_step(at.1, a.as_chunks::<4>().0, b.as_chunks::<4>().0, w, h); match placed { Some(p) => a = p.into_flattened(), None => timeline_core::vmix::mix_step(m.kind, m.t, &mut a, &b, w as u32, h as u32) } // STRIAKXFORM (LEDGER SR9011): a placed step is placed over its lower frame (picture in picture), not mixed whole
    let sum = frame_fnv_rgba(&a);
    if rep.mixes.len() < SHOWN_CAP {
        rep.mixes.push((out_t, sum));
    }
    frame.px = pack(&a).into();
    rep.mixed += 1; rep.layer_mixed += rep.layer.is_some() as u64; // STRIAKOPACITY (SR9013): an opacity tick mixed (file tail)
    rep.mix_us_max = rep.mix_us_max.max(crate::hidstall::now_us().saturating_sub(t0));
    Ok(())
}

/// Room for a second decoder slot of a `w x h` picture: its frames and the mix's two RGBA buffers (`need` = 16 B a
/// pixel), granted while the free heap holds twice that.
fn slot_room(w: usize, h: usize) -> Result<(), String> {
    let (lo, hi) = crate::allocator::heap_bounds();
    let free = hi.saturating_sub(lo).saturating_sub(crate::allocator::heap_used());
    let need = w * h * 16;
    if free < 2 * need {
        return Err(alloc::format!("heap free_kb={} need_kb={}", free / 1024, need / 1024));
    }
    Ok(())
}

/// A refused second slot: counted, and named on the wire for the first four.
fn edl_refuse(rep: &mut EdlReport, why: &str) {
    rep.mix_refused += 1; rep.layer_refused += rep.layer.is_some() as u64; // STRIAKOPACITY (SR9013): an opacity tick refused (file tail)
    if rep.mix_refused <= 4 {
        let (what, tail) = refuse_words(rep.mix_what); if !layer_refused_line(rep, why) { serial_println!("[vplay] {}: second decoder slot refused ({}){}", what, why, tail); } // STRIAOPACITYNEXT (SR993): `opacity` for an opacity tick, the transition line unchanged (file tail); STRIAKOPACITY (SR9013): an opacity tick's refusal names its layer (file tail)
    }
}

/// [`pack`]'s inverse: 0RGB -> straight RGBA, opaque (the mix fn's pixel form).
fn unpack(px: &[u32]) -> Vec<u8> {
    let mut v = Vec::with_capacity(px.len() * 4);
    for p in px {
        v.extend_from_slice(&[(p >> 16) as u8, (p >> 8) as u8, *p as u8, 255]);
    }
    v
}

// ── KERNELCOLOUR (rmbp-ledger B952): the open's colour and the picture -> RGBA conversion, Stria's own ────────────────────
// handlers.md §5 NLEPROBE-HDR's KERNEL-COLOUR. An open (`job_task`, `poster_task`, each EDL reel) fills the video track's
// `Track::colour` as Stria's opens do: the container's statement (MP4 `colr`, Matroska `Colour`, read by demux_core at open)
// wins, and the bitstream's (AV1: `av1_core::image::stream_codes`, the av1C configOBUs else the first sample's in-band header, AV1INBANDCOLOUR SR366, mapped by `demux_core::colour::Colour::from_av1`, the
// one mapping gneiss_pal's `colour_of` calls too) fills its gaps through demux_core's one merge, `Demuxer::fill_colour`.
// Each picture then converts through yuv_core's ONE `pick` (the H.273 matrix, else the size default: BT.601 below 1280x720,
// BT.709 at it; full range only when stated) and ONE `to_rgba`: VP8 with nearest chroma (Stria's I420 path,
// `Frame::to_rgba_colour`, so the two agree byte for byte), AV1 with bilinear chroma (Stria's `Av1Decoder` upsampling).
// Wire: `[vplay] colour matrix=<n> range=<limited|full> src=<container|bitstream|default>`, once per vp8 / av1 open on the
// job (the poster is silent); `<n>` is the track's stated code, 2 when none (then the size default converts).

/// Coded pictures whose FNV the EDL report keeps (`tests nle` reads the colour witness from them).
const CODED_CAP: usize = 16;

/// An open's colour: the bitstream's fills what the container did not say ([`Demuxer::fill_colour`]); with `log`, the line.
fn open_colour(d: &mut Demuxer, log: bool) {
    let said = d.video_track().and_then(|t| t.colour).is_some_and(|c| c.matrix != 2);
    d.fill_colour(bitstream_colour);
    let Some(t) = d.video_track().filter(|t| log && matches!(t.codec, Codec::Vp8 | Codec::Av1)) else { return };
    let stated = t.colour.map(|c| c.matrix).filter(|m| *m != 2);
    let (_, full) = yuv_core::pick(stated, t.colour.and_then(|c| c.full_range), t.width, t.height);
    let src = if said { "container" } else if stated.is_some() { "bitstream" } else { "default" };
    serial_println!("[vplay] colour matrix={} range={} src={}", stated.unwrap_or(2), if full { "full" } else { "limited" }, src);
}

/// The bitstream's colour of a video track (what `fill_colour` takes, with the track's first sample): AV1 through the one reading and mapping; VP8 states none.
fn bitstream_colour(t: &demux_core::Track, first: &[u8]) -> Option<Colour> {
    match t.codec {
        Codec::Av1 => av1_core::image::stream_codes(&t.config, first).map(|(c, l, m)| Colour::from_av1(c, l, m)),
        _ => None,
    }
}

/// A VP8 picture -> RGBA by the track's colour: 8-bit 4:2:0, nearest chroma (Stria's `Pixels::I420` path).
fn colour_rgba_vp8(y: &vp8_core::Yuv420, c: Option<Colour>) -> Vec<u8> {
    let (p, m) = vp8_picture(y, c); // KERNELSCALECONVERT (B971): the one pick + Picture, shared with the shown rows (file tail)
    let mut out = alloc::vec![0u8; p.w * p.h * 4];
    yuv_core::to_rgba(&p, m, yuv_core::Chroma::Nearest, false, &mut out);
    out
}

/// An AV1 picture -> RGBA by the track's colour: av1_core's own `picture` (any depth, any subsampling) with the pick's
/// range, bilinear chroma (Stria's `Av1Decoder`).
fn colour_rgba_av1(planes: &av1_core::image::Planes, c: Option<Colour>) -> Vec<u8> {
    let (p, m) = av1_picture(planes, c); // KERNELSCALECONVERT (B971): the one pick + Picture, shared with the shown rows (file tail)
    let mut out = alloc::vec![0u8; p.w * p.h * 4];
    yuv_core::to_rgba(&p, m, yuv_core::Chroma::Bilinear, false, &mut out);
    out
}

/// The EDL report's coded-picture witness: a picture with no utp1 ordinal, while fewer than [`CODED_CAP`] are kept.
fn coded(rep: &mut EdlReport, out_t: i64, ord: Option<u32>, px: &Px) {
    if ord.is_none() && rep.coded.len() < CODED_CAP {
        rep.coded.push((out_t, frame_fnv_rgba(&unpack(px.rgb())))); // KERNELSCALECONVERT (B971): converted (and cached) only when hashed
    }
}

/// FNV-1a 64 of straight RGBA (the mix witness and the coded witness hash the same bytes).
fn frame_fnv_rgba(rgba: &[u8]) -> u64 {
    rgba.iter().fold(crate::video::strip::FNV_BASIS, |acc, x| crate::video::strip::fnv1a(acc, *x))
}

// ── NLE6MIXAUDIO (rmbp-ledger B953): the EDL job's sound — one mixer source per audio track, the crossfade's second ──────
// `snd::open` takes timeline_core's audio runs (`schedule::audio_runs`, the runs Stria's `mix_run` renders) and opens ONE
// mixer source per audio track (`nle`, the format of the track's first playable reel, PCM16 into the mixer's own
// converter). `snd::tick` (from the job's waits: `room`, and once per video step) writes every source as far as its ring
// takes, run by run: a layer's reel through audio_core's ONE door (`container::open_demuxed`, its PCM door included; a
// `seek` or another source reopens it, a jump forward within it skips), a track with no layer as silence (the clock), each
// run's gain a mixer RAMP between its edges (`Layer.env` x `gain_cdb` through `audio_core::ramp::layer_q8`, set before the
// run's first frame is written; the mixer interpolates per frame through `audio_core::ramp::at`). A crossfade run's UNDER
// layer (timeline_core's `AudioRun::under`, Stria's slot rule) plays on a SECOND source, opened when the top source reaches
// the span and `mixer::align`ed to it (its first frame mixes with the top's), ended at the first run without one and
// closed once drained; a source the mixer refuses is named, `[nle] audio crossfade: second source refused (<why>)`, and that
// span is a cut (the incoming at its clip gain). `snd::drain` plays the rest out after the last picture (it gives up after
// `STALL_MS` without progress: no sink); `snd::close` closes every source and prints `[nle] audio exit runs=<n> xfades=<n>
// refused=<n> underruns=<n> frames=<n>`. A Player seek starts every run's sound at the seek (its ramp entered part-way).
// The EDL's clock stays the wall. Lock: `SND` (the job task's) then the mixer's; nothing under the mixer takes `SND`. The
// image without an audio module (`uvc` / `hda-tone` off) carries the silent twin below.
#[cfg(any(feature = "uvc", feature = "hda-tone"))]
mod snd {
    use super::{EdlReport, Reels, GEN};
    use crate::video::export::bus as mixer; // NLE6EXPORT (rmbp-ledger B959): the live mixer, or the export's offline Mix when an Encode job armed it (video/export.rs `bus`)
    use alloc::vec::Vec;
    use audio_core::AudioDecoder;
    use core::sync::atomic::Ordering;
    use timeline_core::schedule::{AudioRun, ENV_ONE};
    use timeline_core::{SourceId, Timebase};

    /// Frames a slot makes per step before offering them to the mixer.
    const CHUNK: u64 = 1024;
    /// The drain gives up after this long with no byte taken and no frame played (no sink).
    const STALL_MS: u64 = 3_000;

    /// A layer's decoder: its reel's sound from source frame `pos` on.
    struct Aud {
        src: SourceId,
        dec: audio_core::Decoder,
        pos: u64,
        q: u32, // STRIAKSPEED (SR9012): the speed this stream plays at (Q16.16, `AudioRun::layer_rate`)
        rs: Option<audio_core::resample::Sinc>, // STRIAKSPEED (SR9012): a rated stream's converter to the effective rate (None at 1x)
    }

    /// One mixer source of an audio track: its top layer, or a crossfade's under layer (`under`).
    struct Slot {
        track: usize,
        under: bool,
        id: u32,
        rate: u32,
        ch: u8,
        aud: Option<Aud>,
        /// The run being written, the frames of it written (slot rate), its setup done, a layer plays in it.
        ri: usize,
        off: u64,
        set: bool,
        play: bool,
        /// Bytes made, not yet taken by the mixer.
        pend: Vec<u8>,
        /// Top only: this span's second source was opened (`span`) or refused (`cut`: the span is a cut).
        span: bool,
        cut: bool,
        done: bool, pan_w: [i64; 2], pan_to_w: [i64; 2], cnt: u64, // STRIAKPANPOINT (SR9134): the factor at the run's end edge and the run's frames (file tail); STRIAKPAN (LEDGER SR9015): the playing layer's per-channel pan factor (Q16, timeline_core's pan_mix_q16)
        meter_gain: (i64, i64, u64), // STRIAKMETER (SR9058): the run's mixer ramp `(e0, e1, cnt)` (Q8), so the level meter reads what the mixer plays (file tail)
        /// STRIAKREVERSE (SR9095): a reversed run's frames read forward, not yet served (served from the tail, reversed).
        rev: Option<Vec<i32>>,
    }

    /// A reel's sound: its demuxer share when audio_core plays its audio track, and the track's format.
    struct ReelSnd {
        id: SourceId,
        d: Option<demux_core::Demuxer>,
        rate: u32,
        ch: u8,
    }

    struct Snd {
        q: Vec<Vec<u32>>, // STRIAKSPEED (SR9012): per run, per layer, the speed it plays at (`rated_q`, the tail of this module)
        runs: Vec<AudioRun>,
        /// STRIAKREVERSE (SR9095): every reversed layer: (run, layer, its lowest source tick) ([`rev_layers`]).
        back: Vec<(usize, usize, i64)>,
        tb: Timebase,
        reels: Vec<ReelSnd>,
        slots: Vec<Slot>,
        /// Ended second sources, closed once drained.
        retiring: Vec<u32>,
        skip_ms: u64,
        xfades: u64,
        refused: u64,
        underruns: u64,
        frames: u64,
        /// The last time the mixer took a byte.
        took_ms: u64,
        said: u32,
    }

    static SND: crate::sync::Mutex<Option<Snd>> = crate::sync::Mutex::new(None);

    /// Frames at `rate` before timeline tick `t`.
    fn frames(tb: Timebase, t: i64, rate: u32) -> u64 {
        (tb.to_ns(t).max(0) as u128 * rate as u128 / 1_000_000_000) as u64
    }

    fn slot(track: usize, under: bool, id: u32, rate: u32, ch: u8, ri: usize) -> Slot {
        Slot { track, under, id, rate, ch, aud: None, ri, off: 0, set: false, play: false, pend: Vec::new(), span: false, cut: false, done: false, pan_w: [65536; 2], pan_to_w: [65536; 2], cnt: 0, meter_gain: (0, 0, 0) , rev: None }
    }

    /// The EDL's sound (see the section head); a refusal leaves the pictures playing silent.
    pub fn open(reels: &Reels, tl: &timeline_core::Timeline, seek_ms: u64) {
        *SND.lock() = None; super::meter_open(); // STRIAKMETER (SR9058): the meters start from silence at a seek / restart (file tail)
        let runs = match timeline_core::schedule::audio_runs(tl, 0..tl.end_playing(), reels) { // STRIACLIPOFFMORE (SR9219): the programme's end
            Ok(r) => r,
            Err(e) => {
                serial_println!("[nle] audio refused (schedule: {})", e);
                return;
            }
        };
        let rs: Vec<ReelSnd> = reels
            .reels
            .iter()
            .map(|r| {
                let t = r.a.map(|(i, _)| r.d.tracks()[i].clone());
                let ok = t.as_ref().is_some_and(|t| audio_core::container::plays(r.d.format(), &t.codec));
                let (rate, ch) = t.as_ref().map(|t| (t.sample_rate, t.channels.min(255) as u8)).unwrap_or((0, 0));
                ReelSnd { id: r.id, d: if ok { Some(r.d.share()) } else { None }, rate, ch }
            })
            .collect();
        let mut tracks: Vec<usize> = runs.iter().flat_map(|r| r.layers.iter().map(|l| l.track)).collect();
        tracks.sort_unstable();
        tracks.dedup();
        let mut slots = Vec::new();
        for t in tracks {
            let first = runs.iter().flat_map(|r| r.layers.iter()).filter(|l| l.track == t).find_map(|l| rs.iter().find(|r| r.id == l.src && r.d.is_some()));
            let Some(r) = first else {
                serial_println!("[nle] audio refused (track {}: no reel sound audio_core plays)", t);
                continue;
            };
            match mixer::open_fmt("nle", r.rate, r.ch, 16, 0) {
                Ok(id) => slots.push(slot(t, false, id, r.rate, r.ch, 0)),
                Err(why) => serial_println!("[nle] audio refused (track {}: {})", t, why),
            }
        }
        if slots.is_empty() {
            return;
        }
        *SND.lock() = Some(Snd {
            back: rev_layers(tl, &runs),
            q: rated_q(&runs, tl), runs, // STRIAKSPEED (SR9012): every layer's speed through timeline_core's `AudioRun::layer_rate`
            tb: tl.tb,
            reels: rs,
            slots,
            retiring: Vec::new(),
            skip_ms: seek_ms,
            xfades: 0,
            refused: 0,
            underruns: 0,
            frames: 0,
            took_ms: crate::arch::ms(),
            said: 0,
        });
    }

    /// Write every source as far as the mixer takes (never waits); true while something is left to write.
    pub fn tick(jid: u32) -> bool {
        if GEN.load(Ordering::Acquire) != jid {
            return false;
        }
        match SND.lock().as_mut() {
            Some(s) => s.pass(),
            None => false,
        }
    }

    /// After the last picture: write the rest and let it play out; bounded by `STALL_MS` without progress.
    pub fn drain(jid: u32) {
        let mut mark = (crate::arch::ms(), u64::MAX);
        loop {
            if GEN.load(Ordering::Acquire) != jid {
                return;
            }
            let (busy, m) = match SND.lock().as_mut() {
                None => return,
                Some(s) => {
                    let left = s.pass();
                    let tops: Vec<u32> = s.slots.iter().filter(|x| !x.under).map(|x| x.id).collect();
                    let mut played = 0u64;
                    let mut playing = false;
                    for id in tops {
                        if let Some(p) = mixer::state(id) {
                            played += p.played;
                            playing |= !p.drained;
                        }
                    }
                    (left || playing || !s.retiring.is_empty(), played.wrapping_add(s.took_ms))
                }
            };
            if !busy {
                return;
            }
            let now = crate::arch::ms();
            if m != mark.1 {
                mark = (now, m);
            } else if now.saturating_sub(mark.0) > STALL_MS {
                serial_println!("[nle] audio drain stalled ms={} (no sink plays the mixer)", STALL_MS);
                return;
            }
            crate::arch::sched::sleep_ms(2);
        }
    }

    /// Close every source (on every path of the job) and fold the account into the report.
    pub fn close(rep: &mut EdlReport) {
        super::meter_open(); let Some(mut s) = SND.lock().take() else { return }; // STRIAKMETER (SR9058): no readings once the sound is gone (file tail)
        let mut ids: Vec<u32> = s.slots.iter().filter(|x| !x.under || !x.done).map(|x| x.id).collect();
        ids.extend(s.retiring.iter().copied());
        for id in ids {
            if let Some(p) = mixer::close(id) {
                s.underruns += p.underruns as u64;
                s.frames += p.played;
            }
        }
        rep.snd_runs = s.runs.len() as u64;
        rep.xfades = s.xfades;
        rep.snd_refused = s.refused;
        rep.snd_underruns = s.underruns;
        rep.snd_frames = s.frames;
        serial_println!("[nle] audio exit runs={} xfades={} refused={} underruns={} frames={}", rep.snd_runs, s.xfades, s.refused, s.underruns, s.frames);
    }

    impl Snd {
        fn pass(&mut self) -> bool {
            self.reap();
            let mut left = false;
            let mut i = 0;
            while i < self.slots.len() {
                left |= self.feed(i); // a top slot may push its span's second source: fed in this pass too
                i += 1;
            }
            left
        }

        /// Close the ended second sources the sink has played out.
        fn reap(&mut self) {
            let mut k = 0;
            while k < self.retiring.len() {
                let id = self.retiring[k];
                if mixer::state(id).is_none_or(|p| p.drained) {
                    if let Some(p) = mixer::close(id) {
                        self.underruns += p.underruns as u64;
                        self.frames += p.played;
                    }
                    self.retiring.swap_remove(k);
                } else {
                    k += 1;
                }
            }
        }

        /// Slot `i`'s writes, run by run, until the mixer's ring is full; true while it has more to write.
        fn feed(&mut self, i: usize) -> bool {
            loop {
                {
                    let sl = &mut self.slots[i];
                    if sl.done {
                        return false;
                    }
                    if !sl.pend.is_empty() {
                        let took = mixer::write(sl.id, &sl.pend);
                        sl.pend.drain(..took.min(sl.pend.len()));
                        if took > 0 {
                            self.took_ms = crate::arch::ms();
                        }
                        if !self.slots[i].pend.is_empty() {
                            return true;
                        }
                    }
                }
                let Some((out_t, len)) = self.runs.get(self.slots[i].ri).map(|r| (r.out_t, r.len)) else {
                    return self.finish(i);
                };
                let rate = self.slots[i].rate;
                let start = frames(self.tb, out_t, rate);
                let cnt = frames(self.tb, out_t + len, rate).saturating_sub(start);
                let opened = self.slots.len();
                if !self.slots[i].set && !self.setup(i, start, cnt) {
                    return false; // a second source whose span ended
                }
                if self.slots.len() > opened {
                    return true; // the span's second source is fed next in this pass, before the top writes on (its pad holds)
                }
                let sl = &mut self.slots[i];
                if sl.off >= cnt {
                    sl.ri += 1;
                    sl.off = 0;
                    sl.set = false;
                    continue;
                }
                let k = (cnt - sl.off).min(CHUNK);
                make(sl, k);
                sl.off += k;
            }
        }

        /// Every run written: the source ends (what it holds plays out); a second source is closed once drained.
        fn finish(&mut self, i: usize) -> bool {
            let (id, under) = (self.slots[i].id, self.slots[i].under);
            mixer::end(id);
            self.slots[i].done = true;
            if under {
                self.retiring.push(id);
            }
            false
        }

        /// Run `ri`'s setup on slot `i` (written from frame `s0`, the Player's seek): the layer it plays (none = silence),
        /// its gain ramp, its decoder; the top slot opens the span's second source. False: a second source's span ended.
        fn setup(&mut self, i: usize, start: u64, cnt: u64) -> bool {
            let run = self.runs[self.slots[i].ri].clone();
            let (track, under, rate, id) = (self.slots[i].track, self.slots[i].under, self.slots[i].rate, self.slots[i].id);
            let li = (0..run.layers.len()).find(|&li| run.layers[li].track == track && run.under(li) == under);
            if under && li.is_none() {
                mixer::end(id);
                self.slots[i].done = true;
                self.retiring.push(id);
                return false;
            }
            let s0 = (self.skip_ms * rate as u64 / 1000).saturating_sub(start).min(cnt);
            if !under {
                let span = (0..run.layers.len()).any(|li| run.layers[li].track == track && run.under(li));
                if !span {
                    (self.slots[i].span, self.slots[i].cut) = (false, false);
                } else if s0 < cnt && !self.slots[i].span && !self.slots[i].cut {
                    self.slots[i].span = true; // the span's first written run opens its second source, once
                    self.open_under(i, &run);
                }
            }
            let mut play = false;
            if let Some(li) = li {
                let l = run.layers[li]; let (pan_e, pan_h) = timeline_core::schedule::pan_headroom_q16(timeline_core::schedule::pan_edges_q16(&l, self.slots[i].ch as usize)); [self.slots[i].pan_w, self.slots[i].pan_to_w] = pan_e; self.slots[i].cnt = cnt; // STRIAPANSET (SR9158): the factors at most unity, their peak into the gain below (schedule.rs tail); STRIAKPANPOINT (SR9134): the pan at both run edges; STRIAKPAN (SR9015): the clip's pan, applied in make (file tail)
                let env = if self.slots[i].cut { [ENV_ONE, ENV_ONE] } else { l.env };
                let (e0, e1) = ((audio_core::ramp::layer_q8(l.gain_cdb, env[0]) as i64 * pan_h >> 16).min(u16::MAX as i64), (audio_core::ramp::layer_q8(l.gain_cdb, env[1]) as i64 * pan_h >> 16).min(u16::MAX as i64)); // STRIAPANSET (SR9158): the pan's peak in the mixer gain, one clamp after it (NLE-PAN-KERNEL-HEADROOM)
                let from = audio_core::ramp::at(e0, e1, s0 as i64, cnt as i64) as u16;
                let n48 = ((cnt - s0) * mixer::RATE as u64 / rate.max(1) as u64) as u32;
                self.slots[i].meter_gain = (e0, e1, cnt); if !mixer::set_gain_ramp(id, from, e1 as u16, n48) { // STRIAKMETER (SR9058): the ramp the level meter applies (file tail)
                    self.refuse("ramp-queue");
                }
                play = match self.seat_rev(i, li, s0, cnt) { Some(p) => p, None => self.seat(i, l.src, l.src_t, l.seek.is_some(), s0, self.q.get(self.slots[i].ri).and_then(|r| r.get(li)).copied().unwrap_or(0x1_0000)) }; // STRIAKSPEED (SR9012): the layer's speed // STRIAKREVERSE (SR9095): a reversed layer read forward from its lowest tick (section tail)
            }
            let sl = &mut self.slots[i];
            sl.play = play;
            sl.off = s0;
            sl.set = true;
            true
        }

        /// The span's second source for top slot `top`: opened at the under layer's reel format and aligned to the top
        /// source (its backlog is all before the span: the top's earlier runs are taken); a refusal makes the span a cut.
        fn open_under(&mut self, top: usize, run: &AudioRun) {
            let track = self.slots[top].track;
            if self.slots.iter().any(|x| x.under && x.track == track && !x.done) {
                return self.refuse_span(top, "the previous span still plays");
            }
            let Some(l) = (0..run.layers.len()).find(|&li| run.layers[li].track == track && run.under(li)).map(|li| run.layers[li]) else { return };
            let Some((rate, ch)) = self.reels.iter().find(|r| r.id == l.src && r.d.is_some()).map(|r| (r.rate, r.ch)) else {
                return self.refuse_span(top, "no reel sound");
            };
            let id = match mixer::open_fmt("nle", rate, ch, 16, 0) {
                Ok(id) => id,
                Err(why) => return self.refuse_span(top, why),
            };
            if !mixer::align(id, self.slots[top].id) {
                let _ = mixer::close(id);
                return self.refuse_span(top, "align");
            }
            self.xfades += 1;
            let ri = self.slots[top].ri;
            self.slots.push(slot(track, true, id, rate, ch, ri));
        }

        fn refuse_span(&mut self, top: usize, why: &str) {
            self.slots[top].cut = true;
            self.refuse(why);
        }

        fn refuse(&mut self, why: &str) {
            self.refused += 1;
            if self.refused <= 4 {
                serial_println!("[nle] audio crossfade: second source refused ({})", why);
            }
        }

        /// Slot `i`'s decoder at layer source tick `src_t` + `s0` frames: kept when it continues (no `seek`, the same
        /// source, at or before the frame), else reopened through audio_core's door and seeked; then skipped forward to
        /// the frame. False when the reel has no sound this slot can play (the run is silence).
        fn seat(&mut self, i: usize, src: SourceId, src_t: i64, seek: bool, s0: u64, q: u32) -> bool { // STRIAKSPEED (SR9012): `q` the layer's speed
            let (rate, ch) = (self.slots[i].rate, self.slots[i].ch);
            let Some(r) = self.reels.iter().find(|r| r.id == src) else { return false };
            let Some(d) = r.d.as_ref().filter(|_| r.rate == rate && r.ch == ch) else {
                self.said += 1;
                if self.said <= 4 {
                    serial_println!("[nle] audio refused (reel {}: no sound in the track's format {} Hz x {})", src.0, rate, ch);
                }
                return false;
            };
            let want = frames(self.tb, src_t, rate) + ((s0 as u128 * q as u128) >> 16) as u64; // STRIAKSPEED (SR9012): `s0` output frames are `s0 * q` source frames (1x: `+ s0`)
            let keep = !seek && self.slots[i].aud.as_ref().is_some_and(|a| a.src == src && a.q == q && (a.pos <= want || a.rs.is_some())); // STRIAKSPEED (SR9012): a rated stream continues across its own runs (its converter holds the lookahead)
            if !keep {
                let mut dec = match audio_core::container::open_demuxed(d.share()) {
                    Ok(source) => audio_core::Decoder::from_source(source),
                    Err(e) => {
                        self.said += 1;
                        if self.said <= 4 {
                            serial_println!("[nle] audio refused (reel {}: {})", src.0, e);
                        }
                        self.slots[i].aud = None;
                        return false;
                    }
                };
                let pos = match dec.seek(want * 1000 / rate.max(1) as u64) {
                    Ok(Some(p)) => p.landed,
                    _ => 0, // no table: decoded from the top (a failed seek left the stream at its start)
                };
                self.slots[i].aud = Some(Aud { src, dec, pos, q, rs: rated_rs(rate, q, ch) }); // STRIAKSPEED (SR9012): a fresh converter per opened stream (None at 1x)
            }
            let Some(a) = self.slots[i].aud.as_mut() else { return false };
            let ch = ch.max(1) as usize;
            let mut scratch = alloc::vec![0i32; CHUNK as usize * ch];
            while a.pos < want && !(keep && a.rs.is_some()) { // STRIAKSPEED (SR9012): a kept rated stream is not skipped under its converter
                let k = ((want - a.pos) as usize).min(CHUNK as usize);
                let got = a.dec.next_i32(&mut scratch[..k * ch]).unwrap_or(0);
                if got == 0 {
                    break; // the reel ends before the frame: the run plays silence
                }
                a.pos += got as u64;
            }
            true
        }
    }

    /// `k` frames of slot `sl` into its pending bytes (PCM16 LE): its decoder's, silence past the reel's end or in a gap.
    fn make(sl: &mut Slot, k: u64) {
        if sl.rev.is_none() && make_rated(sl, k) { return; } let ch = sl.ch.max(1) as usize; // STRIAKSPEED (SR9012): a rated layer through its converter (the tail of this module); keeper fold SR10233: a REVERSED rated layer takes its read-ahead (rev_take), played reversed at 1x (owed NLE-REVERSE-RATED-SOUND-KERNEL: the read-ahead at the layer's speed)
        let mut buf = alloc::vec![0i32; k as usize * ch];
        if let (true, Some(a), false) = (sl.play, sl.aud.as_mut(), rev_take(sl.play, &mut sl.rev, &mut buf, ch)) { // STRIAKREVERSE (SR9095): a reversed run serves its read-ahead, reversed (section tail)
            let got = a.dec.next_i32(&mut buf).unwrap_or(0);
            a.pos += got as u64;
        }
        super::snd_pan_ramp(&mut buf, [sl.pan_w, sl.pan_to_w], sl.off, sl.cnt, ch); super::meter_feed(sl.track, sl.under, sl.span && !sl.cut, sl.id, sl.rate, sl.ch, sl.off, sl.meter_gain, &buf); sl.pend.reserve(buf.len() * 2); // STRIAKPANPOINT (SR9134): ramped across the run (file tail); STRIAKPAN (SR9015): the clip's pan per channel (file tail) // STRIAKMETER (SR9058): the track's level from the frames already decoded (file tail); STRIAKMETERRESET (SR9101): a span's top and under summed (file tail)
        for v in &buf {
            sl.pend.extend_from_slice(&((*v >> 16) as i16).to_le_bytes());
        }
    }

    // ---- STRIAKSPEED (LEDGER SR9012): a rated layer's sound at the effective rate (named tail block of `mod snd`) ----
    // timeline_core's rule (schedule.rs `AudioRun::layer_rate` / `rated_hz`, lifted from Stria's render): a layer of a clip at
    // speed `q` is converted from the reel's rate to `rated_hz(rate, q)` and played at the reel's rate, so its `k` frames cover
    // `k * q` source frames (pitch follows speed, as the host's). The converter is audio_core's ONE `resample::Sinc`, in the
    // integer face the mixer's own ingest runs (`process_i16`). Under layers and handles play at their outgoing's rate (`AudioRun::handle_clip`, STRIAKRATED SR9179).

    /// Per run, per layer: the speed it plays at.
    fn rated_q(runs: &[AudioRun], tl: &timeline_core::Timeline) -> Vec<Vec<u32>> {
        runs.iter().map(|r| (0..r.layers.len()).map(|li| r.layer_rate(tl, li)).collect()).collect()
    }

    /// A stream's converter at speed `q`: None at 1x (the plain 1:1 decode of `make`).
    fn rated_rs(rate: u32, q: u32, ch: u8) -> Option<audio_core::resample::Sinc> {
        if q == 0x1_0000 || q == 0 {
            return None;
        }
        Some(audio_core::resample::Sinc::new(rate, timeline_core::schedule::rated_hz(rate, q), ch.max(1) as usize))
    }

    /// `k` frames of a playing rated slot into its pending bytes (PCM16 LE): the converter's ready frames first, then the
    /// decoder's frames fed through it until `k` are made; past the reel's end the rest is silence. False: not a rated slot.
    fn make_rated(sl: &mut Slot, k: u64) -> bool {
        let ch = sl.ch.max(1) as usize;
        let Some(a) = sl.aud.as_mut().filter(|a| a.rs.is_some()) else { return false };
        if !sl.play {
            return false;
        }
        let q = a.q;
        let Some(rs) = a.rs.as_mut() else { return false };
        let k = k as usize;
        let mut out = alloc::vec![0i16; k * ch];
        let mut made = rs.process_i16(&[], &mut out).1;
        let mut buf = alloc::vec![0i32; CHUNK as usize * ch];
        while made < k {
            let need = ((((k - made) as u64 * q as u64) >> 16) as usize).clamp(1, CHUNK as usize);
            let got = a.dec.next_i32(&mut buf[..need * ch]).unwrap_or(0);
            if got == 0 {
                made += rs.flush_i16(&mut out[made * ch..]); // the reel ends: the converter's tail, then silence
                break;
            }
            a.pos += got as u64;
            let inp: Vec<i16> = buf[..got * ch].iter().map(|v| (*v >> 16) as i16).collect();
            made += rs.process_i16(&inp, &mut out[made * ch..]).1;
        }
        sl.pend.reserve(out.len() * 2);
        for v in &out {
            sl.pend.extend_from_slice(&v.to_le_bytes());
        }
        true
    }

    // ---- STRIAKREVERSE (LEDGER SR9095): a reversed layer's sound — read forward from its lowest tick, served reversed (named tail block) ----
    // `open` names every reversed layer once (timeline_core's `AudioRun::reversed_lo`, the host's `take_reversed` reads the
    // same); `setup` seats such a layer through `seat_rev`: THE `seat` at the run's LOWEST source tick (a reopen), the run's
    // `cnt - s0` frames read forward into `Slot.rev`; `make` serves the tail of `rev` turned round (timeline_core's
    // `reverse_frames`) and truncates it, so the run's first frame is its highest tick. A read-ahead the heap cannot hold
    // (free < twice its bytes) is refused by name, `[nle] audio reverse refused (reel <id>: heap ...)`: that run is silent,
    // the pictures play. A forward layer never touches `rev` (`None`: the decoder's read, unchanged).

    /// STRIAKREVERSE: every reversed layer of `runs`: (run, layer, its lowest source tick).
    fn rev_layers(tl: &timeline_core::Timeline, runs: &[AudioRun]) -> Vec<(usize, usize, i64)> {
        runs.iter().enumerate().flat_map(|(ri, r)| (0..r.layers.len()).filter_map(move |li| r.reversed_lo(tl, li).map(|lo| (ri, li, lo)))).collect()
    }

    impl Snd {
        /// STRIAKREVERSE: slot `i`'s layer `li` of its run when it is reversed: seated at the run's lowest tick and its
        /// `cnt - s0` frames read ahead into `rev`; `Some(false)`: refused or no sound (the run is silent); `None`: a
        /// forward layer (THE `seat` road).
        fn seat_rev(&mut self, i: usize, li: usize, s0: u64, cnt: u64) -> Option<bool> {
            self.slots[i].rev = None;
            let ri = self.slots[i].ri;
            let lo = self.back.iter().find(|b| b.0 == ri && b.1 == li)?.2;
            let src = self.runs[ri].layers[li].src;
            let ch = self.slots[i].ch.max(1) as usize;
            let n = cnt.saturating_sub(s0) as usize;
            if let Err(why) = super::heap_room(n * ch * 4) {
                self.said += 1;
                if self.said <= 4 {
                    serial_println!("[nle] audio reverse refused (reel {}: {})", src.0, why);
                }
                return Some(false);
            }
            if !self.seat(i, src, lo, true, 0, self.q.get(ri).and_then(|r| r.get(li)).copied().unwrap_or(0x1_0000)) { // fold3-vplay: STRIAKSPEED's `q` (the layer's rate), as 6622c3d66
                return Some(false);
            }
            let Some(a) = self.slots[i].aud.as_mut() else { return Some(false) };
            let mut pcm = alloc::vec![0i32; n * ch];
            let mut got = 0usize;
            while got < n {
                let k = (n - got).min(CHUNK as usize);
                let g = a.dec.next_i32(&mut pcm[got * ch..(got + k) * ch]).unwrap_or(0) as usize;
                if g == 0 {
                    break; // the reel ends: the rest stays silence
                }
                got += g;
            }
            a.pos += got as u64;
            self.slots[i].rev = Some(pcm);
            Some(true)
        }
    }

    /// STRIAKREVERSE: a reversed run's next `buf.len() / ch` frames: the tail of its read-ahead, turned round (written only
    /// while the slot plays); false: not a reversed run (the decoder's read).
    fn rev_take(play: bool, rev: &mut Option<Vec<i32>>, buf: &mut [i32], ch: usize) -> bool {
        let Some(v) = rev.as_mut() else { return false };
        if play {
            let n = (buf.len() / ch).min(v.len() / ch) * ch;
            let at = v.len() - n;
            buf[..n].copy_from_slice(&v[at..]);
            timeline_core::schedule::reverse_frames(&mut buf[..n], ch);
            v.truncate(at);
        }
        true
    }
}

/// The silent twin: an image without an audio module plays the EDL's pictures alone.
#[cfg(not(any(feature = "uvc", feature = "hda-tone")))]
mod snd {
    pub fn open(_: &super::Reels, _: &timeline_core::Timeline, _: u64) {
        serial_println!("[nle] audio refused (no audio module in this image)");
    }
    pub fn tick(_: u32) -> bool {
        false
    }
    pub fn drain(_: u32) {}
    pub fn close(_: &mut super::EdlReport) {}
}

// ── NLE6MIXFACE (rmbp-ledger B957): the face's transition preview — the first frame a Player seek shows ──────────────
// handlers.md §5 NLE6's NLE6MIX-FACE. The on-UnaOS face is the Player's EDL mode; its scrubber / arrow seek is `vid::seek` ->
// [`start_at`] -> [`edl_run`], which walks every step from 0 (each transition step mixed by [`edl_mix`] through timeline_core's
// ONE `vmix::mix_step`) and queues from the seek's tick on: a seek or pause inside a transition shows the MIXED frame, no
// second mixer. This records what the seek showed: the job's first queued frame after a seek > 0, its tick, whether
// `edl_mix` mixed it (its `rep.mixes` entry is this tick) and its FNV-1a 64. Wire: `[nle] face preview tick=<n> mixed=<0|1>`
// (once per seek job); `tests nle` takes it through [`face_preview_take`] (player.rs `nle_fx::face_leg`).

/// `(output tick, mixed, FNV-1a 64 of the RGBA)` of the last seek job's first queued frame; written by `play-vedl`, taken by the witness.
static PREVIEW: crate::sync::Mutex<Option<(i64, bool, u64)>> = crate::sync::Mutex::new(None);

/// The seek job's first queued frame (`seek_ms > 0`, nothing queued yet): named on the wire and kept for the witness.
fn face_preview(seek_ms: u64, rep: &EdlReport, out_t: i64, f: &Frame) {
    if seek_ms == 0 || rep.frames > 0 {
        return;
    }
    let mix = rep.mixes.last().filter(|m| m.0 == out_t).map(|m| m.1);
    let sum = mix.unwrap_or_else(|| frame_fnv_rgba(&unpack(f.px.rgb())));
    serial_println!("[nle] face preview tick={} mixed={}", out_t, mix.is_some() as u8);
    *PREVIEW.lock() = Some((out_t, mix.is_some(), sum));
}

/// The last seek job's preview, cleared (`None` before one queued a frame).
pub fn face_preview_take() -> Option<(i64, bool, u64)> {
    PREVIEW.lock().take()
}

// ── NLE6KEYS (rmbp-ledger B961): the kernel face's editing keys and its track view ───────────────────────────────────────
//
// ONE editor state per EDL open in the Player (`EDIT`): seeded by the EDL job's open (`edl_run` -> [`edit_seed`]) and kept
// across the job's restarts (a seek, an edit), so undo survives them; cleared when the Player closes ([`edit_close`]). The
// Player's key door (player.rs `key_route` -> `edit_post`, run on the pass by `edit_pass`) hands a byte to [`edit_key`]:
// the ONE table (`timeline_core::keys` ROWS) names timeline_core's verb (`EditorState::verb`, the ONE dispatch the host face calls), on the clip at the
// playhead of the highest-numbered video track that has one (what the schedule shows). A changed timeline is written back
// through timeline_core's ONE writer (`edl::write`, titled by the file's stem) and export.rs's `write_file`, and the
// Player's seek door (`vid::seek`) restarts the job at the playhead over the edited state. [`view_band`]: the picture
// rect's lower band shows timeline_core's ONE track view (`view::paint_in`, `Role::Tracks`): the host face's pixels.
// Wire: `[nle] edit <verb> at=<tick> clips=<n> undo=<n> saved=<bytes|refused(..)>`, `[nle] edit <verb> at=<tick> refused
// (<why>)`, `[nle] view w=<n> h=<n> rows=<n> at=<tick> labels=<n>` (once per seed). Witness: player.rs `tests nle` (`keys=`).
// NLE6KEYSLABELS (rmbp-ledger B968): the view band's labels (the ruler's timecode, each clip's reel) go through the view's
// `Text` hook to the kernel's ONE text seam ([`ViewLabels`]: `video::text::draw_with`, `Face::Body`, blended by
// `video::font::blend`) at the host's positions; `+` / `=` / `-` / `0` are the ONE zoom (`EditorState::verb` `zoom+` /
// `zoom-` / `zoom0`) on the Player's editor state ([`edit_zoom`]: no save, the seek door re-presents the band),
// `[nle] edit <zoom+|zoom-|zoom0> at=<tick> zoom=<px>`.

struct Edit {
    path: String,
    st: timeline_core::editor::EditorState,
    said: bool,
    view: Option<(i64, i64)>, // STRIAZOOMFITMORE (SR965): the fit's anchored view `(t0, the playhead it was anchored at)`, the kernel's `Face.view`
    fit: Option<(bool, (u32, u32), Option<(i64, i64)>)>, // STRIAZOOMFITTHREE (SR9040): the last fit (sel, scale, view), the kernel's `Face.zoom_fit` (file tail)
    face: timeline_core::face::State, // ONEKEYSKERNEL (SR10254): the face core's pointer state (the live drag, snap default, roll tool), the host's `Face.core`; was the DRAG / ROLL_TOOL statics and `snap_off`
    y0: usize, // ONEKEYSKERNEL (SR10254): the band's top row in the Player's surface at the press (the drag's y origin) (file tail)
    help_table: timeline_core::face::HelpTable, // STRIAUNITEDK (SR10259, on SR1312): the help's rows, built once per open EDL by [`ring_table`], read per paint (file tail)
    hs: timeline_core::face::HelpState, // STRIAUNITEDK part 2 (SR10259, on SR1316): the help overlay's state (shown, the query), timeline_core::face's; was the HELP_SHOWN static (file tail)
    entry: timeline_core::face::EntryState, // STRIAUNITEDK part 2 (SR10259, on SR1317): the entry line's state (text, caret, fired lines), timeline_core::face's; ABSENT here before (file tail)
}

static EDIT: crate::sync::Mutex<Option<Edit>> = crate::sync::Mutex::new(None);

/// The EDL job's open: a fresh EDL (or another path) seeds the Player's editor state; the same path keeps it (a restart
/// after a seek or an edit) and the job plays ITS timeline. An Encode (export) job neither seeds nor reads it.
fn edit_seed(jid: u32, path: &str, st: timeline_core::editor::EditorState) -> timeline_core::editor::EditorState {
    if let super::export::Sink::Encode = super::export::sink(jid) {
        return st;
    }
    let mut g = EDIT.lock();
    if let Some(e) = g.as_ref().filter(|e| e.path == path) {
        return timeline_core::editor::EditorState::new(e.st.timeline.clone());
    }
    let fresh = timeline_core::editor::EditorState::new(st.timeline.clone());
    *g = Some(Edit { path: String::from(path), st, said: false, view: None, fit: None, face: timeline_core::face::State::default(), y0: 0, help_table: ring_table(), hs: timeline_core::face::HelpState::default(), entry: timeline_core::face::EntryState::default() }); EDIT_OPEN.store(true, Ordering::Release); TEXT_UP.store(false, Ordering::Release); shuttle_close(); // STRIAKSHUTTLE (SR9061): a fresh EDL opens at 1x (file tail)
    fresh
}

/// The Player's EDL at `path` has an editor state (the keys are taken). The typing door (Peter, 2026-12-14): EDIT free, the
/// path compare; EDIT busy (the band's paint holds it), [`EDIT_OPEN`]'s answer, so a byte is never refused for a held lock.
pub fn edit_live(path: &str) -> bool {
    match EDIT.try_lock() {
        Some(g) => g.as_ref().is_some_and(|e| e.path == path),
        None => EDIT_OPEN.load(Ordering::Acquire),
    }
}

/// The typing door (DESIGN-TYPINGDOOR.md (a)): an editor state is open (stored by [`edit_seed`] / [`edit_close`]).
static EDIT_OPEN: AtomicBool = AtomicBool::new(false);
/// The typing door (a): a line is taking text: the help shows or the entry line is open, the core's own fields
/// (`HelpState::shown`, `EntryState::text`), stored under EDIT wherever they change ([`text_up_mark`]) so router depth reads an
/// atomic and never contends for EDIT.
static TEXT_UP: AtomicBool = AtomicBool::new(false);

/// THE one predicate player.rs asks (`edit_post`, `key_route`'s Space / Left / Right arm): is a line taking text.
pub fn edit_text_up() -> bool {
    TEXT_UP.load(Ordering::Acquire)
}

/// Store [`TEXT_UP`] from the editor state (EDIT held).
fn text_up_mark(e: &Edit) {
    TEXT_UP.store(e.hs.shown || e.entry.text.is_some(), Ordering::Release);
}

/// The editor word a key byte names: ONEKEYSKERNEL (LEDGER SR10254) timeline_core's ONE key road, `face::word` on a ring
/// byte (the ONE table `timeline_core::keys` ROWS through its ring door: the rows this face answers). player.rs `edit_post`
/// asks it at router depth (an empty overlay allocates nothing; a scan of ROWS, as the byte table's scan was).
///
/// The typing door (Peter, 2026-12-14): a byte that names no word but a line takes is player.rs's to post, asked through
/// [`edit_text_up`]; this answers words only.
pub fn edit_verb(b: u8) -> Option<&'static str> {
    ring_word(b)
}

/// The word a ring byte names: timeline_core's ONE key road, `face::word` through its ring door.
fn ring_word(b: u8) -> Option<&'static str> {
    timeline_core::face::word(&timeline_core::face::Input::Key(timeline_core::face::KeyIn::Ring(b)), &timeline_core::face::Keymap::default(), timeline_core::face::KEYS)
}

/// What the input walk ([`face_walk`]) left for the caller (STRIAUNITEDK part 2): the input was answered (the seek door's
/// answer), it reaches the band (a key's word road, a press's `face::press`, a release's `face::release`), or a line goes to
/// the word road ([`edit_line`]: the entry line's accept, SR1317).
enum Next {
    Done(Option<u64>),
    Band,
    Line(String),
}

/// THE input walk (STRIAUNITEDK part 2, SR10259): timeline_core's ONE input order, `face::dispatch` over `face::ORDER`, each
/// row answered by this face, no wildcard. The rows this face has no road for answer nothing: one surface (no leave, no
/// other Surface), no source monitor, no bin, no split preview, no preview meter, no picture drags (the band is
/// `Role::Tracks`). `Takes` is the core's. `Rest` is the face's typing roads; `Band` hands the input on.
fn face_walk(e: &mut Edit, ev: &timeline_core::face::Event, router: bool) -> Next {
    use timeline_core::face::Road;
    let mut next = Next::Done(None);
    timeline_core::face::dispatch(ev, |road| match road {
        Road::Leave | Road::StaleGrab | Road::SourceScrub | Road::SourceRuler | Road::SourceDrag | Road::XformSplit | Road::Bin | Road::PreviewMeter | Road::Crop | Road::Xform | Road::PreviewHistory | Road::Takes => None,
        Road::HistoryPick => face_history(e, ev, &mut next, router),
        Road::Rest => {
            match band_note_at(router) { // STRIAUNITEDK part 3 (SR10259): THE clear rule is the core's, run once here as the host runs it (nle_face.rs:260)
                Some(mut n) => {
                    let had = n.note.is_some();
                    n.clear_on(ev.input.as_ref(), &mut e.face);
                    if had && n.note.is_none() {
                        BAND_DIRTY.store(true, Ordering::Release);
                    }
                }
                None => serial_println!("[nle] note clear skipped (busy)"),
            }
            face_rest(e, ev, &mut next)
        }
        Road::Band => {
            next = Next::Band;
            Some(true)
        }
    });
    text_up_mark(e); // the typing door: the help or the line may have opened or closed
    next
}

/// The walk's `HistoryPick` row (STRIAUNITEDK part 2, SR1318 `face::history`) while the band's note stands: a key or a press
/// clears a history note and goes on (the host's re-offer); an entry picked runs `undo <k>` / `redo <q>` through the word road.
/// The band is `Role::Tracks`, which has no message row, and this face has no text hit: the pointer pick never lands here
/// (every press is the clear). Lock order: `EDIT` (held) then `BAND`, then `BAND_NOTE`, each tried.
fn face_history(e: &mut Edit, ev: &timeline_core::face::Event, next: &mut Next, router: bool) -> Option<bool> {
    use timeline_core::face::{Note, Picked, PreviewAt, REDO_SEP};
    use timeline_core::view::{Layout, Role};
    let l = BAND.try_lock().and_then(|b| b.as_ref().map(|n| n.2)).unwrap_or_else(|| Layout::of_role(Role::Tracks, 0, 0, &e.st));
    let text = BAND_NOTE.try_lock().and_then(|g| g.note.clone()); // the host's `notes.note`
    let mut none = |_: &timeline_core::editor::EditorState| None;
    let at = PreviewAt { help: e.hs.shown, labels: true, split: false, face: l, preview: l, role: Role::Tracks, master: false, still: None, picture: &mut none };
    let note = Note { text: text.as_deref(), shown: true, sep: REDO_SEP, hit: None };
    match timeline_core::face::history(ev, &mut e.face, &e.st, &at, &note)? {
        Picked::Clear => {
            if let Some(mut n) = band_note_at(router) { n.clear(); }
            BAND_DIRTY.store(true, Ordering::Release);
            serial_println!("[nle] history note cleared");
            None
        }
        Picked::Off => Some(false),
        Picked::Undo(k) => {
            if let Some(mut n) = band_note_at(router) { n.clear(); }
            *next = Next::Line(alloc::format!("undo {}", k));
            Some(true)
        }
        Picked::Redo(q) => {
            if let Some(mut n) = band_note_at(router) { n.clear(); }
            *next = Next::Line(alloc::format!("redo {}", q));
            Some(true)
        }
    }
}

/// The walk's `Rest` row (STRIAUNITEDK part 2), the host's order: the help's typing and pointer (SR1316 `face::help_input`),
/// then the entry line's (SR1317 `face::entry_input`, over no vocabulary of this face's: `face::NoVocab`), performed: a
/// repaint, a refused character's note on the band, an accepted line handed on in `next`. `None`: go on.
fn face_rest(e: &mut Edit, ev: &timeline_core::face::Event, next: &mut Next) -> Option<bool> {
    use timeline_core::face::{Entered, HelpAct};
    let q0 = e.hs.query.clone();
    let Some(act) = timeline_core::face::help_input(ev, &mut e.face, &mut e.hs, &e.help_table) else {
        let r = match timeline_core::face::entry_input(ev, &mut e.entry, &timeline_core::face::NoVocab, &e.st.timeline)? {
            Entered::Taken(r) => r,
            Entered::Accept(line) => {
                *next = Next::Line(line);
                true
            }
            Entered::Cancelled => {
                serial_println!("[nle] entry cancelled");
                true
            }
        };
        if r {
            BAND_DIRTY.store(true, Ordering::Release);
            if let Some(line) = e.entry.line() {
                serial_println!("[nle] entry line={} hint={}", line, timeline_core::face::entry_hint(&e.entry, &timeline_core::face::NoVocab, &e.st.timeline).as_deref().unwrap_or("-"));
            }
        }
        return Some(true);
    };
    match act {
        HelpAct::Taken(r) => {
            if r {
                BAND_DIRTY.store(true, Ordering::Release);
            }
            if r && (q0 != e.hs.query || !e.hs.shown) {
                serial_println!("[nle] help input shown={} query={} rows={}", e.hs.shown as u8, e.hs.query.as_deref().unwrap_or("-"), e.hs.rows(&e.help_table).len());
            }
        }
        HelpAct::Refused(note) => {
            band_error_set(note); // the host's `notes.error` (nle_face.rs:2641)
            BAND_DIRTY.store(true, Ordering::Release);
        }
    }
    Some(true)
}

/// The output tick shown at `ms`: STRIAUNITEDK (SR10259) timeline_core's ONE inverse of the job's stamp
/// (`face::perform::ms_tick` of `face::perform::out_ms`), so a seek to a tick reads back that tick.
fn tick_of(tb: timeline_core::Timebase, ms: u64) -> i64 {
    timeline_core::face::perform::ms_tick(tb, ms)
}

/// The seek door's ms for tick `t`: STRIAUNITEDK (SR10259) timeline_core's ONE stamp (`face::perform::out_ms`), the job's
/// own frame stamp, so the restarted job shows `t` first and [`tick_of`] reads `t` back. Every arm returns this.
fn seek_ms(tb: timeline_core::Timebase, t: i64) -> u64 {
    timeline_core::face::perform::out_ms(tb, t)
}

/// **One editing key** on the Player's EDL at `path`, the playhead at `ms`: the verb on the shared editor state, the EDL
/// saved back when the timeline changed. `Some(ms)`: the playhead to restart the job at (the seek door); `None`: refused,
/// unchanged, or no EDL open at `path`.
pub fn edit_key(path: &str, b: u8, ms: u64) -> Option<u64> {
    use timeline_core::face::{Event, Input, KeyIn, Surfaces};
    let ev = Event { input: Some(Input::Key(KeyIn::Ring(b))), from: Surfaces::default() };
    let next = {
        let mut g = EDIT.lock();
        let e = g.as_mut().filter(|e| e.path == path)?;
        face_walk(e, &ev, false) // STRIAUNITEDK part 2 (SR10259): the core's ONE input order first (the help's and the entry line's typing, SR1316 / SR1317)
    };
    match next {
        Next::Done(r) => r,
        Next::Band => edit_route(path, ring_word(b)?, ms),
        Next::Line(line) => edit_line(path, &line, ms),
    }
}

/// STRIAUNITEDK part 2 (SR10259): an accepted entry line (SR1317's `Entered::Accept`) through this face's word road, the
/// host's road (nle_face.rs:11259 `self.verb(&line)`): `help <q>` is SR1316's `face::help_search` (the host's
/// `help_search_verb`, first in its word road); every other line is [`edit_word_road`]'s, and a line it answers no word for
/// is `face::not_a_word_note` on the band. A line is never routed as a key (`face::route` is the key road's): review round,
/// the seat's decision 1. The core holds no face word road both faces call (the host's `Face::verb` is `std`), so the
/// kernel's word road is this face's.
fn edit_line(path: &str, line: &str, ms: u64) -> Option<u64> {
    use timeline_core::face::Searched;
    serial_println!("[nle] entry accept line={}", line);
    {
        let mut g = EDIT.lock();
        let e = g.as_mut().filter(|e| e.path == path)?;
        match timeline_core::face::help_search(&mut e.hs, &e.help_table, line) {
            Some(Searched::Toggle) => {
                drop(g);
                return help_toggled(path);
            }
            Some(Searched::Refused(note)) => {
                band_error_set(note); // the host's `notes.error` (nle_face.rs:4335)
                BAND_DIRTY.store(true, Ordering::Release);
                return None;
            }
            Some(Searched::Shown) => {
                text_up_mark(e);
                BAND_DIRTY.store(true, Ordering::Release);
                serial_println!("[nle] help search query={} rows={}", e.hs.query.as_deref().unwrap_or("-"), e.hs.rows(&e.help_table).len());
                return None;
            }
            None => {}
        }
    }
    edit_word_road(path, line, ms, true)
}

/// `face::route` on a word (a key's, or an accepted line's) and its road, every road the core answers, no wildcard
/// (STRIAUNITEDK SR10259; part 2: the help shown is the `Edit`'s `HelpState`). A key's word only: an accepted line takes
/// the word road ([`edit_line`]).
fn edit_route(path: &str, verb: &'static str, ms: u64) -> Option<u64> {
    use timeline_core::face::Route;
    let shown = EDIT.lock().as_ref().filter(|e| e.path == path)?.hs.shown;
    let route = timeline_core::face::route(verb, shown)?; // STRIAUNITEDK (SR10259): the core's ONE order, the host `Face::key`'s: the help answers first (a key it did not type dismisses it), then the key's road; `None`: not taken
    let effects = route.effects();
    let verb = match route { // every road the core answers, no wildcard
        Route::Dismiss => return help_hidden(path, verb),
        Route::Shuttle(w) => { let r = shuttle_key(path, w, ms); effects.iter().for_each(|e| edit_effect(Some(*e))); return r; } // STRIAKSHUTTLE (SR9061): J / K / L are transport, not an edit (file tail)
        Route::Stop => { let r = shuttle_key(path, "stop", ms); effects.iter().for_each(|e| edit_effect(Some(*e))); return r; }
        Route::Entry(_) => return edit_entry_open(path, verb), // STRIAUNITEDK part 2 (SR1317): the entry line opens; the ring door answers no `enter` row yet (`Faces::Host` until a goto performer exists)
        Route::Cancel => return None, // the ring door answers no Escape row (`Faces::Host`); an open entry line takes Escape first
        Route::Verb(w) | Route::Editor(w) => w,
    };
    edit_word_road(path, verb, ms, false)
}

/// STRIAUNITEDK part 2 (SR10259): `Route::Entry` performed: SR1317's `EntryState::open` (the `enter <text>` seed rule is the
/// core's `face::entry_text`), the band marked. Nothing to save or seek.
fn edit_entry_open(path: &str, act: &str) -> Option<u64> {
    let mut g = EDIT.lock();
    let e = g.as_mut().filter(|e| e.path == path)?;
    e.entry.open(act)?;
    text_up_mark(e);
    BAND_DIRTY.store(true, Ordering::Release);
    serial_println!("[nle] entry open line={}", e.entry.line().unwrap_or_default());
    None
}

/// The word road (today's editing-key body, moved whole by STRIAUNITEDK part 2): the face-state words, the re-selection,
/// the editor's verb, its notes, the save and the seek door's ms. `line`: an entry line's word, whose refusal as no word
/// is `face::not_a_word_note` (SR1317, the host's accept).
fn edit_word_road(path: &str, verb: &str, ms: u64, line: bool) -> Option<u64> {
    if verb == "help" { return help_toggled(path); } // STRIAUNITEDK review round (SR10259): the bare word toggles the help, the host word road's own arm (nle_face.rs:305); a key's `?` reaches it through `Route::Verb`
    if verb == "roll-tool" { return edit_roll_tool(path); } if verb == "target" { return edit_target_key(path); } // STRIAKROLL (LEDGER SR9003): the roll tool is face state, not an editor word (file tail) // STRIAKINSERTALL (SR9090): any editing key ends the band's note, the host's taken input (file tail); STRIAKTARGET (SR9182): `target` is session state: no reselect, no save, no restart (file tail); R134: no history count arm
    let (at, tl, clips, undo, back) = {
        let mut g = EDIT.lock();
        let e = g.as_mut().filter(|e| e.path == path)?;
        let st = &mut e.st;
        let tb = st.timeline.tb;
        st.seek(tick_of(tb, ms));
        let at = st.playhead; if timeline_core::editor::seek_word(verb) { return edit_jump(st, verb, at); } // STRIAKMARKERJUMP (LEDGER SR9064): a jump key neither reselects nor saves (file tail); STRIAKCUTJUMPMORE (LEDGER SR9108): Home / End too, timeline_core `seek_word` (file tail)
        if let Some(r) = edit_fit(&mut e.view, st, path, verb, at) { edit_fit_mark(&mut e.fit, r.is_some(), verb, st.scale(), e.view); return r; } if verb == "snap" { return edit_snap(&mut e.face.snap_off, at); } if verb == "meters-reset" { return meter_reset(at); } if verb.starts_with("zoom") { return edit_zoom(st, verb, at); } if let Some(r) = edit_history(st, verb) { return r; } // NLE6KEYSLABELS (rmbp-ledger B968): a zoom key neither reselects nor saves (section tail)
        if st.selection.is_none() && timeline_core::editor::nosel_kind(verb) == Some(timeline_core::editor::NoSel::Transition) && shown_clip(&st.timeline, at).is_none() {
            st.gap_select(verb, at); // STRIAUNITEDK part 4 (SR10259): the dur- / dur+ half of STRIAKDUR's gap rule (the fade to black over the playhead) until NOSEL-TRANSITION; every other word goes to the core's nothing-selected rule (`EditorState::verb` -> `nosel`, STRIANOSEL SR1338)
        }
        if verb.starts_with("point ") { return edit_seekpt(st, verb, at); } let before = st.timeline.clone(); let gone = edit_track_gone(st, verb);  // STRIAKTRACKADD (SR9007): the removal's note, read before the verb (file tail) // STRIAKPOINTNAV (LEDGER SR9165): a point word seeks the job, saves nothing (file tail)
        let r = edit_word(st, verb, path); let changed = st.timeline != before; let plan = timeline_core::face::perform::verb(&r, st, at, changed); // STRIAKSEQRATEFACE (LEDGER SR9151): `seqrate` on the reel's recorded file count, every other word timeline_core's verb (file tail); STRIAUNITEDK (SR10259): what the word asks of the face is the core's plan
        match r {
            Some(Ok(())) if changed => { edit_dur_note(st, verb, at); edit_size_note(st, verb, at); edit_track_note(st, verb, at, gone); edit_audio_note(st, verb, at); edit_opacity_note(st, verb, at); edit_pan_note(st, verb); edit_lock_note(st, verb, at); edit_label_note(st, verb, at) } // KERNELSIZEKEY (rmbp-ledger B994): the reel and its new size policy (file tail); STRIAKTRACKADD (SR9007): the track count and the removal's note (file tail); STRIAKTRACKGAIN (LEDGER SR9016): the clip / track gain line (file tail); STRIAKOPACITY (SR9013): the opacity key's new percent (file tail); STRIAKPANKEYS (SR9189): the pan reading (file tail); STRIATRACKLOCKKERNEL (SR9241): the locked tracks (file tail); STRIACLIPLABELKERNEL (LEDGER SR9247): the label note (file tail)
            Some(Ok(())) => { edit_pan_note(st, verb); acted_tail_note(st, verb); // STRIAKPANKEYS (SR9189): an unchanged pan word still says the reading (file tail); STRIAUNITEDK part 4: the acted clip's tail
                if plan.repaint { BAND_DIRTY.store(true, Ordering::Release); } // STRIAUNITEDK (SR10259): a word that changed only the selection shows it
                if let Some(to) = plan.seek { serial_println!("[nle] edit {} at={} to={}", verb, at, to); return Some(seek_ms(tb, to)); } // STRIAUNITEDK (SR10259): a word that only moved the playhead shows it there, as the host's playhead moves
                edit_unchanged(alloc::format!("edit {} at={} unchanged", verb, at)); // STRIAKBANDNOTES (SR9127): the line on the band's note too; STRIAKBANDDRAGREFUSAL (SR9171): serial only, the band clear as the host row is (file tail)
                return None;
            }
            Some(Err(why)) => {
                edit_refused(verb, at, why); // STRIAKBANDNOTES (SR9127): the line on the band's note too; STRIAKBANDREFUSAL (SR9156): the band's note is the host's refusal text (file tail)
                return None;
            }
            None => {
                if line {
                    band_error_set(timeline_core::face::not_a_word_note(verb)); // STRIAUNITEDK part 2 (SR1317): an accepted line no road takes; part 3: on the error line, the host's (nle_face.rs:11079)
                    BAND_DIRTY.store(true, Ordering::Release);
                }
                return None;
            }
        }
        laid_note(st, verb); acted_tail_note(st, verb); let clips: usize = st.timeline.tracks.iter().map(|t| t.clips.len()).sum(); // STRIAKINSERTALL (SR9090): a laying word's line on the band (file tail)
        (at, st.timeline.clone(), clips, st.undo_depth(), seek_ms(tb, plan.seek.unwrap_or(st.playhead))) // STRIAKINSERT (SR9062): a laying word restarts at the laid end, where the host's playhead lands; STRIAUNITEDK (SR10259): every changed word restarts at the editor's playhead, the core's plan (file tail)
    };
    let saved = edit_save(path, &tl); // NLE6FACEDRAG (rmbp-ledger B975): the ONE save, shared with the drag door (file tail)
    serial_println!("[nle] edit {} at={} clips={} undo={} saved={}", verb, at, clips, undo, saved);
    Some(back)
}

/// STRIAUNITEDK part 4 (SR10259): after a word that answered `Ok`, the host's G1 composition (nle_face.rs `Face::verb` and
/// the key road's `Route::Editor` arm): the core's `face::notes::acted_tail` appended to the band's note (else to the word)
/// when a nothing-selected word acted (` on A1 clip 2`, or a cut's `; V2 locked: left as is`). No core fn composes it
/// (QUEUE NLE-NOSEL-TAIL-COMPOSE).
fn acted_tail_note(st: &timeline_core::editor::EditorState, verb: &str) {
    let t = timeline_core::face::notes::acted_tail(st);
    if t.is_empty() {
        return;
    }
    let mut n = BAND_NOTE.lock();
    let base = n.note.take().unwrap_or_else(|| String::from(verb));
    n.set(Some(alloc::format!("{}{}", base, t)));
    BAND_DIRTY.store(true, Ordering::Release);
}

/// STRIAUNITEDK part 4 (SR10259): a fixture door: select the clip on track `t` at tick `at` in the Player's editor state at
/// `path` (`EditorState::select_at`, the click's rule), the band repainted. For player.rs `tests nle` keys_leg's R136
/// restatement (DESIGN-NOSEL.md (e), awaiting Peter's approval of that guarded file).
pub fn edit_select_at(path: &str, t: usize, at: i64) -> bool {
    let ok = EDIT.lock().as_mut().filter(|e| e.path == path).is_some_and(|e| e.st.select_at(t, at).is_ok());
    BAND_DIRTY.store(true, Ordering::Release);
    ok
}

/// The Player's editor timeline (the witness reads it).
pub fn edit_timeline() -> Option<timeline_core::Timeline> {
    EDIT.lock().as_ref().map(|e| e.st.timeline.clone())
}

/// The Player closed: its editor state goes (a later open of the same EDL reads the saved file afresh).
pub fn edit_close() {
    *EDIT.lock() = None; EDIT_OPEN.store(false, Ordering::Release); TEXT_UP.store(false, Ordering::Release); press_word_take(); SCRUB_WANT.store(i64::MIN, Ordering::Release); BAND_DIRTY.store(false, Ordering::Release); thumbs_close(); shuttle_close(); meter_clear(); *BAND_NOTE.lock() = timeline_core::face::notes::NoteState::default(); SEQ_KEPT.lock().clear(); // STRIAKROLL (LEDGER SR9003): the tool goes with the face. STRIAKTHUMBS (LEDGER SR9019): the stills go too. STRIAKSHUTTLE (SR9061): the Player closed, 1x (file tail). STRIAKMETER (SR9058): holds and latches go with the editor state (file tail). STRIAKINSERTALL (SR9090): the note goes with the editor state; STRIAKSEQSOUND (LEDGER SR9103): the Player's kept sequence frames go with it (file tail); NLE6DRAGSNAP (rmbp-ledger B977): no band to repaint (file tail)
}

/// The present's view band: with an editor state for the live job's EDL, timeline_core's track view (`Role::Tracks`, the
/// playhead at the presented frame's tick) over the picture rect's lower `RULER_H + rows * ROW_H` rows (at most half
/// of it); returns the rows left for the picture (`vh` unchanged when there is no view). NLE6DRAGSNAP (rmbp-ledger B977):
/// `pts_ms` `None` repaints at the playhead it holds (a drag's [`band_repaint`]); a live drag paints the host's way, the
/// preview state (`Drag::shown`) then `view::paint_drag` (the snap guide, the marquee).
fn view_band(dst: &mut [u32], w: usize, vh: usize, pts_ms: Option<u64>) -> usize {
    use timeline_core::view;
    let Some(live) = JOB.try_lock().and_then(|g| g.as_ref().map(|j| j.path.clone())) else { return vh };
    let Some(mut g) = EDIT.try_lock() else { return vh };
    let Some(e) = g.as_mut().filter(|e| e.path == live) else { return vh };
    let rows = e.st.timeline.tracks.len();
    let band = (view::RULER_H as usize + rows * view::ROW_H as usize).min(vh / 2);
    if band == 0 || w == 0 || dst.len() < vh * w {
        return vh;
    }
    let tb = e.st.timeline.tb;
    if let Some(ms) = pts_ms {
        e.st.seek(tick_of(tb, ms));
    }
    edit_refit(e, &live, w as u32); let l = view::Layout::of_role(view::Role::Tracks, w as u32, band as u32, &e.st).anchor(e.view, e.st.playhead); // STRIAZOOMFITTHREE (SR9040): refit on a width change (file tail). STRIAZOOMFITMORE (SR965): the fit's anchored view, THE rule the host face applies (file tail)
    let over = entry_over(&e.entry, &e.st.timeline); // STRIAUNITEDK part 2 (SR1317): the open entry line and its hint take the note's row (file tail)
    let mut stack: Option<String> = None; // STRIAUNITEDK part 2 (SR1318): the stack note `view_stack` reads from its step (file tail)
    let mut lab = ViewLabels(0);
    let drag = e.face.drag; // ONEKEYSKERNEL (SR10254): the live drag is the face core's state
    let shown = drag.as_ref().and_then(|d| d.shown(&e.st));
    let st = shown.as_ref().unwrap_or(&e.st);
    let th = thumbs_band(&live, l); let px = pack(&help_over(band_meters(band_note_paint(view::paint_snap_badge(view::paint_drag(band_tc(view_stack(view::paint_in(st, l, view::Order::Rgba, Some(&mut lab as &mut dyn view::Text), None, th.as_deref().and_then(|t| t.as_ref()).map(|t| t as &dyn view::PeakSource)), l, st, &mut stack), l, st, &mut lab), l, view::Order::Rgba, drag.as_ref()), l, view::Order::Rgba, e.face.snap_off), l, over.as_deref(), stack.as_deref()), l, pts_ms.is_some(), e.st.timeline.fps()), l, &e.help_table, &e.hs)); drop(th);   // STRIAKTC (SR9018): the playhead timecode at the ruler's right end, under the drag guide (file tail) // STRIAKTHUMBS (LEDGER SR9019): the Player's stills through the painter's thumb hook, the layout recorded for the job's want (file tail) // STRIAHELPTHREE (LEDGER SR9043): the keys help over the band, nothing while hidden (file tail) // STRIAKMETER (SR9058): the level meters over the band, timeline_core's strip (file tail) // STRIAKINSERTALL (SR9090): the band's note in the ruler row, nothing without one (file tail) // STRIAKSNAPSHOW (SR9104): the snap-off badge, the host's painter (file tail) // STRIAKSTACKPAINT (SR9143): the stack's layer badges, the host's painter (file tail)
    let y0 = vh - band; band_note(&live, y0, l); // NLE6FACEDRAG (rmbp-ledger B975): the layout painted is the layout a press hits (file tail)
    dst[y0 * w..vh * w].copy_from_slice(&px);
    if !e.said {
        e.said = true;
        serial_println!("[nle] view w={} h={} rows={} at={} labels={}", w, band, rows, e.st.playhead, lab.0);
    }
    y0
}

/// NLE6KEYSLABELS (rmbp-ledger B968): a zoom key on the Player's editor state — `EditorState::verb`'s ONE zoom (the host
/// face's words); the EDL carries no zoom, so nothing is saved. `Some(ms)`: the playhead for the seek door, which
/// re-presents the frame and with it the band at the new zoom; `None`: at a bound, unchanged.
fn edit_zoom(st: &mut timeline_core::editor::EditorState, verb: &str, at: i64) -> Option<u64> {
    let z0 = st.scale(); // STRIAZOOMFITTHREE (SR9040): the scale, so a squeeze step counts
    if !matches!(st.verb(verb), Some(Ok(()))) || st.scale() == z0 {
        serial_println!("[nle] edit {} at={} unchanged", verb, at);
        return None;
    }
    serial_println!("[nle] edit {} at={} zoom={}", verb, at, st.zoom);
    Some(seek_ms(st.timeline.tb, at))
}

/// The cell's top sits this far above the view hook's baseline: the ruler label's baseline is the ruler's top + 9, so the
/// 16-px `Face::Body` cell fills the 16-px ruler exactly.
const LABEL_RISE: f32 = 9.0;

/// NLE6KEYSLABELS (rmbp-ledger B968): the view's label hook over the kernel's ONE text seam — `video::text::draw_with` in
/// `Face::Body` (the fixed 7x16 cell), each covered pixel blended into the band's canvas by `video::font::blend`, inside
/// the hook's clip columns; the host's positions, the kernel's glyphs. Counts the labels drawn (the `[nle] view` line).
struct ViewLabels(usize);

impl timeline_core::view::Text for ViewLabels { fn width(&self, s: &str) -> Option<f32> { Some(super::text::advance(cell_label(s).as_bytes(), false, super::text::Face::Body) as f32) } // STRIALABELELIDE (SR9271): the label is fitted by the advance draw_with uses (file tail)
    fn text(&mut self, c: &mut timeline_core::view::Canvas, s: &str, x: f32, baseline: f32, clip: (i32, i32)) {
        let s = cell_label(s); let s = &*s; let (w, h) = (c.w as isize, c.h as isize); // STRIALABELELIDE (SR9271): the ellipsis drawn as three dots (file tail)
        let (lo, hi) = (clip.0.max(0) as isize, (clip.1 as isize).min(w));
        if x < 0.0 || x as isize >= hi {
            return;
        }
        let x = x as usize;
        let l = timeline_core::view::LABEL;
        let ink = (l[0] as u32) << 16 | (l[1] as u32) << 8 | l[2] as u32;
        let (ri, bi) = match c.order {
            timeline_core::view::Order::Rgba => (0, 2),
            timeline_core::view::Order::Bgra => (2, 0),
        };
        let top = (baseline - LABEL_RISE) as isize;
        let px = &mut c.px;
        let _ = super::text::draw_with(s.as_bytes(), false, super::text::Face::Body, x, top, (hi - x as isize) as usize, ink, &mut |gx, gy, a| {
            if gx < lo || gx >= hi || gy < 0 || gy >= h {
                return;
            }
            let i = ((gy * w + gx) * 4) as usize;
            let Some(p) = px.get_mut(i..i + 4) else { return };
            let bg = (p[ri] as u32) << 16 | (p[1] as u32) << 8 | p[bi] as u32;
            let o = super::font::blend(bg, ink, a);
            p[ri] = (o >> 16) as u8;
            p[1] = (o >> 8) as u8;
            p[bi] = o as u8;
        });
        self.0 += 1;
    }
}
// ── KERNELSCALECONVERT (rmbp-ledger B971): the frame's planes, converted where they are used ─────────────────────────────
// handlers.md §5 NLEPROBE-HDR's KERNEL-SCALE-CONVERT. A decoded VP8 / AV1 picture rides the queue as the decoder's own planes
// (`vp8_core::Yuv420`, `av1_core::image::Planes`) with the track's colour. A consumer that needs the whole picture (the
// exporter, `edl_mix`, the `coded` and face-preview hashes) calls [`Px::rgb`]: the existing full conversion (`colour_rgba_vp8`
// / `colour_rgba_av1` -> `pack`), once, cached, so every pin hashes the bytes it hashed before. The present path
// ([`Frame::rows`]) converts only the rows the window shows: VP8 (Nearest, KERNELSCALEONEARM B980: no gathered scratch rows) and
// AV1 (Bilinear) through ONE `sampled`, one sampled source row at a time by `yuv_core::to_rgba_cols`
// over the distinct sampled columns only (KERNELSCALECOLS B978; its neighbour chroma read from the whole planes), the output
// gathered from them; every row and column index is the
// scaler's own. Bit for bit the full conversion then nearest-sampled. A dropped or run-up frame converts nothing. One holder
// at a time (the job, the queue under `JOB`, the presenting pass, the poster under `POSTER`): no lock of its own.

/// A frame's pixels: 0RGB, or a decoder's planes converted on first use ([`Px::rgb`]).
pub struct Px {
    src: Src,
    rgb: core::cell::OnceCell<Vec<u32>>,
}

/// What a [`Px`] was made from.
enum Src {
    /// 0RGB (utp1, the stand-in, the EDL black, a mixed frame): the cell holds it.
    Rgb,
    Vp8(vp8_core::Yuv420, Option<Colour>),
    Av1(Box<av1_core::image::Planes>, Option<Colour>),
}

impl From<Vec<u32>> for Px {
    fn from(px: Vec<u32>) -> Px {
        Px { src: Src::Rgb, rgb: core::cell::OnceCell::from(px) }
    }
}

impl Px {
    /// A decoder's planes, not yet converted.
    fn planes(src: Src) -> Px {
        Px { src, rgb: core::cell::OnceCell::new() }
    }

    /// The whole picture as 0RGB: converted on the first call (byte for byte the decode job's former conversion), then cached.
    pub fn rgb(&self) -> &[u32] {
        self.rgb.get_or_init(|| match &self.src {
            Src::Vp8(y, c) => pack(&colour_rgba_vp8(y, *c)),
            Src::Av1(p, c) => pack(&colour_rgba_av1(p, *c)),
            Src::Rgb => Vec::new(),
        })
    }
}

/// A `w x h` 0RGB buffer as a mono `Picture<u32>` (how `nearest_rows` samples packed pixels).
fn mono(w: usize, h: usize, px: &[u32]) -> yuv_core::Picture<'_, u32> {
    yuv_core::Picture { w, h, y: px, u: &[], v: &[], y_stride: w, uv_stride: 0, ss: (0, 0), mono: true, bit_depth: 8, full: true }
}

impl Frame {
    /// Every sample [`Frame::rows`] reads lies inside the frame's pixels (`w`, `h` > 0).
    pub fn fits(&self) -> bool {
        match (self.px.rgb.get(), &self.px.src) {
            (Some(px), _) => yuv_core::scale::fits(&mono(self.w, self.h, px)),
            (None, Src::Vp8(y, c)) => yuv_core::scale::fits(&vp8_picture(y, *c).0),
            (None, Src::Av1(p, c)) => yuv_core::scale::fits(&av1_picture(p, *c).0),
            (None, Src::Rgb) => false,
        }
    }

    /// The frame nearest-sampled to `dw x dh`, each output row handed to `row(r, 0RGB)`: a cached or 0RGB frame through
    /// `nearest_rows` (KERNELSCALEONE's blit); planes convert only the shown rows. `fits()`; `dw`, `dh` > 0.
    pub fn rows(&self, dw: usize, dh: usize, row: impl FnMut(usize, &[u32])) {
        self.rows_in(None, dw, dh, row)
    }

    /// KERNELPRESENTROWS (rmbp-ledger B1002): [`Frame::rows`] over the source rect `src` (inside the frame; None = the whole
    /// frame): output row `r` from source row `src.y + r * src.h / dh`, column `c` from `src.x + c * src.w / dw`
    /// (`Canvas::blit_policy`'s positions); planes convert only those rows' sampled columns.
    pub fn rows_in(&self, src: Option<yuv_core::scale::Rect>, dw: usize, dh: usize, mut row: impl FnMut(usize, &[u32])) {
        let mut out = alloc::vec![0u32; dw];
        match (self.px.rgb.get(), &self.px.src) {
            (Some(px), _) => {
                let s = src.unwrap_or(yuv_core::scale::Rect { w: self.w, h: self.h, x: 0, y: 0 });
                let pic = yuv_core::Picture { w: s.w, h: s.h, y: &px[s.y * self.w + s.x..], y_stride: self.w, ..mono(self.w, self.h, px) };
                yuv_core::scale::nearest_rows(&pic, dw, dh, &mut out, &mut [], &mut [], |r, s| row(r, s.y))
            }
            (None, Src::Vp8(y, c)) => {
                let (p, m) = vp8_picture(y, *c);
                sampled(&p, m, yuv_core::Chroma::Nearest, src, dw, dh, &mut out, &mut row); // KERNELSCALEONEARM (rmbp-ledger B980): the AV1 arm's column list, Nearest (file tail)
            }
            (None, Src::Av1(pl, c)) => {
                let (p, m) = av1_picture(pl, *c);
                sampled(&p, m, yuv_core::Chroma::Bilinear, src, dw, dh, &mut out, &mut row); // KERNELSCALECOLS (B978): the distinct sampled source columns only
            }
            (None, Src::Rgb) => {}
        }
    }
}

/// A VP8 picture as yuv_core's `Picture` (8-bit 4:2:0) and the track colour's matrix: the ONE pick at the picture's size
/// (`colour_rgba_vp8`'s and the shown rows').
fn vp8_picture(y: &vp8_core::Yuv420, c: Option<Colour>) -> (yuv_core::Picture<'_, u8>, yuv_core::Matrix) {
    let (w, h) = (y.width as usize, y.height as usize);
    let (m, full) = yuv_core::pick(c.map(|c| c.matrix), c.and_then(|c| c.full_range), y.width, y.height);
    (yuv_core::Picture { w, h, y: &y.y, u: &y.u, v: &y.v, y_stride: w, uv_stride: y.chroma_width() as usize, ss: (1, 1), mono: false, bit_depth: 8, full }, m)
}

/// An AV1 picture as av1_core's own `picture` with the pick's range, and the matrix (`colour_rgba_av1`'s and the shown rows').
fn av1_picture(planes: &av1_core::image::Planes, c: Option<Colour>) -> (yuv_core::Picture<'_, u16>, yuv_core::Matrix) {
    let (m, full) = yuv_core::pick(c.map(|c| c.matrix), c.and_then(|c| c.full_range), planes.width, planes.height);
    (yuv_core::Picture { full, ..av1_core::image::picture(planes) }, m)
}

// ── AV1INBANDSWITCH (LEDGER SR373): a new sequence header mid-stream re-picks the colour (handlers.md §5 NLEPROBE-HDR) ──────────
// `Pic::decode_raw`'s Av1 arm decides each frame's colour right after the decode: the open's (`Track::colour`) until the decoder's
// current sequence header states other code points than the first decoded one, then av1_core's ONE rule
// (`StreamDecoder::switch` / `switch_codes`: a field the open took from the bitstream follows the new header, a container-stated
// one stays), the host `Av1Decoder`'s too. Wire: `[vplay] colour switch at <pts ticks> matrix=<a>-><b> range=<full|limited>`, once
// per change, printed here (in decode_raw), never at the conversion.

/// AV1INBANDSWITCH (SR373): the colour an AV1 frame converts by, `c` the open's; the switch line on a change.
fn inband_colour(d: &mut av1_core::image::StreamDecoder, c: Option<Colour>, pts: i64) -> Option<Colour> {
    let (now, changed) = d.switch(c.map(|c| (c.primaries, c.transfer, c.matrix, c.full_range)));
    let full = now.map_or(c.and_then(|c| c.full_range), |n| n.3);
    if let Some((a, b)) = changed {
        serial_println!("[vplay] colour switch at {} matrix={}->{} range={}", pts, a, b, if full == Some(true) { "full" } else { "limited" });
    }
    match now {
        Some((primaries, transfer, matrix, full_range)) => Some(Colour { primaries, transfer, matrix, full_range, mastering: c.and_then(|c| c.mastering), light: c.and_then(|c| c.light) }),
        None => c,
    }
}

// ── H264ENCPLANES (rmbp-ledger B973): the exporter takes an unmixed picture's planes (handlers.md §5 NLEPROBE-HDR's H264ENC-PLANES) ──
// At the export call a frame still holding the decoder's planes (`Src::Vp8` / `Src::Av1`) is UNMIXED: `edl_mix` leaves a mixed
// frame as `Src::Rgb`, and a gap's black, the stand-in and utp1 are `Src::Rgb` too. An 8-bit 4:2:0 picture (every VP8; AV1 at 8
// bits, not mono, 4:2:0, its u16 samples narrowed by a plain copy) goes to the exporter as h264enc_core planes with the frame's
// colour; the exporter decides whether they match its file's colour (`export.rs` `Exp::push`). Any other frame gives None and
// its RGBA on demand (`Px::rgb`, the cached conversion), so an unmixed 8-bit frame converts nothing. 10-bit / 4:4:4 / mono
// pictures take the RGBA path (H264ENC-PLANES-HI owed).

/// The EDL job's frame into the exporter: its planes when unmixed 8-bit 4:2:0, else None; its RGBA only if the exporter asks.
/// NLESIZEPOLICY (LEDGER SR394): `fit` is the step's reel's size policy (`timeline_core::Source::size_policy`), for the export's size switch.
fn export_frame(jid: u32, tb: timeline_core::Timebase, total: u64, f: &Frame, fit: timeline_core::SizePolicy) -> Result<(), String> {
    let narrow = |s: &[u16]| s.iter().map(|&x| x as u8).collect::<Vec<u8>>();
    let av1 = match &f.px.src {
        Src::Av1(p, _) if p.bit_depth == 8 && !p.mono && (p.ss_x, p.ss_y) == (1, 1) => Some((narrow(&p.y), narrow(&p.u), narrow(&p.v))),
        _ => None,
    };
    let planes = match (&f.px.src, &av1) {
        (Src::Vp8(y, c), _) => Some((h264enc_core::Yuv420 { width: y.width, height: y.height, y: &y.y, u: &y.u, v: &y.v, y_stride: y.width as usize, uv_stride: y.chroma_width() as usize }, *c)),
        (Src::Av1(p, c), Some((py, pu, pv))) => Some((h264enc_core::Yuv420 { width: p.width, height: p.height, y: py, u: pu, v: pv, y_stride: p.width as usize, uv_stride: p.chroma_width() as usize }, *c)),
        _ => None,
    };
    super::export::frame(jid, tb, total, f.w, f.h, fit, planes, || unpack(f.px.rgb()))
}

// ── NLE6FACEDRAG (rmbp-ledger B975): pointer drags on the view band — the host's ONE `view::Drag` over the painted layout ─────
// handlers.md §5 NLE6's NLE6FACE-DRAG. [`view_band`] notes the layout it PAINTED ([`band_note`]: the job's path, the band's top
// row in the Player's surface, the `Layout`), so a press hits what was drawn (the host face's rule). The Player's pointer door
// (player.rs `edit_press_route`, the picture arm of `press_route`; the capture seam for the motion and the release) hands
// surface px to [`edit_press`], the motion to [`edit_drag_move`] (router depth, no I/O), and the pass runs [`edit_drag_end`]
// after the release. ONEKEYSKERNEL (LEDGER SR10254): the three are timeline_core `face::press` / `face::drag_move` /
// `face::release` on the Player's ONE `face::State` (in `Edit`, beside the editor state) and perform their answers: the
// commit's ONE `Drag::finish`, the EDL saved by [`edit_save`] (the ONE save the keys use too), the playhead handed to the
// seek door (a commit, a scrub, a click, a Shift point removal). A ruler press seeks the band's playhead at the press, a
// still release is a click, a press on an empty track spot the marquee (a selection, no save).
// Wire: `[nle] drag press <kind> at=<tick> track=<n> clip=<n>`, `[nle] drag <move|trim-in|trim-out> from=<tick> to=<tick>
// clips=<n> undo=<n> saved=<bytes|refused(..)>`, `[nle] drag <kind> from= to= unchanged|refused (<why>)`, `[nle] drag scrub
// to=`, `[nle] drag click at= selected=`, `[nle] drag marquee from= to= selected=<n>`. Witness: player.rs `tests nle` (`drag=`).

/// The layout [`view_band`] last painted: `(job path, band top row, layout)`.
static BAND: crate::sync::Mutex<Option<(String, usize, timeline_core::view::Layout)>> = crate::sync::Mutex::new(None);

/// [`view_band`]'s note of what it painted (a try: a press reading it skips one frame's note).
fn band_note(live: &str, y0: usize, l: timeline_core::view::Layout) {
    let Some(mut b) = BAND.try_lock() else { return };
    match b.as_mut() {
        Some(n) if n.0 == live => {
            n.1 = y0;
            n.2 = l;
        }
        _ => *b = Some((String::from(live), y0, l)),
    }
}

/// The view band painted for the EDL at `path`: `(band top row in the Player's surface, layout)` (the witness reads it).
pub fn band_layout(path: &str) -> Option<(usize, timeline_core::view::Layout)> {
    let g = BAND.try_lock()?;
    g.as_ref().filter(|b| b.0 == path).map(|b| (b.1, b.2))
}

/// The EDL's stem (`/home/NLEKEY.EDL` -> `NLEKEY`): its `TITLE:` and the NLE window's title.
pub fn edl_stem(path: &str) -> &str {
    let leaf = path.rsplit('/').next().unwrap_or(path);
    if is_edl(leaf) { &leaf[..leaf.len() - 4] } else { leaf }
}

/// THE save of an edited timeline (keys and drags): timeline_core's ONE writer (`edl::write`, titled by the stem) through
/// export.rs `write_file`; the bytes written, or `refused(<why>)`.
fn edit_save(path: &str, tl: &timeline_core::Timeline) -> String {
    match timeline_core::edl::write(tl, edl_stem(path)) {
        Ok(text) => match job_actor().and_then(|a| super::export::write_file(&a, path, text.as_bytes())) {
            Ok(n) => alloc::format!("{}", n),
            Err(e) => alloc::format!("refused({})", e),
        },
        Err(e) => alloc::format!("refused({})", e),
    }
}

fn drag_word(k: timeline_core::view::DragKind) -> &'static str {
    k.drag_word() // STRIAKDRAGNOTES (SR9170): the kind's word lifted into timeline_core view.rs `DragKind::drag_word` (file tail; the fold 469ede736 named it drag_word beside the undo word `DragKind::word`)
}

/// The press's peaks for timeline_core `face::press`'s onset magnets: the band's thumbs cache when it holds this EDL, else
/// none (ONEKEYSKERNEL SR10254). The mix's ONE gain curve either way.
struct NoPeaks;

impl timeline_core::view::PeakSource for NoPeaks {
    fn peaks(&self, _src: timeline_core::SourceId) -> Option<&timeline_core::view::Peaks> {
        None
    }
    fn gain_q16(&self, cdb: i32) -> i64 {
        audio_core::ramp::gain_q16(cdb)
    }
}

/// The modifiers the kernel knows at a press (ONEKEYSKERNEL SR10254): Shift and Option from the latest HID report
/// (`keymap::shift_held` / `option_held`). keymap.rs has no Control reader, so Ctrl / Cmd slip is not passed (as before).
fn press_mods() -> timeline_core::face::Mods {
    let mut m = 0;
    if crate::video::keymap::shift_held() {
        m |= timeline_core::keys::SHIFT;
    }
    if crate::video::keymap::option_held() {
        m |= timeline_core::keys::ALT;
    }
    timeline_core::face::Mods::Known(m)
}

/// **A press at surface px `(x, y)`** on the Player's EDL at `path` (router depth: try-locks, no I/O). ONEKEYSKERNEL
/// (SR10254): the band hit is the kernel's (its surface geometry); the press itself is timeline_core `face::press` (the
/// face's ONE press order: the snap badge, the onset magnets, the gain badge, the transition / crossfade edge, the widget
/// pick, the envelope / opacity point, `begin_grab`, `begin_with` rolled, a ruler press seeking at the press) and this fn
/// performs its answer. `true`: taken (the Player captures the pointer); `false` off the band or nothing under it.
pub fn edit_press(path: &str, x: usize, y: usize) -> bool {
    use timeline_core::face::{Input, Pressed};
    let Some((y0, l)) = band_layout(path) else { return false };
    if y < y0 || y >= y0 + l.h as usize || x >= l.w as usize {
        return false;
    }
    let Some(mut g) = EDIT.try_lock() else { return false };
    let Some(e) = g.as_mut().filter(|e| e.path == path) else { return false };
    let input = Input::Press { x: x as f64, y: (y - y0) as f64, mods: press_mods() };
    press_word_take(); // STRIAUNITEDK review round (SR10259): a word an earlier press posted and no release ran goes
    let next = face_walk(e, &timeline_core::face::Event { input: Some(input), from: timeline_core::face::Surfaces::default() }, true); // STRIAUNITEDK part 2 (SR10259): the core's ONE input order first (the history note's clear, SR1318; the help takes a press while it shows, SR1316)
    match next {
        Next::Done(_) => return true,
        Next::Band => {}
        Next::Line(line) => { // a line a press hands on runs on the pass, never at router depth (the word road saves); none reaches here today
            serial_println!("[nle] line {} not run at router depth", line);
            return true;
        }
    }
    let th = THUMBS.try_lock();
    let kt = th.as_ref().and_then(|t| t.as_ref()).filter(|t| t.path == path);
    let peaks: &dyn timeline_core::view::PeakSource = match kt {
        Some(t) => t,
        None => &NoPeaks,
    };
    let at = timeline_core::face::At { layout: l, peaks, split: true, meter: None };
    let Some(p) = timeline_core::face::press(&input, &mut e.face, &mut e.st, &at) else { return false };
    drop(th);
    let plan = timeline_core::face::perform::pressed(&p, &e.st); // STRIAUNITEDK (SR10259): what the press asks of the face is the core's plan
    match &p { // every answer, no wildcard: the wire and the word road
        Pressed::Verb(w) => press_word_post(*w), // STRIAKSNAPSHOW (SR9104): the snap-off badge's word; STRIAUNITEDK review round (SR10259): ANY word the press answers, the host's `self.verb(w)` (nle_face.rs:462), run on the pass by the word road (it may save: never at router depth)
        Pressed::Taken(_) | Pressed::Began(_) => {}
        Pressed::Refused(why) => {
            let (t, i) = l.transition_at(&e.st.timeline, x as f64, (y - y0) as f64).unwrap_or((0, 0));
            serial_println!("[nle] press transition track={} idx={} refused ({})", t, i, why);
        }
    }
    let taken = match &p { Pressed::Began(_) => e.face.drag.is_some() || plan.repaint, _ => true };
    if !taken {
        return false;
    }
    e.y0 = y0;
    match e.face.drag {
        Some(d) => serial_println!("[nle] drag press {} at={} track={} clip={}", drag_name(&d), d.origin_tick, d.track, d.idx),
        None => {
            if let (Pressed::Taken(true), Some((t, i))) = (&p, e.st.transition) {
                serial_println!("[nle] press transition track={} idx={} selected", t, i);
            }
        }
    }
    let drag = e.face.drag.is_some();
    drop(g);
    SCRUB_SOUGHT.store(i64::MIN, Ordering::Release); SCRUB_WANT.store(i64::MIN, Ordering::Release); // STRIAKSCRUB (SR9060): a press starts a fresh scrub (file tail)
    edit_router(Plan { repaint: plan.repaint || drag, ..plan }); // NLE6DRAGSNAP (rmbp-ledger B977): the selection shows (file tail); STRIAUNITEDK (SR10259): a ruler scrub's press posts its tick for the pass
    true
}

/// The pointer moved to surface px `(x, y)` during a drag (router depth: locks tried, no I/O). ONEKEYSKERNEL (SR10254):
/// timeline_core `face::drag_move`; the band repaints only when the answer says it changed (the seat's ruling, SR1308).
pub fn edit_drag_move(x: usize, y: usize) {
    use timeline_core::face::{Input, Moved};
    let Some(l) = BAND.try_lock().and_then(|b| b.as_ref().map(|n| n.2)) else { return };
    let Some(mut g) = EDIT.try_lock() else { return };
    let Some(e) = g.as_mut() else { return };
    let input = Input::Move { x: x as f64, y: y as f64 - e.y0 as f64 };
    let Some(m) = timeline_core::face::drag_move(&input, &mut e.face, &mut e.st, l) else { return };
    match m { Moved::Header { .. } | Moved::Grade(_) | Moved::Hover(_) | Moved::Drag { .. } => {} } // every answer: a new one is a build error here
    let plan = timeline_core::face::perform::moved(&m, &e.st); // STRIAUNITEDK (SR10259): the core's plan: repaint on a change; a scrub step posts its tick for the pass and asks its sound
    drop(g);
    edit_router(plan); // NLE6DRAGSNAP (rmbp-ledger B977): the band follows the drag (file tail)
}

/// **The release, on the pass** (the Player posts it after the last motion, so `face.pointer` is the release point).
/// ONEKEYSKERNEL (SR10254): timeline_core `face::release` decides the arm; this fn performs it: a commit (ONE
/// `Drag::finish`, the EDL saved), a scrub's or a click's seek, a set toggle, a Shift point removal (saved). `Some(ms)`:
/// the playhead for the seek door; `None`: nothing to restart.
pub fn edit_drag_end(path: &str) -> Option<u64> {
    use timeline_core::face::Input;
    BAND_DIRTY.store(true, Ordering::Release); // NLE6DRAGSNAP (rmbp-ledger B977): the guide and preview go (file tail)
    SCRUB_WANT.store(i64::MIN, Ordering::Release); // STRIAUNITEDK (SR10259): the release's own seek supersedes a posted scrub step
    let mut g = EDIT.lock();
    let e = g.as_mut().filter(|e| e.path == path)?;
    let Some(l) = BAND.lock().as_ref().filter(|b| b.0 == path).map(|b| b.2) else {
        e.face.drag = None;
        return None;
    };
    let (px, py) = e.face.pointer.unwrap_or((0.0, 0.0));
    let input = Input::Release { x: px, y: py, mods: press_mods() };
    match face_walk(e, &timeline_core::face::Event { input: Some(input), from: timeline_core::face::Surfaces::default() }, false) { // STRIAUNITEDK part 2 (SR10259): the core's ONE input order first (a release dismisses a shown help, SR1316)
        Next::Done(r) => return r,
        Next::Band => {}
        Next::Line(line) => {
            let ms = seek_ms(e.st.timeline.tb, e.st.playhead);
            drop(g);
            return edit_line(path, &line, ms);
        }
    }
    let peaks = NoPeaks;
    let at = timeline_core::face::At { layout: l, peaks: &peaks, split: true, meter: None };
    let r = timeline_core::face::release(&input, &mut e.face, &mut e.st, &at);
    if r.as_ref().is_some_and(|r| r.quiet) {
        BAND_NOTE.lock().clear(); // STRIAUNITEDK part 3 (SR10259): the host's (nle_face.rs:489): a quiet release's live line goes; the arm's note replaces it
    } // STRIAFACEBINB (SR1310): the release carries the modifier facts (the bin release reads them; the band release reads none)
    let ms = seek_ms(e.st.timeline.tb, e.st.playhead);
    let back = match r {
        Some(r) => release_arm(path, g, r.arm),
        None => {
            drop(g);
            None
        }
    };
    match press_word_take() { // STRIAUNITEDK review round (SR10259): the press's word, on the pass after its release (the host runs it at the press: QUEUE NLE-KERNEL-BADGE-TIMING)
        Some(w) => edit_word_road(path, w, ms, false).or(back),
        None => back,
    }
}

/// STRIAUNITEDK review round (SR10259): the word a band press answered (`Pressed::Verb`), posted at router depth for the
/// pass ([`edit_drag_end`] runs it through [`edit_word_road`] after the release). Lock order: EDIT -> PRESS_WORD; never
/// held while EDIT is taken.
static PRESS_WORD: crate::sync::Mutex<Option<&'static str>> = crate::sync::Mutex::new(None);

/// Router depth: post `w` (a busy lock drops it, said on the wire).
fn press_word_post(w: &'static str) {
    match PRESS_WORD.try_lock() {
        Some(mut g) => *g = Some(w),
        None => serial_println!("[nle] press word {} dropped (busy)", w),
    }
}

/// Take the posted word (the pass, or a press clearing a stale one: a try at router depth).
fn press_word_take() -> Option<&'static str> {
    PRESS_WORD.try_lock().and_then(|mut g| g.take())
}

/// STRIAUNITEDK (SR10259): THE performer of a release's arm (the pass; `g` the EDIT lock [`edit_drag_end`] took; `tests nleplan`
/// hands it an arm too): every arm, no wildcard, writes its wire line; then the core's plan (`face::perform::released`) is
/// executed by [`edit_pass_plan`]: the save, the repaint, the sound, the seek door's ms. A Commit calls `Drag::finish` ONCE
/// first (the release's contract) and hands the plan whether the timeline changed.
fn release_arm(path: &str, mut g: crate::sync::MutexGuard<'static, Option<Edit>>, arm: timeline_core::face::ReleaseArm) -> Option<u64> {
    use timeline_core::face::{Clicked, ReleaseArm};
    use timeline_core::view::DragKind;
    let e = g.as_mut().filter(|e| e.path == path)?;
    let st = &mut e.st;
    let mut commit_plan: Option<Plan> = None;
    let line: Option<String> = match &arm {
        ReleaseArm::Commit(d) => {
            let d = *d;
            let word = drag_name(&d); // STRIAKROLL (LEDGER SR9003): a rolled drag says roll (file tail)
            let (from, to) = (d.origin_tick, d.origin_tick + d.delta);
            let snapped = timeline_core::face::perform::snap_word(&d, st.playhead); // STRIAUNITEDK (SR10259): the snap word is the core's
            let (plan, r) = { // STRIAUNITEDK part 3 (SR10259): THE performer of the Commit arm is the core's (`perform::commit`, STRIAFACENOTES SR1320): the ONE `Drag::finish` and its notes in the host's order on the row; `tc` None reads ticks through `view::note_ticks`, as before
                let mut ns = BAND_NOTE.lock();
                let out = timeline_core::face::perform::commit(&mut e.face, st, &mut ns, d, None);
                if let Some(n) = ns.note.as_ref() {
                    serial_println!("[nle] note {}", n);
                }
                out
            };
            commit_plan = Some(plan);
            match r { // the wire lines, serial only (the row shows the core's notes)
                Ok(()) if d.kind == DragKind::Marquee => {
                    serial_println!("[nle] drag marquee from={} to={} selected={}", from, to, st.set.len());
                    None
                }
                Ok(()) if plan.save => {
                    let clips: usize = st.timeline.tracks.iter().map(|t| t.clips.len()).sum();
                    Some(alloc::format!("drag {} from={} to={} snapped={} clips={} undo={}", word, from, to, snapped, clips, st.undo_depth()))
                }
                Ok(()) => {
                    serial_println!("[nle] drag {} from={} to={} unchanged", word, from, to);
                    None
                }
                Err(why) => {
                    serial_println!("[nle] drag {} from={} to={} refused ({})", word, from, to, why);
                    None
                }
            }
        }
        ReleaseArm::Scrubbed => {
            serial_println!("[nle] drag scrub to={}", st.playhead);
            None
        }
        ReleaseArm::Click(Some(Clicked::Seeked)) => { // THE ONE BEHAVIOUR (SR1308): a still release is a click
            serial_println!("[nle] drag click at={} selected={}", st.playhead, st.set.len());
            None
        }
        ReleaseArm::Click(_) => None, // a click that seeked nothing (the kernel holds no header column and no meter press)
        ReleaseArm::Toggled => { // STRIAKMULTISEL (LEDGER SR9020): a shift still-release on a member (the core's `release_still`)
            serial_println!("[nle] drag toggle selected={}", st.set.len());
            None
        }
        ReleaseArm::EnvDel { clip, s, points, result } => { // STRIAGAINENVDEL (SR9110): a Shift still-release removes the point; STRIAUNITEDK part 3: its row text is the core's (`gain_env_del_said`), written as the host writes it (nle_face.rs:11384)
            band_said(timeline_core::face::notes::gain_env_del_said(clip, *s, *points, result));
            point_wire(*s, result, st.undo_depth())
        }
        ReleaseArm::OpacityDel { clip, s, result } => { // STRIAOPACITYDRAGDEL (SR9138); part 3: `opacity_key_del_said` (nle_face.rs:12129)
            band_said(timeline_core::face::notes::opacity_key_del_said(clip, *s, result));
            point_wire(*s, result, st.undo_depth())
        }
        ReleaseArm::Track { from, to, names, result, .. } => { // the kernel holds no header column: not reached today
            band_error_set(timeline_core::face::notes::track_moved_note(*from, *to, names, result)); // part 3: the host writes it on the error line (nle_face.rs:18803)
            match result {
                Ok(()) => Some(alloc::format!("drag track from={} to={} undo={}", from, to, st.undo_depth())),
                Err(why) => {
                    serial_println!("[nle] drag track from={} to={} refused ({})", from, to, why);
                    None
                }
            }
        }
        ReleaseArm::Graded { grade, result } => match result { // the kernel arms no grade slider: not reached today; part 3: the host's writes (nle_face.rs:19622)
            Ok(()) => {
                BAND_NOTE.lock().error = None;
                band_note_set(timeline_core::face::notes::grade_slider_line(*grade));
                Some(alloc::format!("drag grade undo={}", st.undo_depth()))
            }
            Err(why) => {
                band_error_set(timeline_core::editor::drag_refusal_note(why));
                serial_println!("[nle] drag grade refused ({})", why);
                None
            }
        },
        ReleaseArm::Badge => None, // STRIAKSNAPSHOW (SR9104): the badge press's release
    };
    let plan = commit_plan.unwrap_or_else(|| timeline_core::face::perform::released(&arm, st, false));
    let tb = st.timeline.tb;
    let tl = plan.save.then(|| st.timeline.clone());
    drop(g);
    edit_pass_plan(path, plan, tb, tl, line)
}

/// STRIAUNITEDK part 3 (SR10259): a core `Said` on the row as the host writes it (`Note` -> the ONE writer, `Error` -> the
/// error line).
fn band_said(said: timeline_core::face::notes::Said) {
    match said {
        timeline_core::face::notes::Said::Note(n) => band_note_set(n),
        timeline_core::face::notes::Said::Error(e) => band_error_set(e),
    }
}

/// A Shift point removal's wire line (serial only): the removal, or its refusal.
fn point_wire(s: i64, result: &Result<(), timeline_core::EditError>, undo: usize) -> Option<String> {
    match result {
        Ok(()) => Some(alloc::format!("drag point removed at={} undo={}", s, undo)),
        Err(why) => {
            serial_println!("[nle] drag point from={} to={} refused ({})", s, s, why);
            None
        }
    }
}

/// STRIAUNITEDK (SR10259): a core plan executed on the pass (the EDIT lock dropped): `save` writes the EDL through
/// [`edit_save`] and appends `saved=` to `line` (the arm's wire line, said on the band too), `repaint` marks the band, the
/// sound goes to [`edit_effect`], `seek` becomes the seek door's ms ([`seek_ms`]).
fn edit_pass_plan(path: &str, plan: Plan, tb: timeline_core::Timebase, tl: Option<timeline_core::Timeline>, line: Option<String>) -> Option<u64> {
    match (tl, line) {
        (Some(tl), line) => {
            let saved = edit_save(path, &tl); // NLE6FACEDRAG (rmbp-ledger B975): the ONE save, shared with the key door
            serial_println!("[nle] {} saved={}", line.unwrap_or_else(|| String::from("edit")), saved); // STRIAUNITEDK part 3: the wire only; the row shows the core's notes
        }
        (None, Some(line)) => serial_println!("[nle] {}", line),
        (None, None) => {}
    }
    if plan.repaint {
        BAND_DIRTY.store(true, Ordering::Release);
    }
    edit_effect(plan.sound);
    plan.seek.map(|t| seek_ms(tb, t))
}

/// STRIAUNITEDK (SR10259): a core plan executed at router depth (a press, a move: no I/O, so no save; a plan asking one is
/// refused on the wire, which the core's tests say never happens): `repaint` marks the band, `seek` is posted for the pass
/// ([`SCRUB_WANT`], taken by [`scrub_pass`]), the sound goes to [`edit_effect`].
fn edit_router(plan: Plan) {
    if plan.save {
        serial_println!("[nle] plan save refused (router depth: a press or a move changes no document)");
    }
    if plan.repaint {
        BAND_DIRTY.store(true, Ordering::Release);
    }
    if let Some(t) = plan.seek {
        SCRUB_WANT.store(t, Ordering::Release);
    }
    edit_effect(plan.sound);
}

/// STRIAUNITEDK (SR10259): THE performer of a core `Effect` on this face (one match over every variant: a new one is a
/// build error here).
fn edit_effect(e: Option<timeline_core::face::Effect>) {
    use timeline_core::face::Effect;
    match e {
        None => {}
        Some(Effect::Sound) => {} // the transport's sound: the seek door's restarted job reopens the EDL's sound at 1x and refuses it by name at Nx (`shuttle_sound`)
        Some(Effect::Scrub(_)) => {} // NOT performed, neither a scrub step's burst nor a click's (`Scrub(i64::MIN)`): the EDL's sound is the job's stream (`snd`, opened at a seek point), which has no bounded mode; owed NLE-SCRUB-KERNEL-SOUND and NLE-KERNEL-CLICK-SOUND (docs/dev/QUEUE.md)
        Some(Effect::SourceScrub(_)) => {} // never on this face: it has no source monitor
    }
}

/// Drop a live drag (the Player closed); `true` when one was live (the caller cancels its pointer capture).
pub fn edit_drag_take() -> bool {
    EDIT.lock().as_mut().is_some_and(|e| e.face.drag.take().is_some())
}

// ── KERNELSCALECOLS (rmbp-ledger B978): the AV1 present's column list, its cost, the queue knob (handlers.md §5 NLEPROBE-HDR) ──
// KERNEL-SCALE-BILINEAR-COLS: [`Frame::rows`]' AV1 arm converts each sampled source row over only the DISTINCT sampled source
// columns (`yuv_core::to_rgba_cols`, the ONE loop; Bilinear's far chroma read from the whole planes as before) and gathers the
// output row from them: a 1080p picture in a 640x360 fit converts 360 x 640 = 230,400 pixels per present where it converted
// 691,200; an upscale converts w per row as before; bit for bit the former present. KERNEL-SCALE-PRESENT-COST: [`present`]
// times its `blit_fit` (the conversion and the scale) into `Play` under `PLAY`, reset by every open; `[player] ended ...
// present_us=<mean> present_max_us=<max> queue=<n>` prints it. VPLAY-QUEUE-KNOB: `UNAOS_VPLAY_QUEUE=<1..=16>` at BUILD time
// (`option_env!`, the `UNAOS_PPI` shape: unset or empty = 3, anything else refused by name), [`QUEUE`].

/// The scaler's column map `sxs` (monotone) as its distinct source columns, ascending, and each output column's index into them.
fn distinct(sxs: &[u32]) -> (Vec<u32>, Vec<u32>) {
    let (mut cols, mut at): (Vec<u32>, Vec<u32>) = (Vec::new(), Vec::with_capacity(sxs.len()));
    for &x in sxs {
        if cols.last() != Some(&x) {
            cols.push(x);
        }
        at.push(cols.len() as u32 - 1);
    }
    (cols, at)
}

/// One present's blit, started at cycle `c0`, into the play's cost.
fn present_cost(c0: u64) {
    let dt = crate::arch::now_cycles().saturating_sub(c0);
    let mut p = PLAY.lock();
    p.present_cyc = p.present_cyc.saturating_add(dt);
    p.present_max = p.present_max.max(dt);
}

/// `(mean present us, largest present us, queue depth, filter)` of the play: the `[player] ended` line's cost tokens (the depth and
/// the filter the job started with, KERNELSCALEONEARM B980).
pub fn present_us() -> (u64, u64, usize, &'static str) {
    let p = PLAY.lock();
    let us = crate::video::blitter::cycles_to_us;
    (us(p.present_cyc) / p.presented.max(1), us(p.present_max), QUEUE_LIVE.load(Ordering::Acquire) as usize, filter_word(AREA_LIVE.load(Ordering::Acquire)))
}

/// `UNAOS_VPLAY_QUEUE`: unset or empty = 3 frames; a decimal 1..=16 (0 would never let `room` pass, 16 AV1 1080p frames hold
/// about 100 MB of planes); anything else fails the build by name.
const fn vplay_queue(s: Option<&str>) -> usize {
    let b = match s {
        None => return 3,
        Some(s) => s.as_bytes(),
    };
    if b.is_empty() {
        return 3;
    }
    let (mut v, mut i) = (0usize, 0usize);
    while i < b.len() {
        if b[i] < b'0' || b[i] > b'9' || v > 16 {
            panic!("UNAOS_VPLAY_QUEUE must be 1..=16 frames");
        }
        v = v * 10 + (b[i] - b'0') as usize;
        i += 1;
    }
    if v == 0 || v > 16 {
        panic!("UNAOS_VPLAY_QUEUE must be 1..=16 frames");
    }
    v
}

// ── KERNELSCALEONEARM (rmbp-ledger B980): one present shape for both codecs, the runtime queue depth, the area filter ──────────
// handlers.md §5 NLEPROBE-HDR's KERNEL-SCALE-ONE-ARM, VPLAY-QUEUE-RUNTIME and SCALE-AREA. [`sampled`] is B978's AV1 present
// (the scaler's own index, the distinct sampled source columns, one `yuv_core::to_rgba_cols` per distinct sampled source row,
// the output gathered) generalised over the sample type and the chroma mode; the VP8 arm calls it with `Chroma::Nearest` where
// it gathered three 4:4:4 scratch rows per output row: with no dither the bias is position-free and Nearest reads the same
// luma and chroma sample at (row, column), so the bytes are the gathered row's and the conversions drop to distinct rows x
// distinct columns. The queue depth and the filter are the Player's own `vid` verb (`player::shell_verb`), debugging aids that
// must not outlive a boot (no Principia key): `vid queue <1..=16>` / `vid filter area|nearest` set the NEXT values, every job
// start ([`start_at`]: an open, a seek, the export) latches them into the live ones `room`, `sampled` and `present_us` read.
// [`QUEUE`] (B978's build knob) stays the default depth; the filter defaults to nearest (the pins hash nearest presents). Area
// (`yuv_core::scale::area_rows`, then the ONE converter) applies to a planes frame downscaled 2x or more; a 0RGB frame stays
// nearest. Atomics only: no lock.

static QUEUE_NEXT: AtomicU32 = AtomicU32::new(QUEUE as u32);
static QUEUE_LIVE: AtomicU32 = AtomicU32::new(QUEUE as u32);
static AREA_NEXT: AtomicBool = AtomicBool::new(false);
static AREA_LIVE: AtomicBool = AtomicBool::new(false);

/// A picture's planes sampled to `dw x dh` with `up` chroma, each output row handed to `row(r, 0RGB)` through `out` (`dw` long):
/// the area filter on a downscale of 2x or more when the job started with it, else the distinct-columns nearest present.
/// KERNELPRESENTROWS (B1002): `src` (None = the whole picture) is the source rect sampled; the area filter takes the whole picture only.
fn sampled<T: Copy + Into<i32> + Into<u64> + TryFrom<u64>>(p: &yuv_core::Picture<'_, T>, m: yuv_core::Matrix, up: yuv_core::Chroma, src: Option<yuv_core::scale::Rect>, dw: usize, dh: usize, out: &mut [u32], row: &mut impl FnMut(usize, &[u32])) {
    if src.is_none() && AREA_LIVE.load(Ordering::Acquire) && (p.w >= 2 * dw || p.h >= 2 * dh) {
        let s0 = p.y[0];
        let (mut ry, mut ru, mut rv, mut rgba) = (alloc::vec![s0; dw], alloc::vec![s0; dw], alloc::vec![s0; dw], alloc::vec![0u8; dw * 4]);
        yuv_core::scale::area_rows(p, dw, dh, &mut ry, &mut ru, &mut rv, |r, s| {
            yuv_core::to_rgba(s, m, up, false, &mut rgba);
            row(r, &pack(&rgba));
        });
        return;
    }
    let idx: Vec<u32> = (0..p.h.max(p.w) as u32).collect(); // the source row / column each output row / column samples: the scaler's own index
    let s = src.unwrap_or(yuv_core::scale::Rect { w: p.w, h: p.h, x: 0, y: 0 }); // KERNELPRESENTROWS (B1002): the index starts at the crop
    let mut sxs = alloc::vec![0u32; dw];
    yuv_core::scale::nearest_rows(&mono(s.w, 1, &idx[s.x..]), dw, 1, &mut sxs, &mut [], &mut [], |_, _| {});
    let (cols, at) = distinct(&sxs); // KERNELSCALECOLS (B978): convert only the distinct sampled source columns
    let (mut one, mut rgba) = ([0u32; 1], alloc::vec![0u8; cols.len() * 4]);
    let mut line: (usize, Vec<u32>) = (usize::MAX, Vec::new());
    yuv_core::scale::nearest_rows(&mono(1, s.h, &idx[s.y..]), 1, dh, &mut one, &mut [], &mut [], |r, s| {
        let sy = s.y[0] as usize;
        if line.0 != sy {
            yuv_core::to_rgba_cols(p, sy, sy + 1, cols.iter().map(|&x| x as usize), m, up, false, &mut rgba);
            line = (sy, pack(&rgba));
        }
        out.iter_mut().zip(&at).for_each(|(o, &i)| *o = line.1[i as usize]);
        row(r, &*out);
    });
}

/// A job start takes the `vid` verb's queue depth and filter.
fn knobs_latch() {
    QUEUE_LIVE.store(QUEUE_NEXT.load(Ordering::Acquire), Ordering::Release);
    AREA_LIVE.store(AREA_NEXT.load(Ordering::Acquire), Ordering::Release);
}

/// `vid queue <n>`: the queue depth from the next job start; `false` (nothing set) outside 1..=16.
pub fn set_queue(n: u32) -> bool {
    if !(1..=16).contains(&n) {
        return false;
    }
    QUEUE_NEXT.store(n, Ordering::Release);
    true
}

/// `vid filter area|nearest`: the present's downscale filter from the next job start.
pub fn set_filter(area: bool) {
    AREA_NEXT.store(area, Ordering::Release);
}

/// `(next queue depth, next filter is area, live queue depth, live filter is area)`.
pub fn knobs() -> (u32, bool, u32, bool) {
    (QUEUE_NEXT.load(Ordering::Acquire), AREA_NEXT.load(Ordering::Acquire), QUEUE_LIVE.load(Ordering::Acquire), AREA_LIVE.load(Ordering::Acquire))
}

/// The filter's wire word.
pub fn filter_word(area: bool) -> &'static str {
    if area { "area" } else { "nearest" }
}

// ── NLE6DRAGSNAP (rmbp-ledger B977): the band snaps, previews and follows the drag ─────────────────────────────────────────
// handlers.md §5 NLE6's NLE6DRAG-SNAP / NLE6DRAG-PREVIEW. [`edit_press`] begins the host's `view::Drag` with snapping (clip
// edges and the playhead, the ONE `snap_targets` / `snap_to`); [`view_band`] paints the drag's preview state
// (`Drag::shown`) and `view::paint_drag` (the host's guide line and marquee, moved into the view). A paused Player takes no
// frame, so the band is repainted by the pass: the press, each motion and the release mark [`BAND_DIRTY`]; the Player's
// pass calls [`band_repaint`] when it presented no frame and presents only the band's rows (`wm::present_rows`). Wire: the
// drag's commit line carries `snapped=<edge|playhead|none>`.

/// The view band must be repainted (a drag pressed, moved or released since the last paint).
static BAND_DIRTY: AtomicBool = AtomicBool::new(false);

/// **The pass's band repaint** into the Player's surface `dst` (`w` wide, the picture rect `vh` rows): when
/// [`BAND_DIRTY`], the band repainted at the playhead the editor state holds; `Some((y0, vh))` = the surface rows painted
/// (re-armed when the band could not be painted this pass).
pub fn band_repaint(dst: &mut [u32], w: usize, vh: usize) -> Option<(usize, usize)> {
    if !BAND_DIRTY.swap(false, Ordering::AcqRel) {
        return None;
    }
    let y0 = view_band(dst, w, vh, None);
    if y0 >= vh {
        BAND_DIRTY.store(true, Ordering::Release);
        return None;
    }
    Some((y0, vh))
}


// ── AV1INBANDSIZE (LEDGER SR379): a size switch mid-stream (handlers.md §5 NLEPROBE-HDR's AV1-INBAND-SIZE) ─────────────────────
// A new coded video sequence (av1_core drops the refs on a really-changed sequence header) may change the picture's size. Every
// `Frame` carries its own `w` / `h` and `blit_fit` fits each one per call, so the queue and the present need nothing; the export
// letterboxes it into the first size (`export.rs` `Exp::sized`, EXPORTSIZESCALE B985: [`fit_rgba`] below). `Pic::decode_raw`'s Av1 arm prints the switch here by av1_core's ONE rule
// (`StreamDecoder::size_switch`, the host `Av1Decoder`'s too). Wire: `[vplay] size switch at <pts ticks> <w>x<h>-><w>x<h>`, once
// per change.

/// AV1INBANDSIZE (SR379): the size line when `planes` (decoded at `pts`) is not the last shown picture's size.
fn inband_size(d: &mut av1_core::image::StreamDecoder, planes: &av1_core::image::Planes, pts: i64) {
    if let Some(((w0, h0), (w1, h1))) = d.size_switch(planes.width, planes.height) {
        serial_println!("[vplay] size switch at {} {}x{}->{}x{}", pts, w0, h0, w1, h1);
    }
}

// ── EXPORTSIZESCALE (rmbp-ledger B985): the export's switched frame through the present's ONE scaler (handlers.md §5 NLEPROBE-HDR's EXPORT-SIZE-SCALE) ─
// `export.rs` `Exp::push_sized` hands a frame of another size than the file's first one here as its straight RGBA (`Px::rgb`,
// the cached conversion every decoder format reaches): packed into a 0RGB `Frame`, letterboxed into the first size over black by
// [`blit_fit`] (`yuv_core::scale::fit` + `nearest_rows`; a 0RGB frame is always nearest, so `vid filter area` does not reach it),
// unpacked for the encoder's RGBA entry. No second scaler, no second letterbox rule.

/// EXPORTSIZESCALE (B985): straight RGBA `w x h` letterboxed into `fw x fh` over black by the present's [`blit_fit`]; None when
/// the scaler cannot serve it (a zero side, or the RGBA is not `w x h`). NLESIZEPOLICY (SR394): another `fit` than Letterbox
/// goes through [`place_rgba`] (file tail).
pub(super) fn fit_rgba(rgba: Vec<u8>, w: usize, h: usize, fw: usize, fh: usize, fit: timeline_core::SizePolicy) -> Option<Vec<u8>> {
    if w == 0 || h == 0 || fw == 0 || fh == 0 || rgba.len() != w * h * 4 {
        return None;
    }
    if fit != timeline_core::SizePolicy::Letterbox { return place_rgba(rgba, w, h, fw, fh, fit); } // NLESIZEPOLICY (SR394): Fill / Stretch by the editor's ONE painter (file tail)
    let f = Frame { pts_ms: 0, w, h, px: Px::from(pack(&rgba)), ord: None };
    let mut dst = alloc::vec![0u32; fw * fh];
    let (dw, dh) = blit_fit(&mut dst, fw, 0, 0, fw, fh, &f, Some(0));
    if dw == 0 || dh == 0 {
        return None;
    }
    Some(unpack(&dst))
}

// ── NLESIZEPOLICY (LEDGER SR394): the export's switched frame by its reel's size policy (handlers.md §5 NLEPROBE-HDR's NLE-SIZE-POLICY) ─
// [`fit_rgba`]'s Letterbox stays the present's [`blit_fit`] (EXPORTSIZESCALE's bytes); Fill and Stretch go through the editor's
// ONE painter both rings link, `timeline_core::view::Canvas::blit_policy` (`SizePolicy::place` over yuv_core::scale's `fit`,
// sampled by its `nearest_rows`), over opaque black: Stria's `reel_rgba` paints the same way, so host == kernel. Adopt never
// reaches here (`export.rs` `Exp::sized` refuses it by name).

/// NLESIZEPOLICY (SR394): straight RGBA `w x h` (checked by [`fit_rgba`]) into `fw x fh` by `fit` (Fill / Stretch) over black.
fn place_rgba(rgba: Vec<u8>, w: usize, h: usize, fw: usize, fh: usize, fit: timeline_core::SizePolicy) -> Option<Vec<u8>> {
    use timeline_core::view::{Canvas, Order, Still};
    let mut c = Canvas::new(fw as u32, fh as u32, Order::Rgba);
    c.rect(0, 0, fw as i64, fh as i64, [0, 0, 0, 255]);
    c.blit_policy(&Still { width: w as u32, height: h as u32, rgba }, 0, 0, fw as u32, fh as u32, fit);
    Some(c.px)
}

// ── KERNELSIZEKEY (rmbp-ledger B994): the kernel face's size key (handlers.md §5 NLEPROBE-HDR's KERNEL-SIZE-KEY) ──────────
// `f` in the ONE table (`timeline_core::keys` ROWS) names timeline_core's bare `size` verb (NLESIZEPOLICYUI SR402, `EditorState::verb`'s ONE dispatch):
// the selected clip's reel cycles its `SizePolicy`. No clip at the playhead is `EditError::NoClip` on [`edit_key`]'s
// existing refusal line; a change is saved by the ONE writer ([`edit_save`], the EDL's `* UNA SIZE` line). The explicit
// `size <reel> <policy>` form is owed (KERNEL-SIZE-ARGS: the kernel face has no line editor).

/// KERNELSIZEKEY (rmbp-ledger B994): after `size` changed the timeline, the selected clip's reel and the policy it now
/// holds: `[nle] edit size <reel> -> <policy> at=<tick>` (before [`edit_key`]'s save line). Any other verb: nothing.
fn edit_size_note(st: &timeline_core::editor::EditorState, verb: &str, at: i64) {
    if verb != "size" {
        return;
    }
    let Some(s) = st.acting().and_then(|c| st.timeline.source(c.src)) else { return }; // STRIAUNITEDK part 4: the selected clip, else the one a nothing-selected word acted on (the host's G1 read)
    serial_println!("[nle] edit size {} -> {} at={}", s.reel, s.size_policy.name(), at); // KERNELSIZEKEY: the wire line; STRIAUNITEDK part 3: serial only (the host notes no size line)
}

// ── KERNELPRESENTPOLICY (rmbp-ledger B997): the present by the shown clip's reel's size policy (handlers.md §5 NLEPROBE-HDR's KERNEL-PRESENT-POLICY) ─
// [`present`]'s blit is [`present_fit`]: in the EDL mode the presented frame's reel is the clip its tick shows ([`shown_clip`]:
// the highest-numbered video track holding a clip, the schedule's rule and the clip [`edit_key`] selects for `f`), its
// `SizePolicy` read from the Player's ONE editor state (`EDIT`, by try, after the live path: [`view_band`]'s order). Letterbox
// (every non-EDL play, a gap, a pass whose try fails) is [`blit_fit`] with the former arguments, byte for byte; Fill / Stretch
// go through the export's ONE door [`fit_rgba`] ([`place_rgba`] -> `Canvas::blit_policy`, `SizePolicy::place`'s geometry)
// over the frame's whole picture (`Px::rgb`); Adopt is the frame at its own size centred over black, a side larger than the
// picture rect cropped centred (the window's clip): a row copy, no scale. The `f` key needs nothing here: `edit_pass` hands
// `edit_key`'s playhead to the seek door, whose restarted job presents by the edited state. Wire: `[vplay] present
// fit=<fill|stretch|adopt> reel=<reel> frame=<W>x<H> box=<w>x<vh> drawn=<dw>x<dh>`, once per change of a non-Letterbox fit
// (a Letterbox play prints nothing).
// KERNELPRESENTROWS (rmbp-ledger B1002, handlers.md §5 NLEPROBE-HDR's KERNEL-PRESENT-ROWS): Fill / Stretch no longer convert the
// whole picture per present (`Px::rgb` -> `fit_rgba` -> `Canvas::blit_policy`): [`place_frame`] is [`blit_place`] (the ONE blit,
// [`blit_fit`] its Letterbox), `SizePolicy::place` the ONE geometry, [`Frame::rows_in`] over `place(..).src` the ONE converter
// (`sampled`'s index starts at the crop, the conversion stays on the whole planes at the absolute positions), so a Fill crop's
// rows outside `src` are never converted. Pixel identity by construction: output (r, c) = source (src.y + min(r * src.h / dh,
// src.h - 1), src.x + min(c * src.w / dw, src.w - 1)) both before and after, converted by the same conversion (B978 / B980's
// rows == `colour_rgba_*`), the 0RGB -> RGBA -> 0RGB round trip lossless, the drawn rect the whole box. Fill / Stretch stay
// nearest under `vid filter area` (the area filter takes the whole picture only). The export's [`fit_rgba`] is unchanged. Wire:
// the present line gains ` rows=<converted source rows>/<H>` (Adopt: its drawn rows).

/// The last non-Letterbox fit the present's line named (`SizePolicy as u8`; 0 = Letterbox, never printed).
static PRESENT_FIT: core::sync::atomic::AtomicU8 = core::sync::atomic::AtomicU8::new(0);

/// The clip tick `at` shows: `(track, clip)` on the highest-numbered video track holding one (what the schedule shows). Read by
/// [`present_policy`] and the dur half of the gap rule only; no editing word is re-targeted through it (STRIAUNITEDK part 4).
fn shown_clip(tl: &timeline_core::Timeline, at: i64) -> Option<(usize, usize)> {
    timeline_core::schedule::top(tl, timeline_core::Kind::Video, at) // STRIAKMUTE (SR9017): the schedule's ONE winner rule (active_tracks: a muted / unsoloed track is never shown)
}

/// The presented frame's reel and its size policy, from the live job's EDL editor state at the frame's tick (`pts_ms` is
/// the job's stamp, [`seek_ms`]; [`tick_of`] is its exact inverse below 1000 fps). None: no EDL, a gap, a lock held.
fn present_policy(pts_ms: u64) -> Option<(String, timeline_core::SizePolicy)> {
    let live = JOB.try_lock().and_then(|g| g.as_ref().map(|j| j.path.clone()))?;
    let g = EDIT.try_lock()?;
    let e = g.as_ref().filter(|e| e.path == live)?;
    let tl = &e.st.timeline;
    let (t, c) = shown_clip(tl, tick_of(tl.tb, pts_ms))?;
    let s = tl.source(tl.tracks[t].clips[c].src)?;
    Some((s.reel.clone(), s.size_policy))
}

/// **The present's blit** of `f` into `dst`'s `w x vh` picture rect by [`present_policy`]; [`blit_fit`] when Letterbox or
/// when the policy's path cannot serve the frame.
fn present_fit(dst: &mut [u32], w: usize, vh: usize, f: &Frame) {
    use timeline_core::SizePolicy;
    let (reel, fit) = present_policy(f.pts_ms).unwrap_or((String::new(), SizePolicy::Letterbox));
    let drawn = match fit {
        SizePolicy::Letterbox => None,
        SizePolicy::Fill | SizePolicy::Stretch => place_frame(dst, w, vh, f, fit),
        SizePolicy::Adopt => adopt_rows(dst, w, vh, f),
    };
    let Some((dw, dh)) = drawn else {
        blit_fit(dst, w, 0, 0, w, vh, f, Some(0));
        return;
    };
    if PRESENT_FIT.swap(fit as u8, Ordering::AcqRel) != fit as u8 {
        let rows = if fit == SizePolicy::Adopt { dh } else { fit.place(f.w, f.h, w, vh).src.h }; // KERNELPRESENTROWS (B1002): the source rows converted
        serial_println!("[vplay] present fit={} reel={} frame={}x{} box={}x{} drawn={}x{} rows={}/{}", fit.name(), reel, f.w, f.h, w, vh, dw, dh, rows, f.h);
    }
}

/// Fill / Stretch: KERNELPRESENTROWS (rmbp-ledger B1002): [`blit_place`] into `w x vh` over black, only
/// `SizePolicy::place`'s source rows converted ([`Frame::rows_in`]); the drawn size is `place`'s. None when the frame
/// cannot be sampled (`Frame::fits`) or `dst` is short.
fn place_frame(dst: &mut [u32], w: usize, vh: usize, f: &Frame, fit: timeline_core::SizePolicy) -> Option<(usize, usize)> {
    if dst.len() < w * vh {
        return None;
    }
    let (dw, dh) = blit_place(dst, w, 0, 0, w, vh, f, Some(0), fit);
    (dw > 0).then_some((dw, dh))
}

/// Adopt: the frame at its own size (no scale) centred in `w x vh` over black bars, a side larger than the rect cropped
/// centred. None when the frame's pixels are not `w x h` or `dst` is short.
fn adopt_rows(dst: &mut [u32], w: usize, vh: usize, f: &Frame) -> Option<(usize, usize)> {
    let px = f.px.rgb();
    if f.w == 0 || f.h == 0 || w == 0 || vh == 0 || px.len() != f.w * f.h || dst.len() < w * vh {
        return None;
    }
    let (dw, dh) = (f.w.min(w), f.h.min(vh));
    let (ox, oy, sx, sy) = ((w - dw) / 2, (vh - dh) / 2, (f.w - dw) / 2, (f.h - dh) / 2);
    dst[..w * vh].fill(0);
    for r in 0..dh {
        let s = (sy + r) * f.w + sx;
        let d = (oy + r) * w + ox;
        dst[d..d + dw].copy_from_slice(&px[s..s + dw]);
    }
    Some((dw, dh))
}
// ---- STRIAZOOMFITMORE (LEDGER SR965): the Player's fit and its keys (named tail block) ----
// handlers.md §5 NLE5b's NLE-ZOOMFIT-KERNEL and NLE-ZOOMFIT-KEYS-KERNEL. `\` / `|` in the ONE table (`timeline_core::keys` ROWS) name the host face's
// `zoom-fit` / `zoom-sel` (SR859 / SR907), which are not `EditorState::verb` words: [`edit_fit`] runs timeline_core's ONE
// fit (`EditorState::fit`) at the width of the band [`view_band`] last painted ([`band_layout`]) and keeps the origin it
// returns in `Edit.view`, which [`view_band`] applies through timeline_core's ONE anchor rule (`Layout::anchor`, the host
// face's `Face::layout` rule), so the noted layout a press hits is the anchored one. A view change: no undo step, no save
// (the EDL carries no zoom). Wire: `[nle] edit <zoom-fit|zoom-sel> at=<tick> zoom=<px> t0=<tick>`, `[nle] edit
// <zoom-fit|zoom-sel> at=<tick> refused (<why>|no view)`. Owed: NLE-ZOOMFIT-KERNEL-WITNESS (the refit: SR9040, file tail).

/// The fit keys on the Player's editor state (the EDIT lock held by [`edit_key`]): `None` for any other verb; else
/// `Some(Some(ms))`, the playhead for the seek door (which re-presents the band at the fit), or `Some(None)` refused.
fn edit_fit(view: &mut Option<(i64, i64)>, st: &mut timeline_core::editor::EditorState, path: &str, verb: &str, at: i64) -> Option<Option<u64>> {
    if verb != "zoom-fit" && verb != "zoom-sel" {
        return None;
    }
    let Some((_, l)) = band_layout(path) else {
        serial_println!("[nle] edit {} at={} refused (no view)", verb, at);
        return Some(None);
    };
    match st.fit(l.w, verb == "zoom-sel") {
        Ok(t0) => {
            *view = Some((t0, at));
            serial_println!("[nle] edit {} at={} zoom={} t0={}", verb, at, st.zoom, t0);
            Some(Some(seek_ms(st.timeline.tb, at)))
        }
        Err(why) => {
            serial_println!("[nle] edit {} at={} refused ({})", verb, at, why);
            Some(None)
        }
    }
}
// ---- STRIAGRADENEXT (LEDGER SR992): the Player's grade pass (named tail block) ----
// NLE-GRADE-KERNEL: the EDL job grades each video step's own frame (`Timeline::grade_at(track, out_t, false)`) after the
// coded witness, and `edl_mix` the outgoing source's frame (`grade_at(.., true)`) before the ONE mix, through timeline_core's
// ONE per-pixel pass `Grade::apply` (Stria's render does the same: `handlers/stria/src/nle.rs` `reel_rgba`). The job's frame
// is the source frame (the size policy is applied at present), so the bars stay black. A gap's black and a from-black
// outgoing are not graded. An IDENTITY grade hands the frame back untouched and unconverted: an ungraded EDL plays and
// hashes byte-identically.

/// Straight RGBA through [`timeline_core::Grade::apply`]; IDENTITY: untouched.
fn edl_graded(g: timeline_core::Grade, mut rgba: Vec<u8>) -> Vec<u8> {
    if g != timeline_core::Grade::IDENTITY {
        g.apply(&mut rgba);
    }
    rgba
}

/// A step's frame graded `g` (0RGB through [`unpack`] / [`pack`]); IDENTITY: `px` back as it came, not converted.
fn edl_grade(g: timeline_core::Grade, px: Px) -> Px {
    if g == timeline_core::Grade::IDENTITY {
        return px;
    }
    pack(&edl_graded(g, unpack(px.rgb()))).into()
}
// ---- STRIAKMARKERS (LEDGER SR9001): the Player's marker keys (named tail block) ----
// `m` / `M` in the ONE table (`timeline_core::keys` ROWS) name timeline_core's marker words `mark` / `unmark` (`EditorState::verb` -> `marker_verb`, the
// ONE dispatch the host face calls; the host's KEYS binds `m` to the same word and leaves `M` unbound). [`edit_key`] does the
// rest unchanged: the playhead at the shown frame, the word through the one `commit` (one undo step), the save through
// `edl::write` (`* UNA MARKER`), the seek door re-presents. The band needs nothing: [`view_band`]'s `view::paint_in` already
// paints every marker on the ruler, and the schedule never reads them. Wire: `[nle] edit mark|unmark at=<tick> clips=<n>
// undo=<n> saved=<bytes>`, or `[nle] edit mark|unmark at=<tick> refused (one marker per tick (...))`. Host check:
// timeline_core tests/edl.rs `striakmarkers_*`; the Player side is unexercised (owed NLE-MARKERS-KERNEL-WITNESS).
// ---- STRIAKROLL (LEDGER SR9003): the Player's roll keys and roll tool (named tail block) ----
// handlers.md §5 NLE5b's NLE-ROLL-KERNEL and NLE-ROLL-TOOL-KERNEL. the ONE table (`timeline_core::keys` ROWS) gains `(` / `)` (`roll-` / `roll+`, SR851's
// editor words through `EditorState::roll_selected`: the cut at the shown clip's out edge, one undo step, the EDL saved)
// and `r` (`roll-tool`, the host KEYS words). The roll tool is FACE state (the host's `Face.roll_tool`), so `r` never
// reaches `EditorState::verb`: [`edit_roll_tool`] flips the face core's `roll_tool` (a live drag dropped uncommitted, as the host does;
// no save, no undo step, no seek), and timeline_core `face::press` hands the begun drag to `Drag::rolled` (the ONE
// roll-tool rule), whose `finish` / `shown` / snap already carry a roll. Closing the Player clears the tool.
// Wire: `[nle] edit roll-tool on|off [dropped=<kind>]`, `[nle] drag press roll ...`, `[nle] drag roll from= to= ...`.
// Owed: NLE-ROLL-KERNEL-WITNESS (player.rs `tests nle`), NLE-ROLL-STEP-KERNEL (the ten-frame chords), NLE-ROLL-TOOL-PAINT.
/// The `r` key on the Player's EDL at `path`: the roll tool on / off (ONEKEYSKERNEL SR10254: the face core's
/// `State::roll_tool`, read by `face::press`), a live drag dropped uncommitted (its capture ends at the release, which the
/// core then answers as a click). Always `None`: nothing to save or seek.
fn edit_roll_tool(path: &str) -> Option<u64> {
    let mut g = EDIT.lock();
    let Some(e) = g.as_mut().filter(|e| e.path == path) else { return None };
    e.face.roll_tool = !e.face.roll_tool;
    let on = e.face.roll_tool;
    let dropped = e.face.drag.take().map(|d| drag_name(&d));
    drop(g);
    BAND_DIRTY.store(true, Ordering::Release);
    match dropped {
        Some(k) => {
            serial_println!("[nle] edit roll-tool {} dropped={}", if on { "on" } else { "off" }, k);
        }
        None => {
            serial_println!("[nle] edit roll-tool {}", if on { "on" } else { "off" });
        }
    }
    None
}
/// A drag's wire word: `roll` for a trim the roll tool turned into a roll, else its kind's ([`drag_word`]).
fn drag_name(d: &timeline_core::view::Drag) -> &'static str {
    if d.roll { "roll" } else { drag_word(d.kind) }
}
// ── STRIAOPACITYNEXT (LEDGER SR993): the refused second slot names an opacity tick (named tail block) ───────────────────
// handlers.md NLE-OPACITY-KERNEL-LINE. A non-opaque clip mixes the track below through the same `VideoMix` a transition
// carries, so a refused second decoder slot printed the transition's words. `edl_run` names each video step's mix
// (`mix_what`) and `edl_refuse` prints `[vplay] opacity: second decoder slot refused (<why>); the top clip shows opaque`
// for an opacity tick; every transition line is byte-identical.

/// STRIAOPACITYNEXT: `opacity` when step `s` mixes and its own clip is below `timeline_core::OPAQUE`, else `transition`. STRIAKOPACITYRUNLINE (SR9155): by `timeline_core::schedule::mix_for`, so a SR9135 kept opaque tick is `opacity` too.
fn mix_what(tl: &timeline_core::Timeline, s: &timeline_core::schedule::Step) -> &'static str {
    let what = timeline_core::schedule::mix_for(tl, s); // STRIAKOPACITYRUNLINE (SR9155): the ONE core fn names the mix (was the clip's percent here)
    match what {
        Some(f) if f.is_opacity() => "opacity",
        _ => "transition",
    }
}

/// STRIAOPACITYNEXT: the refusal line's subject and tail for [`EdlReport::mix_what`].
fn refuse_words(what: &str) -> (&'static str, &'static str) {
    if what == "opacity" { ("opacity", "; the top clip shows opaque") } else { ("transition", "") }
}
// ---- STRIAKUNDOHIST (LEDGER SR9004): the Player's history line (named tail block) ----
// `h` (the ONE table's `history`, R134; `H` until ONEKEYSKERNEL SR10254) shows timeline_core's history note; it commits, saves
// and seeks nothing. R134 retired the Player's "H then a digit" count undo (HIST_ARMED / JUMP_WORDS): undo stays on `u` /
// `z`, several steps back are taken from the history list. STRIAUNITEDK part 2 (SR10259, on SR1318): the words are
// `face::history_word` (`history`, `history <n>`, a bad count's refusal) and the text is `face::history_note` (the undo line
// and the redo part, the host's note) on the band's note; the note's clear on the next key or press is `face::history`
// ([`face_history`]). Wire: `[nle] note history: 3 split | 2 [ | 1 size` (was `[nle] history: ...`, the bare line).

/// `history` / `history <n>`: the core's note on the band (a bad count: its refusal); `Some(None)`: view-only, nothing to
/// save or seek. `None` for any other word.
fn edit_history(st: &timeline_core::editor::EditorState, verb: &str) -> Option<Option<u64>> {
    match timeline_core::face::history_word(verb)? {
        Ok(n) => band_note_set(timeline_core::face::history_note(st, n)),
        Err(why) => band_error_set(why), // the host's `notes.error` (nle_face.rs:5893)
    }
    BAND_DIRTY.store(true, Ordering::Release);
    Some(None)
}

/// The count jump (its landing or refusal line on the wire, then `Some(Ok(()))` so `edit_key`'s arms save or say
/// `unchanged`), else timeline_core's ONE verb dispatch.
fn edit_verb_or_jump(st: &mut timeline_core::editor::EditorState, verb: &str) -> Option<Result<(), timeline_core::EditError>> {
    match st.undo_jump_word(verb) {
        Some(line) => {
            serial_println!("[nle] {}", line);
            Some(Ok(()))
        }
        None => st.verb(verb),
    }
}
// ---- STRIAKCROP (LEDGER SR9010): the Player's frame road through the clip's crop (named tail block) ----
// handlers.md §5 NLE5b's NLE-CROP-KERNEL. The EDL job crops as Stria's render does (nle.rs `reel_rgba` then `cropped`): a
// step's own frame is placed at its reel's track size by the reel's fit (`Timeline::reel_fit`, lifted from the host) through
// the Player's ONE size door [`fit_rgba`] when a mid-stream switch changed its size (an Adopt frame stays at its own size),
// then cropped by timeline_core's ONE crop pass `crop_frame` (`Timeline::crop_at` picks the clip's crop) on the 0RGB pixels
// with black bars (the host's `FIELD`), BEFORE the mix; a transition's outgoing frame is cropped the same way
// (`crop_at(.., true)`, the mix's fit). No crop: the frame untouched (its planes kept), byte for byte. Wire: `[nle] crop
// reel=<id> l= t= r= b= frame=<W>x<H> fit=<name>` once per change of crop in a job; `[nle] crop refused reel=<id>
// frame=<W>x<H>` when the size door cannot place the frame (it shows uncropped).

/// The `w x h` 0RGB `px` through `crop` placed back by `fit` over black; None when `crop` is no crop.
fn crop_rgb(px: &[u32], w: usize, h: usize, crop: timeline_core::Crop, fit: timeline_core::SizePolicy) -> Option<Vec<u32>> {
    if crop == timeline_core::Crop::NONE {
        return None;
    }
    Some(timeline_core::crop_frame(px, w, h, crop, fit, 0u32))
}

/// Step `s`'s own frame through its clip's crop, the host's order: placed at its reel's size first, then cropped.
/// `seen` is the crop the wire last named in this job.
fn crop_own(reels: &Reels, tl: &timeline_core::Timeline, s: &timeline_core::schedule::Step, frame: &mut Frame, seen: &mut timeline_core::Crop) {
    let Some(id) = s.src else { return };
    let crop = s.track.map_or(timeline_core::Crop::NONE, |ti| tl.crop_at(ti, s.out_t, false));
    if crop == timeline_core::Crop::NONE {
        return;
    }
    let fit = tl.reel_fit(id, s.vmix.is_none());
    let reel = reels.get(id).and_then(|r| r.v.as_ref()).map(|v| (v.1.width as usize, v.1.height as usize)).filter(|&(w, h)| w > 0 && h > 0).unwrap_or((frame.w, frame.h));
    let (w, h, placed) = if (frame.w, frame.h) == reel || fit == timeline_core::SizePolicy::Adopt {
        (frame.w, frame.h, None)
    } else {
        match fit_rgba(unpack(frame.px.rgb()), frame.w, frame.h, reel.0, reel.1, fit) {
            Some(rgba) => (reel.0, reel.1, Some(pack(&rgba))),
            None => {
                serial_println!("[nle] crop refused reel={} frame={}x{}", id.0, frame.w, frame.h);
                return;
            }
        }
    };
    let Some(out) = crop_rgb(placed.as_deref().unwrap_or(frame.px.rgb()), w, h, crop, fit) else { return };
    if crop != *seen {
        serial_println!("[nle] crop reel={} l={} t={} r={} b={} frame={}x{} fit={}", id.0, crop.l, crop.t, crop.r, crop.b, w, h, fit.name());
        *seen = crop;
    }
    frame.px = Px::from(out);
    (frame.w, frame.h) = (w, h);
}

/// A transition step's outgoing crop and fit: the clip ending at the transition's cut (`crop_at(.., true)`), placed as the
/// mix places it (`reel_fit(.., false)`; from black: no clip, no crop).
fn out_crop(tl: &timeline_core::Timeline, s: &timeline_core::schedule::Step, m: &timeline_core::schedule::VideoMix) -> (timeline_core::Crop, timeline_core::SizePolicy) {
    let crop = s.track.map_or(timeline_core::Crop::NONE, |ti| tl.crop_at(ti, s.out_t, true));
    (crop, m.src.map_or(timeline_core::SizePolicy::Letterbox, |o| tl.reel_fit(o, false)))
}
// ---- STRIAKTRACKADD (LEDGER SR9007): the Player adds / removes a track by key, its band following (named tail block) ----
// `T` / `R` in the ONE table (`timeline_core::keys` ROWS) name timeline_core's `track+ video` / bare `track-` (`EditorState::verb`'s ONE dispatch: the
// canonical slot, the nine-track cap, the one commit, SR955's undo remap). Bare `track-` removes the primary selection's
// track, which [`edit_key`] has just set to the shown clip ([`shown_clip`]); no clip at the playhead -> `no such track`, (STRIAUNITEDK part 4: SUPERSEDED, the clip is the core's nothing-selected rule, `EditorState::verb` -> `nosel`, STRIANOSEL SR1338)
// refused on the existing line. The band needs nothing here: [`view_band`] re-reads the track count on every present and the
// seek door re-presents after the save. Removing the track that holds the only video leaves an EDL `edl_run` refuses by name
// (`no-video`); `u` restores it (owed NLE-TRACKADD-KERNEL-LASTV: refuse that key before the save). Wire: `[nle] edit
// <track+ video|track-> at=<tick> tracks=<n>[ track-: removed <ch> (<n> clips)]`, after the edit's own line.

/// The note a `track-` word will leave (timeline_core's ONE text), read BEFORE the verb; `None` for any other word.
fn edit_track_gone(st: &timeline_core::editor::EditorState, verb: &str) -> Option<String> {
    let t = st.track_minus_target(verb)?.ok()?;
    st.timeline.track_removed_note(t)
}

/// After a changed timeline: a track word names the track count and what it removed; silent for any other word.
fn edit_track_note(st: &timeline_core::editor::EditorState, verb: &str, at: i64, gone: Option<String>) {
    if !verb.starts_with("track") {
        return;
    }
    match gone {
        Some(g) => {
            serial_println!("[nle] edit {} at={} tracks={} {}", verb, at, st.timeline.tracks.len(), g);
            band_note_set(g); // STRIAUNITEDK part 3: the removal's note on the row, the host's `track_remove_verb` (nle_face.rs:3898)
        }
        None => serial_println!("[nle] edit {} at={} tracks={}", verb, at, st.timeline.tracks.len()),
    }
}
// ---- STRIAKPAN (LEDGER SR9015): the clip's pan on the Player's sound road (named tail block) ----
// NLE-PAN-KERNEL: `snd::setup` takes the playing layer's factor from timeline_core's ONE rule (`schedule::pan_mix_q16`,
// Stria's `mix_into` calls the same) and `snd::make` scales each channel's decoded samples by it before the PCM16 cut.
// Centre and mono are unity and leave the bytes untouched. The mixer's gain ramp comes after the cut, so a hard-panned
// sample above -3.01 dBFS clips there even under a negative clip gain (the host clamps once, after the gain:
// NLE-PAN-KERNEL-HEADROOM owed).

/// Slot samples (`ch` interleaved, i32 full scale) x the per-channel pan factor `w` (Q16), clamped.
#[cfg(any(feature = "uvc", feature = "hda-tone"))]
fn snd_pan(buf: &mut [i32], w: [i64; 2], ch: usize) {
    if w == [65536; 2] {
        return;
    }
    let ch = ch.max(1);
    for (j, v) in buf.iter_mut().enumerate() {
        *v = ((*v as i64 * w[(j % ch).min(1)]) >> 16).clamp(i32::MIN as i64, i32::MAX as i64) as i32;
    }
}
// ---- STRIAKFREEZE (LEDGER SR9008): the Player plays a video hold — the held picture, the `e` key (named tail block) ----
// SR880's freeze is a rated one-tick clip: its schedule steps repeat ONE source tick with no seek. [`edl_frame`] decodes the
// next sample on every such step, so a hold would play on at 1x; the job instead keeps the decoded picture of each step
// timeline_core's `held_ticks` names (the steps whose next step shows the same picture) and shows it again on the repeat
// ([`edl_held`]), the run's read position untouched, so the next new source tick decodes the very next sample. A 1x EDL names
// no step: byte-identical. `rated_unheld` narrows SR829's `rate-unsupported` to every rated clip but a video hold. `e` in
// the ONE table (`timeline_core::keys` ROWS) names the bare `freeze` word (2 s at the playhead, `EditorState::verb`); [`edit_key`] saves and restarts
// the job as for any edit. Wire: `[nle] hold src=<id> src_t=<tick> at=<out tick>`, once per hold the job decodes.

/// The picture a hold repeats: the step's source and source tick, its size, its 0RGB and its utp1 ordinal.
struct EdlHeld {
    src: timeline_core::SourceId,
    src_t: i64,
    w: usize,
    h: usize,
    rgb: Vec<u32>,
    ord: Option<u32>,
}

/// A hold's repeat: a step with no seek, the live run on `id`, and the held picture's `(src, src_t)` equal to the step's
/// gives that picture again (no decode). `None`: the step decodes.
fn edl_held(held: &Option<EdlHeld>, live: Option<timeline_core::SourceId>, s: &timeline_core::schedule::Step, id: timeline_core::SourceId) -> Option<(usize, usize, Px, Option<u32>)> {
    let h = held.as_ref().filter(|h| s.seek.is_none() && live == Some(id) && h.src == id && h.src_t == s.src_t)?;
    Some((h.w, h.h, Px::from(h.rgb.clone()), h.ord))
}

/// After a decode: when `holds` names the step's tick the picture is kept for the repeats (converted once) and the hold is
/// named on the wire; any other decoded step drops the held picture. The frame comes back unchanged.
fn edl_keep(held: &mut Option<EdlHeld>, holds: &[i64], s: &timeline_core::schedule::Step, id: timeline_core::SourceId, f: (usize, usize, Px, Option<u32>)) -> (usize, usize, Px, Option<u32>) {
    if holds.binary_search(&s.out_t).is_err() {
        *held = None;
        return f;
    }
    serial_println!("[nle] hold src={} src_t={} at={}", id.0, s.src_t, s.out_t);
    *held = Some(EdlHeld { src: id, src_t: s.src_t, w: f.0, h: f.1, rgb: f.2.rgb().to_vec(), ord: f.3 });
    f
}
// ---- STRIAKMUTE (LEDGER SR9017): the Player's mute / solo keys and their target (named tail block) ----
// NLE-TRACK-MUTE-KERNEL. The Player's picture and sound already follow `Timeline::active_tracks` (the schedule's winner
// `schedule::top`, `schedule::audio_runs`); [`shown_clip`] now calls that same winner, so the present's size policy and the
// editing keys follow the clip on screen. `Q` / `S` in the ONE table (`timeline_core::keys` ROWS) (the host's characters, SR926) name timeline_core's
// `mute` / `solo` (`EditorState::toggle_mute` / `toggle_solo`: ONE commit, saved as `* UNA MUTE` / `* UNA SOLO`) on the
// track the core picks (STRIAUNITEDK part 4: the Track kind, T2; `flag_target` is gone). Wire: the existing `[nle] edit mute|solo at=<tick> clips=<n> undo=<n> saved=<..>`.

// ---- STRIAKTRACKGAIN (LEDGER SR9016): the Player's gain keys on the heard clip (named tail block) ----
// `v` / `V` / `:` / `"` in the ONE table (`timeline_core::keys` ROWS) name timeline_core's `gain-` / `gain+` (SR838) and `track-gain-` / `track-gain+`
// (SR901), the host KEYS' bytes and words (SR926). Those words act on the SELECTED clip / its track, and the sound is
// `schedule::audio_runs` over the AUDIO tracks only, so [`edit_key`] selects for them the clip at the playhead on the (STRIAUNITEDK part 4: SUPERSEDED, the clip is the core's nothing-selected rule, `EditorState::verb` -> `nosel`, STRIANOSEL SR1338)
// highest-numbered AUDIO track holding one (`edit_target`, gone in STRIAUNITEDK part 4: the core's Attr(Audio) kind) -> `schedule::top`, [`shown_clip`]'s own rule with the kind as
// a parameter); no audio clip there is the verb's own `NoClip` on `edit_key`'s refusal line. The edit is one
// `EditorState::verb` (one commit, one undo step), saved by [`edit_save`]; the seek door restarts the job, whose
// `snd::open` re-plans the runs with `heard_cdb` (clip + track) and ramps it. Wire (before the save line):
// `[nle] edit audio <verb> track=<ti> clip=<ci> gain=<cdb> track_gain=<cdb> heard=<cdb> at=<tick>`. Unexercised on the
// Player: owed NLE-AUDIO-KEYS-KERNEL-WITNESS.

/// After a gain word changed the timeline: the selected clip's gain, its track's, and what the mix hears. Any other
/// verb: nothing.
fn edit_audio_note(st: &timeline_core::editor::EditorState, verb: &str, at: i64) {
    if !timeline_core::editor::gain_step_word(verb) { // STRIAUNITEDK (SR10259): the core names the four gain step words
        return;
    }
    let Some(c) = st.acting() else { return }; // STRIAUNITEDK part 4: the selected clip, else the acted one (the host's G1: `acting()`)
    let Some((ti, ci)) = st.selection.or_else(|| match st.acted() { Some(timeline_core::editor::Acted::Clip { at, .. }) => Some(*at), _ => None }) else { return }; // the serial line's indices: the core's record of the clip
    let tg = st.timeline.tracks[ti].gain_cdb;
    serial_println!("[nle] edit audio {} track={} clip={} gain={} track_gain={} heard={} at={}", verb, ti, ci, c.gain_cdb, tg, st.timeline.heard_cdb(ti, c.gain_cdb), at);
    // STRIAUNITEDK part 3 (SR10259): the row's line is the core's `audio_line` over the selection set's clips, written as the
    // host's `clip_audio_verb` -> `track_gain_note` writes it (nle_face.rs:3216, 21402: the error line cleared, the note set)
    let set: Vec<timeline_core::Clip> = st.set.iter().filter_map(|&(t, i)| st.timeline.tracks.get(t).and_then(|tr| tr.clips.get(i)).copied()).collect(); // the host's `set_clips` read (nle_face.rs:3233); no core fn answers it (QUEUE, the cloud seat's)
    let word = verb.split_ascii_whitespace().next().unwrap_or(verb);
    BAND_NOTE.lock().error = None;
    band_note_set(timeline_core::face::notes::audio_line(word, &c, &set));
}
// ---- STRIAKMULTISEL (LEDGER SR9020): the Player's shift-press and still-release toggle (named tail block) ----
// handlers.md §5 NLE5b's NLE-MULTISELECT-KERNEL. The press passes the kernel's ONE modifier state (`keymap::shift_held`,
// the latest HID report's Shift) to timeline_core `face::press`, so a shift-press adds the clip to the set (or arms the
// toggle) and a shift marquee adds, the host face's rules; ONEKEYSKERNEL (SR10254): the still release is `face::release`'s
// `Toggled` arm (the core's `Drag::release_still`), performed by [`edit_drag_end`]: view-only, no commit, no save, no seek.
// Wire: `[nle] drag toggle selected=<n>`. Player side unexercised (NLE-MULTISELECT-KERNEL-WITNESS owed).
// ---- STRIAKTC (LEDGER SR9018): the playhead timecode on the view band (named tail block) ----
// handlers.md §5 NLE5b's NLE-TC-KERNEL. The band is the Tracks role (no message row, where the host face's `tc` readout
// sits), so the Player shows the readout at the RULER's right end: a `view::RULER` rect clears the ticks / second labels
// under it, then timeline_core's ONE readout text (`view::tc_readout`, the host face's: its rate rule, an NTSC base
// drop-frame) goes through the band's ONE label hook ([`ViewLabels`], counted in `[nle] view .. labels=`). Always on in the
// timecode unit: the Player has no unit word or key (owed NLE-TC-KERNEL-UNIT). A band narrower than the text paints nothing.

/// The playhead's timecode over the ruler's right end of the painted band `px` (layout `l`, state `st`).
fn band_tc(px: Vec<u8>, l: timeline_core::view::Layout, st: &timeline_core::editor::EditorState, lab: &mut ViewLabels) -> Vec<u8> {
    use timeline_core::view;
    let s = view::tc_readout(&st.timeline, st.playhead, view::TcUnit::Timecode);
    let tw = super::text::advance(s.as_bytes(), false, super::text::Face::Body);
    if (l.w as usize) < tw + 8 {
        return px;
    }
    let x0 = l.w as usize - tw - 8;
    let mut c = view::Canvas { w: l.w, h: l.h, order: view::Order::Rgba, px };
    c.rect(x0 as i64, l.ruler_y as i64, l.w as i64, l.tracks_y as i64, view::RULER);
    view::Text::text(lab, &mut c, &s, (x0 + 4) as f32, l.ruler_y as f32 + 9.0, (x0 as i32, l.w as i32));
    c.px
}
// ---- STRIAKSPEED (LEDGER SR9012): the Player plays a rated clip — the picture at the step's source tick (named tail block) ----
// handlers.md §5 NLE5b's NLE-SPEED-KERNEL. timeline_core's schedule names a rated clip's source tick per step (`Clip::src_at`)
// with no seek: 2x steps two source ticks, 0.5x repeats one. [`edl_frame`] returns ONE picture per call and counts it in its
// run's `at` (one picture = one source tick, the EDL mode's standing rule; NLE-SPEED-KERNEL-FPS owed), so [`edl_rated`] HOLDS
// the run's last picture when the step repeats its tick (kept only under a clip slower than 1x), decodes forward unseen
// through THE `edl_frame` when the step is ahead (each in `runup`), then takes ONE picture. At 1x every step is `at + 1`: the
// one call as before. The sound of a rated layer is `snd`'s tail block. Wire: `[nle] speed rated=<n> (...)` once per open of
// an EDL with a rated clip (nothing for a 1x EDL).

/// Name a rated EDL once on the wire.
fn speed_note(tl: &timeline_core::Timeline) {
    let n = tl.tracks.iter().flat_map(|t| t.clips.iter()).filter(|c| c.rate_q16 != 0x1_0000).count();
    if n > 0 {
        serial_println!("[nle] speed rated={} (video through src_at, audio at the effective rate)", n);
    }
}

/// The step's own picture at its source tick `s.src_t` (see the section head): held, or decoded forward to, through THE
/// [`edl_frame`].
fn edl_rated(
    reels: &Reels,
    tl: &timeline_core::Timeline,
    run: &mut Option<EdlRun>,
    s: &timeline_core::schedule::Step,
    id: timeline_core::SourceId,
    rep: &mut EdlReport,
) -> Result<(usize, usize, Px, Option<u32>), (&'static str, Option<String>)> {
    let slow = s.track.and_then(|ti| tl.clip_at(ti, s.out_t).map(|ci| tl.tracks[ti].clips[ci].rate_q16 < 0x1_0000)).unwrap_or(false);
    edl_tick(reels, tl.tb, run, id, s.src_t, s.seek.is_some(), slow, false, rep) // STRIAKRATED (SR9179): the hold and decode-forward, shared with a transition's outgoing (file tail)
}

// ---- STRIAKRATED (LEDGER SR9179): a rated outgoing's handle picture (named tail block) ----
// handlers.md §5 NLE5b's NLE-SPEED-KERNEL-HANDLE. timeline_core's schedule takes a transition's outgoing handle at the clip
// rate (`Clip::handle_at`, its `src_at` continued, STRIAREVERSERATE SR9152), so a 2x outgoing's `VideoMix::src_t` steps two
// source ticks and a 0.5x one repeats each. [`edl_tick`] is STRIAKSPEED's hold / decode-forward / one take (moved here from
// `edl_rated`, which now calls it), for the step's own run and the transition's outgoing run alike; [`edl_out_slow`] names
// the outgoing by timeline_core's ONE position rule (`schedule::handle_owner`, the sound's `AudioRun::handle_clip` too). At
// 1x every source tick is `at + 1` and nothing is kept: the one `edl_frame` call as before. No new wire line.

/// Run `run`'s picture at source tick `src_t`: held (the run's last picture, kept only when `slow`), or decoded forward unseen
/// (each in `runup`), then ONE picture through THE [`edl_frame`]; `outgoing` is a transition's outgoing run.
#[allow(clippy::too_many_arguments)]
fn edl_tick(
    reels: &Reels,
    tb: timeline_core::Timebase,
    run: &mut Option<EdlRun>,
    id: timeline_core::SourceId,
    src_t: i64,
    seek: bool,
    slow: bool,
    outgoing: bool,
    rep: &mut EdlReport,
) -> Result<(usize, usize, Px, Option<u32>), (&'static str, Option<String>)> {
    if !seek && run.as_ref().is_some_and(|x| x.src == id) {
        if let Some((w, h, px, ord)) = run.as_ref().filter(|x| x.at == src_t).and_then(|x| x.last.clone()) {
            return Ok((w, h, Px::from(px), ord)); // a slower clip repeats its source tick: the last picture holds
        }
        while run.as_ref().is_some_and(|x| x.src == id && x.at + 1 < src_t) {
            edl_frame(reels, tb, run, id, src_t, false, rep, outgoing)?; // a faster clip: decoded unseen
            rep.runup += 1;
        }
    }
    let (w, h, px, ord) = edl_frame(reels, tb, run, id, src_t, seek, rep, outgoing)?;
    if let Some(x) = run.as_mut() {
        x.last = if slow { Some((w, h, px.rgb().to_vec(), ord)) } else { None };
    }
    Ok((w, h, px, ord))
}
// ---- STRIAKTHUMBS (LEDGER SR9019): the view band's head stills (named tail block) ----
// The Player's track view shows the host face's heads, filmstrip and tail: [`view_band`] hands the band's `paint_in` the
// Player's still cache ([`KThumbs`], timeline_core's `PeakSource` hook: `thumb` only, no peaks) and records the layout it
// paints, so timeline_core's `paint_strip` / `paint_head` (the host's painter) blit whatever the cache holds. WHICH still is
// decoded next is timeline_core's ONE want rule (`view::thumb_want`, Stria's `Thumbs::fill` loops over it too). The decode
// runs on the EDL job ([`thumbs_wait`], just before `room`): only while the presenter holds a full queue (QUEUE_LIVE
// frames), ONE head at a time, the want re-read between decodes, so the paint decodes nothing and playback keeps its
// frames; a paused Player fills every wanted still. One head = a fresh decoder slot (`slot_room` asked first) opened at the
// keyframe by `edl_frame` (a run-up of up to one GOP, a scratch report so the job's counters stay the job's), the picture
// placed into `view::head_size(fw, fh)` by the reel's size policy (`blit_place`; the host's preview at the canvas size then
// head_still's Fill is the same geometry; Adopt places as Letterbox, `SizePolicy::place`'s rule). A reel with no video
// caches `None`; a refusal caches `None` and counts. At KTHUMB_CAP entries the oldest goes. The cache survives the job's
// restarts on the same EDL (a seek, an edit) and goes with the Player ([`edit_close`]). Each decode marks [`BAND_DIRTY`].
// Wire: `[nle] thumbs edl=<path> decodes=<n> held=<n> refused=<n> ms_max=<n>` each time the want runs dry after a decode.
// Owed: NLE-THUMBNAILS-KERNEL-WITNESS, NLE-THUMBNAILS-KERNEL-DRAG (the job's timeline is the opened one: a drag's shown
// heads fill after the release's restart), NLE-WAVEFORM-KERNEL (the hook answers no peaks).

/// STRIAKTHUMBS (SR9019): the most stills the Player keeps (a head is at most 128 x 36 x 4 bytes).
const KTHUMB_CAP: usize = 64;

/// STRIAKTHUMBS (SR9019): the Player's stills by `(source, source tick)` (`None`: asked, no picture), each with its insertion
/// seq; the layout the band last painted; the decode counters for the wire.
struct KThumbs {
    path: String,
    map: alloc::collections::BTreeMap<(timeline_core::SourceId, i64), (u64, Option<timeline_core::view::Still>)>,
    seq: u64,
    l: Option<timeline_core::view::Layout>,
    decodes: u64,
    refused: u64,
    ms_max: u64,
    said: bool,
    peaks: alloc::collections::BTreeMap<timeline_core::SourceId, Option<timeline_core::view::Peaks>>, // STRIAKWAVEFORM (LEDGER SR9059): each audio source's peak table (`None`: no audio, refused), filled by `peaks_step` (file tail)
    peaks_gen: u64, // STRIAUNITEDK (SR10259): changes at every write to `peaks` ([`kpeaks_gen`]); the press's magnets are kept while it holds
}

/// STRIAUNITEDK (SR10259): the next peak-table generation (one counter for every KThumbs, so no two tables share one).
fn kpeaks_gen() -> u64 {
    static N: AtomicU64 = AtomicU64::new(0);
    N.fetch_add(1, Ordering::AcqRel) + 1
}

static THUMBS: crate::sync::Mutex<Option<KThumbs>> = crate::sync::Mutex::new(None);

impl KThumbs {
    fn new(path: &str) -> KThumbs {
        KThumbs { path: String::from(path), map: alloc::collections::BTreeMap::new(), seq: 0, l: None, decodes: 0, refused: 0, ms_max: 0, said: false, peaks: alloc::collections::BTreeMap::new(), peaks_gen: kpeaks_gen() } // STRIAKWAVEFORM (LEDGER SR9059): no peak table yet (file tail)
    }
    /// Key `k` takes `v`, the oldest entry dropped first at KTHUMB_CAP.
    fn insert(&mut self, k: (timeline_core::SourceId, i64), v: Option<timeline_core::view::Still>) {
        if !self.map.contains_key(&k) && self.map.len() >= KTHUMB_CAP {
            if let Some(old) = self.map.iter().min_by_key(|e| (e.1).0).map(|e| *e.0) {
                self.map.remove(&old);
            }
        }
        self.seq += 1;
        self.map.insert(k, (self.seq, v));
        self.said = false;
    }
}

impl timeline_core::view::PeakSource for KThumbs {
    fn peaks(&self, _src: timeline_core::SourceId) -> Option<&timeline_core::view::Peaks> {
        self.peaks.get(&_src).and_then(|p| p.as_ref()) // STRIAKWAVEFORM (LEDGER SR9059): the Player's scanned table (file tail)
    }
    fn gain_q16(&self, _cdb: i32) -> i64 {
        audio_core::ramp::gain_q16(_cdb) // STRIAKWAVEFORM (LEDGER SR9059): the mix's ONE curve (snd's `ramp::layer_q8` reads it) (file tail)
    }
    fn thumb(&self, src: timeline_core::SourceId, src_tick: i64) -> Option<&timeline_core::view::Still> {
        self.map.get(&(src, src_tick)).and_then(|e| e.1.as_ref())
    }
    fn generation(&self) -> Option<u64> {
        Some(self.peaks_gen) // STRIAUNITEDK (SR10259): the face core keeps the press's magnets while the tables and the document hold
    }
}

/// STRIAKTHUMBS (SR9019): the band's hook for the live EDL at `live` painted at `l`: the cache (a fresh one for another
/// EDL) with `l` recorded for the job's want. Busy: `None` (this paint shows the bars).
fn thumbs_band(live: &str, l: timeline_core::view::Layout) -> Option<crate::sync::MutexGuard<'static, Option<KThumbs>>> {
    let mut g = THUMBS.try_lock()?;
    if g.as_ref().is_none_or(|t| t.path != live) {
        *g = Some(KThumbs::new(live));
    }
    if let Some(t) = g.as_mut() {
        t.l = Some(l);
    }
    Some(g)
}

/// STRIAKTHUMBS (SR9019): the EDL job's still fill (the block's rules): while the job's queue is full, the next wanted still
/// decoded and cached, else room's wait (`snd::tick`, 2 ms). Returns on room's exits (a newer job, room in the queue, the
/// consumer gone); `room` then runs as before.
fn thumbs_wait(jid: u32, path: &str, reels: &Reels, tl: &timeline_core::Timeline, fw: u32, fh: u32) {
    loop {
        if GEN.load(Ordering::Acquire) != jid {
            return;
        }
        let q = JOB.lock().as_ref().map(|j| j.queue.len()).unwrap_or(0);
        if q < QUEUE_LIVE.load(Ordering::Acquire) as usize {
            return;
        }
        if now().saturating_sub(DRAIN_MS.load(Ordering::Acquire)) > ORPHAN_MS && !PAUSED.load(Ordering::Acquire) {
            return;
        }
        let want = {
            let mut g = THUMBS.lock();
            match g.as_mut().filter(|t| t.path == path) {
                Some(t) => match t.l {
                    Some(l) => {
                        let w = timeline_core::view::thumb_want(tl, &l, &|s, k| t.map.get(&(s, k)).map(|e| e.1.as_ref().map(|st| st.width as i64)));
                        if w.is_none() && !t.said {
                            t.said = true;
                            let held = t.map.values().filter(|e| e.1.is_some()).count();
                            serial_println!("[nle] thumbs edl={} decodes={} held={} refused={} ms_max={}", path, t.decodes, held, t.refused, t.ms_max);
                        }
                        w
                    }
                    None => None,
                },
                None => None,
            }
        };
        let Some((src, tick)) = want else { if peaks_step(jid, path, reels, tl) { snd::tick(jid); continue; } // STRIAKWAVEFORM (LEDGER SR9059): no still wanted: one step of the peak scan (file tail)
            snd::tick(jid);
            crate::arch::sched::sleep_ms(2);
            continue;
        };
        let t0 = now();
        let still = thumb_decode(reels, tl, src, tick, fw, fh);
        let ms = now().saturating_sub(t0);
        let mut g = THUMBS.lock();
        let Some(t) = g.as_mut().filter(|t| t.path == path) else { continue };
        match &still {
            Ok(Some(_)) => t.decodes += 1,
            Ok(None) => {}
            Err(()) => t.refused += 1,
        }
        t.ms_max = t.ms_max.max(ms);
        t.insert((src, tick), still.ok().flatten());
        BAND_DIRTY.store(true, Ordering::Release);
    }
}

/// STRIAKTHUMBS (SR9019): ONE still of `src` at source tick `tick`, sized `view::head_size(fw, fh)` (the block's rules).
/// `Ok(None)`: the reel has no video (no picture, no decode); `Err(())`: the heap, the decoder or the placement refused.
fn thumb_decode(reels: &Reels, tl: &timeline_core::Timeline, src: timeline_core::SourceId, tick: i64, fw: u32, fh: u32) -> Result<Option<timeline_core::view::Still>, ()> {
    let Some((_, vt, _)) = reels.get(src).and_then(|r| r.v.as_ref()) else { return Ok(None) };
    let Some((tw, th)) = timeline_core::view::head_size(fw, fh) else { return Ok(None) };
    slot_room(vt.width as usize, vt.height as usize).map_err(|_| ())?;
    let mut slot: Option<EdlRun> = None;
    let mut scratch = EdlReport::default();
    let (w, h, px, _) = edl_frame(reels, tl.tb, &mut slot, src, tick, true, &mut scratch, false).map_err(|_| ())?;
    let f = Frame { pts_ms: 0, w, h, px, ord: None };
    let fit = tl.source(src).map_or(timeline_core::SizePolicy::Letterbox, |s| s.size_policy);
    let (tw, th) = (tw as usize, th as usize);
    let mut buf = alloc::vec![0u32; tw * th];
    if blit_place(&mut buf, tw, 0, 0, tw, th, &f, Some(0), fit).0 == 0 {
        return Err(());
    }
    let rgba = buf.iter().flat_map(|p| [(p >> 16) as u8, (p >> 8) as u8, *p as u8, 255]).collect();
    Ok(Some(timeline_core::view::Still { width: tw as u32, height: th as u32, rgba }))
}

/// STRIAKTHUMBS (SR9019): the Player closed: its stills go.
fn thumbs_close() {
    *THUMBS.lock() = None; *KSCAN.lock() = None; // STRIAKWAVEFORM (LEDGER SR9059): the scan in progress goes too (file tail)
}
// ---- STRIAHELPTHREE (LEDGER SR9043): the kernel face's keys help (named tail block) ----
// handlers.md §5 NLE5b's NLE5D-KEYS-HELP-KERNEL. ONEKEYSKERNEL (LEDGER SR10254): `?` is the ONE table's `help` row and the
// help's road is timeline_core's `face::route` ([`edit_key`]'s match: [`help_toggled`], [`help_hidden`]): `help` toggles the
// `Edit`'s `face::HelpState` (STRIAUNITEDK part 2, SR1316; was the HELP_SHOWN static); while it shows, `face::help_input`
// ([`face_rest`]) types its query (a character narrows, BackSpace widens, Return or a chord dismisses; a band press is taken and
// its release dismisses) and any other key only hides it and is NOT applied (the host's SR744 rule, decided in the core). Space and Left / Right are player.rs
// `key_route`'s, taken before `edit_post`. THE band paint ([`view_band`]) lays [`help_over`] on the band's canvas: hidden,
// the pixels go back untouched; shown, the band (`ruler_y..h`) filled `view::BG` and the held table's rows (timeline_core
// `face::HelpTable::ring`, built once per open EDL by [`ring_table`]: the ONE table's rows this face answers and receives,
// grouped by word through `keys::help_rows`, then one row per reason the other actions have no key here) in columns through THE kernel text hook ([`ViewLabels`], which also
// measures), the host's pad and gaps, the last line `...` when rows remain. A toggle marks [`BAND_DIRTY`]: no job restart,
// no save, no undo step. Wire: `[nle] edit help shown=1 rows=<n> cols=<n> at=<tick>`, `[nle] edit help shown=0`, `[nle]
// edit <verb> not applied (help hidden)` (`?` while shown is a dismiss in the core's order, so it prints this line).

/// The help's inset from the band's top and left (px; the host's).
const HELP_PAD: usize = 4;
/// The gap between a row's keys and its verb (px; the host's).
const HELP_KEY_GAP: usize = 12;
/// The gap between two columns (px; the host's).
const HELP_COL_GAP: usize = 16;
/// One help line: the `Face::Body` cell's height (px).
const HELP_PITCH: usize = 16;

/// The word `help`, performed (STRIAUNITEDK SR10259; part 2, SR1316: `HelpState::toggle`, the query goes; review round: the
/// word road's `help` arm, reached by a key's `Route::Verb("help")`, a typed `help`, or a blank `help <q>`'s
/// `Searched::Toggle`): the band is marked for the pass's repaint. Nothing to save or seek.
fn help_toggled(path: &str) -> Option<u64> {
    let mut g = EDIT.lock();
    let e = g.as_mut().filter(|e| e.path == path)?;
    e.hs.toggle();
    text_up_mark(e);
    BAND_DIRTY.store(true, Ordering::Release);
    let rows = e.hs.rows(&e.help_table);
    let cols = BAND.try_lock().and_then(|b| b.as_ref().map(|n| n.2)).map_or(0, |l| help_cols(&rows, l, 0).2.len());
    serial_println!("[nle] edit help shown={} rows={} cols={} at={}", e.hs.shown as u8, rows.len(), cols, e.st.playhead);
    None
}

/// `face::route`'s `Route::Dismiss` (the help shows: the key `verb` only hides it), performed through `HelpState::hide`
/// (SR1316). Nothing to save or seek.
fn help_hidden(path: &str, verb: &str) -> Option<u64> {
    let mut g = EDIT.lock();
    let e = g.as_mut().filter(|e| e.path == path)?;
    e.hs.hide();
    text_up_mark(e);
    BAND_DIRTY.store(true, Ordering::Release);
    serial_println!("[nle] edit {} not applied (help hidden)", verb);
    None
}

/// The help's table on this face, built once per open EDL and held in [`Edit`] (STRIAUNITEDK SR10259 on SR1312's
/// `face::HelpTable`; was rebuilt on every paint): timeline_core `face::HelpTable::ring` over the bytes that reach the editor HERE: a byte the
/// kernel's keyboard fold sends (`drivers::xhci::hid_key_ascii`, asked over every usage with no modifier, Shift, Ctrl and
/// Ctrl+Shift: Alt and Cmd send nothing, Home / End send nothing yet). The fold is the
/// US table; on another layout the layout seam (`hid_layout_events`) may not send a printable byte listed here (a dead key).
fn ring_table() -> timeline_core::face::HelpTable {
    use crate::drivers::xhci::{hid_key_ascii, HID_MOD_CTRL, HID_MOD_SHIFT};
    let mut sent = [false; 256];
    for k in 0..=u8::MAX {
        for m in [0, HID_MOD_SHIFT, HID_MOD_CTRL, HID_MOD_CTRL | HID_MOD_SHIFT] {
            sent[hid_key_ascii(k, m, false) as usize] = true;
        }
    }
    sent[0] = false;
    timeline_core::face::HelpTable::ring(&|b| sent[b as usize]) // the typing door (DESIGN-TYPINGDOOR.md (b)): PLAYER_SEEK went with it
}

/// A string's width in THE kernel text seam (`text::draw_with`'s pen x, nothing drawn).
fn help_w(s: &str) -> usize {
    super::text::draw_with(s.as_bytes(), false, super::text::Face::Body, 0, 0, 1 << 20, 0, &mut |_: isize, _: isize, _: u8| {})
}

/// The help's columns over the band `l`, starting `lead` px below the band's first line (the query line's pitch while one is
/// set): `(the first line's top, lines per column, [(first row, keys width, verb width)], rows left over)`; as many columns
/// as the width holds, at least one.
fn help_cols(rows: &[(String, &'static str)], l: timeline_core::view::Layout, lead: usize) -> (usize, usize, Vec<(usize, usize, usize)>, bool) {
    let top = l.ruler_y as usize + HELP_PAD + lead;
    let per = (l.h as usize).saturating_sub(top) / HELP_PITCH;
    let mut cols: Vec<(usize, usize, usize)> = Vec::new();
    if per == 0 {
        return (top, 0, cols, false);
    }
    let (mut x, mut start) = (HELP_PAD, 0usize);
    while start < rows.len() {
        let chunk = &rows[start..(start + per).min(rows.len())];
        let kw = chunk.iter().map(|r| help_w(&r.0)).max().unwrap_or(0);
        let pw = chunk.iter().map(|r| help_w(r.1)).max().unwrap_or(0);
        if !cols.is_empty() && x + kw + HELP_KEY_GAP + pw > l.w as usize {
            break;
        }
        cols.push((start, kw, pw));
        x += kw + HELP_KEY_GAP + pw + HELP_COL_GAP;
        start += per;
    }
    (top, per, cols, start < rows.len())
}

/// The help over the band's painted canvas `px` (layout `l`): untouched while hidden or with no line's room; shown, the
/// band filled `view::BG`, the query line on its first line (SR1316 `HelpState::query_line`, the host's `paint_help_query`)
/// and the state's rows (`HelpState::rows` over the held table, [`ring_table`]) in [`help_cols`] through [`ViewLabels`].
fn help_over(px: Vec<u8>, l: timeline_core::view::Layout, help: &timeline_core::face::HelpTable, hs: &timeline_core::face::HelpState) -> Vec<u8> {
    use timeline_core::view;
    if !hs.shown || l.ruler_y >= l.h {
        return px;
    }
    let rows = hs.rows(help);
    let query = hs.query_line();
    let (top, per, cols, cut) = help_cols(&rows, l, if query.is_some() { HELP_PITCH } else { 0 });
    if per == 0 {
        return px;
    }
    let mut c = view::Canvas { w: l.w, h: l.h, order: view::Order::Rgba, px };
    c.rect(0, l.ruler_y as i64, l.w as i64, l.h as i64, view::BG);
    let mut lab = ViewLabels(0);
    if let Some(q) = query {
        view::Text::text(&mut lab, &mut c, &q, HELP_PAD as f32, (l.ruler_y as usize + HELP_PAD) as f32 + LABEL_RISE, (HELP_PAD as i32, l.w as i32));
    }
    let mut x = HELP_PAD;
    for (ci, &(first, kw, pw)) in cols.iter().enumerate() {
        let end = (first + per).min(rows.len());
        let clip = (x as i32, (x + kw + HELP_KEY_GAP + pw).min(l.w as usize) as i32);
        for (n, (keys, verb)) in rows[first..end].iter().enumerate() {
            let baseline = (top + n * HELP_PITCH) as f32 + LABEL_RISE;
            if cut && ci + 1 == cols.len() && first + n + 1 == end {
                view::Text::text(&mut lab, &mut c, "...", x as f32, baseline, clip);
            } else {
                view::Text::text(&mut lab, &mut c, keys, x as f32, baseline, clip);
                view::Text::text(&mut lab, &mut c, verb, (x + kw + HELP_KEY_GAP) as f32, baseline, clip);
            }
        }
        x += kw + HELP_KEY_GAP + pw + HELP_COL_GAP;
    }
    c.px
}

// ---- STRIAZOOMFITTHREE (LEDGER SR9040): the Player refits on a band width change (named tail block) ----
// handlers.md §5 NLE5b's NLE-ZOOMFIT-REFIT-KERNEL, the host face's SR907 rule (`fit_mark` / `refit_on_resize`) in the
// Player: a successful `\` / `|` remembers `(sel, scale, view)` in `Edit.fit` ([`edit_fit_mark`]); [`view_band`], before
// its layout, runs [`edit_refit`]: when the band last painted ([`band_layout`]) had another width and the scale and the
// view still equal the fit's (a zoom key changes the scale), timeline_core's ONE fit again at the new width, the origin
// into `Edit.view` anchored at the playhead. The memory is taken first, so a refusal (the set emptied) is said once. The
// EDIT lock is the caller's; BAND is read by try (EDIT then BAND, the order everywhere). A view change: no undo, no save.
// Wire: `[nle] edit <zoom-fit|zoom-sel> refit w=<px> zoom=<px> squeeze=<n> t0=<tick>`, `[nle] edit <zoom-fit|zoom-sel>
// refit w=<px> refused (<why>)`. Owed: NLE-ZOOMFIT-KERNEL-WITNESS (player.rs `tests nle`).

/// After [`edit_fit`] ran `verb`: remember a successful fit's `(sel, scale, view)`; a refused one leaves the memory.
fn edit_fit_mark(fit: &mut Option<(bool, (u32, u32), Option<(i64, i64)>)>, done: bool, verb: &str, scale: (u32, u32), view: Option<(i64, i64)>) {
    if done {
        *fit = Some((verb == "zoom-sel", scale, view));
    }
}

/// [`view_band`]'s refit at the band width `w` while the last fit holds (the rule above).
fn edit_refit(e: &mut Edit, path: &str, w: u32) {
    let Some((_, prev)) = band_layout(path) else { return };
    if prev.w == w || e.fit.is_none() {
        return;
    }
    let Some((sel, scale, view)) = e.fit.take() else { return };
    if scale != e.st.scale() || view != e.view {
        return;
    }
    let verb = if sel { "zoom-sel" } else { "zoom-fit" };
    match e.st.fit(w, sel) {
        Ok(t0) => {
            e.view = Some((t0, e.st.playhead));
            e.fit = Some((sel, e.st.scale(), e.view));
            serial_println!("[nle] edit {} refit w={} zoom={} squeeze={} t0={}", verb, w, e.st.zoom, e.st.squeeze, t0);
        }
        Err(why) => serial_println!("[nle] edit {} refit w={} refused ({})", verb, w, why),
    }
}
// ---- STRIAKMARKERJUMP (LEDGER SR9064): the Player's marker jump keys through the seek door (named tail block) ----
// `;` / `'` (the ONE table's rows, the host face's keys) name SR894's view words `marker-` / `marker+`: the ONE jump
// (`EditorState::verb` -> `EditorState::jump`) on the Player's editor state, then the seek door (`vid::seek`, run by
// player.rs `edit_pass` on the returned ms). Nothing is saved, no undo step. The ms is [`seek_ms`], which the next key's
// [`tick_of`] reads back exactly (STRIAUNITEDK SR10259; the round-up that stood here made the job skip the marker's frame). Wire: `[nle] edit <verb> at=<tick> to=<tick> marker=<name>`, `[nle] edit <verb> at=<tick> unchanged`.

/// A jump key on the Player's editor state: `Some(ms)` of the new playhead for the seek door; `None` when there is
/// nowhere to go.
fn edit_jump(st: &mut timeline_core::editor::EditorState, verb: &str, at: i64) -> Option<u64> {
    let _ = st.verb(verb);
    let to = st.playhead;
    if to == at {
        serial_println!("[nle] edit {} at={} unchanged: {}", verb, at, st.jump_refusal(verb).unwrap_or_default()); // STRIAJUMPREFUSE (LEDGER SR9303): the refusal the host face words (timeline_core editor.rs tail)
        return None;
    }
    let name = st.timeline.marker_at(to).map(|m| m.name.clone()).unwrap_or_default();
    match timeline_core::editor::jump_word(verb).map(|j| j.0) { Some(timeline_core::editor::Jump::Cut) => serial_println!("[nle] edit {} at={} to={} cut={}", verb, at, to, to), Some(timeline_core::editor::Jump::Marker) => serial_println!("[nle] edit {} at={} to={} marker={}", verb, at, to, name), None => serial_println!("[nle] edit {} at={} to={}", verb, at, to) } // STRIAKCUTJUMP (LEDGER SR9091): a cut jump names its edge (file tail); STRIAKCUTJUMPMORE (LEDGER SR9108): Home / End name none (file tail)
    Some(seek_ms(st.timeline.tb, to))
}
// ---- STRIAKINSERT (LEDGER SR9062): the Player's insert / overwrite keys (named tail block) ----
// `w` / `d` / `W` / `D` in the ONE table (`timeline_core::keys` ROWS) name the host KEYS' words `insert` / `overwrite` / `insert-marked` /
// `overwrite-marked` (one character, one word on both faces). [`edit_key`] runs them unchanged: the playhead at the shown
// frame, the shown clip selected (`shown_clip`), the word through timeline_core's ONE dispatch (`EditorState::verb` -> (STRIAUNITEDK part 4: SUPERSEDED, the clip is the core's nothing-selected rule, `EditorState::verb` -> `nosel`, STRIANOSEL SR1338)
// SR852 `place_at_playhead` / SR905 `place_marked`, `Timeline::place`, the one `commit`: one undo step), the save through
// `edl::write`. W / D read the export marks the EDL carries (`* UNA MARK`). The restart: for a laying word
// (timeline_core `editor::lays`, the list held once) the seek door goes to the editor's playhead, the laid clip's end, as
// the host's does; every other key keeps the pre-verb playhead. The all-tracks words take no byte (`target`: `~`, STRIAKTARGET SR9182, moved from `A` by keeper fold SR10233). Wire:
// `[nle] edit insert at=<tick> clips=<n> undo=<n> saved=<bytes>`, `[nle] edit overwrite-marked at=<tick> refused (no in /
// out marks set)`. Host check: timeline_core editor.rs `striakinsert_tests`; the Player side is unexercised (owed
// NLE-INSERT-KERNEL-WITNESS).
// ---- STRIAKSNAP (LEDGER SR9063): the Player's snap default and the press's Option (named tail block) ----
// handlers.md §5 NLE5b's NLE-SNAP-TOGGLE-KERNEL / NLE-KERNEL-DRAG-MODS (the Alt half). The host face holds a drag snap default
// (STRIASNAPTOGGLE SR892, the word `snap` on `n`); the Player now holds its own in its editor state (`Edit::face.snap_off`, the face core's `State::snap_off` since SR10254,
// reset by a fresh EDL, kept across the job's restarts), flipped by `n` in the ONE table (`timeline_core::keys` ROWS) (the host's byte for the same
// word), intercepted in [`edit_key`] before any verb: view-only, no undo step, no save, no seek. [`edit_press`] passes
// timeline_core's ONE rule `view::press_nosnap(Option held, snap_off)` (keymap's `option_held`, the Option role), so Option
// at the press inverts the default as on the host. Control (slip / slide) is owed: keymap.rs has no Control reader
// (NLE-KERNEL-DRAG-CONTROL). Wire: `[nle] edit snap at=<tick> snap=<on|off>`; a drag pressed with snap off commits
// `snapped=none`.

/// `n`: flip the Player's snap default (`off`); nothing to save or seek, so `None`.
fn edit_snap(off: &mut bool, at: i64) -> Option<u64> {
    *off = !*off; BAND_DIRTY.store(true, Ordering::Release); // STRIAKSNAPSHOW (SR9104): a paused band repaints its snap-off badge (file tail)
    serial_println!("[nle] edit snap at={} snap={}", at, if *off { "off" } else { "on" });
    None
}
// ---- STRIAKSCRUB (LEDGER SR9060): a ruler scrub seeks per step, one in flight (named tail block) ----
// handlers.md §5 NLE5b's NLE-SCRUB-KERNEL. The host face shows the picture under the pointer on every scrub step; the Player
// showed only the release tick's. [`edit_scrub_step`] names the step the pass may seek: the live Scrub drag's tick
// (timeline_core's ONE `Drag::scrub_tick`, the host `hover`'s), when it differs from the last tick sought this drag and no
// step is in flight (the restarted job has neither presented a frame nor ended): each restart re-opens the reels and decodes
// the schedule up to the tick, so the latest tick wins and a fast drag restarts the job at most once per shown frame. The
// press resets the record ([`edit_press`]), so the pressed tick shows first. STRIAUNITEDK (SR10259): the step is the core's
// plan (`face::perform::pressed` / `moved`'s `seek`), posted at router depth ([`SCRUB_WANT`]) and performed on the pass by
// [`scrub_pass`] from [`present`] (player.rs, guarded, needs no line: an EDL's sound is its job's and player.rs's position
// follows the clock). Steps run while playing too (play goes on from the step, as the host's playhead does). Sound: the
// restarted job's stream, which no pause gates, so a paused step sounds ON from its tick, not one frame (owed
// NLE-SCRUB-KERNEL-SOUND, docs/dev/QUEUE.md). Wire: `[nle] drag scrub step at=<tick> ms=<ms>`.

/// The tick the last scrub step sought this drag (`i64::MIN`: none yet).
static SCRUB_SOUGHT: core::sync::atomic::AtomicI64 = core::sync::atomic::AtomicI64::new(i64::MIN);

/// STRIAUNITEDK (SR10259): the tick the core's last router-depth plan asked the picture to show (a ruler scrub's press, a
/// tick-changing scrub step: `face::perform::pressed` / `moved`'s `seek`), posted by [`edit_router`]; `i64::MIN`: none.
static SCRUB_WANT: core::sync::atomic::AtomicI64 = core::sync::atomic::AtomicI64::new(i64::MIN);

/// A ruler scrub drag is live (the pass asks before it reads the Player's state; a held lock answers no for one pass).
pub fn edit_scrubbing() -> bool {
    EDIT.try_lock().is_some_and(|g| g.as_ref().is_some_and(|e| e.face.drag.is_some_and(|d| d.kind == timeline_core::view::DragKind::Scrub)))
}

/// **The scrub step the pass may seek** on the EDL at `path`: `Some(ms)` of the posted tick ([`SCRUB_WANT`], the core's
/// plan) when it is not the last one sought and no step is in flight (the tick recorded); `None` otherwise (nothing posted,
/// the same tick, in flight, a lock held: the next pass asks again).
pub fn edit_scrub_step(path: &str) -> Option<u64> {
    let t = SCRUB_WANT.load(Ordering::Acquire);
    if t == i64::MIN || SCRUB_SOUGHT.load(Ordering::Acquire) == t || scrub_in_flight() {
        return None;
    }
    let tb = {
        let g = EDIT.try_lock()?;
        g.as_ref().filter(|e| e.path == path)?.st.timeline.tb
    };
    SCRUB_SOUGHT.store(t, Ordering::Release);
    let ms = seek_ms(tb, t);
    serial_println!("[nle] drag scrub step at={} ms={}", t, ms);
    Some(ms)
}

/// STRIAUNITEDK (SR10259): **the scrub step performed on the pass** ([`present`]'s first step; the Player holds STATE, and
/// [`start_at`] takes JOB / PLAY / SHUTTLE and spawns, never STATE, as player.rs `seek` does under STATE): the live EDL job
/// restarted at the posted step's ms, the Player's pause kept, so a paused Player shows the step's frame and a playing one
/// plays on from it. An EDL's sound is its job's (`snd`), so the restart carries it; player.rs's `shown_ms` follows the
/// clock [`present`] returns.
fn scrub_pass() {
    if SCRUB_WANT.load(Ordering::Acquire) == i64::MIN {
        return;
    }
    let Some(path) = JOB.try_lock().and_then(|g| g.as_ref().map(|j| j.path.clone())) else { return };
    let Some(ms) = edit_scrub_step(&path) else { return };
    let paused = PAUSED.load(Ordering::Acquire);
    start_at(&path, ms);
    PAUSED.store(paused, Ordering::Release);
}

/// A scrub step was sought this drag and its restarted job has neither presented a frame nor ended (a held lock: in flight).
fn scrub_in_flight() -> bool {
    if SCRUB_SOUGHT.load(Ordering::Acquire) == i64::MIN {
        return false;
    }
    let presented = match PLAY.try_lock() {
        Some(p) => p.presented,
        None => return true,
    };
    if presented > 0 {
        return false;
    }
    match JOB.try_lock() {
        Some(g) => g.as_ref().is_some_and(|j| !j.eos && j.err.is_none()),
        None => true,
    }
}
// ---- STRIATRANSITIONKERNEL (LEDGER SR9057): `_` / `*` a transition's length (named tail block) ----
// the ONE table (`timeline_core::keys` ROWS) `_` / `*` name timeline_core's `dur-` / `dur+` (`EditorState::verb`): [`edit_key`] has selected the shown
// clip, so the key gives the transition on that clip's head cut one tick less / more through THE length op
// (`set_transition_dur`, one commit); the save, the seek door and the `[nle] edit` line are the other keys'. Wire:
// `[nle] edit <dur-|dur+> at=<tick> transition at=<cut> dur=<n>` before it. No head transition: the keys' `refused (<why>)` line.

/// After `dur-` / `dur+` changed the timeline: the selected transition's cut and its new length.
fn edit_dur_note(st: &timeline_core::editor::EditorState, verb: &str, at: i64) {
    if verb != "dur-" && verb != "dur+" {
        return;
    }
    if let Some(x) = st.selected_transition() {
        serial_println!("[nle] edit {} at={} transition at={} dur={}", verb, at, x.at, x.dur);
    }
    let note = timeline_core::face::notes::transition_note(st); // STRIAUNITEDK part 3: the host's (nle_face.rs:10240), set even when none
    if let Some(n) = note.as_ref() {
        serial_println!("[nle] note {}", n);
    }
    BAND_NOTE.lock().set(note);
}
// ---- STRIAKSHUTTLE (LEDGER SR9061): J / K / L on the Player's EDL, through timeline_core's ONE ladder (named tail block) ----
// handlers.md §5 NLE5b's NLE-SHUTTLE-KERNEL. `j` / `k` / `l` in the ONE table (`timeline_core::keys` ROWS) name the host KEYS words `shuttle-` / `stop` /
// `shuttle+`; [`edit_key`] hands them to [`shuttle_key`], which takes the new rate from `timeline_core::editor::shuttle_rate`
// (the host face's ladder) with the core's ceiling `editor::SHUTTLE_MAX` (STRIAUNITEDK SR10259) and stores it for the EDL's path; `Some(ms)` sends
// the change through the seek door (player.rs `edit_pass` -> `vid::seek` -> [`start_at`]), whose [`shuttle_latch`] fixes
// the job's rate: [`present`]'s wall clock runs at that rate ([`shuttle_mul`]; frames the job cannot decode in time are
// passed over and counted as dropped), and at a rate other than 1 `edl_run` opens no sound ([`shuttle_sound`]: the snd
// writes its runs at 1x and has no stretch). The job decodes forward only, so `shuttle-` is refused by name. An Encode job
// is never touched. Until player.rs `edit_pass` asks [`shuttle_play`] (owed NLE-SHUTTLE-KERNEL-PASS, the line
// `if !playing {` -> `if !crate::video::vplay::shuttle_play(playing) {`) the seek door keeps the Player's play state:
// `k` sets 1x without pausing and `l` changes the rate only while playing (a paused `l` is `unchanged`).
// Wire: `[nle] shuttle <word> rate=<n>x at_ms=<ms> play=<0|1>`, `[nle] shuttle <word> unchanged rate=<n>x`,
// `[nle] shuttle- refused (the Player's job decodes forward only)`, `[nle] audio refused (shuttle <n>x: the Player's
// sound has no stretch)`.

/// The wanted rate and the EDL it belongs to (set by [`shuttle_key`], cleared by [`shuttle_close`]).
static SHUTTLE: crate::sync::Mutex<Option<(String, i64)>> = crate::sync::Mutex::new(None);
/// The rate the live job plays at (latched at [`start_at`]; 1 for every other job).
static SHUTTLE_RUN: core::sync::atomic::AtomicI64 = core::sync::atomic::AtomicI64::new(1);
/// The play state the last shuttle key asks of the Player: 0 keep, 1 play, 2 pause (taken by [`shuttle_play`]).
static SHUTTLE_PLAY: core::sync::atomic::AtomicU8 = core::sync::atomic::AtomicU8::new(0);

/// A shuttle key (`shuttle+` / `shuttle-` / `stop`) on the Player's EDL at `path`, shown at `ms`: `Some(ms)` restarts the
/// job there at the new rate (the seek door); `None`: refused, unchanged, or no editor state for `path`.
fn shuttle_key(path: &str, verb: &str, ms: u64) -> Option<u64> {
    if !EDIT.lock().as_ref().is_some_and(|e| e.path == path) {
        return None;
    }
    if verb == "shuttle-" {
        serial_println!("[nle] shuttle- refused (the Player's job decodes forward only)");
        return None;
    }
    let playing = !PAUSED.load(Ordering::Acquire);
    let rate = SHUTTLE.lock().as_ref().filter(|s| s.0 == path).map_or(1, |s| s.1);
    let next = timeline_core::editor::shuttle_rate(verb, playing, rate, timeline_core::editor::SHUTTLE_MAX); // STRIAUNITEDK (SR10259): the host's call, the core's top (8x); frames the decode cannot keep up with are passed over and counted
    let play = verb != "stop";
    if next == rate || (play && !playing) {
        serial_println!("[nle] shuttle {} unchanged rate={}x", verb, rate);
        return None;
    }
    if shuttle_hold(path, verb, rate, next) { return None; } *SHUTTLE.lock() = Some((String::from(path), next)); // STRIAKSHUTTLEHOLD (SR9105): a live Nx step, or a repeat held while a restart shows no frame (file tail)
    SHUTTLE_PLAY.store(if play { 1 } else { 2 }, Ordering::Release);
    serial_println!("[nle] shuttle {} rate={}x at_ms={} play={}", verb, next, ms, play as u8);
    Some(ms)
}

/// A job starts at `path`: its rate is the shuttle's for that EDL, else 1.
fn shuttle_latch(path: &str) {
    let r = SHUTTLE.lock().as_ref().filter(|s| s.0 == path).map_or(1, |s| s.1);
    SHUTTLE_RUN.store(r.max(1), Ordering::Release);
}

/// The live job's clock multiplier (1 unless an EDL was restarted at 2x / 4x).
fn shuttle_mul() -> u64 {
    SHUTTLE_RUN.load(Ordering::Acquire).max(1) as u64
}

/// The EDL job `jid` opens its sound: always for an Encode job and at 1x; refused by name at any other rate.
fn shuttle_sound(jid: u32) -> bool {
    if let super::export::Sink::Encode = super::export::sink(jid) {
        return true;
    }
    let r = SHUTTLE_RUN.load(Ordering::Acquire);
    if r == 1 {
        return true;
    }
    serial_println!("[nle] audio refused (shuttle {}x: the Player's sound has no stretch)", r);
    false
}

/// The Player's play state after an editing key's seek door: what the last shuttle key asked (`l` plays, `k` pauses),
/// else `playing` unchanged. For player.rs `edit_pass` (owed NLE-SHUTTLE-KERNEL-PASS).
pub fn shuttle_play(playing: bool) -> bool {
    match SHUTTLE_PLAY.swap(0, Ordering::AcqRel) {
        1 => true,
        2 => false,
        _ => playing,
    }
}

/// The Player closed or a fresh EDL opened: back to 1x.
fn shuttle_close() {
    *SHUTTLE.lock() = None;
    SHUTTLE_RUN.store(1, Ordering::Release);
    SHUTTLE_PLAY.store(0, Ordering::Release);
}
// ---- STRIAKTITLE (LEDGER SR9009): the Player's title card over the kernel text seam (named tail block) ----
// handlers.md §5 NLE5b NLE-TITLE-KERNEL. A generated title source (`timeline_core::Source::title`) has no file: `edl_run`
// keeps its text in `Reels::titles`, and its frame is a card drawn here: opaque black, one line in the title's ink, sized
// and placed by timeline_core's `view::title_fit_styled` at its `view::title_look` (STRIAKTITLESTYLE SR9100; Stria's
// `title_still` places its line by the same fit). The kernel's text seam
// (`video::text::draw_with`) has fixed faces, so the line's px picks `Face::Title` (or `Face::Body` below its cell) and a
// whole magnification k, each covered pixel a k x k block (text.rs `blowup`'s shape); the host's positions, the kernel's
// glyphs (`ViewLabels`' precedent). Drawn per step: the gap road allocates a w x h frame per step already.

/// STRIAKTITLE: the card's ink (0RGB), size (percent of the card height) and alignment (-1 / 0 / 1) for title source `id`
/// — ONE place the card reads a title style from (STRIAKTITLESTYLE SR9100: the look `view::title_look` gave at open).
fn card_style(reels: &Reels, id: timeline_core::SourceId) -> (u32, u8, i8) {
    let (size, align, k) = reels.titles.iter().find(|t| t.0 == id).map_or(timeline_core::view::TITLE_LOOK, |t| t.2);
    ((k[0] as u32) << 16 | (k[1] as u32) << 8 | k[2] as u32, size, align)
}

/// STRIAKTITLE: the face and whole magnification a `px`-tall line is drawn with: `Face::Title` when `px` reaches its cell,
/// else `Face::Body`; k = px / the face's cell height, 1 at least.
fn card_face(px: f32) -> (super::text::Face, usize) {
    let f = if px >= super::text::Face::Title.cell_h() as f32 { super::text::Face::Title } else { super::text::Face::Body };
    (f, (px as usize / f.cell_h().max(1)).max(1))
}

/// STRIAKTITLE: the frame of source `id` when it is a title (`None`: a media reel): a `w` x `h` card as `edl_frame`'s
/// `(w, h, 0RGB, no ordinal)`. The decode run in `slot` is dropped (Stria's `title_frame` parks it), so the next media
/// step opens by its seek.
fn title_card(reels: &Reels, id: timeline_core::SourceId, w: usize, h: usize, slot: &mut Option<EdlRun>) -> Option<(usize, usize, Px, Option<u32>)> {
    let text = reels.titles.iter().find(|t| t.0 == id).map(|t| t.1.as_bytes())?;
    *slot = None;
    let (ink, look, align) = card_style(reels, id); // STRIAKTITLESTYLE (LEDGER SR9100): size, alignment and ink
    let mut px = alloc::vec![0u32; w * h];
    let (size, x, baseline) = timeline_core::view::title_fit_styled(w as u32, h as u32, look, align, &mut |p| {
        let (f, k) = card_face(p);
        ((super::text::advance(text, false, f) * k) as f32, (f.cell_h() * k) as f32, 0.0)
    });
    let (f, k) = card_face(size);
    let x0 = (x.max(0.0) as usize).min(w);
    let top = baseline as isize - (f.cell_h() * k) as isize;
    let (wi, hi) = (w as isize, h as isize);
    let _ = super::text::draw_with(text, false, f, 0, 0, (w - x0) / k, ink, &mut |gx, gy, a| {
        let o = super::font::blend(0, ink, a);
        for dy in 0..k as isize {
            for dx in 0..k as isize {
                let (cx, cy) = (x0 as isize + gx * k as isize + dx, top + gy * k as isize + dy);
                if cx >= 0 && cx < wi && cy >= 0 && cy < hi {
                    px[(cy * wi + cx) as usize] = o;
                }
            }
        }
    });
    Some((w, h, px.into(), None))
}
// ---- STRIAKMETER (LEDGER SR9058): the Player's level meters (named tail block) ----
//
// The band shows a level meter per audio track, painted by timeline_core's ONE strip (`view::paint_meters`,
// `view::paint_meter_clips`, `view::meter_rect`: the host face's fns) and held by its ONE `view::MeterHold` (2 s peak
// hold, clip latch). The reading is audio_core's ONE `meter::Meter` (the host's `MixMeters` meter), fed by `snd`'s
// `make` with each TOP slot's frames it already decoded (no second decode) times the run's mixer ramp
// (`audio_core::ramp::at`, the Q8 the mixer applies). Not metered (owed): the master (the mixer's sum has no tap, and the
// band has no preview rect: `meter_rect(None)` is None there), the ring's lead; a crossfade's under slot is summed with its top (SR9101). The hold steps
// once per presented frame while not paused; a latch clears when the Player's editor state closes (`edit_close`).
// Lock: `snd` takes SND then KMETERS; the present takes EDIT then KMETERS by try; nothing is taken under KMETERS.
// Wire: `[nle] meters tracks=<n> hold=<ticks>` once per job, when the band first paints levels.

struct KMeters {
    tracks: Vec<(usize, audio_core::meter::Meter)>,
    hold: timeline_core::view::MeterHold,
    said: bool, pairs: Vec<(usize, timeline_core::view::MeterPair)>, // STRIAKMETERRESET (SR9101): each audio track's crossfade pairing (file tail)
}

static KMETERS: crate::sync::Mutex<Option<KMeters>> = crate::sync::Mutex::new(None);

/// `snd`'s frames for audio track `track` (a top slot, `paired` in a span; or its `under` slot `id`, SR9101): PCM16 in the high half of `buf`'s i32,
/// `ch` interleaved at `rate`, frame `off + j` of a run of `gain.2` frames scaled by its ramp `gain.0 .. gain.1` (Q8).
#[cfg_attr(not(any(feature = "uvc", feature = "hda-tone")), allow(dead_code))] #[allow(clippy::too_many_arguments)]
fn meter_feed(track: usize, under: bool, paired: bool, id: u32, rate: u32, ch: u8, off: u64, gain: (i64, i64, u64), buf: &[i32]) {
    if buf.is_empty() {
        return;
    }
    let ch = ch.max(1) as usize;
    let mut f: Vec<f32> = Vec::with_capacity(buf.len());
    for (j, fr) in buf.chunks(ch).enumerate() {
        let g = audio_core::ramp::at(gain.0, gain.1, (off + j as u64) as i64, gain.2 as i64) as f32 / 256.0;
        for v in fr {
            f.push((*v >> 16) as f32 / 32768.0 * g);
        }
    }
    let mut g = KMETERS.lock();
    let k = g.get_or_insert_with(|| KMeters { tracks: Vec::new(), hold: timeline_core::view::MeterHold::default(), said: false, pairs: Vec::new() }); let f = meter_pair(k, track, under, paired, id, rate, ch as u8, f); if f.is_empty() { return; } // STRIAKMETERRESET (SR9101): the span's two sources summed first, so an under never rebuilds the top's meter (file tail)
    let i = match k.tracks.binary_search_by_key(&track, |(t, _)| *t) {
        Ok(i) => i,
        Err(i) => {
            k.tracks.insert(i, (track, audio_core::meter::Meter::new(rate)));
            i
        }
    };
    if k.tracks[i].1.rate() != rate.max(1) {
        k.tracks[i].1 = audio_core::meter::Meter::new(rate);
    }
    k.tracks[i].1.push(&f, ch);
}

/// The readings start from silence (a job's sound opened or closed); holds and latches stay.
#[cfg_attr(not(any(feature = "uvc", feature = "hda-tone")), allow(dead_code))]
fn meter_open() {
    if let Some(k) = KMETERS.lock().as_mut() {
        k.tracks.clear(); k.pairs.clear(); // STRIAKMETERRESET (SR9101): a seek / restart opens no span (file tail)
        k.said = false;
    }
}

/// Every reading, hold and latch gone (the Player's editor state closed).
fn meter_clear() {
    *KMETERS.lock() = None;
}

/// The meters over the band's painted RGBA `px` on layout `l`: on a newly presented frame (`fresh`) while not paused the
/// hold steps (`view::meter_hold_ticks(fps)`); the strip shows the readings while not paused, the clip caps always.
/// Nothing to read (or the lock busy) paints nothing.
fn band_meters(px: Vec<u8>, l: timeline_core::view::Layout, fresh: bool, fps: Option<u32>) -> Vec<u8> {
    use timeline_core::view;
    let Some(mut g) = KMETERS.try_lock() else { return px };
    let Some(k) = g.as_mut() else { return px };
    let playing = !PAUSED.load(Ordering::Acquire);
    let levels: Vec<view::MeterLevel> = k.tracks.iter().map(|(t, m)| view::MeterLevel { track: Some(*t), peak_db: m.peak_db(), rms_db: m.rms_db() }).collect();
    if fresh && playing {
        k.hold.step(Some(&levels), view::meter_hold_ticks(fps));
    }
    if !k.said && !levels.is_empty() {
        k.said = true;
        serial_println!("[nle] meters tracks={} hold={}", levels.len(), view::meter_hold_ticks(fps));
    }
    let shown = k.hold.strip(playing, levels);
    view::paint_meter_clips(view::paint_meters(px, l, view::Order::Rgba, &shown), l, view::Order::Rgba, k.hold.clipped())
}
// ---- STRIAKOPACITY (LEDGER SR9013): the opacity layer's wire and the Player's opacity keys (named tail block) ----
// The Player already blends a non-opaque winner through SR868's Dissolve `VideoMix` (`edl_mix`, the ONE `vmix::mix_step`).
// Each video step's layer opacity is timeline_core's `schedule::step_opacity` (`EdlReport.layer`): a refused second slot on
// an opacity tick reads `[vplay] opacity: <pct>% layer's second decoder slot refused (<why>); the top shows opaque` instead
// of the transition line, and the job's opacity ticks are counted, `[nle] opacity layer mixed=<n> refused=<n>` after
// `[nle] job exit` (only when nonzero: an opaque or transition EDL's serial is byte-identical). the ONE table (`timeline_core::keys` ROWS) `8` / `9`
// are the host KEYS' `opacity-` / `opacity+` on the clip [`edit_key`] selects ([`shown_clip`]: the top layer, the clip whose (STRIAUNITEDK part 4: SUPERSEDED, the clip is the core's nothing-selected rule, `EditorState::verb` -> `nosel`, STRIANOSEL SR1338)
// opacity shows), through `EditorState::verb`'s one commit; `[nle] edit opacity<-|+> -> <pct>% at=<tick>`.

/// STRIAKOPACITY: an opacity tick's refused second slot named by its layer; false (nothing printed) off an opacity tick.
fn layer_refused_line(rep: &EdlReport, why: &str) -> bool {
    let Some(p) = rep.layer else { return false };
    serial_println!("[vplay] opacity: {}% layer's second decoder slot refused ({}); the top shows opaque", p, why);
    true
}

/// STRIAKOPACITY: the job's opacity ticks, mixed and refused; nothing when the EDL has none.
fn layer_exit(rep: &EdlReport) {
    if rep.layer_mixed == 0 && rep.layer_refused == 0 {
        return;
    }
    serial_println!("[nle] opacity layer mixed={} refused={}", rep.layer_mixed, rep.layer_refused);
}

/// STRIAKOPACITY: after an `opacity-` / `opacity+` key changed the timeline, the selected clip's new percent.
fn edit_opacity_note(st: &timeline_core::editor::EditorState, verb: &str, at: i64) {
    if verb != "opacity-" && verb != "opacity+" {
        return;
    }
    let Some(c) = st.acting() else { return }; // STRIAUNITEDK part 4: the host's G1 read
    serial_println!("[nle] edit {} -> {}% at={}", verb, c.opacity, at);
}
// ---- STRIAKWAVEFORM (LEDGER SR9059): the view band's waveforms (named tail block) ----
// The Player's track view paints each audio clip's waveform through timeline_core's ONE painter (`paint_peaks`, from
// `paint_in`'s audio-body arm) over the SAME hook object STRIAKTHUMBS hands it ([`KThumbs`]: its `peaks` map answers
// `peaks`, `gain_q16` is audio_core's `ramp::gain_q16`, the curve snd's `ramp::layer_q8` mixes by). WHICH source is
// scanned next is timeline_core's ONE want rule (`view::peaks_want`, Stria's `wave_fill` loops over it too). The scan runs
// in the EDL job's idle time ([`thumbs_wait`]: the queue full, or paused) once no still is wanted, ONE step per call
// ([`peaks_step`]): a tenth of a second of the source when its rate is a whole number of buckets, else a second (both
// bucket-aligned, so the table is the one-call table), decoded through audio_core's ONE door (`container::open_demuxed`
// over the reel's demuxer share, snd's door, from the stream top; no mixer, so the silent-twin image paints it too) and
// reduced by THE ONE `view::peaks_of`; the decode never holds THUMBS (the paint's `try_lock` keeps its stills). A finished
// table lands in the map and marks [`BAND_DIRTY`] (STRIAKWAVEPARTIAL SR9102: the table is published as it grows; the
// want asks the painted sources first and evicts least-recently-seen tables for them; see that block).
// RULES: a reel with no audio track caches `None`; one audio_core does not play, or its door refuses, caches `None` and counts refused; REFUSED BY SIZE: a table over KPEAK_MAX buckets (one
// hour) or past KPEAK_BYTES across the held tables (by the track's stated duration first, then by the buckets made)
// caches `None` (SR9102: a painted source evicts off-canvas tables first; an off-canvas one is deferred, not cached). The
// tables go with the EDL path (`KThumbs` is per path) and with the Player ([`thumbs_close`]). The scan's table may differ
// from the host face's by its origin (the host decodes from the stream's first presentation time).
// Wire: `[nle] peaks edl=<path> scans=<n> held=<n> refused=<n> evicted=<n> deferred=<n> bytes=<n> ms_max=<n>` each time the
// want runs dry after a scan.
// Owed: NLE-WAVEFORM-KERNEL-WITNESS, NLE-WAVEFORM-KERNEL-ORIGIN (EVICT and PARTIAL BUILT by SR9102).
/// STRIAKWAVEFORM (SR9059): one table's most buckets (an hour at `PEAKS_PER_SEC`).
const KPEAK_MAX: u64 = 360_000;
/// STRIAKWAVEFORM (SR9059): the most bytes every held table takes together.
const KPEAK_BYTES: u64 = 2 * 1024 * 1024;
/// STRIAKWAVEFORM (SR9059): the scan in progress: source `src` through its decoder, the buckets it may reach (`cap`), the
/// buckets its stated duration asks (`want`), the buckets published so far (`n`: STRIAKWAVEPARTIAL SR9102, the table
/// itself is `KThumbs.peaks[src]`, grown each step), the decode's reused buffer and time, the last band mark (`dirty`, ms).
struct KScanRun {
    src: timeline_core::SourceId,
    dec: audio_core::Decoder,
    rate: u32,
    ch: u16,
    cap: u64,
    want: u64,
    n: u64,
    buf: Vec<f32>,
    ms: u64,
    dirty: u64,
}

/// STRIAKWAVEFORM (SR9059): the job's scan state for the EDL at `path` and its counters for the wire. STRIAKWAVEPARTIAL
/// (SR9102): the want count `stamp`, each painted source's last want (`seen`), the off-canvas sources refused by size
/// (`deferred`: asked again once painted), the tables evicted.
struct KScan {
    path: String,
    run: Option<KScanRun>,
    scans: u64,
    refused: u64,
    ms_max: u64,
    said: bool,
    stamp: u64,
    seen: alloc::collections::BTreeMap<timeline_core::SourceId, u64>,
    deferred: alloc::collections::BTreeSet<timeline_core::SourceId>,
    evicted: u64,
}

static KSCAN: crate::sync::Mutex<Option<KScan>> = crate::sync::Mutex::new(None);
/// STRIAKWAVEFORM (SR9059): THE one place a Player table is built (empty, at `PEAKS_PER_SEC`).
fn kpeaks_new() -> timeline_core::view::Peaks {
    timeline_core::view::Peaks { per_sec: timeline_core::view::PEAKS_PER_SEC, buckets: Vec::new(), chans: Vec::new(), lod: Vec::new() }
}
/// STRIAKWAVEFORM (SR9059): THE one place a Player table grows (the next step's buckets appended).
fn kpeaks_extend(p: &mut timeline_core::view::Peaks, more: timeline_core::view::Peaks) {
    p.buckets.extend(more.buckets);
}
/// STRIAKWAVEFORM (SR9059): one step of the peak scan for the job `jid` of the EDL at `path` (the block's rules). True: a
/// step was taken (the caller loops); false: nothing to scan (the caller waits). STRIAKWAVEPARTIAL (SR9102): each step's
/// buckets are appended to the published table under a short THUMBS lock (the decode outside it), the band marked at most
/// every KPEAK_PAINT_MS; the want stamps the painted sources, asks them first, then the full rule (deferred skipped).
fn peaks_step(jid: u32, path: &str, reels: &Reels, tl: &timeline_core::Timeline) -> bool {
    use audio_core::AudioDecoder as _;
    use timeline_core::view::{peaks_of, peaks_seen, peaks_want, PEAKS_PER_SEC};
    if GEN.load(Ordering::Acquire) != jid {
        return false;
    }
    let mut g = KSCAN.lock();
    if g.as_ref().is_none_or(|k| k.path != path) {
        *g = Some(KScan { path: String::from(path), run: None, scans: 0, refused: 0, ms_max: 0, said: false, stamp: 0, seen: alloc::collections::BTreeMap::new(), deferred: alloc::collections::BTreeSet::new(), evicted: 0 });
    }
    let Some(k) = g.as_mut() else { return false };
    if let Some(r) = k.run.as_mut() {
        let t0 = now();
        let step = (if r.rate % PEAKS_PER_SEC == 0 { r.rate / 10 } else { r.rate }) as usize;
        let ch = r.ch.max(1) as usize;
        r.buf.resize(step * ch, 0.0);
        let got = r.dec.next(&mut r.buf).unwrap_or(0); // a decode error ends the table where it stands
        let more = if got > 0 { Some(peaks_of(r.rate, r.ch, &r.buf[..got * ch], PEAKS_PER_SEC)) } else { None };
        r.ms += now().saturating_sub(t0);
        r.n += more.as_ref().map_or(0, |m| m.buckets.len() as u64);
        let over = r.n > r.cap;
        let done = got != step || over;
        let live = {
            let mut tg = THUMBS.lock();
            match tg.as_mut().filter(|t| t.path == path).and_then(|t| { t.peaks_gen = kpeaks_gen(); t.peaks.get_mut(&r.src) }) { // STRIAUNITEDK (SR10259): a table write
                Some(e) => {
                    if over {
                        *e = None;
                    } else if let (Some(p), Some(m)) = (e.as_mut(), more) {
                        kpeaks_extend(p, m);
                    }
                    true
                }
                None => false, // the EDL's tables went (another EDL, the Player closed): the run ends
            }
        };
        let t1 = now();
        if live && (done || t1.saturating_sub(r.dirty) >= KPEAK_PAINT_MS) {
            r.dirty = t1;
            BAND_DIRTY.store(true, Ordering::Release);
        }
        if live && !done {
            return true;
        }
        let Some(r) = k.run.take() else { return true };
        if over {
            k.refused += 1;
        } else if live {
            k.scans += 1;
        }
        k.ms_max = k.ms_max.max(r.ms);
        return true;
    }
    let mut tg = THUMBS.lock();
    let Some(t) = tg.as_mut().filter(|t| t.path == path) else { return false };
    k.stamp += 1;
    let stamp = k.stamp;
    if let Some(l) = t.l {
        for s in peaks_seen(tl, &l) {
            k.seen.insert(s, stamp);
        }
    }
    let bytes: u64 = t.peaks.values().flatten().map(kpeaks_bytes).sum();
    let visible = t.l.and_then(|l| peaks_seen(tl, &l).find(|s| !t.peaks.contains_key(s)));
    let rest = if visible.is_none() { peaks_want(tl, &|s| t.peaks.contains_key(&s) || k.deferred.contains(&s)) } else { None };
    let (src, seen) = match (visible, rest) {
        (Some(s), _) => (s, true),
        (None, Some(s)) => (s, false),
        (None, None) => {
            if !k.said {
                k.said = true;
                let held = t.peaks.values().filter(|p| p.is_some()).count();
                serial_println!("[nle] peaks edl={} scans={} held={} refused={} evicted={} deferred={} bytes={} ms_max={}", path, k.scans, held, k.refused, k.evicted, k.deferred.len(), bytes, k.ms_max);
            }
            return false;
        }
    };
    k.said = false;
    k.deferred.remove(&src);
    let evictable: u64 = if seen { t.peaks.iter().filter(|(s, _)| k.seen.get(*s) != Some(&stamp)).filter_map(|(_, p)| p.as_ref()).map(kpeaks_bytes).sum() } else { 0 };
    match peaks_open(reels, src, KPEAK_BYTES.saturating_sub(bytes - evictable)) {
        Ok(Some(mut run)) => {
            if seen {
                peaks_evict(t, k, stamp, run.want);
            }
            run.dirty = now();
            t.peaks.insert(src, Some(kpeaks_new())); t.peaks_gen = kpeaks_gen(); // STRIAUNITEDK (SR10259): a table write
            k.run = Some(run);
        }
        Ok(None) => {
            t.peaks.insert(src, None); t.peaks_gen = kpeaks_gen(); // STRIAUNITEDK (SR10259): a table write
        }
        Err(true) if !seen => {
            k.deferred.insert(src);
        }
        Err(_) => {
            k.refused += 1;
            t.peaks.insert(src, None); t.peaks_gen = kpeaks_gen(); // STRIAUNITEDK (SR10259): a table write
        }
    }
    true
}

/// STRIAKWAVEFORM (SR9059): source `src`'s scan opened within `room` bytes (STRIAKWAVEPARTIAL SR9102: the caller's grant,
/// the free bytes plus, for a painted source, the evictable ones) (the block's rules). `Ok(None)`: no reel or no audio
/// track; `Err(true)`: refused by size; `Err(false)`: audio_core does not play it or its door refused.
fn peaks_open(reels: &Reels, src: timeline_core::SourceId, room: u64) -> Result<Option<KScanRun>, bool> {
    use audio_core::AudioDecoder as _;
    let Some(r) = reels.get(src) else { return Ok(None) };
    let Some((i, _)) = r.a else { return Ok(None) };
    let t = &r.d.tracks()[i];
    if !audio_core::container::plays(r.d.format(), &t.codec) {
        return Err(false);
    }
    let cap = KPEAK_MAX.min(room);
    let stated = (t.duration_ns as u128 * timeline_core::view::PEAKS_PER_SEC as u128).div_ceil(1_000_000_000) as u64;
    if stated > cap {
        return Err(true);
    }
    let dec = audio_core::Decoder::from_source(audio_core::container::open_demuxed(r.d.share()).map_err(|_| false)?);
    let info = dec.info();
    if info.rate == 0 {
        return Err(false);
    }
    Ok(Some(KScanRun { src, dec, rate: info.rate, ch: info.channels.max(1), cap, want: stated, n: 0, buf: Vec::new(), ms: 0, dirty: 0 }))
}

// ---- STRIAKSEQ (LEDGER SR9065): the image-sequence reel (named tail block) ----
// A reel with no movie file beside the EDL is an image sequence when `<dir>/<REEL>/` holds frames named `<digits><ext>`
// (timeline_core::seq's `dir_shape`, the six pixel_core formats of `seq::format`): one file a timeline tick (the EDL
// rate `* UNA SEQRATE` maps ticks to files through `timeline_core::seq`, STRIAKSEQRATE SR9125), each step reads its ONE file (`read_all`) and
// decodes it upright through `timeline_core::seq::decode` (Stria's `seq_frame` decode). A sequence has no sound (`snd`
// builds its sources from `Reels::reels` only). Built once by `edl_run`, owned by the job's `Reels`: no lock. Wire:
// `[nle] reel <R> path=<dir>/<R>/ codec=seq frames=<n> <w>x<h>`; refusals `seq-refused`, `seq-length`, `seq-frame-missing`.

/// One sequence reel: its directory, the pattern `<width digits><suffix>`, the file numbers `first..=last` and the
/// upright size of its first file.
struct SeqReel {
    /// The job's principal (QUARRYPRINCIPAL C4, SR10298).
    who: Actor,
    id: timeline_core::SourceId,
    dir: String,
    width: usize,
    suffix: String,
    first: u64,
    last: u64,
    w: u32,
    h: u32, rate: timeline_core::seq::Rate, hold: bool, bad: crate::sync::Mutex<Vec<u64>>, // STRIAKSEQHOLDDECODE (LEDGER SR9188): the reel's files found unreadable under hold, per job (file tail); STRIAKSEQHOLD (LEDGER SR9176): the reel's hole policy, read from the model at open (file tail); STRIAKSEQRATE (LEDGER SR9125): the reel's rate on the tick, the source's `* UNA SEQRATE` (file tail)
}

impl SeqReel {
    /// The path of file number `n`.
    fn path(&self, n: u64) -> String {
        alloc::format!("{}/{:0w$}{}", self.dir, n, self.suffix, w = self.width)
    }
    /// The reel's length in ticks: one per file number `first..=last`.
    fn len(&self) -> i64 {
        (self.last - self.first + 1) as i64
    }
    /// The ONE tick-to-file rule: file `first + k` at one file a tick (`rate` None), else `(R, tick num, tick den)` maps
    /// `first + floor(k * R * num / den)` (Stria's `Seq::file_at`; the EDL's sequence rate arrives with SR9053). `None` on
    /// overflow.
    fn file_at(&self, k: u64) -> Option<u64> { // STRIAKSEQRATE (LEDGER SR9125): at the reel's own rate (file tail)
        timeline_core::seq::file_at(self.first, k, self.rate) // STRIAKSEQRATE (LEDGER SR9125): timeline_core's rule, Stria's too (file tail)
    }
}

impl Reels {
    /// Source `id`'s sequence reel, when it is one.
    fn seq(&self, id: timeline_core::SourceId) -> Option<&SeqReel> {
        self.seqs.iter().find(|q| q.id == id)
    }
}

/// Open source `s` as a sequence reel from `<dir>/<REEL>/`: `Ok(false)` when there is no such directory (the caller's
/// `reel-missing` stands). Refused by name: no frame file, an EDL length past the files (`seq-length`), a first file that
/// is not its suffix's format or does not decode.
fn seq_open(mt: &Actor, reels: &mut Reels, dir: &str, s: &timeline_core::Source) -> Result<bool, (&'static str, Option<String>)> {
    let sd = alloc::format!("{}/{}", dir, s.reel);
    let Ok(ents) = mt.read_dir(&sd) else { return Ok(false) };
    let names: Vec<&str> = ents.iter().filter(|e| matches!(e.kind, crate::fs::vfs::NodeKind::File)).map(|e| e.name.as_str()).collect();
    let Some((width, suffix)) = timeline_core::seq::dir_shape(names.iter().copied()) else {
        return Err(("seq-refused", Some(alloc::format!("reel {}: no frame file (<digits>.png|.jpg|.jpeg|.gif|.bmp|.qoi|.webp) in {}/", s.reel, sd))));
    };
    let (mut first, mut last) = (u64::MAX, 0u64);
    for n in names.iter().filter_map(|name| timeline_core::seq::number("", width, &suffix, name)) {
        (first, last) = (first.min(n), last.max(n));
    }
    if first == u64::MAX {
        return Err(("seq-refused", Some(alloc::format!("reel {}: no frame file in {}/", s.reel, sd))));
    }
    let mut q = SeqReel { who: mt.again(), id: s.id, dir: sd, width, suffix, first, last, w: 0, h: 0, hold: false, bad: crate::sync::Mutex::new(Vec::new()), rate: timeline_core::seq::rate_tick(timeline_core::seq::source_rate(s), reels.tb).map_err(|()| ("seq-rate", Some(alloc::format!("reel {}: its rate is too fine for the timeline's tick", s.reel))))? }; // STRIAKSEQHOLD (LEDGER SR9176): hold off until the model's `seq_holes` folds (NLE-SEQ-KERNEL-HOLDFIELD) (file tail); STRIAKSEQRATE (LEDGER SR9125): the source's rate folded on the tick (file tail)
    if s.duration > q.ticks() { // STRIAKSEQRATE (LEDGER SR9125): ticks at the reel's rate (file tail)
        return Err(("seq-length", Some(alloc::format!("reel {}: the EDL says {} ticks, {}/ holds files {}..={} ({}; a sequence plays one file a tick{})", s.reel, s.duration, q.dir, first, last, q.len(), q.rate.map(|_| alloc::format!(", at{} {} ticks", seq_rate_note(&q), q.ticks())).unwrap_or_default())))); // STRIAKSEQRATE (LEDGER SR9125): the rate it plays at, when set (file tail)
    }
    let p = q.path(first);
    let bytes = read_all_as(mt, &p).map_err(|e| ("read-refused", Some(alloc::format!("{}: {}", p, e))))?;
    let (fmt, name) = timeline_core::seq::format(&q.suffix).ok_or_else(|| ("seq-refused", Some(alloc::format!("{}: not a sequence frame format", p))))?;
    if pixel_core::sniff(&bytes) != Some(fmt) {
        return Err(("seq-refused", Some(alloc::format!("{}: not a {} file", p, name))));
    }
    let img = timeline_core::seq::decode(&bytes).map_err(|e| ("decode-refused", Some(alloc::format!("{}: {:?}", p, e))))?;
    (q.w, q.h) = (img.width, img.height);
    serial_println!("[nle] reel {} path={}/ codec=seq frames={} {}x{}{}", s.reel, q.dir, q.len(), q.w, q.h, seq_rate_note(&q)); // STRIAKSEQRATE (LEDGER SR9125): ` @<n>[/<d>]` when rated (file tail)
    seq_files_note(&q.dir, q.last - q.first + 1); reels.seqs.push(q); // STRIAKSEQRATEFACE (LEDGER SR9151): the file count the `@` key reads (file tail)
    Ok(true)
}

/// The picture facts `(w, h, codec)` when the first scheduled video source is a sequence reel.
fn seq_facts(steps: &[timeline_core::schedule::Step], reels: &Reels) -> Option<(u32, u32, &'static str)> {
    let id = steps.iter().filter(|s| s.kind == timeline_core::Kind::Video).find_map(|s| s.src)?;
    reels.seq(id).map(|q| (q.w, q.h, "seq"))
}

/// The frame of sequence source `id` at source tick `src_t` as `edl_frame` returns it (`None`: not a sequence): the run
/// in `slot` is dropped (the next movie step opens by its seek, Stria's rule), file `first + src_t` is read and decoded
/// upright, its RGBA packed to 0RGB. A tick past the last file is `reel-short`, a file gone `seq-frame-missing`.
fn seq_frame(reels: &Reels, id: timeline_core::SourceId, src_t: i64, slot: &mut Option<EdlRun>) -> Option<Result<(usize, usize, Px, Option<u32>), (&'static str, Option<String>)>> {
    let q = reels.seq(id)?;
    *slot = None;
    let Some(n) = u64::try_from(src_t).ok().and_then(|k| q.file_at(k)).filter(|&n| n <= q.last) else {
        return Some(Err(("reel-short", Some(alloc::format!("reel {} ran out at source tick {}", id.0, src_t)))));
    };
    Some(seq_hold_frame(q, id, n)) // STRIAKSEQHOLDDECODE (LEDGER SR9188): the pick, read and decode of one file, walked on past a bad file under hold (file tail); STRIAKSEQHOLD (LEDGER SR9176): under hold a missing number shows the nearest present file (file tail)
}

// ---- STRIAKSEQSOUND (LEDGER SR9103): the Player's kept sequence frames (named tail block) ----
// A seek or an edit restarts the EDL job (its `Reels` rebuilt), so the kept frames live in one static, keyed by the reel
// directory, each reel's set a timeline_core `seq::Kept` (Stria's kept set, ONE rule: at most `seq::KEPT` frames, least
// recently used dropped first, the newest always kept, a frame served only while its file's stamp `(size, mtime)` is the
// one it was kept with, a file with no mtime never kept). The Player's byte cap is its own, [`SEQ_KEPT_BYTES`], while
// [`slot_room`] grants a frame of that size, else 0 (only the newest stays). `SEQ_KEPT` is locked for one get or one put,
// never across a stat, a read, a decode or the copy out (the Arc is cloned under it); cleared at [`edit_close`].
// Wire: `[nle] seq kept down to one frame (heap free_kb=<n> need_kb=<n>)` once each time the heap check starts refusing.
// NLE-SEQ-KERNEL-SEEKSKIP: [`seq_skip`] — a sequence step before the seek point is shown black and unseen, never read.

/// The Player's byte cap per sequence reel's kept set (Stria's `seq::KEPT_BYTES` is a desktop's).
const SEQ_KEPT_BYTES: usize = 16 * 1024 * 1024;

/// The kept sequence frames, one set per reel directory (0RGB pictures, stamp `(size, mtime)`).
static SEQ_KEPT: crate::sync::Mutex<Vec<(String, timeline_core::seq::Kept<Vec<u32>, (u64, u64)>)>> = crate::sync::Mutex::new(Vec::new());

/// Set while the heap check refuses (the down-to-one line is printed once per refusal run).
static SEQ_KEPT_LOW: AtomicBool = AtomicBool::new(false);

/// The file at `p`: `(present, stamp)` from ONE stat; the stamp is `None` when the file is gone or its medium keeps no mtime.
fn seq_stamp(a: &Actor, p: &str) -> (bool, Option<(u64, u64)>) {
    match a.stat(p) {
        Ok(st) => (true, st.mtime.map(|m| (st.size, m))),
        Err(_) => (false, None),
    }
}

/// File number `n` of the reel in `dir` from the kept set, as `edl_frame` returns a picture, when its stamp is still `stamp`.
fn seq_kept_get(dir: &str, n: u64, stamp: Option<(u64, u64)>) -> Option<(usize, usize, Px, Option<u32>)> {
    let (w, h, px) = {
        let mut g = SEQ_KEPT.lock();
        let k = g.iter_mut().find(|e| e.0 == dir)?;
        k.1.get(n, stamp)?
    };
    Some((w as usize, h as usize, Px::from((*px).clone()), None))
}

/// Keep file number `n`'s decoded 0RGB picture in the reel `dir`'s set (cap [`SEQ_KEPT_BYTES`] while [`slot_room`] grants,
/// else 0) and hand it on as `edl_frame` returns it.
fn seq_kept_put(dir: &str, n: u64, stamp: Option<(u64, u64)>, w: u32, h: u32, px: Vec<u32>) -> (usize, usize, Px, Option<u32>) {
    if stamp.is_none() {
        return (w as usize, h as usize, Px::from(px), None);
    }
    let cap = match slot_room(w as usize, h as usize) {
        Ok(()) => {
            SEQ_KEPT_LOW.store(false, Ordering::Relaxed);
            SEQ_KEPT_BYTES
        }
        Err(why) => {
            if !SEQ_KEPT_LOW.swap(true, Ordering::Relaxed) {
                serial_println!("[nle] seq kept down to one frame ({})", why);
            }
            0
        }
    };
    let kept = alloc::sync::Arc::new(px.clone());
    {
        let mut g = SEQ_KEPT.lock();
        let i = match g.iter().position(|e| e.0 == dir) {
            Some(i) => i,
            None => {
                g.push((String::from(dir), timeline_core::seq::Kept::default()));
                g.len() - 1
            }
        };
        g[i].1 .1 = cap;
        g[i].1.put(n, w, h, kept, stamp);
    }
    (w as usize, h as usize, Px::from(px), None)
}

/// NLE-SEQ-KERNEL-SEEKSKIP: `true` when source `id` is a sequence reel and its step at `pts_ms` falls before the seek
/// (`seek_ms`): the step is never shown, and a sequence has no run state to advance, so it is not read or decoded. The live
/// run is dropped as `seq_frame` drops it (the next movie step opens by its seek).
fn seq_skip(reels: &Reels, id: timeline_core::SourceId, pts_ms: u64, seek_ms: u64, run: &mut Option<EdlRun>) -> bool {
    if pts_ms >= seek_ms || reels.seq(id).is_none() {
        return false;
    }
    *run = None;
    true
}

// ── STRIASTACK (LEDGER SR9066): a stack deeper than the two decoder slots, refused by name (named tail block) ─────────────
// handlers.md NLE-OPACITY-STACK. timeline_core's step carries the layers under the mixed one in `Step::stack`; the Player has
// two decoder slots (`run`, `mix`), so it shows the top two layers (the step's own picture over `vmix`'s source) and names
// the rest: `[vplay] opacity: a stack of <n> layers refused (two decoder slots); the top two show` for the first four.
// NLE-STACK-KERNEL BUILT by STRIASTACKKERNEL (SR9092, the section below): the stack decodes, and the line names a refused slot's why.

/// STRIASTACK: a refused stack (STRIASTACKKERNEL SR9092: only when a stack slot is refused, `why`) is counted and, for the
/// first four, named on the wire; `n` is the stack's entries under the mixed layer.
fn stack_refuse(rep: &mut EdlReport, n: usize, why: &str) {
    rep.stack_refused += 1;
    if rep.stack_refused <= 4 {
        serial_println!("[vplay] opacity: a stack of {} layers refused ({}); the top two show", n + 2, why);
    }
}

// ── STRIASTACKKERNEL (LEDGER SR9092): the Player decodes the stack through two more slots (named tail block) ─────────────
// handlers.md NLE-STACK-KERNEL. A step's `stack` (timeline_core `Step::stack`, bottom to top) decodes each layer with a
// source on its own slot (`stack[j]`, the third and fourth decoder slots) through THE `edl_frame` road (its opens counted
// as `mix_seeks`); a slot about to open asks `slot_room` first. The layers and `a` (the mixed layer's frame) are
// composited by timeline_core's ONE `vmix::stack_composite` (Stria's order), then `edl_mix` puts the step's own picture on.
// A refused slot (heap, size, codec) drops the stack runs and is named by `stack_refuse`; the top two show. The runs move
// between slots as a stack forms or shrinks by timeline_core's `vmix::hand_stack` (edl_run), the schedule's handoff's half.

/// STRIASTACKKERNEL: `a` (the `vmix` source's RGBA, `w x h`) composited over `s.stack` (see the section head).
#[allow(clippy::too_many_arguments)]
fn edl_stack(
    reels: &Reels,
    tb: timeline_core::Timebase,
    s: &timeline_core::schedule::Step,
    stack: &mut [Option<EdlRun>; timeline_core::schedule::STACK_UNDER],
    a: &mut Vec<u8>,
    w: usize,
    h: usize,
    rep: &mut EdlReport,
) -> Result<(), (&'static str, Option<String>)> {
    if s.stack == timeline_core::schedule::NO_STACK {
        return Ok(());
    }
    let n = s.stack.iter().filter(|m| m.is_some()).count();
    // Err(Ok(why)): a refused slot (named, the top two show); Err(Err(e)): the job's own error.
    let r = timeline_core::vmix::stack_composite(s, a, w as u32, h as u32, |j, m| -> Result<Vec<u8>, Result<String, (&'static str, Option<String>)>> {
        let Some(src) = m.src else { return Ok([0u8, 0, 0, 255].repeat(w * h)) };
        if m.seek.is_some() || stack[j].as_ref().map(|x| x.src) != Some(src) {
            if let Err(why) = slot_room(w, h) {
                return Err(Ok(why));
            }
        }
        match edl_frame(reels, tb, &mut stack[j], src, m.src_t, m.seek.is_some(), rep, true) {
            Ok((ow, oh, px, _)) if (ow, oh) == (w, h) => Ok(unpack(px.rgb())),
            Ok((ow, oh, _, _)) => Err(Ok(alloc::format!("size {}x{} != {}x{}", ow, oh, w, h))),
            Err(("codec-refused", e)) => Err(Ok(alloc::format!("codec: {}", e.unwrap_or_default()))),
            Err(e) => Err(Err(e)),
        }
    });
    match r {
        Ok(()) => {
            rep.stacked += 1;
            if rep.stacked == 1 {
                let slots = 2 + s.stack.iter().filter(|m| m.is_some_and(|m| m.src.is_some())).count();
                serial_println!("[vplay] opacity: a stack of {} layers decoded ({} decoder slots)", n + 2, slots);
            }
            Ok(())
        }
        Err(Ok(why)) => {
            *stack = Default::default();
            stack_refuse(rep, n, &why);
            Ok(())
        }
        Err(Err(e)) => Err(e),
    }
}

// ---- STRIAKCUTJUMP (LEDGER SR9091): Up / Down the Player's clip-edge jumps (named tail block) ----
// The arrows are single bytes (una_abi `KEY_UP` / `KEY_DOWN`); player.rs `key_route` keeps Space and Left / Right for the
// transport and hands Up / Down to `edit_post`, which posts a byte `edit_verb` names: `edit_verb` reads the ONE table
// (`timeline_core::keys` ROWS, ONEKEYSKERNEL SR10254), whose Up / Down rows name `cut-` / `cut+`, and `edit_key` routes them to
// [`edit_jump`] (the ONE jump, the seek door, no save, no undo step). Wire: `[nle] edit <cut-|cut+> at=<tick> to=<tick>
// cut=<tick>`, `[nle] edit <cut-|cut+> at=<tick> unchanged`. timeline_core does not link una_abi: the bytes are tied below.
// ONEKEYSKERNEL (SR10254): the ONE table's ring door names the named keys by timeline_core `keys::NAMED`'s ring bytes;
// timeline_core does not link una_abi, so every byte una_abi defines for one of them is tied here at compile time.
const _: () = {
    use timeline_core::keys::{Named, NAMED};
    let want: [(Named, u8); 7] = [(Named::Left, una_abi::KEY_LEFT), (Named::Right, una_abi::KEY_RIGHT), (Named::Up, una_abi::KEY_UP), (Named::Down, una_abi::KEY_DOWN), (Named::Escape, una_abi::KEY_ESC), (Named::PageUp, una_abi::KEY_PGUP), (Named::PageDown, una_abi::KEY_PGDN)];
    let mut i = 0;
    while i < want.len() {
        let mut j = 0;
        let mut hit = false;
        while j < NAMED.len() {
            if NAMED[j].0 as u8 == want[i].0 as u8 {
                assert!(matches!(NAMED[j].3, Some(b) if b == want[i].1), "keys::NAMED's ring byte differs from una_abi's");
                hit = true;
            }
            j += 1;
        }
        assert!(hit, "a named key una_abi defines is missing from keys::NAMED");
        i += 1;
    }
};

// ---- STRIAKINSERTALL (LEDGER SR9090): the band's note — the laid line on the Player's ruler row (named tail block) ----
// The Player's band is `Role::Tracks` (no preview band, so no message row). [`BAND_NOTE`] is ONE line of text the band shows
// right-aligned in its ruler row over a `view::RULER` backing, through the band's label road ([`ViewLabels`], the kernel's
// ONE text seam); no note paints nothing, so every band pin stays byte-identical. Its first caller is [`laid_note`]: after
// a laying word (timeline_core `editor::lays`) the line is timeline_core's `EditorState::laid_line`, the host face's
// message-row text (`<word>: <reel> <length> at <record in>`). Other Player notes (size, opacity, duration, snap, shuttle)
// route here through [`band_note_set`]. Cleared as the host's line is, by the next taken input: any editing key
// ([`edit_key`]), a band press ([`edit_press`]), the Player's close ([`edit_close`]). Lock order: `EDIT` then `BAND_NOTE`,
// never reversed (the paint try-locks). Wire: `[nle] note <line>`. Owed: NLE-INSERT-KERNEL-LAID-WITNESS,
// NLE-INSERT-KERNEL-LAID-STALE (a refused key clears the note but restarts nothing: the old line stays painted until the
// next present), NLE-INSERT-KERNEL-ALL (the host binds no key for the all-tracks words).

/// The band's message row: STRIAUNITEDK part 3 (SR10259) the core's `face::notes::NoteState` (STRIAFACENOTES SR1320: its ONE
/// writer `set`, ONE clear `clear`, ONE rule `clear_on`); the kernel stores `error` and `note` (no info / xform / preset
/// line: they stay `None`). Lock order: EDIT -> BAND -> BAND_NOTE.
static BAND_NOTE: crate::sync::Mutex<timeline_core::face::notes::NoteState> = crate::sync::Mutex::new(timeline_core::face::notes::NoteState { error: None, note: None, xform: None, preset: None });

/// Set the band's note through the core's ONE writer (the next present or band repaint shows it).
fn band_note_set(line: String) {
    serial_println!("[nle] note {}", line);
    band_note_store(line); // STRIAKBANDNOTES (SR9127): the silent store, shared with edit_say (file tail)
}

/// A refusal on the row's error line (the host's `notes.error = Some(..)`); the wire line as before.
fn band_error_set(line: String) {
    serial_println!("[nle] note {}", line);
    BAND_NOTE.lock().error = Some(line);
}

/// The row's guard at the walk's depth: router depth tries (busy: `None`), the pass locks.
fn band_note_at(router: bool) -> Option<crate::sync::MutexGuard<'static, timeline_core::face::notes::NoteState>> {
    if router { BAND_NOTE.try_lock() } else { Some(BAND_NOTE.lock()) }
}

/// After a successful `verb` on the Player's editor state: a laying word's laid line becomes the band's note.
fn laid_note(st: &timeline_core::editor::EditorState, verb: &str) {
    { // STRIAKBANDSAVE (SR9140): the rule is edit_note's, no laying-word guard (file tail)
        if let Some(line) = timeline_core::editor::edit_note(st, verb) { // STRIAKBANDSAVE (SR9140): the committed word's note both faces show (file tail)
            band_note_set(line);
        }
    }
}

/// [`view_band`]'s painted band `px` (layout `l`, RGBA) with the band's note right-aligned in its ruler row over a
/// `view::RULER` backing; unchanged with no note (or the note's lock held this pass). STRIAUNITEDK part 2 (SR1317): `over`
/// (the open entry line and its hint, [`entry_over`]) takes the row instead, left-aligned, as the host's message row shows
/// the entry line before any note; `stack` (the core's stack note, [`view_stack`]) shows when no note stands, after it in the
/// host's message order.
fn band_note_paint(px: Vec<u8>, l: timeline_core::view::Layout, over: Option<&str>, stack: Option<&str>) -> Vec<u8> {
    use timeline_core::view;
    if let Some(t) = over {
        let mut c = view::Canvas { w: l.w, h: l.h, order: view::Order::Rgba, px };
        let ry = l.ruler_y as i64;
        c.rect(0, ry, l.w as i64, ry + view::RULER_H as i64, view::RULER);
        view::Text::text(&mut ViewLabels(0), &mut c, t, 4.0, ry as f32 + LABEL_RISE, (4, l.w as i32));
        return c.px;
    }
    let Some(line) = BAND_NOTE.try_lock().and_then(|mut g| match g.error.take() { // STRIAUNITEDK part 3 (SR10259): the host's row order (error, then note); the served host's take (nle_face.rs:399): a refusal is painted in this frame and gone from the next (a busy try keeps it for the next paint)
        Some(err) => {
            serial_println!("[nle] error {}", err);
            Some(err)
        }
        None => g.note.clone(),
    }).or_else(|| stack.map(String::from)) else { return px }; // STRIAUNITEDK part 2 (SR1318): the stack note when no note stands
    let w = l.w as usize;
    if w == 0 || line.is_empty() {
        return px;
    }
    let pen = super::text::draw_with(line.as_bytes(), false, super::text::Face::Body, 0, 0, w, 0, &mut |_, _, _| {});
    let x = w.saturating_sub(pen + 4);
    let mut c = view::Canvas { w: l.w, h: l.h, order: view::Order::Rgba, px };
    let ry = l.ruler_y as i64;
    c.rect(x.saturating_sub(4) as i64, ry, w as i64, ry + view::RULER_H as i64, view::RULER);
    view::Text::text(&mut ViewLabels(0), &mut c, &line, x as f32, ry as f32 + LABEL_RISE, (x as i32, w as i32));
    c.px
}

/// STRIAUNITEDK part 2 (SR1317): the open entry line as the row shows it (`EntryState::line`) and, after it, the core's hint
/// (`face::entry_hint` over `face::NoVocab`); `None` while the line is closed.
fn entry_over(es: &timeline_core::face::EntryState, tl: &timeline_core::Timeline) -> Option<String> {
    let line = es.line()?;
    Some(match timeline_core::face::entry_hint(es, &timeline_core::face::NoVocab, tl) {
        Some(h) => alloc::format!("{}   {}", line, h),
        None => line,
    })
}

// ---- STRIAKSHUTTLEHOLD (LEDGER SR9105): a held J / K / L at the key repeat rate, and the 8x ceiling (named tail block) ----
// handlers.md §5 NLE5b's NLE-SHUTTLE-KHOLD and NLE-SHUTTLE-K8X. A held key posts every 40 ms (pal.rs typematic) and each
// `Some(ms)` from [`shuttle_key`] restarts the job (the seek door). [`shuttle_hold`] bounds that: a step between two rates
// above 1x is LIVE (the job already runs without sound and only [`present`]'s clock line reads the rate, so
// `SHUTTLE_RUN` changes in place with no restart), and a repeat that would restart while the last restart has shown no
// frame (`PLAY.presented == 0`, reset by [`start_at`]) is HELD and stores nothing. STRIAUNITEDK (SR10259): the ladder's
// ceiling is the core's `editor::SHUTTLE_MAX` (8x), the host's; the Player's own 4x base and its lag rule to 8x
// (`editor::shuttle_ceiling`) are gone. Wire: `[nle] shuttle shuttle+ rate=<n>x live (no restart: sound already off)`,
// `[nle] shuttle <word> held (restart in flight: no frame shown yet)`.

/// Before a shuttle key stores `next` (from `rate`) for `path`: `true` when it was handled here (a live step between two
/// rates above 1x, or held while the last restart has shown no frame); `false`: the restart goes ahead.
fn shuttle_hold(path: &str, verb: &str, rate: i64, next: i64) -> bool {
    if verb == "shuttle+" && rate > 1 && next > 1 && SHUTTLE_RUN.load(Ordering::Acquire) > 1 {
        *SHUTTLE.lock() = Some((String::from(path), next));
        SHUTTLE_RUN.store(next, Ordering::Release);
        serial_println!("[nle] shuttle {} rate={}x live (no restart: sound already off)", verb, next);
        return true;
    }
    let shown = PLAY.lock().presented;
    if shown == 0 && !finished() {
        serial_println!("[nle] shuttle {} held (restart in flight: no frame shown yet)", verb);
        return true;
    }
    false
}
// ---- STRIAKWAVEPARTIAL (LEDGER SR9102): the band's waveform grows as it scans, and the byte cap evicts (named tail block) ----
// PARTIAL: a scan publishes its table as it grows: opened as an EMPTY table in `KThumbs.peaks` (held for the want, paints
// nothing), each step's buckets appended there by `kpeaks_extend` under a short THUMBS lock (the decode never under it);
// timeline_core's `paint_peaks` paints a short table's scanned columns and leaves the rest of the body flat. The band is
// marked at most every KPEAK_PAINT_MS and at the scan's end. A finishing pass over the whole table (SR9074's
// `Peaks::finish`) runs ONCE at the scan's end; a table being published has none yet. EVICT: each want stamps the sources
// timeline_core's `view::peaks_seen` shows in the layout the band last painted, asks those first, then `peaks_want`'s
// full rule. A painted source may take the bytes of the tables not seen in this want (least-recently-seen first, removed
// so they are asked again once painted); an off-canvas source opens only within the free bytes, else it is DEFERRED (not
// cached) until painted. A table seen in this want, and the running scan, are never evicted. Byte term: [`kpeaks_bytes`].
// Owed: NLE-WAVEFORM-KERNEL-PREEMPT (an off-canvas scan in progress finishes before a newly painted source is asked),
// NLE-WAVEFORM-KERNEL-DRAGSEEN (the stamps read the job's opened timeline under the last painted layout, not a drag's).
/// STRIAKWAVEPARTIAL (SR9102): the band is marked for a growing table at most this often (ms).
const KPEAK_PAINT_MS: u64 = 100;
/// STRIAKWAVEPARTIAL (SR9102): THE one byte term of a held table (SR9074's `view::peaks_bytes` folds here).
fn kpeaks_bytes(p: &timeline_core::view::Peaks) -> u64 {
    p.buckets.len() as u64
}
/// STRIAKWAVEPARTIAL (SR9102): tables not seen in want `stamp` evicted least-recently-seen first until `need` more bytes
/// fit under KPEAK_BYTES (or none is left to evict).
fn peaks_evict(t: &mut KThumbs, k: &mut KScan, stamp: u64, need: u64) {
    loop {
        let held: u64 = t.peaks.values().flatten().map(kpeaks_bytes).sum();
        if held.saturating_add(need) <= KPEAK_BYTES {
            return;
        }
        let last = |s: &timeline_core::SourceId| k.seen.get(s).copied().unwrap_or(0);
        let old = t.peaks.iter().filter(|(s, p)| p.is_some() && last(*s) != stamp).min_by_key(|(s, _)| last(*s)).map(|(s, _)| *s);
        let Some(s) = old else { return };
        t.peaks.remove(&s); t.peaks_gen = kpeaks_gen(); // STRIAUNITEDK (SR10259): a table write
        k.evicted += 1;
    }
}
// ---- STRIAKCUTJUMPMORE (LEDGER SR9108): Home / End the Player's timeline start / end jumps (named tail block) ----
// The ONE table's Home / End rows name `home` / `end` on the ring bytes 0x91 / 0x92 (timeline_core `keys::NAMED`;
// `EditorState::verb`'s existing view words); [`edit_verb`] reads them through the ring door, and [`edit_key`] sends every `seek_word` (the jumps
// and Home / End) to [`edit_jump`]: the seek door, no save, no undo step. Wire: `[nle] edit <home|end> at=<tick> to=<tick>`,
// `[nle] edit <home|end> at=<tick> unchanged`. The keyboard presses NO byte for Home / End yet (owed
// NLE-JUMP-ENDS-KERNEL-BYTES: una-abi `KEY_HOME` 0x91 / `KEY_END` 0x92 and the xhci HID rows 0x4A / 0x4D), so no const
// assert ties them here until those exist.
// ---- STRIAKMETERRESET (LEDGER SR9101): the meters-reset byte and the crossfade's summed reading (named tail block) ----
//
// RESET: `!` in the ONE table (`timeline_core::keys` ROWS) names the host's `meters-reset` word (its KEYS bind `!` too): [`meter_reset`] drops every
// clip latch and peak hold through timeline_core's ONE rule (`view::MeterHold::clear`, the host word's own call), arms
// [`BAND_DIRTY`] so a paused band repaints, and neither seeks, saves nor pushes an undo step (a view word). XFADE: a span's
// under slot is no longer skipped: [`meter_pair`] hands each side's gained frames to the track's ONE
// `view::MeterPair`, which returns the per-sample sum of the frames both sources have written (an under at another
// rate / channel count is dropped and counted: owed NLE-METER-KERNEL-XFADE-RATE). Lock: the key takes EDIT then KMETERS
// (as the present does); `snd` SND then KMETERS. Wire: `[nle] edit meters-reset at=<tick> cleared=<latches>+<holds>`
// (serial only; the band note is SR9090's `band_note_set`, not on this cut: fold note).

/// Track `track`'s pairing over one side's gained frames `f` (see `view::MeterPair::take`): the frames its meter takes now.
#[cfg_attr(not(any(feature = "uvc", feature = "hda-tone")), allow(dead_code))]
#[allow(clippy::too_many_arguments)]
fn meter_pair(k: &mut KMeters, track: usize, under: bool, paired: bool, id: u32, rate: u32, ch: u8, f: Vec<f32>) -> Vec<f32> {
    let i = match k.pairs.binary_search_by_key(&track, |(t, _)| *t) {
        Ok(i) => i,
        Err(i) => {
            k.pairs.insert(i, (track, timeline_core::view::MeterPair::default()));
            i
        }
    };
    k.pairs[i].1.take(under, paired, id, rate, ch, f)
}

/// The `meters-reset` key at tick `at`: every clip latch and peak hold gone, the band repainted; `None` (no seek).
fn meter_reset(at: i64) -> Option<u64> {
    let (latches, holds) = match KMETERS.lock().as_mut() {
        Some(k) => {
            let n = (k.hold.clipped().len(), k.hold.held.len());
            k.hold.clear();
            n
        }
        None => (0, 0),
    };
    BAND_DIRTY.store(true, Ordering::Release);
    serial_println!("[nle] edit meters-reset at={} cleared={}+{}", at, latches, holds);
    None
}
// ---- STRIAKGAINENV (LEDGER SR9111): the Player's press takes timeline_core's ONE press order (named tail block) ----
// handlers.md §5 NLE5b's NLE-GAIN-ENV-DRAG-KERNEL. ONEKEYSKERNEL (SR10254): the press order is timeline_core `face::press`
// ([`edit_press`] calls it): the transition / crossfade edge, the widget pick, the envelope and opacity points, `begin_grab`,
// `begin_with`; the release is `face::release` (`Drag::finish`: `set_transition_dur` / `set_selected_gain_env`, the save).
// Wire: `[nle] press transition track=<n> idx=<n> selected` | `refused (<why>)`; `[nle] drag press <kind>`, `[nle] drag <kind> from= to=`.
// ---- STRIAKREVERSE (LEDGER SR9095): a reversed clip on the Player — the back cache in edl_frame, the reversed sound in snd (named tail block) ----
// NLE-REVERSE-KERNEL. A reversed 1x clip's source ticks DESCEND (THE `Clip::src_at`; the schedule seeks only at its first
// step), and `edl_frame`'s continuing run returns the NEXT decoded picture, so it would play forward. `edl_back`, folded
// first in `edl_frame`, keeps each run's last served tick (`EdlRun.last_t`) and steps by timeline_core's ONE back-cache rule
// (`schedule::back_step`, the host's `vid_back` too): a forward run never fills `EdlRun.back` and takes the old road; a run
// behind its last tick is served the newest cached picture at or before the target (`back_pick`), else REFILLED: the same
// run re-seated at the keyframe at or before the target (`samples_from`, its `preroll` marks cleared so every picture comes
// out), THE `edl_frame` called once per picture up to the target (its nested `edl_back` sees an empty cache: the continue
// road), the last `BACK_CACHE` kept as 0RGB (`back_keep`; a refill's pictures count as `runup`, not as `stand_in_frames`),
// one `seeks` per refill: one GOP decode per `BACK_CACHE` backward steps. Each entry takes the pts of THE read that produced
// it, up to the last eligible read (`schedule::back_span`, STRIAKREVERSEWITNESS SR9133). The cache's heap is asked first
// (`heap_room`: free >= twice `w x h x 4 x BACK_CACHE`); a refusal ends the job by name, `why=reverse-heap`. A forward EDL is
// byte-identical (empty cache: `Forward`). Sound: `snd`'s section tail (`seat_rev` / `rev_take`).

/// STRIAKREVERSE: one cached picture of a backward run: its source time (ns from the reel's origin), its 0RGB, its ordinal.
struct BackPic {
    ns: i64,
    w: usize,
    h: usize,
    rgb: Vec<u32>,
    ord: Option<u32>,
}

/// STRIAKREVERSE: the picture at `src_t` when `slot`'s run of `id` (no `seek`) steps backwards; `None`: `edl_frame`'s road.
#[allow(clippy::too_many_arguments, clippy::type_complexity)]
fn edl_back(
    reels: &Reels,
    tb: timeline_core::Timebase,
    slot: &mut Option<EdlRun>,
    id: timeline_core::SourceId,
    src_t: i64,
    seek: bool,
    rep: &mut EdlReport,
) -> Result<Option<(usize, usize, Px, Option<u32>)>, (&'static str, Option<String>)> {
    use timeline_core::schedule::{back_keep, back_span, back_step, BackStep, BACK_CACHE};
    let (target, tol) = (tb.to_ns(src_t), tb.to_ns(1) / 2);
    let Some(x) = slot.as_mut().filter(|x| x.src == id && !seek) else { return Ok(None) };
    match back_step(target, tb.to_ns(x.last_t), tol, x.back.front().map(|b| b.ns)) {
        BackStep::Forward => {
            x.last_t = src_t;
            return Ok(None);
        }
        BackStep::Drop => {
            *slot = None;
            return Ok(None);
        }
        BackStep::Hold | BackStep::Cached => {
            if let Some(p) = back_serve(x, target, tol, src_t, rep) {
                return Ok(Some(p));
            }
        }
        BackStep::Refill => {}
    }
    let r = reels.get(id).ok_or_else(|| ("reel-missing", Some(alloc::format!("no reel for source {}", id.0))))?;
    let (ti, vt, o) = r.v.as_ref().ok_or_else(|| ("no-video", Some(alloc::format!("reel {} has no video stream", id.0))))?;
    heap_room(vt.width as usize * vt.height as usize * 4 * BACK_CACHE).map_err(|why| ("reverse-heap", Some(why)))?;
    let reads: Vec<demux_core::SampleRead> = r.d.samples_from(*ti, o + target).collect();
    let span: Vec<(bool, i64)> = reads.iter().map(|rd| (rd.skip, vt.timebase.to_ns(rd.sample.pts) - o)).collect(); // STRIAKREVERSEWITNESS (SR9133)
    let Some((first, last)) = back_span(&span, target, tol) else {
        return Err(("reel-short", Some(alloc::format!("reel {} has no picture at or before source tick {}", id.0, src_t))));
    };
    let pic = Pic::open(vt, target);
    rep.swaps += pic.on_stand_in() as u64;
    x.reads = reads.into_iter().map(|rd| demux_core::SampleRead { preroll: false, ..rd }).collect();
    x.pos = 0;
    x.pic = pic;
    x.back.clear();
    x.last_t = src_t;
    rep.seeks += 1;
    let mut back = VecDeque::new();
    let mut k: u64 = 0;
    while slot.as_ref().is_some_and(|x| x.pos <= last) {
        let (w, h, px, ord) = edl_frame(reels, tb, slot, id, src_t, false, rep, false)?;
        k += 1;
        let Some(x) = slot.as_ref() else { break };
        rep.stand_in_frames = rep.stand_in_frames.saturating_sub(x.pic.on_stand_in() as u64); // a refill's picture is not shown
        let p = x.pos - 1; // STRIAKREVERSEWITNESS (SR9133): THE read whose packet produced this picture (edl_frame steps `pos` before its decode)
        let ns = span[p].1;
        if p >= first && ns <= target + tol {
            back_keep(&mut back, BackPic { ns, w, h, rgb: px.rgb().to_vec(), ord });
        }
    }
    rep.runup += k.saturating_sub(1);
    let Some(x) = slot.as_mut() else { return Err(("superseded", None)) };
    x.back = back;
    back_serve(x, target, tol, src_t, rep).map(Some).ok_or_else(|| ("reel-short", Some(alloc::format!("reel {} ran out at source tick {}", id.0, src_t))))
}

/// STRIAKREVERSE: the newest cached picture of `x` at or before `target + tol` (timeline_core's `back_pick`), its tick kept
/// as the run's last; counted as a stand-in frame when the run is on its stand-in (the forward road's rule).
fn back_serve(x: &mut EdlRun, target: i64, tol: i64, src_t: i64, rep: &mut EdlReport) -> Option<(usize, usize, Px, Option<u32>)> {
    let b = timeline_core::schedule::back_pick(&x.back, target, tol, |b| b.ns)?;
    let p = (b.w, b.h, Px::from(b.rgb.clone()), b.ord);
    x.last_t = src_t;
    rep.stand_in_frames += x.pic.on_stand_in() as u64;
    Some(p)
}

/// STRIAKREVERSE: room on the heap for `need` more bytes: granted while the free heap holds twice that (`slot_room`'s rule).
fn heap_room(need: usize) -> Result<(), String> {
    let (lo, hi) = crate::allocator::heap_bounds();
    let free = hi.saturating_sub(lo).saturating_sub(crate::allocator::heap_used());
    if free < 2 * need {
        return Err(alloc::format!("heap free_kb={} need_kb={}", free / 1024, need / 1024));
    }
    Ok(())
}

// ---- STRIAHANDLEFIT (LEDGER SR9117): the mix's outgoing / lower layer fitted, not refused (named tail block) ----
// handlers.md §5 NLE5b's NLE-OPACITY-KERNEL-FIT. [`edl_mix`]'s ONE arm serves a transition's outgoing and SR868's opacity
// layer (the track below): a frame of another positive size than the incoming's is fitted to the incoming's size by the
// outgoing reel's policy (`Timeline::reel_fit(.., false)`, the rule lifted from stria nle.rs; never Adopt in a mix)
// through the Player's ONE size door [`fit_rgba`] (Letterbox: [`blit_fit`]; Fill / Stretch: `Canvas::blit_policy`),
// instead of refusing the second slot. The second slot's heap ask ([`slot_room_out`]) is the larger of the mix size and
// the outgoing reel's own size (NLE-FIT-KERNEL-HEAP). Wire: `[vplay] mix fit reel=<id> <ow>x<oh>-><w>x<h> fit=<name>` for
// the first four fitted frames of a job; `[nle] mix fitted=<n>` after `[nle] job exit` only when nonzero, so a same-size
// EDL's serial is byte-identical.

/// STRIAHANDLEFIT: the outgoing `px` (`ow x oh`, 0RGB) as straight RGBA fitted into `w x h` by `fit`; counted, and named
/// for the first four. [`fit_rgba`] cannot refuse here (every side > 0, the length checked by the caller's guard); if it
/// ever did, the outgoing mixes as opaque black.
#[allow(clippy::too_many_arguments)]
fn mix_fit(rep: &mut EdlReport, o: timeline_core::SourceId, px: &Px, ow: usize, oh: usize, w: usize, h: usize, fit: timeline_core::SizePolicy) -> Vec<u8> {
    rep.mix_fitted += 1;
    if rep.mix_fitted <= 4 {
        serial_println!("[vplay] mix fit reel={} {}x{}->{}x{} fit={}", o.0, ow, oh, w, h, fit.name());
    }
    fit_rgba(unpack(px.rgb()), ow, oh, w, h, fit).unwrap_or_else(|| [0u8, 0, 0, 255].repeat(w * h))
}

/// STRIAHANDLEFIT: the job's fitted mix frames; nothing when every mix was one size.
fn fit_exit(rep: &EdlReport) {
    if rep.mix_fitted == 0 {
        return;
    }
    serial_println!("[nle] mix fitted={}", rep.mix_fitted);
}

/// STRIAHANDLEFIT (NLE-FIT-KERNEL-HEAP): [`slot_room`] for the outgoing reel `o`'s second slot, asked with the reel's own
/// track size when it is larger than the mix's `w x h` (a larger outgoing is sized by itself), else with `w x h`.
fn slot_room_out(reels: &Reels, o: timeline_core::SourceId, w: usize, h: usize) -> Result<(), String> {
    let own = reels.get(o).and_then(|r| r.v.as_ref()).map(|v| (v.1.width as usize, v.1.height as usize)).unwrap_or((w, h));
    let (sw, sh) = if own.0 * own.1 > w * h { own } else { (w, h) };
    slot_room(sw, sh)
}

// ---- STRIAKBANDNOTES (LEDGER SR9127): the Player's edit lines on the band's note (named tail block) ----
// Every Player edit line that went to serial only now also shows on the band's note (SR9090's `BAND_NOTE`, painted by
// `band_note_paint`): `edit_key`'s unchanged and refused lines (the EditError text) and the size note, and
// `edit_drag_end`'s marquee, unchanged, refused and result lines, each through ONE fn [`edit_say`]. The note's text is the
// serial line minus `[nle] `; the serial line is byte-identical and printed once (no `[nle] note` echo: the store is
// [`band_note_store`], split from `band_note_set`, which keeps its echo for the laid line). `edit_say` marks `BAND_DIRTY`, so
// a paused Player's pass repaints the band (`band_repaint`) and a refused key's note shows without a present. The note
// clears as SR9090 built it (the next editing key, a band press, the close). Left serial-only: `edit_key`'s save line (it
// would replace the laid line), the scrub line, `edit_zoom`'s lines, the press line. Lock order: `EDIT` then `BAND_NOTE`
// (every caller holds at most `EDIT`). Wire: the former `[nle] edit ...` / `[nle] drag ...` lines, unchanged. Owed:
// NLE-KERNEL-BAND-NOTES-WITNESS (a QEMU keys run reading the ruler pixels after a refused key, `f` and a drag),
// NLE-KERNEL-BAND-NOTES-SAVE (a non-laying key's save line on the band), NLE-KERNEL-BAND-NOTES-HOSTTEXT (the host message
// row's `<word>: <EditError>` text, once lifted into timeline_core as one fn both faces call).

/// Store the band's note without a serial line (the one store: [`band_note_set`] and [`edit_say`] both call it).
fn band_note_store(line: String) {
    BAND_NOTE.lock().set(Some(line));
}

// ---- STRIAKSEQRATE (LEDGER SR9125): the Player's sequence rate (named tail block) ----
// A sequence reel plays at its source's rate (`timeline_core::seq::source_rate`, the EDL's `* UNA SEQRATE`, folded on the
// timeline's tick by `seq::rate_tick` in `seq_open`), else one file a tick. Its length in ticks (`Reels::duration`, the
// `seq-length` check) and its tick-to-file pick (`SeqReel::file_at`) are timeline_core's `seq::ticks` / `seq::file_at`, the
// rules Stria's `Seq` calls. The Player has no open rate (Stria's `Sources::seq_rate_in` keeps a pattern's `@R` while the
// model still says what the document said): it reads the model's rate alone. Built once per job, owned by `Reels`: no lock.
// Wire: `[nle] reel <R> path=<dir>/<R>/ codec=seq frames=<n> <w>x<h> @<n>[/<d>]` when rated; refusal `seq-rate`.

impl SeqReel {
    /// The reel's length in ticks: its file count `first..=last` at its own rate.
    fn ticks(&self) -> i64 {
        timeline_core::seq::ticks(self.last - self.first + 1, self.rate)
    }
}

/// ` @n` for a whole rate, ` @n/d` for a fractional one, empty at one file a tick (so an unrated reel's lines stay as they were).
fn seq_rate_note(q: &SeqReel) -> String {
    match q.rate {
        Some((n, _, _, 1)) => alloc::format!(" @{}", n),
        Some((n, _, _, d)) => alloc::format!(" @{}/{}", n, d),
        None => String::new(),
    }
}

// ---- STRIAKBANDSAVE (LEDGER SR9140): the committed key's note is timeline_core's edit_note (named tail block) ----
// [`laid_note`] calls timeline_core `editor::edit_note(st, verb)`, the ONE fn the host face's message row calls too: a laying
// word's laid line, `target: <V2|off>` for `target`, nothing for any other word. The former `lays` guard went (the rule is
// edit_note's), so every committed key's band note reads what the host row reads for the same word; a key the host does not
// note (split, delete, undo, redo, the trims, the marks) leaves the band clear. The save line (`[nle] edit <verb> at= clips=
// undo= saved=`) stays serial only, its byte count kept there. Wire: unchanged. Owed: NLE-KERNEL-BAND-NOTES-REFUSALTEXT (the
// refusal note as the host's `<word>: <EditError>`), NLE-KERNEL-TARGET-KEY (a Player byte for `target`).

// ---- STRIAKOPACITYDRAG (LEDGER SR9139): the Player's press begins the opacity point drag (named tail block) ----
// handlers.md §5 NLE5b's NLE-OPACITY-KEYS-DRAG-KERNEL. ONEKEYSKERNEL (SR10254): the opacity point's place in the press order is
// timeline_core `face::press`'s (after the transition edge, the pick and the envelope; skipped with Shift held); the motion,
// the band's `Drag::shown` preview, the release (`Drag::finish` -> `set_selected_opacity_keys`, ONE undo step) and
// [`edit_save`] (`* UNA ALPHAKEYS`) as before. Wire: `[nle] drag press opacity-key at=<tick> track=<n> clip=<n>`.
// ---- STRIAKPANPOINT (LEDGER SR9134): a keyed pan ramped across each run on the Player's sound road (named tail block) ----
// NLE-PAN-AUTO-KERNEL: `snd::setup` takes BOTH edges of the playing layer's pan (timeline_core `schedule::pan_edges_q16`,
// Stria's `mix_into` calls the same) and `snd::make` ramps each channel's factor from the run's first frame to its end edge
// by audio_core's ONE curve (`ramp::at`) on the gain ramp's own offset (`Slot.off`) and count (`Slot.cnt`), exactly as the
// host's `pan_frame`. Equal edges (every unkeyed clip) take SR9015's `snd_pan`: those bytes are unchanged.

/// Slot samples (`ch` interleaved, i32 full scale) from frame `off` of a run of `n` frames x the per-channel pan factor
/// ramped from `w[0]` (the run's first frame) to `w[1]` (its end edge), Q16, clamped.
#[cfg(any(feature = "uvc", feature = "hda-tone"))]
fn snd_pan_ramp(buf: &mut [i32], w: [[i64; 2]; 2], off: u64, n: u64, ch: usize) {
    if w[0] == w[1] {
        return snd_pan(buf, w[0], ch);
    }
    let ch = ch.max(1);
    for (j, v) in buf.iter_mut().enumerate() {
        let c = (j % ch).min(1);
        let f = audio_core::ramp::at(w[0][c], w[1][c], off as i64 + (j / ch) as i64, n as i64);
        *v = ((*v as i64 * f) >> 16).clamp(i32::MIN as i64, i32::MAX as i64) as i32;
    }
}
// ---- STRIAKOPACITYNOTE (LEDGER SR9157): a finished opacity point drag says its note on serial (named tail block) ----
// handlers.md §5 NLE5b's NLE-OPACITY-KEYS-DRAG-KERNEL-NOTE. [`edit_drag_end`] reads timeline_core's `view::Drag::opacity_key_note`
// (the ONE fn the host face's `release` calls too) from the editor state BEFORE `Drag::finish`, and after an Ok finish (the
// changed commit, and the same-keys click on a point, as the host shows it) prints it beside the drag line. A refusal says
// nothing. Wire: `[nle] note opacity key: <pct> % at <tick>`. At the fold with STRIAKBANDNOTES / SR9090 the body becomes ONE
// call `band_note_set(n)` (the same serial text, the note painted on the band): owed NLE-OPACITY-KEYS-DRAG-KERNEL-NOTE-BAND.

// ---- STRIAKBANDREFUSAL (LEDGER SR9156): a refused key's band note is timeline_core's refusal_note (named tail block) ----
// [`edit_key`]'s refused arm calls [`edit_refused`]: the serial line keeps its shape (`[nle] edit <verb> at=<tick> refused
// (<why>)`, byte for byte), and the band's note is timeline_core `editor::refusal_note(verb, &why)`, the host face's message
// row text for the same word (`<word>: <EditError>`; every Player key names the host's own word). It is SR9127's `edit_say`
// split in two (the serial text and the note differ here), through the same `band_note_store` and `BAND_DIRTY`. Lock order:
// `EDIT` then `BAND_NOTE`, as before. Answers SR9140's owed NLE-KERNEL-BAND-NOTES-REFUSALTEXT. Owed:
// NLE-KERNEL-BAND-NOTES-DRAGREFUSAL (a refused band drag's note as the host's `drag: <why>`), NLE-KERNEL-BAND-NOTES-UNCHANGED
// (the host shows nothing for a word that changes nothing; the band still shows `edit <verb> at=<tick> unchanged`).

/// A refused editing key: the serial refused line as before, the band's note the host's refusal text, the band marked for
/// the pass's repaint (a paused Player shows it).
fn edit_refused(verb: &str, at: i64, why: timeline_core::EditError) {
    serial_println!("[nle] edit {} at={} refused ({})", verb, at, why);
    BAND_NOTE.lock().error = Some(timeline_core::editor::refusal_note(verb, &why)); // STRIAUNITEDK part 3: a refusal is the row's error line (the host's)
    BAND_DIRTY.store(true, Ordering::Release);
}
// ---- STRIAKSTACKPAINT (LEDGER SR9143): the view band badges the playhead's lower stack layers (named tail block) ----
// NLE-STACK-PAINT-KERNEL. [`view_band`] passes the painted track view through [`view_stack`]: timeline_core's ONE
// one-tick step (`schedule::video_step`) of the shown state at its playhead, over `schedule::AnyFrame` (the band holds
// no demuxer; layers, `vmix` and `stack` never read the index), handed to the host's ONE badge painter
// (`view::paint_stack`) before the drag guide, as the host face paints. View-only: the picture and the sound are
// untouched. Wire, edge-triggered (only when the badge count changes): `[nle] stack at=<tick> layers=<n> badges=<k>`.

/// STRIAKSTACKPAINT: the last badge count said (`u32::MAX` before the first paint).
static STACK_SAID: AtomicU32 = AtomicU32::new(u32::MAX);

/// STRIAKSTACKPAINT: `px` with the badges of `st`'s playhead step (`px` itself with two layers or fewer).
/// STRIAUNITEDK part 2 (SR1318): `note` gets the core's stack note of the same step (`face::stack_note`: `stack: <n> layers`
/// above two layers), which [`band_note_paint`] shows when no entry line and no note stand (the host's message order).
fn view_stack(px: Vec<u8>, l: timeline_core::view::Layout, st: &timeline_core::editor::EditorState, note: &mut Option<String>) -> Vec<u8> {
    let step = timeline_core::schedule::video_step(&st.timeline, st.playhead, &timeline_core::schedule::AnyFrame).filter(|_| job_schedules()); // STRIAKSTACKJOB (SR9207): a job whose Reels refused the schedule paints no badges (file tail)
    *note = stack_note_of(st.playhead, step.as_ref());
    let k = step.as_ref().map_or(0, |s| timeline_core::view::stack_badges(&st.timeline, s).len()) as u32;
    if STACK_SAID.swap(k, Ordering::Relaxed) != k {
        serial_println!("[nle] stack at={} layers={} badges={}", st.playhead, step.as_ref().map_or(0, |s| s.layers()), k);
    }
    timeline_core::view::paint_stack(px, l, timeline_core::view::Order::Rgba, &st.timeline, step.as_ref())
}
/// STRIAUNITEDK part 2 (SR1318): the core's stack note (`face::stack_note`) of the one-tick step `step` at `ph` (the band's
/// step: `schedule::video_step` over `AnyFrame`, which refuses nothing).
fn stack_note_of(ph: i64, step: Option<&timeline_core::schedule::Step>) -> Option<String> {
    timeline_core::face::stack_note(ph, || Ok(step.copied()))
}
// ---- STRIAKSEQRATEFACE (LEDGER SR9151): the Player's rate key (named tail block) ----
// `@` in the ONE table (`timeline_core::keys` ROWS) names the host face's `seqrate` word: the shown clip's sequence reel steps to the next rate of
// timeline_core's ladder (`seq::rerate`, the rule Stria's `Sources::seq_rerate` calls) above the model's rate (the Player has
// no open rate), its length at that rate from the file count its open recorded, committed through the SAME
// `EditorState::set_seq_rate` (one undo step), saved by [`edit_key`]'s ONE writer (`* UNA SEQRATE`); the seek door's
// restarted job opens the reel at the new rate. `SEQ_FILES` is written by `seq_open` (no other lock held) and read under
// `EDIT` (order EDIT -> SEQ_FILES), each for one lookup, no I/O under it. Wire: `[nle] edit seqrate <reel> -> @<n>[/<d>]
// ticks=<n> at=<tick>` before the save line; refused `[nle] edit seqrate at=<tick> refused (<reel>: <why>)`.
// NLE-SEQ-KERNEL-RATEARGS (owed): an explicit `seqrate <rate>` (the kernel face has no line editor).

/// Each opened sequence reel's file count (`last - first + 1`), keyed by its directory.
static SEQ_FILES: crate::sync::Mutex<Vec<(String, u64)>> = crate::sync::Mutex::new(Vec::new());

/// Record the reel in `dir` holding `files` file numbers (replacing an earlier count).
fn seq_files_note(dir: &str, files: u64) {
    let mut g = SEQ_FILES.lock();
    match g.iter_mut().find(|e| e.0 == dir) {
        Some(e) => e.1 = files,
        None => g.push((String::from(dir), files)),
    }
}

/// [`edit_key`]'s word on the editor state: `seqrate` on the selected clip's sequence reel of the EDL at `path`, every other
/// word `EditorState::verb`. `None`: refused with its own line printed (no sequence reel, a rate too fine), or no such word.
fn edit_word(st: &mut timeline_core::editor::EditorState, verb: &str, path: &str) -> Option<Result<(), timeline_core::EditError>> {
    if verb != "seqrate" {
        return edit_verb_or_jump(st, verb); // fold3-vplay: every other word through the jump-aware dispatch edit_key already used
    }
    let Some(c) = st.selected() else { return Some(Err(timeline_core::EditError::NoClip)) };
    let Some(s) = st.timeline.source(c.src) else { return Some(Err(timeline_core::EditError::NoSource)) };
    let (reel, now, at, tb) = (s.reel.clone(), timeline_core::seq::source_rate(s), st.playhead, st.timeline.tb);
    let dir = alloc::format!("{}/{}", path.rfind('/').map(|i| &path[..i]).unwrap_or(""), reel);
    let files = SEQ_FILES.lock().iter().find(|e| e.0 == dir).map(|e| e.1);
    let Some(files) = files else {
        serial_println!("[nle] edit seqrate at={} refused ({}: not an image sequence)", at, reel);
        return None;
    };
    match timeline_core::seq::rerate(now, None, files, tb) {
        Ok(Some((rate, dur))) => {
            let r = st.set_seq_rate(c.src, rate, dur);
            if r.is_ok() {
                let d = if rate.1 == 1 { String::new() } else { alloc::format!("/{}", rate.1) };
                serial_println!("[nle] edit seqrate {} -> @{}{} ticks={} at={}", reel, rate.0, d, dur, at);
            }
            Some(r)
        }
        Ok(None) => Some(Ok(())),
        Err(()) => {
            serial_println!("[nle] edit seqrate at={} refused ({}: rate too fine for the timeline's tick)", at, reel);
            None
        }
    }
}
// ---- STRIAKBANDDRAGREFUSAL (LEDGER SR9171): a refused drag's band note and a clear band for an unchanged edit (named tail block) ----
// [`edit_drag_end`]'s refused arm calls [`drag_refused`]: the serial line keeps its shape (`[nle] drag <kind> from=<tick>
// to=<tick> refused (<why>)`, byte for byte) and the band's note is timeline_core `editor::drag_refusal_note(&why)`, the
// host face's release text (`drag: <EditError>`). [`edit_key`]'s unchanged arm and [`edit_drag_end`]'s two unchanged arms
// call [`edit_unchanged`]: the serial line keeps its shape and the band is left clear, as the host row is for a word or drag
// that changes nothing (the note was cleared by the input; `BAND_DIRTY` repaints a paused band clear). Same
// `band_note_store` / `band_note_clear` / `BAND_DIRTY`; lock order `EDIT` then `BAND_NOTE`, as before. Answers SR9156's owed
// NLE-KERNEL-BAND-NOTES-DRAGREFUSAL and NLE-KERNEL-BAND-NOTES-UNCHANGED. Owed: NLE-KERNEL-BAND-NOTES-DRAGRESULT (a committed
// drag's and a marquee's band line where the host row shows nothing; sibling SR9170 answers it at the fold).


/// A key or drag that changed nothing: the serial line `[nle] <line>` as before, the band's note clear (the host row shows
/// nothing), the band marked for the pass's repaint.
fn edit_unchanged(line: String) {
    serial_println!("[nle] {}", line); // STRIAUNITEDK part 3: the note is the core's `clear_on`'s (the rest road), not cleared here
    BAND_DIRTY.store(true, Ordering::Release);
}

// ---- STRIAKSEQHOLD (LEDGER SR9176): the Player's hole pick (named tail block) ----
// A sequence reel's missing file number under hold shows the nearest present file at or below it, else the nearest above
// it, else the number itself (its read then refuses it by name, `seq-frame-missing`): timeline_core's `seq::hold_pick`, ONE
// pure rule, probed here by `seq_stamp`'s one stat per number (no lock held; at most `last - first + 1` stats a held
// frame). The kept set, read and decode serve the picked file as any file. `SeqReel::hold` is `false` at `seq_open` until
// the model's `Source::seq_holes` (STRIASEQHOLES SR9137) folds (NLE-SEQ-KERNEL-HOLDFIELD), so today every number is shown
// as itself and no line changes. Wire: `[nle] seq hold reel <id> frame <n> -> <m>` when a hold moves the pick.

/// File number `n` of reel `q` as the Player tries it after `tries` failures: `n` under refuse, else timeline_core's hold pick
/// over present files not in the reel's bad set (`seq::hold_next`, STRIAKSEQHOLDDECODE SR9188); `None`: give up.
fn seq_hold_pick(q: &SeqReel, n: u64, tries: usize) -> Option<u64> {
    let m = timeline_core::seq::hold_next(n, q.first, q.last, q.hold, tries, |m| seq_stamp(&q.who, &q.path(m)).0, |m| q.bad.lock().contains(&m))?;
    if m != n {
        serial_println!("[nle] seq hold reel {} frame {} -> {}", q.id.0, n, m);
    }
    Some(m)
}

// ---- STRIAKPOINTNAV (LEDGER SR9165): point prev / next on the Player (named tail block) ----
// `K` / `L` in the ONE table (`timeline_core::keys` ROWS) name timeline_core's `point prev` / `point next` (`EditorState::verb`'s ONE dispatch, SR9131's
// `point_nav`, the host face's K / L and Alt+comma / Alt+period) on the clip the Player shows at the playhead. View-only: the
// timeline is untouched, nothing is saved, no undo step; the job is sent to the new playhead through the seek door.
// `[nle] edit <point prev|point next> at=<tick> seek=<tick>`, or `... refused (<why>)` / `... unchanged`.

/// A point word on the Player's editor state: `Some(ms)` the new playhead for the seek door, `None` refused or unchanged.
/// STRIAUNITEDK (SR10259): the ms is [`seek_ms`], which [`tick_of`] reads back exactly (the round-up that stood here made
/// the job skip the point's own frame).
fn edit_seekpt(st: &mut timeline_core::editor::EditorState, verb: &str, at: i64) -> Option<u64> {
    match st.verb(verb) {
        Some(Ok(())) if st.playhead != at => {
            serial_println!("[nle] edit {} at={} seek={}", verb, at, st.playhead);
            Some(seek_ms(st.timeline.tb, st.playhead))
        }
        Some(Err(why)) => {
            serial_println!("[nle] edit {} at={} refused ({})", verb, at, why);
            None
        }
        _ => {
            serial_println!("[nle] edit {} at={} unchanged", verb, at);
            None
        }
    }
}
// ---- STRIAKTARGET (LEDGER SR9182): the Player's target key (named tail block) ----
// `~` in the ONE table (`timeline_core::keys` ROWS) (was `A`, the host's byte until seat ruling SR10223 gave the host's `A` back to ripple-all and target
// to Alt+Shift+A, which a byte cannot spell; keeper fold SR10233) names timeline_core's bare `target` word: `EditorState::verb` -> `target_verb` steps the insert target off -> V1 -> ... -> the last track -> off, session
// state on the Player's editor state (kept across job restarts by `edit_seed`), so SR9062's `w` / `d` / `W` / `D` lay on it
// through the editor's `aim`. [`edit_key`] hands it to [`edit_target_key`] before the reselect: the band's note is timeline_core
// `editor::edit_note` (`target: <V1|A1|off>`, the host row's text) through `band_note_set`, `BAND_DIRTY` repaints a paused
// band; the document is unchanged, so nothing is saved and the job is not restarted. Lock order `EDIT` then `BAND_NOTE`.
// Wire: `[nle] note target: <label|off>`; a refusal `[nle] edit target at=<tick> refused (<why>)`. Owed:
// NLE-KERNEL-TARGET-WITNESS, NLE-INSERT-TARGET-PAINT, NLE-KERNEL-TARGET-NAMED.

/// The Player's `~` key (keeper fold SR10233; was `A`): the bare `target` step on the editor state at `path`, its note on the band. `None` always (no save,
/// no restart: the seek door is not taken).
fn edit_target_key(path: &str) -> Option<u64> { // fold3-vplay: named apart from STRIAKTRACKGAIN's edit_target (two fns of one name in one module)
    let mut g = EDIT.lock();
    let e = g.as_mut().filter(|e| e.path == path)?;
    let st = &mut e.st;
    match st.verb("target") {
        Some(Ok(())) => {
            if let Some(line) = timeline_core::editor::edit_note(st, "target") {
                band_note_set(line);
            }
            BAND_DIRTY.store(true, Ordering::Release);
        }
        Some(Err(why)) => edit_refused("target", st.playhead, why),
        None => {}
    }
    None
}

/// The outgoing of transition step `s` (its mix `m`) is a clip slower than 1x: timeline_core's `schedule::handle_owner` on the
/// step's track at its tick (none for a transition from black).
fn edl_out_slow(tl: &timeline_core::Timeline, s: &timeline_core::schedule::Step, m: timeline_core::schedule::VideoMix) -> bool {
    s.track.zip(m.src).and_then(|(ti, o)| timeline_core::schedule::handle_owner(tl, ti, s.out_t, o)).is_some_and(|c| c.rate_q16 < 0x1_0000)
}

// ---- STRIAKSEQHOLDDECODE (LEDGER SR9188): the Player's walk-on past a bad file (named tail block) ----
// Under hold a present file that will not read or decode is a hole too: [`seq_hold_frame`] tries the picked file through
// [`seq_file_frame`] (the ONE stat, kept set, read and decode of a file number, moved here from `seq_frame`), records a
// failed file once in the reel's `bad` set ([`seq_hold_bad`]) and asks timeline_core's `seq::hold_next` again, bounded by
// `seq::HOLD_TRIES`; then the last failure by name. Refuse is one try, refused by name as before. `bad` lives with the
// job's `Reels` (a seek or edit rebuilds it, so a fixed file is tried again), at most [`SEQ_BAD`] numbers, oldest dropped,
// locked for one lookup or one insert, never across a stat, read or decode. `SeqReel::hold` is `false` until the model's
// `seq_holes` folds (NLE-SEQ-KERNEL-HOLDFIELD), so today no picture or line changes.
// Wire: `[nle] seq hold reel <id> frame <n> bad (<code>: <why>)` once per file, then the hold's `-> <m>` line.
/// At most this many unreadable file numbers recorded per sequence reel.
const SEQ_BAD: usize = 16;
/// The picture reel `q` (source `id`) shows for file number `n0` under its hole policy: refuse one try, refused by name;
/// hold walks on past a bad file until a picture, nothing usable, or the bound; then the last failure by name.
fn seq_hold_frame(q: &SeqReel, id: timeline_core::SourceId, n0: u64) -> Result<(usize, usize, Px, Option<u32>), (&'static str, Option<String>)> {
    let mut tries = 0;
    let mut last = None;
    while let Some(n) = seq_hold_pick(q, n0, tries) {
        let r = seq_file_frame(q, id, n);
        let walk = matches!(&r, Err((code, why)) if *code != "seq-frame-missing" && seq_hold_bad(q, n, code, why.as_deref().unwrap_or("")));
        if !walk {
            return r;
        }
        last = Some(r);
        tries += 1;
    }
    last.unwrap_or_else(|| Err(("seq-frame-missing", Some(alloc::format!("reel {} frame {} missing ({})", id.0, n0, q.path(n0))))))
}
/// File number `n` of reel `q` (source `id`) as `edl_frame` returns it: a kept frame of an unchanged file without a read,
/// else the file read and decoded upright and kept; a file gone `seq-frame-missing`, else `read-refused` / `decode-refused`.
fn seq_file_frame(q: &SeqReel, id: timeline_core::SourceId, n: u64) -> Result<(usize, usize, Px, Option<u32>), (&'static str, Option<String>)> {
    let p = q.path(n);
    let (here, stamp) = seq_stamp(&q.who, &p);
    if let Some(f) = seq_kept_get(&q.dir, n, stamp) {
        return Ok(f);
    }
    if !here {
        return Err(("seq-frame-missing", Some(alloc::format!("reel {} frame {} missing ({})", id.0, n, p))));
    }
    let bytes = read_all_as(&q.who, &p).map_err(|e| ("read-refused", Some(alloc::format!("{}: {}", p, e))))?;
    let img = timeline_core::seq::decode(&bytes).map_err(|e| ("decode-refused", Some(alloc::format!("reel {} frame {} ({}): {:?}", id.0, n, p, e))))?;
    Ok(seq_kept_put(&q.dir, n, stamp, img.width, img.height, pack(&img.rgba)))
}
/// Record reel `q`'s file number `n` as unreadable after failure `code` (`why`): `false` under refuse or when it already
/// was (no progress: the caller refuses by name), else `true`, the file named once on serial.
fn seq_hold_bad(q: &SeqReel, n: u64, code: &str, why: &str) -> bool {
    if !q.hold {
        return false;
    }
    {
        let mut g = q.bad.lock();
        if g.contains(&n) {
            return false;
        }
        if g.len() >= SEQ_BAD {
            g.remove(0);
        }
        g.push(n);
    }
    serial_println!("[nle] seq hold reel {} frame {} bad ({}: {})", q.id.0, n, code, why);
    true
}

// ---- STRIAKPANKEYS (LEDGER SR9189): the Player's pan keys and the pan note (named tail block) ----
// `$` / `%` / `^` / `&` in the ONE table (`timeline_core::keys` ROWS) name timeline_core's `pan-` / `pan+` (SR897) and `pan-key` / `pan-unkey` (SR9050),
// the host KEYS' characters for the same words. Those words act on the SELECTED clip, and the Player's sound is
// `schedule::audio_runs` over the AUDIO tracks only, so [`edit_key`] selects for them the heard clip: the winner on the (STRIAUNITEDK part 4: SUPERSEDED, the clip is the core's nothing-selected rule, `EditorState::verb` -> `nosel`, STRIANOSEL SR1338)
// audio tracks at the playhead (`schedule::top`, the ONE winner rule, made public); no audio clip there is the verb's own
// `NoClip` on the refused line. After an Ok pan word (changed or not) the Player prints timeline_core's ONE pan reading
// (`EditorState::pan_note`, SR9177): `[nle] note pan: L 13 keys 1`, before the save line. A refusal prints no note.
// At the fold these words may join SR9016's `AUDIO_WORDS` (the same top-audio target) and `edit_pan_target` go (gone in STRIAUNITEDK part 4: the core's Attr(Audio) kind).

/// After an Ok pan word: the pan reading of the selected clip at the playhead. Any other verb: nothing.
fn edit_pan_note(st: &timeline_core::editor::EditorState, verb: &str) {
    if timeline_core::editor::pan_note_word(verb) {
        band_note_set(st.pan_note()); // STRIAUNITEDK part 3: the row's note, the host's pan word (nle_face.rs:5111; the error line untouched); the wire line as before
    }
}
// ---- STRIAKSTACKJOB (LEDGER SR9207): the job's schedule verdict and the two-slot hand-on (named tail block) ----
// NLE-STACK-KERNEL-INDEX-JOB: `edl_run` keeps THE schedule's verdict on the job ([`JobSched`], never a match on the
// refusal's text); [`view_stack`] paints no badges for a job whose Reels refused it ([`job_schedules`]). The verdict is
// the whole job's (the band holds no Reels): owed NLE-STACK-KERNEL-INDEX-TICK; a job refused before it schedules stays
// `Pending`: owed NLE-STACK-KERNEL-INDEX-EARLY. NLE-STACK-HANDOFF-KERNEL: [`edl_take`] moves the job's two runs through
// timeline_core's ONE run rule (`vmix::hand_on`, an empty stack slice: the two-slot rule) before `take_outgoing`, so a
// stack's shrink continues the winner its mix slot held; the decoder room is asked when either put a different run in
// the mix slot ([`edl_hand_on`]'s return), as `take_outgoing`'s own return asked it before.

/// STRIAKSTACKJOB: the job's verdict on its schedule, set once where `edl_run` schedules.
#[derive(Clone, Copy, PartialEq, Eq)]
enum JobSched {
    Pending,
    Scheduled,
    #[allow(dead_code)] // the refusal itself is kept for a per-tick reader (owed NLE-STACK-KERNEL-INDEX-TICK)
    Refused(timeline_core::schedule::ScheduleError),
}

/// STRIAKSTACKJOB: job `jid`'s verdict from `edl_run`'s schedule result.
fn job_sched(jid: u32, r: &Result<Vec<timeline_core::schedule::Step>, timeline_core::schedule::ScheduleError>) {
    if let Some(j) = JOB.lock().as_mut().filter(|j| j.jid == jid) {
        j.sched = match r {
            Ok(_) => JobSched::Scheduled,
            Err(e) => JobSched::Refused(*e),
        };
    }
}

/// STRIAKSTACKJOB: false only when the live job's schedule was refused (a busy lock keeps the badges).
fn job_schedules() -> bool {
    !matches!(JOB.try_lock().and_then(|g| g.as_ref().map(|j| j.sched)), Some(JobSched::Refused(_)))
}

/// STRIAKSTACKJOB: the job's two runs moved through `vmix::hand_on` (no stack slots); true when the mix slot now holds
/// a run of another source than before (two decoders may now coexist: the caller asks for room).
fn edl_hand_on(s: &timeline_core::schedule::Step, run: &mut Option<EdlRun>, mix: &mut Option<EdlRun>) -> bool {
    let was = mix.as_ref().map(|x| x.src);
    let mut none: [Option<EdlRun>; 0] = [];
    timeline_core::vmix::hand_on(s, run, mix, &mut none, |x| x.src);
    let now = mix.as_ref().map(|x| x.src);
    now.is_some() && now != was
}

// ── STRIATRACKLOCKKERNEL (LEDGER SR9241): the lock key and its line (named tail block) ─────────────────────────────────
// handlers.md NLE-TRACK-LOCK-KEY-KERNEL / -NOTE-KERNEL. `F` (Shift+f) in the ONE table (`timeline_core::keys` ROWS) names timeline_core's bare
// `track-lock` (`EditorState::verb`'s ONE dispatch): [`edit_key`] selects the shown clip ([`shown_clip`], the top video (STRIAUNITEDK part 4: SUPERSEDED, the clip is the core's nothing-selected rule, `EditorState::verb` -> `nosel`, STRIANOSEL SR1338)
// track's clip at the playhead), so the key toggles THAT track's lock; no clip there is the existing refusal line. A lock
// changes no picture or sound and rides the EDL's `* UNA LOCK` line through the ONE writer ([`edit_save`]). After the
// change the Player prints timeline_core's ONE locked-tracks wording (`Timeline::locked_line`, the host face's note):
// `[nle] edit track-lock: V1 locked at=<tick>` / `[nle] edit track-lock: no track locked at=<tick>` (before the save line).

/// STRIATRACKLOCKKERNEL: after `track-lock` changed the timeline, the locked tracks (`Timeline::locked_line`). Any other
/// verb: nothing.
fn edit_lock_note(st: &timeline_core::editor::EditorState, verb: &str, at: i64) {
    if verb != "track-lock" {
        return;
    }
    serial_println!("[nle] edit {} at={}", st.timeline.locked_line(), at);
    BAND_NOTE.lock().error = None; // STRIAUNITEDK part 3: the host's track-lock writes (nle_face.rs:14263)
    BAND_NOTE.lock().set(Some(st.timeline.locked_line()));
}

// ---- STRIACLIPLABELKERNEL (LEDGER SR9247): the label key's note (named tail block) ----
// handlers.md NLE-CLIP-LABEL-KERNEL-KEY. `N` in the ONE table (`timeline_core::keys` ROWS) fires timeline_core's bare `label` (the host's KEYS `N`) on
// the shown clip [`edit_key`] selects; after it changed the timeline, the Player prints timeline_core's ONE note
// (`EditorState::label_note`): `[nle] edit label: <name> on 1 clip at=<tick>` before the save line. Any other verb: nothing.

/// STRIACLIPLABELKERNEL: the core's label note for `verb`, on its own `[nle] edit` line; nothing for a non-label verb.
fn edit_label_note(st: &timeline_core::editor::EditorState, verb: &str, at: i64) {
    let Some(note) = st.label_note(verb) else { return };
    serial_println!("[nle] edit {} at={}", note, at);
    BAND_NOTE.lock().error = None; // STRIAUNITEDK part 3: the host's label writes (nle_face.rs:14319)
    BAND_NOTE.lock().set(Some(note));
}
// ---- STRIACLIPONKERNEL (LEDGER SR9264): the off clip E switches back on (named tail block) ----
// SUPERSEDED by STRIAUNITEDK part 4: `off_clip` is gone, `acting_clip`'s pass two serves every kind-3 word. Was: `edit_key` selects through `shown_clip` (THE shown rule, which skips off clips) before every word; for `clip-off` alone,
// when no clip is shown at the playhead, it selects the clip this fn finds, so `toggle_off` switches it back ON (one undo
// step). The shown rule itself is unchanged (the present's fit reads it too). With an ON clip under the off one the shown
// rule wins (handlers.md NLE-CLIP-ON-KERNEL-STACK, owed).

// ---- STRIALABELELIDE (LEDGER SR9271): the view's ellipsis in the kernel's Body face (named tail block) ----
// `timeline_core::view::fit_name` ends a label that does not fit in `view::ELLIPSIS`; the Body bitmap atlas has no U+2026
// glyph (a non-ASCII byte draws blank), so `ViewLabels` measures and draws it as `...` — the same string both ways, so
// the cut matches what is drawn on the tt road and the bitmap road (NLE-LABEL-ELIDE-GLYPH owed).

/// STRIALABELELIDE: `s` with every [`timeline_core::view::ELLIPSIS`] as `...` (borrowed unchanged when it has none).
fn cell_label(s: &str) -> alloc::borrow::Cow<'_, str> {
    if s.contains(timeline_core::view::ELLIPSIS) {
        alloc::borrow::Cow::Owned(s.replace(timeline_core::view::ELLIPSIS, "..."))
    } else {
        alloc::borrow::Cow::Borrowed(s)
    }
}
// ---- STRIAUNITEDK (LEDGER SR10259): `tests nleplan`, the kernel's own roads over the core's plan (named tail block) ----
// `tests nle` (player.rs) runs before the root binds under `tests-at-boot` and SKIPs (its registration is player.rs:977,
// guarded: `register` -> `register_root` is owed there). This fixture witnesses the roads this arc changed with no Player:
// it is held to the root pass's verdict (`tests::register_root`, ROOTHOLD SR9860), registered from the desktop
// pass (quarry/live.rs, beside `player::service`), seeds the editor state with a 30000/1001 EDL written to the root, and
// drives the real kernel doors (every typed byte through [`fixture_door`], player.rs's door after `key_route`; the scrub leg
// parks a job and calls [`present`], whose `scrub_pass` starts a real one): (1) the help through [`edit_key`] / [`edit_press`] / [`edit_drag_end`] (STRIAUNITEDK part 2:
// SR1316's `face::help_input` types its query, the core's route dismisses, a band press and release dismiss);
// (2) a still press / release at tick 1 through [`edit_press`] / [`edit_drag_end`] returns the seek ms that reads back tick 1,
// and a key at that ms acts at tick 1; (3) `l` four times reaches the core's `SHUTTLE_MAX`; (4) a ruler press and a move post
// a scrub step that [`present`]'s `scrub_pass` restarts the job at; (5) an envelope point removed by the core, handed to [`release_arm`]
// as `EnvDel`, saves the EDL and returns the seek ms; (6) the entry line (SR1317) opens (by [`edit_entry_open`]: no key
// opens it on UnaOS, QUEUE NLE-KERNEL-ENTRY-OPENER), types, completes, accepts through the word road, refuses a non-word,
// closes on Escape, and `help sp` shows the help filtered; (7) the history note (SR1318) shows on `h`, clears on the next key
// (which still runs), refuses a bad count; (8) a snap-off badge press and release turn snap on. Wire: `[nleplan] <leg> ...`,
// (9) the row: the core's notes, error line and clear rule (part 3). `:: NLEPLAN: help= seek= shuttle= scrub= point=
// entry= history= notes= badge= -> PASS|FAIL ::`. The editor state is cleared at the end.

/// STRIAUNITEDK (SR10259): register `tests nleplan` (once; the desktop pass calls this).
pub fn register() {
    static DONE: AtomicBool = AtomicBool::new(false);
    if !DONE.swap(true, Ordering::AcqRel) {
        crate::tests::register_root("nleplan", nleplan_fixture);
    }
}

fn nleplan_fixture() {
    use timeline_core::{view, Clip, GainEnv, Kind, Timebase, Timeline};
    // `tests nle` ran first when the root was there early: its last job was ended (never finished, no frame shown), which holds
    // every `l` below, and can leave its EDL open after its window closed. With no Player open both are nobody's.
    if !super::player::is_open() {
        stop(); // `LIVE` stays set after this for good (`job_exit` clears it for the current job only): never wait for it
        *JOB.lock() = None;
        edit_close();
    }
    if EDIT.lock().is_some() {
        serial_println!(":: NLEPLAN: reason=busy (an EDL is open in the Player) -> SKIP ::");
        return;
    }
    // the fixture before this one (`tests nle`, a root since the typing door) closes its Players by `stop`, which leaves
    // JOB held and LIVE set for an exited jid (`job_exit` releases LIVE only for the current GEN): wait for an end, then
    // clear the job as the scrub leg does, so the shuttle's hold and the scrub's idle test read no stale job
    let t0 = now();
    while !finished() && now().saturating_sub(t0) < 5000 {
        crate::arch::sched::sleep_ms(10);
    }
    let stale = !finished();
    if stale {
        stop();
        LIVE.store(false, Ordering::Release);
    }
    *JOB.lock() = None;
    serial_println!("[nleplan] settle stale_job={}", stale as u8);
    let mut tl = Timeline::new(30);
    tl.tb = Timebase { num: 1001, den: 30000 };
    let a = tl.add_source("NLEPLANA", 600);
    tl.add_track(Kind::Video);
    tl.add_track(Kind::Audio);
    tl.tracks[0].clips = alloc::vec![Clip::new(a, 0, 300, 0)];
    tl.tracks[1].clips = alloc::vec![Clip::new(a, 0, 300, 0)];
    let Ok(env) = GainEnv::EMPTY.with(20, -600).and_then(|e| e.with(60, 0)) else {
        serial_println!(":: NLEPLAN: reason=envelope -> FAIL ::");
        return;
    };
    tl.tracks[1].clips[0].gain_env = env;
    let text = match timeline_core::edl::write(&tl, "NLEPLAN") {
        Ok(t) => t,
        Err(e) => {
            serial_println!(":: NLEPLAN: reason=edl-write ({}) -> FAIL ::", e);
            return;
        }
    };
    let Some(path) = ["/home", ""].into_iter().map(|d| alloc::format!("{}/NLEPLAN.EDL", d)).find(|p| crate::fs::pathauth::Actor::person().is_ok_and(|a| super::export::write_file(&a, p, text.as_bytes()).is_ok())) else {
        serial_println!(":: NLEPLAN: reason=fixture-write (neither /home nor / took the EDL) -> SKIP ::");
        return;
    };
    let tb = tl.tb;
    let rows = tl.tracks.len() as u32;
    let st = timeline_core::editor::EditorState::new(tl);
    let l = view::Layout::of_role(view::Role::Tracks, 640, view::RULER_H + rows * view::ROW_H, &st);
    *EDIT.lock() = Some(Edit { path: path.clone(), st, said: false, view: None, fit: None, face: timeline_core::face::State::default(), y0: 0, help_table: ring_table(), hs: timeline_core::face::HelpState::default(), entry: timeline_core::face::EntryState::default() });
    EDIT_OPEN.store(true, Ordering::Release); // the typing door's atomics, as edit_seed stores them
    TEXT_UP.store(false, Ordering::Release);
    band_note(&path, 0, l);
    serial_println!("[nleplan] open path={} tb={}/{} band={}x{}", path, tb.num, tb.den, l.w, l.h);
    let door = |b: u8, ms: u64| fixture_door(&path, b, ms);
    let row = || { let g = BAND_NOTE.lock(); g.error.clone().or_else(|| g.note.clone()) }; // STRIAUNITEDK part 3: the row's text in the paint's order (error, then note), read without the paint's take // STRIAUNITEDK review round: every typed byte through player.rs's door (its half after `key_route`)

    // (1) the help (STRIAUNITEDK part 2, SR1316's HelpState in `Edit`): `?` shows the held table's rows; `z` narrows the
    // query (the core's typing), BackSpace widens it; `?` dismisses through the core's route; a band press is taken while it
    // shows and its release dismisses; Return dismisses; `r` under the help types, never toggles the roll tool
    let hs = || EDIT.lock().as_ref().map_or((false, None, 0, 0), |e| (e.hs.shown, e.hs.query.clone(), e.hs.rows(&e.help_table).len(), e.help_table.rows().len()));
    let quiet = edit_verb(b't').is_none(); // `t` has no ring row: with nothing up the door does not take it
    let q = door(b'?', 0).flatten();
    let (shown1, _, all, held) = hs();
    let took_t = door(b't', 0).is_some(); // the help shows: the typing door's ONE predicate (`edit_text_up`) opens it
    let (_, query_t, ..) = hs();
    let _ = door(0x08, 0).flatten();
    let _ = door(b'z', 0).flatten();
    let (shown2, query2, narrow, _) = hs();
    let _ = door(0x08, 0).flatten();
    let (_, query3, wide, _) = hs();
    let _ = door(b'r', 0).flatten();
    let roll = EDIT.lock().as_ref().is_some_and(|e| e.face.roll_tool);
    let _ = door(0x08, 0).flatten();
    let _ = door(b'?', 0).flatten();
    let (shown4, ..) = hs();
    serial_println!("[nleplan] help door t: quiet={} taken={} query={}", quiet as u8, took_t as u8, query_t.as_deref().unwrap_or("-"));
    serial_println!("[nleplan] help key=? shown={} rows={} held_rows={} z: shown={} query={} rows={} backspace: query={} rows={} r: roll_tool={} ?: shown={}", shown1 as u8, all, held, shown2 as u8, query2.as_deref().unwrap_or("-"), narrow, query3.as_deref().unwrap_or("-"), wide, roll as u8, shown4 as u8);
    let _ = door(b'?', 0).flatten();
    let (bx, by) = l.point(0, 1);
    let took = edit_press(&path, bx as usize, by as usize);
    let (shown5, ..) = hs();
    let rel = edit_drag_end(&path);
    let (shown6, ..) = hs();
    let _ = door(b'?', 0).flatten();
    let (shown7, ..) = hs();
    let _ = door(0x0A, 0).flatten();
    let (shown8, ..) = hs();
    let moved = EDIT.lock().as_ref().map_or(-1, |e| e.st.playhead);
    serial_println!("[nleplan] help press: taken={} shown={} release: shown={} seek={} return: shown_before={} shown_after={} playhead={}", took as u8, shown5 as u8, shown6 as u8, rel.is_some() as u8, shown7 as u8, shown8 as u8, moved);
    let help = quiet && took_t && query_t.as_deref() == Some("t") && q.is_none() && shown1 && all == held && held > 0 && shown2 && query2.as_deref() == Some("z") && narrow > 0 && narrow < all && query3.is_none() && wide == all && !roll && !shown4 && took && shown5 && !shown6 && rel.is_none() && shown7 && !shown8 && moved == 0;

    // (2) a still press at tick 1 is a click; its seek ms reads back tick 1, and a key there acts at tick 1
    let (x, y) = l.point(0, 1);
    let pressed = edit_press(&path, x as usize, y as usize);
    let ms = edit_drag_end(&path);
    let back = ms.map(|m| tick_of(tb, m));
    let k = ms.and_then(|m| door(b'm', m).flatten());
    let marked = EDIT.lock().as_ref().is_some_and(|e| e.st.timeline.marker_at(1).is_some() && e.st.timeline.marker_at(0).is_none());
    let seek = pressed && back == Some(1) && k.is_some() && marked;
    serial_println!("[nleplan] seek click at=1 ms={} back={} key=m marker_at_1={}", ms.map_or(-1, |m| m as i64), back.unwrap_or(-1), marked as u8);

    // (3) the shuttle climbs to the core's top
    for _ in 0..4 {
        let _ = door(b'l', ms.unwrap_or(0)).flatten();
    }
    let rate = SHUTTLE.lock().as_ref().filter(|s| s.0 == path).map_or(1, |s| s.1);
    let shuttle = rate == timeline_core::editor::SHUTTLE_MAX;
    serial_println!("[nleplan] shuttle l x4 rate={}x max={}x", rate, timeline_core::editor::SHUTTLE_MAX);
    shuttle_close();

    // (4) a ruler press and a move post a scrub step; the pass's `present` runs `scrub_pass` first (vplay.rs `present`), which
    // restarts the job at the step's ms through `start_at`. A parked job (no task, ended) stands for the Player's; `start_at`
    // spawns a real `play-vedl` task on the fixture's EDL, which refuses (no reel is written): the leg waits for it to end
    // before it clears the job, so no late task re-seeds the editor after `edit_close`. A live job SKIPs the restart half.
    let ry = (l.ruler_y + view::RULER_H / 2) as usize;
    let idle = finished();
    let p10 = edit_press(&path, l.x_of(10) as usize + 1, ry);
    edit_drag_move(l.x_of(20) as usize + 1, ry);
    let restarted = if idle {
        *JOB.lock() = Some(Job { jid: 0, path: path.clone(), facts: None, queue: VecDeque::new(), decoded: 0, err: None, eos: true, sound: None, seek_ms: u64::MAX, sched: JobSched::Pending });
        let mut px = alloc::vec![0u32; 64 * 36];
        let _ = present(&mut px, 64, 36, None, false);
        let got = JOB.lock().as_ref().filter(|j| j.jid != 0).map(|j| j.seek_ms);
        let t0 = now();
        while !finished() && now().saturating_sub(t0) < 5000 {
            crate::arch::sched::sleep_ms(10);
        }
        let ended = finished();
        if !ended {
            stop();
            LIVE.store(false, Ordering::Release);
        }
        *JOB.lock() = None;
        serial_println!("[nleplan] scrub present: restart_ms={} job_ended={}", got.map_or(-1, |m| m as i64), ended as u8);
        got
    } else {
        serial_println!(":: NLEPLAN: scrub reason=busy (a live job) -> SKIP ::");
        Some(seek_ms(tb, 20))
    };
    let to = edit_drag_end(&path);
    let scrub = p10 && restarted == Some(seek_ms(tb, 20)) && to == Some(seek_ms(tb, 20));
    serial_println!("[nleplan] scrub press=10 move=20 restart_ms={} release_ms={} want_ms={}", restarted.map_or(-1, |m| m as i64), to.map_or(-1, |m| m as i64), seek_ms(tb, 20));

    // (5) a point removal saves and restarts (the release arm's performer, the arm built from the core's own removal)
    let point = {
        let mut g = EDIT.lock();
        let arm = g.as_mut().and_then(|e| {
            e.st.select(1, 0).ok()?;
            let clip = e.st.selected()?;
            let env = clip.gain_env.without(20).ok()?;
            let result = e.st.set_selected_gain_env(env);
            Some(timeline_core::face::ReleaseArm::EnvDel { clip, s: 20, points: env.points().len(), result })
        });
        match arm {
            Some(arm) => {
                let ph = g.as_ref().map_or(0, |e| e.st.playhead);
                let back = release_arm(&path, g, arm);
                let tl = edit_timeline();
                let saved = tl.as_ref().and_then(|t| timeline_core::edl::write(t, "NLEPLAN").ok()).is_some_and(|t| read_all(&path).ok().as_deref() == Some(t.as_bytes()));
                let one = tl.is_some_and(|t| t.tracks[1].clips[0].gain_env.points().len() == 1);
                serial_println!("[nleplan] point removed saved={} restart_ms={} want_ms={} points=1:{}", saved as u8, back.map_or(-1, |m| m as i64), seek_ms(tb, ph), one as u8);
                saved && one && back == Some(seek_ms(tb, ph))
            }
            None => {
                serial_println!("[nleplan] point refused (no removal)");
                false
            }
        }
    };

    // (6) the entry line (STRIAUNITEDK part 2, SR1317's EntryState in `Edit`): `enter` opens it empty; `s` `p` `l` type
    // (the core's hint names the matches); Tab completes to `split` (the core's completion); Return accepts and the word road
    // splits (one clip more, saved, a restart); `qz` accepted is the core's not-a-word note; Escape closes; with the typing door
    // a space and Left reach the line
    let entry = {
        let es = || EDIT.lock().as_ref().map_or((None, None), |e| (e.entry.line(), timeline_core::face::entry_hint(&e.entry, &timeline_core::face::NoVocab, &e.st.timeline)));
        let clips = || edit_timeline().map_or(0, |t| t.tracks.iter().map(|t| t.clips.len()).sum::<usize>());
        let ms20 = seek_ms(tb, 20);
        let sel = EDIT.lock().as_mut().is_some_and(|e| e.st.select(0, 0).is_ok()); // the video clip under tick 20: `split` acts on the selection the core reads (the kernel's re-targeting would pick this same clip, so the leg passes with or without it)
        let _ = edit_entry_open(&path, "enter");
        let (open, _) = es();
        for b in *b"spl" {
            let _ = door(b, ms20).flatten();
        }
        let (typed, hint) = es();
        let _ = door(0x09, ms20).flatten();
        let (tabbed, _) = es();
        let before = clips();
        let ran = door(0x0A, ms20).flatten();
        let (closed, _) = es();
        let after = clips();
        let saved = edit_timeline().as_ref().and_then(|t| timeline_core::edl::write(t, "NLEPLAN").ok()).is_some_and(|t| read_all(&path).ok().as_deref() == Some(t.as_bytes()));
        let _ = edit_entry_open(&path, "enter");
        for b in *b"qz" {
            let _ = door(b, ms20).flatten();
        }
        let _ = door(0x0A, ms20).flatten();
        let note = row();
        let _ = band_note_paint(alloc::vec![0u8; (l.w * l.h * 4) as usize], l, None, None); // the paint path: the served host's take (part 3)
        let taken = BAND_NOTE.lock().error.is_none();
        serial_println!("[nleplan] entry qz painted: error_taken={}", taken as u8);
        let _ = edit_entry_open(&path, "enter");
        let _ = door(b'x', ms20).flatten();
        let _ = door(0x1B, ms20).flatten();
        let (esc, _) = es();
        // the typing door (Peter, 2026-12-14): while the line is up `edit_text_up` holds, so player.rs's `key_route` hands
        // Space and Left to the door (its first arm); here they type a space and move the caret. Closed, it does not hold
        // (the Player's own play / seek arms take them; that arm is player.rs's, witnessed by compile only)
        let _ = edit_entry_open(&path, "enter");
        let up = edit_text_up();
        for b in [b'a', b' ', b'b', una_abi::KEY_LEFT] {
            let _ = door(b, ms20).flatten();
        }
        let (spaced, _) = es();
        let _ = door(0x1B, ms20).flatten();
        let down = !edit_text_up();
        serial_println!("[nleplan] entry door: up={} typed={} escape: down={}", up as u8, spaced.as_deref().unwrap_or("-"), down as u8);
        let _ = edit_entry_open(&path, "enter help"); // the core's `enter <text>` seed: no Space through the door (player.rs takes Space before it on metal)
        for b in *b"sp" {
            let _ = door(b, ms20).flatten();
        }
        let _ = door(0x0A, ms20).flatten();
        let searched = EDIT.lock().as_ref().map(|e| (e.hs.shown, e.hs.query.clone()));
        let _ = door(0x0A, ms20).flatten(); // Return closes the help
        let help_closed = EDIT.lock().as_ref().is_some_and(|e| !e.hs.shown);
        serial_println!("[nleplan] entry select=0,0:{} help sp: shown={} query={} return: closed={}", sel as u8, searched.as_ref().is_some_and(|s| s.0) as u8, searched.as_ref().and_then(|s| s.1.as_deref()).unwrap_or("-"), help_closed as u8);
        serial_println!("[nleplan] entry open={} typed={} hint={} tab={} return: restart={} closed={} clips={}->{} saved={} qz: note={} escape: closed={}", open.as_deref().unwrap_or("-"), typed.as_deref().unwrap_or("-"), hint.as_deref().unwrap_or("-"), tabbed.as_deref().unwrap_or("-"), ran.is_some() as u8, closed.is_none() as u8, before, after, saved as u8, note.as_deref().unwrap_or("-"), esc.is_none() as u8);
        up && down && spaced.as_deref() == Some("a |b") && taken && sel && searched == Some((true, Some(String::from("sp")))) && help_closed && open.as_deref() == Some("_") && typed.as_deref() == Some("spl_") && hint.as_deref().is_some_and(|h| h.contains("split")) && tabbed.as_deref() == Some("split_") && ran.is_some() && closed.is_none() && after == before + 1 && saved && note == Some(timeline_core::face::not_a_word_note("qz")) && esc.is_none()
    };

    // (7) the history note (STRIAUNITEDK part 2, SR1318): `h` puts the core's note on the band (`face::history_note`, after the
    // fixture's edits: undo entries); the next key clears it (`face::history`) and still runs (`l` steps the shuttle);
    // `history 0` through the entry line is the core's refusal; the stack note at the playhead is none (one video layer)
    let history = {
        let ms20 = seek_ms(tb, 20);
        let note = row;
        let _ = door(b'h', ms20).flatten();
        let shown = note();
        let want = EDIT.lock().as_ref().map(|e| (timeline_core::face::history_note(&e.st, timeline_core::editor::HISTORY_N), e.st.undo_depth()));
        let _ = door(b'l', ms20).flatten();
        let after = note();
        let rate = SHUTTLE.lock().as_ref().filter(|s| s.0 == path).map_or(1, |s| s.1);
        shuttle_close();
        let _ = edit_entry_open(&path, "enter history"); // the core's seed `history `: no Space through the door
        for b in *b"0" {
            let _ = door(b, ms20).flatten();
        }
        let _ = door(0x0A, ms20).flatten();
        let refused = note();
        let want_refused = timeline_core::face::history_word("history 0").and_then(|r| r.err());
        let stack = EDIT.lock().as_ref().map(|e| stack_note_of(e.st.playhead, timeline_core::schedule::video_step(&e.st.timeline, e.st.playhead, &timeline_core::schedule::AnyFrame).as_ref()));
        serial_println!("[nleplan] history h: note={} undo={} key=l: cleared={} rate={}x history 0: note={} stack={}", shown.as_deref().unwrap_or("-"), want.as_ref().map_or(0, |w| w.1), after.as_deref().is_none_or(|n| !timeline_core::face::is_history_note(n)) as u8, rate, refused.as_deref().unwrap_or("-"), stack.clone().flatten().as_deref().unwrap_or("none"));
        shown.as_deref().is_some_and(timeline_core::face::is_history_note) && want.as_ref().is_some_and(|w| w.1 > 0 && shown.as_deref() == Some(w.0.as_str())) && after.as_deref().is_none_or(|n| !timeline_core::face::is_history_note(n)) && rate == 2 && want_refused.is_some() && refused == want_refused && stack == Some(None)
    };

    // (9) the row (STRIAUNITEDK part 3, SR1320's NoteState): `v` (gain-) writes the core's `audio_line` and clears the error
    // line, and the next acting key (`l`, which writes no note) clears it through the core's `clear_on` (face_walk's
    // Road::Rest arm; a go-red: run C in mutations.md); a not-a-word line stands on the error line, `h` puts the history
    // note beside it, and the next key (`l`) clears that note (the history road's `Picked::Clear`) and keeps the error;
    // a band drag's commit writes the note
    // `perform::commit` writes on a clone of the same state. STRIAUNITEDK part 4 (R136): nothing selected first, so `v` acts
    // on the clip under the playhead by the core's rule and the note carries `acted_tail`; the want is the core's answer on a
    // clone (`nosel_want`)
    let notes = {
        let ms20 = seek_ms(tb, 20);
        if let Some(e) = EDIT.lock().as_mut() {
            e.st.deselect();
        }
        let want_gain = nosel_want(&path, "gain-", ms20).and_then(|w| w.1);
        let _ = door(b'v', ms20).flatten();
        let gain = {
            let n = BAND_NOTE.lock();
            (n.error.clone(), n.note.clone())
        };
        let _ = door(b'l', ms20).flatten();
        shuttle_close();
        let gain_l = BAND_NOTE.lock().note.clone();
        let _ = edit_entry_open(&path, "enter");
        for b in *b"qz" {
            let _ = door(b, ms20).flatten();
        }
        let _ = door(0x0A, ms20).flatten();
        let _ = door(b'h', ms20).flatten();
        let both = { let n = BAND_NOTE.lock(); (n.error.clone(), n.note.is_some()) };
        let _ = door(b'l', ms20).flatten();
        shuttle_close();
        let kept = { let n = BAND_NOTE.lock(); (n.error.clone(), n.note.clone()) };
        let _ = band_note_paint(alloc::vec![0u8; (l.w * l.h * 4) as usize], l, None, None);
        // a drag on the video clip after the split (ticks 20..), 6 ticks right
        let (px, py) = l.point(0, 40);
        let (qx, _) = l.point(0, 46);
        let pressed = edit_press(&path, px as usize, py as usize);
        edit_drag_move(qx as usize, py as usize);
        let want_drag = {
            let g = EDIT.lock();
            g.as_ref().and_then(|e| {
                let (mut f, mut st) = (e.face, e.st.clone());
                let (x, y) = f.pointer.unwrap_or((0.0, 0.0));
                let at = timeline_core::face::At { layout: l, peaks: &NoPeaks, split: true, meter: None };
                let r = timeline_core::face::release(&timeline_core::face::Input::Release { x, y, mods: press_mods() }, &mut f, &mut st, &at)?;
                let timeline_core::face::ReleaseArm::Commit(d) = r.arm else { return None };
                let mut ns = timeline_core::face::notes::NoteState::default();
                let _ = timeline_core::face::perform::commit(&mut f, &mut st, &mut ns, d, None);
                ns.note
            })
        };
        let _ = edit_drag_end(&path);
        let drag_note = BAND_NOTE.lock().note.clone();
        let nw = timeline_core::face::not_a_word_note("qz");
        serial_println!("[nleplan] notes gain: error={} note={} want={} key=l: note={} qz+h: error={} note={} key=l: error={} note={} drag: pressed={} note={} want={}", gain.0.as_deref().unwrap_or("-"), gain.1.as_deref().unwrap_or("-"), want_gain.as_deref().unwrap_or("-"), gain_l.as_deref().unwrap_or("-"), both.0.as_deref().unwrap_or("-"), both.1 as u8, kept.0.as_deref().unwrap_or("-"), kept.1.as_deref().unwrap_or("-"), pressed as u8, drag_note.as_deref().unwrap_or("-"), want_drag.as_deref().unwrap_or("-"));
        gain.0.is_none() && want_gain.is_some() && gain.1 == want_gain && gain_l.is_none() && both == (Some(nw.clone()), true) && kept == (Some(nw), None) && pressed && want_drag.is_some() && drag_note == want_drag
    };

    // (10) STRIAUNITEDK part 4 (STRIANOSEL SR1338, R136): one word of each kind with nothing selected, through the door; every
    // want is the core's answer read before the key (`cut_tracks`, `refusal_note`, `needs_selection_note`, `nosel_want` on a
    // clone). (i) kind 1 `s` cuts the tracks `cut_tracks` names; (ii) kind 2 `]` refuses with the core's note on the error
    // line, the timeline unchanged; (iii) kind 3 `v` acts on the clip under the playhead and the band note carries
    // `acted_tail`; nothing is selected after any of them. The T2 mute case is leg (11), after the badge.
    let nosel = {
        let ms = seek_ms(tb, 100);
        let reset = || {
            if let Some(e) = EDIT.lock().as_mut() {
                e.st.deselect();
                e.st.seek(tick_of(tb, ms));
            }
            *BAND_NOTE.lock() = timeline_core::face::notes::NoteState::default();
        };
        let clips = || edit_timeline().map_or(0, |t| t.tracks.iter().map(|t| t.clips.len()).sum::<usize>());
        let unsel = || EDIT.lock().as_ref().is_some_and(|e| e.st.selection.is_none() && e.st.set.is_empty());
        reset();
        let cut_want = EDIT.lock().as_ref().and_then(|e| e.st.cut_tracks().ok());
        let c0 = clips();
        let _ = door(b's', ms).flatten();
        let cut_acted = EDIT.lock().as_ref().and_then(|e| match e.st.acted() { Some(timeline_core::editor::Acted::Cut { tracks, skipped }) => Some((tracks.clone(), skipped.len())), _ => None });
        let cut = cut_want.as_ref().is_some_and(|w| !w.is_empty() && clips() == c0 + w.len() && cut_acted == Some((w.clone(), 0))) && unsel();
        reset();
        let tl0 = edit_timeline();
        let _ = door(b']', ms).flatten();
        let need_note = BAND_NOTE.lock().error.clone();
        let need_want = timeline_core::editor::refusal_note("]", &timeline_core::EditError::NoClip);
        let need = edit_timeline() == tl0 && need_note.as_deref() == Some(need_want.as_str()) && need_want == timeline_core::face::notes::needs_selection_note("]") && unsel();
        reset();
        let attr_want = nosel_want(&path, "gain-", ms);
        let _ = door(b'v', ms).flatten();
        let attr_note = BAND_NOTE.lock().note.clone();
        let attr_tl = edit_timeline();
        let attr = attr_want.as_ref().is_some_and(|w| !w.2.is_empty() && w.1.is_some() && attr_note == w.1 && attr_tl.as_ref() == Some(&w.0)) && unsel();
        serial_println!("[nleplan] nosel cut: tracks={:?} acted={:?} clips={}->{} need: note={} want={} attr: note={} want={} tail={}", cut_want, cut_acted.as_ref().map(|a| &a.0), c0, clips(), need_note.as_deref().unwrap_or("-"), need_want, attr_note.as_deref().unwrap_or("-"), attr_want.as_ref().and_then(|w| w.1.as_deref()).unwrap_or("-"), attr_want.as_ref().map_or("-", |w| w.2.as_str()));
        (cut, need, attr)
    };

    // (8) the snap-off badge (STRIAUNITEDK review round): a press on it answers `Pressed::Verb("snap")`, posted for the pass;
    // its release runs the word through the word road: snap turns on
    let badge = {
        let snap_off = || EDIT.lock().as_ref().is_some_and(|e| e.face.snap_off);
        if let Some(e) = EDIT.lock().as_mut() {
            e.face.snap_off = true;
        }
        let (x0, y0, x1, y1) = view::snap_badge_rect(&l);
        let took = edit_press(&path, ((x0 + x1) / 2) as usize, ((y0 + y1) / 2) as usize);
        let posted = PRESS_WORD.lock().is_some();
        let off = snap_off();
        let _ = edit_drag_end(&path);
        let on = !snap_off();
        serial_println!("[nleplan] badge press: taken={} posted={} snap_off={} release: snap_on={}", took as u8, posted as u8, off as u8, on as u8);
        took && posted && off && on
    };

    // (11) STRIAUNITEDK part 4: T2, the track rule. A second EDL at the same path: V1 and V2 each hold a clip over tick 10, V1
    // muted. With nothing selected `Q` (mute) takes the track the core names (`acting_clip(Track(Either))`: the highest track
    // holding a clip under the playhead, muted or not) and V1 stays muted (the deleted `flag_target` unmuted V1)
    let mute = {
        let mut t2 = Timeline::new(30);
        t2.tb = tb;
        let a2 = t2.add_source("NLEPLANA", 600);
        t2.add_track(Kind::Video);
        t2.add_track(Kind::Video);
        t2.tracks[0].clips = alloc::vec![Clip::new(a2, 0, 60, 0)];
        t2.tracks[1].clips = alloc::vec![Clip::new(a2, 0, 60, 0)];
        t2.tracks[0].muted = true;
        let wrote = timeline_core::edl::write(&t2, "NLEPLAN").ok().is_some_and(|t| super::export::write_file(&path, t.as_bytes()).is_ok());
        if let Some(e) = EDIT.lock().as_mut() {
            e.st = timeline_core::editor::EditorState::new(t2);
        }
        let ms = seek_ms(tb, 10);
        let want = EDIT.lock().as_mut().and_then(|e| {
            e.st.seek(10);
            e.st.acting_clip(timeline_core::editor::NoSel::Track(timeline_core::editor::Aim::Either)).ok()
        });
        let _ = door(b'Q', ms).flatten();
        let flags = edit_timeline().map(|t| t.tracks.iter().map(|tr| tr.muted).collect::<Vec<bool>>());
        serial_println!("[nleplan] nosel mute: wrote={} track={:?} muted={:?}", wrote as u8, want.map(|w| w.0), flags);
        wrote && want.is_some_and(|w| w.0 == 1) && flags == Some(alloc::vec![true, true])
    };
    let nosel = nosel.0 && nosel.1 && nosel.2 && mute;
    edit_close();
    let ok = help && seek && shuttle && scrub && point && entry && history && notes && badge && nosel;
    serial_println!(":: NLEPLAN: help={} seek={} shuttle={} scrub={} point={} entry={} history={} notes={} badge={} nosel={} -> {} ::", help as u8, seek as u8, shuttle as u8, scrub as u8, point as u8, entry as u8, history as u8, notes as u8, badge as u8, nosel as u8, if ok { "PASS" } else { "FAIL" });
}

/// STRIAUNITEDK part 4: the core's answer to `verb` at `ms` on a CLONE of the Player's editor state at `path`, as the word
/// road would give it with nothing more selected: the timeline after, the band note the road writes for a gain word
/// (`audio_line` over the acting clip and the set, then `acted_tail`), and the tail alone. A fixture want, never a road.
fn nosel_want(path: &str, verb: &str, ms: u64) -> Option<(timeline_core::Timeline, Option<String>, String)> {
    let mut st = EDIT.lock().as_ref().filter(|e| e.path == path)?.st.clone();
    st.seek(tick_of(st.timeline.tb, ms));
    st.verb(verb)?.ok()?;
    let set: Vec<timeline_core::Clip> = st.set.iter().filter_map(|&(t, i)| st.timeline.tracks.get(t).and_then(|tr| tr.clips.get(i)).copied()).collect();
    let tail = timeline_core::face::notes::acted_tail(&st);
    let note = st.acting().map(|c| alloc::format!("{}{}", timeline_core::face::notes::audio_line(verb, &c, &set), tail));
    Some((st.timeline, note, tail))
}

/// STRIAUNITEDK review round (SR10259): player.rs's editing-key door, its half after `key_route` (player.rs `edit_post`
/// posts a byte when [`edit_verb`] answers or [`edit_text_up`] holds, and [`edit_live`] holds; `edit_pass` hands it to [`edit_key`]). `None`: the
/// door did not take the byte; `Some(r)`: [`edit_key`]'s answer.
fn fixture_door(path: &str, b: u8, ms: u64) -> Option<Option<u64>> {
    ((edit_verb(b).is_some() || edit_text_up()) && edit_live(path)).then(|| edit_key(path, b, ms)) // player.rs `edit_post` after the typing door (DESIGN-TYPINGDOOR.md (a))
}
