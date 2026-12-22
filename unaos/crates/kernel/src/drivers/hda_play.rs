//! PLAYWAV (R75) — a streaming PCM path on the HDA output stream, and a WAV player on top of it.
//! Declared from the tail of `hda.rs` as `#[path = "hda_play.rs"] pub mod play;` so it is a CHILD of `hda`
//! and reaches the controller's private registers/`Rings`/`Path` without widening any of them.
//!
//! Shape: `start(rate, ch, bits)` re-runs the tone's own bring-up (`hda_tone_test`'s probe) with `REQ_RATE`
//! set; `run_tone` — after it has done the power/amp/GPIO/EAPD/converter-format/stream-bind work itself —
//! calls `gate()` (one same-line fold before the SDnCTL reset) which swaps the 192 KB / 2-entry tone buffer for
//! a 20 x 2 KiB IOC ring and returns early. The stream is NOT run until `feed()` has primed the ring; the
//! service tick (`service()`, folded at the top of `probe_after_root`) polls `LPIB` (INTCTL is never written, the
//! BCIS latch reaches no CPU — HDASIE is a latch experiment) and refills each entry as it completes.
//! Internally the stream is ALWAYS 16-bit stereo: `feed()` widens 8-bit and duplicates mono, one out frame per in frame;
//! a rate the codec does not run (its PCM-rates word or the format readback) is refused by `start` (NLE4BKERNEL B896).
//!
//! SINKALL (rmbp-ledger B767): the stream above has ONE client — the mixer (`audio::mixer`'s HDA output, through the
//! ring-3 door at the tail); `start` / `feed` / `finish` are private to this file and reached only from that door. The
//! Player (a WAV, a coded file, the video player's sound through `play-dec`) and the alert are mixer SOURCES (the
//! "THE PLAYER'S SOURCE" section): the sink the person chose — HDA, USB or Bluetooth — is the only writer of a speaker.
use super::tone::*;
use super::*;
use alloc::collections::VecDeque;
use alloc::string::String;
use alloc::vec::Vec;
use core::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};
use crate::fs::pathauth::Actor;

// SINKALLDOCS (rmbp-ledger B781): THE RING IS THE PRIME. A refilled entry is committed audio (`refill` writes entry j as
// soon as LPIB leaves it) and a prime short of the ring zero-pads an entry (a gap), so a pause on HDA lands after the
// ring plus what the mixer keeps above it. Was 4 x 32 KiB (683 ms). Now 20 x 2 KiB = 40 KiB = 213 ms at 48 kHz stereo
// 16-bit (192 B/ms): an entry must be refilled within the other 19 (203 ms) — the slowest steady service pass on the
// bench's HDA is 176 ms (rmbp flight 36 boot 3, `[play] t=165 -> t=341`), a 27 ms margin.
const ENTRIES: usize = 20;
const ENTRY_BYTES: usize = 2 * 1024;
const RING_BYTES: usize = ENTRIES * ENTRY_BYTES;
/// The mixer's HDA high water in 48 kHz frames (`audio::mixer::marks` reads it; this stream owns the number): the prime
/// plus one entry, so at every entry boundary the FIFO still holds a whole entry (HIGH - 19 entries = 2 entries).
pub const HIGH_FRAMES: u64 = ((RING_BYTES + ENTRY_BYTES) / 4) as u64;
/// PLAYSTARTGAP (rmbp-ledger B805): the ring's refill window in ms — an entry must be refilled within the other 19
/// (19 x 2 KiB at 192 B/ms, rounded up = 203). A service pass slower than this underruns the stream (`tests sinkall`'s
/// `start_gap_ms` is held to it).
pub const REFILL_MS: u64 = (((ENTRIES - 1) * ENTRY_BYTES) as u64).div_ceil(192);
// AUDIO7 (B313) M3: was 128 KiB = RING_BYTES — with feed()'s 2x frame estimate the FIFO topped out at 96 KiB
// (90312 bytes at 44.1 kHz) and never reached the RING_BYTES prime threshold: armed, never RUN, silent (PLAY2).
const FIFO_CAP: usize = 2 * RING_BYTES;

static REQ_RATE: AtomicU32 = AtomicU32::new(0);
static RING_ADDR: AtomicU64 = AtomicU64::new(0);
static BDL_ADDR: AtomicU64 = AtomicU64::new(0);
static ACTIVE: AtomicBool = AtomicBool::new(false); // cheap idle test for `service()`: the HDA ring is armed (SINKALL: the Player's own flag is PLAY_LIVE)

struct St {
    armed: bool, running: bool, ended: bool, done: bool,
    base: u64, sd: u64, eff_rate: u32,
    src_rate: u32, src_ch: usize, src_bits: usize,
    fifo: VecDeque<u8>, carry: Vec<u8>,
    prev_cur: usize, silent: u32, underruns: u32, completed: u64, err: u32,
    in_frames: u64, out_n: u64, resampled: bool,
    // AUDIO7 (B313) M3 — the run witness: RUN readback, LPIB at RUN and as it moves, the first buffer's level.
    run_bit: bool, run_ms: u64, lpib0: u32, lpib_last: u32, lpib_moved: bool, moved_ms: u64, next_print: u64,
    level: u32, witnessed: bool, tag: u32, armed_ms: u64,
    // PLAYSTARTGAP (B805): the last service pass that tracked the running stream, and the longest interval between two
    // of them in its first 1000 ms (`gap_note`; the flights' `[play] t=` cadence).
    pass_ms: u64, gap_max: u64,
}
impl St {
    const fn new() -> St {
        St { armed: false, running: false, ended: false, done: false, base: 0, sd: 0, eff_rate: 48_000,
             src_rate: 48_000, src_ch: 2, src_bits: 16, fifo: VecDeque::new(), carry: Vec::new(),
             prev_cur: 0, silent: 0, underruns: 0, completed: 0, err: 0, in_frames: 0, out_n: 0, resampled: false,
             run_bit: false, run_ms: 0, lpib0: 0, lpib_last: 0, lpib_moved: false, moved_ms: 0, next_print: 0, level: 0, witnessed: false, tag: 0, armed_ms: 0, pass_ms: 0, gap_max: 0 }
    }
}
static ST: crate::sync::Mutex<St> = crate::sync::Mutex::new(St::new());

#[derive(Clone)]
struct Wav { path: String, rate: u32, ch: usize, bits: usize, data_off: u64, data_len: u64, pos: u64, chunk: usize, fed_end: bool, start: u64 }
static WAV: crate::sync::Mutex<Option<Wav>> = crate::sync::Mutex::new(None);
static PENDING: crate::sync::Mutex<Option<String>> = crate::sync::Mutex::new(None);
static DEC_TID: core::sync::atomic::AtomicU64 = core::sync::atomic::AtomicU64::new(0); // LOCKREG (B414): the decoder task's id, re-declared at merge17 (the keep-HEAD join dropped it)

/// Converter-format rate bits (BASE/MULT/DIV) for an exact rate, or None. [HDA-SPEC §3.3.41]
fn rate_bits(rate: u32) -> Option<u16> {
    for (base, bb) in [(48_000u32, 0u16), (44_100u32, 0x4000u16)] {
        for mult in 1..=2u32 {
            for div in 1..=8u32 {
                if base * mult / div == rate && base * mult % div == 0 {
                    return Some(bb | (((mult - 1) as u16) << 11) | (((div - 1) as u16) << 8));
                }
            }
        }
    }
    None
}
/// `PARAM_SUPPORTED_PCM` bit for the rates a converter reports in its low half. [HDA-SPEC §7.3.4.7]
fn rate_cap_bit(rate: u32) -> Option<u32> {
    [8000u32, 11025, 16000, 22050, 32000, 44100, 48000].iter().position(|&r| r == rate).map(|i| i as u32)
}

/// The seam `run_tone` calls (same-line fold, before the SDnCTL reset). The tone has already powered the
/// path, unmuted the amps, driven GPIO/EAPD and bound the converters to `STREAM_TAG`; this sets the converter
/// format for the requested rate, builds the 4-entry ring and programs (but does not RUN) the stream.
pub(super) fn gate(base: u64, sd: u64, iss: u8, rings: &mut Rings, cad: u8, paths: &[Path], chan: &[u8], a: &mut Audit) -> bool {
    let want = REQ_RATE.swap(0, Ordering::AcqRel);
    if want == 0 || paths.is_empty() {
        return false;
    }
    let caps = rings.cmd(cad, paths[0].dac, VERB_GET_PARAMETER, PARAM_SUPPORTED_PCM, a).unwrap_or(0);
    let cap_ok = rate_cap_bit(want).map_or(false, |b| caps & (1 << b) != 0);
    let mut eff = want;
    let mut fmt = match (cap_ok, rate_bits(want)) { (true, Some(b)) => b | FMT_48K_16_STEREO, _ => { eff = 48_000; FMT_48K_16_STEREO } };
    let mut back = 0u32;
    for pass in 0..2 {
        for p in paths {
            let _ = rings.cmd16(cad, p.dac, VERB_SET_CONVERTER_FORMAT, fmt as u32, a);
        }
        back = rings.cmd(cad, paths[0].dac, VERB_GET_CONVERTER_FORMAT, 0, a).unwrap_or(0) & 0xFFFF;
        if back == fmt as u32 || fmt == FMT_48K_16_STEREO || pass == 1 {
            break;
        }
        eff = 48_000; // the codec rejected it: fall back to the always-supported 48 kHz and resample
        fmt = FMT_48K_16_STEREO;
    }
    if RING_ADDR.load(Ordering::Relaxed) == 0 {
        RING_ADDR.store(dma_alloc(RING_BYTES, 128), Ordering::Relaxed);
        BDL_ADDR.store(dma_alloc(ENTRIES * 16, BDL_ALIGN), Ordering::Relaxed);
    }
    let (ring, bdl) = (RING_ADDR.load(Ordering::Relaxed), BDL_ADDR.load(Ordering::Relaxed));
    if ring == 0 || bdl == 0 {
        serial_println!("[play] REFUSED reason=dma-alloc");
        return true;
    }
    for i in 0..ENTRIES {
        let e = bdl + (i as u64) * 16;
        let addr = bus_addr(ring) + (i * ENTRY_BYTES) as u64;
        unsafe {
            core::ptr::write_volatile(e as *mut u32, (addr & 0xFFFF_FFFF) as u32);
            core::ptr::write_volatile((e + 4) as *mut u32, (addr >> 32) as u32);
            core::ptr::write_volatile((e + 8) as *mut u32, ENTRY_BYTES as u32);
            core::ptr::write_volatile((e + 12) as *mut u32, 1); // IOC
        }
    }
    core::sync::atomic::fence(Ordering::SeqCst);
    // AUDIO7 (B313) M2: the ONE reset the tone also uses — stop, SRST, STS, flush, snoop, descriptor, codec re-bind
    // with the converter format = SDxFMT, and the M1 `run=<n> play pre:/post:/diff` lines.
    let rr = super::stream::rearm(rings, &super::stream::Params { base, sd, cad, bdl, bdl_bytes: ENTRIES * 16, buf: ring, buf_bytes: RING_BYTES,
        cbl: RING_BYTES as u32, lvi: (ENTRIES - 1) as u16, fmt, tag: STREAM_TAG, paths, chan }, "play", a);
    let mut s = ST.lock();
    s.armed = true; s.base = base; s.sd = sd; s.eff_rate = eff; s.resampled = eff != want; s.tag = STREAM_TAG; s.armed_ms = crate::arch::ms();
    // AUDIO8 (B329): the stream is the player's now (the amp stays held while it is open); the DAC out amp is muted
    // until RUN, then ramped (ring_pump), and ramped down before the stop (hw_stop).
    super::amp::to_play();
    super::amp::ramp_prep(rings, cad, paths, a);
    serial_println!("[play] arm sd={} iss={} want_rate={} eff_rate={} fmt={:#06x}(readback {:#06x}) pcmcaps={:#010x} ring={:#x} entries={}x{} cbl={}(readback {}) lvi={}(readback {}) ioc=1 poll=lpib",
        0, iss, want, eff, fmt, back, caps, ring, ENTRIES, ENTRY_BYTES, RING_BYTES, r32(base, sd + SD_CBL), ENTRIES - 1, r16(base, sd + SD_LVI));
    serial_println!("[play] rearm run={} dac_fmt_match={} tag_match={} sdfmt_rd={:#06x} stable={}", rr.run, rr.fmt_match as u8, rr.tag_match as u8, rr.sdfmt_rd, rr.stable as u8);
    true
}

/// Begin a stream of `rate` Hz / `channels` / `bits` source samples. Returns the EFFECTIVE codec rate
/// (equal to `rate`: a rate the codec does not run is refused, NLE4BKERNEL B896). The stream starts once `feed()` primes the ring.
/// SINKALL: called only by the ring-3 door's tick (`r3_tick`), i.e. for the mixer.
fn start(rate: u32, channels: u8, bits: u8) -> Result<u32, &'static str> {
    if !(8_000..=48_000).contains(&rate) { return Err("rate outside 8000..48000"); }
    if channels != 1 && channels != 2 { return Err("channels must be 1 or 2"); }
    if bits != 8 && bits != 16 { return Err("bits must be 8 or 16"); }
    stream_stop(); EPOCH.fetch_add(1, Ordering::AcqRel); // STRIAMETAL (B618): every stream `start` arms is a new epoch, so a ring-3 stream sees the kernel player take the output (file tail). LINE-NEUTRAL fold.
    *ST.lock() = { let mut s = St::new(); s.src_rate = rate; s.src_ch = channels as usize; s.src_bits = bits as usize; s };
    REQ_RATE.store(rate, Ordering::Release);
    TONE_NOW.store(true, Ordering::Relaxed);
    super::probe();
    TONE_NOW.store(false, Ordering::Relaxed);
    REQ_RATE.store(0, Ordering::Release);
    let s = ST.lock();
    if !s.armed {
        return Err("no speaker path / stream not armed");
    }
    if s.eff_rate != s.src_rate { return rate_refused(s); } ACTIVE.store(true, Ordering::Release); // NLE4BKERNEL (rmbp-ledger B896): a codec rate that is not the source's is refused by name (file tail). LINE-NEUTRAL append, before this comment.
    Ok(s.eff_rate)
}

/// Queue source-format PCM bytes. Returns the bytes accepted: all of them, or 0 when the ring's FIFO has no
/// room yet (retry on the next tick). Format conversion happens here; no rate conversion (`start` refuses src != eff).
fn feed(data: &[u8]) -> usize {
    let mut s = ST.lock();
    if !s.armed || s.ended || data.is_empty() { return 0; }
    let fin = s.src_ch * s.src_bits / 8;
    let nframes = (s.carry.len() + data.len()) / fin;
    let ratio = ((s.eff_rate + s.src_rate.max(1) - 1) / s.src_rate.max(1)) as usize; // AUDIO7 M3: ceil, not +1 (a 2x over-estimate at equal rates)
    if s.fifo.len() + nframes * ratio * 4 > FIFO_CAP { return 0; }
    let mut buf = core::mem::take(&mut s.carry);
    buf.extend_from_slice(data);
    debug_assert_eq!(s.src_rate, s.eff_rate); // NLE4BKERNEL (B896): `start` refused a stream whose codec rate is not its source's
    let mut i = 0;
    while i + fin <= buf.len() {
        let f = &buf[i..i + fin];
        let (l, r) = match (s.src_bits, s.src_ch) {
            (8, 1) => { let v = ((f[0] as i16) - 128) << 8; (v, v) }
            (8, _) => (((f[0] as i16) - 128) << 8, ((f[1] as i16) - 128) << 8),
            (_, 1) => { let v = i16::from_le_bytes([f[0], f[1]]); (v, v) }
            _ => (i16::from_le_bytes([f[0], f[1]]), i16::from_le_bytes([f[2], f[3]])),
        };
        s.in_frames += 1; // global input frame count; ONE out frame per in frame (NLE4BKERNEL B896: the nearest-sample loop
        // here was dead — this stream's one client, the mixer, opens 48 kHz and `gate` falls back to 48 kHz, so src == eff on
        // every live stream; it is deleted and `start` refuses a mismatch by name)
        let (lb, rb) = (l.to_le_bytes(), r.to_le_bytes());
        s.fifo.extend([lb[0], lb[1], rb[0], rb[1]]);
        s.out_n += 1;
        // (a rate converter for a native-rate master is MIXNATIVE's, owed: handlers.md §5 NLE4b)
        i += fin;
    }
    s.carry = buf[i..].to_vec();
    data.len()
}

/// The producer has no more bytes: the ring drains to silence and the stream stops itself.
fn finish() { ST.lock().ended = true; }

/// The PLAYER's stop (idempotent): its mixer source closes now, and the WAV / coded play state goes with it. The HDA
/// stream is the mixer's and is left alone (SINKALL: the stop split — a re-armed output never ends a play).
pub fn stop() {
    let _ = src_close();
    PAUSED.store(false, Ordering::Release);
    PLAY_LIVE.store(false, Ordering::Release);
    *WAV.lock() = None; *CODED.lock() = None;
}

/// SINKALL: the HDA STREAM's stop (idempotent) — its one client is the mixer's door (`start`, `r3_end`, `r3_tick`).
fn stream_stop() {
    {
        let mut s = ST.lock();
        if s.armed { hw_stop(&mut s); }
        s.armed = false; s.running = false; s.done = true;
    }
    super::amp::amp_release(super::amp::PLAY); // AUDIO8 (B329): idempotent — a stop with nothing armed still closes the owner bit
    ACTIVE.store(false, Ordering::Release);
}

fn hw_stop(s: &mut St) {
    let (b, sd) = (s.base, s.sd);
    super::amp::ramp_svc(false); // AUDIO8 (B329) M2: down and muted before RUN clears
    w8(b, sd + SD_CTL, 0);
    wait_us(10_000, || r8(b, sd + SD_CTL) & SDCTL_RUN as u8 == 0);
    w8(b, sd + SD_CTL, SDCTL_SRST as u8);
    wait_us(10_000, || r8(b, sd + SD_CTL) & SDCTL_SRST as u8 != 0);
    w8(b, sd + SD_CTL, 0);
    wait_us(10_000, || r8(b, sd + SD_CTL) & SDCTL_SRST as u8 == 0);
    w8(b, sd + SD_STS, SDSTS_BCIS | SDSTS_FIFOE | SDSTS_DESE);
    super::amp::amp_release(super::amp::PLAY); // AUDIO8 (B329) M1: the last close starts the amp's idle hold-off
}

fn refill(s: &mut St, i: usize, prefill: bool) {
    let ring = RING_ADDR.load(Ordering::Relaxed);
    let dst = (ring + (i * ENTRY_BYTES) as u64) as *mut u8;
    let n = s.fifo.len().min(ENTRY_BYTES) & !3;
    for k in 0..n { unsafe { core::ptr::write_volatile(dst.add(k), s.fifo.pop_front().unwrap_or(0)); } }
    unsafe { core::ptr::write_bytes(dst.add(n), 0, ENTRY_BYTES - n); }
    core::sync::atomic::fence(Ordering::SeqCst);
    super::stream::flush(dst as u64, ENTRY_BYTES); // AUDIO7 M2: the entry reaches memory before the DMA can fetch it
    if n == 0 && s.ended { s.silent += 1; } else if n < ENTRY_BYTES && !s.ended && !prefill { s.underruns += 1; }
}

fn ring_pump(s: &mut St) {
    if !s.armed || s.done { return; } // SINKALL: the Player's pause holds its mixer source; the stream keeps running
    let (b, sd) = (s.base, s.sd);
    if !s.running {
        // AUDIO7 M3: start once a whole ring is queued, OR the producer is done, OR another chunk could not fit.
        if s.fifo.len() < RING_BYTES && !s.ended && s.fifo.len() + ENTRY_BYTES <= FIFO_CAP { return; }
        for i in 0..ENTRIES { refill(s, i, true); }
        s.level = rms(RING_ADDR.load(Ordering::Relaxed), ENTRY_BYTES);
        s.prev_cur = 0;
        s.lpib0 = r32(b, sd + SD_LPIB);
        s.lpib_last = s.lpib0;
        let (ctl, on) = super::stream::run(b, sd, s.tag);
        super::amp::ramp_svc(true); // AUDIO8 (B329) M2
        s.run_bit = on; s.run_ms = crate::arch::ms(); s.moved_ms = s.run_ms; s.next_print = s.run_ms + 100; s.pass_ms = s.run_ms;
        serial_println!("[play] run ctl={:#08x} run_bit={} lpib0={} level={} fifo={}", ctl, on as u8, s.lpib0, s.level, s.fifo.len());
        s.running = true;
        return;
    }
    track(s);
    let sts = r8(b, sd + SD_STS);
    if sts & (SDSTS_BCIS | SDSTS_FIFOE | SDSTS_DESE) != 0 {
        if sts & (SDSTS_FIFOE | SDSTS_DESE) != 0 { s.err += 1; }
        w8(b, sd + SD_STS, SDSTS_BCIS | SDSTS_FIFOE | SDSTS_DESE);
    }
    let cur = (r32(b, sd + SD_LPIB) as usize / ENTRY_BYTES) % ENTRIES;
    let mut guard = 0;
    while s.prev_cur != cur && guard < ENTRIES {
        let j = s.prev_cur;
        refill(s, j, false);
        s.prev_cur = (j + 1) % ENTRIES;
        s.completed += 1;
        guard += 1;
    }
    if s.silent >= ENTRIES as u32 {
        hw_stop(s);
        s.running = false; s.done = true;
    }
}

// ── WAV ──────────────────────────────────────────────────────────────────────────────────────────

fn le16(b: &[u8], o: usize) -> u32 { u16::from_le_bytes([b[o], b[o + 1]]) as u32 }
fn le32(b: &[u8], o: usize) -> u32 { u32::from_le_bytes([b[o], b[o + 1], b[o + 2], b[o + 3]]) }

fn parse(mt: &Actor, path: &str) -> Result<Wav, String> {
    let size = mt.stat(path).map_err(|e| String::from(mt.why(path, &e)))?.size;
    let h = mt.read(path, 0, 12).map_err(|e| alloc::format!("read: {:?}", e))?;
    if h.len() < 12 || &h[0..4] != b"RIFF" || &h[8..12] != b"WAVE" { return Err(String::from("not a RIFF/WAVE file")); }
    let (mut off, mut fmt): (u64, Option<(u32, u32, u32, u32)>) = (12, None);
    while off + 8 <= size {
        let c = mt.read(path, off, 8).map_err(|e| alloc::format!("read: {:?}", e))?;
        if c.len() < 8 { break; }
        let len = le32(&c, 4) as u64;
        if &c[0..4] == b"fmt " {
            let f = mt.read(path, off + 8, 16).map_err(|e| alloc::format!("read: {:?}", e))?;
            if f.len() < 16 { return Err(String::from("short fmt chunk")); }
            fmt = Some((le16(&f, 0), le16(&f, 2), le32(&f, 4), le16(&f, 14)));
        } else if &c[0..4] == b"data" {
            let (tag, ch, rate, bits) = fmt.ok_or_else(|| String::from("data before fmt"))?;
            if tag != 1 { return Err(alloc::format!("not PCM (format tag {})", tag)); }
            if bits != 8 && bits != 16 { return Err(alloc::format!("{}-bit PCM unsupported (8/16 only)", bits)); }
            if ch != 1 && ch != 2 { return Err(alloc::format!("{} channels unsupported (1/2 only)", ch)); }
            if !(8_000..=48_000).contains(&rate) { return Err(alloc::format!("{} Hz unsupported (8000..48000)", rate)); }
            let data_off = off + 8;
            let data_len = len.min(size.saturating_sub(data_off));
            let fin = (ch * bits / 8) as u64;
            let frames = (8192 * rate as u64 / 48_000).max(64);
            return Ok(Wav { path: String::from(path), rate, ch: ch as usize, bits: bits as usize, data_off,
                            data_len: data_len / fin * fin, pos: 0, chunk: (frames * fin) as usize, fed_end: false, start: 0 });
        }
        off += 8 + len + (len & 1);
    }
    Err(String::from("no data chunk"))
}

/// Open `path` for play: a fresh `play-dec` job (PLAYSTARTGAP B805: EVERY play — a PCM WAV read, a coded file decoded —
/// opens there; the RIFF parse and every file read run on that job, never on the caller or the service pass). The
/// source is armed by `dec_pump` once the job has the facts; a refusal is printed there.
pub fn open_wav(path: &str) -> Result<(), String> {
    dec_open(Actor::at_glass()?, path)
}

/// The WAV play's verdict, judged on its mixer source's final account (SINKALL): every frame written, played out by
/// `sink`, no underrun.
fn report(p: &crate::audio::mixer::Played, sink: &str) {
    let w = WAV.lock().take();
    let Some(w) = w else { return };
    let frames = p.written;
    let want = (w.data_len - w.start) / (w.ch * w.bits / 8) as u64; // PLAYER (B419): a seek starts the stream at `start`
    let ms = frames * 1000 / w.rate as u64;
    let ok = frames == want && p.underruns == 0 && p.drained;
    serial_println!("[play] done source=player sink={} written={} played={} underruns={} drained={}", sink, p.written, p.played, p.underruns, p.drained as u8);
    serial_println!(":: PLAYWAV: path={} rate={} frames={} played={} done={} -> {} :: ch={} bits={} secs={}.{} under={} sink={} ::", w.path, w.rate, frames, p.played, p.drained as u8, if ok { "PASS" } else { "FAIL" }, w.ch, w.bits, ms / 1000, (ms % 1000) / 100, p.underruns, sink);
}

/// The service tick (folded at the top of `probe_after_root`): latched opens, file pump, ring refill.
pub fn service() {
    super::amp::tick(); // AUDIO8 (B329) M1: the amp's idle hold-off (idle cost: one atomic load)
    if ALERT.load(Ordering::Acquire) { alert_play(); } if ALERT_SRC.load(Ordering::Acquire) != 0 { alert_poll(); } // NOTIFYPANE (B435): a latched alert sound (idle cost: one atomic load); SINKALL: the sounding alert's source closed once drained
    if TQ_LIVE.load(Ordering::Acquire) { tq_tick(); } if R3_LIVE.load(Ordering::Acquire) { r3_tick(); } // STRIAMETAL (B618): the ring-3 stream's arm and its owner's reap (idle cost: one atomic load; file tail; LINE-NEUTRAL append, code before this comment). DECJOBHANG M3: `tests play`'s queue (idle cost: one atomic load)
    if !ACTIVE.load(Ordering::Acquire) && !PLAY_LIVE.load(Ordering::Acquire) { return; }
    if let Some(p) = PENDING.try_lock().and_then(|mut g| g.take()) { let _ = open_wav(&p); }
    coded_pump(); play_poll(); // PLAYSTARTGAP (B805): `wav_pump`'s file read is `play-dec`'s now (`wav_job`): this pass never reads a file
    let fin = { let Some(mut s) = ST.try_lock() else { return }; ring_pump(&mut s); s.done && s.armed };
    if fin {
        let mut s = ST.lock();
        s.armed = false;
        ACTIVE.store(false, Ordering::Release);
    }
}

/// Quarry: latch a `.WAV` open for the next tick (click-router stack depth).
pub fn request_open(path: &str) { *PENDING.lock() = Some(String::from(path)); PLAY_LIVE.store(true, Ordering::Release); }

/// `play <path.wav>` / `play stop`. `path` is the cwd-resolved argument.
pub fn shell_verb(args: &[&str], path: &str, console: &mut crate::console::Console) {
    match args.first().copied() {
        None => console.println("usage: play <file: wav flac ogg opus mp3 aac m4a aiff> | play stop"),
        Some("stop") => { let q = { let mut t = TQ.lock(); let n = t.len(); t.clear(); n }; stop(); dec_stop(); console.println(&alloc::format!("play: stopped (tests queue dropped {})", q)); } // DECJOBHANG M3: stop ends the `tests play` queue too
        Some(a) => { let who = match Actor::for_line() { Ok(w) => w, Err(w) => { console.println(&alloc::format!("play: {}: {} (-EACCES)", path, w.clause())); return; } }; let path = &resolve(&who, a, path); if who.stat(path).is_err() { serial_println!(":: PLAYWAV: path={} reason=no such file (not in the cwd, not in system/test-f) -> REFUSED ::", path); console.println(&alloc::format!("play: {}: no such file", path)); return; } match dec_open(who, path) { // SOUNDOPENERS (B500) M2: a bare name the cwd lacks is looked up in system/test-f; a missing file is refused before a decoder job
            Ok(()) => console.println(&alloc::format!("play: {} — streaming (watch the serial for :: PLAYWAV ::)", path)),
            Err(r) => console.println(&alloc::format!("play: {}: {}", path, r)),
        } }
    }
}

// ── `tests playwav` — a generated 2 s 440 Hz stereo WAV, played, then unlinked ────────────────────

fn synth_wav() -> Vec<u8> {
    const N: usize = 96_000;
    let mut v: Vec<u8> = Vec::with_capacity(44 + N * 4);
    v.extend_from_slice(b"RIFF"); v.extend_from_slice(&((36 + N * 4) as u32).to_le_bytes()); v.extend_from_slice(b"WAVEfmt ");
    v.extend_from_slice(&16u32.to_le_bytes()); v.extend_from_slice(&1u16.to_le_bytes()); v.extend_from_slice(&2u16.to_le_bytes());
    v.extend_from_slice(&48_000u32.to_le_bytes()); v.extend_from_slice(&192_000u32.to_le_bytes());
    v.extend_from_slice(&4u16.to_le_bytes()); v.extend_from_slice(&16u16.to_le_bytes());
    v.extend_from_slice(b"data"); v.extend_from_slice(&((N * 4) as u32).to_le_bytes());
    const H: i64 = 32_768; // half a cycle, Bhaskara sine: 16u/(5H^2-4u), u = h(H-h)
    for n in 0..N {
        let ph = ((n as u64 * 440 * 65_536 / 48_000) % 65_536) as i64;
        let (h, neg) = if ph < H { (ph, false) } else { (ph - H, true) };
        let u = h * (H - h);
        let mut s = 16 * u * 8192 / (5 * H * H - 4 * u);
        let edge = n.min(N - 1 - n) as i64; // 20 ms linear fade at both ends
        if edge < 960 { s = s * edge / 960; }
        let sv: i64 = if neg { -s } else { s };
        let b = (sv as i16).to_le_bytes();
        v.extend_from_slice(&[b[0], b[1], b[0], b[1]]);
    }
    v
}

/// The PLAYWAV fixture (`synth_wav`) written as `TEST.WAV` inside the fixture's own fresh folder `PLAYFX` in the first
/// writable of the user's home, /home, /; None when none takes it. `fixture_drop` removes it and the folder.
/// FIXTURESAFE (SR10275): an exclusive create in a folder the fixture made (`fs::fixture::Fx`); a person's own
/// `TEST.WAV` is never replaced or unlinked (before, it was overwritten, and unlinked when the write failed).
pub fn fixture_file() -> Option<(crate::fs::fixture::Fx, String)> {
    let mut cands: Vec<String> = Vec::new();
    #[cfg(feature = "login")]
    {
        let mut b = [0u8; crate::fs::users::NAME_MAX];
        if let Some(n) = crate::fs::users::whoami(&mut b) {
            if let Ok(name) = core::str::from_utf8(&b[..n]) { cands.push(alloc::format!("/home/{}", name)); }
        }
    }
    cands.push(String::from("/home"));
    cands.push(String::from("/"));
    let wav = synth_wav();
    let mt = crate::shell::vfs_mount_table();
    for c in cands.iter() {
        let Ok(mut fx) = crate::fs::fixture::Fx::open(&mt, c, "PLAYFX") else { continue };
        if let Some(p) = fx.file(&mt, "TEST.WAV", &wav) {
            return Some((fx, p));
        }
        let _ = fx.close(&mt);
    }
    None
}

/// Remove a `fixture_file` (the file and its folder, only as made).
pub fn fixture_drop(fx: crate::fs::fixture::Fx) {
    let _ = fx.close(&crate::shell::vfs_mount_table());
}

/// `tests playwav`.
pub fn selftest() {
    let mt = crate::shell::vfs_mount_table();
    let Some((fx, path)) = fixture_file() else {
        if let Some(k) = crate::fs::vfs::home_unwritable(&mt, "/home") { serial_println!(":: PLAYWAV: path=- -> SKIP reason=home-not-writable({}) ::", k); } else { serial_println!(":: PLAYWAV: path=- reason=no-writable-path -> FAIL ::"); } // QEMUSKIP (B613): a home the volume refuses is SKIP, never FAIL
        return;
    };
    // AUDIO7 M4 / SINKALL: the completion is the source's drain (`report` from `play_poll`), not a wall clock. The loop
    // ends on that, or on a STALL (`play_stalled`: frames written, none played for 2 s). No codec = SKIP.
    let path = &path;
    match open_wav(path) {
        Ok(()) => {
            let mut stalled = false;
            while busy() {
                service();
                if play_stalled() { stalled = true; break; }
                delay_us(2_000);
            }
            if stalled {
                let (w, pl) = play_counts();
                stop_all(); // PLAYSTARTGAP (B805): the WAV's read job ends too
                serial_println!(":: PLAYWAV: path={} reason=stalled written={} played={} sink={} -> FAIL ::", path, w, pl, crate::audio::mixer::output().unwrap_or("none"));
            }
        }
        Err(r) => serial_println!(":: PLAYWAV: path={} reason=no-codec ({}) -> SKIP ::", path, r),
    }
    fixture_drop(fx);
}

// ── AUDIO7 (B313) M3 — the play witness ──────────────────────────────────────────────────────────────

/// RMS of the interleaved 16-bit samples in `[p, p + bytes)`, CPU view (integer square root).
fn rms(p: u64, bytes: usize) -> u32 {
    if p == 0 { return 0; }
    let n = bytes / 2;
    let mut acc: u64 = 0;
    for i in 0..n {
        let v = unsafe { core::ptr::read_volatile((p + (i * 2) as u64) as *const i16) } as i64;
        acc += (v * v) as u64;
    }
    let mean = if n == 0 { 0 } else { acc / n as u64 };
    let (mut x, mut y) = (mean, (mean + 1) / 2);
    if mean < 2 { return mean as u32; }
    while y < x { x = y; y = (x + mean / x) / 2; }
    x as u32
}

/// LPIB while running: printed every 100 ms for the first second, then every second; the one-shot witness
/// line once 300 ms have passed. `moved_ms` is the last time LPIB changed (the stall guard reads it).
fn track(s: &mut St) {
    let (b, sd) = (s.base, s.sd);
    let now = crate::arch::ms();
    let l = r32(b, sd + SD_LPIB);
    if l != s.lpib_last { s.lpib_moved = true; s.lpib_last = l; s.moved_ms = now; }
    gap_note(s, now);
    if now >= s.next_print {
        let el = now.saturating_sub(s.run_ms);
        serial_println!("[play] t={} lpib={} sts={:#04x} ctl={:#04x} completed={} fifo={} under={}", el, l, r8(b, sd + SD_STS), r8(b, sd + SD_CTL), s.completed, s.fifo.len(), s.underruns);
        s.next_print = now + if el < 1000 { 100 } else { 1000 };
    }
    if !s.witnessed && now.saturating_sub(s.run_ms) >= 300 {
        s.witnessed = true;
        let r = super::stream::last();
        serial_println!("[play] run={} lpib={} lpib0={} lpib_now={} tag={} dac_fmt={} level={}", s.run_bit as u8, s.lpib_moved as u8, s.lpib0, l, r.tag_match as u8, r.fmt_match as u8, s.level);
    }
}

/// PLAYSTARTGAP (B805): the interval since the last pass that tracked this stream, kept as the start gap while the
/// stream is in its first 1000 ms (the window where a play's start used to read its file on this pass).
fn gap_note(s: &mut St, now: u64) {
    if now.saturating_sub(s.run_ms) <= 1000 { s.gap_max = s.gap_max.max(now.saturating_sub(s.pass_ms)); }
    s.pass_ms = now;
}

/// PLAYSTARTGAP (B805): the HDA stream's start gap — the longest interval between two service passes in its first
/// second after RUN (`gap_note`); None before a RUN, or while the stream is busy this instant.
pub fn start_gap_ms() -> Option<u64> {
    let s = ST.try_lock()?;
    if s.run_ms == 0 { return None; }
    Some(s.gap_max)
}

// ── AUDIOCODEC (SR30) M5 — `play <any file>`: audio_core sniffs and decodes, `feed()` takes the 16-bit PCM ──────
// Reached from `open_wav` when the WAV parse refuses a file (any non-RIFF file, and WAVs it does not take: 24/32-bit,
// float, EXTENSIBLE, > 2 channels). Integer only on this side: the decoder hands out left-justified i32, the pump
// downmixes to <= 2 channels with Q15 weights and decimates by an integer step to <= 48 kHz (88.2/96 kHz -> 2:1).
// FLAC, WAV/AIFF and Opus (the fixed-point decoder) are integer inside too; MP3, AAC and Vorbis run on the
// kernel target's soft-float (x86_64-unaos.json: +soft-float) — measured realtime on metal is owed.

/// audio_core's byte source over the VFS: forward reads of at most 32 KiB.
struct VfsSrc { who: Actor, path: String, off: u64 }
impl audio_core::Read for VfsSrc {
    fn read(&mut self, buf: &mut [u8]) -> audio_core::Result<usize> {
        let want = buf.len().min(32 * 1024);
        match self.who.read(&self.path, self.off, want) {
            Ok(d) => { let n = d.len().min(want); buf[..n].copy_from_slice(&d[..n]); self.off += n as u64; Ok(n) }
            Err(_) => Err(audio_core::Error::Invalid("vfs read")),
        }
    }
    fn seek(&mut self, off: u64) -> audio_core::Result<bool> { self.off = off; Ok(true) } // SEEKTABLE (B433): a VFS file is random-access
    fn len(&self) -> Option<u64> { self.who.stat(&self.path).ok().map(|s| s.size) }
}

// MP3HANG (rmbp B373): the coded player's state, its decode and its verdict live at the file TAIL (`dec_*`):
// the decoder runs on its own `play-dec` task, never on the caller of `open_wav`/`service()` (flight 23: the
// render task, 32 KiB, run off its stack by a 92.5 KiB `Decoder::open` frame). These two keep their names
// (PLAYSTARTGAP B805: `open_coded` went — `open_wav` opens every play through `dec_open`).
fn coded_pump() { dec_pump() }
fn coded_report(p: &crate::audio::mixer::Played, sink: &str) { dec_report(p, sink) }

/// `tests play [fmt]` (and `tests playflac` … through `crate::tests::arg()`): play `TEST.<EXT>` from the user's home,
/// /home or / for each format; a format with no such file SKIPs. The completion is the ring's drain, as in `tests playwav`.
pub fn selftest_codecs() {
    const FMTS: [(&str, &str); 8] = [("wav", "WAV"), ("flac", "FLAC"), ("opus", "OPUS"), ("vorbis", "OGG"), ("mp3", "MP3"), ("aac", "AAC"), ("m4a", "M4A"), ("aiff", "AIF")];
    let t0 = tms(); // DECJOBHANG M3: the shell's time inside this verb (DECJOB shell_blocked_ms)
    let want = crate::tests::arg();
    let mt = crate::shell::vfs_mount_table();
    for (fmt, ext) in FMTS {
        if let Some(w) = want.as_deref() { if w != fmt && !w.eq_ignore_ascii_case(ext) { continue; } }
        let mut cands: Vec<String> = Vec::new();
        #[cfg(feature = "login")]
        {
            let mut b = [0u8; crate::fs::users::NAME_MAX];
            if let Some(n) = crate::fs::users::whoami(&mut b) {
                if let Ok(name) = core::str::from_utf8(&b[..n]) { cands.push(alloc::format!("/home/{}/TEST.{}", name, ext)); }
            }
        }
        cands.push(alloc::format!("/home/TEST.{}", ext));
        if let Some(p) = crate::fs::volumes::testf_find(&mt, &alloc::format!("TEST.{}", ext)) { cands.push(p); } // VOLUMES (B366) M3: system/test-f after /home
        cands.push(alloc::format!("/TEST.{}", ext));
        let Some(path) = cands.into_iter().find(|c| mt.stat(c).is_ok()) else {
            serial_println!(":: PLAYCODEC: fmt={} path=- reason=no-file (put TEST.{} in /home, /system/test-f or /) -> SKIP ::", fmt, ext);
            continue;
        };
        TQ.lock().push_back((fmt, path)); // DECJOBHANG M3: queued; the service tick plays them, the shell returns now
    }
    tq_arm(t0);
}

// ── MP3HANG (rmbp-ledger B373) — the coded player's decode on its OWN task ──────────────────────────────────────
// Flight 23 (image 16): `tests play mp3` → `:: TESTS: run play ::` → nothing on the wire for 18 minutes, keys dead,
// the glass alive. Read and measured (docs/dev/evidence/rmbp-1005/mp3hang.md): `tests` dispatches on the x86 RENDER
// task (32 KiB, `RENDER_PATH_STACK_SIZE`), and `audio_core::Decoder::open` was a 92504-byte frame on this target —
// its inline stack probes zeroed a qword every 4 KiB through the guard into the heap below, and the MP3 arm then
// wrote a 16 KiB decoder there. audio_core's frames are bounded at the source now (M1, the shared core); this is the
// kernel half: NO caller of `open_wav`/`service()` — the render task, a Quarry click, the shell — ever runs a codec
// again. The decoder lives on `play-dec`, a task with a sized stack, and hands 16-bit PCM through a BOUNDED queue
// that `service()` drains into `feed()`. `service()` never waits on it: it reads the decoder's heartbeat, and a
// silence longer than `DEC_STALL_MS` is named on the wire (`[play] mp3 stall stage=… frame=… ms=…`) and ends the play.

/// `play-dec`'s usable stack. Measured, not guessed (`-Z emit-stack-sizes`, x86_64-unaos.json, after M1): the
/// deepest decoder chain is Opus's open (`OggOpus::new` 9352 + `ChannelState::new` 4232 + the open/arm frames,
/// under 16 KiB); MP3's is under 8 KiB (`decode_frame` 5384). The VFS read under `VfsSrc` runs the same chain the
/// 32 KiB render task runs today (RENDSTACK measured that task at 15600 high). 64 KiB = the two plus margin;
/// `[play] dec stack high=` reports the real high-water of every play, so the next flight checks the number.
const DEC_STACK: usize = 160 * 1024; // AUDIOCORE (B396) measured every audio_core open/new under 8 KiB (worst 6040 B) and derived 64 KiB; the SEAT keeps DECJOBHANG's 160 KiB for THIS flight (the kernel's own share of the chain is an estimate) — the flight's `[play] dec exit … stack high=` re-derives it, one line.
/// A decoder that has not advanced in this long while it holds the CPU-side stages (demux/frame/synth) is stalled.
const DEC_STALL_MS: u64 = 2_000;
/// The PCM queue between `play-dec` and `feed()`: at most this many bytes decoded ahead (~0.7 s at 48 kHz stereo).
const DEC_QUEUE: usize = 128 * 1024;
/// `[play] <codec> frames=` every this many decoder calls (each call is up to 4096 source frames).
const DEC_PRINT_EVERY: u32 = 4;
/// `play-dec` gives up waiting for a consumer that stopped draining (a `play stop`, a stalled ring) after this long.
const DEC_ORPHAN_MS: u64 = 10_000;

const STAGE_IDLE: u8 = 0;
const STAGE_DEMUX: u8 = 1; // `Decoder::open`: container + header parse
const STAGE_ARM: u8 = 2; // opened; waiting for `service()` to arm the stream and print `[play] open`
const STAGE_FRAME: u8 = 3; // inside `next_i32` (the codec's frame decode, synthesis included)
const STAGE_SYNTH: u8 = 4; // our side: downmix / decimate / pack to 16-bit
const STAGE_DMA: u8 = 5; // the queue is full: waiting on the ring to drain (not a decoder stall)
const STAGE_DONE: u8 = 6;
const STAGE_QUEUED: u8 = 7; // DECJOBHANG (B386): spawned, its first instruction not yet run
const STAGE_READ: u8 = 8; // PLAYSTARTGAP (B805): a PCM WAV's chunk read (`wav_job`), off the service pass

fn stage_name(s: u8) -> &'static str {
    match s { STAGE_QUEUED => "queued", STAGE_DEMUX => "demux", STAGE_ARM => "arm", STAGE_FRAME => "frame", STAGE_SYNTH => "synth", STAGE_DMA => "dma", STAGE_DONE => "done", STAGE_READ => "read", _ => "idle" }
}

static DEC_STAGE: core::sync::atomic::AtomicU8 = core::sync::atomic::AtomicU8::new(STAGE_IDLE);
static DEC_BEAT_MS: AtomicU64 = AtomicU64::new(0);
static DEC_CALLS: AtomicU64 = AtomicU64::new(0);
static DEC_LIVE: AtomicBool = AtomicBool::new(false);
static DEC_ABORT: AtomicBool = AtomicBool::new(false);
static DEC_ARMED: AtomicBool = AtomicBool::new(false);
static DEC_GEN: AtomicU32 = AtomicU32::new(0);
/// The last coded play's guard facts, for `tests play`'s MP3GUARD line: (stall stage or 0, heartbeat lines, stack high).
static DEC_STALL: core::sync::atomic::AtomicU8 = core::sync::atomic::AtomicU8::new(0);
static DEC_BEATS: AtomicU32 = AtomicU32::new(0);
static DEC_HIGH: AtomicU64 = AtomicU64::new(0);

/// What `play-dec` hands across (under one lock, held only for a copy).
struct DecOut {
    jid: u32,
    /// Who plays (QUARRYPRINCIPAL C4, SR10298): every read of the job is this principal's.
    who: Actor,
    path: String,
    info: Option<audio_core::Info>,
    open_err: Option<String>,
    wav_reason: String,
    out_ch: usize, step: usize,
    pcm: VecDeque<u8>,
    decoded: u64, fed: u64, eos: bool, err: Option<audio_core::Error>,
    /// `dec_pump` has armed (or refused) this play — it is never armed twice.
    consumed: bool,
    /// SINKALL: the sound is a video's (`vplay`'s demuxer share): the mixer source is named `video`.
    video: bool,
    /// PLAYSTARTGAP (B805): a PCM WAV's facts as `play-dec` parsed them — the job READS its data, never decodes it;
    /// `dec_pump` takes them to arm the source (`wav_arm`).
    wav: Option<Wav>,
}
static DEC_OUT: crate::sync::Mutex<Option<DecOut>> = crate::sync::Mutex::new(None);

/// The service side's view of the current coded play.
struct Coded { path: String, info: audio_core::Info, step: usize, armed: bool, fed_end: bool, open_ms: u64 }
static CODED: crate::sync::Mutex<Option<Coded>> = crate::sync::Mutex::new(None);

/// `open_wav`: hand `path` to a fresh `play-dec` task. Returns at once; the source is armed by `dec_pump` once the
/// job has read the headers (a WAV's RIFF parse or the decoder's open). One job at a time: a live (or wedged) one
/// refuses the next open, by name (the Player's `open_player` / `seek_to` supersede it first).
fn dec_open(who: Actor, path: &str) -> Result<(), String> {
    if DEC_LIVE.load(Ordering::Acquire) {
        let st = stage_name(DEC_STAGE.load(Ordering::Acquire));
        serial_println!(":: PLAYWAV: path={} reason=decoder busy (stage={}) -> REFUSED ::", path, st);
        return Err(alloc::format!("decoder busy (stage={})", st));
    }
    stop();
    let jid = DEC_GEN.fetch_add(1, Ordering::AcqRel).wrapping_add(1);
    *DEC_OUT.lock() = Some(DecOut { jid, who, path: String::from(path), info: None, open_err: None, wav_reason: String::new(), out_ch: 1, step: 1,
                                    pcm: VecDeque::new(), decoded: 0, fed: 0, eos: false, err: None, consumed: false, video: false, wav: None });
    *CODED.lock() = None;
    DEC_ABORT.store(false, Ordering::Release);
    DEC_ARMED.store(false, Ordering::Release);
    DEC_CALLS.store(0, Ordering::Release);
    DEC_STALL.store(0, Ordering::Release);
    DEC_BEATS.store(0, Ordering::Release);
    DEC_HIGH.store(0, Ordering::Release);
    DEC_STAGE.store(STAGE_QUEUED, Ordering::Release); // DECJOBHANG M2: the guard's clock starts at the task's first beat
    DEC_BEAT_MS.store(tms(), Ordering::Release);
    DEC_SPAWN_MS.store(tms(), Ordering::Release);
    DEC_LIVE.store(true, Ordering::Release);
    let (cpu, on) = dec_cpu();
    dj_spawned(on == "worker", jid); DEC_CPU.store(if cpu == crate::arch::sched::CPU_AUTO { u32::MAX } else { cpu as u32 }, Ordering::Release);
    serial_println!("[play] dec spawn path={} jid={} stack={} cpu={} on={}", path, jid, DEC_STACK, if cpu == crate::arch::sched::CPU_AUTO { -1 } else { cpu as i64 }, on);
    crate::arch::sched::spawn_stack("play-dec", dec_task, jid as usize, cpu, crate::arch::sched::PRIO_NORMAL, DEC_STACK);
    PLAY_LIVE.store(true, Ordering::Release);
    Ok(())
}

fn dec_beat(stage: u8) {
    DEC_STAGE.store(stage, Ordering::Release);
    DEC_BEAT_MS.store(tms(), Ordering::Release);
}

/// The `play-dec` task. Everything that can run long or deep — the container parse, every frame decode, the
/// downmix — runs here, in bounded steps (one `next_i32` call of at most 4096 frames), with a heartbeat between.
fn dec_task(arg: usize) {
    use audio_core::AudioDecoder;
    let jid = arg as u32; #[cfg(target_arch = "x86_64")] DEC_TID.store(crate::sync::here_tid(), Ordering::Release); // LOCKREG (B414): the decoder's task id, so an abort can NAME what it holds and waits on
    let mine = || dec_mine(jid);
    let paint = dec_stack_paint();
    let (path, who) = match DEC_OUT.lock().as_ref() { Some(o) if o.jid == jid => (o.path.clone(), o.who.again()), _ => { dec_exit(jid, paint, "superseded"); return; } };
    dec_ran(jid);
    dec_beat(STAGE_DEMUX);
    // PLAYSTARTGAP (B805): a PCM RIFF is READ here (`wav_job`), never on the service pass; anything else is decoded
    let wav_reason = match parse(&who, &path) { Ok(w) => { wav_job(&who, jid, paint, &path, w); return; } Err(r) => r };
    if let Some(o) = DEC_OUT.lock().as_mut().filter(|o| o.jid == jid) { o.wav_reason = wav_reason; }
    #[cfg(all(feature = "wc", feature = "videoplayer"))]
    let shared = crate::video::vplay::shared_audio(&path).map(audio_core::Decoder::from_source); // VPLAYAUDIO (B475): the live picture job's Demuxer share — one read, one parse — through audio_core::container::open_demuxed
    #[cfg(not(all(feature = "wc", feature = "videoplayer")))]
    let shared: Option<audio_core::Decoder> = None;
    let video = shared.is_some(); // SINKALL: the video player's sound is the mixer source `video`, a file's is `player`
    let opened = match shared { Some(d) => Ok(d), None => audio_core::Decoder::open(alloc::boxed::Box::new(VfsSrc { who: who.again(), path: path.clone(), off: 0 })) };
    #[cfg(all(feature = "wc", feature = "videoplayer"))]
    let (opened, video) = match opened { // VIDEOPLAYER (B434) / VPLAYAUDIO (B475): a Matroska file with no picture job, through the same open_demuxed
        Ok(d) => (Ok(d), video),
        Err(e) => match crate::video::vplay::container_audio(&who, &path).map(audio_core::Decoder::from_source) { Some(d) => (Ok(d), true), None => (Err(e), video) },
    };
    let mut dec = match opened {
        Ok(d) => d,
        Err(e) => {
            if let Some(o) = DEC_OUT.lock().as_mut().filter(|o| o.jid == jid) { o.open_err = Some(alloc::format!("{}; audio_core: {:?}", o.wav_reason, e)); }
            dec_exit(jid, paint, "open-refused");
            return;
        }
    };
    let info = dec.info();
    route_line(&who, &path, &info); // SOUNDOPENERS (B500) M2: the core that opened it, named
    let step = (info.rate as usize).div_ceil(48_000).max(1);
    let out_ch = if info.channels >= 2 { 2 } else { 1 };
    if let Some(o) = DEC_OUT.lock().as_mut().filter(|o| o.jid == jid) { o.info = Some(info); o.step = step; o.out_ch = out_ch; o.video = video; }
    // `[play] open` is printed by `dec_pump` when it arms the stream: no frame is decoded before it is on the wire.
    dec_beat(STAGE_ARM);
    if !dec_armed_wait(jid, paint) { return; }
    let ch = info.channels as usize;
    let mut buf: Vec<i32> = alloc::vec![0; 4096 * step * ch.max(1)];
    let mut phase = 0usize;
    let codec = alloc::format!("{:?}", info.codec).to_ascii_lowercase();
    let t0 = crate::arch::ms();
    let mut calls = 0u32;
    let mut waited_ms = 0u64;
    let mut skip = seek_table(jid, &mut dec, info.rate); // PLAYER (B419): a seek's decode-skip (0 for every other open)
    loop {
        if !mine() { dec_exit(jid, paint, "aborted"); return; }
        match dec_room(jid, paint, &mut waited_ms) { Some(true) => {} Some(false) => continue, None => return }
        dec_beat(STAGE_FRAME);
        let (n, err) = match dec.next_i32(&mut buf) { Ok(n) => (n, None), Err(e) => (0, Some(e)) };
        calls += 1;
        DEC_CALLS.store(calls as u64, Ordering::Release);
        dec_beat(STAGE_SYNTH);
        let mut pend: Vec<u8> = Vec::with_capacity(n / step * out_ch * 2 + 4);
        let mut fed = 0u64;
        // downmix: the first two channels carry, every further one adds half weight to both; scaled so a full
        // scale input cannot clip (Q15) — the arithmetic `coded_pump` ran before MP3HANG, unchanged
        let w0: i64 = if ch <= 2 { 32_768 } else { 65_536 / ch as i64 };
        let s0 = (skip.min(n as u64)) as usize; skip -= s0 as u64; // PLAYER (B419): frames before the seek target are decoded and dropped
        for i in s0..n {
            let ph = phase; phase = (phase + 1) % step;
            if ph != 0 { continue; }
            let f = &buf[i * ch..i * ch + ch];
            let v = |k: usize| (f[k] >> 16) as i64;
            let (l, r) = if ch == 1 { (v(0), v(0)) } else if ch == 2 { (v(0), v(1)) } else {
                let rest: i64 = (2..ch).map(v).sum();
                ((v(0) * w0 + rest * w0 / 2) >> 15, (v(1) * w0 + rest * w0 / 2) >> 15)
            };
            let (l, r) = (l.clamp(-32_768, 32_767) as i16, r.clamp(-32_768, 32_767) as i16);
            pend.extend_from_slice(&l.to_le_bytes());
            if out_ch == 2 { pend.extend_from_slice(&r.to_le_bytes()); }
            fed += 1;
        }
        let (decoded, eos) = {
            let mut g = DEC_OUT.lock();
            let Some(o) = g.as_mut().filter(|o| o.jid == jid) else { drop(g); dec_exit(jid, paint, "superseded"); return; };
            o.pcm.extend(pend.iter().copied());
            o.decoded += n as u64;
            o.fed += fed;
            if err.is_some() { o.err = err; }
            if n == 0 { o.eos = true; }
            (o.decoded, o.eos)
        };
        if eos || calls % DEC_PRINT_EVERY == 0 {
            DEC_BEATS.fetch_add(1, Ordering::AcqRel);
            serial_println!("[play] {} frames={} calls={} ms={}{}", codec, decoded, calls, crate::arch::ms().saturating_sub(t0), if eos { " eos=1" } else { "" });
        }
        if eos { dec_exit(jid, paint, "eos"); return; }
        crate::arch::sched::yield_now();
    }
}

/// `play-dec`'s job `jid` is still the current one and not aborted.
fn dec_mine(jid: u32) -> bool {
    DEC_GEN.load(Ordering::Acquire) == jid && !DEC_ABORT.load(Ordering::Acquire)
}

/// `play-dec` after its open: wait for `dec_pump` to arm the source (so `[play] open` is on the wire before any frame).
/// False when the job ended instead (superseded, or never armed within `DEC_ORPHAN_MS`).
fn dec_armed_wait(jid: u32, paint: Option<(u64, u64)>) -> bool {
    while dec_mine(jid) && !DEC_ARMED.load(Ordering::Acquire) {
        if tms().saturating_sub(DEC_BEAT_MS.load(Ordering::Acquire)) > DEC_ORPHAN_MS { dec_exit(jid, paint, "never-armed"); return false; }
        crate::arch::sched::sleep_ms(2);
    }
    true
}

/// The bounded queue: produce no further than `DEC_QUEUE` ahead. Some(true) = room now; Some(false) = it waited one
/// step (the caller loops); None = the consumer was gone for `DEC_ORPHAN_MS` and the job ended.
fn dec_room(jid: u32, paint: Option<(u64, u64)>, waited_ms: &mut u64) -> Option<bool> {
    let queued = DEC_OUT.lock().as_ref().map(|o| o.pcm.len()).unwrap_or(0);
    if queued < DEC_QUEUE { *waited_ms = 0; return Some(true); }
    dec_beat(STAGE_DMA);
    crate::arch::sched::sleep_ms(2);
    *waited_ms += 2;
    if *waited_ms > DEC_ORPHAN_MS && !PAUSED.load(Ordering::Acquire) { dec_exit(jid, paint, "consumer-gone"); return None; } // PLAYER (B419): a paused consumer is not gone
    Some(false)
}

/// PLAYSTARTGAP (rmbp-ledger B805) — a PCM WAV's play on `play-dec`: its chunk reads, which `wav_pump` ran on the HDA
/// service pass (flight 28: four 32 KiB UnaFS reads under `WAV`, `t=467 -> t=946`), go through the same bounded queue,
/// heartbeat and watchdog as a decode. The bytes stay in the file's format; the mixer source converts them.
fn wav_job(who: &Actor, jid: u32, paint: Option<(u64, u64)>, path: &str, mut w: Wav) {
    wav_seek(jid, &mut w);
    serial_println!("[play] route type={} via=riff dec=pcm rate={} ch={}", who.type_of(path).map(|t| t.0).unwrap_or_default(), w.rate, w.ch); // SOUNDOPENERS (B500) M2: a PCM RIFF is read directly — no demuxer
    let (fin, chunk, end) = ((w.ch * w.bits / 8) as u64, w.chunk as u64, w.data_len);
    let mut pos = w.pos;
    if let Some(o) = DEC_OUT.lock().as_mut().filter(|o| o.jid == jid) { o.wav = Some(w.clone()); }
    dec_beat(STAGE_ARM);
    if !dec_armed_wait(jid, paint) { return; }
    let t0 = crate::arch::ms();
    let (mut calls, mut waited_ms) = (0u32, 0u64);
    loop {
        if !dec_mine(jid) { dec_exit(jid, paint, "aborted"); return; }
        match dec_room(jid, paint, &mut waited_ms) { Some(true) => {} Some(false) => continue, None => return }
        dec_beat(STAGE_READ);
        let n = (end - pos).min(chunk) as usize;
        let data = if n == 0 { Ok(Vec::new()) } else { who.read(&w.path, w.data_off + pos, n) };
        let got = match data {
            Ok(d) if !d.is_empty() || n == 0 => d,
            _ => { serial_println!("[play] read error at pos={} — ending the stream", pos); Vec::new() }
        };
        pos = if got.is_empty() { end } else { pos + got.len() as u64 };
        calls += 1;
        DEC_CALLS.store(calls as u64, Ordering::Release);
        let (frames, eos) = {
            let mut g = DEC_OUT.lock();
            let Some(o) = g.as_mut().filter(|o| o.jid == jid) else { drop(g); dec_exit(jid, paint, "superseded"); return; };
            o.pcm.extend(got.iter().copied());
            o.decoded += got.len() as u64 / fin;
            o.fed += got.len() as u64 / fin;
            if pos >= end { o.eos = true; }
            (o.decoded, o.eos)
        };
        if eos || calls % DEC_PRINT_EVERY == 0 {
            DEC_BEATS.fetch_add(1, Ordering::AcqRel);
            serial_println!("[play] pcm frames={} calls={} ms={}{}", frames, calls, crate::arch::ms().saturating_sub(t0), if eos { " eos=1" } else { "" });
        }
        if eos { dec_exit(jid, paint, "eos"); return; }
        crate::arch::sched::yield_now();
    }
}

/// A WAV seek's frame: `ms` into the data, clamped to its end — `(frame, total frames)`.
fn wav_frame(w: &Wav, ms: u64) -> (u64, u64) {
    let total = w.data_len / (w.ch * w.bits / 8) as u64;
    ((ms * w.rate as u64 / 1000).min(total), total)
}

/// `wav_job`'s start for a seek minted for `jid` (`seek_to`): the exact PCM frame, and the seek line.
fn wav_seek(jid: u32, w: &mut Wav) {
    if SEEK_JID.load(Ordering::Acquire) != jid || jid == 0 { return; }
    let ms = SEEK_MS.load(Ordering::Acquire);
    let fin = (w.ch * w.bits / 8) as u64;
    let (frame, total) = wav_frame(w, ms);
    w.pos = frame * fin;
    w.start = w.pos;
    serial_println!("[play] seek to_ms={} landed_ms={} method=table table=pcm exact=1 byte={} sample={} of {} eff_rate={} path={}", ms, frame * 1000 / w.rate.max(1) as u64, w.pos, frame, total, crate::audio::mixer::RATE, w.path);
}

/// `dec_pump`'s arm for a WAV job: its mixer source, the `[play] open` line, the play's facts for `report`.
fn wav_arm(w: Wav) {
    match src_open("player", w.rate, w.ch as u8, w.bits as u8) {
        Ok(eff) => {
            serial_println!("[play] open path={} rate={} ch={} bits={} bytes={} chunk={} eff_rate={} resampled={}", w.path, w.rate, w.ch, w.bits, w.data_len, w.chunk, eff, (eff != w.rate) as u8);
            *WAV.lock() = Some(w);
            PLAY_LIVE.store(true, Ordering::Release);
            DEC_ARMED.store(true, Ordering::Release);
        }
        Err(r) => {
            serial_println!(":: PLAYWAV: path={} reason={} -> REFUSED ::", w.path, r);
            dec_end_play();
        }
    }
}

/// `play-dec`'s end, every path: the stack high-water on the wire, the task's liveness released.
fn dec_exit(jid: u32, paint: Option<(u64, u64)>, why: &str) {
    let high = dec_stack_high(paint);
    DEC_HIGH.store(high, Ordering::Release);
    serial_println!("[play] dec exit jid={} why={} stage={} calls={} stack high={} of {}", jid, why, stage_name(DEC_STAGE.load(Ordering::Acquire)), DEC_CALLS.load(Ordering::Acquire), high, DEC_STACK);
    if DEC_GEN.load(Ordering::Acquire) == jid { DEC_STAGE.store(STAGE_DONE, Ordering::Release); DEC_LIVE.store(false, Ordering::Release); } // DECJOBHANG M1: a straggler of an older jid never releases the current one
}

const DEC_PAINT: u8 = 0xC3;

/// Paint this task's own unused stack (from its low bound, past the guard, up to 1 KiB under the live frame) so
/// `dec_stack_high` can read the deepest point the decode reached — the measurement `DEC_STACK` is checked by.
fn dec_stack_paint() -> Option<(u64, u64)> {
    let (low, top) = crate::arch::sched::current_stack_bounds()?;
    let marker = 0u8;
    let here = &marker as *const u8 as u64;
    if here <= low + 2048 || here > top { return None; }
    let end = here - 1024;
    let mut a = low;
    while a < end {
        // SAFETY: [low, here - 1 KiB) is this task's own stack below its live frame (the bounds are the scheduler's
        // for the task on this core); nothing lives there yet, and an interrupt frame that lands later overwrites
        // the paint, which is what the reading counts.
        unsafe { core::ptr::write_volatile(a as *mut u8, DEC_PAINT); }
        a += 1;
    }
    Some((low, top))
}

fn dec_stack_high(paint: Option<(u64, u64)>) -> u64 {
    let Some((low, top)) = paint else { return 0 };
    let mut a = low;
    // SAFETY: the same span `dec_stack_paint` wrote, on this task's own stack, read below the live frame.
    while a < top && unsafe { core::ptr::read_volatile(a as *const u8) } == DEC_PAINT { a += 1; }
    top - a
}

/// `coded_pump` (the service tick, whatever task runs it): arm the stream once the decoder has the headers, move
/// decoded PCM into `feed()`, and watch the heartbeat. Never calls into a codec; every lock here is held for a copy.
fn dec_pump() {
    let jid = DEC_GEN.load(Ordering::Acquire);
    // 1) the decoder's open finished: arm the HDA stream here, on the service side, and say so BEFORE any frame
    let need_arm = CODED.lock().is_none() && WAV.lock().is_none();
    if need_arm {
        let (path, info, open_err, step, out_ch, video, wav) = {
            let mut g = DEC_OUT.lock();
            let Some(o) = g.as_mut().filter(|o| o.jid == jid && !o.consumed) else { return };
            if o.open_err.is_none() && o.info.is_none() && o.wav.is_none() { drop(g); dec_watch(jid); return; } // still in the demux
            o.consumed = true;
            (o.path.clone(), o.info, o.open_err.clone(), o.step, o.out_ch, o.video, o.wav.take())
        };
        if let Some(w) = wav { wav_arm(w); return; } // PLAYSTARTGAP (B805): a WAV job's facts arm the source
        if let Some(r) = open_err {
            serial_println!(":: PLAYWAV: path={} reason={} -> REFUSED ::", path, r);
            dec_end_play();
            return;
        }
        if let Some(info) = info {
            let rate = info.rate / step as u32;
            match src_open(if video { "video" } else { "player" }, rate, out_ch as u8, 16) {
                Ok(eff) => {
                    serial_println!("[play] open path={} format={} codec={:?} rate={} ch={} bits={} frames={:?} decim={} out_ch={} eff_rate={} resampled={} source={}",
                        path, info.format.name(), info.codec, info.rate, info.channels, info.bits, info.frames, step, out_ch, eff, (eff != rate) as u8, if video { "video" } else { "player" });
                    *CODED.lock() = Some(Coded { path, info, step, armed: true, fed_end: false, open_ms: crate::arch::ms() });
                    PLAY_LIVE.store(true, Ordering::Release);
                    DEC_ARMED.store(true, Ordering::Release);
                }
                Err(r) => {
                    serial_println!(":: PLAYWAV: path={} reason={} ({} Hz / {} ch from {}) -> REFUSED ::", path, r, rate, out_ch, info.format.name());
                    dec_end_play();
                    return;
                }
            }
        }
    }
    // 2) the watchdog
    if dec_watch(jid) { return; }
    // 3) PCM across into the play's mixer source (`src_feed`, SINKALL): chunks of at most 16 KiB, as much as it takes
    let coded = CODED.lock().as_ref().map(|c| c.armed && !c.fed_end).unwrap_or(false);
    let wav = WAV.lock().as_ref().is_some_and(|w| !w.fed_end);
    if !(coded || wav) { return; }
    if dec_feed(jid) {
        if let Some(c) = CODED.lock().as_mut() { c.fed_end = true; }
        if let Some(w) = WAV.lock().as_mut() { w.fed_end = true; }
    }
}

/// The watchdog: a decoder silent in a CPU stage (demux/frame/synth) for `DEC_STALL_MS` is named on the wire and
/// the play ends. Returns true when it ended the play.
fn dec_watch(jid: u32) -> bool {
    let stage = DEC_STAGE.load(Ordering::Acquire);
    if DEC_LIVE.load(Ordering::Acquire) && stage == STAGE_QUEUED && dec_queued_watch(jid) { return true; }
    if DEC_LIVE.load(Ordering::Acquire) && matches!(stage, STAGE_DEMUX | STAGE_FRAME | STAGE_SYNTH | STAGE_READ) {
        let silent = tms().saturating_sub(DEC_BEAT_MS.load(Ordering::Acquire));
        if silent > DEC_STALL_MS {
            let (codec, frames) = {
                let g = DEC_OUT.lock();
                let o = g.as_ref().filter(|o| o.jid == jid);
                (o.and_then(|o| o.info).map(|i| alloc::format!("{:?}", i.codec).to_ascii_lowercase()).unwrap_or_else(|| String::from("coded")), o.map(|o| o.decoded).unwrap_or(0))
            };
            serial_println!("[play] {} stall stage={} frame={} calls={} ms={} -> ABORT", codec, stage_name(stage), frames, DEC_CALLS.load(Ordering::Acquire), silent);
            DEC_STALL.store(stage, Ordering::Release);
            DEC_ABORT.store(true, Ordering::Release); #[cfg(target_arch = "x86_64")] crate::sync::name_task(DEC_TID.load(Ordering::Acquire), "dec-abort"); // LOCKREG (B414): the wedged decoder's holds and its wait, named (a live task: never released)
            DEC_LIVE.store(false, Ordering::Release); // DECJOBHANG M1: a job the guard ended (a halted task never reaches `dec_exit`) frees the decoder for the next open
            stop();
            dec_end_play();
            return true;
        }
    }
    false
}

/// The job's PCM (decoded, or a WAV's bytes) into the play's mixer source (`src_feed`, SINKALL): chunks of at most
/// 16 KiB, drained by what it took. True when the queue is spent at eos and the source was ended (`src_end`).
fn dec_feed(jid: u32) -> bool {
    for _ in 0..8 {
        let (chunk, eos_empty) = {
            let mut g = DEC_OUT.lock();
            let Some(o) = g.as_mut().filter(|o| o.jid == jid) else { return false };
            let n = o.pcm.len().min(16 * 1024) & !3usize;
            let n = if n == 0 && o.eos { o.pcm.len() } else { n };
            (o.pcm.iter().take(n).copied().collect::<Vec<u8>>(), o.eos && o.pcm.len() == n)
        };
        if chunk.is_empty() {
            if eos_empty { src_end(); }
            return eos_empty;
        }
        let took = src_feed(&chunk); // SINKALL: the Player's mixer source takes whole frames, maybe fewer than offered
        if took == 0 { return false; } // no room: retry next tick
        let mut g = DEC_OUT.lock();
        if let Some(o) = g.as_mut().filter(|o| o.jid == jid) { o.pcm.drain(..took); }
        drop(g);
        if eos_empty && took == chunk.len() { src_end(); return true; }
    }
    false
}

/// A coded play that ends without a verdict from the ring (refused open, a stall): the player goes idle.
fn dec_end_play() {
    DEC_ABORT.store(true, Ordering::Release);
    *CODED.lock() = None;
    PLAY_LIVE.store(false, Ordering::Release);
}

/// `coded_report`: the coded player's verdict, once its mixer source has drained (`play_poll`, after `report`),
/// judged on that source's final account (SINKALL).
fn dec_report(p: &crate::audio::mixer::Played, sink: &str) {
    let c = CODED.lock().take();
    let Some(c) = c else { return };
    let (decoded, fed, err) = {
        let g = DEC_OUT.lock();
        match g.as_ref() { Some(o) => (o.decoded, o.fed, o.err.clone()), None => (0, 0, None) }
    };
    let rate = c.info.rate / c.step as u32;
    let stated_ok = c.info.frames.map(|f| f == decoded).unwrap_or(true);
    let ok = p.written == fed && err.is_none() && stated_ok && p.underruns == 0 && p.drained;
    let ms = fed * 1000 / rate.max(1) as u64;
    serial_println!("[play] done sink={} written={} played={} underruns={} drained={} play_ms={}", sink, p.written, p.played, p.underruns, p.drained as u8, crate::arch::ms().saturating_sub(c.open_ms));
    serial_println!(":: PLAYCODEC: path={} format={} codec={:?} rate={} frames={} played={} done={} -> {} :: ch={} decoded={} stated={:?} decim={} err={:?} secs={}.{} under={} sink={} ::",
        c.path, c.info.format.name(), c.info.codec, c.info.rate, p.written, p.played, p.drained as u8, if ok { "PASS" } else { "FAIL" },
        c.info.channels, decoded, c.info.frames, c.step, err, ms / 1000, (ms % 1000) / 100, p.underruns, sink);
    DEC_ABORT.store(true, Ordering::Release); // the task has exited at eos; a straggler stops at its next step
}

/// `play stop`: end a coded play's decoder too.
fn dec_stop() { if DEC_LIVE.load(Ordering::Acquire) { DEC_ABORT.store(true, Ordering::Release); } *CODED.lock() = None; }

/// `tests play`: the guard's verdict for one coded play. `gap_ms` is the longest the WAITING task (the shell's own,
/// the one that drains the keys and owns the console) went between two passes of its loop — the decoder never ran
/// on it, so a decoder fault cannot hold it; `sink_alive` is the decoder's own heartbeat lines reaching the wire.
fn dec_guard(fmt: &str, path: &str, gap_ms: u64) {
    let codec = DEC_OUT.lock().as_ref().and_then(|o| o.info).map(|i| i.codec);
    let stall = DEC_STALL.load(Ordering::Acquire);
    let beats = DEC_BEATS.load(Ordering::Acquire);
    let keys_alive = gap_ms <= 250;
    let sink_alive = beats >= 1 || stall != 0;
    let ok = stall == 0 && keys_alive && sink_alive;
    let st = if stall == 0 { "none" } else { stage_name(stall) };
    if stall != 0 { serial_println!(":: PLAYCODEC: fmt={} path={} reason=decoder-stall stage={} -> FAIL ::", fmt, path, st); }
    if matches!(codec, Some(audio_core::Codec::Mp3)) || fmt == "mp3" {
        serial_println!(":: MP3GUARD: stall={} keys_alive={} sink_alive={} -> {} :: gap_ms={} beats={} dec_stack_high={} of {} task=play-dec ::",
            st, keys_alive as u8, sink_alive as u8, if ok { "PASS" } else { "FAIL" }, gap_ms, beats, DEC_HIGH.load(Ordering::Acquire), DEC_STACK);
    } else {
        serial_println!("[play] guard fmt={} stall={} keys_alive={} sink_alive={} gap_ms={} beats={} dec_stack_high={} of {}",
            fmt, st, keys_alive as u8, sink_alive as u8, gap_ms, beats, DEC_HIGH.load(Ordering::Acquire), DEC_STACK);
    }
}

// ── DECJOBHANG (rmbp-ledger B386) — the decoder job's placement, its own clock, and a `tests play` that never ──────
// blocks the shell. Flights 24/25: `dec spawn … cpu=0` — `other_dispatching_cpu()` is the lowest core that is not the
// caller's, i.e. always the BSP, the one core that advances `arch::ms()`; every UnaFS read runs masked
// (`with_unafs`), so the decoder's reads put masked spans on the clock every guard here was measured with, while
// the shell spun in `tests play` waiting on that clock. Flight 24's reboot: the job ran and overflowed 64 KiB in
// the AAC constructor, never reached `dec_exit`, and held `DEC_LIVE` for the rest of the boot (every later open
// "decoder busy"). Design and measurements: docs/dev/evidence/rmbp-1005/decjobhang.md.

/// Milliseconds from the TSC — not the BSP's tick, so a masked or wedged clock core cannot blind the guard.
fn tms() -> u64 {
    let hz = crate::arch::apic::tsc_hz();
    if hz >= 1000 { crate::arch::now_cycles() / (hz / 1000) } else { crate::arch::ms() }
}

/// `play-dec`'s core: the first worker-pool core (`smp::worker_cpu` — neither the render nor the service core)
/// that is not the caller's and not the BSP; `CPU_AUTO` (named `on=auto`) only when the pool has none.
fn dec_cpu() -> (usize, &'static str) {
    let here = crate::arch::percpu::this_cpu().cpu_index as usize;
    for n in 0..crate::arch::gdt::MAX_CPUS {
        match crate::arch::smp::worker_cpu(n) {
            Some(c) if c != here && c != 0 => return (c, "worker"),
            Some(_) => continue,
            None => break,
        }
    }
    (crate::arch::sched::CPU_AUTO, "auto")
}

static DEC_SPAWN_MS: AtomicU64 = AtomicU64::new(0);
/// The jid `[play] dec not-scheduled` was printed for (once per job).
static DEC_NS_SAID: AtomicU32 = AtomicU32::new(0);
/// `DECJOB` counters since the last `tests play`: spawned, ran, spawned on a worker core.
static DJ_SPAWNED: AtomicU32 = AtomicU32::new(0);
static DJ_RAN: AtomicU32 = AtomicU32::new(0);
static DJ_WORKER: AtomicU32 = AtomicU32::new(0);

fn dj_spawned(worker: bool, _jid: u32) {
    DJ_SPAWNED.fetch_add(1, Ordering::AcqRel);
    if worker { DJ_WORKER.fetch_add(1, Ordering::AcqRel); }
}

/// The task's first act: one line — it ran, where, and how long after its spawn.
fn dec_ran(jid: u32) {
    DJ_RAN.fetch_add(1, Ordering::AcqRel);
    let cpu = crate::arch::percpu::this_cpu().cpu_index;
    serial_println!("[play] dec run jid={} cpu={} wait_ms={}", jid, cpu, tms().saturating_sub(DEC_SPAWN_MS.load(Ordering::Acquire)));
}

/// A job still queued: named once at 500 ms (a scheduling fault, told apart from a decode fault), ended at
/// `DEC_ORPHAN_MS`. Returns true when it ended the play.
fn dec_queued_watch(jid: u32) -> bool {
    let waited = tms().saturating_sub(DEC_SPAWN_MS.load(Ordering::Acquire));
    if waited > 500 && DEC_NS_SAID.swap(jid, Ordering::AcqRel) != jid {
        let cpu = match DEC_CPU.load(Ordering::Acquire) { u32::MAX => -1, c => c as i64 };
        serial_println!("[play] dec not-scheduled jid={} cpu={} ms={}", jid, cpu, waited);
    }
    if waited > DEC_ORPHAN_MS {
        serial_println!("[play] coded stall stage=queued frame=0 calls=0 ms={} -> ABORT", waited);
        DEC_STALL.store(STAGE_QUEUED, Ordering::Release);
        DEC_ABORT.store(true, Ordering::Release);
        DEC_LIVE.store(false, Ordering::Release);
        stop();
        dec_end_play();
        return true;
    }
    false
}
static DEC_CPU: AtomicU32 = AtomicU32::new(u32::MAX);

/// `tests play`'s queue: (fmt, path) to play in order, the one now playing (fmt, path, decoder generation before
/// it), and the shell's own time in the verb. The service tick drives it; the shell is never in it.
static TQ: crate::sync::Mutex<VecDeque<(&'static str, String)>> = crate::sync::Mutex::new(VecDeque::new());
static TQ_CUR: crate::sync::Mutex<Option<(&'static str, String, u32)>> = crate::sync::Mutex::new(None);
static TQ_LIVE: AtomicBool = AtomicBool::new(false);
static TQ_IN: AtomicBool = AtomicBool::new(false);
static TQ_SHELL_MS: AtomicU64 = AtomicU64::new(0);

/// End of `tests play`: reset the counters, arm the first entry, and return to the shell.
fn tq_arm(t0: u64) {
    DJ_SPAWNED.store(0, Ordering::Release);
    DJ_RAN.store(0, Ordering::Release);
    DJ_WORKER.store(0, Ordering::Release);
    let n = TQ.lock().len();
    TQ_LIVE.store(n > 0, Ordering::Release);
    TQ_SHELL_MS.store(tms().saturating_sub(t0), Ordering::Release);
    serial_println!("[play] tests queued n={} shell_ms={} (the plays run on the service tick; `play stop` ends one)", n, TQ_SHELL_MS.load(Ordering::Acquire));
}

/// One service tick of the queue: close the entry that finished (its guard verdict), then open the next; when the
/// queue is empty, the `DECJOB` verdict. Re-entry (`start()` → `probe()` → `service()`) is skipped.
fn tq_tick() {
    if TQ_IN.swap(true, Ordering::AcqRel) { return; }
    let cur = TQ_CUR.lock().clone();
    if let Some((fmt, path, jid0)) = cur {
        if play_stalled() {
            let (w, pl) = play_counts();
            stop(); dec_stop();
            serial_println!(":: PLAYCODEC: fmt={} path={} reason=stalled written={} played={} sink={} -> FAIL ::", fmt, path, w, pl, crate::audio::mixer::output().unwrap_or("none"));
        }
        if busy() { TQ_IN.store(false, Ordering::Release); return; }
        if DEC_GEN.load(Ordering::Acquire) != jid0 { dec_guard(fmt, &path, TQ_SHELL_MS.load(Ordering::Acquire)); }
        *TQ_CUR.lock() = None;
    }
    let next = TQ.lock().pop_front();
    match next {
        Some((fmt, path)) => {
            let jid0 = DEC_GEN.load(Ordering::Acquire);
            *TQ_CUR.lock() = Some((fmt, path.clone(), jid0));
            if let Err(r) = open_wav(&path) {
                serial_println!(":: PLAYCODEC: fmt={} path={} reason={} -> SKIP ::", fmt, path, r);
                *TQ_CUR.lock() = None;
            }
        }
        None => {
            TQ_LIVE.store(false, Ordering::Release);
            let (sp, ran, wk) = (DJ_SPAWNED.load(Ordering::Acquire), DJ_RAN.load(Ordering::Acquire), DJ_WORKER.load(Ordering::Acquire));
            let shell = TQ_SHELL_MS.load(Ordering::Acquire);
            let on = if sp == 0 { "-" } else if wk == sp { "worker" } else { "auto" };
            let v = if sp == 0 { "SKIP" } else if ran == sp && wk == sp && shell <= 250 { "PASS" } else { "FAIL" };
            serial_println!(":: DECJOB: spawned={} ran={} on={} shell_blocked_ms={} -> {} ::", sp, ran, on, shell, v);
        }
    }
    TQ_IN.store(false, Ordering::Release);
}

// ── PLAYER (rmbp-ledger B419, MACPARITY row 30) — the transport the Player window drives: pause, seek, position ──────
// The window is `video/player.rs`; the play stays here. Pause clears the stream's RUN bit (the amp ramped down first)
// and `ring_pump` leaves a paused stream alone; the decoder waits instead of calling its consumer gone. Seek: a WAV
// re-arms the stream at the target frame (`method=table table=pcm`); a coded file is reopened by a superseding
// `play-dec` job that seeks through audio_core's table (SEEKTABLE B433, `seek_table` at the tail), or — a format with
// no table — decodes from the start and drops the frames before the target (`method=decode-skip table=none`). Design: docs/dev/evidence/rmbp-1005/player.md.

static PAUSED: AtomicBool = AtomicBool::new(false);
/// The job a seek's skip belongs to (the jid `dec_open` is about to mint) and the target in ms.
static SEEK_JID: AtomicU32 = AtomicU32::new(0);
static SEEK_MS: AtomicU64 = AtomicU64::new(0);

/// `play-dec`'s skip for job `jid` at the source `rate`: frames to drop, and the seek line on the wire.
fn seek_skip(jid: u32, rate: u32) -> u64 {
    if SEEK_JID.load(Ordering::Acquire) != jid || jid == 0 { return 0; }
    let ms = SEEK_MS.load(Ordering::Acquire);
    let frames = ms * rate as u64 / 1000;
    let landed = if rate == 0 { 0 } else { frames * 1000 / rate as u64 };
    serial_println!("[play] seek to_ms={} landed_ms={} method=decode-skip table=none frames={} jid={} (no seek table for this format)", ms, landed, frames, jid);
    frames
}

/// Pause (`on`) or resume the play: its mixer source is held out of the mix (SINKALL — the sink keeps running for any
/// other source). `Some(run_bit())` while a play's source is open; `None` when none is.
pub fn pause(on: bool) -> Option<bool> {
    PAUSED.store(on, Ordering::Release);
    let id = src_id()?;
    crate::audio::mixer::pause(id, on);
    if !on {
        if let Some(s) = PLAY.lock().as_mut() { s.moved_ms = crate::arch::ms(); }
    }
    let rb = run_bit();
    serial_println!("[play] pause on={} run_bit={} source={} sink={}", on as u8, rb as u8, id, crate::audio::mixer::output().unwrap_or("none"));
    Some(rb)
}

/// Is the play paused?
pub fn paused() -> bool { PAUSED.load(Ordering::Acquire) }

/// Is a play in flight (an open latched, the decoder opening, its source playing or draining)?
pub fn busy() -> bool { PLAY_LIVE.load(Ordering::Acquire) }

/// The play is sounding: its source is open and not paused, and the mixer drives a sink.
pub fn run_bit() -> bool {
    src_id().is_some() && !PAUSED.load(Ordering::Acquire) && crate::audio::mixer::output().is_some()
}

/// Milliseconds of this play's source the sink has played (the A/V clock): 0 with no source open, u64::MAX when the
/// account is busy this instant (paint-context safe: `try_lock` only, never a pump).
pub fn position_ms() -> u64 {
    let Some(g) = PLAY.try_lock() else { return u64::MAX };
    let Some((id, rate)) = g.as_ref().map(|s| (s.id, s.rate)) else { return 0 };
    drop(g);
    match crate::audio::mixer::played_now(id) {
        Some(f) => f * 1000 / rate.max(1) as u64,
        None => u64::MAX,
    }
}

/// What the file is, from the player's own parse: a WAV's `(rate, ch, bits, frames)` header facts, or for a coded
/// file the decoder's `Info` once `play-dec` has opened it (`None` until then, or for another path).
pub fn facts(path: &str) -> Option<(u32, u16, u16, Option<u64>, &'static str)> {
    if let Ok(w) = Actor::at_glass().and_then(|a| parse(&a, path)) {
        return Some((w.rate, w.ch as u16, w.bits as u16, Some(w.data_len / (w.ch * w.bits / 8) as u64), "pcm"));
    }
    let g = DEC_OUT.lock();
    let o = g.as_ref().filter(|o| o.path == path)?;
    let i = o.info?;
    let codec = match i.codec {
        audio_core::Codec::Pcm => "pcm", audio_core::Codec::Flac => "flac", audio_core::Codec::Opus => "opus",
        audio_core::Codec::Vorbis => "vorbis", audio_core::Codec::Mp3 => "mp3", audio_core::Codec::Aac => "aac",
    };
    Some((i.rate, i.channels, i.bits, i.frames, codec))
}

/// Seek `path` to `ms`: re-arm the play there. `Ok((landed_ms, method))`. Whatever was playing stops first.
pub fn seek_to(path: &str, ms: u64) -> Result<(u64, &'static str), String> {
    // PLAYSTARTGAP (B805): a WAV's landing is its exact frame (`wav_frame`, the arithmetic `wav_seek` runs on `play-dec`)
    let wav = Actor::at_glass().and_then(|a| parse(&a, path)).ok().map(|w| { let (f, _) = wav_frame(&w, ms); f * 1000 / w.rate.max(1) as u64 });
    // supersede the live job (its `mine()` goes false at its next step; its exit leaves the new job's liveness)
    DEC_LIVE.store(false, Ordering::Release);
    SEEK_MS.store(ms, Ordering::Release);
    SEEK_JID.store(DEC_GEN.load(Ordering::Acquire).wrapping_add(1), Ordering::Release);
    dec_open(Actor::at_glass()?, path)?;
    if let Some(landed) = wav { return Ok((landed, "table")); }
    Ok((ms, "coded")) // SEEKTABLE (B433): the `play-dec` job seeks (its `[play] seek … method=` line); `seek_result` reads it
}

/// The Player's open: whatever plays stops (a live decoder is aborted and superseded, never "busy"), then the
/// ordinary `open_wav` (WAV pump, else the coded `play-dec` job).
pub fn open_player(path: &str) -> Result<(), String> {
    dec_stop();
    DEC_LIVE.store(false, Ordering::Release);
    open_wav(path)
}

/// The Player's close: the stream and any decoder end now.
pub fn stop_all() {
    stop();
    dec_stop();
}

/// Drive the service tick from a typed fixture until `until()` holds or `ms` pass (`tests player`).
pub fn pump_until(ms: u64, until: impl Fn() -> bool) -> bool {
    let t0 = tms();
    loop {
        service();
        if until() { return true; }
        if tms().saturating_sub(t0) > ms { return false; }
        delay_us(2_000);
    }
}

/// The PLAYWAV fixture's 2.0 s, 48 kHz stereo body (for `tests player` when no TEST.WAV is staged).
pub fn fixture_wav() -> Vec<u8> { synth_wav() }

// ── NOTIFYPANE (rmbp-ledger B435, MACPARITY row 26) — the alert sound ───────────────────────────────────────────
// Our own chime (not a copied system sound): 880 Hz + 1320 Hz (a fifth), 180 ms, a fast attack and a squared
// decay, mono 16-bit at 48 kHz. NOTIFY asks with [`request_alert`] (an atomic latch, safe from its pass); the
// device-service tick plays it. SINKALL: it is a mixer source (`alert`), mixed over whatever plays (the Player, a
// video's sound, a ring-3 program) into the chosen sink; refused `busy` only while another alert is latched or sounding.

static ALERT: AtomicBool = AtomicBool::new(false);
/// SINKALL: the sounding alert's mixer source (0 = none), closed by `alert_poll` once drained.
static ALERT_SRC: AtomicU32 = AtomicU32::new(0);
const ALERT_RATE: u32 = 48_000;
const ALERT_MS: usize = 180;

/// Ask for one alert sound on the next service tick. `Err("busy")` while an alert is sounding. ALERTRETRY (LEDGER SR10450): the
/// mixer keeps the time of the ask and drops an alert that has not begun to play 1 s after it (`mixer::alert_ask`).
pub fn request_alert() -> Result<(), &'static str> {
    crate::audio::mixer::alert_ask(ALERT_SRC.load(Ordering::Acquire))?;
    ALERT.store(true, Ordering::Release);
    Ok(())
}

/// One partial of the chime at sample `n` (Bhaskara's sine, as `synth_wav`), amplitude `amp`.
fn alert_partial(n: usize, hz: u64, amp: i64) -> i64 {
    const H: i64 = 32_768;
    let ph = ((n as u64 * hz * 65_536 / ALERT_RATE as u64) % 65_536) as i64;
    let (h, neg) = if ph < H { (ph, false) } else { (ph - H, true) };
    let u = h * (H - h);
    let s = 16 * u * amp / (5 * H * H - 4 * u);
    if neg { -s } else { s }
}

/// The chime's PCM (mono, 16-bit LE), as the mixer source takes it; also `tests sinkall`'s synthetic BT leg.
pub fn alert_pcm() -> Vec<u8> {
    let total = ALERT_RATE as usize * ALERT_MS / 1000;
    let attack = ALERT_RATE as usize / 500; // 2 ms
    let mut v = Vec::with_capacity(total * 2);
    for n in 0..total {
        let rest = (total - n) as i64;
        let mut x = alert_partial(n, 880, 6000) + alert_partial(n, 1320, 3000);
        x = x * rest * rest / (total as i64 * total as i64); // squared decay to silence
        if n < attack { x = x * n as i64 / attack as i64; }
        v.extend_from_slice(&(x.clamp(-32_767, 32_767) as i16).to_le_bytes());
    }
    v
}

/// An alert latched or sounding (its source still open).
pub fn alert_sounding() -> bool {
    ALERT.load(Ordering::Acquire) || ALERT_SRC.load(Ordering::Acquire) != 0
}

/// The latched alert as ONE mixer source: open, the whole chime written (180 ms fits the source's 200 ms ring), ended.
fn alert_play() {
    if !ALERT.swap(false, Ordering::AcqRel) {
        return;
    }
    let pcm = alert_pcm();
    match crate::audio::mixer::open_fmt("alert", ALERT_RATE, 1, 16, crate::audio::mixer::UNITY) {
        Ok(id) => {
            ALERT_SRC.store(id, Ordering::Release);
            let took = crate::audio::mixer::write(id, &pcm);
            crate::audio::mixer::end(id);
            serial_println!("[play] alert hz=880+1320 ms={} bytes={} fed={} source={} sink={} -> started", ALERT_MS, pcm.len(), took, id, crate::audio::mixer::output().unwrap_or("pending"));
        }
        Err(r) => serial_println!("[play] alert -> REFUSED reason={}", r),
    }
}

/// The service tick's half: the alert's source closes once the sink has played it out (or it is gone).
fn alert_poll() {
    let id = ALERT_SRC.load(Ordering::Acquire);
    if id == 0 {
        return;
    }
    if matches!(crate::audio::mixer::state(id), Some(p) if !p.drained) {
        return;
    }
    if ALERT_SRC.compare_exchange(id, 0, Ordering::AcqRel, Ordering::Acquire).is_ok() {
        let _ = crate::audio::mixer::close(id);
    }
}

// ── SEEKTABLE (rmbp-ledger B433) — a coded seek from the container's own index ─────────────────────────────────
// `play-dec` asks `audio_core::Decoder::seek` once, after the open: the core repositions `VfsSrc` at a sync point
// found from the file's own table (FLAC SEEKTABLE/frame headers, MP3 Xing/VBRI/CBR, the MP4 sample table, PCM) and
// drops the residual itself; SEEKTABLE2 (B469) adds Ogg (page granules) and ADTS (header walk). A format with no table keeps PLAYER's decode-skip. Design:
// docs/dev/evidence/rmbp-1005/seektable.md.

/// The last coded seek's verdict: (jid, method, table, landed_ms, exact).
static SEEK_DONE: crate::sync::Mutex<Option<(u32, &'static str, &'static str, u64, bool)>> = crate::sync::Mutex::new(None);

/// `play-dec`'s seek for job `jid`: the table seek (0 frames left to drop) or, without a table, the decode-skip.
fn seek_table(jid: u32, dec: &mut audio_core::Decoder, rate: u32) -> u64 {
    if SEEK_JID.load(Ordering::Acquire) != jid || jid == 0 { return 0; }
    let ms = SEEK_MS.load(Ordering::Acquire);
    match dec.seek(ms) {
        Ok(Some(p)) => {
            let landed = p.landed_ms(rate);
            serial_println!("[play] seek to_ms={} landed_ms={} method=table table={} exact={} byte={} sample={} jid={}", ms, landed, p.table, p.exact as u8, p.byte, p.landed, jid);
            *SEEK_DONE.lock() = Some((jid, "table", p.table, landed, p.exact));
            0
        }
        r => {
            if let Err(e) = r { serial_println!("[play] seek table error={:?} jid={} (falls back to decode-skip)", e, jid); }
            let f = seek_skip(jid, rate);
            *SEEK_DONE.lock() = Some((jid, "decode-skip", "none", if rate == 0 { 0 } else { f * 1000 / rate as u64 }, true));
            f
        }
    }
}

/// The coded seek's verdict for the job `seek_to` last minted: `(method, table, landed_ms, exact)`, `None` until
/// `play-dec` has taken it.
pub fn seek_result() -> Option<(&'static str, &'static str, u64, bool)> {
    let want = SEEK_JID.load(Ordering::Acquire);
    SEEK_DONE.lock().filter(|r| r.0 == want).map(|r| (r.1, r.2, r.3, r.4))
}

// ── SEEKTABLE2 (rmbp-ledger B469) — `tests player`'s coded-table probe ─────────────────────────────────────────
// Typed only (R80). `audio_core::Decoder::open` + `seek(ms)` over `VfsSrc` on a `play-probe` task with play-dec's
// stack and core choice (never the shell's stack): the Ogg page-granule bisection / the ADTS header walk run on the
// kernel's own file read; the verdict is the table the core answered with. No ring, no feed.

/// (path, ms, verdict): verdict = (table, exact, landed_ms, byte, sample) or the refusal.
static PROBE_WHO: crate::sync::Mutex<Option<Actor>> = crate::sync::Mutex::new(None); // QUARRYPRINCIPAL C4 (SR10298)
static PROBE: crate::sync::Mutex<Option<(String, u64, Option<Result<(&'static str, bool, u64, u64, u64), String>>)>> = crate::sync::Mutex::new(None);

/// Start the probe of `path` at `ms` (replaces any earlier one that finished). SMALLFIX5 (B480) item 7: `false` and
/// nothing spawned while an earlier probe has no verdict yet — a hung `play-probe` (DECJOBHANG) is never joined by a
/// second task on the same file read.
pub fn table_probe_start(path: &str, ms: u64) -> bool {
    {
        let mut g = PROBE.lock();
        if g.as_ref().map(|p| p.2.is_none()).unwrap_or(false) {
            return false;
        }
        *PROBE_WHO.lock() = Actor::person().ok();
        *g = Some((String::from(path), ms, None));
    }
    let (cpu, _) = dec_cpu();
    crate::arch::sched::spawn_stack("play-probe", probe_task, 0, cpu, crate::arch::sched::PRIO_NORMAL, DEC_STACK);
    true
}

/// SMALLFIX5 (B480): a probe started and not yet answered (the guard [`table_probe_start`] keeps).
pub fn table_probe_running() -> bool {
    PROBE.lock().as_ref().map(|p| p.2.is_none()).unwrap_or(false)
}

/// The probe's verdict, `None` while it runs.
pub fn table_probe_done() -> Option<Result<(&'static str, bool, u64, u64, u64), String>> {
    PROBE.lock().as_ref().and_then(|p| p.2.clone())
}

fn probe_task(_: usize) {
    let Some((path, ms)) = PROBE.lock().as_ref().map(|p| (p.0.clone(), p.1)) else { return };
    let who = PROBE_WHO.lock().take().unwrap_or_else(Actor::refused); // nobody was there at `table_probe_start` (review R6, SR10298)
    let r = match <audio_core::Decoder as audio_core::AudioDecoder>::open(alloc::boxed::Box::new(VfsSrc { who, path: path.clone(), off: 0 })) {
        Err(e) => Err(alloc::format!("{:?}", e)),
        Ok(mut d) => {
            let rate = <audio_core::Decoder as audio_core::AudioDecoder>::info(&d).rate;
            match d.seek(ms) {
                Ok(Some(p)) => Ok((p.table, p.exact, p.landed_ms(rate), p.byte, p.landed)),
                Ok(None) => Ok(("none", false, 0, 0, 0)),
                Err(e) => Err(alloc::format!("{:?}", e)),
            }
        }
    };
    if let Some(p) = PROBE.lock().as_mut().filter(|p| p.0 == path) { p.2 = Some(r); }
}

// ── SOUNDOPENERS (rmbp-ledger B500) — the route named, the sample found, a sound opened off the shell ─────────────

/// M2: `play TEST.M4A` typed at `/` asked for `/TEST.M4A` (flight 27: `stat: NoSuchPath`). A bare name the cwd
/// lacks is looked up in system/test-f (`volumes::testf_find`) and the wire says so.
fn resolve(mt: &Actor, arg: &str, path: &str) -> String {
    if arg.contains('/') || mt.stat(path).is_ok() {
        return String::from(path);
    }
    match mt.testf_find(arg) {
        Some(p) => {
            serial_println!("[play] resolve arg={} cwd-miss={} -> {}", arg, path, p);
            p
        }
        None => String::from(path),
    }
}

/// M2: which core opened `path` — `audio_core::route` on its head; the live picture job's share is the demuxer's.
fn route_via(a: &Actor, path: &str) -> &'static str {
    let head = a.read(path, 0, 64).unwrap_or_default();
    audio_core::route(&head).map_or("demux", audio_core::Route::via)
}

/// M2: `[play] route type=<t> via=<audiocore|demux> dec=<codec> rate=<hz> ch=<n>` — once the decoder has opened.
fn route_line(a: &Actor, path: &str, info: &audio_core::Info) {
    serial_println!(
        "[play] route type={} via={} dec={} rate={} ch={}",
        a.type_of(path).map(|t| t.0).unwrap_or_default(),
        route_via(a, path),
        alloc::format!("{:?}", info.codec).to_ascii_lowercase(),
        info.rate,
        info.channels
    );
}

/// M3: open `path` the way `play-dec` does (`Decoder::open`, then a Matroska file's track) and return its facts —
/// called ONLY from a task with a `DEC_STACK` stack (`soundopeners::open_task`), never from the shell.
pub fn open_facts(path: &str) -> Result<audio_core::Info, String> {
    use audio_core::AudioDecoder;
    let who = Actor::kernel(); // `tests soundopeners`, on its own task
    let opened = audio_core::Decoder::open(alloc::boxed::Box::new(VfsSrc { who: who.again(), path: String::from(path), off: 0 }));
    #[cfg(all(feature = "wc", feature = "videoplayer"))]
    let opened = opened.or_else(|e| crate::video::vplay::container_audio(&who, path).map(audio_core::Decoder::from_source).ok_or(e));
    match opened {
        Ok(d) => Ok(d.info()),
        Err(e) => Err(alloc::format!("{:?}", e)),
    }
}

/// M3: the stack `open_facts` needs (the decoder's own, measured — `DEC_STACK`).
pub const OPEN_STACK: usize = DEC_STACK;

// ── STRIAMETAL (rmbp-ledger B618) — THE RING-3 STREAM: una-abi's SYS_AUDIO_* over this file's ring ────────────────────
// A ring-3 program (APPS/STRIA.ELF, LEDGER SR139) plays its own PCM through the SAME stream `play` and the Player use —
// `start` / `feed` / `finish` / `stop`, nothing new under them. The x86 syscall layer (arch/x86_64/syscall.rs tail,
// STRIAMETAL) calls the five `r3_*` doors below with the caller's (row, SLOT_GEN) and its own liveness test, the key
// RING3PIPE's table uses (B609). Two folds above, both LINE-NEUTRAL: `start` bumps [`EPOCH`] (so a stream the kernel
// player re-armed is seen as gone, never fed), and `service` runs [`r3_tick`] when a ring-3 stream exists.
//
// * OPEN never brings the output up: `start` re-runs the controller probe (`super::probe()`), deeper than a ring-3
//   syscall's 16 KiB kernel stack should carry, so the open is LATCHED (state PENDING) and the device-service tick —
//   the task `probe_after_root` runs on, the stack the tone's own bring-up uses — calls `start`. Until then a write
//   answers -EAGAIN, which a program already handles as "ring full".
// * The CLOCK is the ring's own: `position_ms`'s arithmetic (entries completed + LPIB within the current one) in the
//   codec's frames, scaled back to the SOURCE rate (`start` may resample to 48 kHz), and CAPPED at the source frames
//   `feed` took — an underrun pads silence, and a clock that counted the padding would run the pictures ahead of the
//   sound.
// * REAP: the tick asks the owner's liveness each pass (one generation compare); a dead owner's stream is stopped and
//   the output freed (`[audio] close … reason=owner-exited`).

/// Bumped by every `start` (the fold there): the epoch a ring-3 stream was armed in.
static EPOCH: AtomicU32 = AtomicU32::new(0);
/// A ring-3 stream exists (`service`'s one-load idle test).
static R3_LIVE: AtomicBool = AtomicBool::new(false);
/// The last handle minted (handles are never reused within a boot).
static R3_HANDLE: AtomicU32 = AtomicU32::new(0);

const R3_PENDING: u8 = 1;
const R3_ARMED: u8 = 2;
const R3_DEAD: u8 = 3;

struct R3 {
    handle: u32,
    row: usize,
    tgen: u64,
    alive: fn(usize, u64) -> bool,
    pid: u64,
    rate: u32,
    ch: u8,
    bits: u8,
    state: u8,
    epoch: u32,
}
static R3S: crate::sync::Mutex<Option<R3>> = crate::sync::Mutex::new(None);

/// The stream's clock and underruns off the ring: (source frames played, capped at the frames fed; underruns).
fn r3_counts() -> (u64, u32) {
    let s = ST.lock();
    if s.run_ms == 0 {
        return (0, s.underruns);
    }
    let bytes = s.completed * ENTRY_BYTES as u64 + (s.lpib_last as u64 % ENTRY_BYTES as u64);
    let src = (bytes / 4) * s.src_rate as u64 / s.eff_rate.max(1) as u64;
    (src.min(s.in_frames), s.underruns)
}

/// End a stream taken out of [`R3S`]: stop the output when it is still this stream's (never the kernel player's),
/// and say so.
fn r3_end(s: R3, reason: &str) {
    let ours = s.state == R3_ARMED && EPOCH.load(Ordering::Acquire) == s.epoch;
    let (frames, under) = if ours { r3_counts() } else { (0, 0) };
    if ours {
        stream_stop();
    }
    serial_println!("[audio] close handle={} pid={} reason={} frames={} underruns={}", s.handle, s.pid, reason, frames, under);
}

/// `SYS_AUDIO_OPEN`'s body for the caller `(row, tgen)` (`alive` = the arch's liveness compare, `pid` for the wire):
/// the handle, or the errno and the refusal word. The output comes up on the next [`r3_tick`].
pub fn r3_open(row: usize, tgen: u64, alive: fn(usize, u64) -> bool, pid: u64, rate: u64, ch: u64, bits: u64) -> Result<u32, (i64, &'static str)> {
    if !(una_abi::AUDIO_RATE_MIN as u64..=una_abi::AUDIO_RATE_MAX as u64).contains(&rate) || !(ch == 1 || ch == 2) || !(bits == 8 || bits == 16) {
        return Err((una_abi::EINVAL, "format"));
    }
    let stale = {
        let mut g = R3S.lock();
        match g.as_ref() {
            Some(s) if s.row == row && s.tgen == tgen => return Err((una_abi::EEXIST, "already-open")),
            Some(s) if (s.alive)(s.row, s.tgen) => return Err((una_abi::EBUSY, "stream-held")),
            _ => {}
        }
        g.take()
    };
    if let Some(s) = stale {
        r3_end(s, "owner-exited");
    }
    let handle = R3_HANDLE.fetch_add(1, Ordering::AcqRel).wrapping_add(1).max(1);
    *R3S.lock() = Some(R3 { handle, row, tgen, alive, pid, rate: rate as u32, ch: ch as u8, bits: bits as u8, state: R3_PENDING, epoch: 0 });
    R3_LIVE.store(true, Ordering::Release);
    Ok(handle)
}

/// The device-service tick's half (folded into `service`): bring a PENDING stream's output up, notice an output the
/// kernel player took, and reap a stream whose owner exited.
fn r3_tick() {
    let (handle, pending, dead, taken, rate, ch, bits) = {
        let g = R3S.lock();
        let Some(s) = g.as_ref() else {
            R3_LIVE.store(false, Ordering::Release);
            return;
        };
        (s.handle, s.state == R3_PENDING, !(s.alive)(s.row, s.tgen), s.state == R3_ARMED && EPOCH.load(Ordering::Acquire) != s.epoch, s.rate, s.ch, s.bits)
    };
    if dead || taken {
        let s = R3S.lock().take();
        if let Some(s) = s {
            r3_end(s, if dead { "owner-exited" } else { "superseded" });
        }
        return;
    }
    if !pending {
        return;
    }
    if super::start_off_pump(r3_tick) { return; } let r = start(rate, ch, bits); // PUMPHDA (B1091): on the pump the start is POSTED to the `hda-start` task, which runs this tick itself (hda.rs tail). SINKALL: the Player is a mixer source now, never a second client of this stream
    let epoch = EPOCH.load(Ordering::Acquire);
    let mut g = R3S.lock();
    match g.as_mut().filter(|s| s.handle == handle) {
        Some(s) => match r {
            Ok(eff) => {
                s.state = R3_ARMED;
                s.epoch = epoch;
                serial_println!("[audio] arm handle={} eff_rate={} resampled={} -> ok", handle, eff, (eff != rate) as u8);
            }
            Err(why) => {
                s.state = R3_DEAD;
                serial_println!("[audio] arm handle={} eff_rate=0 resampled=0 -> refused=start-failed ({})", handle, why);
            }
        },
        None => {
            drop(g);
            if r.is_ok() {
                stream_stop(); // closed while it came up
            }
        }
    }
}

/// The caller's stream by handle: `(state, epoch, bytes per frame)`, or -EBADF.
fn r3_mine(handle: u64, row: usize, tgen: u64) -> Result<(u8, u32, usize), i64> {
    let g = R3S.lock();
    match g.as_ref() {
        Some(s) if s.handle as u64 == handle && s.row == row && s.tgen == tgen => Ok((s.state, s.epoch, s.ch as usize * s.bits as usize / 8)),
        _ => Err(una_abi::EBADF),
    }
}

/// `SYS_AUDIO_WRITE`'s body: whole frames of `data` into the ring (bytes taken), -EAGAIN while full or arming, -EIO a
/// dead stream; empty `data` = end of stream.
pub fn r3_write(handle: u64, row: usize, tgen: u64, data: &[u8]) -> i64 {
    let (state, epoch, frame) = match r3_mine(handle, row, tgen) {
        Ok(t) => t,
        Err(e) => return e,
    };
    match state {
        R3_PENDING => return una_abi::EAGAIN,
        R3_DEAD => return una_abi::EIO,
        _ => {}
    }
    if EPOCH.load(Ordering::Acquire) != epoch {
        return una_abi::EIO; // the kernel player took the output; the tick says so and frees the row
    }
    if data.is_empty() {
        finish();
        return 0;
    }
    let n = data.len() / frame.max(1) * frame.max(1);
    if n == 0 {
        return una_abi::EINVAL;
    }
    if feed(&data[..n]) == 0 { una_abi::EAGAIN } else { n as i64 }
}

/// `SYS_AUDIO_CLOSE`'s body: stop now and free the output. 0, or -EBADF.
pub fn r3_close(handle: u64, row: usize, tgen: u64) -> i64 {
    let s = {
        let mut g = R3S.lock();
        match g.as_ref() {
            Some(s) if s.handle as u64 == handle && s.row == row && s.tgen == tgen => g.take(),
            _ => return una_abi::EBADF,
        }
    };
    if let Some(s) = s {
        r3_end(s, "close");
    }
    0
}

/// `SYS_AUDIO_POS`'s body: `what` = AUDIO_POS_PLAYED (source frames played, 0 until the stream runs) or
/// AUDIO_POS_UNDERRUNS. -EBADF, -EINVAL, -EIO a dead stream.
pub fn r3_pos(handle: u64, row: usize, tgen: u64, what: u64) -> i64 {
    let (state, epoch, _) = match r3_mine(handle, row, tgen) {
        Ok(t) => t,
        Err(e) => return e,
    };
    if what != una_abi::AUDIO_POS_PLAYED && what != una_abi::AUDIO_POS_UNDERRUNS {
        return una_abi::EINVAL;
    }
    match state {
        R3_PENDING => 0,
        R3_DEAD => una_abi::EIO,
        _ if EPOCH.load(Ordering::Acquire) != epoch => una_abi::EIO,
        _ => {
            let (played, under) = r3_counts();
            if what == una_abi::AUDIO_POS_PLAYED { played as i64 } else { under as i64 }
        }
    }
}

// ── SINKALL (rmbp-ledger B767) — THE PLAYER'S SOURCE: the Player, the video's sound and `tests sinkall` ───────────────
// The Player's producer (`dec_feed`, from `play-dec`'s queue — PLAYSTARTGAP B805) writes ONE mixer source (`audio::mixer::open_fmt`, named `player`, or
// `video` for a video's sound) instead of the HDA stream; the mixer takes it to the chosen sink. [`PLAY`] is that
// source's id and the A/V clock's rate; [`PLAY_LIVE`] is "a play is in flight" (`busy`). `play_poll` (the service tick)
// reads the source's account and, once drained, closes it and gives the verdict (`report` / `dec_report`). Every lock
// here is held for a copy, never across a mixer call.

struct Src {
    id: u32,
    rate: u32,
    written: u64,
    played: u64,
    /// The last time the sink played a frame of this source (the stall guard's clock).
    moved_ms: u64,
}
static PLAY: crate::sync::Mutex<Option<Src>> = crate::sync::Mutex::new(None);
static PLAY_LIVE: AtomicBool = AtomicBool::new(false);

/// Open the play's mixer source (a previous one is closed: the new play supersedes it). The mixer resamples: the
/// effective rate is its 48 kHz.
fn src_open(name: &'static str, rate: u32, ch: u8, bits: u8) -> Result<u32, &'static str> {
    let _ = src_close();
    let id = crate::audio::mixer::open_fmt(name, rate, ch, bits, crate::audio::mixer::UNITY)?;
    *PLAY.lock() = Some(Src { id, rate, written: 0, played: 0, moved_ms: crate::arch::ms() });
    PLAY_LIVE.store(true, Ordering::Release);
    Ok(crate::audio::mixer::RATE)
}

fn src_id() -> Option<u32> {
    PLAY.lock().as_ref().map(|s| s.id)
}

/// Source-format bytes into the play's source: the bytes taken (whole frames; 0 = full, or no play).
fn src_feed(data: &[u8]) -> usize {
    match src_id() {
        Some(id) => crate::audio::mixer::write(id, data),
        None => 0,
    }
}

/// The play has no more frames: what its source holds plays out.
fn src_end() {
    if let Some(id) = src_id() {
        crate::audio::mixer::end(id);
    }
}

/// Close the play's source now: its final account.
fn src_close() -> Option<crate::audio::mixer::Played> {
    let s = PLAY.lock().take()?;
    crate::audio::mixer::close(s.id)
}

/// The service tick's half: follow the play's source; once the sink has played it out, close it and give the verdict.
fn play_poll() {
    let Some(id) = src_id() else { return };
    let st = crate::audio::mixer::state(id);
    if let Some(p) = st.filter(|p| !p.drained) {
        if let Some(s) = PLAY.lock().as_mut().filter(|s| s.id == id) {
            if p.played != s.played {
                s.moved_ms = crate::arch::ms();
            }
            s.written = p.written;
            s.played = p.played;
        }
        return;
    }
    let mine = {
        let mut g = PLAY.lock();
        if g.as_ref().map(|s| s.id) == Some(id) { g.take() } else { None }
    };
    if mine.is_none() {
        return;
    }
    let sink = crate::audio::mixer::output().unwrap_or("none");
    let p = crate::audio::mixer::close(id).or(st).unwrap_or_default();
    report(&p, sink);
    coded_report(&p, sink);
    PLAY_LIVE.store(false, Ordering::Release);
}

/// The play is stuck: frames written that the sink has not played, not paused, and none played for 2 s.
fn play_stalled() -> bool {
    let Some(g) = PLAY.try_lock() else { return false };
    let Some(s) = g.as_ref() else { return false };
    !PAUSED.load(Ordering::Acquire) && s.written > s.played && crate::arch::ms().saturating_sub(s.moved_ms) > 2_000
}

/// (source frames written, played) of the play, as last polled.
fn play_counts() -> (u64, u64) {
    PLAY.lock().as_ref().map_or((0, 0), |s| (s.written, s.played))
}

/// The HDA stream's epoch: bumped by every `start` (the test's direct-write count: every bump is the mixer's open).
pub fn epoch() -> u32 {
    EPOCH.load(Ordering::Acquire)
}

/// `tests sinkall`'s Player leg: the Player's source fns minus the file read — [`fixture_source`] opens it (48 kHz
/// stereo 16-bit) as `name` (`player` | `video`), [`fixture_feed`] writes a 440 Hz sine into it up to `upto` frames
/// (as far as the source takes now), [`fixture_end`] ends it; `play_poll` closes it as it closes a file's.
static FIX_FRAMES: AtomicU64 = AtomicU64::new(0);

pub fn fixture_source(name: &'static str) -> Result<u32, &'static str> {
    FIX_FRAMES.store(0, Ordering::Release);
    src_open(name, 48_000, 2, 16)
}

/// Frames of the fixture written so far, after writing up to `upto`.
pub fn fixture_feed(upto: u64) -> u64 {
    let mut f = FIX_FRAMES.load(Ordering::Acquire);
    let mut chunk = [0u8; 480 * 4];
    while f < upto {
        let n = (upto - f).min(480) as usize;
        for i in 0..n {
            let b = (alert_partial(f as usize + i, 440, 6000) as i16).to_le_bytes();
            chunk[i * 4..i * 4 + 4].copy_from_slice(&[b[0], b[1], b[0], b[1]]);
        }
        let took = src_feed(&chunk[..n * 4]);
        f += (took / 4) as u64;
        if took < n * 4 {
            break;
        }
    }
    FIX_FRAMES.store(f, Ordering::Release);
    f
}

pub fn fixture_end() {
    src_end();
}

// ── NLE4BKERNEL (rmbp-ledger B896) — TAIL-APPENDED: `start` refuses a stream whose codec rate is not its source's ──────────
// Owner: Stria (CODEX §2), the HDA driver's one stream. `feed`'s nearest-sample resampler (out k at source frame k * src /
// eff) was dead: the stream's one client, the mixer's HDA output, opens 48 kHz (`r3_open(48000, 2, 16)`) and `gate` falls
// back to 48 kHz when the codec refuses a rate, so src == eff on every live stream. The loop is deleted (the seat's MEASURE:
// option B) and `start` is narrowed: a stream whose codec rate differs from its source's is refused here by name and
// stopped. A converter for a native-rate master is MIXNATIVE's (owed, handlers.md §5 NLE4b).

/// `start`'s refusal of a stream whose codec rate is not its source's: say so, stop the armed stream, Err.
fn rate_refused(s: crate::sync::MutexGuard<'_, St>) -> Result<u32, &'static str> {
    let (src, eff) = (s.src_rate, s.eff_rate);
    drop(s);
    serial_println!("[play] start: rate mismatch src={} eff={} refused (NLE4BKERNEL B896)", src, eff);
    stream_stop();
    Err("rate mismatch")
}

// ── ZENBOOKACPPLAY (zenbook-ledger Z47) — TAIL-APPENDED: the armed stream's facts for the ALC294 arm's play line ──────────
// `hda::alc_play` (hda.rs file tail) reads whether `gate` armed the stream it just handed over, under `ring::DEV` in the
// census's own task — the DEV -> ST direction `probe` -> `run_tone` -> `gate` already takes (BP-audio §3, HDARING).

/// `(effective rate, BDL entries)` while `gate` has armed the stream, else None.
pub(super) fn armed_facts() -> Option<(u32, usize)> {
    let s = ST.lock();
    if s.armed { Some((s.eff_rate, ENTRIES)) } else { None }
}
