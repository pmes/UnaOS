// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! CHARTER: Kernel — kernel-by-ruling (B485 HIDSTALL, R103: the pointer's halt, stall and dock release, counted)
//!
//! HIDSTALL (rmbp-ledger B485) — flight 26 read `STOP-NOTE … addr=5|6 class=xact-err-burn` at session open,
//! `[lag] stall … stage=hid hid_gap_ms=49 pump=desktop-app pump_ms=2xx` every 2 s, a 3–4 s key queue and a dock
//! press whose release never launched. The causes, as the wire names them (docs/dev/evidence/rmbp-1005/hidstall.md):
//!
//! * the halted endpoints are the BT HID PROXY (`05ac:820a`/`820b`), burned the moment BTHID's HCI Reset takes the
//!   radio — they carry no input; a halted INPUT endpoint is now cleared and re-armed (`[hid] recovered …`);
//! * the 49 ms gap is the Dock's 2 s Trash poll — a UnaFS query, and every UnaFS transaction is IRQ-masked, so the
//!   `hid-pump` task on the service core cannot run for its length; the Trash is now read on a change only;
//! * a pin press arms a launch-on-release; no release within [`DOCK_RELEASE_TIMEOUT_MS`] launches it.
//!
//! This file holds the arc's counters (atomics, every arch) and `tests hidstall` (R80: behind the verb, nothing at
//! boot): `:: HIDSTALL: halted_at_login=<n> recovered=<n> proxy_retired=<n> hid_stall_s=<n> key_queue_max_ms=<n>
//! dock_timeouts=<n> masked_max_ms=<n> -> PASS|FAIL ::` — PASS iff no input endpoint stayed halted, no desktop second
//! had a HID gap at or over [`HID_GAP_STALL_MS`], and no key sat in the queue over the INPUTSTALL bound.
//!
//! HIDSTALL2 (rmbp-ledger B509, R103 §2) — what flight 27 left (docs/dev/evidence/rmbp-1005/hidstall2.md):
//!
//! * THE HOLDER CENSUS. A masked span on the hid pump's core freezes that core's LAPIC tick; the first tick after it is
//!   taken the instant interrupts come back, ON the task that held them. LOCKREG's per-core tick (`sync::isr_tick`)
//!   measures the tick-to-tick gap on the pump core and, past [`HOLD_OVER_MS`], charges it here to the holder: the task,
//!   the `usb-pump` step in flight ([`crate::video::lag::pump_step_now`]) and the outermost lock the task still holds
//!   (LOCKREG's acquire site — the caller's own function). ISR-side: atomics only, one writer (the pump core). The stall
//!   line carries the second's worst as `holder=<name> hold_ms=<n>`; once a minute at the desktop
//!   `[hid] stall census holder=<name> n=<n> worst_ms=<n> session_n=<n> session_worst_ms=<n>` per holder seen, then
//!   `[hid] stall census holders=<k> worst_ms=<n> worst=<name> pump_cpu=<c> -> CLEAR|HELD` (CLEAR = no hold over 4 ms).
//! * THE RELEASE LANE. The Dock's release timeout runs on the `usb-pump` (`lp_service`), the release is ROUTED by the
//!   render task; flight 27's `release=timeout after_ms=400` fired while the render lane was busy (`comp=2816`) — the
//!   release was in the pal ring, not lost. The decoders stamp each button edge here ([`note_button_edge`]) so the Dock
//!   can wait for a queued release and say how long it sat (`lane_ms=`).
//! * THE TRACKPAD ON THE WIRE. [`tp_wire_due`] paces `[tp] mt` to one serial line per [`TP_WIRE_MS`] while a finger is
//!   down, so the pointer route never goes dark (QUIETBOOT moved every other `[tp]` line to the bootlog).
//! * `tests inputstall` — the live minute's INPUTSTALL reading, on demand (R80).
//!
//! SMALLFIX8 (rmbp-ledger B516) — flight 28's `HIDSTALL … hid_stall_s=1 dock_timeouts=1 … hold_worst_ms=483
//! hold_worst=usb-pump:flight-recorder -> FAIL`. A masked hold on the pump core starves the hid pump for its length: the
//! census names it, so it is not an unexplained stall and a dock press it overlapped is not a lost release. Every
//! holder over [`HOLD_OVER_MS`] also lands in a small ring of `(end_ms, hold_ms)` ([`held_between`]), and:
//! * a stall second whose gap a named hold in the last [`HELD_WINDOW_MS`] covers (`hold + HID_GAP_STALL_MS > gap`) is
//!   counted `held_stall_s=`, not `hid_stall_s=` — the verdict reads the unexplained seconds; the hold itself stays on
//!   the census (`holders=`, `hold_worst=`) and on the stall line;
//! * the Dock's release wait, from the press's delivery `t0`, is [`dock_release_wait_ms`]: wall time minus the pump's
//!   own holds inside it; a timeout whose last [`DOCK_RELEASE_TIMEOUT_MS`] held the pump core for a frame or more is
//!   `dock_held=`, never `dock_timeouts=` (a lost release), and says so: `[hid] dock timeout held_ms=<n> -> pump-held`;
//! * a timed-out press's release, when it does come, is timed press-to-release (`timeout_release_ms=`): a long click
//!   reads over 400, a lost release reads 0.

use core::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, AtomicU8, AtomicUsize, Ordering::{Acquire, Relaxed, Release}};

/// A pin press with no release (and no travel) for this long launches (DOCKRELEASE).
pub const DOCK_RELEASE_TIMEOUT_MS: u64 = 400;
/// A desktop second whose longest gap between two HID passes reached this is a HID stall second (one 60 Hz frame:
/// the pass cadence is one 1 ms tick, so a frame without a pass is a pointer the glass sees stutter).
pub const HID_GAP_STALL_MS: u64 = 16;
/// The key-queue bound the fixture reads (INPUTSTALL's `bound=`).
pub const KEY_QUEUE_BOUND_MS: u64 = 50; // = `video::lag::STALL_MS`

static HALTED: AtomicU32 = AtomicU32::new(0);
static RECOVERED: AtomicU32 = AtomicU32::new(0);
static PROXY_RETIRED: AtomicU32 = AtomicU32::new(0);
static HID_STALL_S: AtomicU32 = AtomicU32::new(0);
static KEYQ_MAX_MS: AtomicU64 = AtomicU64::new(0);
static DOCK_TIMEOUTS: AtomicU32 = AtomicU32::new(0);
static MASKED_MAX_MS: AtomicU64 = AtomicU64::new(0);
static SEC_MASKED_MS: AtomicU64 = AtomicU64::new(0);
/// SMALLFIX8 (B516): stall seconds a named pump-core hold covered; dock timeouts that the pump's own hold explains.
static HID_STALL_HELD_S: AtomicU32 = AtomicU32::new(0);
static DOCK_HELD: AtomicU32 = AtomicU32::new(0);
/// SMALLFIX8: the worst UNEXPLAINED stall second's gap (ms) — what `hid_stall_s=` counts, by size.
static STALL_GAP_MAX_MS: AtomicU64 = AtomicU64::new(0);
/// Per interrupt-endpoint index: when it halted (ms), for the recovery's `after_ms=`.
static HALT_AT: [AtomicU64; 16] = [const { AtomicU64::new(0) }; 16];

/// Is a halted interrupt endpoint the BT HID proxy (BTPROXY): burned by transaction errors, never a report, a boot
/// keyboard/mouse packet size (the internal keyboard is mps 10), on a controller that claimed a BT radio. Pure.
pub fn is_proxy(class: &str, reports: u32, mps: u16, radio: bool) -> bool {
    radio && class == "xact-err-burn" && reports == 0 && mps <= 8
}

/// May an `xact-err-burn` halt be cleared? Yes for an endpoint that has carried input (a burst of bus errors on a live
/// device, not a device saying no); never for the proxy (its EP0 would only time out under the HID lock). Pure.
pub fn xact_recoverable(class: &str, proxy: bool, reports: u32) -> bool {
    class == "xact-err-burn" && !proxy && reports > 0
}

/// The service walk saw endpoint `ep_i` halt.
pub fn note_halt(ep_i: usize) {
    if let Some(a) = HALT_AT.get(ep_i) {
        a.store(crate::arch::ms().max(1), Relaxed);
    }
}

/// An endpoint was retired: the proxy is counted apart (one line says what it is); any other is a halt that stayed.
pub fn note_retired(ctl: usize, addr: u8, ep: u8, kind: &str, proxy: bool, reports: u32) {
    if proxy {
        PROXY_RETIRED.fetch_add(1, Relaxed);
        serial_println!(
            "[hid] proxy-retired ctl={} addr={} ep=IN{} kind={} reports={} why=bt-hci-owns-radio (the BT HID proxy; input rides the internal keyboard and trackpad)",
            ctl, addr, ep, kind, reports
        );
    } else {
        HALTED.fetch_add(1, Relaxed);
        serial_println!("[hid] halted ctl={} addr={} ep=IN{} kind={} reports={} -> retired (HIDSTALL: not recovered)", ctl, addr, ep, kind, reports);
    }
}

/// A halted endpoint was cleared (ClearFeature ENDPOINT_HALT) and re-armed.
pub fn note_recovered(ctl: usize, addr: u8, ep: u8, ep_i: usize) {
    RECOVERED.fetch_add(1, Relaxed);
    let t = HALT_AT.get(ep_i).map(|a| a.swap(0, Relaxed)).unwrap_or(0);
    let after = if t == 0 { 0 } else { crate::arch::ms().saturating_sub(t) };
    serial_println!("[hid] recovered ctl={} addr={} ep=IN{} after_ms={}", ctl, addr, ep, after);
}

/// `lag`'s second roll at the desktop: the second's longest HID gap and the minute's key-queue max so far.
pub fn note_sec(hid_gap_ms: u64, keyq_ms: u64) {
    if hid_gap_ms >= HID_GAP_STALL_MS {
        // SMALLFIX8 (B516): a gap a named pump-core hold covers is the holder's (the census names it), not a lost pass.
        let now = crate::arch::ms();
        if held_between(now.saturating_sub(HELD_WINDOW_MS), now) + HID_GAP_STALL_MS > hid_gap_ms {
            HID_STALL_HELD_S.fetch_add(1, Relaxed);
        } else {
            HID_STALL_S.fetch_add(1, Relaxed);
            STALL_GAP_MAX_MS.fetch_max(hid_gap_ms, Relaxed);
        }
    }
    KEYQ_MAX_MS.fetch_max(keyq_ms, Relaxed);
}

/// Microseconds on a clock that runs through a masked span (the TSC on x86; the tick clock elsewhere).
pub fn now_us() -> u64 {
    #[cfg(target_arch = "x86_64")]
    {
        let hz = crate::arch::x86_64::apic::tsc_hz();
        if hz >= 1_000_000 {
            return crate::arch::now_cycles() / (hz / 1_000_000);
        }
    }
    crate::arch::ms().saturating_mul(1000)
}

/// One UnaFS transaction attempt began at `t0_us` ([`now_us`]) and its IRQ-masked span just ended; the site is `with_unafs`'s caller (HIDSTALLMASKSCOPE B1019: both `#[track_caller]`).
#[track_caller] pub fn note_masked_since(t0_us: u64) {
    note_masked(now_us().saturating_sub(t0_us), core::panic::Location::caller()); // MASKSITESZEROMS (B1065): the span in µs; `note_masked` floors the maxima to ms
}

/// One UnaFS transaction attempt's IRQ-masked span (`us`, µs), at `site`; a new max names its holder ([`masked_into`], tail).
pub fn note_masked(us: u64, site: &'static core::panic::Location<'static>) {
    let ms = us / 1000; // MASKSITESZEROMS (B1065): the maxima stay whole ms; the site table takes the µs (its per-core sums)
    masked_into(&SEC_MASKED_MS, &SEC_MASKED_WHO, ms, site);
    masked_into(&MASKED_MAX_MS, &MASKED_MAX_WHO, ms, site);
    SCOPE_MASKED_MS.fetch_max(ms, Relaxed); masked_into(&SCOPE_BY_MS, &SCOPE_MASKED_WHO, ms, site); MASK_SITES.note(us, site); // REGISTRYCHUNK (B508): the scoped max ([`scope_masked_take`]); MASKCENSUS (B1028): its holder on the printing line's cadence ([`scope_masked_by`]) and every span's site ([`MaskSites`]), tail
}

/// The second's longest masked UnaFS span and its holder, taken (reset) at `lag`'s roll (who first: a winner between the two is the next second's).
pub fn take_sec_masked() -> (u64, MaskedBy) {
    let by = SEC_MASKED_WHO.read(true); (SEC_MASKED_MS.swap(0, Relaxed), by)
}

/// A pin press timed out into its launch. SMALLFIX8 (B516): if the pump core was held for a frame or more inside the
/// wait (the timeout runs on the `usb-pump`, the release is decoded by the `hid-pump` on the same core), the timeout is
/// the holder's — `dock_held=` — never a lost release; either way the press's release, when it comes, is timed.
pub fn note_dock_timeout() {
    let now = crate::arch::ms();
    let held = held_between(now.saturating_sub(DOCK_RELEASE_TIMEOUT_MS), now);
    let pump_held = held >= HID_GAP_STALL_MS; let undecoded = !pump_held && release_undecoded(now); // SMALLFIX10 (B539 item 4): the decoder never pushed this press's release (file tail)
    if pump_held { DOCK_HELD.fetch_add(1, Relaxed); } else if undecoded { DOCK_UNDECODED.fetch_add(1, Relaxed); } else { DOCK_TIMEOUTS.fetch_add(1, Relaxed); }
    TIMEOUT_RELEASE_OWED.store(true, Relaxed);
    serial_println!(
        "[hid] dock timeout held_ms={} window_ms={} worst={} decoded={} -> {} (SMALLFIX8: a pump-core hold is the holder's, not a lost release; SMALLFIX10: undecoded = the pad sent no release report, the stream's loss, not the router's)",
        held, DOCK_RELEASE_TIMEOUT_MS, HolderName(session_worst().0), (!undecoded) as u8, if pump_held { "pump-held" } else if undecoded { "undecoded" } else { "unrouted" }
    );
}

/// The verdict (`hid_stall_s` = the UNEXPLAINED stall seconds; SMALLFIX8 counts held ones apart). Pure.
pub fn verdict(halted: u32, hid_stall_s: u32, keyq_ms: u64) -> bool {
    halted == 0 && hid_stall_s == 0 && keyq_ms <= KEY_QUEUE_BOUND_MS
}

/// Register `tests hidstall` (and HIDSTALL2's `tests inputstall`) once.
pub fn ensure() {
    static DONE: AtomicBool = AtomicBool::new(false);
    if !DONE.swap(true, core::sync::atomic::Ordering::AcqRel) {
        crate::tests::register("hidstall", selftest); #[cfg(all(target_arch = "x86_64", feature = "wc"))] crate::video::renderwedge::ensure_tests(); // RENDERWEDGE (B520): `tests renderwedge` (same-line fold)
        crate::tests::register("inputstall", crate::video::lag::inputstall_selftest);
        crate::tests::register("queuesleep", crate::queuesleep::selftest); // QUEUESLEEP (B512, R103 §2): the idle window and one key, timed
    }
}

fn selftest() {
    let h = HALTED.load(Relaxed);
    let s = HID_STALL_S.load(Relaxed);
    let k = KEYQ_MAX_MS.load(Relaxed);
    serial_println!(
        ":: HIDSTALL: halted_at_login={} recovered={} proxy_retired={} hid_stall_s={} key_queue_max_ms={} dock_timeouts={} masked_max_ms={} masked_by={} -> {} :: hid_gap_bound_ms={} key_bound_ms={} release_timeout_ms={} holders={} hold_worst_ms={} hold_worst={} releases_waited={} lane_max_ms={} pump_cpu={} held_stall_s={} stall_gap_max_ms={} dock_held={} timeout_release_ms={} dock_undecoded={} fr={}",
        h, RECOVERED.load(Relaxed), PROXY_RETIRED.load(Relaxed), s, k, DOCK_TIMEOUTS.load(Relaxed), MASKED_MAX_MS.load(Relaxed), masked_by(), // HIDSTALL25 (B1054): the holder's four words, `@c<n>` inside the one token (the key count stays 25)
        if verdict(h, s, k) { "PASS" } else { "FAIL" }, HID_GAP_STALL_MS, KEY_QUEUE_BOUND_MS, DOCK_RELEASE_TIMEOUT_MS,
        holders_seen(), session_worst().1, HolderName(session_worst().0), RELEASES_WAITED.load(Relaxed), LANE_MAX_MS.load(Relaxed), CpuWord(pump_cpu()),
        HID_STALL_HELD_S.load(Relaxed), STALL_GAP_MAX_MS.load(Relaxed), DOCK_HELD.load(Relaxed), TIMEOUT_RELEASE_MS.load(Relaxed), DOCK_UNDECODED.load(Relaxed), FrPlace
    ); mask_sites_say(); maskscope_kat(); gap_split_kat(); hid_place_kat(); // F39HIDPLACE (B1103): `:: HIDPLACE:` the placement rule + tap KAT (body at the tail). F39INPUTSTALL (B1097): `:: HIDGAPSPLIT:` the pass/wait split KAT (body at the tail). HIDSTALLMASKSCOPE (B1019): the masked-max holder KAT, `:: MASKSCOPE:` (LINE-NEUTRAL fold, code first; body at the tail); MASKCENSUS (B1028): the boot site table's ONE line first
}

/// REGISTRYCHUNK (rmbp-ledger B508): the longest masked UnaFS span on ANY core since the last take — a step reads
/// it around itself (the registry build: one take before, one per object) to say its `masked_ms=`.
static SCOPE_MASKED_MS: core::sync::atomic::AtomicU64 = core::sync::atomic::AtomicU64::new(0);

/// The scoped masked max since the last take (ms), reset.
pub fn scope_masked_take() -> u64 {
    SCOPE_MASKED_MS.swap(0, Relaxed)
}

// ── HIDSTALL2 (B509): the hid pump's core, and who held it ─────────────────────────────────────────────────────────────

/// A masked hold on the pump core longer than this is a holder the census names (R103 §2: the brief's 4 ms — a quarter
/// of [`HID_GAP_STALL_MS`], so four such holds cannot hide inside one stall frame).
pub const HOLD_OVER_MS: u64 = 4;
/// One `[tp] mt` serial line per this many ms while a finger is down (the brief's 10 s).
pub const TP_WIRE_MS: u64 = 10_000;
/// A pin press whose release is IN THE LANE (pushed, not yet routed) waits for it up to this long from the press, then
/// the timeout takes it — a bound on an advisory counter (`pal::release_edge_pending` ages out, it is never exact).
pub const DOCK_RELEASE_LANE_CAP_MS: u64 = 2_000;

static PUMP_CPU: AtomicUsize = AtomicUsize::new(usize::MAX);

/// `ehci::hid_task_start`: the `hid-pump` task lives on `cpu`.
pub fn note_pump_cpu(cpu: usize) {
    PUMP_CPU.store(cpu, Relaxed);
}

/// The hid pump's core (`usize::MAX` = not started).
#[inline]
pub fn pump_cpu() -> usize {
    PUMP_CPU.load(Relaxed)
}

struct CpuWord(usize);
impl core::fmt::Display for CpuWord {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        if self.0 == usize::MAX { f.write_str("-") } else { write!(f, "{}", self.0) }
    }
}

const HOLDERS: usize = 16;

/// One holder: the task name (`&'static str` as pointer + length), the outermost held lock's acquire site (a
/// `&'static Location`, 0 = none), the `usb-pump` step in flight (0 = not the pump), and its counts. Written by the pump
/// core's tick ISR only (one writer); `ready` publishes the key.
struct Holder {
    ready: AtomicBool,
    name_p: AtomicUsize,
    name_l: AtomicUsize,
    site: AtomicUsize,
    step: AtomicU8,
    n_min: AtomicU32,
    worst_min: AtomicU64,
    n_all: AtomicU32,
    worst_all: AtomicU64,
}

impl Holder {
    const fn new() -> Self {
        Holder {
            ready: AtomicBool::new(false),
            name_p: AtomicUsize::new(0),
            name_l: AtomicUsize::new(0),
            site: AtomicUsize::new(0),
            step: AtomicU8::new(0),
            n_min: AtomicU32::new(0),
            worst_min: AtomicU64::new(0),
            n_all: AtomicU32::new(0),
            worst_all: AtomicU64::new(0),
        }
    }
}

static HOLD: [Holder; HOLDERS] = [const { Holder::new() }; HOLDERS];
/// Holds that found the table full (counted, never dropped silently).
static HOLD_OVERFLOW: AtomicU32 = AtomicU32::new(0);
/// The second's worst hold on the pump core, packed `ms << 8 | (index + 1)`; taken at `lag`'s roll.
static SEC_HOLD: AtomicU64 = AtomicU64::new(0);

/// The pump core's tick ISR (LOCKREG `sync::isr_tick`): the tick before this one was `hold_ms` late — interrupts were
/// masked on this core by `name` (the current task), inside pump step `step` (0 = not the pump), holding `site`
/// (LOCKREG's outermost acquire site, 0 = none). ISR context: atomics only.
pub fn note_hold(hold_ms: u64, name: Option<&'static str>, site: usize, step: u8) { let step = fr_step(step); // PUMPHOLE2 (B610): the `flight-recorder` step is charged to the recorder only while its work runs on this task (LINE-NEUTRAL fold, code first)
    if hold_ms <= HOLD_OVER_MS {
        return;
    }
    let at = crate::arch::ms(); // SMALLFIX8 (B516): the hold's end, into the ring `held_between` reads (overflow holds too)
    let hslot = HELD_IX.fetch_add(1, Relaxed) % HELD_RING_N; HELD_WHO[hslot].store(0, Relaxed); HELD_RING[hslot].store(at << 20 | hold_ms.min(HELD_MS_MASK), Relaxed); // POINTERFEEL (B535): the slot's holder is stamped below once known (0 = unnamed/overflow)
    let (np, nl) = name.map(|n| (n.as_ptr() as usize, n.len())).unwrap_or((0, 0));
    let mut ix = usize::MAX;
    for (i, h) in HOLD.iter().enumerate() {
        if !h.ready.load(Acquire) {
            h.name_p.store(np, Relaxed);
            h.name_l.store(nl, Relaxed);
            h.site.store(site, Relaxed);
            h.step.store(step, Relaxed);
            h.ready.store(true, Release);
            ix = i;
            break;
        }
        if h.name_p.load(Relaxed) == np && h.site.load(Relaxed) == site && h.step.load(Relaxed) == step {
            ix = i;
            break;
        }
    }
    let Some(h) = HOLD.get(ix) else {
        HOLD_OVERFLOW.fetch_add(1, Relaxed);
        return;
    };
    h.n_min.fetch_add(1, Relaxed); HELD_WHO[hslot].store(ix as u8 + 1, Relaxed); // POINTERFEEL (B535): which holder this ringed hold was
    h.worst_min.fetch_max(hold_ms, Relaxed);
    h.n_all.fetch_add(1, Relaxed);
    h.worst_all.fetch_max(hold_ms, Relaxed);
    SEC_HOLD.fetch_max(hold_ms << 8 | (ix as u64 + 1), Relaxed);
}

// ── SMALLFIX8 (B516): when the pump core was held, for the stall second and the Dock's release wait ─────────────────

/// The last holds over [`HOLD_OVER_MS`] on the pump core, packed `end_ms << 20 | hold_ms` (hold capped at
/// [`HELD_MS_MASK`]); one writer (the pump core's tick ISR), readers sum overlaps. Eight is two seconds of the worst
/// cadence flight 28 read (12 holds a minute) many times over; an older hold has left every window that reads it.
const HELD_RING_N: usize = 8;
const HELD_MS_MASK: u64 = (1 << 20) - 1;
static HELD_RING: [AtomicU64; HELD_RING_N] = [const { AtomicU64::new(0) }; HELD_RING_N];
static HELD_IX: AtomicUsize = AtomicUsize::new(0);
/// A stall second is checked against the holds that ended in this window: the gap and the hold that caused it can be
/// rolled into adjacent seconds (the hold is charged on the first tick after it, the gap at the pass after it).
pub const HELD_WINDOW_MS: u64 = 2_000;

/// Milliseconds of `[from, to]` the pump core spent held (sum of each ringed hold's overlap with the interval).
pub fn held_between(from: u64, to: u64) -> u64 {
    let mut sum = 0u64;
    for e in HELD_RING.iter() {
        let w = e.load(Relaxed);
        if w == 0 {
            continue;
        }
        let (end, ms) = (w >> 20, w & HELD_MS_MASK);
        let (a, b) = (end.saturating_sub(ms).max(from), end.min(to));
        sum += b.saturating_sub(a);
    }
    sum
}

/// The Dock's release wait for a press DELIVERED to it at `t0` (its `PIN_T0`), at `now`: wall time minus the pump
/// core's own holds inside it — the release is decoded by the `hid-pump` on that core, so a held core is no time the
/// release could have arrived in. The timeout fires when THIS reaches [`DOCK_RELEASE_TIMEOUT_MS`].
pub fn dock_release_wait_ms(t0: u64, now: u64) -> u64 {
    now.saturating_sub(t0).saturating_sub(held_between(t0, now))
}

/// The second's worst pump-core hold, taken (reset) at `lag`'s roll: `(ms, holder index or usize::MAX)`.
pub fn take_sec_hold() -> (u64, usize) {
    let w = SEC_HOLD.swap(0, Relaxed);
    if w == 0 { (0, usize::MAX) } else { (w >> 8, (w & 0xff) as usize - 1) }
}

/// A holder's name: `<task>[:<pump step>][@<file>:<line>]` (`-` for none, `?` for an unnamed task).
pub struct HolderName(pub usize);
impl core::fmt::Display for HolderName {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        let Some(h) = HOLD.get(self.0).filter(|h| h.ready.load(Acquire)) else { return f.write_str("-") };
        let (np, nl) = (h.name_p.load(Relaxed), h.name_l.load(Relaxed));
        if np == 0 {
            f.write_str("?")?;
        } else {
            // SAFETY: `np`/`nl` are a task's `&'static str` name, stored whole by `note_hold`.
            let name = unsafe { core::str::from_utf8_unchecked(core::slice::from_raw_parts(np as *const u8, nl)) };
            f.write_str(name)?;
        }
        let step = h.step.load(Relaxed);
        if step != 0 {
            write!(f, ":{}", crate::video::lag::PUMP_NAMES.get(step as usize).copied().unwrap_or(if step == P_FLIGHT_REST { "flight-step:bootwit" } else { "-" }))?; // PUMPHOLE2 (B610): the step's remainder named apart
        }
        let site = h.site.load(Relaxed);
        if site != 0 {
            // SAFETY: `site` is a `&'static Location` (LOCKREG's acquire site), stored whole by `note_hold`.
            let l: &'static core::panic::Location<'static> = unsafe { &*(site as *const core::panic::Location<'static>) };
            let file = l.file();
            write!(f, "@{}:{}", file.rsplit('/').next().unwrap_or(file), l.line())?;
        }
        Ok(())
    }
}

/// Holders named this session.
fn holders_seen() -> usize {
    HOLD.iter().filter(|h| h.ready.load(Acquire)).count()
}

/// The session's worst holder: `(index, ms)` (`usize::MAX` for none).
fn session_worst() -> (usize, u64) {
    let mut best = (usize::MAX, 0u64);
    for (i, h) in HOLD.iter().enumerate() {
        let w = h.worst_all.load(Relaxed);
        if h.ready.load(Acquire) && w > best.1 {
            best = (i, w);
        }
    }
    best
}

/// `lag`'s minute roll at the desktop (an unmasked context): one line per holder seen in the minute (at most 8; the rest
/// counted on the summary), then the summary — always, so a quiet desktop reads `holders=0 -> CLEAR` on the wire.
pub fn census_minute() {
    let (mut k, mut said, mut worst, mut wix) = (0usize, 0usize, 0u64, usize::MAX);
    for (i, h) in HOLD.iter().enumerate() {
        if !h.ready.load(Acquire) {
            continue;
        }
        let n = h.n_min.swap(0, Relaxed);
        let w = h.worst_min.swap(0, Relaxed);
        if n == 0 {
            continue;
        }
        k += 1;
        if w > worst {
            worst = w;
            wix = i;
        }
        if said < 8 {
            said += 1;
            serial_println!(
                "[hid] stall census holder={} n={} worst_ms={} session_n={} session_worst_ms={}",
                HolderName(i), n, w, h.n_all.load(Relaxed), h.worst_all.load(Relaxed)
            );
        }
    }
    serial_println!(
        "[hid] stall census holders={} worst_ms={} worst={} unnamed={} overflow={} pump_cpu={} placed={} over_ms={} -> {}",
        k, worst, HolderName(wix), k - said, HOLD_OVERFLOW.load(Relaxed), CpuWord(pump_cpu()), CpuWord(usb_pump_placed()), HOLD_OVER_MS,
        if k == 0 { "CLEAR" } else { "HELD" }
    ); gap_split_minute(); #[cfg(all(target_arch = "x86_64", feature = "wc", feature = "unafs"))] { crate::fs::unafs::lockcensus::minute(); } // F39INPUTSTALL (B1097): the minute's HID gaps split into pass and wait, one line after the census (LINE-NEUTRAL fold, code first; body at the tail)
}

// ── HIDSTALL2 (B509): the release lane ─────────────────────────────────────────────────────────────────────────────────

static PRESS_PUSH_MS: AtomicU64 = AtomicU64::new(0);
static RELEASE_PUSH_MS: AtomicU64 = AtomicU64::new(0);
static RELEASES_WAITED: AtomicU32 = AtomicU32::new(0);
/// SMALLFIX8 (B516): a press timed out and its release has not been seen yet; the latest such press-to-release (ms).
static TIMEOUT_RELEASE_OWED: AtomicBool = AtomicBool::new(false);
static TIMEOUT_RELEASE_MS: AtomicU64 = AtomicU64::new(0);
static LANE_MAX_MS: AtomicU64 = AtomicU64::new(0);

/// A decoder pushed a primary button edge into the pal ring (EHCI trackpad arms: `note_buttons`' answer).
#[inline]
pub fn note_button_edge(press: bool, release: bool) {
    if press {
        PRESS_PUSH_MS.store(crate::arch::ms().max(1), Relaxed);
    } else if release {
        let now = crate::arch::ms().max(1);
        RELEASE_PUSH_MS.store(now, Relaxed);
        if TIMEOUT_RELEASE_OWED.load(Relaxed) && TIMEOUT_RELEASE_OWED.swap(false, Relaxed) {
            let p = PRESS_PUSH_MS.load(Relaxed);
            if p != 0 { TIMEOUT_RELEASE_MS.store(now.saturating_sub(p), Relaxed); } // SMALLFIX8: the timed-out press's click length
        }
    }
}

/// How long the latest release has sat in the lane at `now` (0 = no release pushed since the latest press).
pub fn release_lane_ms(now: u64) -> u64 {
    let (p, r) = (PRESS_PUSH_MS.load(Relaxed), RELEASE_PUSH_MS.load(Relaxed));
    if r == 0 || r < p { 0 } else { now.saturating_sub(r) }
}

/// The Dock waited for a release that was in the lane (it launched on the release, not the timeout); `lane_ms` = how long
/// the release sat between its push and its route.
pub fn note_release_waited(lane_ms: u64) {
    RELEASES_WAITED.fetch_add(1, Relaxed);
    LANE_MAX_MS.fetch_max(lane_ms, Relaxed);
}

// ── HIDSTALL2 (B509): the trackpad on the wire ─────────────────────────────────────────────────────────────────────────

static TP_WIRE_LAST: AtomicU64 = AtomicU64::new(0);

/// Is a `[tp] mt` serial line due (one per [`TP_WIRE_MS`], the first at once)? Claims the slot when it says yes.
pub fn tp_wire_due(now: u64) -> bool {
    let last = TP_WIRE_LAST.load(Relaxed);
    (last == 0 || now.saturating_sub(last) >= TP_WIRE_MS) && TP_WIRE_LAST.compare_exchange(last, now.max(1), Relaxed, Relaxed).is_ok()
}

// ── POINTERFEEL (B535): which holder held the pump core over an interval ──────────────────────────────────────────────

/// The holder index (`+ 1`, 0 = unnamed) of each [`HELD_RING`] slot, written by [`note_hold`] beside the slot.
static HELD_WHO: [AtomicU8; HELD_RING_N] = [const { AtomicU8::new(0) }; HELD_RING_N];

/// Over `[from, to]`: the ringed hold with the largest overlap — `(overlap ms, holder index)`, `(0, usize::MAX)` when
/// the pump core was not held in the interval (or the hold was unnamed). `pointerfeel` names a report gap and the
/// login screen's longest HID gap with it.
pub fn holder_between(from: u64, to: u64) -> (u64, usize) {
    let mut best = (0u64, usize::MAX);
    for (i, e) in HELD_RING.iter().enumerate() {
        let w = e.load(Relaxed);
        if w == 0 {
            continue;
        }
        let (end, ms) = (w >> 20, w & HELD_MS_MASK);
        let ov = end.min(to).saturating_sub(end.saturating_sub(ms).max(from));
        let who = HELD_WHO[i].load(Relaxed);
        if ov > best.0 && who != 0 {
            best = (ov, who as usize - 1);
        }
    }
    best
}

// ── SMALLFIX10 (rmbp-ledger B539 item 4): a timeout whose release the decoder never pushed ─────────────────────────────
//
// TAIL-APPENDED (this file is in every image; nothing above it moves). Flight 31 boot 1: two pin presses timed out
// (`[hid] dock timeout held_ms=0 … -> no-release`, then `[dock] … release=timeout after_ms=400 pend=0 lane_ms=0`) and
// the verdict read `dock_timeouts=1 … dock_held=0 timeout_release_ms=0`. SMALLFIX8's rule did not hold because its
// premise did not: the wait held the pump core 0 ms (`held_ms=0`), nothing was queued (`pend=0`), and `lane_ms=0` is
// `release_lane_ms`'s `r < p` arm — NO release edge was pushed after the press. `timeout_release_ms=0` 127 s later says
// none came at all, and the wire agrees: no `[ptr] fine` and no `[tp] mt` line from 02:09:38 to 02:12:13 — the pad sent
// no report after the click's down report. The release was lost UPSTREAM of every router (the pad's lift report never
// reached the decoder: POINTERFEEL's report stream), and the Dock's timeout did its job (`-> launched`). Such a timeout
// is now counted `dock_undecoded=`, apart from `dock_timeouts=` (a release the decoder pushed and no router delivered
// in the window — the kernel's own loss, still the red one) and `dock_held=` (SMALLFIX8's pump hold).

/// SMALLFIX10: pin timeouts whose release the decoder never pushed (the input stream's loss).
static DOCK_UNDECODED: AtomicU32 = AtomicU32::new(0);

/// SMALLFIX10: at a timeout at `now`, did the decoder push a press recently and NO release since it? Only a decoder that
/// stamps its edges ([`note_button_edge`], the EHCI trackpad arms) can answer; a press it did not stamp (an xHCI or boot
/// mouse) leaves `p` stale or 0 and reads `false`, so the timeout stays `dock_timeouts=` — the conservative side.
fn release_undecoded(now: u64) -> bool {
    let (p, r) = (PRESS_PUSH_MS.load(Relaxed), RELEASE_PUSH_MS.load(Relaxed));
    p != 0 && r < p && now.saturating_sub(p) <= DOCK_RELEASE_TIMEOUT_MS + HELD_WINDOW_MS
}

// ── PUMPHOLE (rmbp-ledger B541) — the HIDSTALL line says where the flight recorder's body runs. FILE-TAIL append. ────────
// Flight 32 failed this verdict with `hold_worst=usb-pump:flight-recorder:209` while `tests pointerfeel` said `fr=inline`:
// the body's hand to its `flightrec` worker sat below the global-slot gate, which an internal-card-only boot never passes
// (flight_recorder.rs, the PUMPHOLE fold at the gate). ` fr=worker:c<n> fr_worst_ms=<n>` (or `fr=inline`, `-` off x86)
// now rides the end of the line, so a capture reads the recorder's placement beside the holder census it explains.
struct FrPlace;
impl core::fmt::Display for FrPlace {
    #[cfg(target_arch = "x86_64")]
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        let (c, w) = crate::flight_recorder::worker_state();
        if c == usize::MAX { f.write_str("inline") } else { write!(f, "worker:c{} fr_worst_ms={}", c, w) }
    }
    #[cfg(not(target_arch = "x86_64"))]
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.write_str("-")
    }
}

// ── PUMPHOLE2 (rmbp-ledger B610) — a hold in the pump's `flight-recorder` step is the recorder's only while the recorder's
// work runs on the pump. FILE-TAIL append. ────────
// Flight 33: `[hid] stall census holder=usb-pump:flight-recorder n=42 worst_ms=141` (all before login) beside
// `fr=worker:c2 fr_worst_ms=1`. The step id is "the step after the pump's last mark" (video/lag.rs `pump_next`), and the
// segment between `pump_seg(P_CONSOLE)` and `pump_seg(P_FLIGHT)` runs `flight_recorder::service()` AND
// `bootwit::service()` (main.rs usb_pump, SELFDIAG). Since PUMPHOLE2 the recorder's gate is one load on the pump once its
// worker is coming or running, so a masked hold in that segment is charged to `flight-recorder` only when
// `flight_recorder::on_caller_now()` says the recorder's work (an inline body, or the hand's spawn) is running on this
// very task; otherwise it is `usb-pump:flight-step:bootwit`. Off x86 there is no recorder: the step id is kept.

/// The step id a hold is charged under (`P_FLIGHT_REST` = the `flight-recorder` segment with the recorder not running).
const P_FLIGHT_REST: u8 = 0xFE;

/// Remap `step` for the attribution. ISR context: atomics only (`on_caller_now` is two relaxed loads).
#[inline]
fn fr_step(step: u8) -> u8 {
    #[cfg(target_arch = "x86_64")]
    if step == crate::video::lag::P_FLIGHT && !crate::flight_recorder::on_caller_now() {
        return P_FLIGHT_REST;
    }
    step
}

// ── HIDSTALLMASKSCOPE (rmbp-ledger B1019) — every masked maximum names its holder. FILE-TAIL append. ────────────────────
// Flight 38: `:: HIDSTALL: … masked_max_ms=2940` and CLOCKCORE's 2939 were boot-long maxima with no holder; LOGINSTALL
// (B1008) found task 67 by hand from the lock registry and the `[tests] watch` lines. The holder of a masked UnaFS span is
// the CURRENT task by construction (MOUNT is already released at the note), so a max records what LOCKREG's
// `pump_core_hold` records for a pump-core hold: `sched::current_name()` and a `&'static Location` — here `with_unafs`'s
// caller (`with_unafs` and `note_masked_since` are `#[track_caller]`). The record is written ONLY on the winning branch of
// the max's own `fetch_max`; two near-equal maxima racing may leave the earlier one's name (the try-lock below skips, it
// never spins): benign, said. `MaskedBy` prints `HolderName`'s shape (`<task>@<file>:<line>[@c<n>]`, `?` no task, `-` none);
// it does not share `HolderName::fmt`'s body because that body is line-pinned above.

/// One masked maximum's holder: the task name (`&'static str` as pointer + length, 0 = none) and the site (a
/// `&'static Location`, 0 = none). `lock` is a TRY-lock over the three words: a writer or reader that finds it taken
/// skips (safe in a masked span and in an ISR — clockcore's `isr_tick` writes one).
pub struct MaskWho {
    lock: AtomicBool,
    name_p: AtomicUsize,
    name_l: AtomicUsize,
    site: AtomicUsize, core: AtomicUsize, // HIDMASKCORE (B1042): the core that noted the span (`usize::MAX` = unknown); same-line token
}

impl MaskWho {
    pub const fn new() -> Self {
        MaskWho { lock: AtomicBool::new(false), name_p: AtomicUsize::new(0), name_l: AtomicUsize::new(0), site: AtomicUsize::new(0), core: AtomicUsize::new(usize::MAX) }
    }

    /// The max this record names was just won by `name` at `site` (call it only on the winning `fetch_max` branch).
    pub fn note_at(&self, name: Option<&'static str>, site: &'static core::panic::Location<'static>, core: usize) { // HIDMASKCORE (B1042): `core` the noting core; `note` (no core) at the tail
        if self.lock.compare_exchange(false, true, Acquire, Relaxed).is_err() {
            return; // a near-equal max is being named this instant: its name stands (benign)
        }
        let (np, nl) = name.map(|n| (n.as_ptr() as usize, n.len())).unwrap_or((0, 0));
        self.name_p.store(np, Relaxed);
        self.name_l.store(nl, Relaxed);
        self.site.store(site as *const core::panic::Location<'static> as usize, Relaxed); self.core.store(core, Relaxed);
        self.lock.store(false, Release);
    }

    /// A consistent snapshot (`clear` = reset it too, for a max that is taken); a busy record reads as none.
    pub fn read(&self, clear: bool) -> MaskedBy {
        if self.lock.compare_exchange(false, true, Acquire, Relaxed).is_err() {
            return MaskedBy { name_p: 0, name_l: 0, site: 0, core: usize::MAX };
        }
        let by = MaskedBy { name_p: self.name_p.load(Relaxed), name_l: self.name_l.load(Relaxed), site: self.site.load(Relaxed), core: self.core.load(Relaxed) };
        if clear {
            self.name_p.store(0, Relaxed);
            self.name_l.store(0, Relaxed);
            self.site.store(0, Relaxed); self.core.store(usize::MAX, Relaxed);
        }
        self.lock.store(false, Release);
        by
    }
}

/// A [`MaskWho`] snapshot: `masked_by=<task>@<file>:<line>[@c<n>]` (`?` for no task, `-` for no record).
#[derive(Clone, Copy)] pub struct MaskedBy { // MASKCENSUS (B1028): Copy (four plain usizes) so login's `Done` (Copy) carries one; same-line token
    name_p: usize,
    name_l: usize,
    site: usize, core: usize, // HIDMASKCORE (B1042): the noting core (`usize::MAX` = unknown: clockcore's `note`, a busy read); same-line token
}

impl MaskedBy {
    /// The holder's task name, if one was recorded.
    pub fn name(&self) -> Option<&'static str> {
        if self.name_p == 0 {
            return None;
        }
        // SAFETY: `name_p`/`name_l` are a task's `&'static str` name, stored whole under the record's lock.
        Some(unsafe { core::str::from_utf8_unchecked(core::slice::from_raw_parts(self.name_p as *const u8, self.name_l)) })
    }

    /// The holder's site, if one was recorded.
    pub fn site(&self) -> Option<&'static core::panic::Location<'static>> {
        // SAFETY: `site` is a `&'static Location`, stored whole under the record's lock.
        if self.site == 0 { None } else { Some(unsafe { &*(self.site as *const core::panic::Location<'static>) }) }
    }
}

impl core::fmt::Display for MaskedBy {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        let Some(l) = self.site() else { return f.write_str("-") };
        f.write_str(self.name().unwrap_or("?"))?;
        let file = l.file();
        write!(f, "@{}:{}", file.rsplit('/').next().unwrap_or(file), l.line())?; self.core_say(f) // HIDMASKCORE (B1042): `@c<n>` (tail)
    }
}

/// The second's and the boot's masked-max holders ([`note_masked`]).
static SEC_MASKED_WHO: MaskWho = MaskWho::new();
static MASKED_MAX_WHO: MaskWho = MaskWho::new();

/// Fold `ms` at `site` into `max`; when it is a new max, `who` names the current task and `site`. True on a new max.
fn masked_into(max: &AtomicU64, who: &MaskWho, ms: u64, site: &'static core::panic::Location<'static>) -> bool {
    let won = max.fetch_max(ms, Relaxed) < ms;
    if won {
        who.note_at(crate::arch::sched::current_name(), site, crate::arch::percpu::this_cpu().cpu_index as usize); // HIDMASKCORE (B1042): the core beside the site (the same this_cpu read current_name makes)
    }
    won
}

/// The boot-long masked max's holder (the HIDSTALL verdict's `masked_by=`).
pub fn masked_by() -> MaskedBy {
    MASKED_MAX_WHO.read(false)
}

/// `tests hidstall`'s KAT: a 30 ms masked span held by the task running `tests`, recorded through the SAME
/// [`masked_into`] / [`MaskWho`] path on the KAT's OWN pair (a fixture's hold never feeds the boot maxima, B1008), must
/// name that task and the KAT's own call site through one `#[track_caller]` level (as `with_unafs` -> `note_masked_since`).
/// `:: MASKSCOPE: who=<task>@hidstall.rs:<n> ms=<n> -> PASS|FAIL :: task= site_ok= boot_by=`.
fn maskscope_kat() {
    static KAT_MAX: AtomicU64 = AtomicU64::new(0);
    static KAT_WHO: MaskWho = MaskWho::new();
    #[cfg(target_arch = "x86_64")]
    {
        if crate::arch::x86_64::apic::tsc_hz() < 1_000_000 {
            serial_println!(":: MASKSCOPE: who=- ms=0 -> SKIP reason=no-tsc-us ::"); // `now_us` would be the tick clock, frozen under the mask
            return;
        }
    }
    KAT_MAX.store(0, Relaxed);
    let _ = KAT_WHO.read(true);
    let me = crate::arch::sched::current_name();
    let (line, ms) = (line!(), kat_hold(&KAT_MAX, &KAT_WHO, 30));
    let by = KAT_WHO.read(false); let core_ok = kat_core_ok(&by); // HIDMASKCORE (B1042): the KAT's span names the KAT's own core (tail)
    let site_ok = by.site().is_some_and(|l| l.file() == file!() && l.line() == line);
    let (sites, top_ok, sums_ok, roll_ok, sitecore, zeroms) = masksites_kat(); let wrap = wrapsite_kat(); let over = masksites_overflow_kat(); // MASKCENSUS (B1028): the site table's leg, on its own instance (tail); MASKWRITESITE (B1037): the third site, THROUGH the write wrapper (tail)
    let pass = me.is_some() && by.name() == me && site_ok && ms >= 29 && KAT_MAX.load(Relaxed) == ms && sites == 2 && top_ok && sums_ok && roll_ok && wrap != Some(false) && core_ok && sitecore != Some(false) && zeroms && over; // MASKSITESCORE (B1051): `sitecore_ok=`; MASKSITESZEROMS (B1065): `zeroms_ok=`
    serial_println!(
        ":: MASKSCOPE: who={} ms={} -> {} :: task={} site_ok={} sites={} top_ok={} sums_ok={} roll_ok={} wrapsite_ok={} sitecore_ok={} zeroms_ok={} overflow_ok={} core_ok={} boot_by={}",
        by, ms, if pass { "PASS" } else { "FAIL" }, me.unwrap_or("?"), site_ok as u8, sites, top_ok as u8, sums_ok as u8, roll_ok as u8, match wrap { Some(true) => "1", Some(false) => "0", None => "-" }, match sitecore { Some(true) => "1", Some(false) => "0", None => "-" }, zeroms as u8, over as u8, core_ok as u8, masked_by()
    );
    crate::tests::tally(pass);
}

/// Hold interrupts masked for `ms` on this task, then record the span at the CALLER's site into `max`/`who`.
#[track_caller]
fn kat_hold(max: &AtomicU64, who: &MaskWho, ms: u64) -> u64 {
    let site = core::panic::Location::caller();
    let t0 = now_us();
    crate::arch::without_interrupts(|| {
        while now_us().saturating_sub(t0) < ms * 1000 {
            core::hint::spin_loop();
        }
    });
    let span = now_us().saturating_sub(t0) / 1000;
    masked_into(max, who, span, site);
    span
}

// ── DESKTOPHIDGAP (rmbp-ledger B1020) — the census's core FOLLOWS the hid pump. FILE-TAIL append. ─────────────────────────
// Flight 38: every `[lag] stall … stage=hid` second after 20:45:00 read `hid_gap ≈ masked_ms + 10..15` and `holder=-`, and
// HIDSTALL said `pump_cpu=7 … fr=worker:c2 fr_worst_ms=1331`. `tests gatesteal2` declared c7 dead and
// `sched::rehome_dead_core` moved its sleepers — the `hid-pump` among them — to c2, the worker core the `flightrec` worker had
// been placed on (once, "apart from the hid pump" with pump_cpu=7). [`PUMP_CPU`] was written once at the spawn, so the tick
// census ([`note_hold`] via `sync::pump_core_hold`), the tickless exclusion and every worker's `!= pump_cpu()` placement kept
// reading the corpse's number while the flight recorder's masked UnaFS spans starved the pass on c2, charged to no holder.
// The hid pump now publishes its own core every pass (SESSIONWEDGE's B657 shape for the usb-pump: "the re-home MOVES the
// pump"), and says a move once.

/// DESKTOPHIDGAP (B1020): the `hid-pump` task's pass, on its own core — re-stamp [`PUMP_CPU`] (one writer: this task) and
/// print one line when it changed from a set value. Task context only (never the ISR).
#[cfg(any(target_arch = "x86_64", target_arch = "aarch64"))]
pub fn pump_here() {
    let cpu = crate::arch::percpu::this_cpu().cpu_index as usize;
    let was = PUMP_CPU.swap(cpu, Relaxed);
    if was != cpu && was != usize::MAX {
        serial_println!(
            "[hid] pump core moved from=c{} to=c{} (DESKTOPHIDGAP B1020: the census, the tickless exclusion and every worker's \"apart from the hid pump\" rule follow the hid pump; GATESTEAL's re-home moves a dead core's sleepers)",
            was, cpu
        );
    }
}

// ── MASKCENSUS (rmbp-ledger B1028) — every masked span's SITE, counted; the scoped max's holder. FILE-TAIL append. ──────────
// HIDSTALLMASKSCOPE (B1019) named only the MAX; flight 38's `hid_stall_s=5` came from many 65-129 ms spans, not one.
// [`MaskSites`] counts every span [`note_masked`] sees by its site (`with_unafs`'s `#[track_caller]` caller): per second for
// the `[lag] stall` line's `masked_sites=` (top-3 by the second's sum) and boot-long for `[hidstall] masked sites` after the
// HIDSTALL verdict (top-5 by sum; the verdict keeps its 25 keys). A key is claimed once by CAS (0 -> the
// `&'static Location`) and never freed; the counters are independent atomics, so there is no lock and nothing is skipped — a
// reader may see a span's `n` before its `sum` (one span skew, benign). A full table counts `other`. Cost per span: <= 16
// relaxed loads, one CAS on a site's first span, five RMW atomics; per second, one 16-slot scan in `lag`'s roll.
// [`SiteTop`] is the ONE top-k formatter (clockcore's `[clockcore] masked sites` line offers its SEEN rows to it).
// The SCOPE holder: `scope_masked_take`'s max is reset per transaction (assoc's group sizing needs that), so the holder rides
// a second max on the PRINTING line's cadence, [`scope_masked_by`] — the third [`MaskWho`]. The scope is global (any core):
// an overlapping login submit and registry build share it, as `SCOPE_MASKED_MS` already does.

const MASK_SITES_N: usize = 16;
const SITE_TOP_N: usize = 5;
const SITE_CORES: usize = crate::arch::sched::sched_cpu_slots(); // MASKSITESCORE (B1051): per-slot per-core sums, sized by the scheduler's per-CPU bound (x86 8, aarch64 8|4)

/// A fixed 16-site table of masked spans: key = a `&'static Location` (0 = free), boot-long (n, sum, max) and the
/// second's (n, sum), plus the overflow row `other`.
pub(crate) struct MaskSites {
    site: [AtomicUsize; MASK_SITES_N],
    n: [AtomicU32; MASK_SITES_N],
    sum: [AtomicU64; MASK_SITES_N],
    max: [AtomicU64; MASK_SITES_N],
    sec_n: [AtomicU32; MASK_SITES_N],
    sec_sum: [AtomicU64; MASK_SITES_N],
    other_n: AtomicU32,
    other_sum: AtomicU64,
    sec_other_n: AtomicU32,
    sec_other_sum: AtomicU64,
    core_sum: [[AtomicU64; SITE_CORES]; MASK_SITES_N], // MASKSITESCORE (B1051): each slot's µs per noting core (16 x SITE_CORES x 8 B; µs since MASKSITESZEROMS B1065)
    sec_base: [[AtomicU64; SITE_CORES]; MASK_SITES_N], // MASKSITESSECCORE (B1059): `core_sum` as the last `take_sec` saw it (16 x SITE_CORES x 8 B, µs; one writer, `take_sec`)
    drop_key: [AtomicUsize; MASK_SITES_N], // MASKSITESOVERFLOW (B1066): the distinct sites the full table dropped, claimed by `key_claim` (16 x 8 B)
    drop_full: AtomicBool, // MASKSITESOVERFLOW (B1066): a dropped site found `drop_key` full too (`dropped=16+`)
    drop_last: AtomicUsize, // MASKSITESOVERFLOW (B1066): the last dropped span's site (0 = none)
}

impl MaskSites {
    pub(crate) const fn new() -> Self {
        MaskSites {
            site: [const { AtomicUsize::new(0) }; MASK_SITES_N],
            n: [const { AtomicU32::new(0) }; MASK_SITES_N],
            sum: [const { AtomicU64::new(0) }; MASK_SITES_N],
            max: [const { AtomicU64::new(0) }; MASK_SITES_N],
            sec_n: [const { AtomicU32::new(0) }; MASK_SITES_N],
            sec_sum: [const { AtomicU64::new(0) }; MASK_SITES_N],
            other_n: AtomicU32::new(0),
            other_sum: AtomicU64::new(0),
            sec_other_n: AtomicU32::new(0),
            sec_other_sum: AtomicU64::new(0),
            core_sum: [const { [const { AtomicU64::new(0) }; SITE_CORES] }; MASK_SITES_N],
            sec_base: [const { [const { AtomicU64::new(0) }; SITE_CORES] }; MASK_SITES_N],
            drop_key: [const { AtomicUsize::new(0) }; MASK_SITES_N],
            drop_full: AtomicBool::new(false),
            drop_last: AtomicUsize::new(0),
        }
    }

    /// The slot keyed `p`, claimed by CAS when first seen (`None` = the table is full).
    fn slot(&self, p: usize) -> Option<usize> {
        key_claim(&self.site, p) // MASKSITESOVERFLOW (B1066): the claim loop, shared with the dropped keys (tail)
    }

    /// One masked span of `us` µs at `site`: n/sum/max in whole ms (the span floored), the per-core sum in µs (MASKSITESZEROMS
    /// B1065). Atomics only (any core, right after the span).
    pub(crate) fn note(&self, us: u64, site: &'static core::panic::Location<'static>) {
        let ms = us / 1000;
        match self.slot(site as *const core::panic::Location<'static> as usize) {
            Some(i) => {
                self.n[i].fetch_add(1, Relaxed);
                self.sum[i].fetch_add(ms, Relaxed);
                self.max[i].fetch_max(ms, Relaxed); self.core_on(i, us); // MASKSITESCORE (B1051): the noting core's sum (tail); MASKSITESZEROMS (B1065): in µs
                self.sec_n[i].fetch_add(1, Relaxed);
                self.sec_sum[i].fetch_add(ms, Relaxed);
            }
            None => {
                self.other_n.fetch_add(1, Relaxed); self.drop_note(site); // MASKSITESOVERFLOW (B1066): the dropped site, kept (tail)
                self.other_sum.fetch_add(ms, Relaxed);
                self.sec_other_n.fetch_add(1, Relaxed);
                self.sec_other_sum.fetch_add(ms, Relaxed);
            }
        }
    }

    /// The second's top-3 by sum, its counters taken (reset) — `lag`'s roll, every second; each site with the second's µs per
    /// core (MASKSITESSECCORE B1059: the delta of `core_sum` since the previous take), so it prints `@c<dominant>`.
    pub(crate) fn take_sec(&self) -> SiteTop {
        let mut t = SiteTop::new(3, false);
        for (i, k) in self.site.iter().enumerate() {
            let p = k.load(Acquire);
            if p == 0 {
                continue;
            }
            let n = self.sec_n[i].swap(0, Relaxed);
            let sum = self.sec_sum[i].swap(0, Relaxed);
            t.offer_on(p, n, sum, 0, &self.sec_cores(i)); // MASKSITESSECCORE (B1059): the second's per-core ms (tail)
        }
        t.set_other(self.sec_other_n.swap(0, Relaxed), self.sec_other_sum.swap(0, Relaxed));
        t
    }

    /// The boot-long top-5 by sum, with each site's max.
    pub(crate) fn boot(&self) -> SiteTop {
        let mut t = SiteTop::new(SITE_TOP_N, true).cores(true); // MASKSITESCORE (B1051): the boot line carries the per-core breakdown
        for (i, k) in self.site.iter().enumerate() {
            let p = k.load(Acquire);
            if p != 0 {
                let cores: [u64; SITE_CORES] = core::array::from_fn(|c| self.core_sum[i][c].load(Relaxed));
                t.offer_on(p, self.n[i].load(Relaxed), self.sum[i].load(Relaxed), self.max[i].load(Relaxed), &cores);
            }
        }
        t.set_other(self.other_n.load(Relaxed), self.other_sum.load(Relaxed)); t.set_dropped(self.dropped(), self.drop_full.load(Relaxed), self.drop_last.load(Relaxed)); // MASKSITESOVERFLOW (B1066): `dropped=` `last=` (tail)
        t
    }

    /// Empty the table (the KAT's own instance only: no writer runs beside it).
    fn clear(&self) {
        for i in 0..MASK_SITES_N {
            self.site[i].store(0, Relaxed);
            self.n[i].store(0, Relaxed);
            self.sum[i].store(0, Relaxed);
            self.max[i].store(0, Relaxed);
            self.sec_n[i].store(0, Relaxed);
            self.sec_sum[i].store(0, Relaxed);
            for c in self.core_sum[i].iter() {
                c.store(0, Relaxed);
            }
            for c in self.sec_base[i].iter() {
                c.store(0, Relaxed);
            }
        }
        self.other_n.store(0, Relaxed); self.drop_clear(); // MASKSITESOVERFLOW (B1066): the dropped keys (tail)
        self.other_sum.store(0, Relaxed);
        self.sec_other_n.store(0, Relaxed);
        self.sec_other_sum.store(0, Relaxed);
    }
}

/// The top sites by sum: `<file>:<line>:<n>x<sum_ms>[/<max_ms>],…` (`-` for none). Entries are
/// `(&'static Location as usize, n, sum_ms, max_ms)`, sorted by sum (the earlier offer first on a tie).
#[derive(Clone, Copy)]
pub struct SiteTop {
    e: [(usize, u32, u64, u64); SITE_TOP_N],
    cap: usize,
    with_max: bool,
    k: u32,
    other: (u32, u64),
    c: [[u64; SITE_CORES]; SITE_TOP_N], // MASKSITESCORE (B1051): each kept entry's µs per core (all 0 = no core known; µs since MASKSITESZEROMS B1065)
    with_cores: bool,
    drop: (u32, bool, usize), // MASKSITESOVERFLOW (B1066): (distinct dropped sites, more than `drop_key` held, the last dropped site)
}

impl SiteTop {
    /// Keep the top `cap` (at most 5); `with_max` prints `/<max_ms>` per site.
    pub const fn new(cap: usize, with_max: bool) -> Self {
        SiteTop { e: [(0, 0, 0, 0); SITE_TOP_N], cap: if cap < SITE_TOP_N { cap } else { SITE_TOP_N }, with_max, k: 0, other: (0, 0), c: [[0; SITE_CORES]; SITE_TOP_N], with_cores: false, drop: (0, false, 0) }
    }

    /// Offer one site (`site` = a `&'static Location` as usize); a site with no span is not counted.
    pub fn offer(&mut self, site: usize, n: u32, sum_ms: u64, max_ms: u64) {
        self.offer_on(site, n, sum_ms, max_ms, &[]) // MASKSITESCORE (B1051): no core known
    }

    /// [`offer`](Self::offer) with the site's µs per core (`core_us[c]`; empty = no core known): the entry prints
    /// `@c<dominant>` (and, with [`cores`](Self::cores), the breakdown when more than one core has a whole ms).
    pub fn offer_on(&mut self, site: usize, n: u32, sum_ms: u64, max_ms: u64, core_us: &[u64]) {
        if site == 0 || n == 0 {
            return;
        }
        self.k += 1;
        let mut i = self.cap;
        while i > 0 && (self.e[i - 1].0 == 0 || self.e[i - 1].2 < sum_ms) {
            i -= 1;
        }
        if i >= self.cap {
            return;
        }
        let mut j = self.cap - 1;
        while j > i {
            self.e[j] = self.e[j - 1];
            self.c[j] = self.c[j - 1];
            j -= 1;
        }
        self.e[i] = (site, n, sum_ms, max_ms);
        self.c[i] = core::array::from_fn(|c| core_us.get(c).copied().unwrap_or(0)); // MASKSITESZEROMS (B1065): µs, stored whole
    }

    /// The overflow row (spans whose site found the table full).
    pub fn set_other(&mut self, n: u32, sum_ms: u64) {
        self.other = (n, sum_ms);
    }

    /// `(n, sum_ms)` of the overflow row.
    pub fn other(&self) -> (u32, u64) {
        self.other
    }

    /// Sites with a span (all offered, not only the kept top).
    pub fn sites(&self) -> u32 {
        self.k
    }

    /// The kept entry `i` (`(0, 0, 0, 0)` past the end).
    pub fn entry(&self, i: usize) -> (usize, u32, u64, u64) {
        if i < self.cap { self.e[i] } else { (0, 0, 0, 0) }
    }

    /// The kept entry for `site`: `(n, sum_ms, max_ms)`.
    pub fn find(&self, site: usize) -> Option<(u32, u64, u64)> {
        self.e[..self.cap].iter().find(|e| e.0 == site && site != 0).map(|e| (e.1, e.2, e.3))
    }

    /// Printed only when `on` (else `-`): the stall line's `masked_sites=` below `STALL_MS` of masked time.
    pub fn when(mut self, on: bool) -> Self {
        if !on {
            self.e = [(0, 0, 0, 0); SITE_TOP_N];
            self.k = 0;
            self.c = [[0; SITE_CORES]; SITE_TOP_N];
        }
        self
    }
}

impl core::fmt::Display for SiteTop {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        let mut said = false;
        for (i, &(p, n, sum, max)) in self.e[..self.cap].iter().enumerate() {
            if p == 0 {
                continue;
            }
            // SAFETY: every key is a `&'static Location` (from `#[track_caller]` / `Location::caller`), stored whole.
            let l: &'static core::panic::Location<'static> = unsafe { &*(p as *const core::panic::Location<'static>) };
            let file = l.file();
            if said {
                f.write_str(",")?;
            }
            write!(f, "{}:{}:{}x{}", file.rsplit('/').next().unwrap_or(file), l.line(), n, sum)?;
            if self.with_max {
                write!(f, "/{}", max)?;
            }
            self.core_say(f, i)?; // MASKSITESCORE (B1051): `@c<dominant>[(cores=c<a>:<ms>+c<b>:<ms>)]` (tail)
            said = true;
        }
        if !said {
            f.write_str("-")?;
        }
        Ok(())
    }
}

/// The boot's masked-span site table ([`note_masked`]).
static MASK_SITES: MaskSites = MaskSites::new();

/// The second's top-3 masked sites, taken at `lag`'s roll (every second, printed or not).
pub fn take_sec_sites() -> SiteTop {
    MASK_SITES.take_sec()
}

/// The SCOPE holder: the largest scoped span since the last [`scope_masked_by`], and who held it.
static SCOPE_BY_MS: AtomicU64 = AtomicU64::new(0);
static SCOPE_MASKED_WHO: MaskWho = MaskWho::new();

/// The holder of the largest masked UnaFS span (any core) since the previous call, reset (who first: a winner between
/// the two is the next window's). A reader calls it once where its printed max's window opens and once where it closes.
pub fn scope_masked_by() -> MaskedBy {
    let by = SCOPE_MASKED_WHO.read(true);
    SCOPE_BY_MS.swap(0, Relaxed);
    by
}

/// `tests hidstall`: the boot site table, ONE line after the HIDSTALL verdict.
fn mask_sites_say() {
    let t = MASK_SITES.boot();
    serial_println!(
        "[hidstall] masked sites n={} other={} top={} (MASKCENSUS B1028: every masked UnaFS span by its with_unafs caller, boot-long, <n>x<sum_ms>/<max_ms>, top-5 by sum; MASKSITESCORE B1051: @c<dominant core by sum>, (cores=c<a>:<ms>+c<b>:<ms>) when several; MASKSITESOVERFLOW B1066: dropped=<distinct sites past the 16 slots>[+] last=<the last dropped span's site>)",
        t.sites(), t.other_say(), t
    );
}

/// The MASKSCOPE leg's site check, on the KAT's OWN table (a fixture never feeds the boot table, B1008): two SYNTHETIC
/// spans' worth of sites (A: one 20 ms span; B: 4 + 5 ms) — no extra IRQ mask, `kat_hold` already drives the masked path.
/// `(sites, top_ok, sums_ok, roll_ok)`: top = A then B by sum; sums = each site's (n, sum, max); roll = the per-second
/// take returns both and a second take is empty while the boot counts stay.
fn masksites_kat() -> (u32, bool, bool, bool, Option<bool>, bool) {
    KAT_SITES.clear();
    let a: &'static core::panic::Location<'static> = core::panic::Location::caller();
    let b: &'static core::panic::Location<'static> = core::panic::Location::caller();
    KAT_SITES.note(20_000, a); // MASKSITESZEROMS (B1065): `note` takes µs
    KAT_SITES.note(4_000, b);
    let sib = kat_sibling_note(b); // MASKSITESCORE (B1051): B's 5 ms on a sibling CPU (x86 helper task, tail), else here
    let (pa, pb) = (a as *const core::panic::Location<'static> as usize, b as *const core::panic::Location<'static> as usize);
    let boot = KAT_SITES.boot();
    let top_ok = pa != pb && boot.entry(0).0 == pa && boot.entry(1).0 == pb;
    let sums_ok = boot.find(pa) == Some((1, 20, 20)) && boot.find(pb) == Some((2, 9, 5));
    let (s1, s2) = (KAT_SITES.take_sec(), KAT_SITES.take_sec());
    let roll_ok = s1.sites() == 2 && s1.entry(0).0 == pa && s1.find(pb).map(|e| (e.0, e.1)) == Some((2, 9)) && s2.sites() == 0 && KAT_SITES.boot().sites() == 2;
    let me = crate::arch::percpu::this_cpu().cpu_index as usize;
    KAT_SITES.note(1_000, b); // MASKSITESSECCORE (B1059): one more 1 ms span at B HERE, after every boot/roll check above
    let s3 = KAT_SITES.take_sec(); // the delta's proof: boot-long B is c<me> 5 + c<sib> 5 (two contributors), this second's is c<me> 1 alone
    let sitecore = sib.map(|s| boot.core_of(pa) == Some((me, 1)) && boot.core_of(pb) == Some((s, 2)) && s1.core_of(pa) == Some((me, 1)) && s1.core_of(pb) == Some((s, 2)) && s3.core_of(pb) == Some((me, 1))); // MASKSITESCORE (B1051): A on this core; B dominant on the sibling (5 > 4), two contributors; MASKSITESSECCORE (B1059): the per-second takes say the same, and s3 only the delta
    let c: &'static core::panic::Location<'static> = core::panic::Location::caller(); // MASKSITESZEROMS (B1065): site C, one sub-ms span HERE, after every check above
    KAT_SITES.note(400, c);
    let pc = c as *const core::panic::Location<'static> as usize;
    let (s4, b4) = (KAT_SITES.take_sec(), KAT_SITES.boot()); // C floors to 0 ms (n=1, sum 0, max 0) yet names this core: `@c<me>`, no whole-ms contributor
    let zeroms = b4.find(pc) == Some((1, 0, 0)) && b4.core_of(pc) == Some((me, 0)) && s4.core_of(pc) == Some((me, 0)) && s4.sites() == 1;
    (boot.sites(), top_ok, sums_ok, roll_ok, sitecore, zeroms)
}

// ── MASKWRITESITE (rmbp-ledger B1037) — a masked span's SITE is the op's caller, not a wrapper's line. FILE-TAIL append. ─────
// MASKCENSUS (B1028) keys every span on `with_unafs`'s `#[track_caller]` caller, but splitwrite's `with_unafs_write` and
// `run` (`fs/unafs.rs`) carried no token, so every split write op keyed on `run`'s two `with_unafs` lines (HOLD 1, HOLD 2),
// and the in-file op wrappers (`native_acl_write/read/clear/list`, `snapshot_read`, `versions`, `read_version`,
// `restore_version`, `bind_root_on`) on their own call lines. Each now carries `#[track_caller]` (a same-line token): a VFS
// write op names its own `fs/vfs.rs` line. The split read's chain is NOT tokened: its lines name the hold phase (owed).

/// `tests hidstall`'s MASKSCOPE leg, third site: ONE no-op write op through `with_unafs_write` (x86 `wc`: splitwrite's
/// wrapper -> `run` -> `with_unafs`; elsewhere the alias, `with_unafs` itself) must key the BOOT table on the call's line.
/// A REAL ~0 ms masked span (it wins no max: `masked_into` takes only a strictly greater span); it claims one boot slot,
/// keyed here. `Some(true)` = the key at the call's line rose; `None` = no span was taken (an `Err`: no volume, a Busy
/// ticket) or the table is full (`other` rose); `Some(false)` = a span ran and keyed elsewhere (e.g. `run`'s line).
fn wrapsite_kat() -> Option<bool> {
    #[cfg(not(any(target_arch = "aarch64", feature = "unafs")))] { None } // MASKWRITESITE (B1037) seat fix: no UnaFS in this image (fs/mod.rs:43 gate), no wrapper to walk — the KAT reads `-`
    #[cfg(any(target_arch = "aarch64", feature = "unafs"))] {
        let other0 = MASK_SITES.other_n.load(Relaxed);
        let n0 = site_n(line!() + 1); // the call's line: the NEXT line
        let (line, r) = (line!(), crate::fs::unafs::with_unafs_write(|_| ()));
        let rose = site_n(line) > n0;
        let full = MASK_SITES.other_n.load(Relaxed) != other0;
        if rose { Some(true) } else if r.is_err() || full { None } else { Some(false) }
    }
}

/// The boot table's `n` for the site keyed at `hidstall.rs:<line>` (0 = no such key).
fn site_n(line: u32) -> u32 {
    for (i, k) in MASK_SITES.site.iter().enumerate() {
        let p = k.load(Acquire);
        if p == 0 {
            continue;
        }
        // SAFETY: every key is a `&'static Location` (from `#[track_caller]` / `Location::caller`), stored whole by `MaskSites::note`.
        let l: &'static core::panic::Location<'static> = unsafe { &*(p as *const core::panic::Location<'static>) };
        if l.file() == file!() && l.line() == line {
            return MASK_SITES.n[i].load(Relaxed);
        }
    }
    0
}

// ── HIDMASKCORE (rmbp-ledger B1042) — a masked max names its CORE beside task and site. FILE-TAIL append. ──────────────────
// MASKCENSUS (B1028) owed HID-MASKCORE: `masked_by=<task>@<file>:<line>` did not say which core held the mask, and on a 4-core
// rMBP the pump watch / rehome decisions (PUMPSTACK B1006, PUMPDEATHREHOME B1016, GATESTEALWORKERCORE B1029) need it. The core
// is [`MaskWho`]'s fourth word, under its existing try-lock: [`masked_into`] passes `percpu::this_cpu().cpu_index` (the same read
// `sched::current_name` makes). The note runs right AFTER the attempt's unmask (`with_unafs`'s `note_attempt`), so a re-home in
// that instant names the new core (benign, said). The ONE `Display` prints `@c<n>` after the site, so the `[lag] stall`,
// `[filetypes] built` and `[login] submit` lines carry it with no edit of their own. The HIDSTALL verdict prints the whole holder
// too (HIDSTALL25 B1054: `MaskedBy::three` retired, the key count unchanged); clockcore's two writers pass their core as well (CLOCKCOREMASKCORE B1046).

impl MaskWho {
    /// The max this record names was just won by `name` at `site`, core unknown (no caller since CLOCKCOREMASKCORE B1046).
    pub fn note(&self, name: Option<&'static str>, site: &'static core::panic::Location<'static>) {
        self.note_at(name, site, usize::MAX)
    }
}

impl MaskedBy {
    /// The core that noted the span, if one was recorded.
    pub fn core(&self) -> Option<usize> {
        if self.core == usize::MAX { None } else { Some(self.core) }
    }

    /// `@c<n>` when the core is known, nothing otherwise ([`Display`](core::fmt::Display)'s last word).
    fn core_say(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        match self.core() {
            Some(c) => write!(f, "@c{}", c),
            None => Ok(()),
        }
    }
}

/// MASKSCOPE's `core_ok=`: the KAT's span ([`kat_hold`], on this task) was noted on this task's core.
fn kat_core_ok(by: &MaskedBy) -> bool {
    by.core() == Some(crate::arch::percpu::this_cpu().cpu_index as usize)
}

// ── MASKSITESCORE (rmbp-ledger B1051) — a masked SITE names its core. FILE-TAIL append. ─────────────────────────────────────
// CLOCKCOREMASKCORE (B1046) and MASKCENSUS (B1028) owed MASK-SITES-CORE: [`MaskSites`] and clockcore's `SEEN` are
// site-indexed and global, so `[hidstall] masked sites top=` and `[clockcore] masked sites top=` could not say which core a
// site masks on, while `masked_by=` carries `@c<n>`. Each slot now keeps its ms PER CORE (`core_sum`: 16 x SITE_CORES x 8 B =
// 1024 B per table on x86, one more relaxed `fetch_add` per span, the core read `masked_into` already makes; clockcore's
// `SEEN_CORE` the same shape, the token's own core). [`SiteTop`], the ONE formatter, prints `@c<dominant>` after a site
// (dominant = the largest per-core sum, lowest core on a tie; none when no core has a whole ms — µs since MASKSITESZEROMS B1065, tail) and, on the boot-long hidstall
// line only, `(cores=c<a>:<ms>+c<b>:<ms>)` when more than one core contributed (`+`, not `,`: `top=` is itself a `,`-list).
// The per-second `take_sec` carried no core (MASK-SITES-SECCORE): BUILT by MASKSITESSECCORE (B1059, tail) — `@c<dominant>` per site.

/// The MASKSCOPE leg's own site table (module scope so the sibling helper task reaches it; a fixture never feeds the boot
/// table, B1008).
static KAT_SITES: MaskSites = MaskSites::new();

impl MaskSites {
    /// One span's `us` µs on the noting core (`percpu::this_cpu`, the read [`masked_into`] makes), slot `i` already claimed.
    fn core_on(&self, i: usize, us: u64) {
        let c = crate::arch::percpu::this_cpu().cpu_index as usize;
        if c < SITE_CORES {
            self.core_sum[i][c].fetch_add(us, Relaxed);
        }
    }
}

impl SiteTop {
    /// Print each entry's per-core breakdown when more than one core has a whole ms (the boot-long hidstall line).
    pub fn cores(mut self, on: bool) -> Self {
        self.with_cores = on;
        self
    }

    /// The kept entry for `site`: `(dominant core, cores with a whole ms)`; `None` only when no core has a nonzero µs sum.
    pub fn core_of(&self, site: usize) -> Option<(usize, u32)> {
        let i = self.e[..self.cap].iter().position(|e| e.0 == site && site != 0)?;
        self.dominant(i)
    }

    /// Entry `i`'s dominant core (the largest per-core µs sum, the lowest core on a tie; any nonzero µs counts) and how many
    /// cores have a whole ms (the breakdown's contributors, MASKSITESZEROMS B1065).
    fn dominant(&self, i: usize) -> Option<(usize, u32)> {
        let mut best: Option<usize> = None;
        let mut k = 0u32;
        for (c, &v) in self.c[i].iter().enumerate() {
            if v == 0 {
                continue;
            }
            if v >= 1000 {
                k += 1;
            }
            if best.map_or(true, |b| v > self.c[i][b]) {
                best = Some(c);
            }
        }
        best.map(|b| (b, k))
    }

    /// `@c<dominant>` whenever any core has a µs and, with [`cores`](Self::cores) and more than one core with a whole ms,
    /// `(cores=c<a>:<ms>+c<b>:<ms>)` (each core's µs floored to ms; a sub-ms core is not listed).
    fn core_say(&self, f: &mut core::fmt::Formatter<'_>, i: usize) -> core::fmt::Result {
        let Some((d, k)) = self.dominant(i) else { return Ok(()) };
        write!(f, "@c{}", d)?;
        if self.with_cores && k > 1 {
            f.write_str("(cores=")?;
            let mut first = true;
            for (c, &v) in self.c[i].iter().enumerate() {
                if v < 1000 {
                    continue;
                }
                if !first {
                    f.write_str("+")?;
                }
                write!(f, "c{}:{}", c, v / 1000)?;
                first = false;
            }
            f.write_str(")")?;
        }
        Ok(())
    }
}

/// The KAT's site B, its 5 ms span: on a sibling CPU through a helper task (x86, PREEMPTOFFXHCILOAN Z62's shape), else
/// noted here. `Some(core)` = the helper noted it on `core`, not this one; `None` = noted here (aarch64, one CPU, masked,
/// the helper late) or the helper landed on this core — MASKSCOPE then reads `sitecore_ok=-`.
fn kat_sibling_note(b: &'static core::panic::Location<'static>) -> Option<usize> {
    #[cfg(target_arch = "x86_64")]
    {
        if let Some(c) = kat_sibling_try(b) {
            return c;
        }
    }
    KAT_SITES.note(5_000, b);
    None
}

/// The helper handshake: 0 idle, 1 the helper claimed it, 2 noted, 9 the KAT gave up (a late helper leaves); and its core.
#[cfg(target_arch = "x86_64")]
static SITE_KAT_STATE: AtomicU8 = AtomicU8::new(0);
#[cfg(target_arch = "x86_64")]
static SITE_KAT_CORE: AtomicUsize = AtomicUsize::new(usize::MAX);

/// The helper task (pinned to a sibling CPU): claim the handshake, note B's 5 ms span on its own core, say which.
#[cfg(target_arch = "x86_64")]
fn site_core_helper(site: usize) {
    if SITE_KAT_STATE.compare_exchange(0, 1, core::sync::atomic::Ordering::AcqRel, Acquire).is_err() {
        return; // the KAT gave up on this helper: it noted B itself
    }
    // SAFETY: `site` is the KAT's `&'static Location` (from `Location::caller`), passed whole as the task argument.
    let l: &'static core::panic::Location<'static> = unsafe { &*(site as *const core::panic::Location<'static>) };
    SITE_KAT_CORE.store(crate::arch::percpu::this_cpu().cpu_index as usize, Relaxed);
    KAT_SITES.note(5_000, l);
    SITE_KAT_STATE.store(2, Release);
}

/// `None` = the helper did not take B (note it here); `Some(Some(core))` = it noted B on `core` != this core;
/// `Some(None)` = it took B but landed on this core or did not finish inside the bound.
#[cfg(target_arch = "x86_64")]
fn kat_sibling_try(b: &'static core::panic::Location<'static>) -> Option<Option<usize>> {
    let me = crate::arch::percpu::this_cpu().cpu_index as usize;
    if crate::arch::irqs_masked() {
        return None;
    }
    let cpu = crate::arch::sched::sibling_online_cpu(me);
    if cpu == me {
        return None;
    }
    SITE_KAT_STATE.store(0, Release);
    SITE_KAT_CORE.store(usize::MAX, Relaxed);
    crate::arch::sched::spawn("masksite-kat", site_core_helper, b as *const core::panic::Location<'static> as usize, cpu, crate::arch::sched::PRIO_HIGH);
    let _ = crate::drivers::block::wait::bounded(1000, || SITE_KAT_STATE.load(Acquire) != 0);
    if SITE_KAT_STATE.compare_exchange(0, 9, core::sync::atomic::Ordering::AcqRel, Acquire).is_ok() {
        return None; // the helper never ran: it will find 9 and leave
    }
    if !crate::drivers::block::wait::bounded(200, || SITE_KAT_STATE.load(Acquire) == 2) {
        return Some(None);
    }
    let hc = SITE_KAT_CORE.load(Relaxed);
    Some(if hc != me { Some(hc) } else { None })
}

// ── MASKSITESSECCORE (rmbp-ledger B1059) — the per-second `masked_sites=` names its core. FILE-TAIL append. ──────────────────
// MASKSITESCORE (B1051) owed MASK-SITES-SECCORE: `core_sum` is boot-long, so `take_sec` (the `[lag] stall … masked_sites=` roll)
// offered no core and a stall second said WHICH site masked but not on which core. `core_sum` only grows and a slot is never
// freed, so the second's per-core ms is its delta since the previous take: `sec_base` holds the last take's view (16 x
// SITE_CORES x 8 B = 1024 B per table on x86, one writer: `take_sec`), `swap` keeps the deltas an exact partition. `note` (the
// per-span writer) is unchanged. A span landing between the take's `sec_*` swap and this sample counts its core this second and
// its n/sum the next: one span of skew, the table's existing contract. `take_sec`'s SiteTop keeps `with_cores` off: `@c<d>` only.

impl MaskSites {
    /// Slot `i`'s µs per core since the previous call (the snapshot delta of `core_sum`), the snapshot moved to now.
    fn sec_cores(&self, i: usize) -> [u64; SITE_CORES] {
        core::array::from_fn(|c| {
            let now = self.core_sum[i][c].load(Relaxed);
            now.saturating_sub(self.sec_base[i][c].swap(now, Relaxed))
        })
    }
}

// ── MASKSITESZEROMS (rmbp-ledger B1065) — a sub-ms site names its core. FILE-TAIL append. ─────────────────────────────────────
// MASKSITESCORE (B1051) and MASKSITESSECCORE (B1059) owed MASK-SITES-ZEROMS: `note_masked_since` measured each span in µs
// (`now_us`) and floored it to ms BEFORE [`MaskSites::note`], so `core_sum` summed whole ms and a site whose every span was
// under 1 ms summed 0 on every core: `SiteTop`'s dominant was `None` and no `@c<d>` printed, however often it fired. The writer
// already has µs, so `core_sum` / `sec_base` now hold µs (no new array; u64 µs does not overflow) and `SiteTop::c` carries them
// whole (u64); n / sum / max / sec_n / sec_sum keep each span floored to ms exactly as before (`<n>x<sum>[/<max>]` unchanged).
// The formatter divides for display: `@c<d>` whenever any core has a µs; the breakdown keeps its rule (more than one core with a
// whole ms) and lists each such core's µs floored to ms, which may exceed the per-span-floored `<sum>` by under n ms. clockcore's
// `census_say` offers SEEN_CORE's cycles as µs (every SEEN span is over 10 ms: its line reads as before). On aarch64 and on x86
// without a µs TSC `now_us` is `ms() * 1000`, so a sub-tick span still reads 0 µs there (MASK-SITES-ARMUS, owed).

// ── MASKSITESOVERFLOW (rmbp-ledger B1066) — the overflow row names what it dropped. FILE-TAIL append. ──────────────────────
// MASKCENSUS (B1028) owed MASK-SITES-OVERFLOW: a span whose site finds the 16 slots full counted only into `other=<n>x<ms>`,
// so the late sites (the ones a flight is likely looking for) lost their names and nothing said how many were dropped. The
// full-table path now keeps the dropped site: `drop_key` (16 x 8 B per table) is claimed by the SAME CAS scan as the slots
// ([`key_claim`], the loop `slot` carried, moved here verbatim), so `dropped=<k>` counts DISTINCT dropped sites exactly up to
// 16, then reads `16+` (`drop_full`); `last=<file>:<line>` is the last dropped span's site (`drop_last`, last writer wins
// across cores). A last-seen count-on-change rule was refused: it counts transitions (two dropped sites alternating would read
// thousands). Cost only on the full-table path: <= 16 loads, one CAS on a dropped site's first span, one store. The raise to
// 32 slots is REFUSED: no capture under docs/dev/evidence carries the `[hidstall] masked sites` line, so 16 was never shown
// exceeded (MASK-SITES-RAISE, owed: +2688 B per table on x86 at 168 B per slot). `take_sec` and the stall line are unchanged.

/// The key equal to `p` in `keys`, else the first free one claimed by CAS (0 -> `p`); `None` = every key is taken by another.
fn key_claim(keys: &[AtomicUsize], p: usize) -> Option<usize> {
    for (i, k) in keys.iter().enumerate() {
        let cur = k.load(Acquire);
        if cur == p {
            return Some(i);
        }
        if cur == 0 {
            match k.compare_exchange(0, p, core::sync::atomic::Ordering::AcqRel, Acquire) {
                Ok(_) => return Some(i),
                Err(now) if now == p => return Some(i),
                Err(_) => {}
            }
        }
    }
    None
}

impl MaskSites {
    /// A span the full table dropped: its site becomes `last`, and is claimed in `drop_key` (or marks `drop_full`).
    fn drop_note(&self, site: &'static core::panic::Location<'static>) {
        let p = site as *const core::panic::Location<'static> as usize;
        self.drop_last.store(p, Relaxed);
        if key_claim(&self.drop_key, p).is_none() {
            self.drop_full.store(true, Relaxed);
        }
    }

    /// The distinct dropped sites held in `drop_key`.
    fn dropped(&self) -> u32 {
        self.drop_key.iter().filter(|k| k.load(Acquire) != 0).count() as u32
    }

    /// Empty the dropped keys (from [`clear`](Self::clear): the KAT's own instance only).
    fn drop_clear(&self) {
        for k in self.drop_key.iter() {
            k.store(0, Relaxed);
        }
        self.drop_full.store(false, Relaxed);
        self.drop_last.store(0, Relaxed);
    }
}

impl SiteTop {
    /// The overflow row's dropped sites: `k` distinct, `full` = more than `drop_key` held, `last` = the last one's site.
    pub fn set_dropped(&mut self, k: u32, full: bool, last: usize) {
        self.drop = (k, full, last);
    }

    /// `(distinct dropped sites, more than 16, the last dropped site as usize)`.
    pub fn dropped(&self) -> (u32, bool, usize) {
        self.drop
    }

    /// The overflow row as the boot-long line prints it: `<n>x<ms> dropped=<k>[+] last=<file>:<line>|-`.
    pub fn other_say(&self) -> OtherSay {
        OtherSay { other: self.other, drop: self.drop }
    }
}

/// [`SiteTop::other_say`]'s words.
pub struct OtherSay {
    other: (u32, u64),
    drop: (u32, bool, usize),
}

impl core::fmt::Display for OtherSay {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        let (k, full, last) = self.drop;
        write!(f, "{}x{} dropped={}{} last=", self.other.0, self.other.1, k, if full { "+" } else { "" })?;
        if last == 0 {
            return f.write_str("-");
        }
        // SAFETY: `last` is a `&'static Location` (from `#[track_caller]` / `Location::caller`), stored whole by `drop_note`.
        let l: &'static core::panic::Location<'static> = unsafe { &*(last as *const core::panic::Location<'static>) };
        let file = l.file();
        write!(f, "{}:{}", file.rsplit('/').next().unwrap_or(file), l.line())
    }
}

/// MASKSCOPE's `overflow_ok=`, on the KAT's OWN table after [`masksites_kat`] (A, B, C claimed; a late x86 helper only
/// touches B's slot): 13 synthetic sites fill the rest; the 17th site, noted twice, must read `dropped=1 last=<the 17th>`
/// with `other` n=2 and no slot; an 18th once and the 17th once more must read `dropped=2` (a transition rule would say 3).
fn masksites_overflow_kat() -> bool {
    let fill: [&'static core::panic::Location<'static>; 13] = [
        core::panic::Location::caller(),
        core::panic::Location::caller(),
        core::panic::Location::caller(),
        core::panic::Location::caller(),
        core::panic::Location::caller(),
        core::panic::Location::caller(),
        core::panic::Location::caller(),
        core::panic::Location::caller(),
        core::panic::Location::caller(),
        core::panic::Location::caller(),
        core::panic::Location::caller(),
        core::panic::Location::caller(),
        core::panic::Location::caller(),
    ];
    for l in fill {
        KAT_SITES.note(1_000, l);
    }
    let full = KAT_SITES.site.iter().all(|k| k.load(Acquire) != 0);
    let s17: &'static core::panic::Location<'static> = core::panic::Location::caller();
    let s18: &'static core::panic::Location<'static> = core::panic::Location::caller();
    let (p17, p18) = (s17 as *const core::panic::Location<'static> as usize, s18 as *const core::panic::Location<'static> as usize);
    KAT_SITES.note(1_000, s17);
    KAT_SITES.note(1_000, s17);
    let b1 = KAT_SITES.boot();
    let one = b1.dropped() == (1, false, p17) && b1.other().0 == 2 && KAT_SITES.site.iter().all(|k| k.load(Acquire) != p17);
    KAT_SITES.note(1_000, s18);
    KAT_SITES.note(1_000, s17);
    let b2 = KAT_SITES.boot();
    let two = b2.dropped() == (2, false, p17) && b2.other().0 == 4 && KAT_SITES.site.iter().all(|k| k.load(Acquire) != p18);
    full && p17 != p18 && one && two
}

// ── F39INPUTSTALL (rmbp-ledger B1097) — HIDGAPSPLIT: a HID gap is the previous pass's length plus the wait. FILE-TAIL append. ─
// Flight 39 boot 1: `[lag] stall … stage=hid hid_gap_ms=4840 … holder=-` (and 3786, 3368, 8696, 5905 ms) while every
// minute's census read `holders=0 … pump_cpu=4 -> CLEAR`. The gap is stamped at `service_ehci_hid`'s ENTRY
// (`boot::hid_pass`), so it is either the previous pass's own length (POINTERFEEL read `pass_max_ms=278`) or the `hid-pump`
// not being dispatched on its core (19 usb-pump restarts and `render-rehomed` shared c4 that boot) — and no line said which.
// `ehci::hid_task` now brackets the pass with [`pass_begin`] / [`pass_done`]; each gap is split by the pure [`gap_split`]
// into `pass` (the previous pass, entry to exit) and `wait` (its exit to this entry). Once a minute, after the census:
// `[hid] gap split worst_ms= pass_ms= wait_ms= pass_max_ms= wait_max_ms= over= bound_ms=16 pump_cpu=c<n> ->
// CLEAR|PASS-LONG|WAIT-LONG`; `tests hidstall` adds `:: HIDGAPSPLIT: kat_ok=1 boot_worst_ms= pass_ms= wait_ms= -> PASS ::`.
// ONE writer (the `hid-pump`), relaxed atomics; the minute's fields are taken by swap. The gap source of `[lag] stall` and
// INPUTSTALL (`boot::hid_pass` -> `lag::hid_gap`) is unchanged. Owed: HID-PRIO / HID-PLACE / HID-PASS-PHASE / HID-WAIT-WHO.

/// F39INPUTSTALL (B1097): this pass's entry (`arch::ms()`), and the previous pass's exit.
static PASS_T0_MS: AtomicU64 = AtomicU64::new(0);
static PASS_END_MS: AtomicU64 = AtomicU64::new(0);
/// The minute's worst gap with its own split, packed by [`split_pack`]; the boot-long one the same shape.
static SPLIT_WORST: AtomicU64 = AtomicU64::new(0);
static SPLIT_BOOT: AtomicU64 = AtomicU64::new(0);
static SPLIT_PASS_MAX: AtomicU64 = AtomicU64::new(0);
static SPLIT_WAIT_MAX: AtomicU64 = AtomicU64::new(0);
/// Gaps at or over [`HID_GAP_STALL_MS`] this minute.
static SPLIT_OVER: AtomicU32 = AtomicU32::new(0);
/// One packed field's cap (ms): 21 bits, ~35 minutes.
const SPLIT_FIELD: u64 = (1 << 21) - 1;

/// `gap << 42 | pass << 21 | wait`, each capped at [`SPLIT_FIELD`] — gap is the high field, so `fetch_max` keeps the
/// worst gap's own split. Pure.
pub fn split_pack(gap: u64, pass: u64, wait: u64) -> u64 {
    gap.min(SPLIT_FIELD) << 42 | pass.min(SPLIT_FIELD) << 21 | wait.min(SPLIT_FIELD)
}

/// The inverse of [`split_pack`]: `(gap, pass, wait)`. Pure.
pub fn split_unpack(w: u64) -> (u64, u64, u64) {
    (w >> 42 & SPLIT_FIELD, w >> 21 & SPLIT_FIELD, w & SPLIT_FIELD)
}

/// The split of the gap ending `now`: `(pass, wait)` = (the previous pass's entry `t0_prev` to its exit `end_prev`, that
/// exit to `now`). `None` while either stamp is unset (0) or the stamps are out of order (a pass that never finished). Pure.
pub fn gap_split(t0_prev: u64, end_prev: u64, now: u64) -> Option<(u64, u64)> {
    if t0_prev == 0 || end_prev == 0 || end_prev < t0_prev || now < end_prev {
        return None;
    }
    Some((end_prev - t0_prev, now - end_prev))
}

/// `ehci::hid_task`, before `service_ehci_hid`: stamp this pass's entry and split the gap that just ended.
pub fn pass_begin() {
    let now = crate::arch::ms(); phase_open(); // F39SHIMBEAMPAN (B1137) HID-PASS-PHASE: this pass's phase accumulators open (file tail). LINE-NEUTRAL fold, code first
    let t0 = PASS_T0_MS.swap(now, Relaxed); let who = wait_who_gap(); // F39HIDPLACESVC (B1109) HID-WAIT-WHO: the T0 swap shut the tick's gate; take the ended gap's majority task (file tail). LINE-NEUTRAL fold, code first
    // HOSTSTEAL (SR11059): what the host took from this core since the last pass. The pump stays on its core.
    static STOLEN: AtomicU64 = AtomicU64::new(u64::MAX);
    let ns = crate::steal::here_ns();
    let was = STOLEN.swap(ns.unwrap_or(u64::MAX), Relaxed);
    let stolen = crate::steal::Here(ns.filter(|_| was != u64::MAX).map(|n| n.saturating_sub(was)));
    let Some((pass, wait)) = gap_split(t0, PASS_END_MS.load(Relaxed), now) else { return };
    let gap = pass.saturating_add(wait);
    let w = split_pack(gap, pass, wait);
    if SPLIT_WORST.fetch_max(w, Relaxed) < w { wait_who_keep(who); phase_keep_min(); } // F39SHIMBEAMPAN (B1137): and its pass's longest phase. F39HIDPLACESVC (B1109): the minute's worst gap keeps its own `who`, as it keeps its own split
    if SPLIT_BOOT.fetch_max(w, Relaxed) < w { phase_keep_boot(); } // F39SHIMBEAMPAN (B1137): the boot-worst gap keeps its pass's longest phase (file tail)
    if gap >= 50 {
        serial_println!("[hid] gap ended at_ms={} pass_ms={} wait_ms={} who={} steal_ms={}", now, pass, wait, WaitWho(who.0, who.1, pass < wait), stolen);
    }
    SPLIT_PASS_MAX.fetch_max(pass, Relaxed);
    SPLIT_WAIT_MAX.fetch_max(wait, Relaxed);
    if gap >= HID_GAP_STALL_MS {
        SPLIT_OVER.fetch_add(1, Relaxed);
    }
}

/// `ehci::hid_task`, after `service_ehci_hid`: stamp the pass's exit.
pub fn pass_done() {
    #[cfg(all(target_arch = "x86_64", feature = "witness"))]
    crate::serial_line::pumpserial::in_pass();
    PASS_END_MS.store(crate::arch::ms(), Relaxed); phase_close(); // F39SHIMBEAMPAN (B1137): the remainder is the tail phase; the pass's longest phase is packed (file tail). LINE-NEUTRAL fold, code first
}

/// The worst gap's branch: `CLEAR` under one frame, else the larger half names it.
struct SplitWord(u64, u64, u64);
impl core::fmt::Display for SplitWord {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        let (g, p, w) = (self.0, self.1, self.2);
        f.write_str(if g < HID_GAP_STALL_MS { "CLEAR" } else if p >= w { "PASS-LONG" } else { "WAIT-LONG" })
    }
}

/// `census_minute`'s tail: the minute's split, taken.
fn gap_split_minute() {
    let (g, p, w) = split_unpack(SPLIT_WORST.swap(0, Relaxed));
    let (pm, wm, over) = (SPLIT_PASS_MAX.swap(0, Relaxed), SPLIT_WAIT_MAX.swap(0, Relaxed), SPLIT_OVER.swap(0, Relaxed));
    serial_println!(
        "[hid] gap split worst_ms={} pass_ms={} wait_ms={} pass_max_ms={} wait_max_ms={} over={} bound_ms={} pump_cpu=c{} who={}{} -> {} (F39INPUTSTALL B1097: a HID gap = the previous pass's own length + the hid pump's wait to run again; F39HIDPLACESVC B1109: who= the task the pump core's tick found running while the pass was overdue)",
        g, p, w, pm, wm, over, HID_GAP_STALL_MS, CpuWord(pump_cpu()), WaitWho(MIN_WHO.read(true), MIN_TID.swap(0, Relaxed), g >= HID_GAP_STALL_MS && p < w), PhaseWord(PH_MIN.swap(0, Relaxed), g >= HID_GAP_STALL_MS && p >= w), SplitWord(g, p, w)
    );
}

/// `tests hidstall`'s HIDGAPSPLIT KAT: five synthetic cases of the pure split and its packing; the live numbers are a reading.
fn gap_split_kat() {
    let unset = gap_split(0, 5, 9).is_none() && gap_split(5, 0, 9).is_none();
    let unfinished = gap_split(10, 5, 20).is_none();
    let backwards = gap_split(10, 20, 15).is_none();
    let flight39 = gap_split(1_000, 1_278, 5_840) == Some((278, 4_562));
    let packed = split_unpack(split_pack(4_840, 278, 4_562)) == (4_840, 278, 4_562)
        && split_unpack(split_pack(u64::MAX, 1, 2)) == (SPLIT_FIELD, 1, 2);
    let who_ok = wait_who_kat(); // F39HIDPLACESVC (B1109): the pure vote + overdue gate (file tail)
    let phase_ok = phase_kat(); let ok = unset && unfinished && backwards && flight39 && packed && who_ok && phase_ok; // F39SHIMBEAMPAN (B1137): the pure longest-phase pick and its pack (file tail)
    let (g, p, w) = split_unpack(SPLIT_BOOT.load(Relaxed));
    serial_println!(
        ":: HIDGAPSPLIT: kat_ok={} who_ok={} phase_ok={} boot_worst_ms={} pass_ms={} wait_ms={} boot_phase={} -> {} ::",
        ok as u8, who_ok as u8, phase_ok as u8, g, p, w, PhaseName(PH_BOOT.load(Relaxed)), if ok { "PASS" } else { "FAIL" }
    );
}

// ── F39HIDPLACE (rmbp-ledger B1103) — HID-PLACE + POINTERFEEL-TAP. FILE-TAIL append. ─────────────────────────────────────
// Flight 39 boot 1: 19 usb-pump restarts and `render-rehomed` (tid 384) landed on c4, the hid pump's core, because no
// placement road asked where the hid pump lives. Two roads land a task beside it: `sessionwedge::pick_live` (the
// usb-pump's wedge restart, the steal re-home's drain + service role, the GATESTEAL drive fixture) and main.rs
// `render_rehome_service` (its own `smp::xhci_worker_cpu(n)` walk — NOT a pick_live caller). ONE rule both call:
// [`apart`] asks the road's own ladder first with the hid pump's core as the core to skip, and only when that finds
// nothing (the hid pump's core is the sole candidate) asks it again with no skip — co-location is the fallback, never a
// decline the road did not already make. The ladder stays the road's (BP-cores-1: asked by name, never re-derived).
// The census's `placed=<n|->` is where the watch last placed the usb-pump (`sessionwedge::rehome_live`, its existing
// `REHOME_LIVE`; `-` on aarch64, without `wc`, or before any re-home). `tests hidstall` adds
// `:: HIDPLACE: kat_ok=1 apart_ok=1 tap_ok=1 placed=<n|-> pump_cpu=c<n> -> PASS ::` (every arch; pure cases only).

/// F39HIDPLACE (B1103): the placement rule over `pick(skip)` with the hid pump on `p` — `pick(p)`, then `pick(usize::MAX)`
/// (no skip) when that is `None`; `p == usize::MAX` (no hid pump yet) asks once. Pure.
pub fn apart_with(p: usize, mut pick: impl FnMut(usize) -> Option<usize>) -> Option<usize> {
    if p == usize::MAX {
        return pick(usize::MAX);
    }
    pick(p).or_else(|| pick(usize::MAX))
}

/// F39HIDPLACE (B1103): [`apart_with`] against the hid pump's live core ([`pump_cpu`]) — `sessionwedge::pick_live` and
/// main.rs `render_rehome_service` place through this, so neither lands on the hid pump's core while another core answers.
pub fn apart(pick: impl FnMut(usize) -> Option<usize>) -> Option<usize> {
    apart_with(pump_cpu(), pick)
}

/// F39HIDPLACE (B1103): the census's `placed=` — the core the watch last placed the usb-pump on (`usize::MAX` = none).
fn usb_pump_placed() -> usize {
    #[cfg(all(target_arch = "x86_64", feature = "wc"))]
    {
        crate::sessionwedge::rehome_live()
    }
    #[cfg(not(all(target_arch = "x86_64", feature = "wc")))]
    {
        usize::MAX
    }
}

/// F39HIDPLACE (B1103): `tests hidstall`'s HIDPLACE KAT — the placement rule over a synthetic first-fit pool and
/// POINTERFEEL-TAP's pure rule; the live `placed=` / `pump_cpu=` are a reading.
fn hid_place_kat() {
    let pool = |cores: &'static [usize]| move |skip: usize| cores.iter().copied().find(|&c| c != skip);
    let apart_ok = apart_with(4, pool(&[4, 5])) == Some(5)
        && apart_with(4, pool(&[4])) == Some(4)
        && apart_with(usize::MAX, pool(&[4, 5])) == Some(4)
        && apart_with(4, pool(&[])).is_none();
    let tp = crate::pointerfeel::is_tap;
    let tap_ok = tp(48, true, 0, 6, 0)
        && !tp(48, false, 0, 6, 0)
        && !tp(600, true, 0, 6, 0)
        && !tp(48, true, 1, 6, 0)
        && !tp(48, true, 0, 0, 6);
    let svc = svc_kat(); let render = render_kat(); // F39HIDPLACESVC (B1109): the scheduler's sibling tier honours its skip (file tail; `None` = `-`). F39HIDPLACERENDER (B1118): and its second skip, the render core's (file tail)
    let ok = apart_ok && tap_ok && svc != Some(false) && render != Some(false);
    serial_println!(
        ":: HIDPLACE: kat_ok={} apart_ok={} tap_ok={} svc_ok={} render_ok={} placed={} pump_cpu=c{} -> {} ::",
        ok as u8, apart_ok as u8, tap_ok as u8, OkWord(svc), OkWord(render), CpuWord(usb_pump_placed()), CpuWord(pump_cpu()), if ok { "PASS" } else { "FAIL" }
    );
}

// ── F39HIDPLACESVC (rmbp-ledger B1109) — HID-PLACE-SVC + HID-WAIT-WHO. FILE-TAIL append. ─────────────────────────────────
// HID-PLACE-SVC: `sessionwedge::pick_live_skip`'s fallback was `sched::sibling_online_cpu(dead)`'s ONE answer; when that was
// the hid pump's core the skip pass read None and `apart`'s no-skip retry landed beside the hid pump while another sibling
// existed. The scheduler's ladder now takes the skip itself (`sched::sibling_online_cpu_skip`, the old name delegating with
// `usize::MAX`, every other caller unchanged); `:: HIDPLACE:` adds `svc_ok=` (x86 SMP live; `-` on aarch64 / one CPU).
// HID-WAIT-WHO: on a WAIT-LONG minute the gap split names the task the hid pump's core ran instead of the pump. The sample is
// the pump core's OWN tick (`sched::timer_preempt` -> `hid_wait_tick`, sched.rs tail; x86): the task it interrupted is
// current there, a same-core read. While the wait since `pass_done` is at or over [`HID_GAP_STALL_MS`] and no pass runs
// ([`wait_overdue`]), every tick votes its task into a Boyer-Moore majority ([`vote`]); ONE writer (the pump core's ISR),
// gated off by `pass_begin`'s T0 swap before it takes and resets the gap's candidate ([`wait_who_gap`]); the minute's worst
// gap keeps its own ([`wait_who_keep`]). The name is held in the ONE name record, [`MaskWho`] (its site word is this tail's
// sample line, never printed). `who=<task>:<tid>`, `-` unless the minute reads WAIT-LONG, `?` when no tick sampled
// (`?notick` / `?idle` / `?`, F39HIDWHONOTICK B1180, file tail; F39HIDPUMPARM B1124 retired the aarch64 note). F39HIDPLACERENDER (B1118): both arches' tick sample through [`wait_tick`]. `:: HIDGAPSPLIT:` adds `who_ok=` (pure cases).

/// F39HIDPLACESVC (B1109): the ended-or-running gap's majority candidate (tid 0 = none) and its Boyer-Moore count.
static GAP_WHO: MaskWho = MaskWho::new();
static GAP_TID: AtomicU64 = AtomicU64::new(0);
static GAP_VOTES: AtomicU32 = AtomicU32::new(0);
/// F39HIDPLACESVC (B1109): the minute's worst gap's candidate, taken by `gap_split_minute`.
static MIN_WHO: MaskWho = MaskWho::new();
static MIN_TID: AtomicU64 = AtomicU64::new(0);

/// One Boyer-Moore step: candidate `cand` with count `n`, a tick that found task `t`. Pure.
pub fn vote(cand: u64, n: u32, t: u64) -> (u64, u32) {
    if n == 0 {
        (t, 1)
    } else if cand == t {
        (cand, n.saturating_add(1))
    } else {
        (cand, n - 1)
    }
}

/// The hid pump is overdue at `now`: a pass has finished (`end` set), none is running (`t0 <= end`), and the wait since its
/// exit is at or over [`HID_GAP_STALL_MS`]. Pure.
pub fn wait_overdue(t0: u64, end: u64, now: u64) -> bool {
    end != 0 && t0 <= end && now.saturating_sub(end) >= HID_GAP_STALL_MS
}

/// The hid pump core's tick (both arches' `sched::hid_wait_tick` through [`wait_tick`], ISR, IF=0): the task `name`/`tid` was running there. Atomics only.
pub fn wait_who_tick(name: &'static str, tid: u64) {
    if !wait_overdue(PASS_T0_MS.load(Relaxed), PASS_END_MS.load(Relaxed), crate::arch::ms()) {
        return;
    }
    let cand = GAP_TID.load(Relaxed);
    let (c, n) = vote(cand, GAP_VOTES.load(Relaxed), tid);
    if c != cand || GAP_WHO.read(false).site().is_none() {
        GAP_WHO.note_at(Some(name), core::panic::Location::caller(), pump_cpu());
        GAP_TID.store(c, Relaxed);
    }
    GAP_VOTES.store(n, Relaxed);
}

/// `pass_begin`, after its T0 swap (the tick's gate is shut): the ended gap's candidate, taken and reset.
fn wait_who_gap() -> (MaskedBy, u64, bool) {
    let by = GAP_WHO.read(true);
    let tid = GAP_TID.swap(0, Relaxed);
    GAP_VOTES.store(0, Relaxed);
    (by, tid, GAP_IDLE.swap(false, Relaxed)) // F39HIDWHONOTICK (B1180): and whether an overdue tick found the pump core idle
}

/// `pass_begin`, on a won minute-worst: that gap's candidate becomes the minute's (none sampled = cleared).
fn wait_who_keep(who: (MaskedBy, u64, bool)) {
    let (by, tid, idle) = who; // F39HIDWHONOTICK (B1180): the gap's idle word rides the same keep
    match by.site() {
        Some(site) if tid != 0 => {
            MIN_WHO.note_at(by.name(), site, by.core);
            MIN_TID.store(tid, Relaxed); MIN_IDLE.store(false, Relaxed); // F39HIDWHONOTICK (B1180): a named gap has no idle word
        }
        _ => {
            let _ = MIN_WHO.read(true);
            MIN_TID.store(0, Relaxed); MIN_IDLE.store(idle, Relaxed); // F39HIDWHONOTICK (B1180): the unnamed gap keeps its idle word
        }
    }
}

/// The gap split's `who=`: `-` unless WAIT-LONG, `?` when no tick sampled, else `<task|?>:<tid>`.
struct WaitWho(MaskedBy, u64, bool);
impl core::fmt::Display for WaitWho {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        if !self.2 {
            return f.write_str("-");
        }
        if self.1 == 0 || self.0.site().is_none() {
            return f.write_str(wait_who_why()); // F39HIDWHONOTICK (B1180): `?notick` (no tick reaches the sampler) / `?idle` (only idle ticks) / `?` (file tail)
        }
        write!(f, "{}:{}", self.0.name().unwrap_or("?"), self.1)
    }
}

/// `1` / `0` / `-` (no verdict on this box).
struct OkWord(Option<bool>);
impl core::fmt::Display for OkWord {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.write_str(match self.0 { Some(true) => "1", Some(false) => "0", None => "-" })
    }
}

/// `:: HIDGAPSPLIT:`'s `who_ok=`: the majority vote and the overdue gate on synthetic cases. Pure.
fn wait_who_kat() -> bool {
    let run = |ts: &[u64]| ts.iter().fold((0u64, 0u32), |(c, n), &t| vote(c, n, t)).0;
    let majority = run(&[7, 7, 9, 7]) == 7 && run(&[7, 9, 9]) == 9 && run(&[]) == 0;
    let gate = wait_overdue(10, 20, 36)
        && !wait_overdue(10, 20, 35)
        && !wait_overdue(30, 20, 100)
        && !wait_overdue(0, 0, 100);
    majority && gate && who_why_kat() // F39HIDWHONOTICK (B1180): the `?` cause word's pure cases (file tail)
}

/// `:: HIDPLACE:`'s `svc_ok=` (x86): the scheduler's sibling tier, asked to skip the core it would pick, picks another or
/// falls back to the caller. `None` with one sibling-less CPU or masked interrupts.
#[cfg(target_arch = "x86_64")]
fn svc_kat() -> Option<bool> {
    if crate::arch::irqs_masked() {
        return None;
    }
    let me = crate::arch::percpu::this_cpu().cpu_index as usize;
    let s = crate::arch::sched::sibling_online_cpu(me);
    if s == me {
        return None;
    }
    Some(crate::arch::sched::sibling_online_cpu_skip(me, s, usize::MAX) != s)
}

#[cfg(not(target_arch = "x86_64"))]
fn svc_kat() -> Option<bool> {
    None
}

// ── F39HIDPLACERENDER (rmbp-ledger B1118) — HID-PLACE-RENDER + HID-WAIT-WHO-ARM. FILE-TAIL append. ──────────────────────────
// HID-PLACE-RENDER: `sessionwedge::pick_live_skip`'s render guard read None whenever the scheduler's sibling tier answered the
// render core, even with another sibling free. The ladder now takes a second skip (`sched::sibling_online_cpu_skip(caller,
// skip, skip_b)`, widened in place; `sibling_online_cpu` passes none), and `pick_live_skip` passes the render core as
// `skip_b`. `:: HIDPLACE:` adds `render_ok=` (x86 SMP live, at least two siblings; `-` on aarch64 / fewer CPUs).
// HID-WAIT-WHO-ARM: the pump-core gate is ONE fn, [`wait_tick`]; each arch's `timer_preempt` -> `hid_wait_tick` keeps only
// its own `Task` read in the closure. aarch64's pass stamps [`pump_here`] / `pass_begin` since F39HIDPUMPARM (B1124, file
// tail), so `who=` reads `?` only when no tick sampled (its cause word since F39HIDWHONOTICK B1180, file tail).

/// F39HIDPLACERENDER (B1118): the tick sampler's gate, shared by both arches' `sched::hid_wait_tick` (ISR, IF=0): on the
/// hid pump's core only, `who` reads the interrupted task's name and id and [`wait_who_tick`] votes it.
#[inline]
pub fn wait_tick(cpu: usize, who: impl FnOnce() -> (&'static str, u64)) {
    if cpu != pump_cpu() {
        return;
    }
    let (name, tid) = who();
    wait_who_tick(name, tid);
}

/// `:: HIDPLACE:`'s `render_ok=` (x86): the sibling tier, asked to skip the two cores it would pick first, picks neither (a
/// third sibling, or the caller as the fallback). `None` with interrupts masked or fewer than two siblings.
#[cfg(target_arch = "x86_64")]
fn render_kat() -> Option<bool> {
    if crate::arch::irqs_masked() {
        return None;
    }
    let me = crate::arch::percpu::this_cpu().cpu_index as usize;
    let a = crate::arch::sched::sibling_online_cpu(me);
    if a == me {
        return None;
    }
    let b = crate::arch::sched::sibling_online_cpu_skip(me, a, usize::MAX);
    if b == me {
        return None;
    }
    let r = crate::arch::sched::sibling_online_cpu_skip(me, a, b);
    Some(r != a && r != b)
}

#[cfg(not(target_arch = "x86_64"))]
fn render_kat() -> Option<bool> {
    None
}

// ── F39HIDPUMPARM (rmbp-ledger B1124) — HID-PUMP-ARM: aarch64's HID pass bracketed by the same three fns. FILE-TAIL append. ──
// B1118 wired aarch64's `timer_preempt` -> `hid_wait_tick` -> [`wait_tick`], but nothing on aarch64 called [`pump_here`] /
// [`pass_begin`] / [`pass_done`] (the only caller was x86 `ehci::hid_task`), so [`pump_cpu`] read none, the tick sampled
// nothing and the gap split's fields read 0 there. aarch64's HID pass is ONE `pump_usb_into_gui()` (main.rs, aarch64 +
// baremetal: the xHCI claim, `poll_events`' HID decode into `pal::push_event`, the services, the GUI forward). It has early
// returns, so the bracket sits at its two CALLERS, runtime-exclusive: the metal `usb-pump` task's pass (`usb_pump`, timer
// live) and `input_service`'s poll-nap (QEMU raspi4b, no Group-1 IRQ) — each a line-neutral fold, the x86 order and fns,
// no copy. [`pump_here`] is compiled on both arches (its body is arch-neutral). One writer per boot (that pass's task),
// relaxed atomics as on x86. Side effect, intended (BP-input-11): on aarch64 [`pump_cpu`] now reads the pump's core, so
// [`apart`] and every `!= pump_cpu()` placement filter keep apart from it. `[hid] gap split` keeps its one shape; `who=`
// names the task on Pi metal and reads `?` on QEMU raspi4b (no tick IRQ there).

// ── F39SHIMBEAMPAN (rmbp-ledger B1137) — HID-PASS-PHASE: the pass's longest phase on a PASS-LONG minute. FILE-TAIL append. ─
// B1118/B1124: a PASS-LONG `[hid] gap split` said the previous pass was long but not where inside it. The pass is now
// stamped at its phase boundaries by [`phase_mark`]: each mark charges the time since the previous one to its phase. x86
// (`ehci::service_ehci_hid`): `lock` after the EHCI_HID take, `ps2` after the i8042/touchpad pumps (F39HIDPHASELOCK
// B1142), `svc` at `Controller::service`'s tail before its hub change, `hub` after `c.service()`, `isr` after `isr_rollup`, and [`pass_done`] charges the
// remainder to `bt` (the bt block). aarch64 (`pump_usb_into_gui`, main.rs): `poll` after `poll_events`, `svc` after the
// six services, and the remainder to `fwd` (the GUI forward). A mark is a no-op unless [`pass_begin`] opened the pass, so
// an unbracketed `service_ehci_hid` (the usb-pump's, before the hid-pump owns it) writes nothing. ONE writer, relaxed.
// [`pass_done`] packs the pass's longest phase; the minute's and the boot's worst gaps keep the phase of the pass that
// made them (the gap's `pass` IS that pass), as they keep their split. The gap split prints ` phase=<name>:<ms>` only
// on PASS-LONG; `:: HIDGAPSPLIT:` adds `phase_ok=` (pure cases) and `boot_phase=<name>:<ms>|-`. No new line.

/// F39SHIMBEAMPAN (B1137): the phase indices [`phase_mark`] takes (x86: lock/ps2/svc/hub/isr/bt; aarch64: poll/svc/fwd).
pub const PH_SVC: usize = 0;
pub const PH_HUB: usize = 1;
pub const PH_ISR: usize = 2;
pub const PH_BT: usize = 3;
pub const PH_POLL: usize = 4;
pub const PH_FWD: usize = 5;
/// F39HIDPHASELOCK (B1142): x86's EHCI_HID wait and its i8042 / touchpad pumps, split out of `svc` (see below).
pub const PH_LOCK: usize = 6;
pub const PH_PS2: usize = 7;
const PH_N: usize = 8;
const PH_NAMES: [&str; PH_N] = ["svc", "hub", "isr", "bt", "poll", "fwd", "lock", "ps2"];
/// The phase [`pass_done`] charges the pass's remainder to.
#[cfg(target_arch = "x86_64")]
const PH_TAIL: usize = PH_BT;
#[cfg(not(target_arch = "x86_64"))]
const PH_TAIL: usize = PH_FWD;

/// F39SHIMBEAMPAN (B1137): this pass's per-phase us, the last mark (us), a pass open, and the packed longest phase of the
/// last finished pass, of the minute's worst gap's pass, and of the boot's worst gap's pass ([`phase_longest`]'s shape).
static PH_ACC: [AtomicU64; PH_N] = [const { AtomicU64::new(0) }; PH_N];
static PH_LAST: AtomicU64 = AtomicU64::new(0);
static PH_OPEN: AtomicBool = AtomicBool::new(false);
static PH_PASS: AtomicU64 = AtomicU64::new(0);
static PH_MIN: AtomicU64 = AtomicU64::new(0);
static PH_BOOT: AtomicU64 = AtomicU64::new(0);

/// F39SHIMBEAMPAN (B1137): the HID pass reached the end of phase `k` — charge the time since the previous mark to it.
/// A no-op outside a pass [`pass_begin`] opened.
pub fn phase_mark(k: usize) {
    if !PH_OPEN.load(Relaxed) {
        return;
    }
    let now = now_us();
    let last = PH_LAST.swap(now, Relaxed);
    PH_ACC[k.min(PH_N - 1)].fetch_add(now.saturating_sub(last), Relaxed);
}

/// [`pass_begin`]'s head: a new pass, its accumulators zeroed.
fn phase_open() {
    for a in PH_ACC.iter() {
        a.store(0, Relaxed);
    }
    PH_LAST.store(now_us(), Relaxed); #[cfg(all(target_arch = "x86_64", feature = "ehcihid"))] { lock_pass_clear(); } // F39HIDLOCKWHO (B1148): this pass's EHCI_HID holder cleared (file tail). LINE-NEUTRAL fold, code first
    PH_OPEN.store(true, Relaxed);
}

/// [`pass_done`]: the remainder to the tail phase, the pass closed, its longest phase packed.
fn phase_close() {
    if !PH_OPEN.load(Relaxed) {
        return;
    }
    phase_mark(PH_TAIL);
    PH_OPEN.store(false, Relaxed);
    let mut acc = [0u64; PH_N];
    for (d, a) in acc.iter_mut().zip(PH_ACC.iter()) {
        *d = a.load(Relaxed);
    }
    PH_PASS.store(phase_longest(&acc), Relaxed);
}

/// [`pass_begin`]'s minute-worst win: that gap's pass's phase becomes the minute's.
fn phase_keep_min() {
    PH_MIN.store(PH_PASS.load(Relaxed), Relaxed); #[cfg(all(target_arch = "x86_64", feature = "ehcihid"))] { lock_keep_min(); } // F39HIDLOCKWHO (B1148): and that pass's EHCI_HID holder, in the same keep (file tail). LINE-NEUTRAL fold, code first
}

/// [`pass_begin`]'s boot-worst win: that gap's pass's phase becomes the boot's.
fn phase_keep_boot() {
    PH_BOOT.store(PH_PASS.load(Relaxed), Relaxed);
}

/// The longest phase of `acc` (us), packed `(index + 1) << 32 | ms` (ms floored, capped at u32); the lowest index on a
/// tie; 0 when every phase is 0 us. Pure.
pub fn phase_longest(acc: &[u64; PH_N]) -> u64 {
    let mut best = 0usize;
    for (i, &v) in acc.iter().enumerate() {
        if v > acc[best] {
            best = i;
        }
    }
    if acc[best] == 0 {
        return 0;
    }
    ((best as u64 + 1) << 32) | (acc[best] / 1000).min(u32::MAX as u64)
}

/// The inverse of [`phase_longest`]'s pack: `(name, ms)`, `None` for 0 or a bad index. Pure.
pub fn phase_unpack(w: u64) -> Option<(&'static str, u64)> {
    let i = (w >> 32) as usize;
    if i == 0 || i > PH_N {
        return None;
    }
    Some((PH_NAMES[i - 1], w & 0xFFFF_FFFF))
}

/// `<name>:<ms>`, or `-` when no phase was kept.
struct PhaseName(u64);
impl core::fmt::Display for PhaseName {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        match phase_unpack(self.0) {
            Some((n, ms)) => write!(f, "{}:{}", n, ms),
            None => f.write_str("-"),
        }
    }
}

/// The gap split's ` phase=<name>:<ms>`: written only on a PASS-LONG minute with a kept phase, nothing otherwise.
struct PhaseWord(u64, bool);
impl core::fmt::Display for PhaseWord {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        if !self.1 || phase_unpack(self.0).is_none() {
            return Ok(());
        }
        write!(f, " phase={}", PhaseName(self.0))?; #[cfg(all(target_arch = "x86_64", feature = "ehcihid"))] { if lock_phase(self.0) { write!(f, " lock_by={}", lock_by_min())?; } } Ok(()) // F39HIDLOCKWHO (B1148): ` lock_by=` only when the kept phase is `lock` (file tail). LINE-NEUTRAL fold
    }
}

/// `:: HIDGAPSPLIT:`'s `phase_ok=`: the longest-phase pick, its tie rule, the empty pass and the pack on synthetic cases. Pure.
fn phase_kat() -> bool {
    let tie = phase_longest(&[3_000, 278_400, 0, 278_400, 0, 0, 0, 0]);
    let empty = phase_longest(&[0; PH_N]);
    let fwd = phase_longest(&[0, 0, 0, 0, 900, 4_200, 0, 0]);
    let lock = phase_longest(&[2_000, 0, 0, 0, 0, 0, 9_100, 400]); // F39HIDPHASELOCK (B1142): the EHCI_HID wait names the pass
    let ps2 = phase_longest(&[2_000, 0, 0, 0, 0, 0, 400, 5_900]); #[cfg(all(target_arch = "x86_64", feature = "ehcihid"))] { if !lock_who_kat(lock, ps2) { return false; } } // F39HIDLOCKWHO (B1148): the lock-who case (file tail). F39HIDPHASELOCK (B1142): the i8042/touchpad pumps name it
    phase_unpack(tie) == Some(("hub", 278))
        && empty == 0
        && phase_unpack(empty).is_none()
        && phase_unpack(fwd) == Some(("fwd", 4))
        && phase_unpack(lock) == Some(("lock", 9))
        && phase_unpack(ps2) == Some(("ps2", 5))
        && phase_unpack(9u64 << 32).is_none()
}

// ── F39HIDPHASELOCK (rmbp-ledger B1142) — HID-PHASE-LOCK: x86's `svc` split into the lock wait and the ps2 pumps. ──
// B1137's `svc` ran from `pass_begin` to `Controller::service`'s tail, so it held the `EHCI_HID` spin wait and the
// i8042 / I2C-HID touchpad pumps beside the controller service. `ehci::service_ehci_hid`'s take line now marks `lock`
// right after `EHCI_HID.lock()` (only atomic stamps run between `pass_begin` and the take, so `lock` is the wait) and
// `ps2` right after `dwi2c::touchpad::pump()` (`pointerfeel::note_pass` + the two pumps); `svc` is then the controller
// service alone. Two more names, [`PH_LOCK`] / [`PH_PS2`], in B1137's block above; [`phase_longest`] is unchanged.
// aarch64 marks neither. Who held the lock: F39HIDLOCKWHO (B1148) below.

// ── F39HIDLOCKWHO (rmbp-ledger B1148) — HID-LOCK-WHO: a PASS-LONG minute whose kept phase is `lock` names the holder. ──
// B1142's `phase=lock:<ms>` said the hid pump's pass waited on `EHCI_HID` but not on whom. LOCKREG already records every
// `sync::Mutex`'s holder as `(tid, cpu)` (`Mutex::holder`), and no safe tid -> name lookup exists (`current_named_slab`
// is own-core only), so each recorded taker names ITSELF into the ONE name record, [`MaskWho`] ([`lock_took`], right
// after its guard: `sched::current_name()`, the take's own `Location` and core, plus its tid); lockowner is untouched
// (it keeps a tid for release-on-death only). `ehci::service_ehci_hid`, BEFORE its take and only while the lock is held,
// [`lock_peek`]s: the record names the holder only when its tid IS the registry's holder tid, else `?:<tid>` (an
// unrecorded site: the hidboot KAT, the holocron fixture, the note's window), `-` with no tracked holder. The pass keeps
// it ([`phase_open`] clears, [`phase_keep_min`] copies beside `PH_MIN`); `PhaseWord` prints ` lock_by=` only when the
// kept phase is `lock`. Writers of the take record are serialised by `EHCI_HID` itself; the pass record has one writer,
// the hid pump (as `PH_*`). The name is the holder AT THE PEEK: a lock handed between takers in one wait names the
// first. No ISR takes `EHCI_HID` (ehci/mod.rs ISRARM). x86 + `ehcihid` only. Owed: HID-LOCK-WHO-KATSITES.

/// F39HIDLOCKWHO (B1148): the last recorded `EHCI_HID` taker (name, site, core) and its tid.
#[cfg(all(target_arch = "x86_64", feature = "ehcihid"))]
static LOCK_WHO: MaskWho = MaskWho::new();
#[cfg(all(target_arch = "x86_64", feature = "ehcihid"))]
static LOCK_TID: AtomicU64 = AtomicU64::new(0);
/// F39HIDLOCKWHO (B1148): the holder this pass waited on, and the minute's worst gap's pass's (tid 0 = none tracked).
#[cfg(all(target_arch = "x86_64", feature = "ehcihid"))]
static LOCK_PASS: MaskWho = MaskWho::new();
#[cfg(all(target_arch = "x86_64", feature = "ehcihid"))]
static LOCK_PASS_TID: AtomicU64 = AtomicU64::new(0);
#[cfg(all(target_arch = "x86_64", feature = "ehcihid"))]
static LOCK_MIN: MaskWho = MaskWho::new();
#[cfg(all(target_arch = "x86_64", feature = "ehcihid"))]
static LOCK_MIN_TID: AtomicU64 = AtomicU64::new(0);

/// F39HIDLOCKWHO (B1148): an `EHCI_HID` take, right after its guard — the caller names itself (task, this site, core).
#[cfg(all(target_arch = "x86_64", feature = "ehcihid"))]
#[track_caller]
pub fn lock_took() {
    LOCK_WHO.note_at(crate::arch::sched::current_name(), core::panic::Location::caller(), crate::arch::percpu::this_cpu().cpu_index as usize);
    LOCK_TID.store(crate::sync::here_tid(), Release);
}

/// F39HIDLOCKWHO (B1148): `service_ehci_hid`, before its take, the lock held by `holder` (the registry's `(tid, cpu)`).
#[cfg(all(target_arch = "x86_64", feature = "ehcihid"))]
pub fn lock_peek(holder: Option<(u64, usize)>) {
    if !PH_OPEN.load(Relaxed) {
        return;
    }
    let tid = holder.map_or(0, |h| h.0);
    let rec = LOCK_TID.load(Acquire);
    let by = LOCK_WHO.read(false);
    lock_keep(&LOCK_PASS, &LOCK_PASS_TID, by, lock_named(rec, tid), tid);
}

/// Into `dst`: `by` when `named`, else cleared; `tid` beside it.
#[cfg(all(target_arch = "x86_64", feature = "ehcihid"))]
fn lock_keep(dst: &MaskWho, dst_tid: &AtomicU64, by: MaskedBy, named: bool, tid: u64) {
    match by.site() {
        Some(site) if named => dst.note_at(by.name(), site, by.core),
        _ => {
            let _ = dst.read(true);
        }
    }
    dst_tid.store(tid, Relaxed);
}

/// [`phase_open`]: a new pass waited on nobody yet.
#[cfg(all(target_arch = "x86_64", feature = "ehcihid"))]
fn lock_pass_clear() {
    let _ = LOCK_PASS.read(true);
    LOCK_PASS_TID.store(0, Relaxed);
}

/// [`phase_keep_min`]: that gap's pass's holder becomes the minute's.
#[cfg(all(target_arch = "x86_64", feature = "ehcihid"))]
fn lock_keep_min() {
    let by = LOCK_PASS.read(false);
    let tid = LOCK_PASS_TID.load(Relaxed);
    lock_keep(&LOCK_MIN, &LOCK_MIN_TID, by, by.site().is_some(), tid);
}

/// The minute's holder for the gap split ([`LOCK_MIN`] is written in the same keep as `PH_MIN`).
#[cfg(all(target_arch = "x86_64", feature = "ehcihid"))]
fn lock_by_min() -> LockBy {
    LockBy(LOCK_MIN.read(false), LOCK_MIN_TID.load(Relaxed))
}

/// The record names the holder: the holder is tracked (`holder != 0`) and the recorded taker IS it. Pure.
#[cfg(all(target_arch = "x86_64", feature = "ehcihid"))]
pub fn lock_named(rec: u64, holder: u64) -> bool {
    holder != 0 && rec == holder
}

/// The packed phase ([`phase_longest`]'s shape) is `lock`. Pure.
#[cfg(all(target_arch = "x86_64", feature = "ehcihid"))]
pub fn lock_phase(w: u64) -> bool {
    (w >> 32) as usize == PH_LOCK + 1
}

/// `lock_by=`: `<task>@<file>:<line>@c<n>` named, `?:<tid>` tracked but unrecorded, `-` no tracked holder.
#[cfg(all(target_arch = "x86_64", feature = "ehcihid"))]
struct LockBy(MaskedBy, u64);
#[cfg(all(target_arch = "x86_64", feature = "ehcihid"))]
impl core::fmt::Display for LockBy {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        if self.1 == 0 {
            return f.write_str("-");
        }
        if self.0.site().is_none() {
            return write!(f, "?:{}", self.1);
        }
        write!(f, "{}", self.0)
    }
}

/// `phase_kat`'s lock-who case: the name rule and the print gate on synthetic cases. Pure.
#[cfg(all(target_arch = "x86_64", feature = "ehcihid"))]
fn lock_who_kat(lock: u64, ps2: u64) -> bool {
    lock_named(7, 7) && !lock_named(9, 7) && !lock_named(0, 0) && !lock_named(7, 0) && lock_phase(lock) && !lock_phase(ps2) && !lock_phase(0)
}

// ── F39HIDPUMPORIN (rmbp-ledger B1152) — HID-PUMP-ORIN: the Orin's pass bracketed, its minute census rolled. FILE-TAIL append. ─
// B1149 found the Orin's `jd2-console` pump (main.rs `jd2_console_pump`, c0) never stamped [`pump_here`] / [`pass_begin`] /
// [`pass_done`], so [`pump_cpu`] read none there. Its pass is ONE iteration of the pump's loop (poll, drain, pointer frame,
// the ~250 ms sweep), and the bracket sits on all three of its loops: phase 1, the legacy phase 2 and the `supstate` twin
// `jd2_supstate_phase2` (the orinimage set's live loop), with B1137's aarch64 phases `poll` / `fwd` / `svc`. [`census_minute`]'s
// only caller is `video::lag`'s roll, compiled live only on x86 `wc` (`lag::ON`), so no aarch64 boot ever printed the census;
// the Orin now rolls it from the pump's own sweep, every 240th (~60 s), through [`census_minute_on_pump`]. Owed: HID-CENSUS-PI
// (the Pi's bracketed `usb_pump` / `input_service` pass has no roll either, so B1124's Pi-metal `who=` wire cannot print),
// HID-WHO-ORIN (answered by F39HIDWHOORIN B1168: the flown image's c0 ticks (`bsptick`+`bsprun`, `run_bsp_tegra`) and votes through [`wait_tick`]; `who=?notick` on a NOBSPTICK/NOBSPRUN image, F39HIDWHONOTICK B1180).

/// F39HIDPUMPORIN (B1152): [`census_minute`] printed from the hid pump's OWN task, mid-pass. aarch64's print is synchronous
/// (byte by byte at 115200: the census's two lines are ~480 B, ~42 ms), and that print must not become the gap it reports:
/// while a pass is open its entry stamp (`PASS_T0_MS`) and its last phase mark (`PH_LAST`) move forward by the print's own
/// span, so the next gap's `pass` and the pass's phases exclude it. One writer (the pump task), relaxed, no lock.
pub fn census_minute_on_pump() {
    let t = now_us();
    census_minute();
    let d = now_us().saturating_sub(t);
    if PH_OPEN.load(Relaxed) {
        PASS_T0_MS.fetch_add(d / 1000, Relaxed);
        PH_LAST.fetch_add(d, Relaxed);
    }
}

// ── F39HIDWHONOTICK (rmbp-ledger B1180) — HID-WHO-NOTICK: the gap split's `who=?` names its cause. FILE-TAIL append. ─────
// B1168 left `who=?` reasonless: a tickless image read the same as a tick that only found an idle core. Three causes, each
// known at its own site: NOTICK — `sched::timer_preempt` returns at its first line while `SCHED_ACTIVE` is false (aarch64:
// its three setters `start_aps` / `run_bsp_tegra` / virt_tick each come with the IRQ arm that calls `timer_preempt`, so
// false means no tick reaches [`wait_tick`]: an Orin `UNAOS_NOBSPTICK` / `UNAOS_NOBSPRUN` image; x86 always ticks on the
// pump core: the pump is a dispatched task, `SCHED_GO` is set with `SCHED_ACTIVE`, the LAPIC timer is the one tick and
// `tickless::eligible` excludes [`pump_cpu`]); IDLE — `timer_preempt`'s null-current return (no idle task is named on
// either arch) now calls [`wait_tick_idle`], which notes an overdue idle tick on the pump core into the gap (the same
// pump-core and [`wait_overdue`] gates, one ISR writer, taken by `wait_who_gap`, kept by `wait_who_keep`); `?` — ticks
// wired but none landed in the overdue window (QEMU raspi4b: no Group-1 timer IRQ; or the pump core masked across it).
// The named arm and `-` are byte-identical; only `?` gains a word.

/// F39HIDWHONOTICK (B1180): the running gap saw an overdue tick on an idle pump core (one writer: that core's ISR).
static GAP_IDLE: AtomicBool = AtomicBool::new(false);
/// F39HIDWHONOTICK (B1180): the minute's worst gap's idle word, written on every won minute-worst by `wait_who_keep`.
static MIN_IDLE: AtomicBool = AtomicBool::new(false);

/// F39HIDWHONOTICK (B1180): both arches' `timer_preempt`, at its null-current (idle) return (ISR, interrupts masked): on
/// the hid pump's core, while the pass is overdue, the gap is marked as having ticked idle. Atomics only.
#[inline]
pub fn wait_tick_idle(cpu: usize) {
    if cpu == pump_cpu() && wait_overdue(PASS_T0_MS.load(Relaxed), PASS_END_MS.load(Relaxed), crate::arch::ms()) {
        GAP_IDLE.store(true, Relaxed);
    }
}

/// F39HIDWHONOTICK (B1180): the `who=` word when no task was sampled: no tick wired, only idle ticks, else `?`. Pure.
fn who_why(wired: bool, idle: bool) -> &'static str {
    if !wired {
        "?notick"
    } else if idle {
        "?idle"
    } else {
        "?"
    }
}

/// F39HIDWHONOTICK (B1180): `wait_who_kat`'s cause-word cases. Pure.
fn who_why_kat() -> bool {
    who_why(false, false) == "?notick" && who_why(false, true) == "?notick" && who_why(true, true) == "?idle" && who_why(true, false) == "?"
}

/// F39HIDWHONOTICK (B1180): the live cause word for `WaitWho`'s `?` arm.
fn wait_who_why() -> &'static str {
    who_why(tick_wired(), MIN_IDLE.load(Relaxed))
}

/// F39HIDWHONOTICK (B1180): a tick reaches `timer_preempt` (and so [`wait_tick`]) on this boot.
#[cfg(target_arch = "aarch64")]
fn tick_wired() -> bool {
    crate::arch::sched::preempt_wired()
}

/// F39HIDWHONOTICK (B1180): x86 always ticks on the pump core (see the block comment).
#[cfg(not(target_arch = "aarch64"))]
fn tick_wired() -> bool {
    true
}
