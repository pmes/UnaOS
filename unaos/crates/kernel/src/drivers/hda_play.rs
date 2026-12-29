//! PLAYWAV (R75) — a streaming PCM path on the HDA output stream.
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
//! fixtures' tone and the alert are mixer SOURCES; no sound file is read or decoded here (STRIACUT SR10301) (the
//! "THE PLAYER'S SOURCE" section): the sink the person chose — HDA, USB or Bluetooth — is the only writer of a speaker.
use super::tone::*;
use super::*;
use alloc::collections::VecDeque;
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

/// The PLAYER's stop (idempotent): its mixer source closes now. The HDA
/// stream is the mixer's and is left alone (SINKALL: the stop split — a re-armed output never ends a play).
pub fn stop() {
    let _ = src_close();
    PAUSED.store(false, Ordering::Release);
    PLAY_LIVE.store(false, Ordering::Release);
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

/// The service tick (folded at the top of `probe_after_root`): the alert, the ring-3 stream, the source's account, ring refill.
pub fn service() {
    super::amp::tick(); // AUDIO8 (B329) M1: the amp's idle hold-off (idle cost: one atomic load)
    if ALERT.load(Ordering::Acquire) { alert_play(); } if ALERT_SRC.load(Ordering::Acquire) != 0 { alert_poll(); } // NOTIFYPANE (B435): a latched alert sound (idle cost: one atomic load); SINKALL: the sounding alert's source closed once drained
    if R3_LIVE.load(Ordering::Acquire) { r3_tick(); } // STRIAMETAL (B618): the ring-3 stream's arm and its owner's reap (idle cost: one atomic load)
    if !ACTIVE.load(Ordering::Acquire) && !PLAY_LIVE.load(Ordering::Acquire) { return; }
    play_poll();
    let fin = { let Some(mut s) = ST.try_lock() else { return }; ring_pump(&mut s); s.done && s.armed };
    if fin {
        let mut s = ST.lock();
        s.armed = false;
        ACTIVE.store(false, Ordering::Release);
    }
}

// ── `tests playwav` — 2 s of a 440 Hz stereo tone through the mixer and the ring ──────────────────

/// `tests playwav`: [`fixture_source`]'s tone, 2 s, written as the source takes it and played out by the sink.
pub fn selftest() {
    const N: u64 = 96_000;
    // AUDIO7 M4 / SINKALL: the completion is the source's drain (`play_poll`), not a wall clock. The loop ends on that, or
    // on a STALL (`play_stalled`: frames written, none played for 2 s). No codec = SKIP.
    if let Err(r) = fixture_source("player") {
        serial_println!(":: PLAYWAV: path=tone reason=no-codec ({}) -> SKIP ::", r);
        return;
    }
    let mut fed = false;
    while busy() {
        if !fed && fixture_feed(N) >= N {
            fixture_end();
            fed = true;
        }
        service();
        if play_stalled() {
            let (w, pl) = play_counts();
            stop();
            serial_println!(":: PLAYWAV: path=tone reason=stalled written={} played={} sink={} -> FAIL ::", w, pl, crate::audio::mixer::output().unwrap_or("none"));
            return;
        }
        delay_us(2_000);
    }
    let p = LAST.lock().unwrap_or_default();
    let ok = p.written == N && p.underruns == 0 && p.drained;
    serial_println!(":: PLAYWAV: path=tone rate=48000 ch=2 bits=16 secs={}.{} under={} -> {} :: frames={} played={} done={} ::", p.written / 48_000, p.written % 48_000 / 4_800, p.underruns, if ok { "PASS" } else { "FAIL" }, p.written, p.played, p.drained as u8);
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

/// Milliseconds by the TSC when it is calibrated: [`pump_until`]'s clock.
fn tms() -> u64 {
    let hz = crate::arch::apic::tsc_hz();
    if hz >= 1000 { crate::arch::now_cycles() / (hz / 1000) } else { crate::arch::ms() }
}

// ── PLAYER (rmbp-ledger B419) — a kernel source's transport: pause, position ───────────────────────────────────────
// STRIACUT (LEDGER SR10301): the kernel decodes no sound file. The WAV pump, the coded decode task, its seek and its
// queue are gone from here; /apps/STRIA.ELF opens, decodes and seeks (crates/user-stria, media.rs `Sound`).

static PAUSED: AtomicBool = AtomicBool::new(false);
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

/// Is a kernel source playing or draining?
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

/// Drive the service tick from a typed fixture until `until()` holds or `ms` pass (`tests sinkall`).
pub fn pump_until(ms: u64, until: impl Fn() -> bool) -> bool {
    let t0 = tms();
    loop {
        service();
        if until() { return true; }
        if tms().saturating_sub(t0) > ms { return false; }
        delay_us(2_000);
    }
}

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

/// One partial of the chime at sample `n` (Bhaskara's sine), amplitude `amp`.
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

/// The HDA / play fixtures behind `tests`, once (SOUNDOPENERS B500: the U7x→U8x demo chain that registered them never runs
/// on the metal boot; `tests::register` refuses a duplicate name, so that chain's line is harmless where it does run).
pub fn ensure_tests() {
    static DONE: AtomicBool = AtomicBool::new(false);
    if DONE.swap(true, Ordering::AcqRel) {
        return;
    }
    crate::tests::register("hda", super::hda_tone_test_default);
    crate::tests::register("hdaboth", super::hda_tone_test_both);
    crate::tests::register("hda220", super::hda_tone_test_220);
    crate::tests::register("hda880", super::hda_tone_test_880);
    crate::tests::register("hda1", super::hda_tone_test_m0);
    crate::tests::register("hda2", super::hda_tone_test_m1);
    crate::tests::register("playwav", selftest);
}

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
    if super::start_off_pump(r3_tick) { return; }
    // One start per stream: the posted task and a caller that ticks off the pump (a fixture's `pump_until`) can both be here
    // (STRIACUT SR10301: `tests sinkall` counted nine starts for eight opens).
    static STARTING: AtomicBool = AtomicBool::new(false);
    if STARTING.swap(true, Ordering::AcqRel) { return; }
    if !R3S.lock().as_ref().is_some_and(|s| s.handle == handle && s.state == R3_PENDING) { return STARTING.store(false, Ordering::Release); }
    let r = start(rate, ch, bits); // PUMPHDA (B1091): on the pump the start is POSTED to the `hda-start` task, which runs this tick itself (hda.rs tail). SINKALL: the Player is a mixer source now, never a second client of this stream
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
    STARTING.store(false, Ordering::Release);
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
// A kernel play (the fixtures', since STRIACUT SR10301) writes ONE mixer source (`audio::mixer::open_fmt`) instead of the HDA stream; the mixer takes it to the chosen sink. [`PLAY`] is that
// source's id and the A/V clock's rate; [`PLAY_LIVE`] is "a play is in flight" (`busy`). `play_poll` (the service tick)
// reads the source's account and, once drained, closes it and gives the verdict (`[play] done …`, [`LAST`]). Every lock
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
/// The final account of the last source that drained.
static LAST: crate::sync::Mutex<Option<crate::audio::mixer::Played>> = crate::sync::Mutex::new(None);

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
    serial_println!("[play] done source=player sink={} written={} played={} underruns={} drained={}", sink, p.written, p.played, p.underruns, p.drained as u8);
    *LAST.lock() = Some(p);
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

/// `tests sinkall`'s Player leg: the Player's source fns — [`fixture_source`] opens it (48 kHz
/// stereo 16-bit) as `name` (`player` | `video`), [`fixture_feed`] writes a 440 Hz sine into it up to `upto` frames
/// (as far as the source takes now), [`fixture_end`] ends it; `play_poll` closes it once drained.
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
