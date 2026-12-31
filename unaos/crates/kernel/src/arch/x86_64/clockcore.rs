//! CHARTER: Kernel — kernel-by-ruling (B397 CLOCKCORE: the seat's sched ruling on the global clock)
//!
//! CLOCKCORE — the machine's millisecond clock no longer IS cpu 0's timer interrupt.
//!
//! Before: `arch::ms()` read `APIC_TICKS`, advanced only by the BSP's LAPIC-timer ISR, so any masked
//! span on cpu 0 (every UnaFS transaction runs under `without_interrupts`) froze time for every core —
//! and with it every timeout, guard and stall detector (flights 24/25: the FLAC wedge went SILENT).
//! Now: once `apic::calibrate` has measured the TSC and CPUID says it is INVARIANT, `ms()` is the TSC
//! scaled by that rate, continuous with the tick count at the switch, monotonic across cores (one
//! `fetch_max`), with a per-core offset measured at AP bring-up and applied only if an AP is out of
//! sync. The per-core LAPIC tick stays the scheduler's — one-shot on an idle AP under `tickless` (B765) — but it is not the clock.
//!
//! Masked sections are NAMED: the outermost `IrqMask`/`without_interrupts` records (cpu, t0, site);
//! a span over 10 ms prints `[irq] masked section fn=<name> ms=<n> cpu=<c> live=0` once per site, and
//! any OTHER core's tick (core 0 and every busy core tick at 1 kHz under `tickless` too) names a section still masked past 10 ms (`live=1`) — the wedge seen from
//! outside the wedged core. `tests clock` is the witness (registered, never run at boot — R80).

use core::panic::Location;
use core::sync::atomic::{AtomicBool, AtomicI64, AtomicPtr, AtomicU32, AtomicU64, Ordering::*};

use crate::arch::gdt::MAX_CPUS;

/// The TSC clock is live (`start` ran with a calibrated, invariant TSC).
static TSC_CLOCK: AtomicBool = AtomicBool::new(false);
/// TSC at the switch, and the ms value at that instant (the tick count it continues from).
static BASE_TSC: AtomicU64 = AtomicU64::new(0);
static BASE_MS: AtomicU64 = AtomicU64::new(0);
/// ms per cycle as a 64.64 fixed-point multiplier: `(1000 << 64) / hz`.
static MUL: AtomicU64 = AtomicU64::new(0);
/// Largest ms value handed out — the cross-core monotonic floor.
static LAST_MS: AtomicU64 = AtomicU64::new(0);
/// Per-core TSC offset vs the BSP (cycles; this core's TSC minus the BSP's). 0 = in sync.
static TSC_OFF: [AtomicI64; MAX_CPUS] = [const { AtomicI64::new(0) }; MAX_CPUS];
/// Set after SMP bring-up only when some AP measured out of sync: `ms()` then subtracts its offset.
static OFFS_APPLY: AtomicBool = AtomicBool::new(false);
/// Largest |offset| measured at bring-up (cycles), and APs whose sync never saw the BSP publish.
static SKEW_MAX: AtomicU64 = AtomicU64::new(0);
static SYNC_TIMEOUTS: AtomicU32 = AtomicU32::new(0);
/// The BSP's published TSC while it waits for an AP (`bsp_publish`).
static BSP_PUB: AtomicU64 = AtomicU64::new(0);

/// Masked-section watch armed (after SMP: every core's GS-based per-CPU block exists).
static ARMED: AtomicBool = AtomicBool::new(false);
/// 10 ms in TSC cycles (the naming threshold).
static THRESH: AtomicU64 = AtomicU64::new(u64::MAX);
/// Per-core: TSC (BSP-corrected) at the outermost mask, 0 = not masked; and the site.
static MASK_T0: [AtomicU64; MAX_CPUS] = [const { AtomicU64::new(0) }; MAX_CPUS];
static MASK_SITE: [AtomicPtr<Location<'static>>; MAX_CPUS] = [const { AtomicPtr::new(core::ptr::null_mut()) }; MAX_CPUS];
/// Sites already named (once per site), and the largest span seen (cycles).
const SEEN_CAP: usize = 48;
static SEEN: [AtomicPtr<Location<'static>>; SEEN_CAP] = [const { AtomicPtr::new(core::ptr::null_mut()) }; SEEN_CAP];
static SEEN_N: AtomicU32 = AtomicU32::new(0);
static MASKED_MAX: AtomicU64 = AtomicU64::new(0);
/// Next ms at which a ticking core scans the others for a live masked section.
static NEXT_SCAN: AtomicU64 = AtomicU64::new(0);

#[inline]
fn rdtsc() -> u64 {
    crate::arch::now_cycles()
}

/// This core's TSC on the BSP's timeline. Uncorrected unless an AP measured out of sync (and then
/// only after every core's per-CPU block exists — `OFFS_APPLY` is set after SMP bring-up).
#[inline]
pub fn tsc_global() -> u64 {
    let t = rdtsc();
    if OFFS_APPLY.load(Relaxed) {
        let cpu = crate::arch::percpu::this_cpu().cpu_index as usize;
        if cpu < MAX_CPUS {
            return t.wrapping_sub(TSC_OFF[cpu].load(Relaxed) as u64);
        }
    }
    t
}

/// M1 — switch the global clock to the TSC. Called once by `apic::calibrate` (BSP, before the APs)
/// after it stored `hz`. A non-invariant TSC keeps the tick clock (it would drift with P-states).
pub fn start(hz: u64) {
    if hz == 0 || !crate::arch::apic::tsc_invariant() {
        return;
    }
    let mul = ((1000u128 << 64) / hz as u128) as u64;
    let now_ms = crate::arch::apic::APIC_TICKS.load(Relaxed);
    BASE_MS.store(now_ms, Relaxed);
    LAST_MS.store(now_ms, Relaxed);
    BASE_TSC.store(rdtsc(), Relaxed);
    MUL.store(mul, Relaxed);
    THRESH.store(hz / 100, Relaxed);
    TSC_CLOCK.store(true, Release);
}

/// Whether the global clock is the TSC.
#[inline]
pub fn tsc_clock() -> bool {
    TSC_CLOCK.load(Relaxed)
}

/// Milliseconds since boot: the TSC clock when live, else the BSP's tick count.
#[inline]
pub fn ms() -> u64 {
    if !TSC_CLOCK.load(Acquire) {
        return crate::arch::apic::APIC_TICKS.load(Relaxed);
    }
    let d = tsc_global().saturating_sub(BASE_TSC.load(Relaxed));
    let v = BASE_MS.load(Relaxed) + ((d as u128 * MUL.load(Relaxed) as u128) >> 64) as u64;
    let last = LAST_MS.load(Relaxed);
    if v > last {
        LAST_MS.fetch_max(v, Relaxed);
        v
    } else {
        last
    }
}

/// BSP, inside `smp::start_aps`'s wait-for-AP spin: publish the TSC for the AP's offset sample.
#[inline]
pub fn bsp_publish() {
    BSP_PUB.store(rdtsc(), Release);
}

/// AP `idx`, in `ap_entry` before the `AP_ONLINE` handshake (no GS yet, no interrupts): measure this
/// core's TSC against the BSP's published one. `own - published` over-reads the true offset by the
/// publish→read latency, so the minimum of 64 fresh samples is the bound; within 10 us is in sync.
pub fn ap_sync(idx: usize) {
    if idx >= MAX_CPUS || !TSC_CLOCK.load(Acquire) {
        return;
    }
    let hz = crate::arch::apic::tsc_hz().max(1);
    let give_up = rdtsc().wrapping_add(hz / 20); // 50 ms of this core's own TSC
    let mut prev = BSP_PUB.load(Acquire);
    let mut best = i64::MAX;
    let mut n = 0u32;
    while n < 64 && rdtsc() < give_up {
        let p = BSP_PUB.load(Acquire);
        let t = rdtsc();
        if p != prev && p != 0 {
            prev = p;
            best = best.min(t.wrapping_sub(p) as i64);
            n += 1;
        }
        core::hint::spin_loop();
    }
    if n == 0 {
        SYNC_TIMEOUTS.fetch_add(1, Relaxed);
        return;
    }
    let eps = (hz / 100_000) as i64; // 10 us
    let off = if best.unsigned_abs() as i64 <= eps { 0 } else { best };
    TSC_OFF[idx].store(off, Relaxed);
    SKEW_MAX.fetch_max(best.unsigned_abs(), Relaxed);
}

/// M2 — the outermost mask on this core begins (`IrqMask::new`, interrupts already off). Returns the
/// (t0, cpu) token `mask_exit` takes; t0 == 0 = not tracked (before SMP / no TSC clock).
#[inline]
pub fn mask_enter(site: &'static Location<'static>) -> (u64, u32) {
    if !ARMED.load(Relaxed) {
        return (0, 0);
    }
    let cpu = crate::arch::percpu::this_cpu().cpu_index;
    let t0 = tsc_global().max(1);
    if (cpu as usize) < MAX_CPUS {
        MASK_SITE[cpu as usize].store(site as *const _ as *mut _, Relaxed);
        MASK_T0[cpu as usize].store(t0, Release);
    }
    (t0, cpu)
}

/// The outermost mask ends (still masked; the caller re-enables right after). Names a span over
/// 10 ms once per site.
#[inline]
pub fn mask_exit(tok: (u64, u32), site: &'static Location<'static>) {
    let (t0, cpu) = tok;
    if t0 == 0 {
        return;
    }
    if (cpu as usize) < MAX_CPUS {
        MASK_T0[cpu as usize].store(0, Release);
    }
    let span = tsc_global().saturating_sub(t0);
    if span > THRESH.load(Relaxed) {
        if MASKED_MAX.fetch_max(span, Relaxed) < span { MAX_WHO.note_at(crate::arch::sched::current_name(), site, cpu as usize); } // HIDSTALLMASKSCOPE (B1019): the max names its holder (the masking task is current here); CLOCKCOREMASKCORE (B1046): the masking core is the token's own (read under this mask)
        name_once(site, span, cpu, false); site_tally(site, span, cpu); // MASKSITESCORE (B1051): and its core; MASKCENSUS (B1028): every span over 10 ms counted by its SEEN slot (tail); the live scan below is not counted (one span, many scans)
    }
}

/// `fn=` for a site: `<file>:<line>`, prefixed `with_unafs@` for the UnaFS transaction's file.
fn site_name(site: &Location<'static>) -> (&'static str, &'static str, u32) {
    let f: &'static str = site.file();
    let short = f.rsplit('/').next().unwrap_or(f);
    let pre = if f.ends_with("fs/unafs.rs") { "with_unafs@" } else { "" };
    (pre, short, site.line())
}

fn name_once(site: &'static Location<'static>, span: u64, cpu: u32, live: bool) {
    let p = site as *const _ as *mut Location<'static>;
    for slot in SEEN.iter() {
        let cur = slot.load(Acquire);
        if cur == p {
            return;
        }
        if cur.is_null() {
            if slot.compare_exchange(core::ptr::null_mut(), p, AcqRel, Acquire).is_ok() {
                SEEN_N.fetch_add(1, Relaxed);
                let hz = crate::arch::apic::tsc_hz().max(1);
                let (pre, file, line) = site_name(site);
                // `serial_println!` takes the sink with try_lock only (deadman's contract): safe from
                // an IRQ context and under any caller's lock.
                serial_println!("[irq] masked section fn={}{}:{} ms={} cpu={} live={}", pre, file, line, span * 1000 / hz, cpu, live as u8);
                return;
            }
            if slot.load(Acquire) == p {
                return;
            }
        }
    }
}

/// Timer ISR, every core (after `note_tick`; a tickless idle AP enters it at its one-shot, core 0 stays periodic): every 50 ms one ticking core scans the OTHERS for a
/// section still masked past 10 ms and names it `live=1` — the core that is stuck cannot say so.
#[inline]
pub fn isr_tick() {
    if !ARMED.load(Relaxed) {
        return;
    }
    let now = ms();
    let due = NEXT_SCAN.load(Relaxed);
    if now < due || NEXT_SCAN.compare_exchange(due, now + 50, Relaxed, Relaxed).is_err() {
        return;
    }
    let here = crate::arch::percpu::this_cpu().cpu_index as usize;
    let t = tsc_global();
    let th = THRESH.load(Relaxed);
    for c in 0..MAX_CPUS {
        if c == here {
            continue;
        }
        let t0 = MASK_T0[c].load(Acquire);
        if t0 == 0 || t.saturating_sub(t0) <= th {
            continue;
        }
        let site = MASK_SITE[c].load(Relaxed);
        if site.is_null() || MASK_T0[c].load(Acquire) != t0 {
            continue;
        }
        // SAFETY: every stored site is a `&'static Location` (from `#[track_caller]`).
        let site: &'static Location<'static> = unsafe { &*site };
        if MASKED_MAX.fetch_max(t.saturating_sub(t0), Relaxed) < t.saturating_sub(t0) { MAX_WHO.note_at(None, site, c); } // HIDSTALLMASKSCOPE (B1019): another core's task is not safely readable here (SCHEDUAF): `?@<site>`; CLOCKCOREMASKCORE (B1046): the masked core is the scan index
        name_once(site, t.saturating_sub(t0), c as u32, true);
    }
}

/// M3 — the clock duties (deadman's once-a-second line) run on ANY ticking core once the clock is the
/// TSC; on the tick clock only the BSP's reading is the wall clock, so only it may.
#[inline]
pub fn duty_core() -> bool {
    TSC_CLOCK.load(Relaxed) || crate::arch::percpu::this_cpu().cpu_index == 0
}

/// Online cores (BSP + the APs that reported in).
fn online() -> alloc::vec::Vec<usize> {
    let mut v = alloc::vec![0usize];
    for c in crate::arch::smp::online_aps() {
        if c != 0 && !v.contains(&c) {
            v.push(c);
        }
    }
    v
}

/// M4 — after SMP bring-up (`apic::report_tick_rate`'s tail): apply offsets if any AP is out of
/// sync, arm the masked-section watch, print the boot witness.
pub fn boot_witness() {
    let offs = TSC_OFF.iter().any(|o| o.load(Relaxed) != 0);
    if offs {
        OFFS_APPLY.store(true, Release);
    }
    if TSC_CLOCK.load(Acquire) {
        ARMED.store(true, Release);
    }
    let cores = online().len();
    serial_println!(
        "[clock] source={} hz={} invariant={} civil={}{} per_core_tick=1 cores={} skew_max_cycles={} sync_timeouts={} offsets={} (CLOCKCORE)",
        if tsc_clock() { "tsc" } else { "apic" },
        crate::arch::apic::tsc_hz(),
        crate::arch::apic::tsc_invariant() as u8,
        crate::clock::civil_counter(), // CLOCKX86 (B618): tsc | ms | frozen — which counter the civil clock advances on
        crate::clock::locale::wire(), // TZLOCALE (B701): ` at=<local ISO|unset> tz=<name> off_min=<n> dst=<0|1>`
        cores,
        SKEW_MAX.load(Relaxed),
        SYNC_TIMEOUTS.load(Relaxed),
        if offs { "applied" } else { "none" }
    );
    ensure_tests();
}

/// `tests clock` registration, once (never run at boot, R80).
pub fn ensure_tests() {
    static DONE: AtomicBool = AtomicBool::new(false);
    if !DONE.swap(true, AcqRel) {
        crate::tests::register("clock", selftest);
    }
}

/// `tests clock`: (1) the TSC ms clock against the ACPI PM timer over 250 ms (no HPET driver in this
/// tree — `ref=pm`); (2) a deliberate 20 ms masked spin on THIS core must still see `ms()` advance
/// 20 ms, and the watch must have named it; (3) every online core's LAPIC tick advanced in the window (a tickless idle AP's by `tickless::idle_exit`'s credit at its <= 200 ms beat).
pub fn selftest() {
    const WIN_MS: u64 = 250; if !tsc_clock() && !crate::arch::apic::tsc_invariant() { serial_println!(":: CLOCKCORE: source=apic invariant=0 ref=pm -> SKIP reason=no-invariant-tsc ::"); return; } // QEMUSKIP (B613): `start` keeps the tick clock on a non-invariant TSC (line 79), so the TSC clock this fixture certifies is not the clock
    let hz = crate::arch::apic::tsc_hz();
    let cores = online();
    let snap: alloc::vec::Vec<u64> = cores
        .iter()
        .map(|&c| crate::arch::percpu::cpu(c).map(|p| p.ticks.load(Relaxed)).unwrap_or(0))
        .collect();
    let mut drift: i64 = -1;
    if let (Some(pm), true) = (crate::arch::acpi::pm_timer(crate::arch::acpi::rsdp_addr()), hz != 0) {
        let pm_hz = crate::arch::acpi::PM_TIMER_HZ;
        let target = (pm_hz * WIN_MS / 1000) as u32;
        let m0 = ms();
        let p0 = pm.read();
        let give_up = rdtsc().wrapping_add(hz * 2);
        let mut e = 0u32;
        while rdtsc() < give_up {
            e = pm.delta(p0, pm.read());
            if e >= target {
                break;
            }
            core::hint::spin_loop();
        }
        let m1 = ms();
        let pm_ms = e as u64 * 1000 / pm_hz;
        drift = ((m1 - m0) as i64 - pm_ms as i64).abs();
    }
    // (2) the masked spin — the property the arc exists for.
    let mut masked_ms = 0u64; let mut spin_core = usize::MAX; // CLOCKCOREMASKCORE (B1046): the spin's core, read inside the mask below
    if hz != 0 {
        masked_ms = crate::arch::without_interrupts(|| {
            let a = ms();
            let end = rdtsc().wrapping_add(hz / 50); spin_core = crate::arch::percpu::this_cpu().cpu_index as usize; // 20 ms; CLOCKCOREMASKCORE (B1046): the core under this mask
            while rdtsc() < end {
                core::hint::spin_loop();
            }
            ms() - a
        });
    }
    let ticking = cores
        .iter()
        .zip(snap.iter())
        .filter(|&(&c, &s)| crate::arch::percpu::cpu(c).map(|p| p.ticks.load(Relaxed) > s).unwrap_or(false))
        .count();
    let mmax = MASKED_MAX.load(Relaxed) * 1000 / hz.max(1); let by = MAX_WHO.read(false); let core_ok = max_core_ok(&by, spin_core); // CLOCKCOREMASKCORE (B1046): the holder names its core (tail)
    let pass = tsc_clock() && (0..=2).contains(&drift) && masked_ms >= 19 && mmax >= 19 && ticking == cores.len() && core_ok;
    serial_println!(
        ":: CLOCKCORE: source={} tsc_ms_vs_hpet_ms={} ref=pm window_ms={} masked_clock_ms={}/20 masked_max_ms={} masked_by={} core_ok={} masked_sites={} cores_ticking={}/{} skew_max_cycles={} -> {} ::",
        if tsc_clock() { "tsc" } else { "apic" },
        drift,
        WIN_MS,
        masked_ms,
        mmax, by, core_ok as u8,
        SEEN_N.load(Relaxed),
        ticking,
        cores.len(),
        SKEW_MAX.load(Relaxed),
        if pass { "PASS" } else { "FAIL" }
    ); census_say(); // MASKCENSUS (B1028): the SEEN sites' counts and sums, ONE line after the verdict (verdict unchanged; tail)
    crate::tests::tally(pass);
}

// ── HIDSTALLMASKSCOPE (rmbp-ledger B1019) — the masked max names its holder. FILE-TAIL append. ─────────────────────────
// `name_once` names a site the first time it passes 10 ms and never again, so flight 38's `masked_max_ms=2939` named no
// one. The max's own `fetch_max` winner (`mask_exit`, `isr_tick`'s live scan) now writes this record, `hidstall`'s ONE
// `MaskWho` type: `masked_by=<task>@<file>:<line>` on the CLOCKCORE line (`?` when another core's tick saw it).
static MAX_WHO: crate::hidstall::MaskWho = crate::hidstall::MaskWho::new();

// ── MASKCENSUS (rmbp-ledger B1028) — SEEN counts every span, not only the first. FILE-TAIL append. ─────────────────────────
// `name_once` prints a site once; the distribution (how many spans per site, their sum) is what the next flight reads.
// SEEN's slots are extended in place by two parallel arrays indexed by the same slot: `mask_exit` (the span's own end, its
// core, still masked: atomics only) adds the span; a site that found SEEN full lands in `other`. `isr_tick`'s live scan
// is not counted (it re-sees one span every 50 ms). `tests clock` prints the top-5 by sum through `hidstall::SiteTop`,
// the ONE top-k formatter: `[clockcore] masked sites n=<k> other=<n>x<ms> over_ms=10 top=<file>:<line>:<n>x<sum_ms>,…`.
static SEEN_CNT: [AtomicU32; SEEN_CAP] = [const { AtomicU32::new(0) }; SEEN_CAP];
static SEEN_SUM: [AtomicU64; SEEN_CAP] = [const { AtomicU64::new(0) }; SEEN_CAP];
static OTHER_CNT: AtomicU32 = AtomicU32::new(0);
static OTHER_SUM: AtomicU64 = AtomicU64::new(0);
static SEEN_CORE: [[AtomicU64; MAX_CPUS]; SEEN_CAP] = [const { [const { AtomicU64::new(0) }; MAX_CPUS] }; SEEN_CAP]; // MASKSITESCORE (B1051): each SEEN slot's cycles per masking core (48 x MAX_CPUS x 8 B = 3072 B)

/// One masked span over 10 ms (`span` cycles) at `site`, after `name_once` claimed its slot (if SEEN had room).
#[inline]
fn site_tally(site: &'static Location<'static>, span: u64, cpu: u32) {
    let p = site as *const _ as *mut Location<'static>;
    for (i, slot) in SEEN.iter().enumerate() {
        if slot.load(Acquire) == p {
            SEEN_CNT[i].fetch_add(1, Relaxed);
            SEEN_SUM[i].fetch_add(span, Relaxed);
            if (cpu as usize) < MAX_CPUS {
                SEEN_CORE[i][cpu as usize].fetch_add(span, Relaxed); // MASKSITESCORE (B1051): the token's own core (mask_enter's this_cpu)
            }
            return;
        }
    }
    OTHER_CNT.fetch_add(1, Relaxed);
    OTHER_SUM.fetch_add(span, Relaxed);
}

/// `tests clock`: the SEEN sites by count and sum (ms), ONE line after the CLOCKCORE verdict.
fn census_say() {
    let hz = crate::arch::apic::tsc_hz().max(1);
    let mut top = crate::hidstall::SiteTop::new(5, false);
    for (i, slot) in SEEN.iter().enumerate() {
        let p = slot.load(Acquire);
        if !p.is_null() {
            let cores: [u64; MAX_CPUS] = core::array::from_fn(|c| SEEN_CORE[i][c].load(Relaxed) / (hz / 1_000_000).max(1)); // MASKSITESCORE (B1051): per core -> `@c<dominant>`; MASKSITESZEROMS (B1065): µs, SiteTop's per-core unit
            top.offer_on(p as usize, SEEN_CNT[i].load(Relaxed), SEEN_SUM[i].load(Relaxed).saturating_mul(1000) / hz, 0, &cores);
        }
    }
    top.set_other(OTHER_CNT.load(Relaxed), OTHER_SUM.load(Relaxed).saturating_mul(1000) / hz);
    let (on, os) = top.other();
    serial_println!(
        "[clockcore] masked sites n={} other={}x{} over_ms=10 top={} (MASKCENSUS B1028: every IRQ-masked section over 10 ms by its mask site, <n>x<sum_ms>, top-5 by sum; MASKSITESCORE B1051: @c<dominant core by sum>)",
        top.sites(), on, os, top
    );
}

// ── CLOCKCOREMASKCORE (rmbp-ledger B1046) — clockcore's masked max names its CORE. FILE-TAIL append. ─────────────────────────
// HIDMASKCORE (B1042) gave `MaskWho` a fourth word but left clockcore's two writers on `MaskWho::note` (no core). Both know
// it for free: `mask_exit` runs still masked, so its token's `cpu` (mask_enter's `this_cpu` read) is the masking core;
// `isr_tick`'s live scan reads the per-CPU `MASK_T0`/`MASK_SITE` by index, so the scanned index IS the masked core. They now
// call `note_at`, and the CLOCKCORE verdict's `masked_by=` prints `MaskedBy`'s ONE Display, `<task|?>@<file>:<line>@c<n>`.
// `SEEN` is site-indexed (one site masks on many cores): MASK-SITES-CORE BUILT by MASKSITESCORE (B1051), `SEEN_CORE` per slot, `@c<dominant>`.

/// `tests clock`'s `core_ok=`: the boot max's holder (`by`) names a valid core whenever it names a site, and when that max
/// is the selftest's own masked spin (this file's only masked site) its core is `spin_core`, read inside that mask.
fn max_core_ok(by: &crate::hidstall::MaskedBy, spin_core: usize) -> bool {
    match by.site() {
        None => true, // no span over 10 ms recorded: nothing to name
        Some(l) => by.core().is_some_and(|c| c < MAX_CPUS && (l.file() != file!() || c == spin_core)),
    }
}

static LAST_NS: AtomicU64 = AtomicU64::new(0);

/// NATIVETHREADS: nanoseconds since boot on the same clock as [`ms`], never going back; whole milliseconds before the TSC
/// clock is up or without an invariant TSC.
pub fn ns() -> u64 {
    let v = if TSC_CLOCK.load(Acquire) {
        let d = tsc_global().saturating_sub(BASE_TSC.load(Relaxed));
        let ms32 = (d as u128 * MUL.load(Relaxed) as u128) >> 32; // milliseconds, 32 fraction bits
        BASE_MS.load(Relaxed) * 1_000_000 + ((ms32 * 1_000_000) >> 32) as u64
    } else {
        ms() * 1_000_000
    };
    LAST_NS.fetch_max(v, Relaxed).max(v)
}
